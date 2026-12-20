//! End-to-end LoRaWAN gateway worker tests against a mock Packet Broker server.
//!
//! Run with a local PostGIS database:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p worker-runtime --test lorawan_run -- --ignored`
//!
//! The mock asserts the exact request shape; no test touches the live network.

use std::sync::Arc;

use blob_store::ManualImportStore;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::{WorkerSource, run_once};

const ATTRIBUTION: &str = "Packet Broker Mapper API — The Things Network / The Things Industries and contributing network operators. Data shown as published by the operators.";
const PAGE1: &[u8] = include_bytes!("fixtures/pb_gateways_page1.json");
const PAGE2: &[u8] = include_bytes!("fixtures/pb_gateways_page2.json");
const EMPTY: &[u8] = include_bytes!("fixtures/pb_gateways_empty.json");
const ERROR_500: &[u8] = include_bytes!("fixtures/error_500.html");

#[derive(Clone)]
struct MockResponse {
    status: &'static str,
    headers: Vec<(&'static str, &'static str)>,
    body: Vec<u8>,
}

fn ok(body: impl Into<Vec<u8>>) -> MockResponse {
    MockResponse {
        status: "200 OK",
        headers: vec![("Content-Type", "application/json")],
        body: body.into(),
    }
}

fn failure(status: &'static str, body: impl Into<Vec<u8>>) -> MockResponse {
    MockResponse {
        status,
        headers: Vec::new(),
        body: body.into(),
    }
}

/// Serves one response per accepted connection and records the raw request.
async fn mock_packet_broker(
    responses: Vec<MockResponse>,
    captured: Arc<Mutex<Vec<String>>>,
) -> String {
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
    format!("http://{address}/api/v2/gateways")
}

async fn configure_source(pool: &PgPool, url: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved', bulk_source_url = $1,
             refresh_interval_secs = 0, daily_budget = 60
         WHERE key = 'LORAWAN'",
    )
    .bind(url)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_gateway(pool: &PgPool, external_id: &str, gateway_id: &str) {
    sqlx::query(
        "INSERT INTO lorawan_gateways
             (external_id, net_id, tenant_id, gateway_id, latitude, longitude,
              geom, source_updated_at, first_seen_at, last_synced_at, raw,
              raw_hash, attribution)
         VALUES ($1, '000013', 'example-tenant', $2, 52.0, 19.0,
                 ST_SetSRID(ST_MakePoint(19.0, 52.0), 4326)::geography,
                 '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z',
                 '2026-01-01T00:00:00Z', '{}'::jsonb, repeat('a', 64), $3)",
    )
    .bind(external_id)
    .bind(gateway_id)
    .bind(ATTRIBUTION)
    .execute(pool)
    .await
    .unwrap();
}

async fn sync(
    pool: &PgPool,
    responses: Vec<MockResponse>,
) -> (anyhow::Result<worker_runtime::RunStats>, Vec<String>) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let url = mock_packet_broker(responses, captured.clone()).await;
    configure_source(pool, &url).await;
    let store = ManualImportStore::in_memory();
    let result = run_once(pool, &store, WorkerSource::LorawanGateways)
        .await
        .map(|stats| stats.expect("an automatic worker returns stats"));
    let requests = captured.lock().await.clone();
    (result, requests)
}

fn gone_gateway_row() -> Value {
    json!({
        "netID": "000013",
        "tenantID": "example-tenant",
        "id": "gone-1",
        "eui": "00000000000000ff",
        "clusterID": "eu1.example.invalid",
        "updatedAt": "2026-12-04T11:00:00Z",
        "location": {"latitude": 51.50, "longitude": 18.50, "altitude": 80, "accuracy": 10},
        "antennaPlacement": "OUTDOOR",
        "antennaCount": 1,
        "fineTimestamps": false,
        "online": true
    })
}

