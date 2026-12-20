//! Cache-hardening tests for multi-request worker sources (Wave 6 Task 13).
//!
//! Helper unit tests run without a database. The integration tests are
//! `#[ignore]` and require the local PostGIS database, like the other
//! `*_run.rs` suites.

use std::sync::{Arc, Mutex};

use anyhow::anyhow;
use blob_store::ManualImportStore;
use chrono::Utc;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use worker_runtime::sources::http_cache;
use worker_runtime::sources::wfs;
use worker_runtime::{WorkerSource, run_once};

#[test]
fn redacted_key_is_stable_and_contains_no_query_token_or_userinfo() {
    let first = http_cache::redacted_key(
        "source",
        &[
            "https://user:secret@example.invalid/path?token=abc123&api_key=xyz",
            "plain",
        ],
    );
    let second = http_cache::redacted_key(
        "source",
        &[
            "https://user:secret@example.invalid/path?token=abc123&api_key=xyz",
            "plain",
        ],
    );
    assert_eq!(first, second, "the key is deterministic");
    for forbidden in [
        "?", "@", "://", "secret", "abc123", "xyz", "token=", "api_key=",
    ] {
        assert!(
            !first.contains(forbidden),
            "redacted key must not contain {forbidden:?}: {first}"
        );
    }
    assert_eq!(
        http_cache::redacted_key("gios", &["list", "page", "0"]),
        "gios:list:page:0"
    );
}

#[tokio::test]
async fn without_url_message_strips_request_urls_and_query_secrets() {
    let error = reqwest::Client::new()
        .get("http://127.0.0.1:1/private?token=super-secret-value")
        .send()
        .await
        .expect_err("the loopback port is closed");
    let wrapped = anyhow!(error).context("fetch failed");
    let message = http_cache::without_url_message(&wrapped);
    assert!(
        !message.contains("127.0.0.1") && !message.contains("super-secret-value"),
        "request URL/query must be stripped: {message}"
    );
    assert!(
        message.contains("fetch failed"),
        "the contextual message stays: {message}"
    );
}

#[derive(Clone)]
struct MockReply {
    status: &'static str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl MockReply {
    fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: "200 OK",
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: body.into(),
        }
    }

    fn status(status: &'static str) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    fn not_modified() -> Self {
        Self {
            status: "304 Not Modified",
            headers: Vec::new(),
            body: Vec::new(),
        }
    }
}

struct MockHttp {
    base_url: String,
    requests: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for MockHttp {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl MockHttp {
    async fn start(handler: impl Fn(&str) -> MockReply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = requests.clone();
        let handler = Arc::new(handler);
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let captured = captured.clone();
                let handler = handler.clone();
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 32 * 1024];
                    let read = stream.read(&mut buffer).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                    captured.lock().unwrap().push(request.clone());
                    let reply = handler(&request);
                    let mut head = format!(
                        "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                        reply.status,
                        reply.body.len()
                    );
                    for (name, value) in &reply.headers {
                        head.push_str(&format!("{name}: {value}\r\n"));
                    }
                    head.push_str("\r\n");
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(&reply.body).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self {
            base_url: format!("http://{address}"),
            requests,
            task,
        }
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

fn request_target(request: &str) -> String {
    request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or_default()
        .to_string()
}

fn request_header(request: &str, header: &str) -> Option<String> {
    request.lines().skip(1).find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case(header)
            .then(|| value.trim().to_string())
    })
}

fn query_param(request: &str, key: &str) -> Option<String> {
    let target = request_target(request);
    let query = target.split_once('?')?.1;
    query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name == key).then(|| value.to_string())
    })
}

async fn configure_source(
    pool: &PgPool,
    source_key: &str,
    url: &str,
    refresh_interval_secs: i32,
    daily_budget: i32,
) {
    let updated = sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved', bulk_source_url = $1,
             refresh_interval_secs = $2, daily_budget = $3
         WHERE key = $4",
    )
    .bind(url)
    .bind(refresh_interval_secs)
    .bind(daily_budget)
    .bind(source_key)
    .execute(pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(updated, 1, "source {source_key} must exist");
}

async fn run_source(
    pool: &PgPool,
    source: WorkerSource,
) -> anyhow::Result<Option<worker_runtime::RunStats>> {
    let store = ManualImportStore::in_memory();
    run_once(pool, &store, source).await
}

fn gios_station_row(id: i64, name: &str, lat: &str, lon: &str) -> Value {
    json!({
        "Identyfikator stacji": id,
        "Kod stacji": format!("Test{id}"),
        "Nazwa stacji": name,
        "Nazwa miasta": name,
        "Województwo": "MAZOWIECKIE",
        "Ulica": format!("ul. Testowa {id}"),
        "WGS84 φ N": lat,
        "WGS84 λ E": lon,
    })
}

