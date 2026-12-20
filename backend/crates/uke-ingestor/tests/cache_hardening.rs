//! HTTP cache, conditional request, budget, S3 dedup and discovery tests.
//!
//! These tests need a local PostGIS database (`DATABASE_URL`) because they use
//! `sqlx::test` migrations. HTTP and S3 are mocked locally: a small TCP server
//! records request headers, and raw storage uses `object_store::memory`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{NaiveDate, Utc};
use object_store::memory::InMemory;
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use uke_ingestor::bip::UkeBipClient;
use uke_ingestor::config::Config;
use uke_ingestor::dane::{DaneClient, Snapshot};
use uke_ingestor::db::DbWriter;
use uke_ingestor::http::CachedBytes;
use uke_ingestor::pipeline::{IngestContext, RunOptions, run_selected, run_snapshots};
use uke_ingestor::s3::RawStore;
use uke_ingestor::sources::Source;
use uke_ingestor::{HttpClient, IngestError, sha256_hex};

const RRL_ZIP: &[u8] = include_bytes!("fixtures/rrl.zip");
const RRL_REMOVED_ZIP: &[u8] = include_bytes!("fixtures/rrl_removed.zip");
const AIRPORT_TXT: &str = include_str!("fixtures/airport.txt");
const SHIP_TXT: &str = include_str!("fixtures/ship.txt");
const COAST_TXT: &str = include_str!("fixtures/coast.txt");
const AIRCRAFT_TXT: &str = include_str!("fixtures/aircraft.txt");
const RLOK_TXT: &str = include_str!("fixtures/rlok.txt");

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid date")
}

fn config(base: &str, timeout_secs: u64, max_retries: u32) -> Config {
    let base = base.to_string();
    Config::from_lookup(move |key| match key {
        "INGEST_HTTP_TIMEOUT_SECS" => Some(timeout_secs.to_string()),
        "INGEST_MAX_RETRIES" => Some(max_retries.to_string()),
        "INGEST_DANE_API_BASE" => Some(format!("{base}/api")),
        "INGEST_UKE_BIP_PAGE_URL" => Some(format!("{base}/bip")),
        "INGEST_PLK_PAGE_URL" => Some(format!("{base}/plk")),
        _ => None,
    })
    .expect("test configuration")
}

/// Cache/state tests use a single attempt so each scripted mock response maps
/// to exactly one request. Retry behavior is covered by the dedicated retry
/// tests in this file and `tests/http.rs` (including the production default
/// `INGEST_MAX_RETRIES=3` path there).
fn single_attempt_config(base: &str) -> Config {
    config(base, 5, 0)
}

async fn fast_budget(pool: &PgPool) {
    sqlx::query(
        "UPDATE source_catalog SET refresh_interval_secs = 0, daily_budget = NULL \
         WHERE key IN ('RRL', 'RADIOLINK', 'PWP', 'BROADCAST_RADIO', 'BROADCAST_TV', \
                       'AMATEUR', 'AIRPORT', 'GSM', 'PKP', 'REGISTRY')",
    )
    .execute(pool)
    .await
    .expect("fast budget setup");
}

fn context(
    pool: &PgPool,
    config: Config,
    options: RunOptions,
    store: Option<RawStore>,
) -> IngestContext {
    IngestContext::new(config, options, Some(DbWriter::new(pool.clone())), store)
        .expect("ingest context")
}

fn memory_store() -> RawStore {
    RawStore::new(Arc::new(InMemory::new()))
}

fn snapshot(source: Source, dataset_id: &str, date: NaiveDate, url: &str) -> Snapshot {
    Snapshot {
        source,
        dataset_id: dataset_id.to_string(),
        snapshot_date: date,
        resource_url: url.to_string(),
        filename: format!("{dataset_id}.{}", source.format()),
        format: source.format().to_string(),
        title: dataset_id.to_string(),
        license: "test".to_string(),
    }
}

#[derive(Debug, Clone)]
struct RecordedRequest {
    target: String,
    headers: HashMap<String, String>,
}

impl RecordedRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }
}

#[derive(Debug, Clone)]
struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    declared_len: Option<usize>,
    delay: Duration,
}

impl Reply {
    fn status(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
            declared_len: None,
            delay: Duration::ZERO,
        }
    }

    fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self::status(200).body(body)
    }

    fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self
    }

    fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_string(), value.into()));
        self
    }

    fn declared_len(mut self, length: usize) -> Self {
        self.declared_len = Some(length);
        self
    }

    fn delay(mut self, duration: Duration) -> Self {
        self.delay = duration;
        self
    }
}

type Handler = Arc<dyn Fn(&RecordedRequest, &str) -> Reply + Send + Sync>;

struct MockServer {
    base: String,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    handle: JoinHandle<()>,
}