fn invalid_updated_at_row() -> Value {
    json!({
        "netID": "000013",
        "tenantID": "example-tenant",
        "id": "invalid-1",
        "eui": "00000000000000fe",
        "clusterID": "eu1.example.invalid",
        "location": {"latitude": 51.60, "longitude": 18.60, "altitude": 90, "accuracy": 8},
        "antennaPlacement": "OUTDOOR",
        "antennaCount": 1,
        "fineTimestamps": false,
        "online": true
    })
}

fn success_responses() -> Vec<MockResponse> {
    vec![ok(PAGE1), ok(PAGE2), ok(EMPTY)]
}

fn changed_success_responses(marker: &str) -> Vec<MockResponse> {
    let mut page1: Value = serde_json::from_slice(PAGE1).unwrap();
    for row in page1.as_array_mut().unwrap() {
        row["clusterID"] = json!(marker);
    }
    vec![
        ok(serde_json::to_vec(&page1).unwrap()),
        ok(PAGE2),
        ok(EMPTY),
    ]
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn lorawan_is_seeded_disabled_and_pending(pool: PgPool) {
    let source: (bool, String, Option<String>, i32, i32) = sqlx::query_as(
        "SELECT enabled, license_status, attribution, refresh_interval_secs, daily_budget
         FROM source_catalog WHERE key = 'LORAWAN'",
    )
    .fetch_one(&pool)
    .await
    .expect("LORAWAN source row");

    assert!(!source.0, "LORAWAN must stay disabled");
    assert_eq!(source.1, "pending");
    assert_eq!(source.2.as_deref(), Some(ATTRIBUTION));
    assert_eq!(source.3, 10800);
    assert_eq!(source.4, 60);

    let worker: (bool, String, String) = sqlx::query_as(
        "SELECT enabled, fetch_mode, schedule FROM worker_catalog
         WHERE worker = 'lorawan-gateways'",
    )
    .fetch_one(&pool)
    .await
    .expect("lorawan worker row");
    assert!(!worker.0);
    assert_eq!(worker.1, "HTTP_JSON");
    assert_eq!(worker.2, "10800s");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn lorawan_run_fails_policy_without_touching_the_database(pool: PgPool) {
    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::LorawanGateways)
        .await
        .expect_err("a disabled source must fail");
    assert!(
        error.to_string().contains("disabled"),
        "unexpected error: {error}"
    );

    let budget_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fetch_budget WHERE source_key = 'LORAWAN'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(budget_rows, 0, "no request may be attempted");

    let cache_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fetch_cache WHERE source_key = 'LORAWAN'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache_rows, 0);

    let data_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM lorawan_gateways")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(data_rows, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn lorawan_enabled_but_pending_still_fails_the_licence_gate(pool: PgPool) {
    sqlx::query("UPDATE source_catalog SET enabled = true WHERE key = 'LORAWAN'")
        .execute(&pool)
        .await
        .unwrap();

    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::LorawanGateways)
        .await
        .expect_err("pending licence must not run");
    assert!(
        error.to_string().contains("not approved"),
        "unexpected error: {error}"
    );

    let budget_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fetch_budget WHERE source_key = 'LORAWAN'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(budget_rows, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn exhausted_budget_skips_without_a_request(pool: PgPool) {
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved', daily_budget = 0,
             refresh_interval_secs = 0
         WHERE key = 'LORAWAN'",
    )
    .execute(&pool)
    .await
    .unwrap();

    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::LorawanGateways)
        .await
        .unwrap()
        .expect("an automatic worker returns stats");
    assert!(stats.skipped);

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM lorawan_gateways")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
    let cache_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fetch_cache WHERE source_key = 'LORAWAN'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache_rows, 0, "no request is attempted");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn complete_sync_paginates_dedupes_and_scrubs(pool: PgPool) {
    let (result, requests) = sync(&pool, success_responses()).await;
    let stats = result.expect("complete sync succeeds");
    assert_eq!(stats.seen, 4, "one boundary duplicate is collapsed");
    assert_eq!(stats.changed, 4);
    assert!(!stats.skipped);

    assert_eq!(requests.len(), 3, "page 0, page 1000, then an empty page");
    for (index, request) in requests.iter().enumerate() {
        let lower = request.to_ascii_lowercase();
        assert!(
            lower.starts_with("get /api/v2/gateways?"),
            "request {index}: {request}"
        );
        assert!(
            lower.contains("user-agent: rf-platform-lorawan/0.1"),
            "request {index}: {request}"
        );
        assert!(
            lower.contains("accept-encoding: gzip"),
            "request {index} asks for gzip: {request}"
        );
        assert!(lower.contains("distancewithin%5blatitude%5d=52.0"));
        assert!(lower.contains("distancewithin%5blongitude%5d=19.2"));
        assert!(lower.contains("distancewithin%5bdistance%5d=500000"));
        assert!(lower.contains("limit=1000"));
    }
    assert!(requests[0].contains("offset=0"));
    assert!(requests[1].contains("offset=1000"));
    assert!(requests[2].contains("offset=2000"));

    #[derive(sqlx::FromRow)]
    struct GatewayRow {
        external_id: String,
        net_id: String,
        tenant_id: String,
        eui: Option<String>,
        cluster_id: Option<String>,
        latitude: f64,
        longitude: f64,
        altitude_m: Option<f64>,
        accuracy_m: Option<f64>,
        online: Option<bool>,
        antenna_placement: Option<String>,
        antenna_count: Option<i16>,
        fine_timestamps: Option<bool>,
        frequency_plan: Option<String>,
        frequency_plan_source: String,
        source_updated_at: DateTime<Utc>,
        first_seen_at: DateTime<Utc>,
        last_synced_at: DateTime<Utc>,
        hidden_at: Option<DateTime<Utc>>,
        retired_at: Option<DateTime<Utc>>,
        missing_count: i32,
        raw: Value,
        raw_hash: String,
        attribution: String,
    }
    let rows: Vec<GatewayRow> = sqlx::query_as(
        "SELECT external_id, net_id, tenant_id, eui, cluster_id, latitude,
                longitude, altitude_m, accuracy_m, online, antenna_placement,
                antenna_count, fine_timestamps, frequency_plan,
                frequency_plan_source, source_updated_at, first_seen_at,
                last_synced_at, hidden_at, retired_at, missing_count, raw,
                raw_hash, attribution
         FROM lorawan_gateways
         ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 4);

    let first = rows
        .iter()
        .find(|row| row.external_id == "pb:000013:example-tenant:test-gw-01")
        .expect("test-gw-01 row");
    assert_eq!(first.external_id, "pb:000013:example-tenant:test-gw-01");
    assert_eq!(first.net_id, "000013");
    assert_eq!(first.tenant_id, "example-tenant");
    assert_eq!(
        first.latitude, 52.20,
        "the page-2 duplicate is the last row and wins"
    );
    assert_eq!(first.longitude, 19.30);
    assert_eq!(first.accuracy_m, Some(6.0));
    assert_eq!(first.online, Some(false), "last duplicate row is offline");
    assert_eq!(
        first.source_updated_at,
        DateTime::parse_from_rfc3339("2026-12-04T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc),
        "source_updated_at comes from updatedAt"
    );
    assert_eq!(first.frequency_plan_source, "inferred_pl");
    assert_eq!(first.frequency_plan.as_deref(), Some("EU_863_870"));
    assert!(first.hidden_at.is_none(), "a seen row stays visible");
    assert!(first.retired_at.is_none());
    assert_eq!(first.missing_count, 0);
    assert_eq!(first.attribution, ATTRIBUTION);
    assert_eq!(first.raw_hash.len(), 64);
    assert!(!first.raw.to_string().contains("administrativeContact"));
    assert!(!first.raw.to_string().contains("technicalContact"));
    assert!(
        first.last_synced_at >= first.first_seen_at,
        "last_synced_at is on/after first_seen_at"
    );

    let sparse = rows
        .iter()
        .find(|row| row.external_id == "pb:000013:example-tenant:test-gw-02")
        .expect("test-gw-02 row");
    assert!(sparse.eui.is_none(), "missing EUI stays null");
    assert!(sparse.cluster_id.is_none());
    assert!(sparse.antenna_placement.is_none());
    assert!(sparse.antenna_count.is_none());
    assert!(sparse.fine_timestamps.is_none());
    assert_eq!(
        sparse.altitude_m,
        Some(0.0),
        "reported zero altitude is kept"
    );
    assert_eq!(sparse.accuracy_m, Some(0.0));
    assert_eq!(sparse.online, Some(false));

    let uppercase = rows
        .iter()
        .find(|row| row.external_id == "pb:C00082:example-tenant:test-gw-03")
        .expect("C00082 row");
    assert_eq!(uppercase.net_id, "C00082", "net IDs are uppercased");
    assert_eq!(uppercase.eui.as_deref(), Some("000000000000000B"));
    assert_eq!(uppercase.online, None, "missing online stays unknown");

    let (cache_rows, cache_ok, heartbeat, run, freshness): (
        i64,
        bool,
        String,
        String,
        Option<DateTime<Utc>>,
    ) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM fetch_cache WHERE source_key = 'LORAWAN'),
                (SELECT bool_and(status = 'OK') FROM fetch_cache WHERE source_key = 'LORAWAN'),
                (SELECT status FROM worker_heartbeats WHERE worker = 'lorawan-gateways'),
                (SELECT status FROM worker_runs
                 WHERE worker = 'lorawan-gateways' ORDER BY id DESC LIMIT 1),
                (SELECT last_success_at FROM source_freshness WHERE source_key = 'LORAWAN')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache_rows, 3, "one cache row per page offset");
    assert!(cache_ok);
    assert_eq!(heartbeat, "OK");
    assert_eq!(run, "OK");
    assert!(freshness.is_some());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn empty_first_page_aborts_without_hiding_rows(pool: PgPool) {
    seed_gateway(&pool, "pb:000013:example-tenant:keep-1", "keep-1").await;

    let (result, requests) = sync(&pool, vec![ok(EMPTY)]).await;
    let error = result.expect_err("an empty first page is a source outage");
    assert!(
        error.to_string().contains("empty"),
        "unexpected error: {error}"
    );
    assert_eq!(requests.len(), 1);

    let row: (Option<DateTime<Utc>>, Option<DateTime<Utc>>, i32) = sqlx::query_as(
        "SELECT hidden_at, retired_at, missing_count FROM lorawan_gateways
         WHERE external_id = 'pb:000013:example-tenant:keep-1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row, (None, None, 0), "an outage must not hide anything");

    let cache: String =
        sqlx::query_scalar("SELECT status FROM fetch_cache WHERE source_key = 'LORAWAN'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache, "ERROR");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn partial_pagination_failure_never_hides_or_upserts(pool: PgPool) {
    seed_gateway(&pool, "pb:000013:example-tenant:keep-1", "keep-1").await;

    // Page 0 succeeds; page 1 fails on the initial attempt and all three
    // retries, so the sync aborts before the database is touched.
    let responses = vec![
        ok(PAGE1),
        failure("500 Internal Server Error", ERROR_500.to_vec()),
        failure("500 Internal Server Error", ERROR_500.to_vec()),
        failure("500 Internal Server Error", ERROR_500.to_vec()),
        failure("500 Internal Server Error", ERROR_500.to_vec()),
    ];
    let (result, requests) = sync(&pool, responses).await;
    let error = result.expect_err("a failed page aborts the whole sync");
    assert!(
        error.to_string().contains("500"),
        "unexpected error: {error}"
    );
    assert_eq!(requests.len(), 5, "page 1 is retried three times");

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM lorawan_gateways")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 1, "page 0 must not be upserted on a partial sync");
    let row: (Option<DateTime<Utc>>, Option<DateTime<Utc>>, i32) = sqlx::query_as(
        "SELECT hidden_at, retired_at, missing_count FROM lorawan_gateways
         WHERE external_id = 'pb:000013:example-tenant:keep-1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row, (None, None, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn rows_with_missing_updated_at_stay_visible_but_are_not_upserted(pool: PgPool) {
    seed_gateway(&pool, "pb:000013:example-tenant:invalid-1", "invalid-1").await;

    let mut snapshot: Value = serde_json::from_slice(PAGE1).unwrap();
    let page2: Value = serde_json::from_slice(PAGE2).unwrap();
    snapshot
        .as_array_mut()
        .unwrap()
        .extend(page2.as_array().unwrap().iter().cloned());
    snapshot
        .as_array_mut()
        .unwrap()
        .push(invalid_updated_at_row());
    let body = serde_json::to_vec(&snapshot).unwrap();

    for attempt in 1..=2 {
        let mut attempt_body: Value = serde_json::from_slice(&body).unwrap();
        for row in attempt_body.as_array_mut().unwrap() {
            if row.get("clusterID").is_some() {
                row["clusterID"] = json!(format!("attempt-{attempt}"));
            }
        }
        let attempt_body = serde_json::to_vec(&attempt_body).unwrap();
        let (result, requests) = sync(&pool, vec![ok(attempt_body), ok(EMPTY)]).await;
        let stats = result.unwrap_or_else(|error| panic!("sync {attempt} must succeed: {error}"));
        assert_eq!(
            stats.seen, 4,
            "sync {attempt} upserts only the four normalizable rows"
        );
        assert_eq!(requests.len(), 2);

        #[derive(sqlx::FromRow)]
        struct InvalidRow {
            hidden_at: Option<DateTime<Utc>>,
            retired_at: Option<DateTime<Utc>>,
            missing_count: i32,
            source_updated_at: DateTime<Utc>,
        }
        let row: InvalidRow = sqlx::query_as(
            "SELECT hidden_at, retired_at, missing_count, source_updated_at
             FROM lorawan_gateways
             WHERE external_id = 'pb:000013:example-tenant:invalid-1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            row.hidden_at, None,
            "sync {attempt}: an invalid present row must not be hidden"
        );
        assert_eq!(
            row.retired_at, None,
            "sync {attempt}: an invalid present row must not be retired"
        );
        assert_eq!(
            row.missing_count, 0,
            "sync {attempt}: an invalid present row must not accrue a miss"
        );
        assert_eq!(
            row.source_updated_at,
            DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
                .unwrap()
                .with_timezone(&Utc),
            "sync {attempt}: the invalid row stays un-upserted"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bad_request_aborts_without_retry_or_hiding(pool: PgPool) {
    seed_gateway(&pool, "pb:000013:example-tenant:keep-1", "keep-1").await;

    let bad_request = MockResponse {
        status: "400 Bad Request",
        headers: vec![("Content-Type", "application/json")],
        body: include_bytes!("fixtures/error_400.json").to_vec(),
    };
    let (result, requests) = sync(&pool, vec![bad_request]).await;
    let error = result.expect_err("400 must abort the run");
    assert!(
        error.to_string().contains("400"),
        "unexpected error: {error}"
    );
    assert_eq!(requests.len(), 1, "400 is not retried");

    let hidden: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT hidden_at FROM lorawan_gateways
         WHERE external_id = 'pb:000013:example-tenant:keep-1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(hidden.is_none());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn rate_limit_honours_retry_after_and_keeps_rows(pool: PgPool) {
    seed_gateway(&pool, "pb:000013:example-tenant:keep-1", "keep-1").await;

    let too_many = MockResponse {
        status: "429 Too Many Requests",
        headers: vec![("Retry-After", "120")],
        body: include_bytes!("fixtures/error_429.txt").to_vec(),
    };
    let (result, requests) = sync(&pool, vec![too_many]).await;
    let error = result.expect_err("429 must abort the run");
    assert!(
        error.to_string().to_lowercase().contains("rate"),
        "unexpected error: {error}"
    );
    assert_eq!(requests.len(), 1, "429 is not retried");

    let (status, next_allowed): (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache WHERE source_key = 'LORAWAN'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "RATE_LIMITED");
    assert!(next_allowed.is_some_and(|value| value > Utc::now()));

    let hidden: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT hidden_at FROM lorawan_gateways
         WHERE external_id = 'pb:000013:example-tenant:keep-1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(hidden.is_none());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn server_errors_retry_three_times_then_succeed(pool: PgPool) {
    let unavailable = failure("500 Internal Server Error", ERROR_500.to_vec());
    let mut responses = vec![unavailable.clone(), unavailable.clone(), unavailable];
    responses.extend(success_responses());

    let (result, requests) = sync(&pool, responses).await;
    let stats = result.expect("the first page succeeds on the third retry");
    assert_eq!(stats.seen, 4);
    assert_eq!(
        requests.len(),
        6,
        "three retries plus three successful pages"
    );

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM lorawan_gateways")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 4);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn first_miss_hides_second_retires_and_reappearance_clears(pool: PgPool) {
    let (first, _) = sync(&pool, success_responses()).await;
    first.expect("initial sync succeeds");
    let first_seen_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT first_seen_at FROM lorawan_gateways
         WHERE external_id = 'pb:000013:example-tenant:test-gw-01'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    seed_gateway(&pool, "pb:000013:example-tenant:gone-1", "gone-1").await;

    let (second, _) = sync(&pool, changed_success_responses("run-2")).await;
    let stats = second.expect("a valid smaller sync succeeds");
    assert_eq!(stats.seen, 4, "the gone row is not part of the snapshot");

    let first_seen_after: DateTime<Utc> = sqlx::query_scalar(
        "SELECT first_seen_at FROM lorawan_gateways
         WHERE external_id = 'pb:000013:example-tenant:test-gw-01'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        first_seen_before, first_seen_after,
        "first_seen_at is preserved on conflict"
    );

    let missed: (Option<DateTime<Utc>>, Option<DateTime<Utc>>, i32) = sqlx::query_as(
        "SELECT hidden_at, retired_at, missing_count FROM lorawan_gateways
         WHERE external_id = 'pb:000013:example-tenant:gone-1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(missed.0.is_some(), "first miss hides immediately");
    assert!(missed.1.is_none(), "first miss does not retire");
    assert_eq!(missed.2, 1);

    let (third, _) = sync(&pool, changed_success_responses("run-3")).await;
    third.expect("the second sync still succeeds");
    let retired: (Option<DateTime<Utc>>, Option<DateTime<Utc>>, i32) = sqlx::query_as(
        "SELECT hidden_at, retired_at, missing_count FROM lorawan_gateways
         WHERE external_id = 'pb:000013:example-tenant:gone-1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(retired.0.is_some(), "hidden_at is preserved");
    assert!(retired.1.is_some(), "second consecutive miss retires");
    assert_eq!(retired.2, 2);

    let mut reappeared: Value = serde_json::from_slice(PAGE1).unwrap();
    reappeared.as_array_mut().unwrap().push(gone_gateway_row());
    let page = serde_json::to_vec(&reappeared).unwrap();
    let (fourth, _) = sync(&pool, vec![ok(page), ok(PAGE2), ok(EMPTY)]).await;
    let stats = fourth.expect("reappearance sync succeeds");
    assert_eq!(
        stats.seen, 5,
        "three page-1 rows plus two page-2 registrations, with the boundary duplicate collapsed"
    );

    let cleared: (Option<DateTime<Utc>>, Option<DateTime<Utc>>, i32) = sqlx::query_as(
        "SELECT hidden_at, retired_at, missing_count FROM lorawan_gateways
         WHERE external_id = 'pb:000013:example-tenant:gone-1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cleared, (None, None, 0), "reappearance clears all state");

    let untouched: (Option<DateTime<Utc>>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT hidden_at, retired_at FROM lorawan_gateways
         WHERE external_id = 'pb:000013:example-tenant:test-gw-04'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        untouched,
        (None, None),
        "a complete reappearance snapshot must not hide unrelated rows"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn a_row_count_drop_under_eighty_percent_aborts_before_visibility_changes(pool: PgPool) {
    let (first, _) = sync(&pool, success_responses()).await;
    first.expect("initial sync succeeds");

    sqlx::query(
        "INSERT INTO lorawan_gateways
             (external_id, net_id, tenant_id, gateway_id, latitude, longitude,
              geom, source_updated_at, first_seen_at, last_synced_at, raw,
              raw_hash, attribution)
         SELECT 'pb:000013:example-tenant:old-' || g,
                '000013', 'example-tenant', 'old-' || g, 52.0, 19.0,
                ST_SetSRID(ST_MakePoint(19.0, 52.0), 4326)::geography,
                '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z',
                '2026-01-01T00:00:00Z', '{}'::jsonb, repeat('b', 64), $1
         FROM generate_series(1, 6) AS g",
    )
    .bind(ATTRIBUTION)
    .execute(&pool)
    .await
    .unwrap();

    let (result, requests) = sync(&pool, changed_success_responses("row-drop")).await;
    let error = result.expect_err("a >20% row-count drop must abort");
    assert!(
        error.to_string().contains("80"),
        "unexpected error: {error}"
    );
    assert_eq!(requests.len(), 3, "all pages are fetched before the guard");

    #[derive(sqlx::FromRow)]
    struct VisibilityRow {
        external_id: String,
        hidden_at: Option<DateTime<Utc>>,
        retired_at: Option<DateTime<Utc>>,
        missing_count: i32,
    }
    let rows: Vec<VisibilityRow> = sqlx::query_as(
        "SELECT external_id, hidden_at, retired_at, missing_count
         FROM lorawan_gateways ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 10);
    for row in &rows {
        assert!(
            row.hidden_at.is_none(),
            "{} must stay visible",
            row.external_id
        );
        assert!(
            row.retired_at.is_none(),
            "{} must not retire",
            row.external_id
        );
        assert_eq!(
            row.missing_count, 0,
            "{} must not accrue a miss",
            row.external_id
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn production_interval_runs_all_pages_with_one_reservation(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let url = mock_packet_broker(success_responses(), captured.clone()).await;
    configure_source(&pool, &url).await;
    sqlx::query(
        "UPDATE source_catalog
         SET refresh_interval_secs = 3600, daily_budget = 1
         WHERE key = 'LORAWAN'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::LorawanGateways)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 4);
    assert_eq!(captured.lock().await.len(), 3);
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'LORAWAN'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one run-level reservation");

    let skipped = run_once(&pool, &store, WorkerSource::LorawanGateways)
        .await
        .unwrap()
        .unwrap();
    assert!(skipped.skipped);
    assert_eq!(
        captured.lock().await.len(),
        3,
        "no HTTP inside the interval"
    );

    sqlx::query(
        "UPDATE fetch_budget
         SET last_request_at = now() - interval '2 hours',
             next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'LORAWAN'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let skipped = run_once(&pool, &store, WorkerSource::LorawanGateways)
        .await
        .unwrap()
        .unwrap();
    assert!(skipped.skipped, "daily budget 1 blocks the second run");
    assert_eq!(captured.lock().await.len(), 3);
}
