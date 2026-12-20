//! Cache/budget/presigned hardening tests for `live-workers`.
//!
//! The ignored tests run against local mock HTTP servers and a migrated
//! PostGIS database (via `sqlx::test`). No test connects to a real upstream.
//! Run with:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!   cargo test -p live-workers --test cache_hardening -- --ignored`

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use uuid::Uuid;

use live_workers::RunStats;
use live_workers::config::Config;
use live_workers::context::WorkerContext;
use live_workers::sources::sondehub::{self, PresignedLimiter};
use live_workers::sources::{brandmeister, fm_poland, mesh, web_sdr};

const MESHTASTIC_FIXTURE: &str = include_str!("fixtures/meshtastic_samples.json");

struct MockResponse {
    status: &'static str,
    headers: Vec<(&'static str, String)>,
    body: String,
    delay: Duration,
}

impl MockResponse {
    fn new(status: &'static str, body: impl Into<String>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: body.into(),
            delay: Duration::ZERO,
        }
    }

    fn header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
}

fn json_ok(etag: &str, body: &str) -> MockResponse {
    MockResponse::new("200 OK", body)
        .header("Content-Type", "application/json")
        .header("ETag", etag)
}

fn not_modified(etag: &str) -> MockResponse {
    MockResponse::new("304 Not Modified", "").header("ETag", etag)
}

fn http_500() -> MockResponse {
    MockResponse::new("500 Internal Server Error", "upstream down")
        .header("Content-Type", "application/json")
        .header("Retry-After", "0")
}

/// Serve one fixed response per accepted connection and capture request heads.
async fn serve(responses: Vec<MockResponse>) -> (String, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock HTTP server");
    let address = listener.local_addr().expect("mock address");
    let task = tokio::spawn(async move {
        let mut requests = Vec::new();
        for response in responses {
            let (mut stream, _) = listener.accept().await.expect("accept request");
            let mut buffer = vec![0_u8; 8192];
            let read = stream.read(&mut buffer).await.expect("read request");
            requests.push(String::from_utf8_lossy(&buffer[..read]).into_owned());
            if !response.delay.is_zero() {
                tokio::time::sleep(response.delay).await;
            }
            let mut head = format!(
                "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                response.status,
                response.body.len()
            );
            for (name, value) in &response.headers {
                head.push_str(&format!("{name}: {value}\r\n"));
            }
            head.push_str("\r\n");
            let _ = stream.write_all(head.as_bytes()).await;
            let _ = stream.write_all(response.body.as_bytes()).await;
            let _ = stream.flush().await;
            let _ = stream.shutdown().await;
        }
        requests
    });
    (format!("http://{address}"), task)
}

async fn finish_requests(handle: JoinHandle<Vec<String>>) -> Vec<String> {
    tokio::time::timeout(Duration::from_secs(5), handle)
        .await
        .expect("mock server completed")
        .expect("mock server task")
}

fn config(overrides: &[(&str, &str)]) -> Config {
    let overrides: Vec<(String, String)> = overrides
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect();
    Config::from_lookup(move |key| {
        overrides
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
    })
    .expect("test config")
}

fn context(pool: PgPool, config: Config) -> WorkerContext {
    WorkerContext::new(pool, Arc::new(config)).expect("worker context")
}

async fn configure_source(pool: &PgPool, key: &str, refresh_interval_secs: i32, daily_budget: i32) {
    let updated = sqlx::query(
        "UPDATE source_catalog
         SET refresh_interval_secs = $2, daily_budget = $3
         WHERE key = $1",
    )
    .bind(key)
    .bind(refresh_interval_secs)
    .bind(daily_budget)
    .execute(pool)
    .await
    .expect("update source catalog")
    .rows_affected();
    assert_eq!(updated, 1, "source {key} must exist in source_catalog");
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn brandmeister_body() -> String {
    let recent = Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
    serde_json::json!([
        {
            "id": "110123",
            "callsign": "SP5ABC",
            "tx": "439.375",
            "rx": "431.775",
            "lat": 52.2297,
            "lng": 21.0122,
            "city": "Warszawa",
            "last_seen": recent
        }
    ])
    .to_string()
}

fn fm_poland_body() -> String {
    serde_json::json!({
        "nodes": {
            "HF2K": {
                "LAT": "54.16",
                "LONG": "19.41",
                "TXFREQ": "145.25",
                "RXFREQ": "145.25",
                "Mode": "WIDE FM",
                "Type": "3",
                "Location": "Elbląg"
            }
        }
    })
    .to_string()
}

fn large_meshtastic_body(changed: bool) -> String {
    let fixture: Value =
        serde_json::from_str(MESHTASTIC_FIXTURE).expect("Meshtastic fixture parses");
    let base = fixture["samples"][0]["raw"].clone();
    let now = Utc::now().timestamp();
    let mut root = Map::new();
    for index in 1..=1000_u32 {
        let mut node = base.clone();
        node["longName"] = Value::from(if changed && index == 1 {
            "Changed 1".to_string()
        } else {
            format!("Node {index}")
        });
        node["shortName"] = Value::from(format!("N{index:03}"));
        node["lastMapReport"] = Value::from(now - 60);
        node["seenBy"] = Value::from(
            std::iter::once(("msh/PL/2/map/".to_string(), Value::from(now - 60)))
                .collect::<Map<String, Value>>(),
        );
        node["latitude"] = Value::from(520_000_000 + i64::from(index) * 100);
        node["longitude"] = Value::from(210_000_000 + i64::from(index) * 100);
        root.insert(index.to_string(), node);
    }
    Value::Object(root).to_string()
}

type CacheRow = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<DateTime<Utc>>,
);

#[derive(Clone, Copy, Debug)]
enum RepeaterCase {
    Brandmeister,
    FmPoland,
}

impl RepeaterCase {
    fn source_key(self) -> &'static str {
        match self {
            Self::Brandmeister => "BRANDMEISTER",
            Self::FmPoland => "FM_POLAND",
        }
    }

    fn request_key(self) -> &'static str {
        match self {
            Self::Brandmeister => brandmeister::REQUEST_KEY,
            Self::FmPoland => fm_poland::REQUEST_KEY,
        }
    }

    fn main_source_id(self) -> &'static str {
        match self {
            Self::Brandmeister => "110123",
            Self::FmPoland => "HF2K",
        }
    }

    fn body1(self) -> String {
        match self {
            Self::Brandmeister => brandmeister_body(),
            Self::FmPoland => fm_poland_body(),
        }
    }

    fn body2(self) -> String {
        match self {
            Self::Brandmeister => brandmeister_body().replace("439.375", "439.400"),
            Self::FmPoland => fm_poland_body().replace("145.25", "145.30"),
        }
    }

    fn config(self, base: &str) -> Config {
        match self {
            Self::Brandmeister => config(&[("LIVE_BRANDMEISTER_URL", base)]),
            Self::FmPoland => config(&[
                ("LIVE_FM_POLAND_URL", base),
                ("FM_POLAND_ALLOW_INSECURE_HTTP", "true"),
            ]),
        }
    }

    async fn run(self, ctx: &WorkerContext) -> anyhow::Result<RunStats> {
        match self {
            Self::Brandmeister => brandmeister::run_once(ctx).await,
            Self::FmPoland => fm_poland::run_once(ctx).await,
        }
    }
}

