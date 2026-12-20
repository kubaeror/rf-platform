//! Parser, validation, CLI, and database tests for the offline OONI aggregate import.
//!
//! Run ignored database/CLI tests with:
//! `set -a; . ./.env; set +a; cargo test -p worker-runtime --test network_ooni_import -- --ignored --test-threads=1`

use std::path::PathBuf;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use worker_runtime::network_ooni_import::{
    MIN_SAMPLE_COUNT, OoniImportFormat, OoniImportOptions, SOURCE, check_ooni_source_gate,
    import_ooni, parse_ooni_csv, parse_ooni_json,
};
use worker_runtime::network_sources::SourceGateState;

const CSV_HEADER: &str =
    "scope,entity_code,metric,period_start,period_end,value,unit,sample_count\n";

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ooni")
        .join(name)
}

fn fixture(name: &str) -> Vec<u8> {
    let path = fixture_path(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn csv_with_rows(rows: &[&str]) -> Vec<u8> {
    let mut text = CSV_HEADER.to_string();
    for row in rows {
        text.push_str(row);
        text.push('\n');
    }
    text.into_bytes()
}

fn options<'a>(
    source_key: &'a str,
    format: OoniImportFormat,
    dataset_name: &'a str,
    dataset_version: Option<&'a str>,
    dry_run: bool,
) -> OoniImportOptions<'a> {
    OoniImportOptions {
        source_key,
        format,
        dataset_name,
        dataset_version,
        dry_run,
    }
}

#[test]
fn parses_ooni_csv_and_json_fixtures_with_exact_contract_fields() {
    let csv = parse_ooni_csv(&fixture("metrics.csv")).expect("ooni csv");
    assert!(csv.1.is_empty(), "{:?}", csv.1);
    assert_eq!(csv.0.len(), 3);
    assert_eq!(MIN_SAMPLE_COUNT, 100);
    let pl = &csv.0[0];
    assert_eq!(pl.scope, "COUNTRY");
    assert_eq!(pl.entity_code, "PL");
    assert_eq!(pl.metric, "ANOMALY_INDEX");
    assert_eq!(pl.period_start.to_rfc3339(), "2026-12-01T00:00:00+00:00");
    assert_eq!(pl.period_end.to_rfc3339(), "2026-12-02T00:00:00+00:00");
    assert_eq!(pl.value, 12.5);
    assert_eq!(pl.unit, "percent");
    assert_eq!(pl.sample_count, 250);
    assert_eq!(csv.0[2].scope, "ASN");
    assert_eq!(csv.0[2].entity_code, "64500");

    let json = parse_ooni_json(&fixture("metrics.json")).expect("ooni json");
    assert!(json.1.is_empty(), "{:?}", json.1);
    assert_eq!(json.0, csv.0);

    let array = br#"[
      {"scope":"country","entity_code":"pl","metric":"anomaly_index",
       "period_start":"2026-12-01T00:00:00Z","period_end":"2026-12-02T00:00:00Z",
       "value":"7.5","unit":"percent","sample_count":"100"}
    ]"#;
    let parsed = parse_ooni_json(array).expect("array root");
    assert!(parsed.1.is_empty(), "{:?}", parsed.1);
    assert_eq!(parsed.0[0].scope, "COUNTRY");
    assert_eq!(parsed.0[0].entity_code, "PL");
    assert_eq!(parsed.0[0].metric, "ANOMALY_INDEX");
    assert_eq!(parsed.0[0].unit, "percent");
    assert_eq!(parsed.0[0].sample_count, 100);

    let date_only =
        csv_with_rows(&["COUNTRY,PL,ANOMALY_INDEX,2026-12-01,2026-12-02,5,percent,100"]);
    let parsed = parse_ooni_csv(&date_only).expect("date-only periods");
    assert_eq!(parsed.0.len(), 1);
    assert_eq!(
        parsed.0[0].period_start.to_rfc3339(),
        "2026-12-01T00:00:00+00:00"
    );
}