fn gios_index_body(id: i64, overall: i64) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "AqIndex": {
            "Identyfikator stacji pomiarowej": id,
            "Data wykonania obliczeń indeksu": "2026-12-04 10:20:23",
            "Wartość indeksu": overall,
            "Nazwa kategorii indeksu": "Dobry",
            "Data wykonania obliczeń indeksu dla wskaźnika PM10": "2026-12-04 10:20:23",
            "Wartość indeksu dla wskaźnika PM10": overall,
            "Nazwa kategorii indeksu dla wskaźnika PM10": "Dobry",
        }
    }))
    .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn gios_uses_per_page_and_per_station_keys_validators_and_budget(pool: PgPool) {
    let mock = MockHttp::start(|request| {
        let path = request_target(request);
        if path.starts_with("/pjp-api/v1/rest/station/findAll") {
            let etag = "\"gios-list\"";
            if request_header(request, "If-None-Match").as_deref() == Some(etag) {
                return MockReply::not_modified();
            }
            let page = query_param(request, "page").unwrap_or_default();
            let rows = if page == "0" {
                vec![gios_station_row(52, "Legnica", "51.204503", "16.180513")]
            } else {
                vec![gios_station_row(53, "Wrocław", "51.1", "17.0")]
            };
            let body = serde_json::to_vec(&json!({
                "Lista stacji pomiarowych": rows,
                "totalPages": 2,
            }))
            .unwrap();
            return MockReply::ok(body).with_header("ETag", etag);
        }
        if let Some(rest) = path.strip_prefix("/pjp-api/v1/rest/aqindex/getIndex/") {
            let id: i64 = rest.split('?').next().unwrap().parse().unwrap();
            let etag = format!("\"gios-index-{id}\"");
            if request_header(request, "If-None-Match").as_deref() == Some(etag.as_str()) {
                return MockReply::not_modified();
            }
            return MockReply::ok(gios_index_body(id, 1))
                .with_header("ETag", &etag)
                .with_header("Last-Modified", "Fri, 04 Dec 2026 09:20:23 GMT");
        }
        MockReply::status("404 Not Found")
    })
    .await;
    configure_source(
        &pool,
        "GIOS",
        &format!("{}/pjp-api/v1/rest", mock.base_url),
        0,
        50,
    )
    .await;

    let stats = run_source(&pool, WorkerSource::GiosAirQuality)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 2);
    assert_eq!(stats.changed, 2);

    let keys: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT request_key, status, etag FROM fetch_cache
         WHERE source_key = 'GIOS' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        keys,
        vec![
            (
                "gios:index:52".to_string(),
                "OK".to_string(),
                Some("\"gios-index-52\"".to_string())
            ),
            (
                "gios:index:53".to_string(),
                "OK".to_string(),
                Some("\"gios-index-53\"".to_string())
            ),
            (
                "gios:list:page:0".to_string(),
                "OK".to_string(),
                Some("\"gios-list\"".to_string())
            ),
            (
                "gios:list:page:1".to_string(),
                "OK".to_string(),
                Some("\"gios-list\"".to_string())
            ),
        ]
    );
    let hashes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE source_key = 'GIOS' AND length(content_sha256) = 64",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(hashes, 4);
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'GIOS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one run-level reservation");

    let fetched_before: chrono::DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM env_current c
         JOIN env_stations s ON s.id = c.station_id WHERE s.source_key = 'GIOS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let requests_before = mock.requests().len();
    let second = run_source(&pool, WorkerSource::GiosAirQuality)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.seen, 2);
    let requests = mock.requests();
    assert_eq!(
        requests.len() - requests_before,
        4,
        "every page/station 304s"
    );
    for request in &requests[requests_before..] {
        assert!(
            request_header(request, "If-None-Match").is_some(),
            "conditional request expected: {request}"
        );
    }
    let not_modified: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE source_key = 'GIOS' AND status = 'NOT_MODIFIED'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(not_modified, 4);
    let fetched_after: chrono::DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM env_current c
         JOIN env_stations s ON s.id = c.station_id WHERE s.source_key = 'GIOS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(fetched_after, fetched_before, "304 skips the rewrite");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn gios_page_n_and_single_station_errors_are_recorded_without_first_page_only_success(
    pool: PgPool,
) {
    let mock = MockHttp::start(|request| {
        let path = request_target(request);
        if path.starts_with("/pjp-api/v1/rest/station/findAll") {
            let page = query_param(request, "page").unwrap_or_default();
            if page == "1" {
                return MockReply::status("500 Internal Server Error");
            }
            let body = serde_json::to_vec(&json!({
                "Lista stacji pomiarowych": [gios_station_row(52, "Legnica", "51.204503", "16.180513")],
                "totalPages": 2,
            }))
            .unwrap();
            return MockReply::ok(body);
        }
        MockReply::status("404 Not Found")
    })
    .await;
    configure_source(
        &pool,
        "GIOS",
        &format!("{}/pjp-api/v1/rest", mock.base_url),
        0,
        50,
    )
    .await;

    let error = run_source(&pool, WorkerSource::GiosAirQuality)
        .await
        .expect_err("page 2 failure aborts the list");
    assert!(
        error.to_string().contains("500"),
        "unexpected error: {error}"
    );
    let (status, next): (String, Option<chrono::DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'GIOS' AND request_key = 'gios:list:page:1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "ERROR");
    assert!(next.is_some(), "a page error records next_allowed_at");
    let ok_page0: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE source_key = 'GIOS' AND request_key = 'gios:list:page:0' AND status = 'OK'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        ok_page0, 0,
        "page 1 must not record a first-page-only success"
    );
    let freshness: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'GIOS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(freshness, None);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn gios_single_station_error_is_recorded_per_station_key(pool: PgPool) {
    let mock = MockHttp::start(|request| {
        let path = request_target(request);
        if path.starts_with("/pjp-api/v1/rest/station/findAll") {
            let body = serde_json::to_vec(&json!({
                "Lista stacji pomiarowych": [
                    gios_station_row(52, "Legnica", "51.204503", "16.180513"),
                    gios_station_row(53, "Wrocław", "51.1", "17.0"),
                ],
                "totalPages": 1,
            }))
            .unwrap();
            return MockReply::ok(body);
        }
        if path.ends_with("/aqindex/getIndex/53") {
            return MockReply::status("502 Bad Gateway");
        }
        MockReply::ok(gios_index_body(52, 1))
    })
    .await;
    configure_source(
        &pool,
        "GIOS",
        &format!("{}/pjp-api/v1/rest", mock.base_url),
        0,
        50,
    )
    .await;

    let error = run_source(&pool, WorkerSource::GiosAirQuality)
        .await
        .expect_err("1 of 2 station failures is above the 10% threshold");
    assert!(error.to_string().contains("index sweep failed"));
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT request_key, status FROM fetch_cache
         WHERE source_key = 'GIOS' AND request_key LIKE 'gios:index:%' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            ("gios:index:52".to_string(), "OK".to_string()),
            ("gios:index:53".to_string(), "ERROR".to_string()),
        ]
    );
    let next: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_cache
         WHERE source_key = 'GIOS' AND request_key = 'gios:index:53'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(next.is_some());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn gios_production_interval_runs_pages_and_indices_with_one_reservation(pool: PgPool) {
    let mock = MockHttp::start(|request| {
        let path = request_target(request);
        if path.starts_with("/pjp-api/v1/rest/station/findAll") {
            let page = query_param(request, "page").unwrap_or_default();
            let rows = if page == "0" {
                vec![gios_station_row(52, "Legnica", "51.204503", "16.180513")]
            } else {
                vec![gios_station_row(53, "Wrocław", "51.1", "17.0")]
            };
            let body = serde_json::to_vec(&json!({
                "Lista stacji pomiarowych": rows,
                "totalPages": 2,
            }))
            .unwrap();
            return MockReply::ok(body);
        }
        if let Some(rest) = path.strip_prefix("/pjp-api/v1/rest/aqindex/getIndex/") {
            let id: i64 = rest.split('?').next().unwrap().parse().unwrap();
            return MockReply::ok(gios_index_body(id, 1));
        }
        MockReply::status("404 Not Found")
    })
    .await;
    configure_source(
        &pool,
        "GIOS",
        &format!("{}/pjp-api/v1/rest", mock.base_url),
        3600,
        24,
    )
    .await;

    let stats = run_source(&pool, WorkerSource::GiosAirQuality)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 2);
    assert_eq!(mock.requests().len(), 4, "two list pages plus two indices");
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'GIOS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one run-level reservation covers all requests");

    let second = run_source(&pool, WorkerSource::GiosAirQuality)
        .await
        .unwrap()
        .unwrap();
    assert!(
        second.skipped,
        "production interval gate blocks the next run"
    );
    assert_eq!(
        mock.requests().len(),
        4,
        "skipped run makes no HTTP request"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn gios_run_budget_exhaustion_skips_without_http_or_writes(pool: PgPool) {
    let mock = MockHttp::start(|_| MockReply::ok(gios_index_body(52, 1))).await;
    configure_source(
        &pool,
        "GIOS",
        &format!("{}/pjp-api/v1/rest", mock.base_url),
        0,
        0,
    )
    .await;
    let stats = run_source(&pool, WorkerSource::GiosAirQuality)
        .await
        .unwrap()
        .unwrap();
    assert!(stats.skipped);
    assert!(mock.requests().is_empty());
    let rows: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM env_stations WHERE source_key = 'GIOS'),
                (SELECT count(*) FROM env_current c
                 JOIN env_stations s ON s.id = c.station_id
                 WHERE s.source_key = 'GIOS')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, (0, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn gios_request_cap_stops_sweep_before_writes(pool: PgPool) {
    let total_stations = worker_runtime::sources::gios_air_quality::MAX_REQUESTS_PER_RUN + 5;
    let stations: Vec<Value> = (0..total_stations)
        .map(|index| {
            let id = 5000 + index as i64;
            gios_station_row(
                id,
                &format!("Station {index}"),
                &format!("{:.5}", 51.0 + (index as f64) * 0.001),
                &format!("{:.5}", 20.0 + (index as f64) * 0.001),
            )
        })
        .collect();
    let mock = MockHttp::start(move |request| {
        let path = request_target(request);
        if path.starts_with("/pjp-api/v1/rest/station/findAll") {
            let body = serde_json::to_vec(&json!({
                "Lista stacji pomiarowych": stations,
                "totalPages": 1,
            }))
            .unwrap();
            return MockReply::ok(body);
        }
        if let Some(rest) = path.strip_prefix("/pjp-api/v1/rest/aqindex/getIndex/") {
            let id: i64 = rest.split('?').next().unwrap().parse().unwrap();
            return MockReply::ok(gios_index_body(id, 1));
        }
        MockReply::status("404 Not Found")
    })
    .await;
    configure_source(
        &pool,
        "GIOS",
        &format!("{}/pjp-api/v1/rest", mock.base_url),
        0,
        50,
    )
    .await;

    let error = run_source(&pool, WorkerSource::GiosAirQuality)
        .await
        .expect_err("the sweep exceeds the documented per-run request cap");
    assert!(
        error.to_string().contains("request cap"),
        "unexpected error: {error}"
    );
    assert!(
        mock.requests().len() <= worker_runtime::sources::gios_air_quality::MAX_REQUESTS_PER_RUN,
        "no request may exceed the cap, saw {}",
        mock.requests().len()
    );
    let (stations, current): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM env_stations WHERE source_key = 'GIOS'),
                (SELECT count(*) FROM env_current c
                 JOIN env_stations s ON s.id = c.station_id
                 WHERE s.source_key = 'GIOS')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stations, 0, "cap exhaustion writes no partial stations");
    assert_eq!(current, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn wfs_pagination_uses_per_page_keys_conditional_get_and_budget(pool: PgPool) {
    let page_body = |features: Vec<Value>| {
        serde_json::to_vec(&json!({
            "type": "FeatureCollection",
            "features": features,
            "numberMatched": 2,
            "numberReturned": features.len(),
            "crs": {"type": "name", "properties": {"name": "urn:ogc:def:crs:EPSG::4326"}},
        }))
        .unwrap()
    };
    let first = page_body(vec![json!({
        "type": "Feature",
        "id": "a",
        "geometry": {"type": "Point", "coordinates": [18.0, 55.0]},
        "properties": {},
    })]);
    let second = page_body(vec![json!({
        "type": "Feature",
        "id": "b",
        "geometry": {"type": "Point", "coordinates": [19.0, 55.0]},
        "properties": {},
    })]);
    let mock = MockHttp::start(move |request| {
        let target = request_target(request);
        if request_header(request, "If-None-Match").as_deref() == Some("\"wfs-page\"") {
            return MockReply::not_modified();
        }
        if target.contains("startIndex=0") {
            return MockReply::ok(first.clone()).with_header("ETag", "\"wfs-page\"");
        }
        if target.contains("startIndex=1") {
            return MockReply::ok(second.clone()).with_header("ETag", "\"wfs-page\"");
        }
        MockReply::status("404 Not Found")
    })
    .await;
    configure_source(&pool, "SIPAM", &format!("{}/ows", mock.base_url), 0, 20).await;
    let client = wfs::client("rf-platform-test/0.1").unwrap();
    let url = wfs::layer_url(&format!("{}/ows", mock.base_url), "SIPAM:a_view_port", 0).unwrap();
    let cap = http_cache::RequestCap::new(100);
    let cache = wfs::WfsCache {
        pool: &pool,
        source_key: "SIPAM",
        key_prefix: "sipam:a_view_port:4326",
        now: Utc::now(),
        cap: &cap,
    };
    let collection = wfs::fetch_features(&client, &url, "rf-platform-test/0.1", Some(&cache))
        .await
        .unwrap();
    assert_eq!(collection.features.len(), 2);
    assert!(!collection.unchanged);

    let keys: Vec<(String, String)> = sqlx::query_as(
        "SELECT request_key, status FROM fetch_cache
         WHERE source_key = 'SIPAM' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        keys,
        vec![
            (
                "sipam:a_view_port:4326:page:0".to_string(),
                "OK".to_string()
            ),
            (
                "sipam:a_view_port:4326:page:1".to_string(),
                "OK".to_string()
            ),
        ]
    );
    let etag: Option<String> = sqlx::query_scalar(
        "SELECT etag FROM fetch_cache WHERE source_key = 'SIPAM'
         AND request_key = 'sipam:a_view_port:4326:page:0'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(etag.as_deref(), Some("\"wfs-page\""));
    // Direct fetch_features calls do not reserve the run budget; the worker
    // entry point owns the single run-level reservation.

    let cap = http_cache::RequestCap::new(100);
    let cache = wfs::WfsCache {
        pool: &pool,
        source_key: "SIPAM",
        key_prefix: "sipam:a_view_port:4326",
        now: Utc::now(),
        cap: &cap,
    };
    let again = wfs::fetch_features(&client, &url, "rf-platform-test/0.1", Some(&cache))
        .await
        .unwrap();
    assert!(again.unchanged);
    assert!(again.features.is_empty(), "304 skips parsing");
    let not_modified: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE source_key = 'SIPAM' AND status = 'NOT_MODIFIED'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        not_modified, 2,
        "both changed-layer pages were proven unchanged"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn wfs_304_without_prior_content_hash_fails_closed_on_first_and_probe_pages(pool: PgPool) {
    let mock = MockHttp::start(|_| MockReply::not_modified()).await;
    configure_source(&pool, "SIPAM", &format!("{}/ows", mock.base_url), 0, 20).await;
    let client = wfs::client("rf-platform-test/0.1").unwrap();
    let url = wfs::layer_url(&format!("{}/ows", mock.base_url), "SIPAM:a_view_port", 0).unwrap();
    let cap = http_cache::RequestCap::new(10);
    let cache = wfs::WfsCache {
        pool: &pool,
        source_key: "SIPAM",
        key_prefix: "sipam:a_view_port:4326",
        now: Utc::now(),
        cap: &cap,
    };
    let error = wfs::fetch_features(&client, &url, "rf-platform-test/0.1", Some(&cache))
        .await
        .expect_err("304 without any cached content hash must fail closed");
    let message = format!("{error:#}");
    assert!(message.contains("no cached content hash"), "{message}");
    assert!(message.contains("startIndex 0"), "{message}");
    let cached: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fetch_cache WHERE source_key = 'SIPAM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        cached, 0,
        "failed 304 must not persist a NOT_MODIFIED cache row"
    );
    assert_eq!(mock.requests().len(), 1);

    // Page 0 has a valid prior hash so it returns unchanged, but a known page
    // probe (page 1) lacks a cached hash and also returns 304: the probe must
    // fail closed instead of trusting an unverified page.
    sqlx::query(
        "INSERT INTO fetch_cache
             (source_key, request_key, etag, content_sha256, fetched_at, status)
         VALUES
             ('SIPAM', 'sipam:a_view_port:4326:page:0', '\"p0\"', $1, now(), 'OK'),
             ('SIPAM', 'sipam:a_view_port:4326:page:1', '\"p1\"', NULL, now(), 'OK')",
    )
    .bind("a".repeat(64))
    .execute(&pool)
    .await
    .unwrap();
    let cap = http_cache::RequestCap::new(10);
    let cache = wfs::WfsCache {
        pool: &pool,
        source_key: "SIPAM",
        key_prefix: "sipam:a_view_port:4326",
        now: Utc::now(),
        cap: &cap,
    };
    let error = wfs::fetch_features(&client, &url, "rf-platform-test/0.1", Some(&cache))
        .await
        .expect_err("304 on unverified probe page must fail closed");
    let message = format!("{error:#}");
    assert!(message.contains("no cached content hash"), "{message}");
    assert!(message.contains("startIndex 1"), "{message}");
    assert_eq!(mock.requests().len(), 3, "page 0 plus one probe request");
    let statuses: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT request_key, status, content_sha256 FROM fetch_cache
         WHERE source_key = 'SIPAM' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        statuses,
        vec![
            (
                "sipam:a_view_port:4326:page:0".to_string(),
                "OK".to_string(),
                Some("a".repeat(64))
            ),
            (
                "sipam:a_view_port:4326:page:1".to_string(),
                "OK".to_string(),
                None
            ),
        ],
        "failed probe must not commit deferred NOT_MODIFIED writes"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn wfs_page_error_records_error_on_that_page_key_and_budget_exhaustion_stops_http(
    pool: PgPool,
) {
    let page_body = serde_json::to_vec(&json!({
        "type": "FeatureCollection",
        "features": [{
            "type": "Feature",
            "id": "a",
            "geometry": {"type": "Point", "coordinates": [18.0, 55.0]},
            "properties": {},
        }],
        "numberMatched": 2,
        "numberReturned": 1,
        "crs": {"type": "name", "properties": {"name": "urn:ogc:def:crs:EPSG::4326"}},
    }))
    .unwrap();
    let mock = MockHttp::start(move |request| {
        if request_target(request).contains("startIndex=0") {
            MockReply::ok(page_body.clone())
        } else {
            MockReply::status("500 Internal Server Error")
        }
    })
    .await;
    configure_source(
        &pool,
        "EMODNET_BATHY",
        &format!("{}/wfs", mock.base_url),
        0,
        10,
    )
    .await;
    let client = wfs::client("rf-platform-test/0.1").unwrap();
    let url = wfs::layer_url(&format!("{}/wfs", mock.base_url), "emodnet:contours", 0).unwrap();
    let cap = http_cache::RequestCap::new(100);
    let cache = wfs::WfsCache {
        pool: &pool,
        source_key: "EMODNET_BATHY",
        key_prefix: "emodnet_bathy:wfs:contours:pl:bbox",
        now: Utc::now(),
        cap: &cap,
    };
    let error = wfs::fetch_features(&client, &url, "rf-platform-test/0.1", Some(&cache))
        .await
        .expect_err("page 2 fails");
    assert!(format!("{error:#}").contains("500"));
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT request_key, status FROM fetch_cache
         WHERE source_key = 'EMODNET_BATHY' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![(
            "emodnet_bathy:wfs:contours:pl:bbox:page:1".to_string(),
            "ERROR".to_string()
        )],
        "page success is deferred so a later page failure cannot mark the source fresh"
    );
    let next: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_cache WHERE source_key = 'EMODNET_BATHY'
         AND request_key = 'emodnet_bathy:wfs:contours:pl:bbox:page:1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(next.is_some());

    // Per-run request cap exhaustion on a later page stops HTTP before the denied request.
    sqlx::query("DELETE FROM fetch_cache WHERE source_key = 'EMODNET_BATHY'")
        .execute(&pool)
        .await
        .unwrap();
    let requests_before = mock.requests().len();
    let cap = http_cache::RequestCap::new(1);
    let cache = wfs::WfsCache {
        pool: &pool,
        source_key: "EMODNET_BATHY",
        key_prefix: "emodnet_bathy:wfs:contours:pl:bbox",
        now: Utc::now(),
        cap: &cap,
    };
    let error = wfs::fetch_features(&client, &url, "rf-platform-test/0.1", Some(&cache))
        .await
        .expect_err("page 2 has no request-cap slot");
    assert!(
        error.to_string().contains("request cap"),
        "unexpected error: {error}"
    );
    assert_eq!(
        mock.requests().len() - requests_before,
        1,
        "the denied page sends no HTTP request"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn atlas_page2_304_composes_from_domain_rows_and_page2_error_records_error_key(pool: PgPool) {
    let build = |count: usize, start: i64, total: usize, status_id: i64| -> Vec<u8> {
        let results: Vec<Value> = (start..start + count as i64)
            .map(|id| {
                json!({
                    "id": id,
                    "status": {"id": status_id, "name": "Connected"},
                    "country_code": "PL",
                    "asn_v4": 1000 + id,
                    "is_anchor": false,
                    "is_public": true,
                    "tags": [{"name": "Fibre", "slug": "fibre"}],
                    "prefix_v4": "192.0.2.0/24",
                    "first_connected": 1_300_000_000_i64,
                    "last_connected": 1_790_000_000_i64,
                    "total_uptime": 1000,
                    "geometry": {"type": "Point", "coordinates": [19.0, 52.0]},
                })
            })
            .collect();
        serde_json::to_vec(&json!({"count": total, "results": results})).unwrap()
    };
    // mode 0: both pages 200; mode 1: page1 304 + page2 200 changed (count ok);
    // mode 2: page1 304 + page2 200 incomplete count.
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        move |request| {
            let page = query_param(request, "page").unwrap_or_default();
            let current = *mode.lock().unwrap();
            if page == "1" {
                if current >= 1
                    && request_header(request, "If-None-Match").as_deref()
                        == Some("\"atlas-page1\"")
                {
                    return MockReply::not_modified();
                }
                return MockReply::ok(build(500, 1, 830, 1)).with_header("ETag", "\"atlas-page1\"");
            }
            if page == "2" {
                if current == 0
                    && request_header(request, "If-None-Match").as_deref()
                        == Some("\"atlas-page2\"")
                {
                    return MockReply::not_modified();
                }
                if current == 2 {
                    return MockReply::ok(build(329, 501, 830, 1))
                        .with_header("ETag", "\"atlas-page2-b\"");
                }
                if current == 1 {
                    return MockReply::ok(build(330, 501, 830, 2))
                        .with_header("ETag", "\"atlas-page2-b\"");
                }
                return MockReply::ok(build(330, 501, 830, 1))
                    .with_header("ETag", "\"atlas-page2\"");
            }
            MockReply::status("404 Not Found")
        }
    })
    .await;
    configure_source(&pool, "RIPE_ATLAS", &mock.base_url, 0, 20).await;

    let first = run_source(&pool, WorkerSource::Atlas)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.seen, 830);
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT request_key FROM fetch_cache WHERE source_key = 'RIPE_ATLAS' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        keys,
        vec!["atlas:page:1".to_string(), "atlas:page:2".to_string()]
    );
    let combined_hash_key: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache WHERE source_key = 'RIPE_ATLAS'
         AND request_key LIKE '%page=1%'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(combined_hash_key, 0, "raw URL page1 key is gone");
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'RIPE_ATLAS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one run-level reservation");

    let fetched_before: chrono::DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM infra_atlas_probe")
            .fetch_one(&pool)
            .await
            .unwrap();

    // Page 1 is 304; page 2 changed and is incomplete. The run fails closed
    // using the previous page-1 domain rows and writes nothing.
    *mode.lock().unwrap() = 2;
    let error = run_source(&pool, WorkerSource::Atlas)
        .await
        .expect_err("an incomplete snapshot fails closed");
    assert!(
        error.to_string().contains("count") || error.to_string().contains("incomplete"),
        "unexpected error: {error}"
    );
    let after: chrono::DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM infra_atlas_probe")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        after, fetched_before,
        "a failed snapshot does not rewrite rows"
    );
    let (page1_status, page1_etag): (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache WHERE source_key = 'RIPE_ATLAS'
         AND request_key = 'atlas:page:1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        page1_status, "OK",
        "a 304 on page 1 is not persisted when page 2 fails"
    );
    assert_eq!(page1_etag.as_deref(), Some("\"atlas-page1\""));

    // Page 1 is 304; page 2 is a complete changed page. Compose the full
    // snapshot from the existing domain rows for page 1 plus the new page 2.
    sqlx::query(
        "UPDATE fetch_budget
         SET next_allowed_at = now() - interval '1 second',
             last_request_at = now() - interval '1 hour'
         WHERE source_key = 'RIPE_ATLAS'",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE fetch_cache
         SET next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'RIPE_ATLAS'",
    )
    .execute(&pool)
    .await
    .unwrap();
    *mode.lock().unwrap() = 1;
    let second = run_source(&pool, WorkerSource::Atlas)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.seen, 830);
    assert_eq!(
        counts(&pool).await,
        (830, 830),
        "no probes are lost when page 1 composes from domain rows"
    );
    let page1_probe_status: i64 =
        sqlx::query_scalar("SELECT status_id::bigint FROM infra_atlas_probe WHERE probe_id = 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(page1_probe_status, 1, "existing page-1 row is preserved");
    let page2_probe_status: i64 =
        sqlx::query_scalar("SELECT status_id::bigint FROM infra_atlas_probe WHERE probe_id = 501")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(page2_probe_status, 2, "changed page-2 row is rewritten");
    let last_success: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'RIPE_ATLAS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(last_success.is_some());
}