async fn exercise_identical_repeater_body_skip(pool: &PgPool, case: RepeaterCase) {
    let source = case.source_key();
    let key = case.request_key();
    configure_source(pool, source, 0, 10).await;
    let body1 = case.body1();
    let body2 = case.body2();
    let hash1 = sha256_hex(body1.as_bytes());
    assert_ne!(hash1, sha256_hex(body2.as_bytes()));
    let (base, server) = serve(vec![
        json_ok("\"v1\"", &body1),
        json_ok("\"v1\"", &body1),
        json_ok("\"v2\"", &body2),
    ])
    .await;
    let ctx = context(pool.clone(), case.config(base.as_str()));

    let stats = case.run(&ctx).await.expect("first poll");
    assert_eq!(
        stats,
        RunStats {
            seen: 1,
            changed: 1
        },
        "{case:?}: first poll inserts"
    );
    let (status, etag, _, hash, next_allowed) = fetch_cache_row(pool, source, key)
        .await
        .expect("cache row after first poll");
    assert_eq!(status, "OK", "{case:?}");
    assert_eq!(etag.as_deref(), Some("\"v1\""), "{case:?}");
    assert_eq!(hash.as_deref(), Some(hash1.as_str()), "{case:?}");
    assert_eq!(next_allowed, None, "{case:?}");

    // An absent row must stay ONLINE when the next 200 body is identical.
    sqlx::query(
        "INSERT INTO live_repeaters (source_type, source_id, status, row_hash)
         VALUES ($1, 'absent-row', 'ONLINE', repeat('c', 64))",
    )
    .bind(source)
    .execute(pool)
    .await
    .expect("absent row");
    let freshness_before: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT last_success_at FROM source_freshness WHERE source_key = $1")
            .bind(source)
            .fetch_one(pool)
            .await
            .expect("freshness before");
    tokio::time::sleep(Duration::from_millis(10)).await;

    let stats = case.run(&ctx).await.expect("identical 200 poll");
    assert_eq!(
        stats,
        RunStats::default(),
        "{case:?}: identical 200 body must skip parse/reconcile/upsert"
    );
    let (status, etag, _, hash, next_allowed) = fetch_cache_row(pool, source, key)
        .await
        .expect("cache row after identical 200");
    assert_eq!(status, "NOT_MODIFIED", "{case:?}");
    assert_eq!(etag.as_deref(), Some("\"v1\""), "{case:?}");
    assert_eq!(hash.as_deref(), Some(hash1.as_str()), "{case:?}");
    assert_eq!(next_allowed, None, "{case:?}");
    let absent_status: String = sqlx::query_scalar(
        "SELECT status FROM live_repeaters
         WHERE source_type = $1 AND source_id = 'absent-row'",
    )
    .bind(source)
    .fetch_one(pool)
    .await
    .expect("absent row after identical 200");
    assert_eq!(
        absent_status, "ONLINE",
        "{case:?}: identical 200 must not reconcile absent rows offline"
    );
    let freshness_after: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT last_success_at FROM source_freshness WHERE source_key = $1")
            .bind(source)
            .fetch_one(pool)
            .await
            .expect("freshness after");
    assert!(
        freshness_after > freshness_before,
        "{case:?}: identical 200 must refresh source_freshness ({freshness_before:?} -> {freshness_after:?})"
    );
    let live_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM live_repeaters
         WHERE source_type = $1 AND source_id = $2 AND status = 'ONLINE'",
    )
    .bind(source)
    .bind(case.main_source_id())
    .fetch_one(pool)
    .await
    .expect("main repeater row");
    assert_eq!(live_count, 1, "{case:?}: previous data preserved");

    // A genuinely changed 200 body still parses, reconciles, and records OK.
    let stats = case.run(&ctx).await.expect("changed 200 poll");
    assert_eq!(stats.seen, 1, "{case:?}");
    assert!(stats.changed >= 1, "{case:?}: changed body reconciles");
    let (status, etag, _, hash, next_allowed) = fetch_cache_row(pool, source, key)
        .await
        .expect("cache row after changed 200");
    assert_eq!(status, "OK", "{case:?}");
    assert_eq!(etag.as_deref(), Some("\"v2\""), "{case:?}");
    let hash2 = hash.expect("changed hash");
    assert_eq!(hash2.len(), 64, "{case:?}");
    assert_ne!(hash2, hash1, "{case:?}");
    assert_eq!(next_allowed, None, "{case:?}");
    let absent_status: String = sqlx::query_scalar(
        "SELECT status FROM live_repeaters
         WHERE source_type = $1 AND source_id = 'absent-row'",
    )
    .bind(source)
    .fetch_one(pool)
    .await
    .expect("absent row after changed 200");
    assert_eq!(
        absent_status, "OFFLINE",
        "{case:?}: changed 200 must reconcile absent rows offline"
    );

    let requests = finish_requests(server).await;
    assert_eq!(requests.len(), 3, "{case:?}");
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("if-none-match: \"v1\""),
        "{case:?}: identical 200 request must be conditional: {}",
        requests[1]
    );
}

async fn fetch_cache_row(pool: &PgPool, source: &str, request_key: &str) -> Option<CacheRow> {
    sqlx::query_as(
        "SELECT status, etag, last_modified, content_sha256, next_allowed_at
         FROM fetch_cache
         WHERE source_key = $1 AND request_key = $2",
    )
    .bind(source)
    .bind(request_key)
    .fetch_optional(pool)
    .await
    .expect("fetch_cache row")
}

