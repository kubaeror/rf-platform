//! World Bank bandwidth parser, worker, cache, and offline import tests.
//!
//! Run ignored database/mock tests with:
//! `set -a; . ./.env; set +a; cargo test -p worker-runtime --test worldbank_bandwidth -- --ignored --test-threads=1`

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use blob_store::ManualImportStore;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use worker_runtime::sources::http_cache;
use worker_runtime::sources::worldbank_bandwidth::{
    DATE_RANGE, DEFAULT_ENDPOINT, INDICATORS, MAX_BODY_BYTES, MAX_REQUESTS_PER_RUN,
    REQUEST_TIMEOUT, SOURCE, USER_AGENT_VALUE, WORKER, WorldBankExportFormat, WorldBankPoint,
    import_worldbank_export, parse_indicator_body, parse_worldbank_export_csv,
    parse_worldbank_export_json, run_worldbank_bandwidth, run_worldbank_bandwidth_with_points,
};
use worker_runtime::{RunStats, WorkerSource, run_once};

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/worldbank")
        .join(name)
}

fn fixture(name: &str) -> Vec<u8> {
    let path = fixture_path(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn fixture_bodies() -> (Vec<u8>, Vec<u8>) {
    (fixture("IT.NET.BNDW.json"), fixture("IT.NET.BNDW.PC.json"))
}

fn first_points() -> Vec<WorldBankPoint> {
    let (bndw, pc) = fixture_bodies();
    let mut points = parse_indicator_body("IT.NET.BNDW", &bndw).unwrap();
    points.extend(parse_indicator_body("IT.NET.BNDW.PC", &pc).unwrap());
    points
}

fn valid_points() -> Vec<WorldBankPoint> {
    vec![
        WorldBankPoint {
            country_iso3: "POL".to_string(),
            year: 2023,
            indicator: "IT.NET.BNDW".to_string(),
            value: 22.5,
            unit: "Mbps".to_string(),
        },
        WorldBankPoint {
            country_iso3: "DEU".to_string(),
            year: 2024,
            indicator: "IT.NET.BNDW".to_string(),
            value: 41.2,
            unit: "Mbps".to_string(),
        },
        WorldBankPoint {
            country_iso3: "POL".to_string(),
            year: 2023,
            indicator: "IT.NET.BNDW.PC".to_string(),
            value: 0.35,
            unit: "bps_per_user".to_string(),
        },
        WorldBankPoint {
            country_iso3: "DEU".to_string(),
            year: 2024,
            indicator: "IT.NET.BNDW.PC".to_string(),
            value: 0.62,
            unit: "bps_per_user".to_string(),
        },
    ]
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

    fn not_modified() -> Self {
        Self::status("304 Not Modified")
    }

    fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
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

fn indicator_from_request(request: &str) -> String {
    let target = request_target(request);
    target
        .split("/indicator/")
        .nth(1)
        .and_then(|rest| rest.split('?').next())
        .unwrap_or_default()
        .to_string()
}

async fn configure_source(
    pool: &PgPool,
    url: Option<&str>,
    refresh_interval_secs: i32,
    daily_budget: i32,
) {
    let updated = sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved', consent_required = false,
             bulk_source_url = $1, refresh_interval_secs = $2, daily_budget = $3
         WHERE key = 'WORLD_BANK_BANDWIDTH'",
    )
    .bind(url)
    .bind(refresh_interval_secs)
    .bind(daily_budget)
    .execute(pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(updated, 1, "WORLD_BANK_BANDWIDTH seed must exist");
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    let query = match table {
        "network_country_bandwidth" => "SELECT count(*) FROM network_country_bandwidth",
        "network_import_runs" => "SELECT count(*) FROM network_import_runs",
        "network_performance_samples" => "SELECT count(*) FROM network_performance_samples",
        "network_sites" => "SELECT count(*) FROM network_sites",
        "stations" => "SELECT count(*) FROM stations",
        "fetch_cache" => "SELECT count(*) FROM fetch_cache",
        "fetch_budget" => "SELECT count(*) FROM fetch_budget",
        other => panic!("unexpected table in test helper: {other}"),
    };
    sqlx::query_scalar(query)
        .fetch_one(pool)
        .await
        .unwrap_or_else(|error| panic!("count {table}: {error}"))
}

async fn untouched_counts(pool: &PgPool) -> [i64; 3] {
    [
        count(pool, "network_performance_samples").await,
        count(pool, "network_sites").await,
        count(pool, "stations").await,
    ]
}

#[test]
fn worldbank_contract_constants_and_cache_keys_match() {
    assert_eq!(SOURCE, "WORLD_BANK_BANDWIDTH");
    assert_eq!(WORKER, "worldbank-bandwidth");
    assert_eq!(DEFAULT_ENDPOINT, "https://api.worldbank.org/v2");
    assert_eq!(USER_AGENT_VALUE, "rf-platform-worldbank/0.1");
    assert_eq!(INDICATORS, ["IT.NET.BNDW", "IT.NET.BNDW.PC"]);
    assert_eq!(DATE_RANGE, "2015:2026");
    assert_eq!(MAX_BODY_BYTES, 16 * 1024 * 1024);
    assert_eq!(REQUEST_TIMEOUT, std::time::Duration::from_secs(45));
    assert_eq!(
        worker_runtime::sources::worldbank_bandwidth::cache_request_key("IT.NET.BNDW"),
        "worldbank:indicator:IT.NET.BNDW"
    );
    assert_eq!(
        worker_runtime::sources::worldbank_bandwidth::cache_request_key("IT.NET.BNDW.PC"),
        "worldbank:indicator:IT.NET.BNDW.PC"
    );
    assert_eq!(
        WorkerSource::WorldBankBandwidth.worker_name(),
        "worldbank-bandwidth"
    );
    assert_eq!(
        WorkerSource::WorldBankBandwidth.source_key(),
        "WORLD_BANK_BANDWIDTH"
    );
    assert_eq!(
        WorkerSource::WorldBankBandwidth.interval(),
        std::time::Duration::from_secs(604_800)
    );
    assert_eq!(
        WorkerSource::WorldBankBandwidth.retry_interval(),
        std::time::Duration::from_secs(3_600)
    );
}

#[test]
fn parses_indicator_fixtures_normalizes_units_skips_nulls_and_rejects_bad_input() {
    let (bndw_body, pc_body) = fixture_bodies();
    let bndw = parse_indicator_body("IT.NET.BNDW", &bndw_body).unwrap();
    assert_eq!(bndw.len(), 4, "null/empty rows are skipped");
    assert_eq!(bndw[0].country_iso3, "POL");
    assert_eq!(bndw[0].year, 2023);
    assert_eq!(bndw[0].indicator, "IT.NET.BNDW");
    assert_eq!(bndw[0].value, 22.5);
    assert_eq!(bndw[0].unit, "Mbps");
    assert_eq!(bndw[1].unit, "Mbps", "API unit field is never trusted");
    assert!(bndw.iter().all(|point| point.unit == "Mbps"));
    assert!(bndw.iter().any(|point| point.country_iso3 == "USA"));
    assert!(bndw.iter().any(|point| point.country_iso3 == "ZZZ"));

    let pc = parse_indicator_body("IT.NET.BNDW.PC", &pc_body).unwrap();
    assert_eq!(pc.len(), 4);
    assert_eq!(pc[0].country_iso3, "POL");
    assert_eq!(pc[0].unit, "bps_per_user");
    assert!(pc.iter().all(|point| point.unit == "bps_per_user"));

    let illegal_values = [
        json!([{}, [{"countryiso3code":"POL","date":"1999","value":1.0,"indicator":{"id":"IT.NET.BNDW"}}]]),
        json!([{}, [{"countryiso3code":"POL","date":"2101","value":1.0,"indicator":{"id":"IT.NET.BNDW"}}]]),
        json!([{}, [{"countryiso3code":"POL","date":"2023","value":-1.0,"indicator":{"id":"IT.NET.BNDW"}}]]),
        json!([{}, [{"countryiso3code":"POL","date":"2023","value":1.0,"indicator":{"id":"IT.NET.BNDW.PC"}}]]),
        json!([{}, [{"countryiso3code":"POL","date":"2023","value":1.0}]]),
        json!({"message":"not a world bank array"}),
        json!([{"metadata": true}]),
    ];
    for body in illegal_values {
        let bytes = serde_json::to_vec(&body).unwrap();
        assert!(
            parse_indicator_body("IT.NET.BNDW", &bytes).is_err(),
            "must reject invalid body: {body}"
        );
    }
    assert!(parse_indicator_body("IT.NET.BNDW", b"not json").is_err());
    assert!(parse_indicator_body("IT.UNKNOWN", &bndw_body).is_err());
}

#[test]
fn parses_worldbank_export_csv_and_json_and_rejects_invalid_rows() {
    let csv = fixture("offline_bandwidth.csv");
    let points = parse_worldbank_export_csv(&csv).unwrap();
    assert_eq!(points.len(), 5);
    assert_eq!(points[0].country_iso3, "POL");
    assert_eq!(points[0].unit, "Mbps");
    assert_eq!(points[3].indicator, "IT.NET.BNDW.PC");
    assert_eq!(points[3].unit, "bps_per_user");

    let json_body = fixture("offline_bandwidth.json");
    let json_points = parse_worldbank_export_json(&json_body).unwrap();
    assert_eq!(json_points, points);

    let array_json = br#"[
      {"country_iso3":"pol","year":"2023","indicator":"IT.NET.BNDW","value":"12.5"},
      {"country_iso3":"DEU","year":2024,"indicator":"IT.NET.BNDW.PC","value":0.5}
    ]"#;
    let parsed = parse_worldbank_export_json(array_json).unwrap();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].country_iso3, "POL");
    assert_eq!(parsed[0].year, 2023);
    assert_eq!(parsed[0].value, 12.5);
    assert_eq!(parsed[0].unit, "Mbps");
    assert_eq!(parsed[1].unit, "bps_per_user");

    for bad_csv in [
        "country_iso3,year,indicator,value\nPOL,2023,IT.NET.BNDW,-1\n",
        "country_iso3,year,indicator,value\nPOL,1999,IT.NET.BNDW,1\n",
        "country_iso3,year,indicator,value\nPOL,2023,IT.UNKNOWN,1\n",
        "country_iso3,year,indicator,value,unit\nPOL,2023,IT.NET.BNDW,1,Mbps\n",
        "country_iso3,year,indicator\nPOL,2023,IT.NET.BNDW\n",
        "country_iso3,year,indicator,value\nPOL,2023,IT.NET.BNDW,NaN\n",
    ] {
        assert!(
            parse_worldbank_export_csv(bad_csv.as_bytes()).is_err(),
            "must reject CSV: {bad_csv}"
        );
    }
    for bad_json in [
        br#"{"rows":[{"country_iso3":"POL","year":2023,"indicator":"IT.NET.BNDW","value":-1}]}"#
            .as_slice(),
        br#"[{"country_iso3":"POL","year":2023,"indicator":"IT.UNKNOWN","value":1}]"#.as_slice(),
        br#"[{"country_iso3":"POL","year":2023,"indicator":"IT.NET.BNDW","value":null}]"#
            .as_slice(),
        br#"[{"country_iso3":"POL","year":2023,"indicator":"IT.NET.BNDW","value":"NaN"}]"#
            .as_slice(),
        br#"{"rows":"not-an-array"}"#.as_slice(),
        b"not json",
    ] {
        assert!(
            parse_worldbank_export_json(bad_json).is_err(),
            "must reject JSON: {:?}",
            String::from_utf8_lossy(bad_json)
        );
    }
}

