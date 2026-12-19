//! End-to-end SIIS archival broadband worker runs against a local mock server.

use std::io::{Cursor, Write};
use std::sync::Arc;

use blob_store::ManualImportStore;
use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::{WorkerSource, run_once};

const HEADERS: &str = "id,name,users_entity_id,users_entity_id_name,owner_type,voivodeship_code_value,voivodeship_name,county_code_value,county_name,municipality_code_value,municipality_name,city_code_value,city_name,street_code_value,street_name,house_no,postal_code,latitude,longitude";

#[allow(clippy::type_complexity)]
type MockResponse = (&'static str, Vec<(&'static str, &'static str)>, Vec<u8>);

fn node_csv() -> Vec<u8> {
    let mut csv = String::new();
    csv.push_str(HEADERS);
    csv.push('\n');
    csv.push_str(
        "000123,Węzeł Warszawa Centrum,00042,Orange Polska S.A.,WĘZEŁ,14,MAZOWIECKIE,1465,Warszawa,146501,Warszawa,0918123,Warszawa,12345,ul. Marszałkowska,1,00-001,52.2297,21.0122\n",
    );
    csv.push_str("456,Punkt bez współrzędnych,,,,12,MAŁOPOLSKIE,,,,,,,,,,\n");
    csv.push_str(
        "000007,Punkt Poznań,0,,,,30,WIELKOPOLSKIE,3064,Poznań,306401,Poznań,0001234,Poznań,00099,ul. Półwiejska,5,61-001,52.4064,16.9252\n",
    );
    csv.into_bytes()
}

/// Builds the tiny archive: the node member plus a decoy `networkendpoint_view`
/// member that must never be parsed.
fn zip_bytes() -> Vec<u8> {
    zip_bytes_with_node(&node_csv())
}

fn zip_bytes_with_node(csv: &[u8]) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("2020/infrastructure_node_view.csv", options)
            .unwrap();
        zip.write_all(csv).unwrap();
        zip.start_file("2020/networkendpoint_view.csv", options)
            .unwrap();
        zip.write_all(b"id,name\nnot-a-node,decoy-not-a-network-node\n")
            .unwrap();
        zip.finish().unwrap();
    }
    cursor.into_inner()
}

async fn mock_http(
    status: &'static str,
    headers: Vec<(&'static str, &'static str)>,
    body: Vec<u8>,
    captured: Arc<Mutex<Option<String>>>,
) -> String {
    mock_http_path("/2020.zip", status, headers, body, captured).await
}

async fn mock_http_path(
    path: &'static str,
    status: &'static str,
    headers: Vec<(&'static str, &'static str)>,
    body: Vec<u8>,
    captured: Arc<Mutex<Option<String>>>,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = vec![0u8; 8192];
        let read = stream.read(&mut request).await.unwrap();
        *captured.lock().await = Some(String::from_utf8_lossy(&request[..read]).to_string());

        let mut response = format!("HTTP/1.1 {status}\r\n");
        for (name, value) in headers {
            response.push_str(&format!("{name}: {value}\r\n"));
        }
        response.push_str(&format!(
            "Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        ));
        stream.write_all(response.as_bytes()).await.unwrap();
        stream.write_all(&body).await.unwrap();
    });
    format!("http://{address}{path}")
}

async fn mock_sequence(responses: Vec<MockResponse>, captured: Arc<Mutex<Vec<String>>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for (status, headers, body) in responses {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = vec![0u8; 8192];
            let read = stream.read(&mut request).await.unwrap();
            captured
                .lock()
                .await
                .push(String::from_utf8_lossy(&request[..read]).to_string());

            let mut response = format!("HTTP/1.1 {status}\r\n");
            for (name, value) in headers {
                response.push_str(&format!("{name}: {value}\r\n"));
            }
            response.push_str(&format!(
                "Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            ));
            stream.write_all(response.as_bytes()).await.unwrap();
            stream.write_all(&body).await.unwrap();
        }
    });
    format!("http://{address}/2020.zip")
}