impl MockServer {
    async fn start<F>(handler: F) -> Self
    where
        F: Fn(&RecordedRequest, &str) -> Reply + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock listener");
        let address = listener.local_addr().expect("mock address");
        let base = format!("http://{address}");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        let handler: Handler = Arc::new(handler);
        let server_base = base.clone();

        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let recorded = Arc::clone(&recorded);
                let handler = Arc::clone(&handler);
                let base = server_base.clone();
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut buffer = [0u8; 2048];
                    loop {
                        match socket.read(&mut buffer).await {
                            Ok(0) => break,
                            Ok(read) => {
                                request.extend_from_slice(&buffer[..read]);
                                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                                    break;
                                }
                            }
                            Err(_) => return,
                        }
                    }
                    let text = String::from_utf8_lossy(&request);
                    let mut lines = text.split("\r\n");
                    let request_line = lines.next().unwrap_or_default();
                    let target = request_line
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or_default()
                        .to_string();
                    let mut headers = HashMap::new();
                    for line in lines {
                        if line.is_empty() {
                            break;
                        }
                        if let Some((name, value)) = line.split_once(':') {
                            headers
                                .insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
                        }
                    }
                    let recorded_request = RecordedRequest { target, headers };
                    recorded.lock().unwrap().push(recorded_request.clone());
                    let reply = handler(&recorded_request, &base);
                    if !reply.delay.is_zero() {
                        tokio::time::sleep(reply.delay).await;
                    }
                    let reason = match reply.status {
                        200 => "OK",
                        304 => "Not Modified",
                        404 => "Not Found",
                        429 => "Too Many Requests",
                        500 => "Internal Server Error",
                        503 => "Service Unavailable",
                        _ => "Status",
                    };
                    let content_length = reply.declared_len.unwrap_or(reply.body.len());
                    let mut head = format!(
                        "HTTP/1.1 {} {reason}\r\nContent-Length: {content_length}\r\nConnection: close\r\n",
                        reply.status
                    );
                    for (name, value) in &reply.headers {
                        head.push_str(&format!("{name}: {value}\r\n"));
                    }
                    head.push_str("\r\n");
                    if socket.write_all(head.as_bytes()).await.is_err() {
                        return;
                    }
                    let _ = socket.write_all(&reply.body).await;
                    let _ = socket.shutdown().await;
                });
            }
        });

        Self {
            base,
            requests,
            handle,
        }
    }

    fn requests(&self) -> Vec<RecordedRequest> {
        self.requests.lock().unwrap().clone()
    }

    fn count_for(&self, path: &str) -> usize {
        self.requests()
            .iter()
            .filter(|request| request.target.starts_with(path))
            .count()
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

fn dane_json(data_date: &str, download_url: &str, resource_id: &str) -> String {
    serde_json::json!({
        "data": [{
            "id": resource_id,
            "type": "resource",
            "attributes": {
                "title": "Wykaz pozwolen radiowych",
                "data_date": data_date,
                "format": "zip",
                "files": [{ "format": "zip", "download_url": download_url }]
            }
        }]
    })
    .to_string()
}

async fn cache_row(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
) -> Option<(
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<chrono::DateTime<Utc>>,
)> {
    sqlx::query_as(
        "SELECT status, etag, last_modified, content_sha256, next_allowed_at \
         FROM fetch_cache WHERE source_key = $1 AND request_key = $2",
    )
    .bind(source_key)
    .bind(request_key)
    .fetch_optional(pool)
    .await
    .expect("fetch_cache query")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dane_discovery_200_then_304_skips_snapshot_download(pool: PgPool) {
    fast_budget(&pool).await;
    let json_date = "2026-09-30";
    let server = MockServer::start(move |request, base| {
        if request.target.starts_with("/api/datasets/1070/resources") {
            if request.header("if-none-match") == Some("\"rrl-list-1\"") {
                return Reply::status(304).header("ETag", "\"rrl-list-1\"");
            }
            let body = dane_json(json_date, &format!("{base}/files/rrl.zip"), "300");
            return Reply::ok(body)
                .header("ETag", "\"rrl-list-1\"")
                .header("Last-Modified", "Wed, 01 Oct 2026 00:00:00 GMT");
        }
        if request.target == "/files/rrl.zip" {
            return Reply::ok(RRL_ZIP.to_vec()).header("ETag", "\"rrl-file-1\"");
        }
        Reply::status(404)
    })
    .await;
    let base = server.base.clone();

    let first = context(
        &pool,
        single_attempt_config(&base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_selected(&first, &[Source::Rrl]).await;
    assert!(reports[0].error.is_none(), "{reports:?}");
    assert!(reports[0].rows_read > 0, "{reports:?}");
    assert_eq!(server.count_for("/api/datasets/1070/resources"), 1);
    assert_eq!(server.count_for("/files/rrl.zip"), 1);

    let discovery_key = "dane:1070:resources:page:1";
    let (status, etag, last_modified, sha, _) = cache_row(&pool, "RRL", discovery_key)
        .await
        .expect("discovery cache row");
    assert_eq!(status, "OK");
    assert_eq!(etag.as_deref(), Some("\"rrl-list-1\""));
    assert_eq!(
        last_modified.as_deref(),
        Some("Wed, 01 Oct 2026 00:00:00 GMT")
    );
    assert_eq!(sha.as_deref().map(str::len), Some(64));

    let download_key = format!(
        "uke:RRL:1070:resource:{}",
        &sha256_hex(format!("{base}/files/rrl.zip").as_bytes())[..16]
    );
    let (download_status, file_etag, _, file_sha, _) = cache_row(&pool, "RRL", &download_key)
        .await
        .expect("download cache row");
    assert_eq!(download_status, "OK");
    assert_eq!(file_etag.as_deref(), Some("\"rrl-file-1\""));
    assert_eq!(file_sha.as_deref(), Some(sha256_hex(RRL_ZIP).as_str()));
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'RRL'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        used, 2,
        "discovery and download reserve one budget unit each"
    );

    let keys: Vec<String> = sqlx::query_scalar("SELECT request_key FROM fetch_cache")
        .fetch_all(&pool)
        .await
        .unwrap();
    for key in &keys {
        assert!(!key.contains("http"), "request key leaked URL: {key}");
        assert!(!key.contains('?'), "request key leaked query: {key}");
    }

    // A fresh process/context must reuse the stored validators and skip the
    // snapshot download after a 304 discovery response.
    let second = context(
        &pool,
        single_attempt_config(&base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_selected(&second, &[Source::Rrl]).await;
    assert!(reports[0].error.is_none(), "{reports:?}");
    assert_eq!(reports[0].rows_read, 0, "snapshot must be skipped on 304");

    assert_eq!(server.count_for("/api/datasets/1070/resources"), 2);
    assert_eq!(server.count_for("/files/rrl.zip"), 1);
    let discovery_requests: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|request| request.target.starts_with("/api/datasets/1070/resources"))
        .collect();
    assert_eq!(
        discovery_requests[1].header("if-none-match"),
        Some("\"rrl-list-1\"")
    );
    assert_eq!(
        discovery_requests[1].header("if-modified-since"),
        Some("Wed, 01 Oct 2026 00:00:00 GMT")
    );

    let (status, etag, _, sha_after, _) = cache_row(&pool, "RRL", discovery_key)
        .await
        .expect("discovery cache row after 304");
    assert_eq!(status, "NOT_MODIFIED");
    assert_eq!(etag.as_deref(), Some("\"rrl-list-1\""));
    assert_eq!(sha_after.as_deref().map(str::len), Some(64));

    let succeeded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status = 'SUCCEEDED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(succeeded, 1, "no duplicate ingest run on 304");
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'RRL'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        used, 3,
        "the 304 discovery request still consumes one budget unit, the skipped download none"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn changed_snapshot_downloads_and_stores_new_content(pool: PgPool) {
    fast_budget(&pool).await;
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_for_handler = Arc::clone(&calls);
    let server = MockServer::start(move |request, base| {
        if request.target.starts_with("/api/datasets/1070/resources") {
            let second = calls_for_handler.fetch_add(1, Ordering::SeqCst) > 0;
            let body = if second {
                dane_json("2026-10-01", &format!("{base}/files/rrl.zip"), "301")
            } else {
                dane_json("2026-09-30", &format!("{base}/files/rrl.zip"), "300")
            };
            return Reply::ok(body)
                .header("ETag", if second { "\"list-2\"" } else { "\"list-1\"" });
        }
        if request.target == "/files/rrl.zip" {
            if request.header("if-none-match") == Some("\"rrl-file-1\"") {
                return Reply::ok(RRL_REMOVED_ZIP.to_vec()).header("ETag", "\"rrl-file-2\"");
            }
            return Reply::ok(RRL_ZIP.to_vec()).header("ETag", "\"rrl-file-1\"");
        }
        Reply::status(404)
    })
    .await;
    let base = server.base.clone();

    let first = context(
        &pool,
        single_attempt_config(&base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_selected(&first, &[Source::Rrl]).await;
    assert!(reports[0].error.is_none(), "{reports:?}");

    let second = context(
        &pool,
        single_attempt_config(&base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_selected(&second, &[Source::Rrl]).await;
    assert!(reports[0].error.is_none(), "{reports:?}");
    assert_eq!(server.count_for("/files/rrl.zip"), 2);
    let file_requests: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|request| request.target == "/files/rrl.zip")
        .collect();
    assert_eq!(
        file_requests[1].header("if-none-match"),
        Some("\"rrl-file-1\"")
    );

    let key = format!(
        "uke:RRL:1070:resource:{}",
        &sha256_hex(format!("{base}/files/rrl.zip").as_bytes())[..16]
    );
    let (status, etag, _, sha, _) = cache_row(&pool, "RRL", &key)
        .await
        .expect("download cache row");
    assert_eq!(status, "OK");
    assert_eq!(etag.as_deref(), Some("\"rrl-file-2\""));
    assert_eq!(sha.as_deref(), Some(sha256_hex(RRL_REMOVED_ZIP).as_str()));

    let succeeded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status = 'SUCCEEDED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(succeeded, 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn download_304_skips_put_and_ingest_run_and_force_redownloads(pool: PgPool) {
    fast_budget(&pool).await;
    let server = MockServer::start(|request, _base| {
        if request.target.starts_with("/files/rrl.zip") {
            if request.header("if-none-match") == Some("\"rrl-file-1\"") {
                return Reply::status(304).header("ETag", "\"rrl-file-1\"");
            }
            return Reply::ok(RRL_ZIP.to_vec()).header("ETag", "\"rrl-file-1\"");
        }
        Reply::status(404)
    })
    .await;
    let base = server.base.clone();
    let url = format!("{base}/files/rrl.zip");

    let first_snapshot = snapshot(Source::Rrl, "1070", date(2026, 9, 30), &url);
    let first_ctx = context(
        &pool,
        single_attempt_config(&base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_snapshots(&first_ctx, vec![first_snapshot])
        .await
        .unwrap();
    assert!(reports[0].error.is_none(), "{reports:?}");
    assert_eq!(server.count_for("/files/rrl.zip"), 1);

    // New snapshot date, same resource URL: the download request gets 304, so
    // no PUT and no new ingest run.
    let unchanged_snapshot = snapshot(Source::Rrl, "1070", date(2026, 10, 1), &url);
    let second_ctx = context(
        &pool,
        single_attempt_config(&base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_snapshots(&second_ctx, vec![unchanged_snapshot])
        .await
        .unwrap();
    assert!(reports[0].error.is_none(), "{reports:?}");
    assert_eq!(server.count_for("/files/rrl.zip"), 2);
    let succeeded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status = 'SUCCEEDED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(succeeded, 1, "304 download must not add an ingest run");

    let key = format!(
        "uke:RRL:1070:resource:{}",
        &sha256_hex(url.as_bytes())[..16]
    );
    let (status, _, _, _, _) = cache_row(&pool, "RRL", &key).await.unwrap();
    assert_eq!(status, "NOT_MODIFIED");

    // Explicit --force bypasses dedup, sends the conditional request first,
    // then re-fetches the body and repeats the ingest run.
    let force_ctx = context(
        &pool,
        single_attempt_config(&base),
        RunOptions {
            force: true,
            ..RunOptions::default()
        },
        Some(memory_store()),
    );
    let reports = run_snapshots(
        &force_ctx,
        vec![snapshot(Source::Rrl, "1070", date(2026, 9, 30), &url)],
    )
    .await
    .unwrap();
    assert!(reports[0].error.is_none(), "{reports:?}");
    assert_eq!(server.count_for("/files/rrl.zip"), 4);
    let requests: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|request| request.target == "/files/rrl.zip")
        .collect();
    assert_eq!(requests[2].header("if-none-match"), Some("\"rrl-file-1\""));
    assert_eq!(requests[3].header("if-none-match"), None);
    let succeeded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status = 'SUCCEEDED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(succeeded, 2, "force re-ingests the snapshot");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn http_500_429_transport_and_timeout_record_errors_without_data(pool: PgPool) {
    fast_budget(&pool).await;

    for (status, expected_status) in [(500, "ERROR"), (429, "RATE_LIMITED")] {
        sqlx::query("DELETE FROM fetch_cache")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM fetch_budget")
            .execute(&pool)
            .await
            .unwrap();
        let server = MockServer::start(move |request, _base| {
            if request.target.starts_with("/files/error") {
                let mut reply = Reply::status(status);
                if status == 429 {
                    reply = reply.header("Retry-After", "120");
                }
                return reply;
            }
            Reply::status(404)
        })
        .await;
        let url = format!("{}/files/error?token=supersecret", server.base);
        let ctx = context(
            &pool,
            single_attempt_config(&server.base),
            RunOptions::default(),
            Some(memory_store()),
        );
        let reports = run_snapshots(
            &ctx,
            vec![snapshot(Source::Rrl, "1070", date(2026, 9, 30), &url)],
        )
        .await
        .unwrap();
        assert!(reports[0].error.is_some(), "{reports:?}");
        let key = format!(
            "uke:RRL:1070:resource:{}",
            &sha256_hex(url.as_bytes())[..16]
        );
        assert!(!key.contains("supersecret"));
        let (cache_status, _, _, _, next_allowed) =
            cache_row(&pool, "RRL", &key).await.expect("error row");
        assert_eq!(cache_status, expected_status);
        assert!(next_allowed.is_some(), "next_allowed_at must gate retries");
        if status == 429 {
            let next = next_allowed.unwrap();
            let delta = next - Utc::now();
            assert!(delta.num_seconds() > 60, "Retry-After should gate retries");
        }
    }

    // A raw 500 should not write a successful run or station data.
    let succeeded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status = 'SUCCEEDED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(succeeded, 0);
    let stations: i64 = sqlx::query_scalar("SELECT count(*) FROM stations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stations, 0);

    // Transport failure: connection refused on an unused loopback port.
    sqlx::query("DELETE FROM fetch_cache")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM fetch_budget")
        .execute(&pool)
        .await
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let refused_url = format!("http://127.0.0.1:{port}/files/refused");
    let ctx = context(
        &pool,
        single_attempt_config("http://127.0.0.1:1"),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_snapshots(
        &ctx,
        vec![snapshot(
            Source::Rrl,
            "1070",
            date(2026, 9, 30),
            &refused_url,
        )],
    )
    .await
    .unwrap();
    assert!(reports[0].error.is_some(), "{reports:?}");
    let key = format!(
        "uke:RRL:1070:resource:{}",
        &sha256_hex(refused_url.as_bytes())[..16]
    );
    let (status, _, _, _, next_allowed) =
        cache_row(&pool, "RRL", &key).await.expect("transport row");
    assert_eq!(status, "ERROR");
    assert!(next_allowed.is_some());

    // Timeout: reply arrives after the configured one second timeout.
    sqlx::query("DELETE FROM fetch_cache")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM fetch_budget")
        .execute(&pool)
        .await
        .unwrap();
    let slow = MockServer::start(|request, _base| {
        if request.target.starts_with("/files/slow") {
            return Reply::ok(b"late".to_vec()).delay(Duration::from_millis(1_500));
        }
        Reply::status(404)
    })
    .await;
    let slow_url = format!("{}/files/slow", slow.base);
    let ctx = context(
        &pool,
        config(&slow.base, 1, 0),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_snapshots(
        &ctx,
        vec![snapshot(Source::Rrl, "1070", date(2026, 9, 30), &slow_url)],
    )
    .await
    .unwrap();
    assert!(reports[0].error.is_some(), "{reports:?}");
    let key = format!(
        "uke:RRL:1070:resource:{}",
        &sha256_hex(slow_url.as_bytes())[..16]
    );
    let (status, _, _, _, next_allowed) = cache_row(&pool, "RRL", &key).await.expect("timeout row");
    assert_eq!(status, "ERROR");
    assert!(next_allowed.is_some());

    let stations: i64 = sqlx::query_scalar("SELECT count(*) FROM stations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stations, 0, "errors must not write or soft-delete data");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn exhausted_budget_makes_zero_requests_and_writes(pool: PgPool) {
    sqlx::query(
        "UPDATE source_catalog SET refresh_interval_secs = 0, daily_budget = 0 WHERE key = 'RRL'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let server = MockServer::start(|_request, _base| Reply::ok(RRL_ZIP.to_vec())).await;
    let url = format!("{}/files/rrl.zip", server.base);
    let ctx = context(
        &pool,
        single_attempt_config(&server.base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_snapshots(
        &ctx,
        vec![snapshot(Source::Rrl, "1070", date(2026, 9, 30), &url)],
    )
    .await
    .unwrap();
    assert!(reports[0].error.is_some(), "{reports:?}");
    assert!(
        reports[0]
            .error
            .as_deref()
            .is_some_and(|error| error.contains("budget")),
        "{reports:?}"
    );
    assert!(
        server.requests().is_empty(),
        "budget exhausted must not issue HTTP requests"
    );
    let cache: i64 = sqlx::query_scalar("SELECT count(*) FROM fetch_cache")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(cache, 0);
    let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM ingest_runs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(runs, 0);
    let stations: i64 = sqlx::query_scalar("SELECT count(*) FROM stations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stations, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn parse_or_storage_error_records_error_and_failed_run(pool: PgPool) {
    fast_budget(&pool).await;
    let server = MockServer::start(|request, _base| {
        if request.target.starts_with("/files/bad") {
            return Reply::ok(b"not a zip or xlsx".to_vec()).header("ETag", "\"bad-1\"");
        }
        Reply::status(404)
    })
    .await;
    let url = format!("{}/files/bad.zip", server.base);
    let ctx = context(
        &pool,
        single_attempt_config(&server.base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_snapshots(
        &ctx,
        vec![snapshot(Source::Rrl, "1070", date(2026, 9, 30), &url)],
    )
    .await
    .unwrap();
    assert!(reports[0].error.is_some(), "{reports:?}");
    let key = format!(
        "uke:RRL:1070:resource:{}",
        &sha256_hex(url.as_bytes())[..16]
    );
    let (status, _, _, _, next_allowed) = cache_row(&pool, "RRL", &key)
        .await
        .expect("parse error row");
    assert_eq!(status, "ERROR");
    assert!(next_allowed.is_some());
    let succeeded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status = 'SUCCEEDED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(succeeded, 0);
    let failed: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status = 'FAILED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(failed, 1, "parse failure must mark the run failed");

    // Missing S3 store is an archive error: record_error plus failed run.
    sqlx::query("DELETE FROM fetch_budget")
        .execute(&pool)
        .await
        .unwrap();
    let ok_server = MockServer::start(|request, _base| {
        if request.target.starts_with("/files/ok") {
            return Reply::ok(RRL_ZIP.to_vec());
        }
        Reply::status(404)
    })
    .await;
    let ok_url = format!("{}/files/ok.zip", ok_server.base);
    let no_store_ctx = context(
        &pool,
        single_attempt_config(&ok_server.base),
        RunOptions::default(),
        None,
    );
    let reports = run_snapshots(
        &no_store_ctx,
        vec![snapshot(Source::Rrl, "1070", date(2026, 9, 30), &ok_url)],
    )
    .await
    .unwrap();
    assert!(reports[0].error.is_some(), "{reports:?}");
    let key = format!(
        "uke:RRL:1070:resource:{}",
        &sha256_hex(ok_url.as_bytes())[..16]
    );
    let (status, _, _, _, _) = cache_row(&pool, "RRL", &key)
        .await
        .expect("storage error row");
    assert_eq!(status, "ERROR");
    let succeeded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status = 'SUCCEEDED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(succeeded, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bip_page_cache_is_shared_between_airport_and_registry(pool: PgPool) {
    fast_budget(&pool).await;
    let server = MockServer::start(|request, base| {
        if request.target == "/bip" {
            if request.header("if-none-match") == Some("\"bip-1\"") {
                return Reply::status(304).header("ETag", "\"bip-1\"");
            }
            let html = format!(
                r#"<html><body>
                <p>Stan na dzień: 24.08.2026</p>
                <a href="{base}/files/airport.txt">Stacje lotniskowe</a>
                <a href="{base}/files/ship.txt">Wykaz pozwoleń statkowe 01.10.2026</a>
                <a href="{base}/files/coast.txt">Wykaz pozwoleń nadbrzeżne 01.10.2026</a>
                <a href="{base}/files/aircraft.txt">Stacje pokładowe 24.08.2026</a>
                <a href="{base}/files/rlok.txt">Wykaz pozwoleń rlok 01.09.2026</a>
                </body></html>"#
            );
            return Reply::ok(html).header("ETag", "\"bip-1\"");
        }
        if request.target == "/files/airport.txt" {
            return Reply::ok(AIRPORT_TXT.as_bytes().to_vec());
        }
        if request.target == "/files/ship.txt" {
            return Reply::ok(SHIP_TXT.as_bytes().to_vec());
        }
        if request.target == "/files/coast.txt" {
            return Reply::ok(COAST_TXT.as_bytes().to_vec());
        }
        if request.target == "/files/aircraft.txt" {
            return Reply::ok(AIRCRAFT_TXT.as_bytes().to_vec());
        }
        if request.target == "/files/rlok.txt" {
            return Reply::ok(RLOK_TXT.as_bytes().to_vec());
        }
        Reply::status(404)
    })
    .await;
    let base = server.base.clone();
    let ctx = context(
        &pool,
        single_attempt_config(&base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_selected(&ctx, &[Source::Airport, Source::Registry]).await;
    assert!(
        reports.iter().all(|report| report.error.is_none()),
        "{reports:?}"
    );
    assert_eq!(server.count_for("/bip"), 2);
    let bip_requests: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|request| request.target == "/bip")
        .collect();
    assert_eq!(bip_requests[1].header("if-none-match"), Some("\"bip-1\""));

    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT source_key, request_key, status FROM fetch_cache \
         WHERE request_key = 'bip:UKE_BIP:page:1'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 1, "Airport and Registry share one cache row");
    assert_eq!(rows[0].0, "AIRPORT");
    assert_eq!(rows[0].2, "NOT_MODIFIED");

    let succeeded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status = 'SUCCEEDED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(succeeded, 5, "airport and four registry documents");

    // A separate BIP client with a fresh in-memory cache still shares the
    // persistent cache row: it gets 304 and maps that to NotModified without a
    // second 200 download.
    let http = HttpClient::new(&single_attempt_config(&base))
        .unwrap()
        .with_pool(pool.clone());
    let client = UkeBipClient::with_page_url(format!("{base}/bip"));
    let outcome = client
        .discover_cached(&http, true)
        .await
        .expect("shared BIP discovery");
    assert!(matches!(
        outcome,
        uke_ingestor::dane::DiscoveryOutcome::NotModified
    ));
    assert_eq!(server.count_for("/bip"), 3);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn discovery_error_records_error_without_false_success(pool: PgPool) {
    fast_budget(&pool).await;
    let server = MockServer::start(|request, _base| {
        if request.target.starts_with("/api/datasets/1070/resources") {
            return Reply::status(500);
        }
        Reply::status(404)
    })
    .await;
    let base = server.base.clone();
    let ctx = context(
        &pool,
        single_attempt_config(&base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_selected(&ctx, &[Source::Rrl]).await;
    assert!(reports[0].error.is_some(), "{reports:?}");
    let (status, _, _, _, next_allowed) = cache_row(&pool, "RRL", "dane:1070:resources:page:1")
        .await
        .expect("discovery error row");
    assert_eq!(status, "ERROR");
    assert!(next_allowed.is_some());
    let succeeded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status = 'SUCCEEDED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(succeeded, 0);

    // Invalid JSON is a discovery parse error and must also record_error.
    sqlx::query("DELETE FROM fetch_cache")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM fetch_budget")
        .execute(&pool)
        .await
        .unwrap();
    let bad_json = MockServer::start(|request, _base| {
        if request.target.starts_with("/api/datasets/1070/resources") {
            return Reply::ok(b"not json".to_vec());
        }
        Reply::status(404)
    })
    .await;
    let http = HttpClient::new(&single_attempt_config(&bad_json.base))
        .unwrap()
        .with_pool(pool.clone());
    let client = DaneClient::with_api_base(http, format!("{}/api", bad_json.base));
    let error = client
        .discover(Source::Rrl, date(2026, 1, 1), None)
        .await
        .expect_err("invalid discovery JSON must fail");
    assert!(matches!(error, IngestError::Http(_)));
    let (status, _, _, _, next_allowed) = cache_row(&pool, "RRL", "dane:1070:resources:page:1")
        .await
        .expect("discovery parse error row");
    assert_eq!(status, "ERROR");
    assert!(next_allowed.is_some());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn plk_index_and_year_page_use_separate_cache_keys(pool: PgPool) {
    fast_budget(&pool).await;
    let server = MockServer::start(|request, base| {
        if request.target == "/plk" {
            if request.header("if-none-match") == Some("\"plk-index-1\"") {
                return Reply::status(304).header("ETag", "\"plk-index-1\"");
            }
            let html = format!(
                r#"<html><body><a href="{base}/plk/regulamin-sieci-2026/2027/">2026/2027</a></body></html>"#
            );
            return Reply::ok(html).header("ETag", "\"plk-index-1\"");
        }
        if request.target == "/plk/regulamin-sieci-2026/2027/" {
            if request.header("if-none-match") == Some("\"plk-year-1\"") {
                return Reply::status(304).header("ETag", "\"plk-year-1\"");
            }
            let html = r#"<html><body>
                <p>Data wydruku: 08.10.2026</p>
                <a href="/files/Regulamin_sieci_2026-2027/ZAL_1_Reg_26-27_v22_publ.xlsx">ZAL_1</a>
                <a href="/files/Regulamin_sieci_2026-2027/ZAL_2.3_Reg_26-27_v7_POL-ANG.xlsx">ZAL_2.3</a>
                </body></html>"#;
            return Reply::ok(html.to_string()).header("ETag", "\"plk-year-1\"");
        }
        Reply::status(404)
    })
    .await;
    let base = server.base.clone();
    let http = HttpClient::new(&single_attempt_config(&base))
        .unwrap()
        .with_pool(pool.clone());
    let client = uke_ingestor::bip::PlkClient::with_page_url(format!("{base}/plk"));
    let outcome = client.discover_cached(&http).await.expect("PLK discovery");
    let uke_ingestor::dane::DiscoveryOutcome::Snapshots(snapshots) = outcome else {
        panic!("expected snapshots");
    };
    assert_eq!(snapshots.len(), 2);
    assert_eq!(server.count_for("/plk/regulamin-sieci-2026/2027/"), 1);

    let (index_status, index_etag, _, _, _) = cache_row(&pool, "PKP", "plk:index")
        .await
        .expect("PLK index cache row");
    assert_eq!(index_status, "OK");
    assert_eq!(index_etag.as_deref(), Some("\"plk-index-1\""));
    let (year_status, year_etag, _, _, _) = cache_row(&pool, "PKP", "plk:year:2026")
        .await
        .expect("PLK year cache row");
    assert_eq!(year_status, "OK");
    assert_eq!(year_etag.as_deref(), Some("\"plk-year-1\""));

    // A fresh client gets 304 for the index and does not fetch the year page
    // again; the pipeline reconstructs snapshots from ingest_runs in that case.
    let http2 = HttpClient::new(&single_attempt_config(&base))
        .unwrap()
        .with_pool(pool.clone());
    let outcome = client.discover_cached(&http2).await.expect("PLK recheck");
    assert!(matches!(
        outcome,
        uke_ingestor::dane::DiscoveryOutcome::NotModified
    ));
    let index_requests = server
        .requests()
        .into_iter()
        .filter(|request| request.target == "/plk")
        .count();
    assert_eq!(index_requests, 2);
    assert_eq!(server.count_for("/plk/regulamin-sieci-2026/2027/"), 1);
    let (index_status, _, _, _, _) = cache_row(&pool, "PKP", "plk:index")
        .await
        .expect("PLK index cache row after 304");
    assert_eq!(index_status, "NOT_MODIFIED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn failed_snapshot_retries_after_discovery_304(pool: PgPool) {
    fast_budget(&pool).await;
    let discovery_calls = Arc::new(AtomicUsize::new(0));
    let file_calls = Arc::new(AtomicUsize::new(0));
    let discovery_handler = Arc::clone(&discovery_calls);
    let file_handler = Arc::clone(&file_calls);
    let server = MockServer::start(move |request, base| {
        if request.target.starts_with("/api/datasets/1070/resources") {
            let call = discovery_handler.fetch_add(1, Ordering::SeqCst);
            if request.header("if-none-match") == Some("\"list-1\"") {
                return Reply::status(304).header("ETag", "\"list-1\"");
            }
            if call == 0 {
                return Reply::ok(dane_json(
                    "2026-09-01",
                    &format!("{base}/files/rrl.zip"),
                    "299",
                ))
                .header("ETag", "\"list-0\"");
            }
            return Reply::ok(dane_json(
                "2026-09-30",
                &format!("{base}/files/rrl.zip"),
                "300",
            ))
            .header("ETag", "\"list-1\"");
        }
        if request.target == "/files/rrl.zip" {
            let call = file_handler.fetch_add(1, Ordering::SeqCst);
            return match call {
                0 => Reply::ok(RRL_ZIP.to_vec()).header("ETag", "\"file-1\""),
                1 => Reply::status(500),
                _ => Reply::ok(RRL_ZIP.to_vec()).header("ETag", "\"file-2\""),
            };
        }
        Reply::status(404)
    })
    .await;
    let base = server.base.clone();

    // Baseline successful snapshot (older date).
    let ctx = context(
        &pool,
        single_attempt_config(&base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_selected(&ctx, &[Source::Rrl]).await;
    assert!(reports[0].error.is_none(), "{reports:?}");

    // Discovery returns a newer snapshot; its download fails after discovery
    // committed the new list validators.
    sqlx::query("UPDATE fetch_budget SET next_allowed_at = NULL WHERE source_key = 'RRL'")
        .execute(&pool)
        .await
        .unwrap();
    let ctx = context(
        &pool,
        single_attempt_config(&base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_selected(&ctx, &[Source::Rrl]).await;
    assert!(reports[0].error.is_some(), "{reports:?}");
    let failed: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status = 'FAILED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(failed, 1);

    // Next run: discovery answers 304 with the same resource-list ETag. The
    // latest attempt is the failed newer snapshot, so it must be retried
    // rather than masked by the older successful snapshot.
    sqlx::query("UPDATE fetch_budget SET next_allowed_at = NULL WHERE source_key = 'RRL'")
        .execute(&pool)
        .await
        .unwrap();
    let ctx = context(
        &pool,
        single_attempt_config(&base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_selected(&ctx, &[Source::Rrl]).await;
    assert!(reports[0].error.is_none(), "{reports:?}");
    assert!(
        reports[0].rows_read > 0,
        "the failed newer snapshot must be retried: {reports:?}"
    );
    assert_eq!(file_calls.load(Ordering::SeqCst), 3);
    assert_eq!(server.count_for("/api/datasets/1070/resources"), 3);
    let discovery_requests: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|request| request.target.starts_with("/api/datasets/1070/resources"))
        .collect();
    assert_eq!(
        discovery_requests[2].header("if-none-match"),
        Some("\"list-1\"")
    );
    let succeeded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status = 'SUCCEEDED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(succeeded, 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn snapshot_and_force_snapshot_reconstruct_old_dates_after_304(pool: PgPool) {
    fast_budget(&pool).await;
    let list_calls = Arc::new(AtomicUsize::new(0));
    let old_file_calls = Arc::new(AtomicUsize::new(0));
    let list_handler = Arc::clone(&list_calls);
    let old_file_handler = Arc::clone(&old_file_calls);
    let server = MockServer::start(move |request, base| {
        if request.target.starts_with("/api/datasets/1070/resources") {
            let call = list_handler.fetch_add(1, Ordering::SeqCst);
            if request.header("if-none-match") == Some("\"list-2\"") {
                return Reply::status(304).header("ETag", "\"list-2\"");
            }
            if call == 0 {
                return Reply::ok(dane_json(
                    "2026-08-01",
                    &format!("{base}/files/old.zip"),
                    "200",
                ))
                .header("ETag", "\"list-1\"");
            }
            return Reply::ok(dane_json(
                "2026-09-01",
                &format!("{base}/files/new.zip"),
                "300",
            ))
            .header("ETag", "\"list-2\"");
        }
        if request.target == "/files/old.zip" {
            let call = old_file_handler.fetch_add(1, Ordering::SeqCst);
            if request.header("if-none-match") == Some("\"old-1\"") {
                return Reply::status(304).header("ETag", "\"old-1\"");
            }
            let etag = if call == 0 { "\"old-1\"" } else { "\"old-2\"" };
            return Reply::ok(RRL_ZIP.to_vec()).header("ETag", etag);
        }
        if request.target == "/files/new.zip" {
            return Reply::ok(RRL_REMOVED_ZIP.to_vec()).header("ETag", "\"new-1\"");
        }
        Reply::status(404)
    })
    .await;
    let base = server.base.clone();

    for options in [RunOptions::default(), RunOptions::default()] {
        let ctx = context(
            &pool,
            single_attempt_config(&base),
            options,
            Some(memory_store()),
        );
        let reports = run_selected(&ctx, &[Source::Rrl]).await;
        assert!(reports[0].error.is_none(), "{reports:?}");
    }
    assert_eq!(old_file_calls.load(Ordering::SeqCst), 1);

    // Discovery is now unchanged (304). A non-force --snapshot backfill of
    // the older date is still reconstructed and skipped as already ingested.
    let ctx = context(
        &pool,
        single_attempt_config(&base),
        RunOptions {
            snapshot: Some(date(2026, 8, 1)),
            ..RunOptions::default()
        },
        Some(memory_store()),
    );
    let reports = run_selected(&ctx, &[Source::Rrl]).await;
    assert!(reports[0].error.is_none(), "{reports:?}");
    assert_eq!(
        reports[0].snapshots, 1,
        "old snapshot date must survive 304 reconstruction: {reports:?}"
    );
    assert_eq!(
        reports[0].rows_read, 0,
        "already successful snapshot is skipped"
    );
    assert_eq!(old_file_calls.load(Ordering::SeqCst), 1);

    // --force --snapshot on the old date re-downloads and re-ingests it even
    // though discovery is 304.
    let ctx = context(
        &pool,
        single_attempt_config(&base),
        RunOptions {
            snapshot: Some(date(2026, 8, 1)),
            force: true,
            ..RunOptions::default()
        },
        Some(memory_store()),
    );
    let reports = run_selected(&ctx, &[Source::Rrl]).await;
    assert!(reports[0].error.is_none(), "{reports:?}");
    assert!(reports[0].rows_read > 0, "{reports:?}");
    assert_eq!(old_file_calls.load(Ordering::SeqCst), 3);
    let succeeded_old: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ingest_runs WHERE status = 'SUCCEEDED' \
         AND snapshot_date = DATE '2026-08-01'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(succeeded_old, 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn errors_and_ingest_runs_do_not_leak_query_tokens(pool: PgPool) {
    fast_budget(&pool).await;
    let secret = "supersecret";

    // Body read failure: declared Content-Length is larger than the body.
    let server = MockServer::start(|request, _base| {
        if request.target.starts_with("/files/truncated") {
            return Reply::ok(b"short".to_vec()).declared_len(100);
        }
        Reply::status(404)
    })
    .await;
    let url = format!("{}/files/truncated?token={secret}", server.base);
    let ctx = context(
        &pool,
        single_attempt_config(&server.base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_snapshots(
        &ctx,
        vec![snapshot(Source::Rrl, "1070", date(2026, 9, 30), &url)],
    )
    .await
    .unwrap();
    let report_error = reports[0].error.as_deref().expect("body error");
    assert!(
        !report_error.contains(secret) && !report_error.contains("token="),
        "report leaked secret URL: {report_error}"
    );
    let ingest_error: Option<String> =
        sqlx::query_scalar("SELECT error FROM ingest_runs ORDER BY id DESC LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    let ingest_error = ingest_error.expect("failed run error");
    assert!(
        !ingest_error.contains(secret) && !ingest_error.contains("token="),
        "ingest_runs.error leaked secret URL: {ingest_error}"
    );
    let cache_messages: Vec<String> = sqlx::query_scalar("SELECT status FROM fetch_cache")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(!cache_messages.iter().any(|status| status.contains(secret)));

    // Transport failure with a token-bearing URL.
    sqlx::query("DELETE FROM fetch_cache")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM fetch_budget")
        .execute(&pool)
        .await
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let refused_url = format!("http://127.0.0.1:{port}/files/refused?token={secret}");
    let ctx = context(
        &pool,
        single_attempt_config("http://127.0.0.1:1"),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_snapshots(
        &ctx,
        vec![snapshot(
            Source::Rrl,
            "1070",
            date(2026, 9, 30),
            &refused_url,
        )],
    )
    .await
    .unwrap();
    let report_error = reports[0].error.as_deref().expect("transport error");
    assert!(
        !report_error.contains(secret) && !report_error.contains("token="),
        "report leaked secret URL: {report_error}"
    );
    let ingest_error: Option<String> =
        sqlx::query_scalar("SELECT error FROM ingest_runs ORDER BY id DESC LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    let ingest_error = ingest_error.expect("failed transport run error");
    assert!(
        !ingest_error.contains(secret) && !ingest_error.contains("token="),
        "ingest_runs.error leaked secret URL: {ingest_error}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn retry_after_delays_retry_and_long_gate_skips_retry(pool: PgPool) {
    fast_budget(&pool).await;

    // Short Retry-After (2 s) is honored instead of the 1 s exponential
    // backoff; each attempt reserves its own budget unit.
    let calls = Arc::new(AtomicUsize::new(0));
    let handler_calls = Arc::clone(&calls);
    let server = MockServer::start(move |request, _base| {
        if request.target == "/files/retry" {
            let call = handler_calls.fetch_add(1, Ordering::SeqCst);
            if call == 0 {
                return Reply::status(429).header("Retry-After", "2");
            }
            return Reply::ok(RRL_ZIP.to_vec()).header("ETag", "\"retry-ok\"");
        }
        Reply::status(404)
    })
    .await;
    let url = format!("{}/files/retry", server.base);
    let ctx = context(
        &pool,
        config(&server.base, 5, 1),
        RunOptions::default(),
        Some(memory_store()),
    );
    let started = Instant::now();
    let reports = run_snapshots(
        &ctx,
        vec![snapshot(Source::Rrl, "1070", date(2026, 9, 30), &url)],
    )
    .await
    .unwrap();
    let elapsed = started.elapsed();
    assert!(reports[0].error.is_none(), "{reports:?}");
    assert!(
        elapsed >= Duration::from_millis(1800),
        "Retry-After: 2 must delay retry beyond 1s backoff, took {elapsed:?}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'RRL'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 2, "retry must reserve a second budget unit");

    // Long Retry-After (120 s) must not retry immediately inside the run; it
    // records a rate-limit gate and exits without a 120 s sleep.
    sqlx::query("DELETE FROM fetch_cache")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM fetch_budget")
        .execute(&pool)
        .await
        .unwrap();
    let long_calls = Arc::new(AtomicUsize::new(0));
    let long_handler = Arc::clone(&long_calls);
    let long_server = MockServer::start(move |request, _base| {
        if request.target == "/files/long" {
            long_handler.fetch_add(1, Ordering::SeqCst);
            return Reply::status(429).header("Retry-After", "120");
        }
        Reply::status(404)
    })
    .await;
    let long_url = format!("{}/files/long", long_server.base);
    let ctx = context(
        &pool,
        config(&long_server.base, 5, 2),
        RunOptions::default(),
        Some(memory_store()),
    );
    let started = Instant::now();
    let reports = run_snapshots(
        &ctx,
        vec![snapshot(Source::Rrl, "1070", date(2026, 9, 30), &long_url)],
    )
    .await
    .unwrap();
    let elapsed = started.elapsed();
    assert!(reports[0].error.is_some(), "{reports:?}");
    assert!(
        elapsed < Duration::from_secs(60),
        "long Retry-After must not sleep ~120s inside retries, took {elapsed:?}"
    );
    assert_eq!(
        long_calls.load(Ordering::SeqCst),
        1,
        "long Retry-After must gate instead of retrying immediately"
    );
    let key = format!(
        "uke:RRL:1070:resource:{}",
        &sha256_hex(long_url.as_bytes())[..16]
    );
    let (status, _, _, _, next_allowed) =
        cache_row(&pool, "RRL", &key).await.expect("rate limit row");
    assert_eq!(status, "RATE_LIMITED");
    let next_allowed = next_allowed.expect("rate-limit gate");
    assert!(
        (next_allowed - Utc::now()).num_seconds() > 100,
        "Retry-After gate must be ~120s"
    );
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'RRL'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn unchanged_200_download_skips_run_and_store_and_changed_200_imports(pool: PgPool) {
    fast_budget(&pool).await;
    let file_calls = Arc::new(AtomicUsize::new(0));
    let changed = Arc::new(AtomicBool::new(false));
    let calls_handler = Arc::clone(&file_calls);
    let changed_handler = Arc::clone(&changed);
    let server = MockServer::start(move |request, _base| {
        if request.target == "/files/rrl.zip" {
            calls_handler.fetch_add(1, Ordering::SeqCst);
            let body = if changed_handler.load(Ordering::SeqCst) {
                RRL_REMOVED_ZIP.to_vec()
            } else {
                RRL_ZIP.to_vec()
            };
            // No ETag/Last-Modified and no conditional handling: every request
            // is a plain 200 with the body.
            return Reply::ok(body);
        }
        Reply::status(404)
    })
    .await;
    let base = server.base.clone();
    let url = format!("{base}/files/rrl.zip");
    let download_key = format!(
        "uke:RRL:1070:resource:{}",
        &sha256_hex(url.as_bytes())[..16]
    );

    // First successful ingest.
    let ctx = context(
        &pool,
        single_attempt_config(&base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_snapshots(
        &ctx,
        vec![snapshot(Source::Rrl, "1070", date(2026, 9, 30), &url)],
    )
    .await
    .unwrap();
    assert!(reports[0].error.is_none(), "{reports:?}");
    assert!(reports[0].rows_read > 0, "{reports:?}");
    assert_eq!(file_calls.load(Ordering::SeqCst), 1);
    let (status, _, _, first_hash, _) = cache_row(&pool, "RRL", &download_key)
        .await
        .expect("first download cache row");
    assert_eq!(status, "OK");
    assert_eq!(first_hash.as_deref(), Some(sha256_hex(RRL_ZIP).as_str()));

    // A new snapshot date with byte-identical 200 content must be skipped by
    // the cached content hash: no ingest_runs row and no new domain writes.
    let ctx = context(
        &pool,
        single_attempt_config(&base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_snapshots(
        &ctx,
        vec![snapshot(Source::Rrl, "1070", date(2026, 10, 1), &url)],
    )
    .await
    .unwrap();
    assert!(reports[0].error.is_none(), "{reports:?}");
    assert_eq!(reports[0].rows_read, 0, "unchanged 200 must not be parsed");
    assert_eq!(file_calls.load(Ordering::SeqCst), 2);
    let (status, _, _, unchanged_hash, _) = cache_row(&pool, "RRL", &download_key)
        .await
        .expect("unchanged download cache row");
    assert_eq!(status, "NOT_MODIFIED");
    assert_eq!(unchanged_hash, first_hash);
    let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM ingest_runs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(runs, 1, "unchanged 200 must not create a new ingest run");
    let history: i64 = sqlx::query_scalar("SELECT count(*) FROM station_history")
        .fetch_one(&pool)
        .await
        .unwrap();
    let history_after_skip = history;

    // Changed 200 content still imports normally.
    changed.store(true, Ordering::SeqCst);
    let ctx = context(
        &pool,
        single_attempt_config(&base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_snapshots(
        &ctx,
        vec![snapshot(Source::Rrl, "1070", date(2026, 10, 2), &url)],
    )
    .await
    .unwrap();
    assert!(reports[0].error.is_none(), "{reports:?}");
    assert!(reports[0].rows_read > 0, "{reports:?}");
    assert_eq!(file_calls.load(Ordering::SeqCst), 3);
    let (status, _, _, changed_hash, _) = cache_row(&pool, "RRL", &download_key)
        .await
        .expect("changed download cache row");
    assert_eq!(status, "OK");
    assert_eq!(
        changed_hash.as_deref(),
        Some(sha256_hex(RRL_REMOVED_ZIP).as_str())
    );
    let succeeded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status = 'SUCCEEDED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(succeeded, 2);
    let history: i64 = sqlx::query_scalar("SELECT count(*) FROM station_history")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(
        history > history_after_skip,
        "changed content rewrites domain rows"
    );

    // --force explicitly re-ingests even when the 200 hash is unchanged.
    let ctx = context(
        &pool,
        single_attempt_config(&base),
        RunOptions {
            force: true,
            ..RunOptions::default()
        },
        Some(memory_store()),
    );
    let reports = run_snapshots(
        &ctx,
        vec![snapshot(Source::Rrl, "1070", date(2026, 10, 3), &url)],
    )
    .await
    .unwrap();
    assert!(reports[0].error.is_none(), "{reports:?}");
    assert!(reports[0].rows_read > 0, "{reports:?}");
    assert_eq!(file_calls.load(Ordering::SeqCst), 4);
    let succeeded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status = 'SUCCEEDED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(succeeded, 3);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn unchanged_200_discovery_does_not_download_snapshot_again(pool: PgPool) {
    fast_budget(&pool).await;
    let list_calls = Arc::new(AtomicUsize::new(0));
    let file_calls = Arc::new(AtomicUsize::new(0));
    let list_handler = Arc::clone(&list_calls);
    let file_handler = Arc::clone(&file_calls);
    let server = MockServer::start(move |request, base| {
        if request.target.starts_with("/api/datasets/1070/resources") {
            list_handler.fetch_add(1, Ordering::SeqCst);
            // Plain 200 list JSON with no validators every time.
            return Reply::ok(dane_json(
                "2026-09-30",
                &format!("{base}/files/rrl.zip"),
                "300",
            ));
        }
        if request.target == "/files/rrl.zip" {
            file_handler.fetch_add(1, Ordering::SeqCst);
            return Reply::ok(RRL_ZIP.to_vec());
        }
        Reply::status(404)
    })
    .await;
    let base = server.base.clone();

    let first = context(
        &pool,
        single_attempt_config(&base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_selected(&first, &[Source::Rrl]).await;
    assert!(reports[0].error.is_none(), "{reports:?}");
    assert!(reports[0].rows_read > 0, "{reports:?}");
    assert_eq!(list_calls.load(Ordering::SeqCst), 1);
    assert_eq!(file_calls.load(Ordering::SeqCst), 1);

    let second = context(
        &pool,
        single_attempt_config(&base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_selected(&second, &[Source::Rrl]).await;
    assert!(reports[0].error.is_none(), "{reports:?}");
    assert_eq!(reports[0].rows_read, 0, "{reports:?}");
    assert_eq!(list_calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        file_calls.load(Ordering::SeqCst),
        1,
        "unchanged 200 discovery must not trigger another snapshot download"
    );
    let (status, _, _, hash, _) = cache_row(&pool, "RRL", "dane:1070:resources:page:1")
        .await
        .expect("discovery cache row");
    assert_eq!(status, "NOT_MODIFIED");
    assert_eq!(hash.as_deref().map(str::len), Some(64));
    let succeeded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status = 'SUCCEEDED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(succeeded, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn null_catalog_interval_uses_explicit_per_request_budget(pool: PgPool) {
    let server = MockServer::start(|_request, _base| Reply::ok(RRL_ZIP.to_vec())).await;
    let url = format!("{}/files/test.zip", server.base);
    sqlx::query("DELETE FROM fetch_budget WHERE source_key = 'RRL'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE source_catalog SET refresh_interval_secs = NULL, daily_budget = 5 WHERE key = 'RRL'",
    )
    .execute(&pool)
    .await
    .unwrap();

    let http = HttpClient::new(&single_attempt_config(&server.base))
        .unwrap()
        .with_pool(pool.clone());
    for key in ["test:per-request:a", "test:per-request:b"] {
        let outcome = http
            .get_cached_bytes("RRL", key, &url, false)
            .await
            .expect("per-request budget allows sequential requests");
        assert!(matches!(outcome, CachedBytes::Modified { .. }));
    }
    let (min_interval, used): (i32, i64) = sqlx::query_as(
        "SELECT min_interval_secs, used_today FROM fetch_budget WHERE source_key = 'RRL'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        min_interval, 0,
        "NULL catalog interval intentionally initializes per-request budget"
    );
    assert_eq!(used, 2, "each request reserves one budget unit");

    // Non-NULL catalog intervals are left to fetch_runtime's catalog/default
    // initialization instead of being overridden to zero.
    sqlx::query("DELETE FROM fetch_budget WHERE source_key = 'RRL'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE source_catalog SET refresh_interval_secs = 60, daily_budget = 5 WHERE key = 'RRL'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let outcome = http
        .get_cached_bytes("RRL", "test:catalog:interval", &url, false)
        .await
        .expect("first catalog-interval request is allowed");
    assert!(matches!(outcome, CachedBytes::Modified { .. }));
    let min_interval: i32 =
        sqlx::query_scalar("SELECT min_interval_secs FROM fetch_budget WHERE source_key = 'RRL'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(min_interval, 60);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn unexpected_304_on_unconditional_discovery_records_error(pool: PgPool) {
    fast_budget(&pool).await;
    let server = MockServer::start(|request, _base| {
        if request.target == "/bip" {
            assert!(
                request.header("if-none-match").is_none(),
                "unconditional discovery must not send validators"
            );
            return Reply::status(304);
        }
        Reply::status(404)
    })
    .await;
    let base = server.base.clone();
    let http = HttpClient::new(&single_attempt_config(&base))
        .unwrap()
        .with_pool(pool.clone());
    let client = UkeBipClient::with_page_url(format!("{base}/bip"));
    let error = client
        .discover_fresh(&http)
        .await
        .expect_err("unconditional 304 must fail");
    let message = error.to_string();
    assert!(message.contains("304"), "unexpected error: {message}");
    let (status, _, _, _, next_allowed) = cache_row(&pool, "AIRPORT", "bip:UKE_BIP:page:1")
        .await
        .expect("unconditional discovery cache row");
    assert_eq!(status, "ERROR");
    assert!(next_allowed.is_some(), "unexpected 304 must gate retries");
    let last_error: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM source_freshness WHERE source_key = 'AIRPORT'")
            .fetch_one(&pool)
            .await
            .expect("source freshness error");
    assert_eq!(
        last_error.as_deref(),
        Some("unexpected HTTP 304 to unconditional request")
    );
    assert_eq!(server.count_for("/bip"), 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn failed_old_snapshot_backfill_does_not_mask_newest_after_304(pool: PgPool) {
    fast_budget(&pool).await;
    let server = MockServer::start(|request, base| {
        if request.target.starts_with("/api/datasets/1070/resources") {
            if request.header("if-none-match") == Some("\"list-1\"") {
                return Reply::status(304).header("ETag", "\"list-1\"");
            }
            return Reply::status(500);
        }
        if request.target == "/files/new.zip" {
            return Reply::ok(RRL_ZIP.to_vec()).header("ETag", "\"new-file\"");
        }
        if request.target == "/files/old.zip" {
            // Reconstructing the stale old date would hit this path.
            return Reply::ok(RRL_ZIP.to_vec()).header("ETag", "\"old-file\"");
        }
        let _ = base;
        Reply::status(404)
    })
    .await;
    let base = server.base.clone();

    let writer = DbWriter::new(pool.clone());
    let new_snapshot = snapshot(
        Source::Rrl,
        "1070",
        date(2026, 9, 30),
        &format!("{base}/files/new.zip"),
    );
    let old_snapshot = snapshot(
        Source::Rrl,
        "1070",
        date(2026, 8, 1),
        &format!("{base}/files/old.zip"),
    );
    let new_id = writer.start_run(&new_snapshot).await.expect("new run");
    writer.fail_run(new_id, "download failed").await.unwrap();
    let old_id = writer.start_run(&old_snapshot).await.expect("old run");
    writer.fail_run(old_id, "backfill failed").await.unwrap();
    sqlx::query("UPDATE ingest_runs SET started_at = now() + interval '1 minute' WHERE id = $1")
        .bind(old_id)
        .execute(&pool)
        .await
        .unwrap();

    // Seed a discovery cache row with validators so the next run gets a 304
    // and reconstructs candidates from ingest_runs.
    fetch_runtime::record_success(
        &pool,
        "RRL",
        "dane:1070:resources:page:1",
        Utc::now(),
        Some("\"list-1\""),
        None,
        &sha256_hex(b"list"),
    )
    .await
    .expect("seed discovery cache");

    let ctx = context(
        &pool,
        single_attempt_config(&base),
        RunOptions::default(),
        Some(memory_store()),
    );
    let reports = run_selected(&ctx, &[Source::Rrl]).await;
    assert!(reports[0].error.is_none(), "{reports:?}");
    assert!(
        reports[0].rows_read > 0,
        "the newest failed snapshot must be retried: {reports:?}"
    );
    assert_eq!(server.count_for("/files/new.zip"), 1);
    assert_eq!(
        server.count_for("/files/old.zip"),
        0,
        "a later failed old-date backfill must not mask the newer snapshot"
    );
    let succeeded_new: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ingest_runs \
         WHERE snapshot_date = DATE '2026-09-30' AND status = 'SUCCEEDED'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(succeeded_new, 1);
}