#[test]
fn bandwidth_cli_dry_run_and_parse_contract() {
    let binary = env!("CARGO_BIN_EXE_network-bandwidth-import");
    let version = std::process::Command::new(binary)
        .arg("--version")
        .output()
        .unwrap();
    assert!(version.status.success());
    let help = std::process::Command::new(binary)
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success());
    let help_text = String::from_utf8_lossy(&help.stdout);
    for expected in ["--source", "--format", "--file", "--dry-run"] {
        assert!(help_text.contains(expected), "missing {expected} in help");
    }

    let dry = std::process::Command::new(binary)
        .args([
            "--source",
            "WORLD_BANK_BANDWIDTH",
            "--format",
            "csv",
            "--file",
            fixture_path("offline_bandwidth.csv").to_str().unwrap(),
            "--dry-run",
        ])
        .env("DATABASE_URL", "")
        .output()
        .unwrap();
    assert!(
        dry.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let summary: Value = serde_json::from_slice(&dry.stdout).unwrap();
    assert_eq!(summary["accepted"], 5);
    assert_eq!(summary["rejected"], 0);

    let bad = std::process::Command::new(binary)
        .args([
            "--source",
            "WORLD_BANK_BANDWIDTH",
            "--format",
            "json",
            "--file",
            "/tmp/does-not-exist-worldbank.json",
        ])
        .env_remove("DATABASE_URL")
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(1));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn with_points_writes_in_scope_upserts_soft_deletes_and_audits(pool: PgPool) {
    let untouched_before = untouched_counts(&pool).await;
    let points = first_points();
    let stats = run_worldbank_bandwidth_with_points(&pool, &points, None)
        .await
        .expect("world bank points sync");
    assert!(stats.seen > 0);
    assert!(stats.changed > 0);
    assert!(!stats.skipped);

    let rows: Vec<(String, i16, String, f64, String, bool)> = sqlx::query_as(
        "SELECT country_code::text, year, indicator, value::float8, unit, active
         FROM network_country_bandwidth
         WHERE source_key = 'WORLD_BANK_BANDWIDTH'
         ORDER BY country_code, indicator",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows.len(),
        4,
        "US/ZZZ rows are filtered to in-scope geo_countries"
    );
    assert_eq!(rows[0].0, "DE");
    assert_eq!(rows[0].2, "IT.NET.BNDW");
    assert_eq!(rows[0].3, 41.2);
    assert_eq!(rows[0].4, "Mbps");
    assert!(rows[0].5);
    assert_eq!(rows[1].0, "DE");
    assert_eq!(rows[1].2, "IT.NET.BNDW.PC");
    assert_eq!(rows[1].4, "bps_per_user");
    assert_eq!(rows[2].0, "PL");
    assert_eq!(rows[3].0, "PL");
    assert!(rows.iter().all(|row| row.5));

    let run: (
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Value,
        String,
    ) = sqlx::query_as(
        "SELECT import_kind, dataset_name, dataset_version, file_sha256::text,
                error, record_counts, status
         FROM network_import_runs WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run.0, "PERFORMANCE");
    assert_eq!(run.1, "worldbank-it-net-bndw");
    assert_eq!(run.2.as_deref(), Some("2015:2026"));
    assert_eq!(run.3, None);
    assert_eq!(run.4, None);
    assert_eq!(run.5, json!({"IT.NET.BNDW": 2, "IT.NET.BNDW.PC": 2}));
    assert_eq!(run.6, "SUCCEEDED");
    assert_eq!(untouched_counts(&pool).await, untouched_before);

    let first_fetched: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_country_bandwidth
         WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;

    sqlx::query(
        "INSERT INTO network_country_bandwidth
             (source_key, country_code, year, indicator, value, unit, fetched_at, active)
         VALUES ('WORLD_BANK_BANDWIDTH', 'PL', 2021, 'IT.NET.BNDW', 10.0, 'Mbps',
                 now() - interval '1 day', true),
                ('PEERINGDB', 'PL', 2021, 'IT.NET.BNDW', 11.0, 'Mbps',
                 now() - interval '1 day', true)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_sites (business_key, source_type, network_type, row_hash)
         VALUES ('seed-site', 'UKE', 'DAB', repeat('b', 64))",
    )
    .execute(&pool)
    .await
    .unwrap();
    let untouched_before_second = untouched_counts(&pool).await;

    let mut second_points = valid_points();
    for point in &mut second_points {
        if point.country_iso3 == "POL" && point.indicator == "IT.NET.BNDW" {
            point.value = 33.3;
        }
    }
    run_worldbank_bandwidth_with_points(&pool, &second_points, Some("a".repeat(64).as_str()))
        .await
        .expect("second sync");

    let updated: (f64, DateTime<Utc>) = sqlx::query_as(
        "SELECT value::float8, fetched_at FROM network_country_bandwidth
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' AND country_code = 'PL'
           AND year = 2023 AND indicator = 'IT.NET.BNDW'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(updated.0, 33.3);
    assert!(updated.1 > first_fetched);

    let stale: bool = sqlx::query_scalar(
        "SELECT active FROM network_country_bandwidth
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' AND country_code = 'PL'
           AND year = 2021 AND indicator = 'IT.NET.BNDW'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!stale, "own older rows are soft-deleted");
    let other_source: bool = sqlx::query_scalar(
        "SELECT active FROM network_country_bandwidth
         WHERE source_key = 'PEERINGDB' AND country_code = 'PL' AND year = 2021",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(other_source, "other source rows are never touched");

    let second_run: (Option<String>, Value) = sqlx::query_as(
        "SELECT file_sha256::text, record_counts FROM network_import_runs
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(second_run.0.as_deref(), Some("a".repeat(64).as_str()));
    assert_eq!(second_run.1, json!({"IT.NET.BNDW": 2, "IT.NET.BNDW.PC": 2}));
    assert_eq!(untouched_counts(&pool).await, untouched_before_second);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn with_points_requires_both_indicators_and_rejects_invalid_gate(pool: PgPool) {
    let only_one: Vec<WorldBankPoint> = valid_points()
        .into_iter()
        .filter(|point| point.indicator == "IT.NET.BNDW")
        .collect();
    let error = run_worldbank_bandwidth_with_points(&pool, &only_one, None)
        .await
        .expect_err("both indicators are required");
    assert!(!error.to_string().is_empty());
    assert_eq!(count(&pool, "network_country_bandwidth").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);

    for bad in [
        WorldBankPoint {
            country_iso3: "POL".to_string(),
            year: 2023,
            indicator: "IT.NET.BNDW".to_string(),
            value: -1.0,
            unit: "Mbps".to_string(),
        },
        WorldBankPoint {
            country_iso3: "POL".to_string(),
            year: 2023,
            indicator: "IT.NET.BNDW".to_string(),
            value: f64::NAN,
            unit: "Mbps".to_string(),
        },
        WorldBankPoint {
            country_iso3: "POL".to_string(),
            year: 1999,
            indicator: "IT.NET.BNDW".to_string(),
            value: 1.0,
            unit: "Mbps".to_string(),
        },
        WorldBankPoint {
            country_iso3: "POL".to_string(),
            year: 2023,
            indicator: "IT.UNKNOWN".to_string(),
            value: 1.0,
            unit: "Mbps".to_string(),
        },
    ] {
        let mut points = valid_points();
        points.push(bad);
        let error = run_worldbank_bandwidth_with_points(&pool, &points, None)
            .await
            .expect_err("invalid point rejects the run");
        assert!(!error.to_string().is_empty());
        assert_eq!(count(&pool, "network_country_bandwidth").await, 0);
        assert_eq!(count(&pool, "network_import_runs").await, 0);
    }

    run_worldbank_bandwidth_with_points(&pool, &valid_points(), None)
        .await
        .unwrap();
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'WORLD_BANK_BANDWIDTH'")
        .execute(&pool)
        .await
        .unwrap();
    let before = count(&pool, "network_import_runs").await;
    let error = run_worldbank_bandwidth_with_points(&pool, &valid_points(), None)
        .await
        .expect_err("disabled gate blocks with_points");
    assert_eq!(
        error.to_string(),
        "source gate blocked: WORLD_BANK_BANDWIDTH"
    );
    assert_eq!(count(&pool, "network_import_runs").await, before);
    let active: i64 =
        sqlx::query_scalar("SELECT count(*) FROM network_country_bandwidth WHERE active")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(active, 4, "disabled gate never soft-deletes");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_disabled_gate_makes_no_http_or_writes(pool: PgPool) {
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'WORLD_BANK_BANDWIDTH'")
        .execute(&pool)
        .await
        .unwrap();
    let mock = MockHttp::start(|_| MockReply::status("500 Internal Server Error")).await;
    let client = reqwest::Client::new();
    let stats = run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .expect("disabled gate returns skipped");
    assert!(stats.skipped);
    assert_eq!(stats.seen, 0);
    assert_eq!(stats.changed, 0);
    assert!(mock.requests().is_empty());
    assert_eq!(count(&pool, "network_country_bandwidth").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);
    assert_eq!(count(&pool, "fetch_cache").await, 0);
    assert_eq!(count(&pool, "fetch_budget").await, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_production_interval_reserves_budget_once_and_runs_both_indicators(pool: PgPool) {
    let mock = MockHttp::start(|request| {
        let (bndw, pc) = fixture_bodies();
        if indicator_from_request(request) == "IT.NET.BNDW" {
            MockReply::ok(bndw)
        } else {
            MockReply::ok(pc)
        }
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 24).await;
    let client = reqwest::Client::new();
    let stats = run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(stats.seen, 4);
    assert_eq!(stats.changed, 4);
    assert_eq!(mock.requests().len(), 2);
    let used: i64 = sqlx::query_scalar(
        "SELECT used_today FROM fetch_budget WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        used, 1,
        "one run-level reservation covers both indicators and all retries"
    );
    assert_eq!(count(&pool, "network_country_bandwidth").await, 4);
    let runs = count(&pool, "network_import_runs").await;
    assert_eq!(runs, 1);
    let cache_rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT request_key, status FROM fetch_cache
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        cache_rows,
        vec![
            (
                "worldbank:indicator:IT.NET.BNDW".to_string(),
                "OK".to_string()
            ),
            (
                "worldbank:indicator:IT.NET.BNDW.PC".to_string(),
                "OK".to_string()
            )
        ]
    );

    let second = run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert!(second.skipped);
    assert_eq!(second.seen, 0);
    assert_eq!(second.changed, 0);
    assert_eq!(
        mock.requests().len(),
        2,
        "production cadence gate blocks the immediate second run"
    );
    assert_eq!(count(&pool, "network_country_bandwidth").await, 4);
    assert_eq!(count(&pool, "network_import_runs").await, runs);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_budget_exhausted_returns_skipped_and_zero_writes(pool: PgPool) {
    let mock = MockHttp::start(|request| {
        let (bndw, pc) = fixture_bodies();
        if indicator_from_request(request) == "IT.NET.BNDW" {
            MockReply::ok(bndw)
        } else {
            MockReply::ok(pc)
        }
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 0).await;
    let client = reqwest::Client::new();
    let stats = run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert!(stats.skipped);
    assert_eq!(stats.seen, 0);
    assert_eq!(stats.changed, 0);
    assert!(mock.requests().is_empty());
    assert_eq!(count(&pool, "network_country_bandwidth").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);
    assert_eq!(count(&pool, "fetch_cache").await, 0);
    let used: Option<i64> = sqlx::query_scalar(
        "SELECT used_today FROM fetch_budget WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_optional(&pool)
    .await
    .unwrap();
    assert_eq!(used, Some(0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_http_200_then_all_304_cache_contract_and_heartbeat(pool: PgPool) {
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        move |request| {
            let indicator = indicator_from_request(request);
            let etag = format!("\"{indicator}-v1\"");
            if *mode.lock().unwrap() >= 1
                && request_header(request, "If-None-Match").as_deref() == Some(etag.as_str())
            {
                return MockReply::not_modified();
            }
            let body = match indicator.as_str() {
                "IT.NET.BNDW" => fixture("IT.NET.BNDW.json"),
                "IT.NET.BNDW.PC" => fixture("IT.NET.BNDW.PC.json"),
                other => panic!("unexpected indicator {other}"),
            };
            MockReply::ok(body)
                .with_header("ETag", &etag)
                .with_header("Last-Modified", "Thu, 18 Dec 2026 00:00:00 GMT")
        }
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 24).await;
    let client = reqwest::Client::new();
    let stats = run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert!(stats.seen > 0);
    assert!(stats.changed > 0);
    assert_eq!(mock.requests().len(), 2);

    let requests = mock.requests();
    let bndw_requests: Vec<&str> = requests
        .iter()
        .map(String::as_str)
        .filter(|request| indicator_from_request(request) == "IT.NET.BNDW")
        .collect();
    assert_eq!(
        request_target(bndw_requests[0]),
        "/country/all/indicator/IT.NET.BNDW?format=json&per_page=20000&date=2015:2026"
    );
    assert_eq!(
        request_target(
            requests
                .iter()
                .find(|request| indicator_from_request(request) == "IT.NET.BNDW.PC")
                .unwrap()
        ),
        "/country/all/indicator/IT.NET.BNDW.PC?format=json&per_page=20000&date=2015:2026"
    );
    assert_eq!(
        request_header(&requests[0], "User-Agent").as_deref(),
        Some("rf-platform-worldbank/0.1")
    );

    type CacheRow = (
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let cache: Vec<CacheRow> = sqlx::query_as(
        "SELECT request_key, status, etag, last_modified, content_sha256
         FROM fetch_cache WHERE source_key = 'WORLD_BANK_BANDWIDTH'
         ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cache.len(), 2);
    assert_eq!(cache[0].0, "worldbank:indicator:IT.NET.BNDW");
    assert_eq!(cache[0].1, "OK");
    assert_eq!(cache[0].2.as_deref(), Some("\"IT.NET.BNDW-v1\""));
    assert_eq!(cache[0].3.as_deref(), Some("Thu, 18 Dec 2026 00:00:00 GMT"));
    assert_eq!(cache[0].4.as_deref().map(str::len), Some(64));
    assert_eq!(cache[1].0, "worldbank:indicator:IT.NET.BNDW.PC");
    assert_eq!(cache[1].1, "OK");
    assert_eq!(cache[1].2.as_deref(), Some("\"IT.NET.BNDW.PC-v1\""));

    let (bndw_body, pc_body) = fixture_bodies();
    let mut hasher = Sha256::new();
    hasher.update(&bndw_body);
    hasher.update(&pc_body);
    let expected_sha = hex::encode(hasher.finalize());
    let audit: (Option<String>, Value, String) = sqlx::query_as(
        "SELECT file_sha256::text, record_counts, status FROM network_import_runs
         WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit.0.as_deref(), Some(expected_sha.as_str()));
    assert_eq!(audit.1, json!({"IT.NET.BNDW": 2, "IT.NET.BNDW.PC": 2}));
    assert_eq!(audit.2, "SUCCEEDED");

    let leaked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE request_key LIKE '%http%' OR request_key LIKE '%?%'
            OR coalesce(etag, '') LIKE '%per_page%' OR content_sha256 IS NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(leaked, 0);
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'fetch_cache'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(
        columns
            .iter()
            .all(|column| !column.to_ascii_lowercase().contains("body")),
        "fetch_cache stores no response body: {columns:?}"
    );
    let used: i64 = sqlx::query_scalar(
        "SELECT used_today FROM fetch_budget WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(used, 1, "one run-level reservation covers both indicators");

    let domain_before: DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM network_country_bandwidth")
            .fetch_one(&pool)
            .await
            .unwrap();
    let fresh_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let runs_before = count(&pool, "network_import_runs").await;

    *mode.lock().unwrap() = 1;
    sqlx::query(
        "UPDATE fetch_budget
         SET next_allowed_at = now() - interval '1 second',
             last_request_at = now() - interval '1 hour'
         WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .execute(&pool)
    .await
    .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let second = run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(second, RunStats::default());
    let requests = mock.requests();
    assert_eq!(requests.len(), 4);
    for request in &requests[2..] {
        assert!(
            request_header(request, "If-None-Match").is_some(),
            "304 must send conditional headers: {request}"
        );
        assert!(request_header(request, "If-Modified-Since").is_some());
    }
    let statuses: Vec<(String, String)> = sqlx::query_as(
        "SELECT request_key, status FROM fetch_cache
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(statuses.len(), 2);
    assert!(statuses.iter().all(|row| row.1 == "NOT_MODIFIED"));
    let cache_after: (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT etag, content_sha256 FROM fetch_cache
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' AND request_key = 'worldbank:indicator:IT.NET.BNDW'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache_after.0.as_deref(), Some("\"IT.NET.BNDW-v1\""));
    assert_eq!(cache_after.1.as_deref().map(str::len), Some(64));
    let domain_after: DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM network_country_bandwidth")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(domain_after, domain_before, "all 304 never rewrites rows");
    assert_eq!(
        count(&pool, "network_import_runs").await,
        runs_before,
        "all 304 writes no audit run"
    );
    let fresh_after: DateTime<Utc> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(fresh_after > fresh_before, "304 refreshes freshness");
    let used: i64 = sqlx::query_scalar(
        "SELECT used_today FROM fetch_budget WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(used, 2, "one reservation per run");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_all_304_via_run_once_refreshes_heartbeat(pool: PgPool) {
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        move |request| {
            let indicator = indicator_from_request(request);
            let etag = format!("\"{indicator}-v1\"");
            if *mode.lock().unwrap() >= 1
                && request_header(request, "If-None-Match").as_deref() == Some(etag.as_str())
            {
                return MockReply::not_modified();
            }
            let body = match indicator.as_str() {
                "IT.NET.BNDW" => fixture("IT.NET.BNDW.json"),
                _ => fixture("IT.NET.BNDW.PC.json"),
            };
            MockReply::ok(body).with_header("ETag", &etag)
        }
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 24).await;
    let store = ManualImportStore::in_memory();
    run_once(&pool, &store, WorkerSource::WorldBankBandwidth)
        .await
        .unwrap()
        .unwrap();
    let first_finished: DateTime<Utc> = sqlx::query_scalar(
        "SELECT last_finished_at FROM worker_heartbeats WHERE worker = 'worldbank-bandwidth'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    *mode.lock().unwrap() = 1;
    sqlx::query(
        "UPDATE fetch_budget
         SET next_allowed_at = now() - interval '1 second',
             last_request_at = now() - interval '1 hour'
         WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .execute(&pool)
    .await
    .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let second = run_once(&pool, &store, WorkerSource::WorldBankBandwidth)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second, RunStats::default());
    let (status, finished, runs): (String, DateTime<Utc>, i64) = sqlx::query_as(
        "SELECT h.status, h.last_finished_at,
                (SELECT count(*) FROM worker_runs WHERE worker = 'worldbank-bandwidth')
         FROM worker_heartbeats h WHERE h.worker = 'worldbank-bandwidth'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "OK");
    assert!(finished > first_finished);
    assert_eq!(runs, 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_mixed_304_200_updates_only_changed_indicator_and_preserves_unchanged(pool: PgPool) {
    let (bndw_v1, pc_body) = fixture_bodies();
    let mut value: Value = serde_json::from_slice(&bndw_v1).unwrap();
    value[1][0]["value"] = json!(99.5);
    let bndw_v2 = Arc::new(serde_json::to_vec(&value).unwrap());
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        let bndw_v1 = bndw_v1.clone();
        let pc_body = pc_body.clone();
        let bndw_v2 = bndw_v2.clone();
        move |request| {
            let indicator = indicator_from_request(request);
            let conditional = request_header(request, "If-None-Match");
            if *mode.lock().unwrap() == 0 {
                let body = if indicator == "IT.NET.BNDW" {
                    bndw_v1.clone()
                } else {
                    pc_body.clone()
                };
                return MockReply::ok(body).with_header("ETag", &format!("\"{indicator}-v1\""));
            }
            if indicator == "IT.NET.BNDW" {
                return MockReply::ok(bndw_v2.as_ref().clone())
                    .with_header("ETag", "\"IT.NET.BNDW-v2\"");
            }
            if conditional.as_deref() == Some("\"IT.NET.BNDW.PC-v1\"") {
                return MockReply::not_modified();
            }
            MockReply::ok(pc_body.clone()).with_header("ETag", "\"IT.NET.BNDW.PC-v1\"")
        }
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 24).await;
    let client = reqwest::Client::new();
    run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .unwrap();

    let bndw_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_country_bandwidth
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' AND indicator = 'IT.NET.BNDW'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let pc_before: (DateTime<Utc>, f64) = sqlx::query_as(
        "SELECT max(fetched_at), max(value::float8) FROM network_country_bandwidth
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' AND indicator = 'IT.NET.BNDW.PC'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE fetch_budget
         SET next_allowed_at = now() - interval '1 second',
             last_request_at = now() - interval '1 hour'
         WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .execute(&pool)
    .await
    .unwrap();

    *mode.lock().unwrap() = 1;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let stats = run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(stats.changed, 2, "only changed indicator rows are upserted");
    assert_eq!(stats.seen, 4);

    let bndw_after: (f64, DateTime<Utc>) = sqlx::query_as(
        "SELECT value::float8, fetched_at FROM network_country_bandwidth
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' AND country_code = 'PL'
           AND year = 2023 AND indicator = 'IT.NET.BNDW'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(bndw_after.0, 99.5);
    assert!(bndw_after.1 > bndw_before);

    let pc_after: Vec<(DateTime<Utc>, f64, bool)> = sqlx::query_as(
        "SELECT fetched_at, value::float8, active FROM network_country_bandwidth
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' AND indicator = 'IT.NET.BNDW.PC'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(pc_after.len(), 2);
    assert!(pc_after.iter().all(|row| row.0 == pc_before.0));
    assert!(pc_after.iter().all(|row| row.1 <= pc_before.1 && row.2));

    let cache: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT request_key, status, etag FROM fetch_cache
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cache[0].1, "OK");
    assert_eq!(cache[0].2.as_deref(), Some("\"IT.NET.BNDW-v2\""));
    assert_eq!(cache[1].1, "NOT_MODIFIED");
    assert_eq!(cache[1].2.as_deref(), Some("\"IT.NET.BNDW.PC-v1\""));

    let runs: Vec<(Option<String>, Value)> = sqlx::query_as(
        "SELECT file_sha256::text, record_counts FROM network_import_runs
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(
        runs[1].0.as_deref(),
        Some(sha256_hex(bndw_v2.as_ref()).as_str())
    );
    assert_eq!(runs[1].1, json!({"IT.NET.BNDW": 2, "IT.NET.BNDW.PC": 2}));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_failure_on_second_indicator_records_only_failing_key_and_no_writes(pool: PgPool) {
    let mock = MockHttp::start(|request| {
        if indicator_from_request(request) == "IT.NET.BNDW" {
            MockReply::ok(fixture("IT.NET.BNDW.json"))
        } else {
            MockReply::status("500 Internal Server Error")
        }
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 24).await;
    let client = reqwest::Client::new();
    let error = run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .expect_err("second indicator 500 aborts the run");
    assert!(error.to_string().contains("500"), "{error}");
    assert!(
        !error.to_string().contains("127.0.0.1") && !error.to_string().contains("http://"),
        "transport/HTTP errors are URL-free: {error}"
    );
    assert_eq!(
        mock.requests().len(),
        4,
        "BNDW 200 once plus PC three attempts"
    );
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT request_key, status FROM fetch_cache
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows.len(),
        1,
        "successful sibling cache write is not committed"
    );
    assert_eq!(rows[0].0, "worldbank:indicator:IT.NET.BNDW.PC");
    assert_eq!(rows[0].1, "ERROR");
    let last_error: Option<String> = sqlx::query_scalar(
        "SELECT last_error FROM source_freshness WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        last_error
            .as_deref()
            .is_some_and(|message| !message.contains("127.0.0.1") && !message.contains("http")),
        "recorded error is URL-free: {last_error:?}"
    );
    let next: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_cache
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' AND request_key = 'worldbank:indicator:IT.NET.BNDW.PC'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(next.is_some());
    assert_eq!(count(&pool, "network_country_bandwidth").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);
    let fresh_success: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(fresh_success, None);
    let used: i64 = sqlx::query_scalar(
        "SELECT used_today FROM fetch_budget WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        used, 1,
        "one reservation covers both indicators and all retries"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_304_without_prior_data_records_error(pool: PgPool) {
    let mock = MockHttp::start(|_| MockReply::not_modified()).await;
    configure_source(&pool, Some(&mock.base_url), 3600, 24).await;
    let client = reqwest::Client::new();
    let error = run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .expect_err("304 on a fresh database cannot restore data");
    assert!(error.to_string().contains("304"), "{error}");
    assert_eq!(mock.requests().len(), 1);
    let row: (String, String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT request_key, status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.0, "worldbank:indicator:IT.NET.BNDW");
    assert_eq!(row.1, "ERROR");
    assert!(row.2.is_some());
    assert_eq!(count(&pool, "network_country_bandwidth").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_retries_503_and_honors_429_retry_after(pool: PgPool) {
    let attempts = Arc::new(Mutex::new(HashMap::<String, u32>::new()));
    let mock = MockHttp::start({
        let attempts = attempts.clone();
        move |request| {
            let indicator = indicator_from_request(request);
            let mut attempts = attempts.lock().unwrap();
            let count = attempts.entry(indicator.clone()).or_insert(0);
            *count += 1;
            if *count < 3 {
                return MockReply::status("503 Service Unavailable");
            }
            let body = if indicator == "IT.NET.BNDW" {
                fixture("IT.NET.BNDW.json")
            } else {
                fixture("IT.NET.BNDW.PC.json")
            };
            MockReply::ok(body).with_header("ETag", &format!("\"{indicator}-v1\""))
        }
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 24).await;
    let client = reqwest::Client::new();
    let stats = run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert!(stats.seen > 0);
    assert_eq!(
        mock.requests().len(),
        6,
        "both indicators spend three RequestCap slots each"
    );
    let used: i64 = sqlx::query_scalar(
        "SELECT used_today FROM fetch_budget WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(used, 1, "retries do not consume additional budget");
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM fetch_cache
             WHERE source_key = 'WORLD_BANK_BANDWIDTH' AND status = 'OK'"
        )
        .fetch_one(&pool)
        .await
        .unwrap(),
        2
    );

    sqlx::query("DELETE FROM fetch_cache WHERE source_key = 'WORLD_BANK_BANDWIDTH'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM fetch_budget WHERE source_key = 'WORLD_BANK_BANDWIDTH'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM network_import_runs WHERE source_key = 'WORLD_BANK_BANDWIDTH'")
        .execute(&pool)
        .await
        .unwrap();
    let rate_limited = MockHttp::start(|_| {
        MockReply::status("429 Too Many Requests").with_header("Retry-After", "120")
    })
    .await;
    let error = run_worldbank_bandwidth(&pool, &client, &rate_limited.base_url)
        .await
        .expect_err("429 aborts the run");
    assert!(error.to_string().contains("429"), "{error}");
    assert_eq!(rate_limited.requests().len(), 1, "long Retry-After aborts");
    let cache: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'WORLD_BANK_BANDWIDTH'
           AND request_key = 'worldbank:indicator:IT.NET.BNDW'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "RATE_LIMITED");
    assert!(cache.1.is_some());
    let budget_next: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_budget WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        budget_next.is_some(),
        "429 Retry-After moves the budget gate"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_200_unchanged_body_records_not_modified_and_skips_rewrite_and_audit(pool: PgPool) {
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        move |request| {
            let indicator = indicator_from_request(request);
            let body = match indicator.as_str() {
                "IT.NET.BNDW" => fixture("IT.NET.BNDW.json"),
                "IT.NET.BNDW.PC" => fixture("IT.NET.BNDW.PC.json"),
                other => panic!("unexpected indicator {other}"),
            };
            let etag = if *mode.lock().unwrap() == 0 {
                format!("\"{indicator}-v1\"")
            } else {
                format!("\"{indicator}-v2\"")
            };
            MockReply::ok(body)
                .with_header("ETag", &etag)
                .with_header("Last-Modified", "Thu, 18 Dec 2026 00:00:00 GMT")
        }
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 24).await;
    let client = reqwest::Client::new();
    run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO network_country_bandwidth
             (source_key, country_code, year, indicator, value, unit, fetched_at, active)
         VALUES ('WORLD_BANK_BANDWIDTH', 'PL', 2021, 'IT.NET.BNDW', 10.0, 'Mbps',
                 now() - interval '1 day', true)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let domain_before: DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM network_country_bandwidth")
            .fetch_one(&pool)
            .await
            .unwrap();
    let fresh_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let runs_before = count(&pool, "network_import_runs").await;
    assert_eq!(runs_before, 1);

    *mode.lock().unwrap() = 1;
    sqlx::query(
        "UPDATE fetch_budget
         SET next_allowed_at = now() - interval '1 second',
             last_request_at = now() - interval '1 hour'
         WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .execute(&pool)
    .await
    .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let stats = run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(stats, RunStats::default());
    let requests = mock.requests();
    assert_eq!(requests.len(), 4);
    for request in &requests[2..] {
        let expected = format!("\"{}-v1\"", indicator_from_request(request));
        assert_eq!(
            request_header(request, "If-None-Match").as_deref(),
            Some(expected.as_str())
        );
    }
    let cache: Vec<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT request_key, status, etag, content_sha256
         FROM fetch_cache WHERE source_key = 'WORLD_BANK_BANDWIDTH'
         ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cache.len(), 2);
    assert!(cache.iter().all(|row| row.1 == "NOT_MODIFIED"));
    assert_eq!(cache[0].2.as_deref(), Some("\"IT.NET.BNDW-v1\""));
    assert_eq!(cache[1].2.as_deref(), Some("\"IT.NET.BNDW.PC-v1\""));
    assert!(
        cache
            .iter()
            .all(|row| row.3.as_deref().map(str::len) == Some(64))
    );
    let domain_after: DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM network_country_bandwidth")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        domain_after, domain_before,
        "identical 200 bodies skip parse/upsert"
    );
    assert_eq!(
        count(&pool, "network_import_runs").await,
        runs_before,
        "identical 200 bodies write no audit run"
    );
    let stale_active: bool = sqlx::query_scalar(
        "SELECT active FROM network_country_bandwidth
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' AND year = 2021",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(stale_active, "unchanged run never soft-deletes rows");
    let fresh_after: DateTime<Utc> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(fresh_after > fresh_before);
    let used: i64 = sqlx::query_scalar(
        "SELECT used_today FROM fetch_budget WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(used, 2, "one reservation per run");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_mixed_unchanged_200_and_changed_indicator_preserves_unchanged(pool: PgPool) {
    let (bndw_v1, pc_body) = fixture_bodies();
    let mut value: Value = serde_json::from_slice(&bndw_v1).unwrap();
    value[1][0]["value"] = json!(88.5);
    let bndw_v2 = Arc::new(serde_json::to_vec(&value).unwrap());
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        let bndw_v1 = bndw_v1.clone();
        let pc_body = pc_body.clone();
        let bndw_v2 = bndw_v2.clone();
        move |request| {
            let indicator = indicator_from_request(request);
            let current = *mode.lock().unwrap();
            if indicator == "IT.NET.BNDW" && current >= 1 {
                return MockReply::ok(bndw_v2.as_ref().clone())
                    .with_header("ETag", "\"IT.NET.BNDW-v2\"");
            }
            let body = if indicator == "IT.NET.BNDW" {
                bndw_v1.clone()
            } else {
                pc_body.clone()
            };
            MockReply::ok(body).with_header("ETag", &format!("\"{indicator}-v1\""))
        }
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 24).await;
    let client = reqwest::Client::new();
    run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    let pc_before: (DateTime<Utc>, f64) = sqlx::query_as(
        "SELECT max(fetched_at), max(value::float8) FROM network_country_bandwidth
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' AND indicator = 'IT.NET.BNDW.PC'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE fetch_budget
         SET next_allowed_at = now() - interval '1 second',
             last_request_at = now() - interval '1 hour'
         WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .execute(&pool)
    .await
    .unwrap();
    *mode.lock().unwrap() = 1;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let stats = run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    assert_eq!(stats.changed, 2);
    assert_eq!(stats.seen, 4);
    let pc_after: Vec<(DateTime<Utc>, f64, bool)> = sqlx::query_as(
        "SELECT fetched_at, value::float8, active FROM network_country_bandwidth
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' AND indicator = 'IT.NET.BNDW.PC'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(pc_after.len(), 2);
    assert!(pc_after.iter().all(|row| row.0 == pc_before.0));
    assert!(pc_after.iter().all(|row| row.1 <= pc_before.1 && row.2));
    let cache: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT request_key, status, etag FROM fetch_cache
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cache[0].1, "OK");
    assert_eq!(cache[0].2.as_deref(), Some("\"IT.NET.BNDW-v2\""));
    assert_eq!(cache[1].1, "NOT_MODIFIED");
    assert_eq!(cache[1].2.as_deref(), Some("\"IT.NET.BNDW.PC-v1\""));
    let runs: Vec<(Option<String>, Value)> = sqlx::query_as(
        "SELECT file_sha256::text, record_counts FROM network_import_runs
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(
        runs[1].0.as_deref(),
        Some(sha256_hex(bndw_v2.as_ref()).as_str())
    );
    assert_eq!(runs[1].1, json!({"IT.NET.BNDW": 2, "IT.NET.BNDW.PC": 2}));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_recorded_backoff_prevents_http_and_preserves_rows(pool: PgPool) {
    let mock = MockHttp::start(|request| {
        let indicator = indicator_from_request(request);
        let body = if indicator == "IT.NET.BNDW" {
            fixture("IT.NET.BNDW.json")
        } else {
            fixture("IT.NET.BNDW.PC.json")
        };
        MockReply::ok(body).with_header("ETag", &format!("\"{indicator}-v1\""))
    })
    .await;
    configure_source(&pool, Some(&mock.base_url), 3600, 24).await;
    let client = reqwest::Client::new();
    run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .unwrap();
    let domain_before: DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM network_country_bandwidth")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count(&pool, "network_import_runs").await, 1);
    sqlx::query(
        "UPDATE fetch_cache
         SET status = 'ERROR', next_allowed_at = now() + interval '5 minutes'
         WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE fetch_budget
         SET next_allowed_at = now() - interval '1 second',
             last_request_at = now() - interval '1 hour'
         WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .expect_err("active backoff fails closed");
    assert!(error.to_string().contains("cache backoff"), "{error}");
    assert_eq!(mock.requests().len(), 2, "backoff sends zero HTTP");
    let used: i64 = sqlx::query_scalar(
        "SELECT used_today FROM fetch_budget WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(used, 1, "backed-off run reserves no extra budget");

    sqlx::query(
        "UPDATE fetch_cache
         SET status = 'OK', next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'WORLD_BANK_BANDWIDTH'
           AND request_key = 'worldbank:indicator:IT.NET.BNDW'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = run_worldbank_bandwidth(&pool, &client, &mock.base_url)
        .await
        .expect_err("later indicator backoff fails the run");
    assert!(error.to_string().contains("cache backoff"), "{error}");
    assert_eq!(
        mock.requests().len(),
        3,
        "only the non-backed-off BNDW request is sent"
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT status FROM fetch_cache
             WHERE source_key = 'WORLD_BANK_BANDWIDTH'
               AND request_key = 'worldbank:indicator:IT.NET.BNDW'"
        )
        .fetch_one(&pool)
        .await
        .unwrap(),
        "OK",
        "deferred success is not persisted on sibling backoff"
    );
    assert_eq!(
        sqlx::query_scalar::<_, DateTime<Utc>>(
            "SELECT max(fetched_at) FROM network_country_bandwidth"
        )
        .fetch_one(&pool)
        .await
        .unwrap(),
        domain_before
    );
    assert_eq!(count(&pool, "network_import_runs").await, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn worker_request_cap_is_six_and_exhaustion_records_error(pool: PgPool) {
    assert_eq!(MAX_REQUESTS_PER_RUN, 6);
    let now = Utc::now();
    let key = "worldbank:indicator:IT.NET.BNDW";
    let cap = http_cache::RequestCap::new(MAX_REQUESTS_PER_RUN);
    for _ in 0..MAX_REQUESTS_PER_RUN {
        http_cache::acquire_request_slot(&cap, &pool, SOURCE, key, now)
            .await
            .unwrap();
    }
    let error = http_cache::acquire_request_slot(&cap, &pool, SOURCE, key, now)
        .await
        .expect_err("seventh request exceeds the per-run cap");
    assert!(http_cache::is_request_cap_exceeded(&error).is_some());
    let row: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' AND request_key = $1",
    )
    .bind(key)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.0, "ERROR");
    assert!(row.1.is_some());
    let last_error: Option<String> = sqlx::query_scalar(
        "SELECT last_error FROM source_freshness WHERE source_key = 'WORLD_BANK_BANDWIDTH'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        last_error
            .as_deref()
            .is_some_and(|message| message.contains("request cap")),
        "{last_error:?}"
    );
    assert_eq!(count(&pool, "network_country_bandwidth").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn offline_export_import_dry_run_write_gate_and_rollback(pool: PgPool) {
    let untouched_before = untouched_counts(&pool).await;
    let csv = fixture("offline_bandwidth.csv");
    let summary = import_worldbank_export(&pool, WorldBankExportFormat::Csv, &csv, true)
        .await
        .expect("dry run export");
    assert_eq!(summary.accepted, 4, "dry run counts unique in-scope rows");
    assert_eq!(summary.rejected, 0);
    assert_eq!(count(&pool, "network_country_bandwidth").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);

    let summary = import_worldbank_export(&pool, WorldBankExportFormat::Csv, &csv, false)
        .await
        .expect("csv export write");
    assert_eq!(summary.accepted, 4);
    assert_eq!(summary.rejected, 0);
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_country_bandwidth
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 4);
    let audit: (Option<String>, String, Value) = sqlx::query_as(
        "SELECT file_sha256::text, dataset_name, record_counts FROM network_import_runs
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit.0.as_deref(), Some(sha256_hex(&csv).as_str()));
    assert_eq!(audit.1, "worldbank-it-net-bndw");
    assert_eq!(audit.2, json!({"IT.NET.BNDW": 2, "IT.NET.BNDW.PC": 2}));

    let json_bytes = fixture("offline_bandwidth.json");
    let summary = import_worldbank_export(&pool, WorldBankExportFormat::Json, &json_bytes, false)
        .await
        .expect("json export write");
    assert_eq!(summary.accepted, 4);
    let audit_count = count(&pool, "network_import_runs").await;
    assert_eq!(audit_count, 2);
    let last_sha: Option<String> = sqlx::query_scalar(
        "SELECT file_sha256::text FROM network_import_runs
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(last_sha.as_deref(), Some(sha256_hex(&json_bytes).as_str()));

    let only_bndw = b"country_iso3,year,indicator,value\nPOL,2023,IT.NET.BNDW,12.5\n";
    let error = import_worldbank_export(&pool, WorldBankExportFormat::Csv, only_bndw, false)
        .await
        .expect_err("write requires both indicators");
    assert!(!error.to_string().is_empty());
    assert_eq!(count(&pool, "network_import_runs").await, audit_count);
    let active: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_country_bandwidth
         WHERE source_key = 'WORLD_BANK_BANDWIDTH' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        active, 4,
        "missing indicator rolls back without soft-delete"
    );

    for bad in [
        "country_iso3,year,indicator,value\nPOL,2023,IT.UNKNOWN,12.5\n",
        "country_iso3,year,indicator,value\nPOL,2023,IT.NET.BNDW,-0.5\n",
        "country_iso3,year,indicator,value\nPOL,1999,IT.NET.BNDW,3.0\n",
    ] {
        assert!(parse_worldbank_export_csv(bad.as_bytes()).is_err());
        assert!(
            import_worldbank_export(&pool, WorldBankExportFormat::Csv, bad.as_bytes(), false)
                .await
                .is_err()
        );
    }
    assert_eq!(count(&pool, "network_import_runs").await, audit_count);

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'WORLD_BANK_BANDWIDTH'")
        .execute(&pool)
        .await
        .unwrap();
    let error = import_worldbank_export(&pool, WorldBankExportFormat::Csv, &csv, false)
        .await
        .expect_err("disabled gate blocks offline write");
    assert_eq!(
        error.to_string(),
        "source gate blocked: WORLD_BANK_BANDWIDTH"
    );
    assert_eq!(count(&pool, "network_import_runs").await, audit_count);
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}