#[test]
fn rejects_forbidden_columns_and_unknown_fields_without_echoing_values() {
    for forbidden in [
        "probe_id",
        "measurement_id",
        "ip",
        "url",
        "test_url",
        "raw",
        "input",
        "probe_asn",
    ] {
        let header = format!(
            "scope,entity_code,metric,period_start,period_end,value,unit,sample_count,{forbidden}\n"
        );
        let row = format!(
            "COUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,100,SECRET-{forbidden}-VALUE\n"
        );
        let error = parse_ooni_csv(format!("{header}{row}").as_bytes())
            .expect_err("forbidden csv column must reject file");
        let message = error.to_string();
        assert!(
            message.contains("forbidden_field"),
            "{forbidden}: {message}"
        );
        assert!(
            !message.contains(&format!("SECRET-{forbidden}-VALUE")),
            "{message}"
        );

        let payload = json!({
            "rows": [{
                "scope":"COUNTRY","entity_code":"PL","metric":"ANOMALY_INDEX",
                "period_start":"2026-12-01T00:00:00Z","period_end":"2026-12-02T00:00:00Z",
                "value":5,"unit":"percent","sample_count":100,
                forbidden: format!("SECRET-JSON-{forbidden}")
            }]
        });
        let error = parse_ooni_json(&serde_json::to_vec(&payload).unwrap())
            .expect_err("forbidden json key must reject file");
        let message = error.to_string();
        assert!(
            message.contains("forbidden_field"),
            "{forbidden}: {message}"
        );
        assert!(
            !message.contains(&format!("SECRET-JSON-{forbidden}")),
            "{message}"
        );
    }

    let unexpected = b"scope,entity_code,metric,period_start,period_end,value,unit,sample_count,notes\nCOUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,100,SECRET-NOTE\n";
    let error = parse_ooni_csv(unexpected).expect_err("unexpected column rejected");
    assert!(error.to_string().contains("unexpected_column"), "{error}");
    assert!(!error.to_string().contains("SECRET-NOTE"));

    for header in [
        "scope,entity_code,metric,period_start,period_end,value,unit\n",
        "scope,entity_code,metric,period_start,period_end,value,unit,sample_count,value\n",
    ] {
        let error = parse_ooni_csv(
            format!("{header}COUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,100\n")
                .as_bytes(),
        )
        .expect_err("missing or duplicate header rejected");
        assert!(!error.to_string().is_empty());
    }
    assert!(parse_ooni_csv(b"").is_err());
    let error = parse_ooni_json(b"not json SECRET_JSON_RAW").expect_err("malformed json");
    assert!(!error.to_string().contains("SECRET_JSON_RAW"));
    assert!(parse_ooni_json(br#"{"rows":"bad"}"#).is_err());
}

#[test]
fn validates_ooni_row_ranges_sample_count_and_forbidden_identifiers() {
    let cases: Vec<(&str, &str)> = vec![
        (
            "COUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,99",
            "sample_count_below_min",
        ),
        (
            "COUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,not-int",
            "invalid_sample_count",
        ),
        (
            "COUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,100.1,percent,100",
            "invalid_value",
        ),
        (
            "COUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,-0.1,percent,100",
            "invalid_value",
        ),
        (
            "COUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,NaN,percent,100",
            "invalid_value",
        ),
        (
            "COUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,inf,percent,100",
            "invalid_value",
        ),
        (
            "COUNTRY,PL,ANOMALY_INDEX,2026-12-02T00:00:00Z,2026-12-02T00:00:00Z,5,percent,100",
            "invalid_period",
        ),
        (
            "COUNTRY,PL,ANOMALY_INDEX,2026-12-03T00:00:00Z,2026-12-02T00:00:00Z,5,percent,100",
            "invalid_period",
        ),
        (
            "CITY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,100",
            "invalid_scope",
        ),
        (
            "COUNTRY,US,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,100",
            "invalid_country_code",
        ),
        (
            "COUNTRY,ZZ,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,100",
            "invalid_country_code",
        ),
        (
            "ASN,0,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,100",
            "invalid_asn",
        ),
        (
            "ASN,4294967296,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,100",
            "invalid_asn",
        ),
        (
            "ASN,abc,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,100",
            "invalid_asn",
        ),
        (
            "COUNTRY,PL,QUALITY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,100",
            "invalid_metric",
        ),
        (
            "COUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,ratio,100",
            "invalid_unit",
        ),
        (
            "COUNTRY,PL,ANOMALY_INDEX,not-a-date,2026-12-02T00:00:00Z,5,percent,100",
            "invalid_period",
        ),
    ];
    for (row, code) in cases {
        let (rows, issues) = parse_ooni_csv(&csv_with_rows(&[row])).expect("parser row issues");
        assert!(rows.is_empty(), "{row}");
        assert!(
            issues.iter().any(|issue| issue.code == code),
            "{row}: expected {code}, got {issues:?}"
        );
        let text = serde_json::to_string(&issues).unwrap();
        assert!(
            !text.contains("not-int") && !text.contains("not-a-date"),
            "{text}"
        );
    }

    let valid = csv_with_rows(&[
        "COUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,0,percent,100",
        "ASN,1,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,100,percent,100",
        "ASN,4294967295,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,50,percent,101",
    ]);
    let (rows, issues) = parse_ooni_csv(&valid).expect("boundary rows");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(rows.len(), 3);
}

#[test]
fn ooni_cli_help_and_db_free_dry_run_parse_contract() {
    let binary = env!("CARGO_BIN_EXE_network-ooni-import");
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
    for expected in [
        "--source",
        "--format",
        "--file",
        "--dataset-name",
        "--dataset-version",
        "--dry-run",
    ] {
        assert!(help_text.contains(expected), "missing {expected} in help");
    }

    for (format, file) in [("csv", "metrics.csv"), ("json", "metrics.json")] {
        let output = std::process::Command::new(binary)
            .args([
                "--source",
                "OONI",
                "--format",
                format,
                "--file",
                fixture_path(file).to_str().unwrap(),
                "--dataset-name",
                "ooni-synthetic",
                "--dry-run",
            ])
            .env_remove("DATABASE_URL")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let summary: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(summary["accepted"], 3);
        assert_eq!(summary["rejected"], 0);
    }

    let dir = tempfile::tempdir().unwrap();
    let bad_path = dir.path().join("bad.csv");
    let bad_csv = b"scope,entity_code,metric,period_start,period_end,value,unit,sample_count\nCOUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,99\n";
    std::fs::write(&bad_path, bad_csv).unwrap();
    let bad = std::process::Command::new(binary)
        .args([
            "--source",
            "OONI",
            "--format",
            "csv",
            "--file",
            bad_path.to_str().unwrap(),
            "--dataset-name",
            "bad",
            "--dry-run",
        ])
        .env_remove("DATABASE_URL")
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(1));
    assert!(bad.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(stderr.contains("sample_count_below_min"), "{stderr}");

    let unsupported = std::process::Command::new(binary)
        .args([
            "--source",
            "PCH_IXP_DIRECTORY",
            "--format",
            "csv",
            "--file",
            fixture_path("metrics.csv").to_str().unwrap(),
            "--dataset-name",
            "unsupported",
            "--dry-run",
        ])
        .env_remove("DATABASE_URL")
        .output()
        .unwrap();
    assert_eq!(unsupported.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&unsupported.stderr).contains("unsupported OONI source"),
        "{}",
        String::from_utf8_lossy(&unsupported.stderr)
    );
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    let query = match table {
        "network_network_metrics" => "SELECT count(*) FROM network_network_metrics",
        "network_network_metrics_active" => {
            "SELECT count(*) FROM network_network_metrics WHERE active"
        }
        "network_import_runs" => "SELECT count(*) FROM network_import_runs",
        "network_sites" => "SELECT count(*) FROM network_sites",
        "stations" => "SELECT count(*) FROM stations",
        "network_routes" => "SELECT count(*) FROM network_routes",
        "network_outage_events" => "SELECT count(*) FROM network_outage_events",
        "network_ixps" => "SELECT count(*) FROM network_ixps",
        "network_ixp_traffic_samples" => "SELECT count(*) FROM network_ixp_traffic_samples",
        "network_cities" => "SELECT count(*) FROM network_cities",
        other => panic!("unexpected table in test helper: {other}"),
    };
    sqlx::query_scalar(query)
        .fetch_one(pool)
        .await
        .unwrap_or_else(|error| panic!("count {table}: {error}"))
}

async fn untouched_counts(pool: &PgPool) -> [i64; 6] {
    [
        count(pool, "network_sites").await,
        count(pool, "stations").await,
        count(pool, "network_routes").await,
        count(pool, "network_outage_events").await,
        count(pool, "network_ixps").await,
        count(pool, "network_ixp_traffic_samples").await,
    ]
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ooni_import_writes_upserts_soft_deletes_and_audits(pool: PgPool) {
    let untouched_before = untouched_counts(&pool).await;
    let csv = fixture("metrics.csv");
    let summary = import_ooni(
        &pool,
        options(
            SOURCE,
            OoniImportFormat::Csv,
            "ooni-synthetic",
            Some("2026-12"),
            false,
        ),
        &csv,
    )
    .await
    .expect("ooni csv import");
    assert_eq!(summary.accepted, 3);
    assert_eq!(summary.rejected, 0);
    assert_eq!(summary.skipped, 0);
    assert_eq!(summary.deactivated, 0);
    assert!(summary.errors.is_empty(), "{:?}", summary.errors);

    type Row = (String, String, String, String, f64, String, bool);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT scope, entity_code, metric, unit, value::float8, unit, active
         FROM network_network_metrics WHERE source_key = 'OONI'
         ORDER BY scope, entity_code",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].0, "ASN");
    assert_eq!(rows[0].1, "64500");
    assert_eq!(rows[0].2, "ANOMALY_INDEX");
    assert_eq!(rows[0].3, "percent");
    assert_eq!(rows[0].4, 33.0);
    assert_eq!(rows[0].5, "percent");
    assert!(rows[0].6);
    assert_eq!(rows[1].0, "COUNTRY");
    assert_eq!(rows[1].1, "DE");
    assert_eq!(rows[1].4, 4.25);
    assert_eq!(rows[2].1, "PL");
    assert_eq!(rows[2].4, 12.5);

    type AuditRow = (
        String,
        String,
        Option<String>,
        Option<String>,
        Value,
        String,
        Option<String>,
    );
    let audit: AuditRow = sqlx::query_as(
        "SELECT import_kind, dataset_name, dataset_version, file_sha256::text,
                record_counts, status, error
         FROM network_import_runs WHERE source_key = 'OONI'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit.0, "METRICS");
    assert_eq!(audit.1, "ooni-synthetic");
    assert_eq!(audit.2.as_deref(), Some("2026-12"));
    assert_eq!(audit.3.as_deref(), Some(sha256_hex(&csv).as_str()));
    assert_eq!(audit.4, json!({"accepted": 3, "rejected": 0, "skipped": 0}));
    assert_eq!(audit.5, "SUCCEEDED");
    assert_eq!(audit.6, None);
    assert_eq!(untouched_counts(&pool).await, untouched_before);

    for table in ["network_network_metrics", "network_import_runs"] {
        let columns: Vec<String> = sqlx::query_scalar(
            "SELECT column_name FROM information_schema.columns
             WHERE table_schema = 'public' AND table_name = $1",
        )
        .bind(table)
        .fetch_all(&pool)
        .await
        .unwrap();
        for column in columns {
            let lower = column.to_ascii_lowercase();
            for forbidden in [
                "raw",
                "email",
                "phone",
                "contact",
                "uuid",
                "probe",
                "measurement_id",
                "test_url",
            ] {
                assert!(
                    !lower.contains(forbidden),
                    "{table}.{column} exposes forbidden {forbidden}"
                );
            }
        }
    }

    let fetched_first: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT min(fetched_at) FROM network_network_metrics WHERE source_key = 'OONI'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let json = fixture("metrics.json");
    let summary = import_ooni(
        &pool,
        options(
            SOURCE,
            OoniImportFormat::Json,
            "ooni-synthetic-json",
            Some("2026-12b"),
            false,
        ),
        &json,
    )
    .await
    .expect("ooni idempotent json import");
    assert_eq!(summary.accepted, 3);
    assert_eq!(count(&pool, "network_network_metrics").await, 3);
    let fetched_second: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT min(fetched_at) FROM network_network_metrics WHERE source_key = 'OONI'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(fetched_second > fetched_first);
    assert_eq!(count(&pool, "network_import_runs").await, 2);
    let last_sha: Option<String> = sqlx::query_scalar(
        "SELECT file_sha256::text FROM network_import_runs
         WHERE source_key = 'OONI' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(last_sha.as_deref(), Some(sha256_hex(&json).as_str()));

    sqlx::query(
        "INSERT INTO network_network_metrics
             (source_key, scope, entity_code, metric, period_start, period_end,
              value, unit, fetched_at, active)
         VALUES
             ('OONI', 'COUNTRY', 'PL', 'ANOMALY_INDEX',
              '2025-01-01T00:00:00Z', '2025-01-02T00:00:00Z', 1.5, 'percent',
              now() - interval '1 day', true),
             ('CLOUDFLARE_RADAR', 'COUNTRY', 'PL', 'QUALITY_INDEX',
              '2026-12-01T00:00:00Z', '2026-12-02T00:00:00Z', 3.5, 'score',
              now() - interval '1 day', true)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let only_pl = csv_with_rows(&[
        "COUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,15.5,percent,250",
    ]);
    let summary = import_ooni(
        &pool,
        options(
            SOURCE,
            OoniImportFormat::Csv,
            "ooni-synthetic-short",
            None,
            false,
        ),
        &only_pl,
    )
    .await
    .expect("ooni soft delete import");
    assert_eq!(summary.accepted, 1);
    assert_eq!(summary.deactivated, 3);
    let active_rows: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT scope, entity_code, active FROM network_network_metrics
         WHERE source_key = 'OONI' ORDER BY scope, entity_code, period_start",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(active_rows.len(), 4);
    assert!(active_rows.iter().filter(|row| row.2).count() == 1);
    assert!(
        active_rows
            .iter()
            .any(|row| row.0 == "COUNTRY" && row.1 == "PL" && row.2)
    );
    let other_active: bool = sqlx::query_scalar(
        "SELECT active FROM network_network_metrics
         WHERE source_key = 'CLOUDFLARE_RADAR' AND metric = 'QUALITY_INDEX'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(other_active, "other source rows are never soft-deleted");
    let latest_counts: Value = sqlx::query_scalar(
        "SELECT record_counts FROM network_import_runs
         WHERE source_key = 'OONI' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        latest_counts,
        json!({"accepted": 1, "rejected": 0, "skipped": 0})
    );
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ooni_import_dry_run_gate_scope_validation_and_forbidden_fields(pool: PgPool) {
    let untouched_before = untouched_counts(&pool).await;
    let csv = fixture("metrics.csv");

    let dry = import_ooni(
        &pool,
        options(SOURCE, OoniImportFormat::Csv, "ooni-dry", None, true),
        &csv,
    )
    .await
    .expect("dry run");
    assert_eq!(dry.accepted, 3);
    assert_eq!(count(&pool, "network_network_metrics").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);

    assert_eq!(
        check_ooni_source_gate(&pool, SOURCE).await.unwrap(),
        SourceGateState::Approved
    );
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'OONI'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        check_ooni_source_gate(&pool, SOURCE).await.unwrap(),
        SourceGateState::Disabled
    );
    let dry_disabled = import_ooni(
        &pool,
        options(
            SOURCE,
            OoniImportFormat::Csv,
            "ooni-disabled-dry",
            None,
            true,
        ),
        &csv,
    )
    .await
    .expect("dry run allowed for disabled existing source");
    assert_eq!(dry_disabled.accepted, 3);
    let error = import_ooni(
        &pool,
        options(SOURCE, OoniImportFormat::Csv, "ooni-disabled", None, false),
        &csv,
    )
    .await
    .expect_err("disabled write blocked");
    assert_eq!(error.to_string(), "source gate blocked: OONI");

    sqlx::query(
        "UPDATE source_catalog SET enabled = true, license_status = 'pending' WHERE key = 'OONI'",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        check_ooni_source_gate(&pool, SOURCE).await.unwrap(),
        SourceGateState::Pending
    );
    let error = import_ooni(
        &pool,
        options(SOURCE, OoniImportFormat::Csv, "ooni-pending", None, false),
        &csv,
    )
    .await
    .expect_err("pending write blocked");
    assert_eq!(error.to_string(), "source gate blocked: OONI");
    assert_eq!(count(&pool, "network_import_runs").await, 0);

    sqlx::query(
        "UPDATE source_catalog SET license_status = 'approved', enabled = true WHERE key = 'OONI'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = import_ooni(
        &pool,
        options(
            "TEST_OONI",
            OoniImportFormat::Csv,
            "bad-source",
            None,
            false,
        ),
        &csv,
    )
    .await
    .expect_err("unsupported source");
    assert!(error.to_string().contains("unsupported OONI source"));
    let error = import_ooni(
        &pool,
        options(SOURCE, OoniImportFormat::Csv, "   ", None, false),
        &csv,
    )
    .await
    .expect_err("empty dataset name");
    assert!(error.to_string().contains("dataset_name"));
    let error = import_ooni(
        &pool,
        options(SOURCE, OoniImportFormat::Csv, "missing", None, false),
        b"scope,entity_code,metric,period_start,period_end,value,unit,sample_count\n",
    )
    .await
    .expect_err("empty file");
    assert!(!error.to_string().is_empty());

    let forbidden = b"scope,entity_code,metric,period_start,period_end,value,unit,sample_count,probe_id\nCOUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,100,SECRET-PROBE\n";
    let error = import_ooni(
        &pool,
        options(SOURCE, OoniImportFormat::Csv, "forbidden", None, false),
        forbidden,
    )
    .await
    .expect_err("forbidden field rejects import");
    assert!(error.to_string().contains("forbidden_field"), "{error}");
    assert!(!error.to_string().contains("SECRET-PROBE"));

    let low_samples = csv_with_rows(&[
        "COUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,99",
    ]);
    let error = import_ooni(
        &pool,
        options(SOURCE, OoniImportFormat::Csv, "low-samples", None, false),
        &low_samples,
    )
    .await
    .expect_err("sample_count below minimum");
    assert!(error.to_string().contains("sample_count_below_min"));

    let out_of_range = csv_with_rows(&[
        "COUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,101,percent,100",
    ]);
    let error = import_ooni(
        &pool,
        options(SOURCE, OoniImportFormat::Csv, "out-of-range", None, false),
        &out_of_range,
    )
    .await
    .expect_err("value out of range");
    assert!(error.to_string().contains("invalid_value"));

    sqlx::query("UPDATE geo_countries SET in_scope = false WHERE code = 'PL'")
        .execute(&pool)
        .await
        .unwrap();
    let error = import_ooni(
        &pool,
        options(SOURCE, OoniImportFormat::Csv, "scope", None, false),
        &csv,
    )
    .await
    .expect_err("out-of-scope country rejected");
    assert!(error.to_string().contains("invalid_country_code"));
    sqlx::query("UPDATE geo_countries SET in_scope = true WHERE code = 'PL'")
        .execute(&pool)
        .await
        .unwrap();

    let duplicate = csv_with_rows(&[
        "COUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,100",
        "COUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,100",
        "ASN,64500,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,100",
    ]);
    let summary = import_ooni(
        &pool,
        options(SOURCE, OoniImportFormat::Csv, "dupes", None, false),
        &duplicate,
    )
    .await
    .expect("duplicate rows skipped");
    assert_eq!(summary.accepted, 2);
    assert_eq!(summary.skipped, 1);
    assert_eq!(count(&pool, "network_network_metrics").await, 2);
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

async fn test_database_url(pool: &PgPool) -> String {
    let database: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(pool)
        .await
        .unwrap();
    let base = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    let prefix = base
        .rsplit_once('/')
        .map(|(prefix, _)| prefix)
        .expect("DATABASE_URL must contain a database path");
    format!("{prefix}/{database}")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ooni_cli_validation_gate_write_and_no_raw_leak(pool: PgPool) {
    let database_url = test_database_url(&pool).await;
    let binary = env!("CARGO_BIN_EXE_network-ooni-import");
    let csv_path = fixture_path("metrics.csv");
    let json_path = fixture_path("metrics.json");

    let dry = std::process::Command::new(binary)
        .args([
            "--source",
            "OONI",
            "--format",
            "csv",
            "--file",
            csv_path.to_str().unwrap(),
            "--dataset-name",
            "cli-dry",
            "--dry-run",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert!(
        dry.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let summary: Value = serde_json::from_slice(&dry.stdout).unwrap();
    assert_eq!(summary["accepted"], 3);
    assert_eq!(count(&pool, "network_network_metrics").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);

    let write = std::process::Command::new(binary)
        .args([
            "--source",
            "OONI",
            "--format",
            "json",
            "--file",
            json_path.to_str().unwrap(),
            "--dataset-name",
            "cli-write",
            "--dataset-version",
            "2026-12",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert!(
        write.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&write.stderr)
    );
    let summary: Value = serde_json::from_slice(&write.stdout).unwrap();
    assert_eq!(summary["accepted"], 3);
    assert_eq!(count(&pool, "network_network_metrics_active").await, 3);
    assert_eq!(count(&pool, "network_import_runs").await, 1);

    let dir = tempfile::tempdir().unwrap();
    let invalid_path = dir.path().join("invalid.csv");
    std::fs::write(
        &invalid_path,
        csv_with_rows(&[
            "COUNTRY,PL,ANOMALY_INDEX,2026-12-01T00:00:00Z,2026-12-02T00:00:00Z,5,percent,99",
        ]),
    )
    .unwrap();
    let invalid = std::process::Command::new(binary)
        .args([
            "--source",
            "OONI",
            "--format",
            "csv",
            "--file",
            invalid_path.to_str().unwrap(),
            "--dataset-name",
            "cli-invalid",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert_eq!(invalid.status.code(), Some(1));
    assert!(invalid.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&invalid.stderr);
    assert!(stderr.contains("sample_count_below_min"), "{stderr}");
    assert_eq!(count(&pool, "network_import_runs").await, 1);

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'OONI'")
        .execute(&pool)
        .await
        .unwrap();
    let blocked = std::process::Command::new(binary)
        .args([
            "--source",
            "OONI",
            "--format",
            "csv",
            "--file",
            csv_path.to_str().unwrap(),
            "--dataset-name",
            "cli-blocked",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert_eq!(blocked.status.code(), Some(1));
    assert!(blocked.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&blocked.stderr);
    assert!(stderr.contains("source gate blocked: OONI"), "{stderr}");
    assert_eq!(count(&pool, "network_import_runs").await, 1);
    assert_eq!(count(&pool, "network_network_metrics_active").await, 3);
}