async fn counts(pool: &PgPool) -> (i64, i64) {
    sqlx::query_as("SELECT count(*), count(*) FILTER (WHERE active) FROM infra_atlas_probe")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn osm_overpass_post_has_no_conditional_headers_uses_per_query_endpoint_keys_and_hash_skip(
    pool: PgPool,
) {
    let body = serde_json::to_vec(&json!({
        "version": 0.6,
        "elements": [{
            "type": "node",
            "id": 42,
            "lat": 52.0,
            "lon": 21.0,
            "tags": {"man_made": "tower", "tower:type": "communication"},
        }],
    }))
    .unwrap();
    let body = Arc::new(body);
    let mock = MockHttp::start({
        let body = body.clone();
        move |_request| MockReply::ok(body.as_ref().clone())
    })
    .await;
    configure_source(
        &pool,
        "OSM",
        &format!("{}/api/interpreter", mock.base_url),
        0,
        100,
    )
    .await;

    let stats = run_once_builder(
        &pool,
        worker_runtime::sources::osm_overpass::run_with_endpoints(
            &pool,
            &[format!("{}/api/interpreter", mock.base_url)],
        ),
    )
    .await;
    assert_eq!(stats.seen, 1);
    let requests = mock.requests();
    assert_eq!(requests.len(), 16);
    for request in &requests {
        assert!(
            request_header(request, "If-None-Match").is_none(),
            "POST must not send If-None-Match: {request}"
        );
        assert!(
            request_header(request, "If-Modified-Since").is_none(),
            "POST must not send If-Modified-Since: {request}"
        );
    }
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT request_key FROM fetch_cache WHERE source_key = 'OSM' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(keys.len(), 16);
    assert!(
        keys.iter()
            .any(|key| key.starts_with("osm:overpass:pl-dolnoslaskie:mock-")),
        "expected a redacted mock endpoint alias: {keys:?}"
    );
    for key in &keys {
        assert!(!key.contains("http"), "no raw URL in key: {key}");
        assert!(!key.contains('?'), "no query in key: {key}");
    }
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'OSM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one run-level reservation");

    let fetched_before: chrono::DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM external_sites WHERE source='OSM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let before_requests = mock.requests().len();
    let second = run_once_builder(
        &pool,
        worker_runtime::sources::osm_overpass::run_with_endpoints(
            &pool,
            &[format!("{}/api/interpreter", mock.base_url)],
        ),
    )
    .await;
    assert_eq!(second.seen, 1);
    assert_eq!(
        mock.requests().len() - before_requests,
        16,
        "unchanged content still revalidates via POST"
    );
    let fetched_after: chrono::DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM external_sites WHERE source='OSM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        fetched_after, fetched_before,
        "identical POST content skips parse/upsert rewrite"
    );
}

