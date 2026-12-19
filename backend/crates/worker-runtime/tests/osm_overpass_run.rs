//! End-to-end OSM Overpass worker tests against a mock Overpass server.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p worker-runtime --test osm_overpass_run -- --ignored`

use std::sync::Arc;

use blob_store::ManualImportStore;
use chrono::Utc;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::sources::osm_overpass::{VOIVODESHIP_BBOXES, run_with_endpoints};
use worker_runtime::{WorkerSource, run_once};

const ATTRIBUTION: &str = "© OpenStreetMap contributors (https://www.openstreetmap.org/copyright)";

#[derive(Clone)]
struct MockResponse {
    status: &'static str,
    headers: Vec<(&'static str, &'static str)>,
    body: Vec<u8>,
}

fn ok(body: Vec<u8>) -> MockResponse {
    MockResponse {
        status: "200 OK",
        headers: vec![("Content-Type", "application/json")],
        body,
    }
}

fn overpass_body(elements: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "version": 0.6,
        "generator": "Overpass API 0.7.62.11",
        "osm3s": { "timestamp_osm_base": "2026-12-04T02:10:22Z" },
        "elements": elements,
    }))
    .unwrap()
}

fn sample_elements() -> Value {
    json!([
        {
            "type": "node",
            "id": 339132877,
            "lat": 52.1718746,
            "lon": 21.0181083,
            "tags": { "man_made": "tower", "tower:type": "communication" },
        },
        {
            "type": "way",
            "id": 413436610,
            "center": { "lat": 51.622915, "lon": 21.9689711 },
            "tags": {
                "man_made": "tower",
                "name": "RTCN Ryki",
                "operator": "Emitel",
                "tower:type": "communication",
            },
        },
    ])
}

fn sample_response() -> MockResponse {
    ok(overpass_body(sample_elements()))
}

/// Serves one response per accepted connection and records the raw request.
async fn mock_overpass(responses: Vec<MockResponse>, captured: Arc<Mutex<Vec<String>>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for response in responses {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let mut request = vec![0u8; 16 * 1024];
            let Ok(read) = stream.read(&mut request).await else {
                break;
            };
            captured
                .lock()
                .await
                .push(String::from_utf8_lossy(&request[..read]).to_string());

            let mut raw = format!("HTTP/1.1 {}\r\n", response.status);
            for (name, value) in response.headers {
                raw.push_str(&format!("{name}: {value}\r\n"));
            }
            raw.push_str(&format!(
                "Content-Length: {}\r\nConnection: close\r\n\r\n",
                response.body.len()
            ));
            if stream.write_all(raw.as_bytes()).await.is_err() {
                break;
            }
            if stream.write_all(&response.body).await.is_err() {
                break;
            }
        }
    });
    format!("http://{address}/api/interpreter")
}

async fn configure_source(pool: &PgPool, url: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = 100
         WHERE key = 'OSM'",
    )
    .bind(url)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_row(pool: &PgPool, external_id: &str, source: &str, name: &str) {
    sqlx::query(
        "INSERT INTO external_sites
             (source, external_id, category, name, location, tags, license,
              attribution, confidence, fetched_at)
         VALUES ($1, $2, 'TOWER', $3,
                 ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
                 '{}'::jsonb, 'ODbL-1.0', $4, 'LOW',
                 '2020-01-01T00:00:00Z')",
    )
    .bind(source)
    .bind(external_id)
    .bind(name)
    .bind(ATTRIBUTION)
    .execute(pool)
    .await
    .unwrap();
}