async fn set_source_url(pool: &PgPool, url: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = 10
         WHERE key = 'UKE_SIIB_BROADBAND'",
    )
    .bind(url)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::type_complexity)]
async fn broadband_run_downloads_node_member_and_sets_provenance(pool: PgPool) {
    let captured = Arc::new(Mutex::new(None));
    let url = mock_http(
        "200 OK",
        vec![("Content-Type", "application/zip"), ("ETag", "\"v1\"")],
        zip_bytes(),
        captured.clone(),
    )
    .await;
    set_source_url(&pool, &url).await;

    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::UkeSiibBroadband)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 3, "only the three node rows are imported");
    assert_eq!(stats.changed, 3);
    assert!(!stats.skipped);

    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT external_id FROM broadband_sites
         WHERE source = 'UKE_SIIB_BROADBAND' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(ids, ["000007", "000123", "456"]);

    let (snapshot, license, attribution, confidence): (
        NaiveDate,
        Option<String>,
        Option<String>,
        String,
    ) = sqlx::query_as(
        "SELECT snapshot_date, license, attribution, confidence
         FROM broadband_sites
         WHERE source = 'UKE_SIIB_BROADBAND' AND external_id = '000123'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(snapshot, NaiveDate::from_ymd_opt(2020, 12, 31).unwrap());
    assert_eq!(license.as_deref(), Some("CC0 1.0"));
    assert_eq!(
        attribution.as_deref(),
        Some("Urząd Komunikacji Elektronicznej")
    );
    assert_eq!(confidence, "MEDIUM");

    let (geo_lon, geo_lat): (f64, f64) = sqlx::query_as(
        "SELECT ST_X(location::geometry), ST_Y(location::geometry)
         FROM broadband_sites
         WHERE source = 'UKE_SIIB_BROADBAND' AND external_id = '000123'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!((geo_lon - 21.0122).abs() < 1e-9);
    assert!((geo_lat - 52.2297).abs() < 1e-9);

    let missing_location: bool = sqlx::query_scalar(
        "SELECT location IS NULL FROM broadband_sites
         WHERE source = 'UKE_SIIB_BROADBAND' AND external_id = '456'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(missing_location);

    let (heartbeat, last_success, freshness): (
        String,
        Option<DateTime<Utc>>,
        Option<DateTime<Utc>>,
    ) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats
                   WHERE worker = 'uke-siib-broadband-worker'),
                (SELECT last_success_at FROM worker_heartbeats
                   WHERE worker = 'uke-siib-broadband-worker'),
                (SELECT last_success_at FROM source_freshness
                   WHERE source_key = 'UKE_SIIB_BROADBAND')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "OK");
    assert!(last_success.is_some());
    assert!(freshness.is_some());

    let (cache, run): (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM fetch_cache
                   WHERE source_key = 'UKE_SIIB_BROADBAND'),
                (SELECT status FROM worker_runs
                   WHERE worker = 'uke-siib-broadband-worker'
                   ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, "OK");
    assert_eq!(run, "OK");

    let request = captured.lock().await.clone().unwrap();
    assert!(request.starts_with("GET /2020.zip "));
    assert!(
        !request.to_ascii_lowercase().contains("range:"),
        "the adapter downloads the whole archive instead of range-requesting it"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn broadband_304_does_not_rewrite_rows(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let url = mock_sequence(
        vec![
            (
                "200 OK",
                vec![
                    ("ETag", "\"v1\""),
                    ("Last-Modified", "Wed, 22 Apr 2026 10:00:00 GMT"),
                ],
                zip_bytes(),
            ),
            ("304 Not Modified", vec![], Vec::new()),
        ],
        captured.clone(),
    )
    .await;
    set_source_url(&pool, &url).await;
    let store = ManualImportStore::in_memory();
    run_once(&pool, &store, WorkerSource::UkeSiibBroadband)
        .await
        .unwrap()
        .unwrap();

    let before: Vec<(String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, fetched_at FROM broadband_sites
         WHERE source = 'UKE_SIIB_BROADBAND' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let first_success: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM worker_heartbeats
         WHERE worker = 'uke-siib-broadband-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(first_success.is_some());

    let stats = run_once(&pool, &store, WorkerSource::UkeSiibBroadband)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 0);
    assert_eq!(stats.changed, 0);

    let requests = captured.lock().await.clone();
    assert_eq!(requests.len(), 2);
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("if-none-match: \"v1\""),
        "conditional ETag missing: {}",
        requests[1]
    );

    let after: Vec<(String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, fetched_at FROM broadband_sites
         WHERE source = 'UKE_SIIB_BROADBAND' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(after, before, "304 must not rewrite broadband rows");
    let cache: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'UKE_SIIB_BROADBAND'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, "NOT_MODIFIED");
    let (status, second_success): (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, last_success_at FROM worker_heartbeats
         WHERE worker = 'uke-siib-broadband-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "OK");
    assert!(second_success > first_success);
    let run: String = sqlx::query_scalar(
        "SELECT status FROM worker_runs
         WHERE worker = 'uke-siib-broadband-worker' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, "OK");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn broadband_429_sets_next_allowed_and_returns_error(pool: PgPool) {
    let captured = Arc::new(Mutex::new(None));
    let url = mock_http(
        "429 Too Many Requests",
        vec![("Retry-After", "60")],
        Vec::new(),
        captured,
    )
    .await;
    set_source_url(&pool, &url).await;

    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::UkeSiibBroadband)
        .await
        .expect_err("429 must fail the run");
    assert!(error.to_string().contains("rate"));

    let next_allowed: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_budget
         WHERE source_key = 'UKE_SIIB_BROADBAND'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(next_allowed.is_some_and(|value| value > Utc::now()));
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM broadband_sites WHERE source = 'UKE_SIIB_BROADBAND'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 0);
    let (heartbeat, cache): (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats
                   WHERE worker = 'uke-siib-broadband-worker'),
                (SELECT status FROM fetch_cache
                   WHERE source_key = 'UKE_SIIB_BROADBAND')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "FAILED");
    assert_eq!(cache, "RATE_LIMITED");
    let run: String = sqlx::query_scalar(
        "SELECT status FROM worker_runs
         WHERE worker = 'uke-siib-broadband-worker' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, "FAILED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn broadband_429_with_seeded_budget_retries_within_an_hour(pool: PgPool) {
    let captured = Arc::new(Mutex::new(None));
    let url = mock_http(
        "429 Too Many Requests",
        vec![("Retry-After", "60")],
        Vec::new(),
        captured,
    )
    .await;
    // Keep the seeded production values (refresh_interval_secs = 3600,
    // daily_budget = 4); only point the source at the mock server. Zeroing the
    // interval here would hide the production budget path this test covers.
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1
         WHERE key = 'UKE_SIIB_BROADBAND'",
    )
    .bind(&url)
    .execute(&pool)
    .await
    .unwrap();

    let store = ManualImportStore::in_memory();
    let before = Utc::now();
    let error = run_once(&pool, &store, WorkerSource::UkeSiibBroadband)
        .await
        .expect_err("429 must fail the run");
    assert!(error.to_string().contains("rate"));

    let next_allowed: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_budget
         WHERE source_key = 'UKE_SIIB_BROADBAND'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let next_allowed = next_allowed.expect("429 must set next_allowed_at");
    assert!(
        next_allowed > Utc::now(),
        "the retry gate must be in the future: {next_allowed}"
    );
    assert!(
        next_allowed <= before + chrono::Duration::seconds(3_700),
        "429 must retry within about an hour, not wait for the yearly cadence: {next_allowed}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn broadband_429_honors_retry_after_longer_than_the_interval(pool: PgPool) {
    let captured = Arc::new(Mutex::new(None));
    let url = mock_http(
        "429 Too Many Requests",
        vec![("Retry-After", "7200")],
        Vec::new(),
        captured,
    )
    .await;
    // Keep the seeded production values (refresh_interval_secs = 3600,
    // daily_budget = 4); only point the source at the mock server.
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1
         WHERE key = 'UKE_SIIB_BROADBAND'",
    )
    .bind(&url)
    .execute(&pool)
    .await
    .unwrap();

    let store = ManualImportStore::in_memory();
    let before = Utc::now();
    let error = run_once(&pool, &store, WorkerSource::UkeSiibBroadband)
        .await
        .expect_err("429 must fail the run");
    assert!(error.to_string().contains("rate"));

    let next_allowed: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_budget
         WHERE source_key = 'UKE_SIIB_BROADBAND'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let next_allowed = next_allowed.expect("429 must set next_allowed_at");
    assert!(
        next_allowed >= before + chrono::Duration::seconds(7_000),
        "Retry-After must win over the one-hour budget interval: {next_allowed}"
    );
    assert!(
        next_allowed <= before + chrono::Duration::seconds(7_400),
        "Retry-After must be honored without overshooting: {next_allowed}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn broadband_exhausted_budget_skips_http(pool: PgPool) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, daily_budget = 0, refresh_interval_secs = 0
         WHERE key = 'UKE_SIIB_BROADBAND'",
    )
    .bind(format!("http://{address}/2020.zip"))
    .execute(&pool)
    .await
    .unwrap();

    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::UkeSiibBroadband)
        .await
        .unwrap()
        .unwrap();
    assert!(stats.skipped);
    assert_eq!(stats.seen, 0);

    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), listener.accept())
            .await
            .is_err(),
        "budget exhaustion must not contact the server"
    );

    let (heartbeat, success): (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, last_success_at FROM worker_heartbeats
         WHERE worker = 'uke-siib-broadband-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "DEGRADED");
    assert!(success.is_none());
    let run: String = sqlx::query_scalar(
        "SELECT status FROM worker_runs
         WHERE worker = 'uke-siib-broadband-worker' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, "DEGRADED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn corrupt_200_records_cache_error_and_keeps_last_good_snapshot(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let url = mock_sequence(
        vec![
            ("200 OK", vec![("ETag", "\"v1\"")], zip_bytes()),
            (
                "200 OK",
                vec![("ETag", "\"v2\"")],
                b"this is not a zip archive".to_vec(),
            ),
        ],
        captured,
    )
    .await;
    set_source_url(&pool, &url).await;
    let store = ManualImportStore::in_memory();
    run_once(&pool, &store, WorkerSource::UkeSiibBroadband)
        .await
        .unwrap()
        .unwrap();

    let error = run_once(&pool, &store, WorkerSource::UkeSiibBroadband)
        .await
        .expect_err("a corrupt archive must fail the run");
    assert!(error.to_string().to_ascii_lowercase().contains("zip"));

    let cache: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'UKE_SIIB_BROADBAND'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, "ERROR");
    let (etag, hash): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT etag, content_sha256 FROM fetch_cache
         WHERE source_key = 'UKE_SIIB_BROADBAND'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        etag.as_deref(),
        Some("\"v1\""),
        "a failed 200 keeps the last good ETag"
    );
    assert!(hash.is_some(), "a failed 200 keeps the last good hash");
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM broadband_sites WHERE source = 'UKE_SIIB_BROADBAND'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 3, "the last good snapshot must survive");
    let heartbeat: String = sqlx::query_scalar(
        "SELECT status FROM worker_heartbeats
         WHERE worker = 'uke-siib-broadband-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "FAILED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn broadband_5xx_records_error_without_leaking_the_url(pool: PgPool) {
    let captured = Arc::new(Mutex::new(None));
    let url = mock_http_path(
        "/secret-token.zip",
        "500 Internal Server Error",
        vec![],
        Vec::new(),
        captured.clone(),
    )
    .await;
    set_source_url(&pool, &url).await;

    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::UkeSiibBroadband)
        .await
        .expect_err("500 must fail the run");
    assert!(error.to_string().contains("HTTP 500"));
    assert!(
        !error.to_string().contains("secret-token"),
        "the bulk URL leaked into the returned error: {error}"
    );

    let request = captured.lock().await.clone().unwrap();
    assert!(request.starts_with("GET /secret-token.zip "));

    let (run_error, freshness_error): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT (SELECT error FROM worker_runs
                   WHERE worker = 'uke-siib-broadband-worker'
                   ORDER BY id DESC LIMIT 1),
                (SELECT last_error FROM source_freshness
                   WHERE source_key = 'UKE_SIIB_BROADBAND')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    for (kind, message) in [
        ("worker_runs.error", run_error),
        ("source_freshness.last_error", freshness_error),
    ] {
        let message = message.unwrap_or_else(|| panic!("{kind} must be recorded"));
        assert!(message.contains("HTTP 500"), "{kind}: {message}");
        assert!(
            !message.contains("secret-token"),
            "persisted URL in {kind}: {message}"
        );
        assert!(
            !message.contains("127.0.0.1"),
            "persisted URL host in {kind}: {message}"
        );
    }

    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM broadband_sites WHERE source = 'UKE_SIIB_BROADBAND'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 0);
    let (cache, next_allowed): (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'UKE_SIIB_BROADBAND'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, "ERROR");
    assert!(next_allowed.is_some_and(|value| value > Utc::now()));
    let heartbeat: String = sqlx::query_scalar(
        "SELECT status FROM worker_heartbeats
         WHERE worker = 'uke-siib-broadband-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "FAILED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn broadband_identical_200_hash_skips_rewrite_and_changed_200_writes(pool: PgPool) {
    let original = zip_bytes();
    let changed_csv = String::from_utf8(node_csv())
        .unwrap()
        .replace("Węzeł Warszawa Centrum", "Węzeł Warszawa Centrum v2")
        .into_bytes();
    let changed = zip_bytes_with_node(&changed_csv);
    let captured = Arc::new(Mutex::new(Vec::new()));
    let url = mock_sequence(
        vec![
            ("200 OK", vec![("ETag", "\"v1\"")], original.clone()),
            ("200 OK", vec![("ETag", "\"v2\"")], original),
            ("200 OK", vec![("ETag", "\"v3\"")], changed),
        ],
        captured.clone(),
    )
    .await;
    set_source_url(&pool, &url).await;
    let store = ManualImportStore::in_memory();
    let first = run_once(&pool, &store, WorkerSource::UkeSiibBroadband)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.seen, 3);
    let before: Vec<(String, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, fetched_at, updated_at FROM broadband_sites
         WHERE source = 'UKE_SIIB_BROADBAND' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    let second = run_once(&pool, &store, WorkerSource::UkeSiibBroadband)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.seen, 0, "identical 200 ZIP skips parse/upsert");
    assert_eq!(second.changed, 0);
    let after: Vec<(String, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, fetched_at, updated_at FROM broadband_sites
         WHERE source = 'UKE_SIIB_BROADBAND' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(after, before, "identical 200 ZIP does not rewrite rows");
    let cache: (String, Option<String>, Option<i32>) = sqlx::query_as(
        "SELECT status, etag, length(content_sha256)::int
         FROM fetch_cache WHERE source_key = 'UKE_SIIB_BROADBAND'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "NOT_MODIFIED");
    assert_eq!(cache.1.as_deref(), Some("\"v1\""));
    assert_eq!(cache.2, Some(64));

    let third = run_once(&pool, &store, WorkerSource::UkeSiibBroadband)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(third.seen, 3);
    assert_eq!(third.changed, 3);
    let name: String = sqlx::query_scalar(
        "SELECT name FROM broadband_sites
         WHERE source = 'UKE_SIIB_BROADBAND' AND external_id = '000123'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(name, "Węzeł Warszawa Centrum v2");
    let cache: (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache WHERE source_key = 'UKE_SIIB_BROADBAND'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "OK");
    assert_eq!(cache.1.as_deref(), Some("\"v3\""));
}
