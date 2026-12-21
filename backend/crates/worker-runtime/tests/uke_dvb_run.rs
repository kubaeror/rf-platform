//! Database and mock-HTTP tests for the UKE DVB-T/T2 worker (Phase C11b).
//!
//! Every test uses a local mock dane.gov.pl API. The live resources API and the
//! live ZIP are never contacted. The full ZIP fixture is the researched
//! 2026-11-30 dataset-994 resource; the small fixtures trim its rows while
//! keeping the exact CP1250 header, delimiter, decimal comma and dates.

use std::io::{Cursor, Read};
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

const FULL_ZIP: &[u8] = include_bytes!("fixtures/phase_c11b/dvb.zip");

const TITLE: &str =
    "Wykaz pozwoleń radiowych dla stacji telewizyjnych pracujących w służbie radiodyfuzyjnej";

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
            resource_id: "3994777",
            resource_created: "2026-11-30T08:25:19Z",
            zip_status: "200 OK",
            zip_body: FULL_ZIP.to_vec(),
            zip_etag: "\"dvb-full-v1\"",
        }
    }

    fn mini(zip_body: Vec<u8>, resource_id: &'static str, created: &'static str) -> Self {
        Self {
            resources_status: "200 OK",
            resource_id,
            resource_created: created,
            zip_status: "200 OK",
            zip_body,
            zip_etag: "\"dvb-mini-v1\"",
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
                } else if path == "/dvb.zip" {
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
                "id": "123456",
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
                    "file_url": format!("{base_url}/dvb.zip"),
                    "file_size": 117_123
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
         WHERE key = 'UKE_DVB'",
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
    run_once_at(pool, store, WorkerSource::UkeDvb, fixed_now()).await
}

async fn set_source_url(pool: &PgPool, base_url: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, enabled = true, license_status = 'approved'
         WHERE key = 'UKE_DVB'",
    )
    .bind(format!("{base_url}/resources"))
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_uke_tables(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO stations (business_key, source_type, station_kind, row_hash)
         VALUES ('seed-dvb-station', 'UKE', 'BROADCAST', repeat('c', 64))",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_sites (business_key, source_type, network_type, row_hash)
         VALUES ('seed-dvb-site', 'UKE', 'DVB-T2', repeat('d', 64))",
    )
    .execute(pool)
    .await
    .unwrap();
}

fn full_r_csv() -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(Cursor::new(FULL_ZIP)).unwrap();
    let mut member = archive
        .by_name("pozwolenia_ntc_r_2026-11-26.csv")
        .expect("the full DVB ZIP contains the _r CSV");
    let mut bytes = Vec::new();
    member.read_to_end(&mut bytes).unwrap();
    bytes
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
    let lines = csv_lines(&full_r_csv());
    let mut output = Vec::new();
    output.extend_from_slice(&lines[0]);
    output.extend_from_slice(b"\r\n");
    for row in &lines[1..=rows] {
        output.extend_from_slice(row);
        output.extend_from_slice(b"\r\n");
    }
    output
}

/// Keeps the exact header and the first row for each requested mux label.
fn mini_csv_for_labels(labels: &[&str]) -> Vec<u8> {
    let lines = csv_lines(&full_r_csv());
    let mut output = Vec::new();
    output.extend_from_slice(&lines[0]);
    output.extend_from_slice(b"\r\n");
    for label in labels {
        let needle = format!(";{label};").into_bytes();
        let row = lines[1..]
            .iter()
            .find(|row| row.windows(needle.len()).any(|window| window == needle))
            .unwrap_or_else(|| panic!("no source row for {label}"));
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

/// Replaces one text field without requiring equal byte lengths, then
/// re-encodes the mini fixture as CP1250/CRLF.
fn replace_text(haystack: &[u8], needle: &str, replacement: &str) -> Vec<u8> {
    let text = encoding_rs::WINDOWS_1250.decode(haystack).0.into_owned();
    assert!(text.contains(needle), "fixture does not contain {needle:?}");
    let replaced = text.replacen(needle, replacement, 1);
    let (bytes, _, _) = encoding_rs::WINDOWS_1250.encode(&replaced);
    bytes.into_owned()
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
        ("pozwolenia_ntc_r_2026-11-26.csv", &csv),
        ("pozwolenia_ntc_h_2026-11-26.csv", &csv),
    ])
}