async fn run_once_builder(
    _pool: &PgPool,
    future: impl std::future::Future<Output = anyhow::Result<Option<worker_runtime::RunStats>>>,
) -> worker_runtime::RunStats {
    future.await.unwrap().unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn lorawan_paginates_with_per_offset_keys_conditional_get_and_budget(pool: PgPool) {
    let page1 = std::fs::read("tests/fixtures/pb_gateways_page1.json").unwrap();
    let page2 = std::fs::read("tests/fixtures/pb_gateways_page2.json").unwrap();
    let empty = std::fs::read("tests/fixtures/pb_gateways_empty.json").unwrap();
    let mock = MockHttp::start(move |request| {
        let etag = "\"lorawan-page\"";
        if request_header(request, "If-None-Match").as_deref() == Some(etag) {
            return MockReply::not_modified();
        }
        let offset = query_param(request, "offset").unwrap_or_default();
        let body = match offset.as_str() {
            "0" => page1.clone(),
            "1000" => page2.clone(),
            _ => empty.clone(),
        };
        MockReply::ok(body).with_header("ETag", etag)
    })
    .await;
    configure_source(
        &pool,
        "LORAWAN",
        &format!("{}/api/v2/gateways", mock.base_url),
        0,
        20,
    )
    .await;

    let stats = run_source(&pool, WorkerSource::LorawanGateways)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 4);
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT request_key, status FROM fetch_cache
         WHERE source_key = 'LORAWAN' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            ("lorawan:page:0".to_string(), "OK".to_string()),
            ("lorawan:page:1000".to_string(), "OK".to_string()),
            ("lorawan:page:2000".to_string(), "OK".to_string()),
        ]
    );
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'LORAWAN'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one run-level reservation");

    let synced_before: chrono::DateTime<Utc> =
        sqlx::query_scalar("SELECT max(last_synced_at) FROM lorawan_gateways")
            .fetch_one(&pool)
            .await
            .unwrap();
    let before_requests = mock.requests().len();
    let second = run_source(&pool, WorkerSource::LorawanGateways)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.seen, 4);
    assert_eq!(
        mock.requests().len() - before_requests,
        3,
        "all known page offsets are proven unchanged with conditional 304s"
    );
    let synced_after: chrono::DateTime<Utc> =
        sqlx::query_scalar("SELECT max(last_synced_at) FROM lorawan_gateways")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(synced_after, synced_before, "304 skips the rewrite");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn wfs_validation_error_records_error_on_the_current_page_key(pool: PgPool) {
    let body = |matched: u64, id: &str| {
        serde_json::to_vec(&json!({
            "type": "FeatureCollection",
            "features": [{
                "type": "Feature",
                "id": id,
                "geometry": {"type": "Point", "coordinates": [18.0, 55.0]},
                "properties": {},
            }],
            "numberMatched": matched,
            "numberReturned": 1,
            "crs": {"type": "name", "properties": {"name": "urn:ogc:def:crs:EPSG::4326"}},
        }))
        .unwrap()
    };
    let mock = MockHttp::start(move |request| {
        if request_target(request).contains("startIndex=0") {
            MockReply::ok(body(2, "a"))
        } else {
            MockReply::ok(body(3, "b"))
        }
    })
    .await;
    configure_source(&pool, "SIPAM", &format!("{}/ows", mock.base_url), 0, 20).await;
    let client = wfs::client("rf-platform-test/0.1").unwrap();
    let url = wfs::layer_url(&format!("{}/ows", mock.base_url), "SIPAM:a_view_port", 0).unwrap();
    let cap = http_cache::RequestCap::new(10);
    let cache = wfs::WfsCache {
        pool: &pool,
        source_key: "SIPAM",
        key_prefix: "sipam:a_view_port:4326",
        now: Utc::now(),
        cap: &cap,
    };
    let error = wfs::fetch_features(&client, &url, "rf-platform-test/0.1", Some(&cache))
        .await
        .expect_err("changing numberMatched aborts");
    assert!(format!("{error:#}").contains("numberMatched"));
    let rows: Vec<(String, String, Option<chrono::DateTime<Utc>>)> = sqlx::query_as(
        "SELECT request_key, status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'SIPAM' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![(
            "sipam:a_view_port:4326:page:1".to_string(),
            "ERROR".to_string(),
            rows[0].2
        )],
        "validation errors record ERROR on the failing page key"
    );
    assert!(rows[0].2.is_some());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn wfs_page0_304_still_detects_and_imports_a_changed_later_page(pool: PgPool) {
    let page = |id: &str| {
        serde_json::to_vec(&json!({
            "type": "FeatureCollection",
            "features": [{
                "type": "Feature",
                "id": id,
                "geometry": {"type": "Point", "coordinates": [18.0, 55.0]},
                "properties": {},
            }],
            "numberMatched": 2,
            "numberReturned": 1,
            "crs": {"type": "name", "properties": {"name": "urn:ogc:def:crs:EPSG::4326"}},
        }))
        .unwrap()
    };
    let changed = Arc::new(Mutex::new(false));
    let mock = MockHttp::start({
        let changed = changed.clone();
        move |request| {
            let target = request_target(request);
            let is_changed = *changed.lock().unwrap();
            if target.contains("startIndex=0") {
                if is_changed
                    && request_header(request, "If-None-Match").as_deref() == Some("\"p0\"")
                {
                    return MockReply::not_modified();
                }
                return MockReply::ok(page("a")).with_header("ETag", "\"p0\"");
            }
            if is_changed {
                MockReply::ok(page("c")).with_header("ETag", "\"p1b\"")
            } else {
                MockReply::ok(page("b")).with_header("ETag", "\"p1\"")
            }
        }
    })
    .await;
    configure_source(&pool, "SIPAM", &format!("{}/ows", mock.base_url), 0, 20).await;
    let client = wfs::client("rf-platform-test/0.1").unwrap();
    let url = wfs::layer_url(&format!("{}/ows", mock.base_url), "SIPAM:a_view_port", 0).unwrap();
    let cap = http_cache::RequestCap::new(10);
    let cache = wfs::WfsCache {
        pool: &pool,
        source_key: "SIPAM",
        key_prefix: "sipam:a_view_port:4326",
        now: Utc::now(),
        cap: &cap,
    };
    let first = wfs::fetch_features(&client, &url, "rf-platform-test/0.1", Some(&cache))
        .await
        .unwrap();
    let ids = |collection: &wfs::FeatureCollection| {
        collection
            .features
            .iter()
            .filter_map(|feature| feature.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&first), vec!["a", "b"]);

    *changed.lock().unwrap() = true;
    let cap = http_cache::RequestCap::new(10);
    let cache = wfs::WfsCache {
        pool: &pool,
        source_key: "SIPAM",
        key_prefix: "sipam:a_view_port:4326",
        now: Utc::now(),
        cap: &cap,
    };
    let second = wfs::fetch_features(&client, &url, "rf-platform-test/0.1", Some(&cache))
        .await
        .unwrap();
    assert!(
        !second.unchanged,
        "a changed later page must not be skipped"
    );
    assert_eq!(ids(&second), vec!["a", "c"]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn lorawan_page0_304_detects_and_imports_a_changed_later_page(pool: PgPool) {
    let changed = Arc::new(Mutex::new(false));
    let mock = MockHttp::start({
        let changed = changed.clone();
        move |request| {
            let is_changed = *changed.lock().unwrap();
            let offset = query_param(request, "offset").unwrap_or_default();
            let conditional = request_header(request, "If-None-Match").is_some();
            match offset.as_str() {
                "0" => {
                    if is_changed && conditional {
                        return MockReply::not_modified();
                    }
                    MockReply::ok(std::fs::read("tests/fixtures/pb_gateways_page1.json").unwrap())
                        .with_header("ETag", "\"p0\"")
                }
                "1000" if is_changed => {
                    let mut page2: Value = serde_json::from_slice(
                        &std::fs::read("tests/fixtures/pb_gateways_page2.json").unwrap(),
                    )
                    .unwrap();
                    page2[0]["clusterID"] = json!("eu1.changed");
                    MockReply::ok(serde_json::to_vec(&page2).unwrap())
                        .with_header("ETag", "\"p1b\"")
                }
                "1000" => {
                    MockReply::ok(std::fs::read("tests/fixtures/pb_gateways_page2.json").unwrap())
                        .with_header("ETag", "\"p1\"")
                }
                _ => MockReply::ok(std::fs::read("tests/fixtures/pb_gateways_empty.json").unwrap())
                    .with_header("ETag", "\"p2\""),
            }
        }
    })
    .await;
    configure_source(
        &pool,
        "LORAWAN",
        &format!("{}/api/v2/gateways", mock.base_url),
        0,
        60,
    )
    .await;
    run_source(&pool, WorkerSource::LorawanGateways)
        .await
        .unwrap()
        .unwrap();

    *changed.lock().unwrap() = true;
    run_source(&pool, WorkerSource::LorawanGateways)
        .await
        .unwrap()
        .unwrap();
    let clusters: Vec<Option<String>> =
        sqlx::query_scalar("SELECT cluster_id FROM lorawan_gateways ORDER BY external_id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(
        clusters
            .iter()
            .any(|cluster| cluster.as_deref() == Some("eu1.changed")),
        "a page0 304 must not hide a changed page1: {clusters:?}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn lorawan_page_n_304_after_unchanged_200s_skips_rewrite(pool: PgPool) {
    let mock = MockHttp::start(|request| {
        let offset = query_param(request, "offset").unwrap_or_default();
        let conditional = request_header(request, "If-None-Match").is_some();
        if offset == "1000" && conditional {
            return MockReply::not_modified().with_header("ETag", "\"p1\"");
        }
        let body = match offset.as_str() {
            "0" => std::fs::read("tests/fixtures/pb_gateways_page1.json").unwrap(),
            "1000" => std::fs::read("tests/fixtures/pb_gateways_page2.json").unwrap(),
            _ => std::fs::read("tests/fixtures/pb_gateways_empty.json").unwrap(),
        };
        let etag = format!("\"p{offset}\"");
        MockReply::ok(body).with_header("ETag", &etag)
    })
    .await;
    configure_source(
        &pool,
        "LORAWAN",
        &format!("{}/api/v2/gateways", mock.base_url),
        0,
        60,
    )
    .await;
    run_source(&pool, WorkerSource::LorawanGateways)
        .await
        .unwrap()
        .unwrap();
    let synced_before: chrono::DateTime<Utc> =
        sqlx::query_scalar("SELECT max(last_synced_at) FROM lorawan_gateways")
            .fetch_one(&pool)
            .await
            .unwrap();
    let stats = run_source(&pool, WorkerSource::LorawanGateways)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.changed, 0);
    let synced_after: chrono::DateTime<Utc> =
        sqlx::query_scalar("SELECT max(last_synced_at) FROM lorawan_gateways")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        synced_after, synced_before,
        "unchanged snapshot skips rewrite"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn lorawan_changed_page_followed_by_304_refetches_full_snapshot_without_hiding(pool: PgPool) {
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        move |request| {
            let offset = query_param(request, "offset").unwrap_or_default();
            let conditional = request_header(request, "If-None-Match").is_some();
            let current = *mode.lock().unwrap();
            match offset.as_str() {
                "0" => {
                    let (body, etag) = if current == 0 {
                        (
                            std::fs::read("tests/fixtures/pb_gateways_page1.json").unwrap(),
                            "\"p0\"",
                        )
                    } else {
                        let mut page: Value = serde_json::from_slice(
                            &std::fs::read("tests/fixtures/pb_gateways_page1.json").unwrap(),
                        )
                        .unwrap();
                        for row in page.as_array_mut().unwrap() {
                            row["clusterID"] = json!("eu1.updated");
                        }
                        (serde_json::to_vec(&page).unwrap(), "\"p0b\"")
                    };
                    MockReply::ok(body).with_header("ETag", etag)
                }
                "1000" => {
                    if current == 1 && conditional {
                        return MockReply::not_modified().with_header("ETag", "\"p1\"");
                    }
                    MockReply::ok(std::fs::read("tests/fixtures/pb_gateways_page2.json").unwrap())
                        .with_header("ETag", "\"p1\"")
                }
                _ => {
                    if current == 1 && conditional {
                        return MockReply::not_modified().with_header("ETag", "\"p2\"");
                    }
                    MockReply::ok(std::fs::read("tests/fixtures/pb_gateways_empty.json").unwrap())
                        .with_header("ETag", "\"p2\"")
                }
            }
        }
    })
    .await;
    configure_source(
        &pool,
        "LORAWAN",
        &format!("{}/api/v2/gateways", mock.base_url),
        0,
        60,
    )
    .await;
    run_source(&pool, WorkerSource::LorawanGateways)
        .await
        .unwrap()
        .unwrap();
    let visible = |pool: PgPool| async move {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM lorawan_gateways
             WHERE hidden_at IS NULL AND retired_at IS NULL",
        )
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    assert_eq!(visible(pool.clone()).await, 4);
    let before = mock.requests().len();

    *mode.lock().unwrap() = 1;
    let stats = run_source(&pool, WorkerSource::LorawanGateways)
        .await
        .unwrap()
        .unwrap();
    assert!(stats.changed > 0);
    assert_eq!(
        mock.requests().len() - before,
        5,
        "page0 200, page1 304, then an unconditional full refetch of all three pages"
    );
    assert_eq!(
        visible(pool.clone()).await,
        4,
        "a 304 after a changed page must not hide trailing gateways"
    );
    let hidden: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM lorawan_gateways
         WHERE hidden_at IS NOT NULL OR retired_at IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(hidden, 0, "no gateway is hidden or retired");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn atlas_page1_fresh_then_page2_backoff_does_not_advance_freshness_and_retry_imports(
    pool: PgPool,
) {
    let build = |count: usize, start: i64, total: usize, status_id: i64| -> Vec<u8> {
        let results: Vec<Value> = (start..start + count as i64)
            .map(|id| {
                json!({
                    "id": id,
                    "status": {"id": status_id, "name": "Connected"},
                    "country_code": "PL",
                    "asn_v4": 1000 + id,
                    "is_anchor": false,
                    "is_public": true,
                    "tags": [{"name": "Fibre", "slug": "fibre"}],
                    "prefix_v4": "192.0.2.0/24",
                    "first_connected": 1_300_000_000_i64,
                    "last_connected": 1_790_000_000_i64,
                    "total_uptime": 1000,
                    "geometry": {"type": "Point", "coordinates": [19.0, 52.0]},
                })
            })
            .collect();
        serde_json::to_vec(&json!({"count": total, "results": results})).unwrap()
    };
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        move |request| {
            let page = query_param(request, "page").unwrap_or_default();
            let current = *mode.lock().unwrap();
            let conditional = request_header(request, "If-None-Match");
            if page == "1" {
                let status = if current == 0 { 1 } else { 2 };
                let etag = if current == 0 {
                    "\"atlas-page1-v1\""
                } else {
                    "\"atlas-page1-v2\""
                };
                if current == 3 && conditional.as_deref() == Some(etag) {
                    return MockReply::not_modified();
                }
                return MockReply::ok(build(500, 1, 830, status)).with_header("ETag", etag);
            }
            if page == "2" {
                let etag = "\"atlas-page2-v1\"";
                if current >= 1 && conditional.as_deref() == Some(etag) {
                    return MockReply::not_modified();
                }
                return MockReply::ok(build(330, 501, 830, 1)).with_header("ETag", etag);
            }
            MockReply::status("404 Not Found")
        }
    })
    .await;
    configure_source(&pool, "RIPE_ATLAS", &mock.base_url, 0, 20).await;
    run_source(&pool, WorkerSource::Atlas)
        .await
        .unwrap()
        .unwrap();
    let previous: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'RIPE_ATLAS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(previous.is_some());

    sqlx::query(
        "UPDATE fetch_cache SET status = 'ERROR', next_allowed_at = now() + interval '5 minutes'
         WHERE source_key = 'RIPE_ATLAS' AND request_key = 'atlas:page:2'",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE fetch_budget
         SET next_allowed_at = now() - interval '1 second',
             last_request_at = now() - interval '1 hour'
         WHERE source_key = 'RIPE_ATLAS'",
    )
    .execute(&pool)
    .await
    .unwrap();
    *mode.lock().unwrap() = 1;
    let before = mock.requests().len();
    let error = run_source(&pool, WorkerSource::Atlas)
        .await
        .expect_err("page 2 backoff fails the run");
    assert!(
        error.to_string().contains("page 2 is in cache backoff"),
        "{error}"
    );
    let requests = mock.requests();
    let page1 = requests[before..]
        .iter()
        .filter(|request| query_param(request, "page").as_deref() == Some("1"))
        .count();
    let page2 = requests[before..]
        .iter()
        .filter(|request| query_param(request, "page").as_deref() == Some("2"))
        .count();
    assert_eq!(page1, 1, "page 1 sends HTTP");
    assert_eq!(page2, 0, "backed-off page 2 sends no HTTP");
    let (page1_status, page1_etag): (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache
         WHERE source_key = 'RIPE_ATLAS' AND request_key = 'atlas:page:1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        page1_status, "OK",
        "page 1 success is deferred until page 2 succeeds"
    );
    assert_eq!(page1_etag.as_deref(), Some("\"atlas-page1-v1\""));
    let (after_failure, last_error): (Option<chrono::DateTime<Utc>>, Option<String>) =
        sqlx::query_as(
            "SELECT last_success_at, last_error FROM source_freshness WHERE source_key = 'RIPE_ATLAS'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after_failure, previous);
    assert!(last_error.is_some());

    sqlx::query(
        "UPDATE fetch_cache SET next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'RIPE_ATLAS' AND request_key = 'atlas:page:2'",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE fetch_budget
         SET next_allowed_at = now() - interval '1 second',
             last_request_at = now() - interval '1 hour'
         WHERE source_key = 'RIPE_ATLAS'",
    )
    .execute(&pool)
    .await
    .unwrap();
    run_source(&pool, WorkerSource::Atlas)
        .await
        .unwrap()
        .unwrap();
    let status_id: i64 =
        sqlx::query_scalar("SELECT status_id::bigint FROM infra_atlas_probe WHERE probe_id = 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status_id, 2, "the retry imports the page-1 update");
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM infra_atlas_probe WHERE active")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 830);
    let page1_etag: Option<String> = sqlx::query_scalar(
        "SELECT etag FROM fetch_cache
         WHERE source_key = 'RIPE_ATLAS' AND request_key = 'atlas:page:1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(page1_etag.as_deref(), Some("\"atlas-page1-v2\""));
    let last_error: Option<String> = sqlx::query_scalar(
        "SELECT last_error FROM source_freshness WHERE source_key = 'RIPE_ATLAS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(last_error.is_none());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn wfs_deferred_writes_only_commit_after_the_caller_commits(pool: PgPool) {
    let page = |id: &str| {
        serde_json::to_vec(&json!({
            "type": "FeatureCollection",
            "features": [{
                "type": "Feature",
                "id": id,
                "geometry": {"type": "Point", "coordinates": [18.0, 55.0]},
                "properties": {},
            }],
            "numberMatched": 2,
            "numberReturned": 1,
            "crs": {"type": "name", "properties": {"name": "urn:ogc:def:crs:EPSG::4326"}},
        }))
        .unwrap()
    };
    let changed = Arc::new(Mutex::new(false));
    let mock = MockHttp::start({
        let changed = changed.clone();
        move |request| {
            let later = request_target(request).contains("startIndex=1");
            let is_changed = *changed.lock().unwrap();
            let id = match (later, is_changed) {
                (false, false) => "a",
                (true, false) => "b",
                (false, true) => "a2",
                (true, true) => "b2",
            };
            let etag = format!("\"page-{id}\"");
            MockReply::ok(page(id)).with_header("ETag", &etag)
        }
    })
    .await;
    configure_source(&pool, "SIPAM", &format!("{}/ows", mock.base_url), 0, 20).await;
    let client = wfs::client("rf-platform-test/0.1").unwrap();
    let url = wfs::layer_url(&format!("{}/ows", mock.base_url), "SIPAM:a_view_port", 0).unwrap();
    let cap = http_cache::RequestCap::new(10);
    let cache = wfs::WfsCache {
        pool: &pool,
        source_key: "SIPAM",
        key_prefix: "sipam:a_view_port:4326",
        now: Utc::now(),
        cap: &cap,
    };
    let (collection, pending) =
        wfs::fetch_features_deferred(&client, &url, "rf-platform-test/0.1", Some(&cache))
            .await
            .unwrap();
    assert_eq!(collection.features.len(), 2);
    let cached: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fetch_cache WHERE source_key = 'SIPAM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cached, 0, "deferred fetch writes no cache rows");
    pending.commit(&cache).await.unwrap();
    let cached: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fetch_cache WHERE source_key = 'SIPAM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cached, 2);

    let old = "2026-01-01T00:00:00Z"
        .parse::<chrono::DateTime<Utc>>()
        .unwrap();
    sqlx::query("UPDATE source_freshness SET last_success_at = $1 WHERE source_key = 'SIPAM'")
        .bind(old)
        .execute(&pool)
        .await
        .unwrap();
    *changed.lock().unwrap() = true;
    let cap = http_cache::RequestCap::new(10);
    let cache = wfs::WfsCache {
        pool: &pool,
        source_key: "SIPAM",
        key_prefix: "sipam:a_view_port:4326",
        now: Utc::now(),
        cap: &cap,
    };
    let (changed_collection, pending) =
        wfs::fetch_features_deferred(&client, &url, "rf-platform-test/0.1", Some(&cache))
            .await
            .unwrap();
    assert_eq!(changed_collection.features.len(), 2);
    drop(pending);
    let (statuses, stored_etags, last_success): (Vec<String>, Vec<String>, Option<chrono::DateTime<Utc>>) = sqlx::query_as(
        "SELECT (SELECT array_agg(status ORDER BY request_key) FROM fetch_cache WHERE source_key = 'SIPAM'),
                (SELECT array_agg(etag ORDER BY request_key) FROM fetch_cache WHERE source_key = 'SIPAM'),
                (SELECT last_success_at FROM source_freshness WHERE source_key = 'SIPAM')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(statuses, vec!["OK".to_string(), "OK".to_string()]);
    assert_eq!(
        stored_etags,
        vec!["\"page-a\"".to_string(), "\"page-b\"".to_string()],
        "dropping pending writes leaves the previous validators untouched"
    );
    assert_eq!(last_success, Some(old));
}
