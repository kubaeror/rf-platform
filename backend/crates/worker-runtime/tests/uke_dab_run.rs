//! Database and mock-HTTP tests for the UKE DAB+ worker (Phase C11a).
//!
//! Every test uses a local mock dane.gov.pl API. The live resources API and the
//! live ZIP are never contacted. The full ZIP fixture is the researched
//! 2026-11-26 DAB snapshot; the small fixtures are built by trimming its first
//! rows so CP1250, CRLF and the exact UKE header stay intact.

use std::sync::Arc;
use std::time::Duration;

use blob_store::ManualImportStore;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::{RunStats, WorkerSource, run_once_at};

const FULL_ZIP: &[u8] = include_bytes!("fixtures/phase_c11/dab.zip");
const FULL_R: &[u8] = include_bytes!("fixtures/phase_c11/dab/pozwolenia_dab_r_2026-11-26.csv");

const TITLE: &str =
    "Wykazy pozwoleń radiowych dla stacji radiofonicznych pracujących w służbie radiodyfuzyjnej";

#[derive(Clone)]
struct ServerConfig {
    resources_status: &'static str,
    resource_id: &'static str,
    resource_created: &'static str,
    zip_status: &'static str,
    zip_body: Vec<u8>,
    zip_etag: &'static str,
}

impl ServerConfig {
    fn full() -> Self {
        Self {
            resources_status: "200 OK",
            resource_id: "3102403",
            resource_created: "2026-11-30T08:25:19Z",
            zip_status: "200 OK",
            zip_body: FULL_ZIP.to_vec(),
            zip_etag: "\"dab-full-v1\"",
        }
    }

    fn mini(zip_body: Vec<u8>, resource_id: &'static str, created: &'static str) -> Self {
        Self {
            resources_status: "200 OK",
            resource_id,
            resource_created: created,
            zip_status: "200 OK",
            zip_body,
            zip_etag: "\"dab-mini-v1\"",
        }
    }
}

struct MockServer {
    base_url: String,
    requests: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn mock_server(config: ServerConfig) -> MockServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let base_url = format!("http://{address}");
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = requests.clone();
    let server_base_url = base_url.clone();
    let task = tokio::spawn(async move {
        let config = Arc::new(config);
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let captured = captured.clone();
            let config = config.clone();
            let base_url = server_base_url.clone();
            tokio::spawn(async move {
                let mut buffer = vec![0u8; 32 * 1024];
                let read = stream.read(&mut buffer).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                captured.lock().await.push(request.clone());
                let path = request
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or_default()
                    .split('?')
                    .next()
                    .unwrap_or_default()
                    .to_string();

                let (status, headers, body) = if path == "/resources" {
                    let body = if config.resources_status == "200 OK" {
                        resources_body(&base_url, config.resource_id, config.resource_created)
                    } else {
                        Vec::new()
                    };
                    (config.resources_status, Vec::new(), body)
                } else if path == "/dab.zip" {
                    (
                        config.zip_status,
                        vec![("ETag", config.zip_etag.to_string())],
                        config.zip_body.clone(),
                    )
                } else {
                    ("404 Not Found", Vec::new(), Vec::new())
                };

                let mut head = format!("HTTP/1.1 {status}\r\n");
                for (name, value) in headers {
                    head.push_str(&format!("{name}: {value}\r\n"));
                }
                if status == "429 Too Many Requests" {
                    head.push_str("Retry-After: 60\r\n");
                }
                head.push_str(&format!(
                    "Content-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                ));
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(&body).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    MockServer {
        base_url,
        requests,
        task,
    }
}

fn resources_body(base_url: &str, resource_id: &str, created: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "data": [
            {
                "id": "56592",
                "type": "resource",
                "attributes": {
                    "created": "2024-01-01T00:00:00Z",
                    "title": TITLE,
                    "format": "zip",
                    "file_url": format!("{base_url}/old.zip")
                }
            },
            {
                "id": resource_id,
                "type": "resource",
                "attributes": {
                    "created": created,
                    "title": TITLE,
                    "format": "zip",
                    "file_url": format!("{base_url}/dab.zip"),
                    "file_size": 310_916
                }
            }
        ]
    }))
    .unwrap()
}

async fn set_source(pool: &PgPool, base_url: &str, daily_budget: i64) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = $2,
             enabled = true, license_status = 'approved'
         WHERE key = 'UKE_DAB'",
    )
    .bind(format!("{base_url}/resources"))
    .bind(daily_budget)
    .execute(pool)
    .await
    .unwrap();
}

fn fixed_now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 5, 12, 0, 0).unwrap()
}