#[test]
fn stable_cache_keys_are_redacted_aliases() {
    assert_eq!(brandmeister::REQUEST_KEY, "brandmeister:device:v2");
    assert_eq!(fm_poland::REQUEST_KEY, "fmpoland:api");
    assert_eq!(mesh::REQUEST_KEY_MESHTASTIC, "meshtastic:nodes");
    assert_eq!(mesh::REQUEST_KEY_MESHCORE, "meshcore:nodes");
    let id = Uuid::new_v4();
    assert_eq!(web_sdr::request_key(id), format!("websdr:{id}"));
    for key in [
        brandmeister::REQUEST_KEY,
        fm_poland::REQUEST_KEY,
        mesh::REQUEST_KEY_MESHTASTIC,
        mesh::REQUEST_KEY_MESHCORE,
    ] {
        assert!(!key.contains("://"), "{key}");
        assert!(!key.contains('?'), "{key}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn brandmeister_identical_200_body_skips_reconcile_and_changed_body_reconciles(pool: PgPool) {
    exercise_identical_repeater_body_skip(&pool, RepeaterCase::Brandmeister).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn fm_poland_identical_200_body_skips_reconcile_and_changed_body_reconciles(pool: PgPool) {
    exercise_identical_repeater_body_skip(&pool, RepeaterCase::FmPoland).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn brandmeister_uses_conditional_get_cache_and_budget(pool: PgPool) {
    configure_source(&pool, "BRANDMEISTER", 0, 10).await;
    let body = brandmeister_body();
    let (base, server) = serve(vec![
        json_ok("\"bm-v1\"", &body),
        not_modified("\"bm-v1\""),
        http_500(),
    ])
    .await;
    let ctx = context(
        pool.clone(),
        config(&[("LIVE_BRANDMEISTER_URL", base.as_str())]),
    );

    let stats = brandmeister::run_once(&ctx).await.expect("first poll");
    assert_eq!(
        stats,
        RunStats {
            seen: 1,
            changed: 1
        }
    );
    let (status, etag, last_modified, hash, next_allowed) =
        fetch_cache_row(&pool, "BRANDMEISTER", "brandmeister:device:v2")
            .await
            .expect("cache row");
    assert_eq!(status, "OK");
    assert_eq!(etag.as_deref(), Some("\"bm-v1\""));
    assert_eq!(last_modified, None);
    assert_eq!(hash.as_deref().map(str::len), Some(64));
    assert_eq!(next_allowed, None);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM fetch_cache WHERE request_key LIKE '%http%'"
        )
        .fetch_one(&pool)
        .await
        .expect("redacted key check"),
        0
    );
    let first_hash = hash.expect("content hash");

    // A row absent from the payload must stay ONLINE when the next poll is a 304.
    sqlx::query(
        "INSERT INTO live_repeaters (source_type, source_id, status, row_hash)
         VALUES ('BRANDMEISTER', 'absent-row', 'ONLINE', repeat('a', 64))",
    )
    .execute(&pool)
    .await
    .expect("absent row");

    let stats = brandmeister::run_once(&ctx).await.expect("304 poll");
    assert_eq!(stats, RunStats::default());
    let (status, etag, _, hash, _) =
        fetch_cache_row(&pool, "BRANDMEISTER", "brandmeister:device:v2")
            .await
            .expect("cache row after 304");
    assert_eq!(status, "NOT_MODIFIED");
    assert_eq!(etag.as_deref(), Some("\"bm-v1\""));
    assert_eq!(hash.as_deref(), Some(first_hash.as_str()));
    let absent_status: String = sqlx::query_scalar(
        "SELECT status FROM live_repeaters
         WHERE source_type = 'BRANDMEISTER' AND source_id = 'absent-row'",
    )
    .fetch_one(&pool)
    .await
    .expect("absent row status");
    assert_eq!(absent_status, "ONLINE", "304 must not reconcile offline");

    let error = brandmeister::run_once(&ctx)
        .await
        .expect_err("500 must fail");
    assert!(error.to_string().contains("500"), "{error}");
    let (status, etag, _, hash, next_allowed) =
        fetch_cache_row(&pool, "BRANDMEISTER", "brandmeister:device:v2")
            .await
            .expect("cache row after error");
    assert_eq!(status, "ERROR");
    assert_eq!(etag.as_deref(), Some("\"bm-v1\""));
    assert_eq!(hash.as_deref(), Some(first_hash.as_str()));
    assert!(next_allowed.is_some_and(|next| next > Utc::now()));
    let budget_next: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_budget WHERE source_key = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .expect("budget row");
    assert!(budget_next.is_some_and(|next| next > Utc::now()));

    let requests = finish_requests(server).await;
    assert_eq!(requests.len(), 3);
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("if-none-match: \"bm-v1\""),
        "second request must be conditional: {}",
        requests[1]
    );
    let remaining: String = sqlx::query_scalar(
        "SELECT status FROM live_repeaters
         WHERE source_type = 'BRANDMEISTER' AND source_id = 'absent-row'",
    )
    .fetch_one(&pool)
    .await
    .expect("absent row after error");
    assert_eq!(remaining, "ONLINE", "500 must not reconcile offline");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn brandmeister_exhausted_budget_makes_no_request(pool: PgPool) {
    configure_source(&pool, "BRANDMEISTER", 0, 0).await;
    let ctx = context(
        pool.clone(),
        config(&[("LIVE_BRANDMEISTER_URL", "http://127.0.0.1:9/device")]),
    );

    let stats = brandmeister::run_once(&ctx).await.expect("budget skip");
    assert_eq!(stats, RunStats::default());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM fetch_cache")
            .fetch_one(&pool)
            .await
            .expect("fetch_cache count"),
        0
    );
    let used_today: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'BRANDMEISTER'")
            .fetch_one(&pool)
            .await
            .expect("budget row");
    assert_eq!(used_today, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn fm_poland_uses_https_opt_in_conditional_get_and_cache(pool: PgPool) {
    configure_source(&pool, "FM_POLAND", 0, 10).await;
    let body = fm_poland_body();
    let (base, server) = serve(vec![
        json_ok("\"fm-v1\"", &body),
        not_modified("\"fm-v1\""),
        http_500(),
    ])
    .await;
    let ctx = context(
        pool.clone(),
        config(&[
            ("LIVE_FM_POLAND_URL", base.as_str()),
            ("FM_POLAND_ALLOW_INSECURE_HTTP", "true"),
        ]),
    );

    let stats = fm_poland::run_once(&ctx).await.expect("first poll");
    assert_eq!(
        stats,
        RunStats {
            seen: 1,
            changed: 1
        }
    );
    let (status, etag, _, hash, _) = fetch_cache_row(&pool, "FM_POLAND", "fmpoland:api")
        .await
        .expect("cache row");
    assert_eq!(status, "OK");
    assert_eq!(etag.as_deref(), Some("\"fm-v1\""));
    assert_eq!(hash.as_deref().map(str::len), Some(64));

    sqlx::query(
        "INSERT INTO live_repeaters (source_type, source_id, status, row_hash)
         VALUES ('FM_POLAND', 'absent-row', 'ONLINE', repeat('b', 64))",
    )
    .execute(&pool)
    .await
    .expect("absent row");

    let stats = fm_poland::run_once(&ctx).await.expect("304 poll");
    assert_eq!(stats, RunStats::default());
    let (status, etag, _, _, _) = fetch_cache_row(&pool, "FM_POLAND", "fmpoland:api")
        .await
        .expect("cache row after 304");
    assert_eq!(status, "NOT_MODIFIED");
    assert_eq!(etag.as_deref(), Some("\"fm-v1\""));
    let absent_status: String = sqlx::query_scalar(
        "SELECT status FROM live_repeaters
         WHERE source_type = 'FM_POLAND' AND source_id = 'absent-row'",
    )
    .fetch_one(&pool)
    .await
    .expect("absent status");
    assert_eq!(absent_status, "ONLINE");

    let error = fm_poland::run_once(&ctx).await.expect_err("500 must fail");
    assert!(error.to_string().contains("500"), "{error}");
    let (status, _, _, _, next_allowed) = fetch_cache_row(&pool, "FM_POLAND", "fmpoland:api")
        .await
        .expect("cache row after error");
    assert_eq!(status, "ERROR");
    assert!(next_allowed.is_some_and(|next| next > Utc::now()));

    let requests = finish_requests(server).await;
    assert_eq!(requests.len(), 3);
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("if-none-match: \"fm-v1\""),
        "second request must be conditional: {}",
        requests[1]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn fm_poland_runtime_rejects_http_without_opt_in(pool: PgPool) {
    configure_source(&pool, "FM_POLAND", 0, 10).await;
    let mut config = config(&[]);
    config.fm_poland_url = "http://127.0.0.1:9/api/".to_string();
    config.fm_poland_allow_insecure_http = false;
    let ctx = context(pool.clone(), config);

    let error = fm_poland::run_once(&ctx)
        .await
        .expect_err("plain http must be rejected");
    assert!(
        error.to_string().contains("FM_POLAND_ALLOW_INSECURE_HTTP"),
        "{error}"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM fetch_cache")
            .fetch_one(&pool)
            .await
            .expect("fetch_cache count"),
        0
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn fm_poland_exhausted_budget_makes_no_request(pool: PgPool) {
    configure_source(&pool, "FM_POLAND", 0, 0).await;
    let ctx = context(
        pool.clone(),
        config(&[
            ("LIVE_FM_POLAND_URL", "http://127.0.0.1:9/api/"),
            ("FM_POLAND_ALLOW_INSECURE_HTTP", "true"),
        ]),
    );

    let stats = fm_poland::run_once(&ctx).await.expect("budget skip");
    assert_eq!(stats, RunStats::default());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM fetch_cache")
            .fetch_one(&pool)
            .await
            .expect("fetch_cache count"),
        0
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn websdr_exhausted_budget_makes_no_request(pool: PgPool) {
    configure_source(&pool, "WEBSDR", 0, 0).await;
    let receiver_id: Uuid = sqlx::query_scalar(
        "INSERT INTO web_sdr_receivers (name, url, status, is_active, sdr_type)
         VALUES ('Blocked receiver', 'http://127.0.0.1:9/sdr', 'UNKNOWN', true, 'OTHER')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("receiver row");
    let ctx = context(
        pool.clone(),
        config(&[
            ("WEBSDR_ALLOW_PRIVATE", "true"),
            ("LIVE_WEBSDR_TIMEOUT_SECS", "1"),
        ]),
    );

    let stats = web_sdr::run_once(&ctx).await.expect("budget skip");
    assert_eq!(stats, RunStats::default());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM fetch_cache")
            .fetch_one(&pool)
            .await
            .expect("fetch_cache count"),
        0
    );
    let unchecked: bool =
        sqlx::query_scalar("SELECT last_checked_at IS NULL FROM web_sdr_receivers WHERE id = $1")
            .bind(receiver_id)
            .fetch_one(&pool)
            .await
            .expect("receiver state");
    assert!(unchecked);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn websdr_304_stays_online_and_cache_tracks_per_receiver(pool: PgPool) {
    configure_source(&pool, "WEBSDR", 0, 10).await;
    let (base, server) = serve(vec![
        MockResponse::new("200 OK", "WebSDR Users: 3")
            .header("ETag", "\"sdr-v1\"")
            .header("Content-Type", "text/html"),
        not_modified("\"sdr-v1\""),
        http_500(),
    ])
    .await;
    let receiver_id: Uuid = sqlx::query_scalar(
        "INSERT INTO web_sdr_receivers (name, url, status, is_active, sdr_type)
         VALUES ('Test receiver', $1, 'UNKNOWN', true, 'OTHER')
         RETURNING id",
    )
    .bind(format!("{base}/sdr"))
    .fetch_one(&pool)
    .await
    .expect("receiver row");
    let key = web_sdr::request_key(receiver_id);
    let ctx = context(
        pool.clone(),
        config(&[
            ("WEBSDR_ALLOW_PRIVATE", "true"),
            ("LIVE_WEBSDR_TIMEOUT_SECS", "2"),
        ]),
    );

    let stats = web_sdr::run_once(&ctx).await.expect("first check");
    assert_eq!(
        stats,
        RunStats {
            seen: 1,
            changed: 1
        }
    );
    let (status, users, checked_at): (String, Option<i32>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, users, last_checked_at FROM web_sdr_receivers WHERE id = $1",
    )
    .bind(receiver_id)
    .fetch_one(&pool)
    .await
    .expect("receiver");
    assert_eq!(status, "ONLINE");
    assert_eq!(users, Some(3));
    let first_checked = checked_at.expect("last_checked_at");
    let (cache_status, etag, _, hash, _) = fetch_cache_row(&pool, "WEBSDR", &key)
        .await
        .expect("cache row");
    assert_eq!(cache_status, "OK");
    assert_eq!(etag.as_deref(), Some("\"sdr-v1\""));
    assert_eq!(hash.as_deref().map(str::len), Some(64));

    // 304: unchanged/online, never OFFLINE; last_checked moves and users stay.
    let stats = web_sdr::run_once(&ctx).await.expect("304 check");
    assert_eq!(
        stats,
        RunStats {
            seen: 1,
            changed: 0
        }
    );
    let (status, users, checked_at): (String, Option<i32>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, users, last_checked_at FROM web_sdr_receivers WHERE id = $1",
    )
    .bind(receiver_id)
    .fetch_one(&pool)
    .await
    .expect("receiver after 304");
    assert_eq!(status, "ONLINE", "304 must not mark the receiver OFFLINE");
    assert_eq!(
        users,
        Some(3),
        "304 must preserve the last known user count"
    );
    assert!(checked_at.expect("last_checked_at") >= first_checked);
    let (cache_status, etag, _, _, next_allowed) = fetch_cache_row(&pool, "WEBSDR", &key)
        .await
        .expect("cache row after 304");
    assert_eq!(cache_status, "NOT_MODIFIED");
    assert_eq!(etag.as_deref(), Some("\"sdr-v1\""));
    assert_eq!(next_allowed, None);
    let history: Vec<(String, Option<i32>, Option<String>)> = sqlx::query_as(
        "SELECT status, http_status, error FROM web_sdr_checks
         WHERE receiver_id = $1 ORDER BY id",
    )
    .bind(receiver_id)
    .fetch_all(&pool)
    .await
    .expect("check history");
    assert_eq!(
        history,
        vec![
            ("ONLINE".to_string(), Some(200), None),
            ("ONLINE".to_string(), Some(304), None),
        ]
    );

    // 500: offline + cache error with backoff.
    let stats = web_sdr::run_once(&ctx).await.expect("500 check");
    assert_eq!(
        stats,
        RunStats {
            seen: 1,
            changed: 1
        }
    );
    let (status, error): (String, Option<String>) =
        sqlx::query_as("SELECT status, last_error FROM web_sdr_receivers WHERE id = $1")
            .bind(receiver_id)
            .fetch_one(&pool)
            .await
            .expect("receiver after 500");
    assert_eq!(status, "OFFLINE");
    assert!(error.as_deref().unwrap_or_default().contains("500"));
    let (cache_status, _, _, _, next_allowed) = fetch_cache_row(&pool, "WEBSDR", &key)
        .await
        .expect("cache row after 500");
    assert_eq!(cache_status, "ERROR");
    assert!(next_allowed.is_some_and(|next| next > Utc::now()));

    let requests = finish_requests(server).await;
    assert_eq!(requests.len(), 3);
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("if-none-match: \"sdr-v1\""),
        "second receiver request must be conditional: {}",
        requests[1]
    );

    // The per-receiver backoff skips the next run without issuing a request or
    // adding a check row.
    let stats = web_sdr::run_once(&ctx).await.expect("backoff run");
    assert_eq!(stats, RunStats::default());
    let checks: i64 = sqlx::query_scalar("SELECT count(*) FROM web_sdr_checks")
        .fetch_one(&pool)
        .await
        .expect("check count");
    assert_eq!(checks, 3);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn websdr_errors_redact_receiver_url_tokens(pool: PgPool) {
    configure_source(&pool, "WEBSDR", 0, 10).await;
    let receiver_id: Uuid = sqlx::query_scalar(
        "INSERT INTO web_sdr_receivers (name, url, status, is_active, sdr_type)
         VALUES ('Token receiver', $1, 'UNKNOWN', true, 'OTHER')
         RETURNING id",
    )
    .bind("http://127.0.0.1:9/sdr?token=super-secret")
    .fetch_one(&pool)
    .await
    .expect("receiver row");
    let ctx = context(
        pool.clone(),
        config(&[
            ("WEBSDR_ALLOW_PRIVATE", "true"),
            ("LIVE_WEBSDR_TIMEOUT_SECS", "1"),
        ]),
    );

    let stats = web_sdr::run_once(&ctx).await.expect("failing check");
    assert_eq!(
        stats,
        RunStats {
            seen: 1,
            changed: 1
        }
    );
    let (status, receiver_error, receiver_check_error, freshness_error): (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT r.status, r.last_error,
                (SELECT c.error FROM web_sdr_checks c
                 WHERE c.receiver_id = r.id ORDER BY c.id DESC LIMIT 1),
                (SELECT f.last_error FROM source_freshness f
                 WHERE f.source_key = 'WEBSDR')
         FROM web_sdr_receivers r WHERE r.id = $1",
    )
    .bind(receiver_id)
    .fetch_one(&pool)
    .await
    .expect("receiver errors");
    assert_eq!(status, "OFFLINE");
    for message in [receiver_error, receiver_check_error, freshness_error] {
        let message = message.expect("stored error message");
        assert!(
            message.contains("127.0.0.1:9/sdr"),
            "the redacted receiver URL should stay readable: {message}"
        );
        assert!(
            !message.contains("super-secret"),
            "receiver URL query token leaked into errors/DB: {message}"
        );
    }
    let (cache_status, _, _, _, _) =
        fetch_cache_row(&pool, "WEBSDR", &web_sdr::request_key(receiver_id))
            .await
            .expect("cache row");
    assert_eq!(cache_status, "ERROR");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn websdr_timeout_marks_offline_and_records_error(pool: PgPool) {
    configure_source(&pool, "WEBSDR", 0, 10).await;
    let (base, server) = serve(vec![
        MockResponse::new("200 OK", "WebSDR").delay(Duration::from_millis(1500)),
    ])
    .await;
    let receiver_id: Uuid = sqlx::query_scalar(
        "INSERT INTO web_sdr_receivers (name, url, status, is_active, sdr_type)
         VALUES ('Slow receiver', $1, 'UNKNOWN', true, 'OTHER')
         RETURNING id",
    )
    .bind(format!("{base}/sdr"))
    .fetch_one(&pool)
    .await
    .expect("receiver row");
    let ctx = context(
        pool.clone(),
        config(&[
            ("WEBSDR_ALLOW_PRIVATE", "true"),
            ("LIVE_WEBSDR_TIMEOUT_SECS", "1"),
        ]),
    );

    let stats = web_sdr::run_once(&ctx).await.expect("timeout check");
    assert_eq!(
        stats,
        RunStats {
            seen: 1,
            changed: 1
        }
    );
    let (status, error): (String, Option<String>) =
        sqlx::query_as("SELECT status, last_error FROM web_sdr_receivers WHERE id = $1")
            .bind(receiver_id)
            .fetch_one(&pool)
            .await
            .expect("receiver after timeout");
    assert_eq!(status, "OFFLINE");
    assert!(
        error.as_deref().unwrap_or_default().contains("timed out"),
        "{error:?}"
    );
    let (cache_status, _, _, _, next_allowed) =
        fetch_cache_row(&pool, "WEBSDR", &web_sdr::request_key(receiver_id))
            .await
            .expect("cache row after timeout");
    assert_eq!(cache_status, "ERROR");
    assert!(next_allowed.is_some_and(|next| next > Utc::now()));
    finish_requests(server).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn websdr_backoff_is_per_receiver(pool: PgPool) {
    configure_source(&pool, "WEBSDR", 0, 100).await;
    let (failing_base, failing_server) = serve(vec![http_500()]).await;
    let (healthy_base, healthy_server) = serve(vec![
        MockResponse::new("200 OK", "WebSDR Users: 1").header("ETag", "\"ok-1\""),
        MockResponse::new("200 OK", "WebSDR Users: 2").header("ETag", "\"ok-2\""),
    ])
    .await;
    let failing_id: Uuid = sqlx::query_scalar(
        "INSERT INTO web_sdr_receivers (name, url, status, is_active, sdr_type)
         VALUES ('Failing', $1, 'UNKNOWN', true, 'OTHER') RETURNING id",
    )
    .bind(format!("{failing_base}/sdr"))
    .fetch_one(&pool)
    .await
    .expect("failing receiver");
    let healthy_id: Uuid = sqlx::query_scalar(
        "INSERT INTO web_sdr_receivers (name, url, status, is_active, sdr_type)
         VALUES ('Healthy', $1, 'UNKNOWN', true, 'OTHER') RETURNING id",
    )
    .bind(format!("{healthy_base}/sdr"))
    .fetch_one(&pool)
    .await
    .expect("healthy receiver");
    let ctx = context(
        pool.clone(),
        config(&[
            ("WEBSDR_ALLOW_PRIVATE", "true"),
            ("LIVE_WEBSDR_TIMEOUT_SECS", "2"),
        ]),
    );

    let stats = web_sdr::run_once(&ctx).await.expect("first run");
    assert_eq!(
        stats,
        RunStats {
            seen: 2,
            changed: 2
        }
    );
    let failing_requests = finish_requests(failing_server).await;
    assert_eq!(failing_requests.len(), 1);

    // The failing receiver is inside its backoff window; the healthy receiver
    // is still checked and the failing one is not requested again.
    let stats = web_sdr::run_once(&ctx).await.expect("second run");
    assert_eq!(
        stats,
        RunStats {
            seen: 1,
            changed: 0
        }
    );
    let healthy_requests = finish_requests(healthy_server).await;
    assert_eq!(healthy_requests.len(), 2);
    let failing_checks: i64 =
        sqlx::query_scalar("SELECT count(*) FROM web_sdr_checks WHERE receiver_id = $1")
            .bind(failing_id)
            .fetch_one(&pool)
            .await
            .expect("failing check count");
    assert_eq!(failing_checks, 1);
    let healthy_checks: i64 =
        sqlx::query_scalar("SELECT count(*) FROM web_sdr_checks WHERE receiver_id = $1")
            .bind(healthy_id)
            .fetch_one(&pool)
            .await
            .expect("healthy check count");
    assert_eq!(healthy_checks, 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn meshtastic_cache_hash_304_change_and_error(pool: PgPool) {
    configure_source(&pool, "MESHTASTIC", 0, 10).await;
    let body1 = large_meshtastic_body(false);
    let body2 = large_meshtastic_body(true);
    let (base, server) = serve(vec![
        json_ok("\"mesh-v1\"", &body1),
        json_ok("\"mesh-v1b\"", &body1),
        json_ok("\"mesh-v2\"", &body2),
        not_modified("\"mesh-v2\""),
        http_500(),
        http_500(),
        http_500(),
    ])
    .await;
    let ctx = context(
        pool.clone(),
        config(&[
            ("LIVE_MESHTASTIC_ENABLED", "true"),
            ("LIVE_MESHTASTIC_URL", base.as_str()),
            ("LIVE_HTTP_TIMEOUT_SECS", "10"),
        ]),
    );

    let stats = mesh::run_meshtastic(&ctx).await.expect("first poll");
    assert_eq!(
        stats,
        RunStats {
            seen: 1000,
            changed: 1000
        }
    );
    let (status, etag, _, hash, _) = fetch_cache_row(&pool, "MESHTASTIC", "meshtastic:nodes")
        .await
        .expect("cache row");
    assert_eq!(status, "OK");
    assert_eq!(etag.as_deref(), Some("\"mesh-v1\""));
    let hash1 = hash.expect("first hash");
    let (state_etag, state_hash): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT etag, body_sha256 FROM mesh_source_state WHERE source = 'MESHTASTIC'",
    )
    .fetch_one(&pool)
    .await
    .expect("mesh source state");
    assert_eq!(state_etag.as_deref(), Some("\"mesh-v1\""));
    assert_eq!(state_hash.as_deref(), Some(hash1.as_str()));

    // 200 with an identical body hash skips parsing/writes while still rotating
    // the fetched validator into fetch_cache and mesh_source_state.
    let stats = mesh::run_meshtastic(&ctx)
        .await
        .expect("unchanged hash poll");
    assert_eq!(stats, RunStats::default());
    let (status, etag, _, hash, _) = fetch_cache_row(&pool, "MESHTASTIC", "meshtastic:nodes")
        .await
        .expect("cache row after unchanged hash");
    assert_eq!(status, "OK");
    assert_eq!(etag.as_deref(), Some("\"mesh-v1b\""));
    assert_eq!(hash.as_deref(), Some(hash1.as_str()));
    let state_etag: Option<String> =
        sqlx::query_scalar("SELECT etag FROM mesh_source_state WHERE source = 'MESHTASTIC'")
            .fetch_one(&pool)
            .await
            .expect("mesh source state etag after rotation");
    assert_eq!(state_etag.as_deref(), Some("\"mesh-v1b\""));

    // A changed body is parsed/upserted and replaces validators + hash.
    let stats = mesh::run_meshtastic(&ctx).await.expect("changed poll");
    assert_eq!(stats.seen, 1000);
    assert!(stats.changed >= 1);
    let (status, etag, _, hash, _) = fetch_cache_row(&pool, "MESHTASTIC", "meshtastic:nodes")
        .await
        .expect("cache row after change");
    assert_eq!(status, "OK");
    assert_eq!(etag.as_deref(), Some("\"mesh-v2\""));
    let hash2 = hash.expect("second hash");
    assert_ne!(hash1, hash2);
    let changed_name: Option<String> = sqlx::query_scalar(
        "SELECT long_name FROM live_mesh_nodes
         WHERE source = 'MESHTASTIC' AND node_id = '!00000001'",
    )
    .fetch_one(&pool)
    .await
    .expect("changed node");
    assert_eq!(changed_name.as_deref(), Some("Changed 1"));
    let state_hash: Option<String> =
        sqlx::query_scalar("SELECT body_sha256 FROM mesh_source_state WHERE source = 'MESHTASTIC'")
            .fetch_one(&pool)
            .await
            .expect("mesh state hash");
    assert_eq!(state_hash.as_deref(), Some(hash2.as_str()));

    let stats = mesh::run_meshtastic(&ctx).await.expect("304 poll");
    assert_eq!(stats, RunStats::default());
    let (status, etag, _, _, _) = fetch_cache_row(&pool, "MESHTASTIC", "meshtastic:nodes")
        .await
        .expect("cache row after 304");
    assert_eq!(status, "NOT_MODIFIED");
    assert_eq!(etag.as_deref(), Some("\"mesh-v2\""));

    let error = mesh::run_meshtastic(&ctx)
        .await
        .expect_err("500 exhausts retries");
    assert!(error.to_string().contains("500"), "{error}");
    let (status, _, _, _, next_allowed) = fetch_cache_row(&pool, "MESHTASTIC", "meshtastic:nodes")
        .await
        .expect("cache row after error");
    assert_eq!(status, "ERROR");
    assert!(next_allowed.is_some_and(|next| next > Utc::now()));
    let state_error: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM mesh_source_state WHERE source = 'MESHTASTIC'")
            .fetch_one(&pool)
            .await
            .expect("mesh state error");
    assert!(state_error.is_some());

    let requests = finish_requests(server).await;
    assert_eq!(requests.len(), 7);
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("if-none-match: \"mesh-v1\""),
        "unchanged-hash request must be conditional: {}",
        requests[1]
    );
    assert!(
        requests[2]
            .to_ascii_lowercase()
            .contains("if-none-match: \"mesh-v1b\""),
        "unchanged-hash 200 must rotate the cached ETag: {}",
        requests[2]
    );
    assert!(
        requests[3]
            .to_ascii_lowercase()
            .contains("if-none-match: \"mesh-v2\""),
        "304 request must use the new ETag: {}",
        requests[3]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn meshtastic_exhausted_budget_makes_no_request(pool: PgPool) {
    configure_source(&pool, "MESHTASTIC", 0, 0).await;
    let ctx = context(
        pool.clone(),
        config(&[
            ("LIVE_MESHTASTIC_ENABLED", "true"),
            ("LIVE_MESHTASTIC_URL", "http://127.0.0.1:9/nodes.json"),
        ]),
    );

    let stats = mesh::run_meshtastic(&ctx).await.expect("budget skip");
    assert_eq!(stats, RunStats::default());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM fetch_cache")
            .fetch_one(&pool)
            .await
            .expect("fetch_cache count"),
        0
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn meshcore_exhausted_budget_makes_no_request(pool: PgPool) {
    configure_source(&pool, "MESHCORE", 0, 0).await;
    let ctx = context(
        pool.clone(),
        config(&[
            ("LIVE_MESHCORE_ENABLED", "true"),
            ("LIVE_MESHCORE_URL", "http://127.0.0.1:9/nodes.json"),
        ]),
    );

    let stats = mesh::run_meshcore(&ctx).await.expect("budget skip");
    assert_eq!(stats, RunStats::default());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM fetch_cache")
            .fetch_one(&pool)
            .await
            .expect("fetch_cache count"),
        0
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn meshcore_conditional_304_hash_skip_and_error(pool: PgPool) {
    configure_source(&pool, "MESHCORE", 0, 10).await;
    let unchanged_body = "same-hash-body";
    let unchanged_hash = sha256_hex(unchanged_body.as_bytes());
    // Seed the cache directly so the 304/hash-skip paths are exercised without
    // writing a 10k-node snapshot in this focused test.
    fetch_runtime::record_success(
        &pool,
        "MESHCORE",
        "meshcore:nodes",
        Utc::now(),
        Some("\"mc-v1\""),
        Some("lm-1"),
        &unchanged_hash,
    )
    .await
    .expect("seed meshcore cache");
    let (base, server) = serve(vec![
        not_modified("\"mc-v1\""),
        MockResponse::new("200 OK", unchanged_body)
            .header("Content-Type", "application/json")
            .header("ETag", "\"mc-v1b\"")
            .header("Last-Modified", "lm-2"),
        MockResponse::new("200 OK", "changed-not-json")
            .header("Content-Type", "application/json")
            .header("ETag", "\"mc-v2\""),
    ])
    .await;
    let ctx = context(
        pool.clone(),
        config(&[
            ("LIVE_MESHCORE_ENABLED", "true"),
            ("LIVE_MESHCORE_URL", base.as_str()),
            ("LIVE_HTTP_TIMEOUT_SECS", "10"),
        ]),
    );

    let stats = mesh::run_meshcore(&ctx).await.expect("304 poll");
    assert_eq!(stats, RunStats::default());
    let (status, etag, last_modified, hash, _) =
        fetch_cache_row(&pool, "MESHCORE", "meshcore:nodes")
            .await
            .expect("cache row after 304");
    assert_eq!(status, "NOT_MODIFIED");
    assert_eq!(etag.as_deref(), Some("\"mc-v1\""));
    assert_eq!(last_modified.as_deref(), Some("lm-1"));
    assert_eq!(hash.as_deref(), Some(unchanged_hash.as_str()));

    let stats = mesh::run_meshcore(&ctx).await.expect("hash unchanged poll");
    assert_eq!(stats, RunStats::default());
    let (status, etag, last_modified, hash, _) =
        fetch_cache_row(&pool, "MESHCORE", "meshcore:nodes")
            .await
            .expect("cache row after unchanged hash");
    assert_eq!(status, "OK");
    assert_eq!(etag.as_deref(), Some("\"mc-v1b\""));
    assert_eq!(last_modified.as_deref(), Some("lm-2"));
    assert_eq!(hash.as_deref(), Some(unchanged_hash.as_str()));

    let error = mesh::run_meshcore(&ctx)
        .await
        .expect_err("changed invalid body is a parse error");
    assert!(
        error.to_string().contains("MeshCore") || error.to_string().contains("JSON"),
        "{error}"
    );
    let (status, _, _, _, next_allowed) = fetch_cache_row(&pool, "MESHCORE", "meshcore:nodes")
        .await
        .expect("cache row after parse error");
    assert_eq!(status, "ERROR");
    assert!(next_allowed.is_some_and(|next| next > Utc::now()));

    let requests = finish_requests(server).await;
    assert_eq!(requests.len(), 3);
    for request in &requests[..2] {
        let lower = request.to_ascii_lowercase();
        assert!(
            lower.contains("if-none-match: \"mc-v1\""),
            "MeshCore request must be conditional: {request}"
        );
        assert!(
            lower.contains("if-modified-since: lm-1"),
            "MeshCore request must send If-Modified-Since: {request}"
        );
    }
    let rotated = requests[2].to_ascii_lowercase();
    assert!(
        rotated.contains("if-none-match: \"mc-v1b\""),
        "unchanged-hash 200 must rotate the cached ETag: {}",
        requests[2]
    );
    assert!(
        rotated.contains("if-modified-since: lm-2"),
        "unchanged-hash 200 must rotate the cached Last-Modified: {}",
        requests[2]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn sondehub_presigned_get_is_not_cached_and_tokens_stay_out_of_errors(pool: PgPool) {
    let presigned = "wss://ws-reader.v2.sondehub.org/mqtt?token=super-secret";
    let (base, server) = serve(vec![
        MockResponse::new("200 OK", presigned),
        MockResponse::new("200 OK", "not-a-url?token=super-secret"),
        MockResponse::new("500 Internal Server Error", "super-secret-body"),
    ])
    .await;
    let ctx = context(
        pool.clone(),
        config(&[("SONDEHUB_PRESIGNED_URL", base.as_str())]),
    );
    let mut limiter = PresignedLimiter::new(Duration::ZERO, Duration::from_secs(60));

    let url = sondehub::fetch_stream_url(&ctx, &mut limiter)
        .await
        .expect("presigned URL");
    assert_eq!(url, presigned, "token is used in memory only");

    let error = sondehub::fetch_stream_url(&ctx, &mut limiter)
        .await
        .expect_err("malformed stream URL");
    let message = format!("{error:#}");
    assert!(!message.contains("super-secret"), "{message}");
    assert!(message.contains("<unparseable URL>"), "{message}");

    let error = sondehub::fetch_stream_url(&ctx, &mut limiter)
        .await
        .expect_err("500 response");
    let message = format!("{error:#}");
    assert!(message.contains("HTTP 500"), "unexpected error: {message}");
    assert!(!message.contains("super-secret"), "{message}");
    assert!(limiter.next_allowed_at().is_some());

    // The presigned flow is an explicit cache exception: no fetch_cache row,
    // no body/token/URL persisted in the database or errors.
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM fetch_cache")
            .fetch_one(&pool)
            .await
            .expect("fetch_cache count"),
        0
    );
    let freshness_errors: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM source_freshness
         WHERE source_key = 'SONDEHUB' AND last_error IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .expect("source freshness");
    assert_eq!(freshness_errors, 0);
    finish_requests(server).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn sondehub_presigned_transport_error_is_redacted_and_backs_off(pool: PgPool) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind unused loopback port");
    let port = listener.local_addr().expect("unused port").port();
    drop(listener);
    let endpoint = format!("http://127.0.0.1:{port}/presigned?token=super-secret");
    let ctx = context(
        pool.clone(),
        config(&[("SONDEHUB_PRESIGNED_URL", endpoint.as_str())]),
    );
    let mut limiter = PresignedLimiter::new(Duration::from_secs(5), Duration::from_secs(60));

    let error = sondehub::fetch_stream_url(&ctx, &mut limiter)
        .await
        .expect_err("connection refused is a transport error");
    let message = format!("{error:#}");
    assert!(!message.contains("super-secret"), "{message}");
    assert!(!message.contains("token="), "{message}");
    assert!(limiter.next_allowed_at().is_some());
    assert!(
        limiter
            .next_allowed_at()
            .is_some_and(|next| next > Utc::now()),
        "transport failure must set a future backoff gate"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM fetch_cache")
            .fetch_one(&pool)
            .await
            .expect("fetch_cache count"),
        0
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn sondehub_stream_session_redacts_heartbeat_error(pool: PgPool) {
    let (base, server) = serve(vec![MockResponse::new(
        "200 OK",
        "not-a-url?token=super-secret",
    )])
    .await;
    let endpoint = format!("{base}/presigned?token=super-secret");
    let mut ctx = context(
        pool.clone(),
        config(&[("SONDEHUB_PRESIGNED_URL", endpoint.as_str())]),
    );
    ctx.once = true;

    let error = sondehub::run_once(&ctx)
        .await
        .expect_err("malformed presigned URL fails the session");
    let message = format!("{error:#}");
    assert!(!message.contains("super-secret"), "{message}");

    let (status, last_error): (String, Option<String>) = sqlx::query_as(
        "SELECT status, last_error FROM worker_heartbeats WHERE worker = 'sondehub'",
    )
    .fetch_one(&pool)
    .await
    .expect("sondehub heartbeat");
    assert_eq!(status, "DEGRADED");
    let last_error = last_error.expect("heartbeat stores the redacted error");
    assert!(!last_error.contains("super-secret"), "{last_error}");
    assert!(!last_error.contains("token="), "{last_error}");
    assert!(last_error.contains("<unparseable URL>"), "{last_error}");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM fetch_cache")
            .fetch_one(&pool)
            .await
            .expect("fetch_cache count"),
        0
    );
    finish_requests(server).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn repeater_transport_error_records_redacted_error_and_backoff(pool: PgPool) {
    configure_source(&pool, "BRANDMEISTER", 0, 10).await;
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind unused loopback port");
    let port = listener.local_addr().expect("unused port").port();
    drop(listener);
    let endpoint = format!("http://127.0.0.1:{port}/device?token=super-secret");
    let ctx = context(
        pool.clone(),
        config(&[
            ("LIVE_BRANDMEISTER_URL", endpoint.as_str()),
            ("LIVE_HTTP_TIMEOUT_SECS", "2"),
        ]),
    );

    let error = brandmeister::run_once(&ctx)
        .await
        .expect_err("connection refused is a transport error");
    let message = format!("{error:#}");
    assert!(!message.contains("super-secret"), "{message}");
    let (status, _, _, _, next_allowed) =
        fetch_cache_row(&pool, "BRANDMEISTER", brandmeister::REQUEST_KEY)
            .await
            .expect("cache row after transport error");
    assert_eq!(status, "ERROR");
    assert!(next_allowed.is_some_and(|next| next > Utc::now()));
    let freshness_error: Option<String> = sqlx::query_scalar(
        "SELECT last_error FROM source_freshness WHERE source_key = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .expect("source freshness error");
    let freshness_error = freshness_error.expect("transport error recorded in freshness");
    assert!(
        !freshness_error.contains("super-secret") && !freshness_error.contains("token="),
        "transport error leaked URL token: {freshness_error}"
    );
}
