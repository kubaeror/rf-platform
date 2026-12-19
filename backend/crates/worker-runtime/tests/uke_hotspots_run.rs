use std::sync::Arc;

use blob_store::ManualImportStore;
use chrono::Utc;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::{WorkerSource, run_once};

const HEADERS: [&str; 18] = [
    "id",
    "name",
    "province_name",
    "province_code",
    "district_name",
    "district_code",
    "commune_name",
    "commune_code",
    "commune_type",
    "city_name",
    "city_code",
    "street",
    "street_no",
    "latitude",
    "longitude",
    "range",
    "regulation_url",
    "is_deleted",
];

#[allow(clippy::type_complexity)]
type MockResponse = (&'static str, Vec<(&'static str, &'static str)>, Vec<u8>);

/// Builds a one-sheet JST workbook with the exact 18 source headers.
fn workbook(rows: &[Vec<Value>]) -> Vec<u8> {
    let mut workbook = rust_xlsxwriter::Workbook::new();
    let sheet = workbook.add_worksheet();
    for (column, header) in HEADERS.iter().enumerate() {
        sheet.write_string(0, column as u16, *header).unwrap();
    }
    for (offset, values) in rows.iter().enumerate() {
        let row = (offset + 1) as u32;
        assert_eq!(values.len(), HEADERS.len());
        for (column, value) in values.iter().enumerate() {
            let column = column as u16;
            match value {
                Value::Null => {}
                Value::Bool(value) => {
                    sheet.write_boolean(row, column, *value).unwrap();
                }
                Value::Number(value) => {
                    sheet
                        .write_number(row, column, value.as_f64().unwrap())
                        .unwrap();
                }
                Value::String(value) => {
                    sheet.write_string(row, column, value).unwrap();
                }
                other => panic!("unsupported fixture value {other}"),
            }
        }
    }
    workbook.save_to_buffer().unwrap()
}

#[allow(clippy::too_many_arguments)]
fn row(
    id: u64,
    name: Option<&str>,
    province: &str,
    province_code: u64,
    district: &str,
    district_code: u64,
    commune: &str,
    commune_code: u64,
    commune_type: u64,
    city: &str,
    city_code: u64,
    street: &str,
    latitude: &str,
    longitude: &str,
) -> Vec<Value> {
    vec![
        json!(id),
        name.map_or(Value::Null, |value| json!(value)),
        json!(province),
        json!(province_code),
        json!(district),
        json!(district_code),
        json!(commune),
        json!(commune_code),
        json!(commune_type),
        json!(city),
        json!(city_code),
        json!(street),
        Value::Null,
        json!(latitude),
        json!(longitude),
        json!(0),
        Value::Null,
        json!("false"),
    ]
}

fn sample_rows() -> Vec<Vec<Value>> {
    vec![
        row(
            12514,
            Some("Teren przy Basenie \"KAPRY\""),
            "MAZOWIECKIE",
            14,
            "pruszkowski",
            21,
            "Pruszków",
            2,
            1,
            "Pruszków",
            921510,
            "Pruszków",
            "624603.0000000000",
            "478898.0000000000",
        ),
        row(
            12517,
            None,
            "POMORSKIE",
            22,
            "Gdańsk",
            61,
            "Gdańsk",
            1,
            1,
            "Gdańsk",
            933016,
            "ul. Długa/Długi Targ",
            "477442.0000000000",
            "720558.0000000000",
        ),
    ]
}

async fn mock_http(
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
    format!("http://{address}/hotspots.xlsx")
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
    format!("http://{address}/hotspots.xlsx")
}

async fn set_source_url(pool: &PgPool, url: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = 10
         WHERE key = 'UKE_HOTSPOTS'",
    )
    .bind(url)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn hotspots_run_downloads_and_upserts(pool: PgPool) {
    let captured = Arc::new(Mutex::new(None));
    let url = mock_http(
        "200 OK",
        vec![
            (
                "Content-Type",
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            ),
            ("ETag", "\"v1\""),
        ],
        workbook(&sample_rows()),
        captured,
    )
    .await;
    set_source_url(&pool, &url).await;

    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::UkeHotspots)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 2);
    assert_eq!(stats.changed, 2);
    assert!(!stats.skipped);

    let (rows, heartbeat, last_success, freshness): (
        i64,
        String,
        Option<chrono::DateTime<Utc>>,
        Option<chrono::DateTime<Utc>>,
    ) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_sites WHERE source = 'UKE_HOTSPOTS'),
                (SELECT status FROM worker_heartbeats WHERE worker = 'uke-hotspots-worker'),
                (SELECT last_success_at FROM worker_heartbeats WHERE worker = 'uke-hotspots-worker'),
                (SELECT last_success_at FROM source_freshness WHERE source_key = 'UKE_HOTSPOTS')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 2);
    assert_eq!(heartbeat, "OK");
    assert!(last_success.is_some());
    assert!(freshness.is_some());

    let (name, category, license, attribution, confidence, tags, lat, lon): (
        Option<String>,
        String,
        String,
        String,
        String,
        Value,
        f64,
        f64,
    ) = sqlx::query_as(
        "SELECT name, category, license, attribution, confidence, tags,
                ST_Y(location::geometry), ST_X(location::geometry)
         FROM external_sites
         WHERE source = 'UKE_HOTSPOTS' AND external_id = '12514'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(name.as_deref(), Some("Teren przy Basenie \"KAPRY\""));
    assert_eq!(category, "HOTSPOT");
    assert_eq!(license, "CC0 1.0");
    assert_eq!(attribution, "Urząd Komunikacji Elektronicznej");
    assert_eq!(confidence, "HIGH");
    assert_eq!(tags["province_name"], json!("MAZOWIECKIE"));
    assert!((lat - 52.16).abs() < 0.01);
    assert!((lon - 20.82).abs() < 0.01);

    let (cache, run): (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM fetch_cache WHERE source_key = 'UKE_HOTSPOTS'),
                (SELECT status FROM worker_runs
                 WHERE worker = 'uke-hotspots-worker' ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, "OK");
    assert_eq!(run, "OK");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn hotspots_304_does_not_rewrite_rows(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let url = mock_sequence(
        vec![
            (
                "200 OK",
                vec![
                    ("ETag", "\"v1\""),
                    ("Last-Modified", "Wed, 03 Dec 2026 10:00:00 GMT"),
                ],
                workbook(&sample_rows()),
            ),
            ("304 Not Modified", vec![], Vec::new()),
        ],
        captured.clone(),
    )
    .await;
    set_source_url(&pool, &url).await;
    let store = ManualImportStore::in_memory();
    run_once(&pool, &store, WorkerSource::UkeHotspots)
        .await
        .unwrap()
        .unwrap();

    let before: Vec<(String, chrono::DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, fetched_at FROM external_sites
         WHERE source = 'UKE_HOTSPOTS' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let first_success: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM worker_heartbeats WHERE worker = 'uke-hotspots-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(first_success.is_some());

    let stats = run_once(&pool, &store, WorkerSource::UkeHotspots)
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

    let after: Vec<(String, chrono::DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, fetched_at FROM external_sites
         WHERE source = 'UKE_HOTSPOTS' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(after, before, "304 must not rewrite hotspot rows");
    let cache: String =
        sqlx::query_scalar("SELECT status FROM fetch_cache WHERE source_key = 'UKE_HOTSPOTS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache, "NOT_MODIFIED");
    let (status, second_success): (String, Option<chrono::DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, last_success_at FROM worker_heartbeats WHERE worker = 'uke-hotspots-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "OK");
    assert!(second_success > first_success);
    let freshness: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'UKE_HOTSPOTS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(freshness > first_success);
    let run: String = sqlx::query_scalar(
        "SELECT status FROM worker_runs
         WHERE worker = 'uke-hotspots-worker' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, "OK");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn hotspots_429_sets_next_allowed_and_returns_error(pool: PgPool) {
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
    let error = run_once(&pool, &store, WorkerSource::UkeHotspots)
        .await
        .expect_err("429 must fail the run");
    assert!(error.to_string().contains("rate"));

    let next_allowed: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_budget WHERE source_key = 'UKE_HOTSPOTS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(next_allowed.is_some_and(|value| value > Utc::now()));
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM external_sites WHERE source = 'UKE_HOTSPOTS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(rows, 0);
    let (heartbeat, cache): (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'uke-hotspots-worker'),
                (SELECT status FROM fetch_cache WHERE source_key = 'UKE_HOTSPOTS')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "FAILED");
    assert_eq!(cache, "RATE_LIMITED");
    let run: String = sqlx::query_scalar(
        "SELECT status FROM worker_runs
         WHERE worker = 'uke-hotspots-worker' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, "FAILED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn exhausted_budget_skips_http_and_does_not_mark_success(pool: PgPool) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, daily_budget = 0, refresh_interval_secs = 0
         WHERE key = 'UKE_HOTSPOTS'",
    )
    .bind(format!("http://{address}/hotspots.xlsx"))
    .execute(&pool)
    .await
    .unwrap();

    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::UkeHotspots)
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

    let (heartbeat, success): (String, Option<chrono::DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, last_success_at FROM worker_heartbeats WHERE worker = 'uke-hotspots-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "DEGRADED");
    assert!(success.is_none());
    let run: String = sqlx::query_scalar(
        "SELECT status FROM worker_runs
         WHERE worker = 'uke-hotspots-worker' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, "DEGRADED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn empty_200_records_cache_error_and_keeps_last_good_snapshot(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let url = mock_sequence(
        vec![
            ("200 OK", vec![("ETag", "\"v1\"")], workbook(&sample_rows())),
            ("200 OK", vec![("ETag", "\"v2\"")], workbook(&[])),
        ],
        captured,
    )
    .await;
    set_source_url(&pool, &url).await;

    let store = ManualImportStore::in_memory();
    run_once(&pool, &store, WorkerSource::UkeHotspots)
        .await
        .unwrap()
        .unwrap();
    let (first_etag, first_hash): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT etag, content_sha256 FROM fetch_cache WHERE source_key = 'UKE_HOTSPOTS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(first_etag.as_deref(), Some("\"v1\""));
    assert!(first_hash.is_some());

    let error = run_once(&pool, &store, WorkerSource::UkeHotspots)
        .await
        .expect_err("a workbook without hotspot rows must fail");
    assert!(error.to_string().contains("no valid hotspot rows"));

    let cache: String =
        sqlx::query_scalar("SELECT status FROM fetch_cache WHERE source_key = 'UKE_HOTSPOTS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache, "ERROR");
    let (etag, hash): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT etag, content_sha256 FROM fetch_cache WHERE source_key = 'UKE_HOTSPOTS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(etag, first_etag, "failed 200 must keep the last good ETag");
    assert_eq!(hash, first_hash, "failed 200 must keep the last good hash");

    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM external_sites WHERE source = 'UKE_HOTSPOTS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(rows, 2, "the last good snapshot must survive");
    let (heartbeat, heartbeat_error): (String, Option<String>) = sqlx::query_as(
        "SELECT status, last_error FROM worker_heartbeats WHERE worker = 'uke-hotspots-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "FAILED");
    assert!(heartbeat_error.unwrap().contains("no valid hotspot rows"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_error_does_not_persist_the_source_url(pool: PgPool) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = 'http://127.0.0.1:9/secret-token.xlsx',
             refresh_interval_secs = 0, daily_budget = 10
         WHERE key = 'UKE_HOTSPOTS'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::UkeHotspots)
        .await
        .expect_err("connection refused must fail");
    assert!(!error.to_string().contains("127.0.0.1"));
    assert!(!error.to_string().contains("secret-token"));

    let (heartbeat_error, freshness_error): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT (SELECT last_error FROM worker_heartbeats WHERE worker = 'uke-hotspots-worker'),
                (SELECT last_error FROM source_freshness WHERE source_key = 'UKE_HOTSPOTS')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    for message in [heartbeat_error, freshness_error].into_iter().flatten() {
        assert!(!message.contains("127.0.0.1"), "persisted URL: {message}");
        assert!(
            !message.contains("secret-token"),
            "persisted secret: {message}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn hotspots_identical_200_hash_skips_rewrite_and_changed_200_writes(pool: PgPool) {
    let original = workbook(&sample_rows());
    let mut changed_rows = sample_rows();
    changed_rows[0][1] = json!("Teren przy Basenie KAPRY v2");
    let changed = workbook(&changed_rows);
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
    let first = run_once(&pool, &store, WorkerSource::UkeHotspots)
        .await
        .unwrap()
        .unwrap();
    assert!(first.seen > 0);
    let before: Vec<(String, chrono::DateTime<Utc>, chrono::DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, fetched_at, updated_at FROM external_sites
         WHERE source = 'UKE_HOTSPOTS' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    let second = run_once(&pool, &store, WorkerSource::UkeHotspots)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.seen, 0, "identical 200 workbook skips parse/upsert");
    assert_eq!(second.changed, 0);
    let after: Vec<(String, chrono::DateTime<Utc>, chrono::DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, fetched_at, updated_at FROM external_sites
         WHERE source = 'UKE_HOTSPOTS' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        after, before,
        "identical 200 workbook does not rewrite rows"
    );
    let cache: (String, Option<String>, Option<i32>) = sqlx::query_as(
        "SELECT status, etag, length(content_sha256)::int
         FROM fetch_cache WHERE source_key = 'UKE_HOTSPOTS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "NOT_MODIFIED");
    assert_eq!(cache.1.as_deref(), Some("\"v1\""));
    assert_eq!(cache.2, Some(64));

    let third = run_once(&pool, &store, WorkerSource::UkeHotspots)
        .await
        .unwrap()
        .unwrap();
    assert!(third.seen > 0);
    assert!(third.changed > 0);
    let name: String = sqlx::query_scalar(
        "SELECT name FROM external_sites
         WHERE source = 'UKE_HOTSPOTS' AND name = 'Teren przy Basenie KAPRY v2'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(name, "Teren przy Basenie KAPRY v2");
    let cache: (String, Option<String>) =
        sqlx::query_as("SELECT status, etag FROM fetch_cache WHERE source_key = 'UKE_HOTSPOTS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache.0, "OK");
    assert_eq!(cache.1.as_deref(), Some("\"v3\""));
}