async fn run_fixed(pool: &PgPool, store: &ManualImportStore) -> anyhow::Result<Option<RunStats>> {
    run_once_at(pool, store, WorkerSource::UkeDab, fixed_now()).await
}

async fn set_source_url(pool: &PgPool, base_url: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, enabled = true, license_status = 'approved'
         WHERE key = 'UKE_DAB'",
    )
    .bind(format!("{base_url}/resources"))
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_uke_tables(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO stations (business_key, source_type, station_kind, row_hash)
         VALUES ('seed-station', 'UKE', 'BROADCAST', repeat('a', 64))",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_sites (business_key, source_type, network_type, row_hash)
         VALUES ('seed-site', 'UKE', 'DAB', repeat('b', 64))",
    )
    .execute(pool)
    .await
    .unwrap();
}

fn csv_lines(bytes: &[u8]) -> Vec<Vec<u8>> {
    bytes
        .split(|byte| *byte == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line).to_vec())
        .filter(|line| !line.is_empty())
        .collect()
}

/// Keeps the exact UKE header and the first `rows` data rows.
fn mini_csv(rows: usize) -> Vec<u8> {
    let lines = csv_lines(FULL_R);
    let mut output = Vec::new();
    output.extend_from_slice(&lines[0]);
    output.extend_from_slice(b"\r\n");
    for row in &lines[1..=rows] {
        output.extend_from_slice(row);
        output.extend_from_slice(b"\r\n");
    }
    output
}

fn replace_bytes(haystack: &[u8], needle: &[u8], replacement: &[u8]) -> Vec<u8> {
    assert_eq!(needle.len(), replacement.len());
    let mut output = Vec::with_capacity(haystack.len());
    let mut index = 0;
    while index < haystack.len() {
        if haystack[index..].starts_with(needle) {
            output.extend_from_slice(replacement);
            index += needle.len();
        } else {
            output.push(haystack[index]);
            index += 1;
        }
    }
    output
}

