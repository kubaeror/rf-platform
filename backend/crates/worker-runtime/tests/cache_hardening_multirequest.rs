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
    assert_eq!(used, 4, "two list pages plus two station indices");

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
async fn gios_budget_exhaustion_mid_run_stops_http_and_writes_nothing(pool: PgPool) {
    let mock = MockHttp::start(|request| {
        let path = request_target(request);
        if path.starts_with("/pjp-api/v1/rest/station/findAll") {
            let body = serde_json::to_vec(&json!({
                "Lista stacji pomiarowych": [gios_station_row(52, "Legnica", "51.204503", "16.180513")],
                "totalPages": 1,
            }))
            .unwrap();
            return MockReply::ok(body);
        }
        MockReply::ok(gios_index_body(52, 1))
    })
    .await;
    configure_source(
        &pool,
        "GIOS",
        &format!("{}/pjp-api/v1/rest", mock.base_url),
        0,
        1,
    )
    .await;

    let error = run_source(&pool, WorkerSource::GiosAirQuality)
        .await
        .expect_err("the index request is denied by the daily budget");
    assert!(
        error.to_string().contains("budget"),
        "unexpected error: {error}"
    );
    assert_eq!(
        mock.requests().len(),
        1,
        "only the station-list page may be fetched"
    );
    let (stations, current, cache_ok): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM env_stations WHERE source_key = 'GIOS'),
                (SELECT count(*) FROM env_current c
                 JOIN env_stations s ON s.id = c.station_id
                 WHERE s.source_key = 'GIOS'),
                (SELECT count(*) FROM fetch_cache
                 WHERE source_key = 'GIOS' AND status = 'OK')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        stations, 0,
        "budget exhaustion must not write partial station rows"
    );
    assert_eq!(current, 0);
    assert_eq!(cache_ok, 0);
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
    let requests_started = std::sync::atomic::AtomicUsize::new(0);
    let cache = wfs::WfsCache {
        pool: &pool,
        source_key: "SIPAM",
        key_prefix: "sipam:a_view_port:4326",
        now: Utc::now(),
        requests_started: &requests_started,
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
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'SIPAM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 2, "one reservation per page");

    let requests_started = std::sync::atomic::AtomicUsize::new(0);
    let cache = wfs::WfsCache {
        pool: &pool,
        source_key: "SIPAM",
        key_prefix: "sipam:a_view_port:4326",
        now: Utc::now(),
        requests_started: &requests_started,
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
    assert_eq!(not_modified, 1);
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
    let requests_started = std::sync::atomic::AtomicUsize::new(0);
    let cache = wfs::WfsCache {
        pool: &pool,
        source_key: "EMODNET_BATHY",
        key_prefix: "emodnet_bathy:wfs:contours:pl:bbox",
        now: Utc::now(),
        requests_started: &requests_started,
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
        vec![
            (
                "emodnet_bathy:wfs:contours:pl:bbox:page:0".to_string(),
                "OK".to_string()
            ),
            (
                "emodnet_bathy:wfs:contours:pl:bbox:page:1".to_string(),
                "ERROR".to_string()
            ),
        ]
    );
    let next: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_cache WHERE source_key = 'EMODNET_BATHY'
         AND request_key = 'emodnet_bathy:wfs:contours:pl:bbox:page:1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(next.is_some());

    // Budget exhaustion on a later page stops HTTP before the denied request.
    configure_source(
        &pool,
        "EMODNET_BATHY",
        &format!("{}/wfs", mock.base_url),
        0,
        1,
    )
    .await;
    sqlx::query("DELETE FROM fetch_budget WHERE source_key = 'EMODNET_BATHY'")
        .execute(&pool)
        .await
        .unwrap();
    let requests_before = mock.requests().len();
    let requests_started = std::sync::atomic::AtomicUsize::new(0);
    let cache = wfs::WfsCache {
        pool: &pool,
        source_key: "EMODNET_BATHY",
        key_prefix: "emodnet_bathy:wfs:contours:pl:bbox",
        now: Utc::now(),
        requests_started: &requests_started,
    };
    let error = wfs::fetch_features(&client, &url, "rf-platform-test/0.1", Some(&cache))
        .await
        .expect_err("page 2 has no budget");
    assert!(
        error.to_string().contains("budget"),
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
    assert_eq!(used, 2, "one reservation per page");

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
    let page1_status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'RIPE_ATLAS'
         AND request_key = 'atlas:page:1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(page1_status, "NOT_MODIFIED");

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
    assert_eq!(used, 16, "one reservation per POST");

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
    assert_eq!(used, 3, "one reservation per page");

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
        1,
        "the first 304 ends pagination for an unchanged snapshot"
    );
    let synced_after: chrono::DateTime<Utc> =
        sqlx::query_scalar("SELECT max(last_synced_at) FROM lorawan_gateways")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(synced_after, synced_before, "304 skips the rewrite");
}