/// Percent-decodes an `application/x-www-form-urlencoded` request body.
fn decoded_form_body(request: &str) -> String {
    let body = request.split("\r\n\r\n").nth(1).unwrap_or_default();
    let body = body.strip_prefix("data=").unwrap_or(body);
    let bytes = body.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;

    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap();
                decoded.push(u8::from_str_radix(hex, 16).unwrap());
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }

    String::from_utf8(decoded).unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn overpass_run_upserts_dedupes_and_prunes(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let responses = std::iter::repeat_n(sample_response(), VOIVODESHIP_BBOXES.len()).collect();
    let url = mock_overpass(responses, captured.clone()).await;
    configure_source(&pool, &url).await;

    seed_row(&pool, "node/1", "OSM", "Stale OSM row").await;
    seed_row(&pool, "HOTSPOT-1", "UKE_HOTSPOTS", "Keep hotspot row").await;

    let before = Utc::now();
    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::OsmOverpass)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        stats.seen, 2,
        "16 overlapping responses contain 2 unique sites"
    );
    assert_eq!(stats.changed, 2);
    assert!(!stats.skipped);

    type SiteRow = (
        String,
        String,
        Option<String>,
        String,
        String,
        String,
        chrono::DateTime<Utc>,
    );
    let rows: Vec<SiteRow> = sqlx::query_as(
        "SELECT external_id, category, name, license, attribution, confidence, fetched_at
             FROM external_sites
             WHERE source = 'OSM'
             ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2, "the stale OSM row is pruned");
    assert_eq!(rows[0].0, "node/339132877");
    assert_eq!(rows[0].1, "TOWER");
    assert_eq!(rows[0].3, "ODbL-1.0");
    assert_eq!(rows[0].4, ATTRIBUTION);
    assert_eq!(rows[0].5, "MEDIUM");
    assert!(rows[0].6 > before, "fetched_at is written after run_start");
    assert_eq!(rows[1].0, "way/413436610");
    assert_eq!(rows[1].2.as_deref(), Some("RTCN Ryki"));

    let hotspot_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM external_sites WHERE source = 'UKE_HOTSPOTS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(hotspot_rows, 1, "other external sources are never pruned");

    let channels: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_site_channels c
         JOIN external_sites s ON s.id = c.site_id
         WHERE s.source = 'OSM'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(channels, 0, "OSM never writes frequency channels");

    let (heartbeat, cache_rows, cache_ok, run): (String, i64, bool, String) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'osm-overpass-worker'),
                (SELECT count(*) FROM fetch_cache WHERE source_key = 'OSM'),
                (SELECT bool_and(status = 'OK') FROM fetch_cache WHERE source_key = 'OSM'),
                (SELECT status FROM worker_runs
                 WHERE worker = 'osm-overpass-worker' ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "OK");
    assert_eq!(cache_rows, 16, "one cache row per voivodeship/endpoint");
    assert!(cache_ok);
    assert_eq!(run, "OK");
    let freshness: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT last_success_at FROM source_freshness WHERE source_key = 'OSM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(freshness.is_some());

    let requests = captured.lock().await.clone();
    assert_eq!(requests.len(), 16, "one request per voivodeship");
    for (index, request) in requests.iter().enumerate() {
        let lower = request.to_ascii_lowercase();
        assert!(
            lower.contains("content-type: application/x-www-form-urlencoded"),
            "request {index} is a form POST: {request}"
        );
        assert!(
            lower.contains("user-agent: rf-platform-osm/0.1"),
            "request {index} carries the OSM user agent: {request}"
        );
        assert!(
            lower.contains("accept-encoding: gzip"),
            "request {index} asks for gzip: {request}"
        );

        let body = decoded_form_body(request);
        assert!(
            body.contains(&format!("[bbox:{}]", VOIVODESHIP_BBOXES[index].1)),
            "request {} must use voivodeship {} bbox in south,west,north,east order: {body}",
            index + 1,
            VOIVODESHIP_BBOXES[index].0
        );
    }
    assert!(
        requests[0]
            .to_ascii_lowercase()
            .contains("post /api/interpreter")
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn fallback_tries_the_next_endpoint_and_succeeds(pool: PgPool) {
    let primary_requests = Arc::new(Mutex::new(Vec::new()));
    let secondary_requests = Arc::new(Mutex::new(Vec::new()));
    let bad_gateway = MockResponse {
        status: "502 Bad Gateway",
        headers: Vec::new(),
        body: Vec::new(),
    };
    let primary = mock_overpass(
        std::iter::repeat_n(bad_gateway.clone(), VOIVODESHIP_BBOXES.len()).collect(),
        primary_requests.clone(),
    )
    .await;
    let secondary = mock_overpass(
        std::iter::repeat_n(sample_response(), VOIVODESHIP_BBOXES.len()).collect(),
        secondary_requests.clone(),
    )
    .await;
    configure_source(&pool, &primary).await;

    seed_row(&pool, "node/keep", "OSM", "Keep on fallback").await;

    let stats = run_with_endpoints(&pool, &[primary.clone(), secondary.clone()])
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 2);
    assert_eq!(stats.changed, 2);

    assert_eq!(
        primary_requests.lock().await.len(),
        VOIVODESHIP_BBOXES.len(),
        "every primary request gets a 502"
    );
    assert_eq!(
        secondary_requests.lock().await.len(),
        VOIVODESHIP_BBOXES.len(),
        "every voivodeship is retried on the second endpoint"
    );

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM external_sites WHERE source = 'OSM'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        rows, 2,
        "the fresh fallback snapshot replaces the seeded row"
    );

    let secondary_key = worker_runtime::sources::osm_overpass::cache_request_key(0, &secondary);
    let status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'OSM' AND request_key = $1",
    )
    .bind(&secondary_key)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "OK", "success is recorded on the serving endpoint");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn invalid_json_primary_falls_through_to_a_healthy_endpoint(pool: PgPool) {
    let primary_requests = Arc::new(Mutex::new(Vec::new()));
    let secondary_requests = Arc::new(Mutex::new(Vec::new()));
    // A broken mirror can answer HTTP 200 with an HTML error page instead of
    // Overpass JSON. That must be treated as an endpoint failure, not data.
    let invalid_json = ok(b"<html><body>mirror unavailable</body></html>".to_vec());
    let primary = mock_overpass(
        std::iter::repeat_n(invalid_json, VOIVODESHIP_BBOXES.len()).collect(),
        primary_requests.clone(),
    )
    .await;
    let secondary = mock_overpass(
        std::iter::repeat_n(sample_response(), VOIVODESHIP_BBOXES.len()).collect(),
        secondary_requests.clone(),
    )
    .await;
    configure_source(&pool, &primary).await;
    seed_row(&pool, "node/stale", "OSM", "Stale on invalid JSON").await;

    let stats = run_with_endpoints(&pool, &[primary.clone(), secondary.clone()])
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 2);
    assert_eq!(stats.changed, 2);
    assert!(!stats.skipped);

    assert_eq!(
        primary_requests.lock().await.len(),
        VOIVODESHIP_BBOXES.len(),
        "every invalid-JSON primary response falls through"
    );
    assert_eq!(
        secondary_requests.lock().await.len(),
        VOIVODESHIP_BBOXES.len(),
        "every voivodeship is retried on the healthy endpoint"
    );

    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT external_id FROM external_sites WHERE source = 'OSM' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec!["node/339132877".to_string(), "way/413436610".to_string()],
        "valid fallback data replaces the stale snapshot"
    );

    let secondary_key = worker_runtime::sources::osm_overpass::cache_request_key(0, &secondary);
    let status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'OSM' AND request_key = $1",
    )
    .bind(&secondary_key)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "OK", "success is recorded on the serving endpoint");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn all_endpoints_returning_invalid_json_never_prune(pool: PgPool) {
    let primary_requests = Arc::new(Mutex::new(Vec::new()));
    let secondary_requests = Arc::new(Mutex::new(Vec::new()));
    let invalid_json = ok(b"{not overpass json".to_vec());
    let primary = mock_overpass(
        std::iter::repeat_n(invalid_json.clone(), VOIVODESHIP_BBOXES.len()).collect(),
        primary_requests,
    )
    .await;
    let secondary = mock_overpass(
        std::iter::repeat_n(invalid_json, VOIVODESHIP_BBOXES.len()).collect(),
        secondary_requests,
    )
    .await;
    configure_source(&pool, &primary).await;
    seed_row(
        &pool,
        "node/keep",
        "OSM",
        "Keep when all bodies are invalid",
    )
    .await;

    let error = run_with_endpoints(&pool, &[primary, secondary])
        .await
        .expect_err("invalid JSON on every endpoint must fail the run");
    assert!(
        error.to_string().to_lowercase().contains("json"),
        "unexpected error: {error}"
    );

    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT external_id FROM external_sites WHERE source = 'OSM' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec!["node/keep".to_string()],
        "an all-invalid-JSON failure must not prune the last snapshot"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn rate_limited_primary_falls_through_to_a_healthy_endpoint(pool: PgPool) {
    let primary_requests = Arc::new(Mutex::new(Vec::new()));
    let secondary_requests = Arc::new(Mutex::new(Vec::new()));
    let too_many = MockResponse {
        status: "429 Too Many Requests",
        headers: vec![("Retry-After", "60")],
        body: Vec::new(),
    };
    let primary = mock_overpass(
        std::iter::repeat_n(too_many, VOIVODESHIP_BBOXES.len()).collect(),
        primary_requests.clone(),
    )
    .await;
    let secondary = mock_overpass(
        std::iter::repeat_n(sample_response(), VOIVODESHIP_BBOXES.len()).collect(),
        secondary_requests.clone(),
    )
    .await;
    configure_source(&pool, &primary).await;
    seed_row(&pool, "node/keep", "OSM", "Keep on 429 fallback").await;

    let stats = run_with_endpoints(&pool, &[primary.clone(), secondary.clone()])
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 2);
    assert_eq!(
        primary_requests.lock().await.len(),
        VOIVODESHIP_BBOXES.len()
    );
    assert_eq!(
        secondary_requests.lock().await.len(),
        VOIVODESHIP_BBOXES.len()
    );

    let secondary_key = worker_runtime::sources::osm_overpass::cache_request_key(0, &secondary);
    let status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'OSM' AND request_key = $1",
    )
    .bind(&secondary_key)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "OK", "the healthy endpoint clears the source error");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn all_endpoints_failing_never_prunes(pool: PgPool) {
    let primary_requests = Arc::new(Mutex::new(Vec::new()));
    let secondary_requests = Arc::new(Mutex::new(Vec::new()));
    let bad_gateway = MockResponse {
        status: "502 Bad Gateway",
        headers: Vec::new(),
        body: Vec::new(),
    };
    let timeout = MockResponse {
        status: "504 Gateway Timeout",
        headers: Vec::new(),
        body: Vec::new(),
    };
    let primary = mock_overpass(
        std::iter::repeat_n(bad_gateway, VOIVODESHIP_BBOXES.len()).collect(),
        primary_requests,
    )
    .await;
    let secondary = mock_overpass(
        std::iter::repeat_n(timeout, VOIVODESHIP_BBOXES.len()).collect(),
        secondary_requests,
    )
    .await;
    configure_source(&pool, &primary).await;

    seed_row(&pool, "node/keep", "OSM", "Keep when all fail").await;

    let error = run_with_endpoints(&pool, &[primary, secondary])
        .await
        .expect_err("all endpoints failing must fail the run");
    assert!(error.to_string().to_lowercase().contains("504"), "{error}");

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM external_sites WHERE source = 'OSM'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 1, "an all-endpoint failure must not prune");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn prune_guard_keeps_last_snapshot_when_the_new_snapshot_is_too_small(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let responses = std::iter::repeat_n(sample_response(), VOIVODESHIP_BBOXES.len()).collect();
    let url = mock_overpass(responses, captured).await;
    configure_source(&pool, &url).await;

    sqlx::query(
        "INSERT INTO external_sites
             (source, external_id, category, name, location, tags, license,
              attribution, confidence, fetched_at)
         SELECT 'OSM', 'node/old-' || g, 'TOWER', 'Old ' || g,
                ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
                '{}'::jsonb, 'ODbL-1.0', $1, 'LOW',
                '2020-01-01T00:00:00Z'
         FROM generate_series(1, 10) AS g",
    )
    .bind(ATTRIBUTION)
    .execute(&pool)
    .await
    .unwrap();

    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::OsmOverpass)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 2);

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM external_sites WHERE source = 'OSM'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        rows, 12,
        "2 new rows are less than half of the 10 existing rows; nothing is pruned"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn remark_aborts_the_run_without_pruning(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let remark = MockResponse {
        status: "200 OK",
        headers: vec![("Content-Type", "application/json")],
        body: serde_json::to_vec(&json!({
            "version": 0.6,
            "remark": "runtime error: Query timed out in \"query\" at line 2 after 240 seconds.",
            "elements": [],
        }))
        .unwrap(),
    };
    let url = mock_overpass(vec![remark], captured).await;
    configure_source(&pool, &url).await;
    seed_row(&pool, "node/keep", "OSM", "Keep on remark").await;

    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::OsmOverpass)
        .await
        .expect_err("a top-level remark must fail the run");
    assert!(
        error.to_string().to_lowercase().contains("remark"),
        "{error}"
    );

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM external_sites WHERE source = 'OSM'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        rows, 1,
        "a partial response must not prune the last snapshot"
    );

    let (heartbeat, cache_error, run): (String, bool, String) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'osm-overpass-worker'),
                (SELECT bool_or(status = 'ERROR') FROM fetch_cache WHERE source_key = 'OSM'),
                (SELECT status FROM worker_runs
                 WHERE worker = 'osm-overpass-worker' ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "FAILED");
    assert!(cache_error, "the failed query records an ERROR row");
    assert_eq!(run, "FAILED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn empty_200_responses_abort_without_pruning(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let responses =
        std::iter::repeat_n(ok(overpass_body(json!([]))), VOIVODESHIP_BBOXES.len()).collect();
    let url = mock_overpass(responses, captured).await;
    configure_source(&pool, &url).await;
    seed_row(&pool, "node/keep", "OSM", "Keep on empty 200").await;

    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::OsmOverpass)
        .await
        .expect_err("sixteen empty snapshots must fail the run");
    assert!(
        error.to_string().contains("no valid sites"),
        "unexpected error: {error}"
    );

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM external_sites WHERE source = 'OSM'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        rows, 1,
        "an all-empty snapshot must not prune the last good data"
    );

    let (heartbeat, cache_error, run): (String, bool, String) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'osm-overpass-worker'),
                (SELECT bool_or(status = 'ERROR') FROM fetch_cache WHERE source_key = 'OSM'),
                (SELECT status FROM worker_runs
                 WHERE worker = 'osm-overpass-worker' ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "FAILED");
    assert!(cache_error, "the failed query records an ERROR row");
    assert_eq!(run, "FAILED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn rate_limit_aborts_the_run_without_pruning(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let too_many = MockResponse {
        status: "429 Too Many Requests",
        headers: vec![("Retry-After", "60")],
        body: Vec::new(),
    };
    let url = mock_overpass(vec![sample_response(), too_many], captured).await;
    configure_source(&pool, &url).await;
    seed_row(&pool, "node/keep", "OSM", "Keep on 429").await;

    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::OsmOverpass)
        .await
        .expect_err("429 must fail the run");
    assert!(error.to_string().to_lowercase().contains("rate"), "{error}");

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM external_sites WHERE source = 'OSM'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 1, "429 must not prune the last snapshot");

    let (cache, next_allowed): (String, Option<chrono::DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'OSM' AND status = 'RATE_LIMITED' LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, "RATE_LIMITED");
    assert!(next_allowed.is_some_and(|value| value > Utc::now()));
    let budget_next: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT next_allowed_at FROM fetch_budget WHERE source_key = 'OSM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        budget_next.is_some_and(|value| value > Utc::now()),
        "OSM rate limits must update the transactional source budget gate"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn server_error_aborts_the_run_without_pruning(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let unavailable = MockResponse {
        status: "504 Gateway Timeout",
        headers: vec![("Content-Type", "text/plain")],
        body: b"runtime error".to_vec(),
    };
    let url = mock_overpass(vec![sample_response(), unavailable], captured).await;
    configure_source(&pool, &url).await;
    seed_row(&pool, "node/keep", "OSM", "Keep on 504").await;

    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::OsmOverpass)
        .await
        .expect_err("5xx must fail the run");
    assert!(error.to_string().contains("504"), "{error}");

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM external_sites WHERE source = 'OSM'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 1, "5xx must not prune the last snapshot");

    let (cache_error, heartbeat): (bool, String) = sqlx::query_as(
        "SELECT (SELECT bool_or(status = 'ERROR') FROM fetch_cache WHERE source_key = 'OSM'),
                (SELECT status FROM worker_heartbeats WHERE worker = 'osm-overpass-worker')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(cache_error);
    assert_eq!(heartbeat, "FAILED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn production_interval_runs_sixteen_queries_with_one_reservation(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let responses = std::iter::repeat_n(sample_response(), VOIVODESHIP_BBOXES.len()).collect();
    let url = mock_overpass(responses, captured.clone()).await;
    configure_source(&pool, &url).await;
    sqlx::query(
        "UPDATE source_catalog
         SET refresh_interval_secs = 3600, daily_budget = 1
         WHERE key = 'OSM'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::OsmOverpass)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 2);
    assert_eq!(captured.lock().await.len(), VOIVODESHIP_BBOXES.len());
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'OSM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one run-level reservation");

    let skipped = run_once(&pool, &store, WorkerSource::OsmOverpass)
        .await
        .unwrap()
        .unwrap();
    assert!(skipped.skipped);
    assert_eq!(captured.lock().await.len(), VOIVODESHIP_BBOXES.len());

    sqlx::query(
        "UPDATE fetch_budget
         SET last_request_at = now() - interval '2 hours',
             next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'OSM'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let skipped = run_once(&pool, &store, WorkerSource::OsmOverpass)
        .await
        .unwrap()
        .unwrap();
    assert!(skipped.skipped, "daily budget 1 blocks the second run");
    assert_eq!(captured.lock().await.len(), VOIVODESHIP_BBOXES.len());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn backoff_error_redacts_endpoint_url_and_tokens(pool: PgPool) {
    let endpoint = "http://127.0.0.1:9/api/interpreter?token=supersecret".to_string();
    configure_source(&pool, &endpoint).await;
    let key = worker_runtime::sources::osm_overpass::cache_request_key(0, &endpoint);
    sqlx::query(
        "INSERT INTO fetch_cache
             (source_key, request_key, fetched_at, next_allowed_at, status)
         VALUES ('OSM', $1, now(), now() + interval '5 minutes', 'ERROR')",
    )
    .bind(&key)
    .execute(&pool)
    .await
    .unwrap();
    let previous = "2026-01-01T00:00:00Z"
        .parse::<chrono::DateTime<Utc>>()
        .unwrap();
    sqlx::query(
        "UPDATE source_freshness SET last_success_at = $1, last_error = 'prior safe error'
         WHERE source_key = 'OSM'",
    )
    .bind(previous)
    .execute(&pool)
    .await
    .unwrap();

    let error = run_with_endpoints(&pool, std::slice::from_ref(&endpoint))
        .await
        .expect_err("an active endpoint backoff fails the run");
    let text = format!("{error:#}");
    assert!(text.contains("cache backoff"), "{text}");
    for forbidden in ["127.0.0.1", "token", "supersecret", "http://"] {
        assert!(
            !text.contains(forbidden),
            "error leaked {forbidden:?}: {text}"
        );
    }
    let (last_success, last_error): (Option<chrono::DateTime<Utc>>, Option<String>) =
        sqlx::query_as(
            "SELECT last_success_at, last_error FROM source_freshness WHERE source_key = 'OSM'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(last_success, Some(previous));
    assert_eq!(last_error.as_deref(), Some("prior safe error"));
}