fn zip_with(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, bytes) in entries {
        use std::io::Write;
        writer.start_file(*name, options).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn mini_zip(rows: usize) -> Vec<u8> {
    let csv = mini_csv(rows);
    zip_with(&[
        ("pozwolenia_dab_r_2026-11-26.csv", &csv),
        ("pozwolenia_dab_h_2026-11-26.csv", &csv),
    ])
}

/// First two UKE rows with the same voivodeship spelled both ways:
/// Andrychów gets ASCII `SLASKIE`, Bielsko-Biała keeps `ŚLĄSKIE`.
fn mini_csv_with_mixed_voivodeships() -> Vec<u8> {
    let bytes = mini_csv(2);
    let text = encoding_rs::WINDOWS_1250.decode(&bytes).0.into_owned();
    let text = text.replacen("MAŁOPOLSKIE", "SLASKIE", 1);
    let (bytes, _, _) = encoding_rs::WINDOWS_1250.encode(&text);
    bytes.into_owned()
}

#[derive(Debug, sqlx::FromRow)]
struct SnapshotCounts {
    networks: i64,
    multiplexes: i64,
    sites: i64,
    transmitters: i64,
    current: i64,
    history: i64,
}

async fn counts(pool: &PgPool) -> SnapshotCounts {
    sqlx::query_as(
        "SELECT
             (SELECT count(*) FROM broadcast_networks WHERE source_key = 'UKE_DAB') AS networks,
             (SELECT count(*) FROM broadcast_multiplexes WHERE source_key = 'UKE_DAB') AS multiplexes,
             (SELECT count(*) FROM broadcast_sites WHERE source_key = 'UKE_DAB') AS sites,
             (SELECT count(*) FROM broadcast_transmitters WHERE source_key = 'UKE_DAB') AS transmitters,
             (SELECT count(*) FROM broadcast_transmitters
               WHERE source_key = 'UKE_DAB' AND is_current) AS current,
             (SELECT count(*) FROM broadcast_transmitter_history) AS history",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn run_imports_the_full_snapshot_and_is_idempotent(pool: PgPool) {
    seed_uke_tables(&pool).await;
    let server = mock_server(ServerConfig::full()).await;
    set_source(&pool, &server.base_url, 10).await;
    let store = ManualImportStore::in_memory();

    // Fixed clock 2026-12-05: the totals stay stable instead of depending on
    // the wall-clock year and permits expiring during the suite's lifetime.
    let stats = run_fixed(&pool, &store).await.unwrap().unwrap();
    assert_eq!(stats.seen, 150);
    assert_eq!(stats.changed, 105);
    assert!(!stats.skipped);

    let first = counts(&pool).await;
    assert_eq!(first.networks, 17);
    assert_eq!(first.multiplexes, 25);
    assert_eq!(first.sites, 99);
    assert_eq!(first.transmitters, 105);
    assert_eq!(first.current, 102);
    assert_eq!(first.history, 0);

    let official_ids: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM broadcast_multiplexes
         WHERE source_key = 'UKE_DAB'
           AND (official_ensemble_id IS NOT NULL
                OR official_network_id IS NOT NULL
                OR official_transport_stream_id IS NOT NULL)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(official_ids, 0, "official DAB IDs must never be inferred");

    let row: (String, String, i64, i64) = sqlx::query_as(
        "SELECT decision_number, polarization, erp_watts::bigint, antenna_height_agl_m::bigint
         FROM broadcast_transmitters
         WHERE source_key = 'UKE_DAB' AND decision_number = 'DC.WRT.5101.664.2023.3'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        row,
        (
            "DC.WRT.5101.664.2023.3".to_string(),
            "V".to_string(),
            8400,
            88
        )
    );

    let (heartbeat, run, fresh): (String, String, bool) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'uke-dab-worker'),
                (SELECT status FROM worker_runs
                  WHERE worker = 'uke-dab-worker' ORDER BY id DESC LIMIT 1),
                (SELECT NOT stale FROM source_freshness WHERE source_key = 'UKE_DAB')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "OK");
    assert_eq!(run, "OK");
    assert!(fresh);

    let uke_counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM stations), (SELECT count(*) FROM network_sites)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(uke_counts, (1, 1), "UKE regulatory tables are read-only");

    let requests = server.requests.lock().await.clone();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].contains("/resources"));
    assert!(requests[1].contains("/dab.zip"));

    let second = run_fixed(&pool, &store).await.unwrap().unwrap();
    assert_eq!(
        second.seen, 0,
        "an unchanged ZIP hash skips parsing and reports no newly seen rows"
    );
    assert_eq!(second.changed, 0, "a repeated snapshot changes no row hash");
    let after = counts(&pool).await;
    assert_eq!(after.networks, first.networks);
    assert_eq!(after.transmitters, first.transmitters);
    assert_eq!(after.history, 0);
    let requests = server.requests.lock().await.clone();
    assert_eq!(requests.len(), 4);
    assert!(
        requests[3]
            .to_ascii_lowercase()
            .contains("if-none-match: \"dab-full-v1\""),
        "the ZIP cache must be revalidated: {}",
        requests[3]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn normalizes_voivodeship_variants_before_storing_sites(pool: PgPool) {
    let csv = mini_csv_with_mixed_voivodeships();
    let zip = zip_with(&[
        ("pozwolenia_dab_r_2026-11-26.csv", &csv),
        ("pozwolenia_dab_h_2026-11-26.csv", &csv),
    ]);
    let server = mock_server(ServerConfig::mini(zip, "3102403", "2026-11-30T08:25:19Z")).await;
    set_source(&pool, &server.base_url, 10).await;
    let store = ManualImportStore::in_memory();

    let stats = run_fixed(&pool, &store).await.unwrap().unwrap();
    assert_eq!(stats.seen, 2);
    assert_eq!(stats.changed, 2);

    let sites: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT external_id, voivodeship FROM broadcast_sites
         WHERE source_key = 'UKE_DAB' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        sites,
        vec![
            ("2323911".to_string(), Some("śląskie".to_string())),
            ("2691585".to_string(), Some("śląskie".to_string())),
        ],
        "ŚLĄSKIE and SLASKIE must both become the canonical lower-case name"
    );
    let distinct: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT voivodeship FROM broadcast_sites WHERE source_key = 'UKE_DAB'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(distinct, vec!["śląskie".to_string()]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn row_drop_guard_ignores_retired_transmitters(pool: PgPool) {
    let server = mock_server(ServerConfig::full()).await;
    set_source(&pool, &server.base_url, 10).await;
    let store = ManualImportStore::in_memory();

    let stats = run_fixed(&pool, &store).await.unwrap().unwrap();
    assert_eq!(stats.seen, 150);
    assert_eq!(stats.changed, 105);
    assert_eq!(counts(&pool).await.current, 102);

    // Simulate two years of retired versions so the stored row count (305) is
    // much larger than the current count (102). The guard must compare the
    // selected snapshot (105) with the current rows, not with the retired
    // history or the raw CSV row count (150).
    for index in 0..200 {
        let row_hash = format!("{:064x}", index + 1);
        sqlx::query(
            "INSERT INTO broadcast_transmitters
                 (multiplex_id, site_id, source_key, decision_number, permit_status,
                  is_experimental, is_current, system, row_hash, raw)
             SELECT multiplex_id, site_id, 'UKE_DAB', $1, 'Pozwolenie',
                    false, false, 'T-DAB', $2, '{}'::jsonb
             FROM broadcast_transmitters
             WHERE source_key = 'UKE_DAB' LIMIT 1",
        )
        .bind(format!("RETIRED-{index}"))
        .bind(row_hash)
        .execute(&pool)
        .await
        .unwrap();
    }
    let seeded = counts(&pool).await;
    assert_eq!(seeded.transmitters, 305);
    assert_eq!(seeded.current, 102);

    let stats = run_fixed(&pool, &store).await.unwrap().unwrap();
    assert_eq!(stats.changed, 0);
    let after = counts(&pool).await;
    assert_eq!(after.transmitters, 305);
    assert_eq!(after.current, 102);
    assert_eq!(after.history, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn production_seed_allows_daily_retry_but_not_hourly(pool: PgPool) {
    let server = mock_server(ServerConfig::mini(
        mini_zip(1),
        "3102403",
        "2026-11-30T08:25:19Z",
    ))
    .await;
    set_source_url(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();

    let (refresh, budget, schedule): (i32, i32, String) = sqlx::query_as(
        "SELECT (SELECT refresh_interval_secs FROM source_catalog WHERE key = 'UKE_DAB'),
                (SELECT daily_budget FROM source_catalog WHERE key = 'UKE_DAB'),
                (SELECT schedule FROM worker_catalog WHERE worker = 'uke-dab-worker')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(refresh, 86_400, "the source retries daily");
    assert_eq!(budget, 4);
    assert_eq!(schedule, "2592000s", "the worker loop stays monthly");

    let t0 = fixed_now();
    let first = run_once_at(&pool, &store, WorkerSource::UkeDab, t0)
        .await
        .unwrap()
        .unwrap();
    assert!(!first.skipped);
    assert_eq!(first.seen, 1);
    assert_eq!(server.requests.lock().await.len(), 2);

    let hourly = run_once_at(
        &pool,
        &store,
        WorkerSource::UkeDab,
        t0 + chrono::Duration::hours(1),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(
        hourly.skipped,
        "the daily budget interval must block an hourly retry"
    );
    assert_eq!(server.requests.lock().await.len(), 2);

    let daily = run_once_at(
        &pool,
        &store,
        WorkerSource::UkeDab,
        t0 + chrono::Duration::days(1),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(!daily.skipped, "the 86,400 s retry must be allowed");
    assert_eq!(server.requests.lock().await.len(), 4);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn history_is_appended_only_when_the_row_hash_changes(pool: PgPool) {
    let v1 = mini_zip(1);
    let first_server = mock_server(ServerConfig::mini(v1, "3102403", "2026-11-30T08:25:19Z")).await;
    set_source(&pool, &first_server.base_url, 10).await;
    let store = ManualImportStore::in_memory();

    let stats = run_fixed(&pool, &store).await.unwrap().unwrap();
    assert_eq!(stats.seen, 1);
    assert_eq!(stats.changed, 1);
    let (first_hash, first_valid_to): (String, Option<NaiveDate>) = sqlx::query_as(
        "SELECT row_hash, valid_to FROM broadcast_transmitters WHERE source_key = 'UKE_DAB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        first_valid_to,
        Some(NaiveDate::from_ymd_opt(2027, 8, 20).unwrap())
    );

    // A new resource extends the same decision; the natural identity stays the
    // same while the canonical row hash changes.
    let extended = replace_bytes(&mini_csv(1), b"20.08.2027", b"20.08.2028");
    let v2 = zip_with(&[
        ("pozwolenia_dab_r_2026-11-26.csv", &extended),
        ("pozwolenia_dab_h_2026-11-26.csv", &extended),
    ]);
    let second_server =
        mock_server(ServerConfig::mini(v2, "3102404", "2026-12-30T08:25:19Z")).await;
    set_source(&pool, &second_server.base_url, 10).await;

    let stats = run_fixed(&pool, &store).await.unwrap().unwrap();
    assert_eq!(stats.seen, 1);
    assert_eq!(stats.changed, 1);
    let current = counts(&pool).await;
    assert_eq!(current.transmitters, 1, "the same transmitter is updated");
    assert_eq!(current.history, 1);

    let (second_hash, second_valid_to): (String, Option<NaiveDate>) = sqlx::query_as(
        "SELECT row_hash, valid_to FROM broadcast_transmitters WHERE source_key = 'UKE_DAB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_ne!(first_hash, second_hash);
    assert_eq!(
        second_valid_to,
        Some(NaiveDate::from_ymd_opt(2028, 8, 20).unwrap())
    );
    let (history_hash, history_valid_to): (String, Option<NaiveDate>) =
        sqlx::query_as("SELECT row_hash, valid_to FROM broadcast_transmitter_history")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        history_hash, first_hash,
        "history archives the superseded state, not the new state"
    );
    assert_eq!(history_valid_to, first_valid_to);

    let third_extended = replace_bytes(&mini_csv(1), b"20.08.2027", b"20.08.2028");
    let third_zip = zip_with(&[
        ("pozwolenia_dab_r_2026-11-26.csv", &third_extended),
        ("pozwolenia_dab_h_2026-11-26.csv", &third_extended),
    ]);
    let third_server = mock_server(ServerConfig::mini(
        third_zip,
        "3102405",
        "2027-01-30T08:25:19Z",
    ))
    .await;
    set_source(&pool, &third_server.base_url, 10).await;
    let stats = run_fixed(&pool, &store).await.unwrap().unwrap();
    assert_eq!(stats.changed, 0);
    assert_eq!(counts(&pool).await.history, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn resources_not_modified_is_a_successful_no_op(pool: PgPool) {
    let mut config = ServerConfig::full();
    config.resources_status = "304 Not Modified";
    config.zip_body = Vec::new();
    let server = mock_server(config).await;
    set_source(&pool, &server.base_url, 10).await;
    let store = ManualImportStore::in_memory();

    let stats = run_fixed(&pool, &store).await.unwrap().unwrap();
    assert_eq!(stats, worker_runtime::RunStats::default());
    assert!(!stats.skipped);
    assert_eq!(server.requests.lock().await.len(), 1);
    assert_eq!(counts(&pool).await.transmitters, 0);

    let (cache, heartbeat, run): (String, String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM fetch_cache
                  WHERE source_key = 'UKE_DAB' AND request_key = 'uke_broadcast:UKE_DAB:resources'),
                (SELECT status FROM worker_heartbeats WHERE worker = 'uke-dab-worker'),
                (SELECT status FROM worker_runs
                  WHERE worker = 'uke-dab-worker' ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, "NOT_MODIFIED");
    assert_eq!(heartbeat, "OK");
    assert_eq!(run, "OK");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn resources_404_fails_and_keeps_the_previous_snapshot(pool: PgPool) {
    let first_server = mock_server(ServerConfig::mini(
        mini_zip(1),
        "3102403",
        "2026-11-30T08:25:19Z",
    ))
    .await;
    set_source(&pool, &first_server.base_url, 10).await;
    let store = ManualImportStore::in_memory();
    run_fixed(&pool, &store).await.unwrap().unwrap();
    assert_eq!(counts(&pool).await.transmitters, 1);

    let mut config = ServerConfig::full();
    config.resources_status = "404 Not Found";
    config.zip_body = Vec::new();
    let failing = mock_server(config).await;
    set_source(&pool, &failing.base_url, 10).await;

    let error = run_fixed(&pool, &store)
        .await
        .expect_err("a 404 discovery response must fail the run");
    assert!(error.to_string().contains("404"), "{error}");
    assert_eq!(counts(&pool).await.transmitters, 1);

    let (heartbeat, run, freshness): (String, String, Option<String>) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'uke-dab-worker'),
                (SELECT status FROM worker_runs
                  WHERE worker = 'uke-dab-worker' ORDER BY id DESC LIMIT 1),
                (SELECT last_error FROM source_freshness WHERE source_key = 'UKE_DAB')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "FAILED");
    assert_eq!(run, "FAILED");
    assert!(freshness.unwrap_or_default().contains("404"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn resources_429_records_a_rate_limit(pool: PgPool) {
    let mut config = ServerConfig::full();
    config.resources_status = "429 Too Many Requests";
    config.zip_body = Vec::new();
    let server = mock_server(config).await;
    set_source(&pool, &server.base_url, 10).await;
    let store = ManualImportStore::in_memory();

    let error = run_fixed(&pool, &store)
        .await
        .expect_err("a 429 must fail the run");
    assert!(error.to_string().contains("429"), "{error}");

    let (cache, heartbeat): (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM fetch_cache
                  WHERE source_key = 'UKE_DAB' AND request_key = 'uke_broadcast:UKE_DAB:resources'),
                (SELECT status FROM worker_heartbeats WHERE worker = 'uke-dab-worker')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, "RATE_LIMITED");
    assert_eq!(heartbeat, "FAILED");
    assert_eq!(counts(&pool).await.transmitters, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn missing_dab_files_aborts_before_writing(pool: PgPool) {
    let first_server = mock_server(ServerConfig::mini(
        mini_zip(1),
        "3102403",
        "2026-11-30T08:25:19Z",
    ))
    .await;
    set_source(&pool, &first_server.base_url, 10).await;
    let store = ManualImportStore::in_memory();
    run_fixed(&pool, &store).await.unwrap().unwrap();
    assert_eq!(counts(&pool).await.transmitters, 1);

    let bad_zip = zip_with(&[("pozwolenia_ukf_r_2026-11-26.csv", FULL_R)]);
    let bad_server = mock_server(ServerConfig::mini(
        bad_zip,
        "3102404",
        "2026-12-30T08:25:19Z",
    ))
    .await;
    set_source(&pool, &bad_server.base_url, 10).await;

    let error = run_fixed(&pool, &store)
        .await
        .expect_err("a ZIP without DAB CSVs must fail");
    let message = error.to_string();
    assert!(message.contains("pozwolenia_dab"), "{message}");
    assert_eq!(counts(&pool).await.transmitters, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn a_snapshot_drop_over_half_aborts_before_pruning(pool: PgPool) {
    let first_server = mock_server(ServerConfig::mini(
        mini_zip(4),
        "3102403",
        "2026-11-30T08:25:19Z",
    ))
    .await;
    set_source(&pool, &first_server.base_url, 10).await;
    let store = ManualImportStore::in_memory();
    run_fixed(&pool, &store).await.unwrap().unwrap();
    assert_eq!(counts(&pool).await.transmitters, 4);

    let small_server = mock_server(ServerConfig::mini(
        mini_zip(1),
        "3102404",
        "2026-12-30T08:25:19Z",
    ))
    .await;
    set_source(&pool, &small_server.base_url, 10).await;

    let error = run_fixed(&pool, &store)
        .await
        .expect_err("a 75% row drop must abort");
    assert!(error.to_string().contains("drop"), "{error}");

    let after = counts(&pool).await;
    assert_eq!(after.transmitters, 4);
    assert_eq!(after.current, 3);
    assert_eq!(after.history, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disabled_or_unapproved_source_never_touches_the_network(pool: PgPool) {
    let server = mock_server(ServerConfig::full()).await;
    set_source(&pool, &server.base_url, 10).await;
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'UKE_DAB'")
        .execute(&pool)
        .await
        .unwrap();
    let store = ManualImportStore::in_memory();

    let error = run_fixed(&pool, &store)
        .await
        .expect_err("a disabled source must fail before any request");
    assert!(error.to_string().contains("disabled"), "{error}");
    assert!(server.requests.lock().await.is_empty());

    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'pending' WHERE key = 'UKE_DAB'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = run_fixed(&pool, &store)
        .await
        .expect_err("an unapproved source must fail before any request");
    assert!(error.to_string().contains("not approved"), "{error}");
    assert!(server.requests.lock().await.is_empty());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn exhausted_budget_skips_all_http_and_records_skipped(pool: PgPool) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    set_source(&pool, &format!("http://{address}"), 0).await;
    let store = ManualImportStore::in_memory();

    let stats = run_fixed(&pool, &store).await.unwrap().unwrap();
    assert!(stats.skipped);
    assert_eq!(stats.seen, 0);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err(),
        "budget exhaustion must not contact the server"
    );

    let (heartbeat, run, rows): (String, String, i64) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'uke-dab-worker'),
                (SELECT status FROM worker_runs
                  WHERE worker = 'uke-dab-worker' ORDER BY id DESC LIMIT 1),
                (SELECT count(*) FROM broadcast_transmitters WHERE source_key = 'UKE_DAB')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "SKIPPED");
    assert_eq!(run, "SKIPPED");
    assert_eq!(rows, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn raw_rows_carry_the_source_attribution_and_licence(pool: PgPool) {
    let server = mock_server(ServerConfig::mini(
        mini_zip(1),
        "3102403",
        "2026-11-30T08:25:19Z",
    ))
    .await;
    set_source(&pool, &server.base_url, 10).await;
    let store = ManualImportStore::in_memory();
    run_fixed(&pool, &store).await.unwrap().unwrap();

    let (license, attribution, enabled, approved): (String, String, bool, String) = sqlx::query_as(
        "SELECT license, attribution, enabled, license_status
             FROM source_catalog WHERE key = 'UKE_DAB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(license, "CC BY 4.0");
    assert!(attribution.contains("Urząd Komunikacji Elektronicznej"));
    assert!(attribution.contains("dane przetworzone przez RF Platform"));
    assert!(enabled);
    assert_eq!(approved, "approved");

    let raw: Value =
        sqlx::query_scalar("SELECT raw FROM broadcast_transmitters WHERE source_key = 'UKE_DAB'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(raw["Status"], json!("Eksperymentalnie"));
    assert_eq!(raw["identyfikator"], json!("2691585"));
    assert_eq!(raw["_provenance"]["source_key"], json!("UKE_DAB"));
    assert_eq!(raw["_provenance"]["license"], json!("CC BY 4.0"));
    assert!(
        raw["_provenance"]["attribution"]
            .as_str()
            .unwrap()
            .contains("dane przetworzone przez RF Platform")
    );
}