fn mini_zip_csv(csv: &[u8]) -> Vec<u8> {
    zip_with(&[
        ("pozwolenia_ntc_r_2026-11-26.csv", csv),
        ("pozwolenia_ntc_h_2026-11-26.csv", csv),
    ])
}

#[derive(Debug, sqlx::FromRow)]
struct SnapshotCounts {
    networks: i64,
    multiplexes: i64,
    current_multiplexes: i64,
    sites: i64,
    transmitters: i64,
    current: i64,
    history: i64,
}

async fn counts(pool: &PgPool) -> SnapshotCounts {
    sqlx::query_as(
        "SELECT
             (SELECT count(*) FROM broadcast_networks WHERE source_key = 'UKE_DVB') AS networks,
             (SELECT count(*) FROM broadcast_multiplexes WHERE source_key = 'UKE_DVB') AS multiplexes,
             (SELECT count(*) FROM broadcast_multiplexes
               WHERE source_key = 'UKE_DVB' AND status IN ('active', 'experimental')) AS current_multiplexes,
             (SELECT count(*) FROM broadcast_sites WHERE source_key = 'UKE_DVB') AS sites,
             (SELECT count(*) FROM broadcast_transmitters WHERE source_key = 'UKE_DVB') AS transmitters,
             (SELECT count(*) FROM broadcast_transmitters
               WHERE source_key = 'UKE_DVB' AND is_current) AS current,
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

    let stats = run_fixed(&pool, &store).await.unwrap().unwrap();
    assert_eq!(stats.seen, 731);
    assert_eq!(stats.changed, 654);
    assert!(!stats.skipped);

    let first = counts(&pool).await;
    assert_eq!(first.networks, 14);
    assert_eq!(first.multiplexes, 94);
    assert_eq!(first.current_multiplexes, 92);
    assert_eq!(first.sites, 632);
    assert_eq!(first.transmitters, 654);
    assert_eq!(first.current, 650);
    assert_eq!(first.history, 0);

    let official_ids: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM broadcast_multiplexes
         WHERE source_key = 'UKE_DVB'
           AND (official_ensemble_id IS NOT NULL
                OR official_network_id IS NOT NULL
                OR official_transport_stream_id IS NOT NULL)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(official_ids, 0, "official DVB IDs must never be inferred");

    let mux8: (i32, String, i64, i32, String, String) = sqlx::query_as(
        "SELECT m.bandwidth_hz, t.system, m.frequency_hz, m.bandwidth_hz,
                n.standard, n.scope
         FROM broadcast_transmitters t
         JOIN broadcast_multiplexes m ON m.id = t.multiplex_id
         JOIN broadcast_networks n ON n.id = m.network_id
         WHERE t.source_key = 'UKE_DVB'
           AND t.decision_number = 'DC.WRT.5101.628.2024.3'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        mux8,
        (
            7_000_000,
            "DVB-T/T2".to_string(),
            191_500_000,
            7_000_000,
            "DVB-T/T2".to_string(),
            "national".to_string()
        ),
        "MUX8 is 7 MHz VHF DVB-T/T2, never 8 MHz UHF DVB-T2"
    );

    let five_g_network: (String, String, bool) = sqlx::query_as(
        "SELECT standard, scope, is_experimental FROM broadcast_networks
         WHERE source_key = 'UKE_DVB' AND network_key = 'dvb:5g-broadcast-eksperyment'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        five_g_network,
        ("5G_BROADCAST".to_string(), "experimental".to_string(), true)
    );
    let five_g_transmitters: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM broadcast_transmitters
         WHERE source_key = 'UKE_DVB' AND system = '5G Broadcast' AND is_experimental",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(five_g_transmitters, 3);

    let litwa: (String, String) = sqlx::query_as(
        "SELECT n.scope, t.system
         FROM broadcast_networks n
         JOIN broadcast_multiplexes m ON m.network_id = n.id
         JOIN broadcast_transmitters t ON t.multiplex_id = m.id
         WHERE n.source_key = 'UKE_DVB' AND n.network_key = 'dvb:mux-litwa'
         LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(litwa, ("cross_border".to_string(), "DVB-T".to_string()));

    let local: String = sqlx::query_scalar(
        "SELECT scope FROM broadcast_networks
         WHERE source_key = 'UKE_DVB' AND network_key = 'dvb:muxl1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(local, "local");

    let (heartbeat, run, fresh): (String, String, bool) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'uke-dvb-worker'),
                (SELECT status FROM worker_runs
                  WHERE worker = 'uke-dvb-worker' ORDER BY id DESC LIMIT 1),
                (SELECT NOT stale FROM source_freshness WHERE source_key = 'UKE_DVB')",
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
    assert!(requests[1].contains("/dvb.zip"));

    let second = run_fixed(&pool, &store).await.unwrap().unwrap();
    assert_eq!(
        second.seen, 0,
        "an unchanged ZIP hash skips parsing and reports no newly seen rows"
    );
    assert_eq!(second.changed, 0, "a repeated snapshot changes no row hash");
    let after = counts(&pool).await;
    assert_eq!(after.networks, first.networks);
    assert_eq!(after.multiplexes, first.multiplexes);
    assert_eq!(after.sites, first.sites);
    assert_eq!(after.transmitters, first.transmitters);
    assert_eq!(after.current, first.current);
    assert_eq!(after.history, 0);
    let requests = server.requests.lock().await.clone();
    assert_eq!(requests.len(), 4);
    assert!(
        requests[3]
            .to_ascii_lowercase()
            .contains("if-none-match: \"dvb-full-v1\""),
        "the ZIP cache must be revalidated: {}",
        requests[3]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn special_networks_bands_and_systems_are_stored(pool: PgPool) {
    let csv = mini_csv_for_labels(&[
        "MUX3",
        "MUX8",
        "MUXL1",
        "MUXL4",
        "MUX Litwa",
        "5G Broadcast - eksperyment",
        "DVB-T2 eksperyment",
    ]);
    let zip = zip_with(&[
        ("pozwolenia_ntc_r_2026-11-26.csv", &csv),
        ("pozwolenia_ntc_h_2026-11-26.csv", &csv),
    ]);
    let server = mock_server(ServerConfig::mini(zip, "3994777", "2026-11-30T08:25:19Z")).await;
    set_source(&pool, &server.base_url, 10).await;
    let store = ManualImportStore::in_memory();

    let stats = run_fixed(&pool, &store).await.unwrap().unwrap();
    assert_eq!(stats.seen, 7);
    assert_eq!(stats.changed, 7);

    let networks: Vec<(String, String, String, bool)> = sqlx::query_as(
        "SELECT network_key, standard, scope, is_experimental
         FROM broadcast_networks WHERE source_key = 'UKE_DVB' ORDER BY network_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        networks,
        vec![
            (
                "dvb:5g-broadcast-eksperyment".to_string(),
                "5G_BROADCAST".to_string(),
                "experimental".to_string(),
                true
            ),
            (
                "dvb:dvb-t2-eksperyment".to_string(),
                "DVB-T2".to_string(),
                "experimental".to_string(),
                true
            ),
            (
                "dvb:mux3".to_string(),
                "DVB-T2".to_string(),
                "national".to_string(),
                false
            ),
            (
                "dvb:mux8".to_string(),
                "DVB-T/T2".to_string(),
                "national".to_string(),
                false
            ),
            (
                "dvb:muxl1".to_string(),
                "DVB-T2".to_string(),
                "local".to_string(),
                false
            ),
            (
                "dvb:muxl4".to_string(),
                "DVB-T".to_string(),
                "local".to_string(),
                false
            ),
            (
                "dvb:mux-litwa".to_string(),
                "DVB-T".to_string(),
                "cross_border".to_string(),
                false
            ),
        ]
    );

    let mux8_bandwidths: Vec<i32> = sqlx::query_scalar(
        "SELECT bandwidth_hz FROM broadcast_multiplexes
         WHERE source_key = 'UKE_DVB' AND block_or_channel = '7'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(mux8_bandwidths, vec![7_000_000]);

    let uhf_bandwidths: Vec<i32> = sqlx::query_scalar(
        "SELECT bandwidth_hz FROM broadcast_multiplexes
         WHERE source_key = 'UKE_DVB' AND block_or_channel IN ('29', '38', '27', '23', '40', '31')",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(
        uhf_bandwidths
            .iter()
            .all(|bandwidth| *bandwidth == 8_000_000),
        "all UHF multiplexes are 8 MHz: {uhf_bandwidths:?}"
    );

    let five_g_system: (String, bool) = sqlx::query_as(
        "SELECT system, is_experimental FROM broadcast_transmitters
         WHERE source_key = 'UKE_DVB' AND system = '5G Broadcast'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(five_g_system, ("5G Broadcast".to_string(), true));

    let systems: Vec<(String, String)> = sqlx::query_as(
        "SELECT n.network_key, t.system
         FROM broadcast_networks n
         JOIN broadcast_multiplexes m ON m.network_id = n.id
         JOIN broadcast_transmitters t ON t.multiplex_id = m.id
         WHERE n.source_key = 'UKE_DVB' AND n.network_key IN ('dvb:mux8', 'dvb:mux-litwa')
         ORDER BY n.network_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        systems,
        vec![
            ("dvb:mux8".to_string(), "DVB-T/T2".to_string()),
            ("dvb:mux-litwa".to_string(), "DVB-T".to_string()),
        ]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn history_is_appended_only_when_the_row_hash_changes(pool: PgPool) {
    let v1 = mini_zip(1);
    let first_server = mock_server(ServerConfig::mini(v1, "3994777", "2026-11-30T08:25:19Z")).await;
    set_source(&pool, &first_server.base_url, 10).await;
    let store = ManualImportStore::in_memory();

    let stats = run_fixed(&pool, &store).await.unwrap().unwrap();
    assert_eq!(stats.seen, 1);
    assert_eq!(stats.changed, 1);
    let (first_hash, first_valid_to): (String, Option<NaiveDate>) = sqlx::query_as(
        "SELECT row_hash, valid_to FROM broadcast_transmitters WHERE source_key = 'UKE_DVB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        first_valid_to,
        Some(NaiveDate::from_ymd_opt(2027, 3, 16).unwrap())
    );

    // A new resource extends the same decision; the natural identity stays the
    // same while the canonical row hash changes.
    let extended = replace_bytes(&mini_csv(1), b"16.03.2027", b"16.03.2028");
    let v2 = zip_with(&[
        ("pozwolenia_ntc_r_2026-11-26.csv", &extended),
        ("pozwolenia_ntc_h_2026-11-26.csv", &extended),
    ]);
    let second_server =
        mock_server(ServerConfig::mini(v2, "3994778", "2026-12-30T08:25:19Z")).await;
    set_source(&pool, &second_server.base_url, 10).await;

    let stats = run_fixed(&pool, &store).await.unwrap().unwrap();
    assert_eq!(stats.seen, 1);
    assert_eq!(stats.changed, 1);
    let current = counts(&pool).await;
    assert_eq!(current.transmitters, 1, "the same transmitter is updated");
    assert_eq!(current.history, 1);

    let (second_hash, second_valid_to): (String, Option<NaiveDate>) = sqlx::query_as(
        "SELECT row_hash, valid_to FROM broadcast_transmitters WHERE source_key = 'UKE_DVB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_ne!(first_hash, second_hash);
    assert_eq!(
        second_valid_to,
        Some(NaiveDate::from_ymd_opt(2028, 3, 16).unwrap())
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

    let third_extended = replace_bytes(&mini_csv(1), b"16.03.2027", b"16.03.2028");
    let third_zip = zip_with(&[
        ("pozwolenia_ntc_r_2026-11-26.csv", &third_extended),
        ("pozwolenia_ntc_h_2026-11-26.csv", &third_extended),
    ]);
    let third_server = mock_server(ServerConfig::mini(
        third_zip,
        "3994779",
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
async fn mutable_fields_update_in_place_and_archive_the_old_state(pool: PgPool) {
    let first_server = mock_server(ServerConfig::mini(
        mini_zip(1),
        "3994777",
        "2026-11-30T08:25:19Z",
    ))
    .await;
    set_source(&pool, &first_server.base_url, 10).await;
    let store = ManualImportStore::in_memory();
    run_fixed(&pool, &store).await.unwrap().unwrap();

    let mut previous_hash: String = sqlx::query_scalar(
        "SELECT row_hash FROM broadcast_transmitters WHERE source_key = 'UKE_DVB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    // Each variant changes exactly one mutable field while keeping the natural
    // key (site, mux, decision, date, antenna configuration, experimental
    // class) unchanged. The transmitter must update in place and archive the
    // previous state, not insert a second row.
    let variants = [
        ("permit_status", ";Zmiana eksperym.;", ";Pozwolenie;"),
        ("erp_watts", ";20;0,1;ND;", ";20;0,3;ND;"),
        ("polarization", ";H;", ";V;"),
        (
            "antenna_type",
            ";UTV-11/2/LP / (1x1);",
            ";UTV-11/2/LP / (1x2);",
        ),
        ("frequency_hz", ";40;626;8;", ";40;627;8;"),
        ("bandwidth_hz", ";40;626;8;", ";40;626;7;"),
        ("radiation_pattern", ";ND;", ";D;"),
    ];

    for (index, (label, old, new)) in variants.iter().enumerate() {
        let csv = replace_text(&mini_csv(1), old, new);
        let zip = mini_zip_csv(&csv);
        let server = mock_server(ServerConfig::mini(zip, "3994790", "2026-12-30T08:25:19Z")).await;
        set_source(&pool, &server.base_url, 10).await;

        let stats = run_fixed(&pool, &store).await.unwrap().unwrap();
        assert_eq!(stats.changed, 1, "{label}");
        let after = counts(&pool).await;
        assert_eq!(after.transmitters, 1, "{label} must update in place");
        assert_eq!(after.history, index as i64 + 1, "{label} history");

        let current_hash: String = sqlx::query_scalar(
            "SELECT row_hash FROM broadcast_transmitters WHERE source_key = 'UKE_DVB'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_ne!(current_hash, previous_hash, "{label}");
        let history_hash: String = sqlx::query_scalar(
            "SELECT row_hash FROM broadcast_transmitter_history ORDER BY id DESC LIMIT 1",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            history_hash, previous_hash,
            "{label} must archive the superseded state"
        );
        previous_hash = current_hash;
    }

    assert_eq!(counts(&pool).await.history, variants.len() as i64);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn a_snapshot_drop_over_half_aborts_before_pruning(pool: PgPool) {
    let full_server = mock_server(ServerConfig::full()).await;
    set_source(&pool, &full_server.base_url, 10).await;
    let store = ManualImportStore::in_memory();
    run_fixed(&pool, &store).await.unwrap().unwrap();
    let before = counts(&pool).await;
    assert_eq!(before.transmitters, 654);
    assert_eq!(before.current, 650);

    let small_server = mock_server(ServerConfig::mini(
        mini_zip(1),
        "3994778",
        "2026-12-30T08:25:19Z",
    ))
    .await;
    set_source(&pool, &small_server.base_url, 10).await;

    let error = run_fixed(&pool, &store)
        .await
        .expect_err("a 650-to-1 row drop must abort");
    assert!(error.to_string().contains("drop"), "{error}");
    let after = counts(&pool).await;
    assert_eq!(after.transmitters, 654);
    assert_eq!(after.current, 650);
    assert_eq!(after.history, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn production_seed_allows_daily_retry_but_not_hourly(pool: PgPool) {
    let server = mock_server(ServerConfig::mini(
        mini_zip(1),
        "3994777",
        "2026-11-30T08:25:19Z",
    ))
    .await;
    set_source_url(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();

    let (refresh, budget, schedule): (i32, i32, String) = sqlx::query_as(
        "SELECT (SELECT refresh_interval_secs FROM source_catalog WHERE key = 'UKE_DVB'),
                (SELECT daily_budget FROM source_catalog WHERE key = 'UKE_DVB'),
                (SELECT schedule FROM worker_catalog WHERE worker = 'uke-dvb-worker')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(refresh, 86_400, "the source retries daily");
    assert_eq!(budget, 4);
    assert_eq!(schedule, "2592000s", "the worker loop stays monthly");

    let t0 = fixed_now();
    let first = run_once_at(&pool, &store, WorkerSource::UkeDvb, t0)
        .await
        .unwrap()
        .unwrap();
    assert!(!first.skipped);
    assert_eq!(first.seen, 1);
    assert_eq!(server.requests.lock().await.len(), 2);

    let hourly = run_once_at(
        &pool,
        &store,
        WorkerSource::UkeDvb,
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
        WorkerSource::UkeDvb,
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
async fn raw_rows_carry_the_source_attribution_and_licence(pool: PgPool) {
    seed_uke_tables(&pool).await;
    let server = mock_server(ServerConfig::mini(
        mini_zip(1),
        "3994777",
        "2026-11-30T08:25:19Z",
    ))
    .await;
    set_source(&pool, &server.base_url, 10).await;
    let store = ManualImportStore::in_memory();
    run_fixed(&pool, &store).await.unwrap().unwrap();

    let (license, attribution, enabled, approved): (String, String, bool, String) = sqlx::query_as(
        "SELECT license, attribution, enabled, license_status
             FROM source_catalog WHERE key = 'UKE_DVB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(license, "CC BY 4.0");
    assert!(attribution.contains("Urząd Komunikacji Elektronicznej"));
    assert!(attribution.contains("stacji telewizyjnych"));
    assert!(attribution.contains("dane przetworzone przez RF Platform"));
    assert!(enabled);
    assert_eq!(approved, "approved");

    let raw: Value =
        sqlx::query_scalar("SELECT raw FROM broadcast_transmitters WHERE source_key = 'UKE_DVB'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(raw["Status"], json!("Zmiana eksperym."));
    assert_eq!(raw["identyfikator"], json!("3042950"));
    assert_eq!(
        raw["Nazwa multipleksu"],
        json!("5G Broadcast - eksperyment")
    );
    assert_eq!(raw["Nazwa stacji"], json!("Gdańsk Olivia"));
    assert_eq!(raw["_provenance"]["source_key"], json!("UKE_DVB"));
    assert_eq!(raw["_provenance"]["license"], json!("CC BY 4.0"));
    assert!(
        raw["_provenance"]["attribution"]
            .as_str()
            .unwrap()
            .contains("dane przetworzone przez RF Platform")
    );

    let uke_counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM stations), (SELECT count(*) FROM network_sites)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(uke_counts, (1, 1), "UKE regulatory tables are read-only");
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
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'uke-dvb-worker'),
                (SELECT status FROM worker_runs
                  WHERE worker = 'uke-dvb-worker' ORDER BY id DESC LIMIT 1),
                (SELECT count(*) FROM broadcast_transmitters WHERE source_key = 'UKE_DVB')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "SKIPPED");
    assert_eq!(run, "SKIPPED");
    assert_eq!(rows, 0);
}
