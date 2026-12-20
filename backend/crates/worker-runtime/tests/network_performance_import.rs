//! Parser, validation, CLI, and database tests for network performance import.
//!
//! Run ignored database/CLI tests with:
//! `set -a; . ./.env; set +a; cargo test -p worker-runtime --test network_performance_import -- --ignored --test-threads=1`

use std::path::PathBuf;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use worker_runtime::network_perf::{
    MIN_SAMPLE_COUNT, PerfImportFormat, PerfImportOptions, check_perf_source_gate,
    import_performance, parse_perf_csv, parse_perf_json,
};
use worker_runtime::network_routes_import::SourceGateState;

const CSV_HEADER: &str = "country_code,city_ref,city_name,operator_asn,operator_name,network_kind,period_start,period_end,sample_count,median_download_mbps,median_upload_mbps,median_latency_ms\n";

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/performance")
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

#[test]
fn parses_performance_csv_and_json_fixtures_without_sensitive_fields() {
    let mlab = parse_perf_csv(&fixture("mlab_samples.csv")).expect("mlab csv");
    assert!(mlab.1.is_empty(), "{:?}", mlab.1);
    assert_eq!(mlab.0.len(), 3);
    assert_eq!(MIN_SAMPLE_COUNT, 100);
    let first = &mlab.0[0];
    assert_eq!(first.country_code, "PL");
    assert_eq!(first.city_ref.as_deref(), Some("geonames:756135"));
    assert_eq!(first.city_name.as_deref(), Some("Warszawa"));
    assert_eq!(first.operator_asn, Some(64500));
    assert_eq!(
        first.operator_name.as_deref(),
        Some("Synthetic M-Lab Operator")
    );
    assert_eq!(first.network_kind, "ALL");
    assert_eq!(
        first.period_start,
        chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap()
    );
    assert_eq!(
        first.period_end,
        chrono::NaiveDate::from_ymd_opt(2026, 1, 31).unwrap()
    );
    assert_eq!(first.sample_count, 250);
    assert_eq!(first.median_download_mbps, Some(150.5));
    assert_eq!(first.median_upload_mbps, Some(50.25));
    assert_eq!(first.median_latency_ms, Some(18.5));
    assert_eq!(mlab.0[1].operator_name, None);
    assert_eq!(mlab.0[2].city_ref, None);
    assert_eq!(mlab.0[2].city_name, None);
    assert_eq!(mlab.0[2].operator_asn, None);

    let fixed = parse_perf_csv(&fixture("ookla_fixed.csv")).expect("ookla fixed csv");
    assert!(fixed.1.is_empty(), "{:?}", fixed.1);
    assert_eq!(fixed.0.len(), 2);
    assert_eq!(fixed.0[0].network_kind, "FIXED");
    assert_eq!(fixed.0[1].operator_asn, None);

    let mobile = parse_perf_json(&fixture("ookla_mobile.json")).expect("ookla mobile json");
    assert!(mobile.1.is_empty(), "{:?}", mobile.1);
    assert_eq!(mobile.0.len(), 2);
    assert_eq!(mobile.0[0].network_kind, "MOBILE");
    assert_eq!(mobile.0[0].operator_asn, Some(64500));
    assert_eq!(mobile.0[0].median_download_mbps, Some(45.0));
    assert_eq!(
        mobile.0[1].operator_name.as_deref(),
        Some("Synthetic Mobile Beta")
    );
    assert_eq!(mobile.0[1].median_download_mbps, None);
    assert_eq!(mobile.0[1].median_upload_mbps, Some(30.0));
    let debug = format!("{mobile:?}");
    assert!(!debug.contains("IGNORED_RAW_PAYLOAD"));
    assert!(!debug.contains("ignored@example.invalid"));

    let array_json = br#"[
      {"country_code":"pl","city_ref":null,"city_name":"","operator_asn":null,
       "operator_name":"Synthetic","network_kind":"fixed","period_start":"2026-01-01",
       "period_end":"2026-01-31","sample_count":100,"median_download_mbps":10.0,
       "median_upload_mbps":null,"median_latency_ms":null,"unknown":"ignored"}
    ]"#;
    let parsed = parse_perf_json(array_json).expect("array root");
    assert!(parsed.1.is_empty(), "{:?}", parsed.1);
    assert_eq!(parsed.0[0].country_code, "PL");
    assert_eq!(parsed.0[0].network_kind, "FIXED");
    assert_eq!(parsed.0[0].city_ref, None);
    assert_eq!(parsed.0[0].city_name, None);
}

#[test]
fn validates_performance_rows_and_rejects_extra_csv_columns() {
    for header in [
        "country_code,city_ref,city_name,operator_asn,operator_name,network_kind,period_start,period_end,sample_count,median_download_mbps,median_upload_mbps,median_latency_ms,email\n",
        "country_code,city_ref,city_name,operator_asn,operator_name,network_kind,period_start,period_end,sample_count,median_download_mbps,median_upload_mbps\n",
    ] {
        let csv = format!("{header}PL,,,,Operator,ALL,2026-01-01,2026-01-31,100,10,20,30\n");
        assert!(parse_perf_csv(csv.as_bytes()).is_err(), "header: {header}");
    }

    let valid = "PL,,,,Synthetic Operator,ALL,2026-01-01,2026-01-31,100,10.0,20.0,30.0";
    let (rows, issues) = parse_perf_csv(&csv_with_rows(&[valid])).unwrap();
    assert_eq!(rows.len(), 1);
    assert!(issues.is_empty(), "{issues:?}");

    let cases: Vec<(&str, &str)> = vec![
        (
            "PL,,,,Operator,ALL,2026-01-01,2026-01-31,99,10,20,30",
            "sample_count_below_min",
        ),
        (
            "US,,,,Operator,ALL,2026-01-01,2026-01-31,100,10,20,30",
            "invalid_country_code",
        ),
        (
            "PL,,,,Operator,SATELLITE,2026-01-01,2026-01-31,100,10,20,30",
            "invalid_network_kind",
        ),
        (
            "PL,,,,Operator,ALL,2026-13-01,2026-01-31,100,10,20,30",
            "invalid_date",
        ),
        (
            "PL,,,,Operator,ALL,2026-02-01,2026-01-31,100,10,20,30",
            "invalid_period",
        ),
        (
            "PL,,,,Operator,ALL,1999-01-01,1999-01-31,100,10,20,30",
            "invalid_period",
        ),
        (
            "PL,,,,Operator,ALL,2026-01-01,2026-01-31,100,-1,20,30",
            "invalid_metric",
        ),
        (
            "PL,,,,Operator,ALL,2026-01-01,2026-01-31,100,NaN,20,30",
            "invalid_metric",
        ),
        (
            "PL,,,,Operator,ALL,2026-01-01,2026-01-31,100,,,",
            "missing_metrics",
        ),
        (
            "PL,,,,secret@example.invalid,ALL,2026-01-01,2026-01-31,100,10,20,30",
            "invalid_operator_name",
        ),
        (
            "PL,,,,Operator,ALL,2026-01-01,2026-01-31,100,10,20,inf",
            "invalid_metric",
        ),
        (
            "PL,,,,Operator,ALL,2026-01-01,2026-01-31,100,10,20,30,extra",
            "invalid_csv_row",
        ),
    ];
    for (row, code) in cases {
        let (rows, issues) = parse_perf_csv(&csv_with_rows(&[row])).unwrap();
        assert!(rows.is_empty(), "{row}");
        assert!(
            issues.iter().any(|issue| issue.code == code),
            "{row}: expected {code}, got {issues:?}"
        );
        let text = serde_json::to_string(&issues).unwrap();
        assert!(
            !text.contains("secret@example.invalid") && !text.contains("SATELLITE"),
            "{text}"
        );
    }

    let control_name = "PL,,,,bad\tname,ALL,2026-01-01,2026-01-31,100,10,20,30";
    let (rows, issues) = parse_perf_csv(&csv_with_rows(&[control_name])).unwrap();
    assert!(rows.is_empty());
    assert_eq!(issues[0].code, "invalid_operator_name");

    let long_name = "N".repeat(201);
    let long_row = format!("PL,,,,{long_name},ALL,2026-01-01,2026-01-31,100,10,20,30");
    let (rows, issues) = parse_perf_csv(&csv_with_rows(&[&long_row])).unwrap();
    assert!(rows.is_empty());
    assert_eq!(issues[0].code, "invalid_operator_name");

    let almost = "N".repeat(196);
    let almost_row = format!("PL,,,,{almost},ALL,2026-01-01,2026-01-31,100,10,20,30");
    let (rows, issues) = parse_perf_csv(&csv_with_rows(&[&almost_row])).unwrap();
    assert!(rows.is_empty(), "name: prefix pushes operator_key past 200");
    assert_eq!(issues[0].code, "operator_key_too_long");

    let bad_json = json!({
        "rows": [
            {"country_code":"ZZ","operator_name":"Synthetic","network_kind":"ALL",
             "period_start":"2026-01-01","period_end":"2026-01-31","sample_count":100,
             "median_download_mbps":10.0},
            {"country_code":"PL","operator_name":"ok","network_kind":"ALL",
             "period_start":"2026-01-01","period_end":"2026-01-31","sample_count":99,
             "median_download_mbps":10.0},
            {"country_code":"PL","operator_name":"ok","network_kind":"ALL",
             "period_start":"2026-01-01","period_end":"2026-01-31","sample_count":100,
             "median_download_mbps":10.0,"raw":"JSON_RAW_SECRET","email":"x@example.invalid"}
        ]
    });
    let (rows, issues) = parse_perf_json(&serde_json::to_vec(&bad_json).unwrap()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(issues.len(), 2);
    let codes: Vec<&str> = issues.iter().map(|issue| issue.code.as_str()).collect();
    assert!(codes.contains(&"invalid_country_code"), "{codes:?}");
    assert!(codes.contains(&"sample_count_below_min"), "{codes:?}");
    let text = serde_json::to_string(&issues).unwrap();
    assert!(!text.contains("JSON_RAW_SECRET"));
    assert!(!text.contains("x@example.invalid"));
    assert!(parse_perf_json(b"not json").is_err());
    assert!(parse_perf_json(br#"{"rows":"bad"}"#).is_err());
}

#[test]
fn performance_cli_help_and_unsupported_source_error_without_database() {
    let binary = env!("CARGO_BIN_EXE_network-performance-import");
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

    let output = std::process::Command::new(binary)
        .args([
            "--source",
            "OPEN_FIBRE_DATA",
            "--format",
            "csv",
            "--file",
            fixture_path("mlab_samples.csv").to_str().unwrap(),
            "--dataset-name",
            "unsupported",
            "--dry-run",
        ])
        .env_remove("DATABASE_URL")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("unsupported performance source"),
        "{stderr}"
    );
}

async fn insert_city(
    pool: &PgPool,
    country_code: &str,
    city_key: &str,
    name: &str,
    external_id: &str,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_cities
             (country_code, city_key, name, normalized_name, location,
              source_key, external_id, fetched_at, active)
         VALUES ($1, $2, $3, rf_unaccent(lower($3)),
                 ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
                 'GEONAMES', $4, now(), true)
         RETURNING id",
    )
    .bind(country_code)
    .bind(city_key)
    .bind(name)
    .bind(external_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn insert_operator(pool: &PgPool, external_id: &str, name: &str, asn: Option<i64>) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_operators
             (source_key, external_id, name, normalized_name, asn, operator_type,
              country_code, active)
         VALUES ('MLAB_NDT', $1, $2, rf_unaccent(lower($2)), $3, 'NETWORK', 'PL', true)
         RETURNING id",
    )
    .bind(external_id)
    .bind(name)
    .bind(asn)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_sites(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO network_sites (business_key, source_type, network_type, row_hash)
         VALUES ('seed-site', 'UKE', 'DAB', repeat('b', 64))",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO stations (business_key, source_type, station_kind, row_hash)
         VALUES ('seed-station', 'UKE', 'BROADCAST', repeat('a', 64))",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    let query = match table {
        "network_performance_samples" => "SELECT count(*) FROM network_performance_samples",
        "network_performance_samples_active" => {
            "SELECT count(*) FROM network_performance_samples WHERE active"
        }
        "network_import_runs" => "SELECT count(*) FROM network_import_runs",
        "network_sites" => "SELECT count(*) FROM network_sites",
        "stations" => "SELECT count(*) FROM stations",
        "network_cities" => "SELECT count(*) FROM network_cities",
        "network_operators" => "SELECT count(*) FROM network_operators",
        other => panic!("unexpected table in test helper: {other}"),
    };
    sqlx::query_scalar(query)
        .fetch_one(pool)
        .await
        .unwrap_or_else(|error| panic!("count {table}: {error}"))
}

async fn untouched_counts(pool: &PgPool) -> [i64; 4] {
    [
        count(pool, "network_sites").await,
        count(pool, "stations").await,
        count(pool, "network_cities").await,
        count(pool, "network_operators").await,
    ]
}

async fn seed_base_rows(pool: &PgPool) -> (i64, i64, i64, i64) {
    seed_sites(pool).await;
    let warsaw = insert_city(
        pool,
        "PL",
        "geonames:756135",
        "Warszawa",
        "geonames:warszawa",
    )
    .await;
    let berlin = insert_city(pool, "DE", "seed:berlin", "Berlin", "geonames:berlin").await;
    let krakow = insert_city(pool, "PL", "seed:krakow", "Kraków", "geonames:krakow").await;
    sqlx::query(
        "INSERT INTO network_city_external_refs
             (source_key, ref_type, external_id, city_id, source_name,
              matched_by, confidence, fetched_at, active)
         VALUES ('GEONAMES', 'CITY', 'geo:krakow', $1, 'GEONAMES',
                 'PRIMARY', 'HIGH', now(), true)",
    )
    .bind(krakow)
    .execute(pool)
    .await
    .unwrap();
    let operator = insert_operator(pool, "mlab-op-64500", "Synthetic Op 64500", Some(64500)).await;
    (warsaw, berlin, krakow, operator)
}

fn options<'a>(
    source_key: &'a str,
    format: PerfImportFormat,
    dataset_name: &'a str,
    dataset_version: Option<&'a str>,
    dry_run: bool,
) -> PerfImportOptions<'a> {
    PerfImportOptions {
        source_key,
        format,
        dataset_name,
        dataset_version,
        dry_run,
    }
}

async fn insert_source(
    pool: &PgPool,
    key: &str,
    enabled: bool,
    license_status: &str,
    consent_required: bool,
) {
    sqlx::query(
        "INSERT INTO source_catalog
             (key, name, category, license, attribution, enabled, auth_mode, key_free,
              terms_url, license_status, privacy_review, data_freshness,
              refresh_interval_secs, daily_budget, stale_after_secs, confidence,
              consent_required)
         VALUES ($1, $2, 'NETWORK_INFRA', 'Synthetic test licence',
                 'Synthetic test attribution', $3, 'FREE_NO_KEY', true,
                 'https://example.invalid/terms', $4, 'Synthetic privacy review',
                 'WEEKLY', 3600, 1, 86400, 'MEDIUM', $5)",
    )
    .bind(key)
    .bind(format!("{key} synthetic source"))
    .bind(enabled)
    .bind(license_status)
    .bind(consent_required)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn performance_import_writes_resolves_cities_operators_and_audits(pool: PgPool) {
    let (warsaw, berlin, _krakow, operator) = seed_base_rows(&pool).await;
    let untouched_before = untouched_counts(&pool).await;
    let bytes = fixture("mlab_samples.csv");
    let summary = import_performance(
        &pool,
        options(
            "MLAB_NDT",
            PerfImportFormat::Csv,
            "mlab-synthetic",
            Some("2026-Q1"),
            false,
        ),
        &bytes,
    )
    .await
    .expect("mlab import");
    assert_eq!(summary.accepted, 3);
    assert_eq!(summary.rejected, 0);
    assert_eq!(summary.skipped, 0);
    assert_eq!(summary.deactivated, 0);
    assert!(summary.errors.is_empty(), "{:?}", summary.errors);

    type Row = (
        String,
        Option<i64>,
        Option<String>,
        Option<i64>,
        String,
        Option<String>,
        String,
        String,
        String,
        i64,
        Option<f64>,
        Option<f64>,
        Option<f64>,
        bool,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT country_code::text, city_id, city_name, operator_id, operator_key,
                operator_name, network_kind, period_start::text, period_end::text,
                sample_count, median_download_mbps::float8,
                median_upload_mbps::float8, median_latency_ms::float8, active
         FROM network_performance_samples
         WHERE source_key = 'MLAB_NDT'
         ORDER BY city_name NULLS LAST, country_code",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 3);
    let by_name = |name: &str| {
        rows.iter()
            .find(|row| row.2.as_deref() == Some(name))
            .unwrap()
    };
    let pl = by_name("Warszawa");
    assert_eq!(pl.0, "PL");
    assert_eq!(pl.1, Some(warsaw));
    assert_eq!(pl.3, Some(operator));
    assert_eq!(pl.4, "asn:64500");
    assert_eq!(pl.5.as_deref(), Some("Synthetic M-Lab Operator"));
    assert_eq!(pl.6, "ALL");
    assert_eq!(pl.7, "2026-01-01");
    assert_eq!(pl.8, "2026-01-31");
    assert_eq!(pl.9, 250);
    assert_eq!(pl.10, Some(150.5));
    assert_eq!(pl.11, Some(50.25));
    assert_eq!(pl.12, Some(18.5));
    assert!(pl.13);

    let de = by_name("Berlin");
    assert_eq!(de.0, "DE");
    assert_eq!(de.1, Some(berlin));
    assert_eq!(de.3, None, "unmatched ASN keeps operator_id NULL");
    assert_eq!(de.4, "asn:64501");
    assert_eq!(de.5, None);

    let aggregate = rows
        .iter()
        .find(|row| row.2.is_none())
        .expect("country aggregate row");
    assert_eq!(aggregate.0, "PL");
    assert_eq!(aggregate.1, None);
    assert_eq!(aggregate.3, None);
    assert_eq!(aggregate.4, "name:aggregate operator");
    assert_eq!(aggregate.5.as_deref(), Some("Aggregate Operator"));

    let audit: (
        String,
        String,
        Option<String>,
        Option<String>,
        Value,
        String,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT import_kind, dataset_name, dataset_version, file_sha256::text,
                    record_counts, status, error
             FROM network_import_runs WHERE source_key = 'MLAB_NDT'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit.0, "PERFORMANCE");
    assert_eq!(audit.1, "mlab-synthetic");
    assert_eq!(audit.2.as_deref(), Some("2026-Q1"));
    assert_eq!(audit.3.as_deref(), Some(sha256_hex(&bytes).as_str()));
    assert_eq!(audit.4, json!({"accepted": 3, "rejected": 0, "skipped": 0}));
    assert_eq!(audit.5, "SUCCEEDED");
    assert_eq!(audit.6, None);
    assert_eq!(untouched_counts(&pool).await, untouched_before);

    for table in ["network_performance_samples", "network_import_runs"] {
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
            for forbidden in ["raw", "email", "phone", "contact", "uuid", "ip"] {
                assert!(
                    !lower.contains(forbidden),
                    "{table}.{column} exposes forbidden {forbidden}"
                );
            }
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn performance_source_kind_rules_gate_dry_run_consent_and_unsupported(pool: PgPool) {
    let _ = seed_base_rows(&pool).await;
    let untouched_before = untouched_counts(&pool).await;

    let mixed_mlab = csv_with_rows(&[
        "PL,,,,Synthetic Operator,ALL,2026-01-01,2026-01-31,100,10.0,20.0,30.0",
        "PL,,,,Synthetic Operator,FIXED,2026-01-01,2026-01-31,100,10.0,20.0,30.0",
    ]);
    let summary = import_performance(
        &pool,
        options("MLAB_NDT", PerfImportFormat::Csv, "mlab-mixed", None, false),
        &mixed_mlab,
    )
    .await
    .expect("partial accepted import");
    assert_eq!(summary.accepted, 1);
    assert_eq!(summary.rejected, 1);
    assert_eq!(summary.errors[0].code, "invalid_network_kind_for_source");
    let kinds: Vec<String> = sqlx::query_scalar(
        "SELECT network_kind FROM network_performance_samples WHERE source_key = 'MLAB_NDT'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(kinds, vec!["ALL".to_string()]);
    let audit: Value = sqlx::query_scalar(
        "SELECT record_counts FROM network_import_runs
         WHERE source_key = 'MLAB_NDT' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit, json!({"accepted": 1, "rejected": 1, "skipped": 0}));

    let mixed_ookla = csv_with_rows(&[
        "PL,,,,Synthetic Operator,FIXED,2026-01-01,2026-01-31,100,10.0,20.0,30.0",
        "PL,,,,Synthetic Operator,ALL,2026-01-01,2026-01-31,100,10.0,20.0,30.0",
    ]);
    let summary = import_performance(
        &pool,
        options(
            "OOKLA_OPEN",
            PerfImportFormat::Csv,
            "ookla-mixed",
            None,
            false,
        ),
        &mixed_ookla,
    )
    .await
    .expect("partial ookla import");
    assert_eq!(summary.accepted, 1);
    assert_eq!(summary.rejected, 1);
    assert_eq!(summary.errors[0].code, "invalid_network_kind_for_source");
    let ookla_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_performance_samples WHERE source_key = 'OOKLA_OPEN'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ookla_rows, 1);

    let runs_before = count(&pool, "network_import_runs").await;
    let rows_before = count(&pool, "network_performance_samples").await;

    assert_eq!(
        check_perf_source_gate(&pool, "OPEN_FIBRE_DATA")
            .await
            .unwrap(),
        SourceGateState::Pending
    );
    assert_eq!(
        check_perf_source_gate(&pool, "NO_SUCH_PERF").await.unwrap(),
        SourceGateState::Missing
    );
    let mlab_bytes = fixture("mlab_samples.csv");
    let dry_open = import_performance(
        &pool,
        options(
            "OPEN_FIBRE_DATA",
            PerfImportFormat::Csv,
            "open-dry",
            None,
            true,
        ),
        &mlab_bytes,
    )
    .await
    .expect("dry run allowed for pending existing source");
    assert_eq!(dry_open.accepted, 3);
    assert_eq!(dry_open.rejected, 0);
    assert_eq!(
        count(&pool, "network_performance_samples").await,
        rows_before
    );
    assert_eq!(count(&pool, "network_import_runs").await, runs_before);

    insert_source(&pool, "TEST_PENDING_PERF", false, "pending", false).await;
    assert_eq!(
        check_perf_source_gate(&pool, "TEST_PENDING_PERF")
            .await
            .unwrap(),
        SourceGateState::Pending
    );
    let dry_pending = import_performance(
        &pool,
        options(
            "TEST_PENDING_PERF",
            PerfImportFormat::Csv,
            "pending-dry",
            None,
            true,
        ),
        &mlab_bytes,
    )
    .await
    .expect("dry run allowed for pending temp source");
    assert_eq!(dry_pending.accepted, 3);
    let error = import_performance(
        &pool,
        options(
            "TEST_PENDING_PERF",
            PerfImportFormat::Csv,
            "pending-blocked",
            None,
            false,
        ),
        &mlab_bytes,
    )
    .await
    .expect_err("pending write blocked");
    assert_eq!(error.to_string(), "source gate blocked: TEST_PENDING_PERF");
    assert_eq!(
        count(&pool, "network_performance_samples").await,
        rows_before
    );
    assert_eq!(count(&pool, "network_import_runs").await, runs_before);

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'MLAB_NDT'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        check_perf_source_gate(&pool, "MLAB_NDT").await.unwrap(),
        SourceGateState::Disabled
    );
    let dry_disabled = import_performance(
        &pool,
        options(
            "MLAB_NDT",
            PerfImportFormat::Csv,
            "mlab-disabled-dry",
            None,
            true,
        ),
        &mlab_bytes,
    )
    .await
    .expect("dry run disabled existing source");
    assert_eq!(dry_disabled.accepted, 3);
    let error = import_performance(
        &pool,
        options(
            "MLAB_NDT",
            PerfImportFormat::Csv,
            "mlab-disabled",
            None,
            false,
        ),
        &mlab_bytes,
    )
    .await
    .expect_err("disabled write blocked");
    assert_eq!(error.to_string(), "source gate blocked: MLAB_NDT");
    assert_eq!(
        count(&pool, "network_performance_samples").await,
        rows_before
    );
    assert_eq!(count(&pool, "network_import_runs").await, runs_before);
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'pending', consent_required = true,
             consent_reference = NULL, consent_date = NULL
         WHERE key = 'MLAB_NDT'",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        check_perf_source_gate(&pool, "MLAB_NDT").await.unwrap(),
        SourceGateState::Pending
    );
    let error = import_performance(
        &pool,
        options(
            "MLAB_NDT",
            PerfImportFormat::Csv,
            "consent-missing",
            None,
            false,
        ),
        &mlab_bytes,
    )
    .await
    .expect_err("consent requirement blocks");
    assert_eq!(error.to_string(), "source gate blocked: MLAB_NDT");
    sqlx::query(
        "UPDATE source_catalog
         SET license_status = 'approved', consent_reference = 'SYNTHETIC-CONSENT',
             consent_date = DATE '2026-12-18'
         WHERE key = 'MLAB_NDT'",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        check_perf_source_gate(&pool, "MLAB_NDT").await.unwrap(),
        SourceGateState::Approved
    );
    import_performance(
        &pool,
        options("MLAB_NDT", PerfImportFormat::Csv, "consent-ok", None, false),
        &mlab_bytes,
    )
    .await
    .expect("consent recorded allows write");
    sqlx::query(
        "UPDATE source_catalog SET consent_required = false, consent_reference = NULL,
                consent_date = NULL WHERE key = 'MLAB_NDT'",
    )
    .execute(&pool)
    .await
    .unwrap();

    insert_source(&pool, "TEST_UNSUPPORTED_PERF", true, "approved", false).await;
    let error = import_performance(
        &pool,
        options(
            "TEST_UNSUPPORTED_PERF",
            PerfImportFormat::Csv,
            "unsupported-write",
            None,
            false,
        ),
        &mlab_bytes,
    )
    .await
    .expect_err("unsupported approved source rejected");
    assert!(
        error.to_string().contains("unsupported performance source"),
        "{error}"
    );
    let error = import_performance(
        &pool,
        options(
            "NO_SUCH_PERF",
            PerfImportFormat::Csv,
            "missing-dry",
            None,
            true,
        ),
        &mlab_bytes,
    )
    .await
    .expect_err("missing source dry run rejected");
    assert!(error.to_string().contains("NO_SUCH_PERF"), "{error}");
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn performance_resolution_ambiguity_operator_asn_normalization_and_duplicates(pool: PgPool) {
    let (warsaw, _berlin, krakow, operator) = seed_base_rows(&pool).await;
    let _duplicate_city_a = insert_city(
        &pool,
        "PL",
        "seed:nowe-miasto-1",
        "Nowe Miasto",
        "geonames:nowe-miasto-1",
    )
    .await;
    let _duplicate_city_b = insert_city(
        &pool,
        "PL",
        "seed:nowe-miasto-2",
        "Nowe Miasto",
        "geonames:nowe-miasto-2",
    )
    .await;
    sqlx::query(
        "INSERT INTO network_city_external_refs
             (source_key, ref_type, external_id, city_id, source_name,
              matched_by, confidence, fetched_at, active)
         VALUES ('GEONAMES', 'CITY', 'amb:1', $1, 'GEONAMES', 'PRIMARY', 'HIGH', now(), true)",
    )
    .bind(warsaw)
    .execute(&pool)
    .await
    .unwrap();
    insert_source(&pool, "TEST_PERF_REF", false, "pending", false).await;
    sqlx::query(
        "INSERT INTO network_city_external_refs
             (source_key, ref_type, external_id, city_id, source_name,
              matched_by, confidence, fetched_at, active)
         VALUES ('TEST_PERF_REF', 'CITY', 'amb:1', $1, 'TEST_PERF_REF',
                 'PRIMARY', 'HIGH', now(), true)",
    )
    .bind(krakow)
    .execute(&pool)
    .await
    .unwrap();
    let dup_op_a = insert_operator(&pool, "mlab-dup-a", "Duplicate ASN Alpha", Some(64577)).await;
    let dup_op_b = insert_operator(&pool, "mlab-dup-b", "Duplicate ASN Beta", Some(64577)).await;
    assert_ne!(dup_op_a, dup_op_b);

    let payload = json!({
        "rows": [
            {
                "country_code": "PL", "city_ref": "geo:krakow", "city_name": "Kraków",
                "operator_asn": null, "operator_name": "Żółty Dostawca",
                "network_kind": "ALL", "period_start": "2026-01-01",
                "period_end": "2026-01-31", "sample_count": 100,
                "median_download_mbps": 10.0, "median_upload_mbps": null,
                "median_latency_ms": null
            },
            {
                "country_code": "PL", "city_ref": null, "city_name": "Nowe Miasto",
                "operator_asn": null, "operator_name": "Ambiguous City ISP",
                "network_kind": "ALL", "period_start": "2026-01-01",
                "period_end": "2026-01-31", "sample_count": 100,
                "median_download_mbps": 11.0
            },
            {
                "country_code": "PL", "city_ref": "amb:1", "city_name": "",
                "operator_asn": null, "operator_name": "Ambiguous Ref ISP",
                "network_kind": "ALL", "period_start": "2026-01-01",
                "period_end": "2026-01-31", "sample_count": 100,
                "median_download_mbps": 12.0
            },
            {
                "country_code": "PL", "city_ref": "", "city_name": "",
                "operator_asn": 64500, "operator_name": "",
                "network_kind": "ALL", "period_start": "2026-01-01",
                "period_end": "2026-01-31", "sample_count": 100,
                "median_download_mbps": 13.0
            },
            {
                "country_code": "PL", "city_ref": "", "city_name": "",
                "operator_asn": 64577, "operator_name": "Duplicate ASN",
                "network_kind": "ALL", "period_start": "2026-01-01",
                "period_end": "2026-01-31", "sample_count": 100,
                "median_download_mbps": 14.0
            },
            {
                "country_code": "PL", "city_ref": "", "city_name": "",
                "operator_asn": 64500, "operator_name": "",
                "network_kind": "ALL", "period_start": "2026-01-01",
                "period_end": "2026-01-31", "sample_count": 100,
                "median_download_mbps": 13.0
            }
        ]
    });
    let bytes = serde_json::to_vec(&payload).unwrap();
    let summary = import_performance(
        &pool,
        options(
            "MLAB_NDT",
            PerfImportFormat::Json,
            "mlab-resolution",
            None,
            false,
        ),
        &bytes,
    )
    .await
    .expect("resolution import");
    assert_eq!(summary.accepted, 5);
    assert_eq!(summary.rejected, 0);
    assert_eq!(summary.skipped, 1);
    assert!(summary.errors.is_empty(), "{:?}", summary.errors);

    type Row = (
        Option<i64>,
        Option<String>,
        Option<i64>,
        String,
        Option<String>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT city_id, city_name, operator_id, operator_key, operator_name
         FROM network_performance_samples WHERE source_key = 'MLAB_NDT'
         ORDER BY operator_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 5);
    let by_key = |key: &str| rows.iter().find(|row| row.3 == key).unwrap();

    let yellow = rows
        .iter()
        .find(|row| row.3.starts_with("name:") && row.2.is_none() && row.0 == Some(krakow))
        .expect("external ref city + normalized name key");
    assert_eq!(yellow.1.as_deref(), Some("Kraków"));
    let expected_key: String =
        sqlx::query_scalar("SELECT 'name:' || rf_unaccent(lower('Żółty Dostawca'))")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(yellow.3, expected_key);

    let amb_city = rows
        .iter()
        .find(|row| row.4.as_deref() == Some("Ambiguous City ISP"))
        .unwrap();
    assert_eq!(amb_city.0, None, "ambiguous city name -> NULL city_id");
    assert_eq!(amb_city.1.as_deref(), Some("Nowe Miasto"));

    let amb_ref = rows
        .iter()
        .find(|row| row.4.as_deref() == Some("Ambiguous Ref ISP"))
        .unwrap();
    assert_eq!(amb_ref.0, None, "ambiguous external ref -> NULL city_id");

    let matched = by_key("asn:64500");
    assert_eq!(matched.0, None);
    assert_eq!(matched.2, Some(operator));
    assert_eq!(
        matched.4.as_deref(),
        Some("Synthetic Op 64500"),
        "operator name falls back to matched operator"
    );

    let ambiguous_asn = by_key("asn:64577");
    assert_eq!(
        ambiguous_asn.2, None,
        "duplicate ASN match -> NULL operator_id"
    );
    assert_eq!(ambiguous_asn.4.as_deref(), Some("Duplicate ASN"));

    let detail: (i64, DateTimeUtcAlias) = sqlx::query_as(
        "SELECT sample_count, fetched_at FROM network_performance_samples
         WHERE source_key = 'MLAB_NDT' AND operator_key = 'asn:64500'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(detail.0, 100);

    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let second = import_performance(
        &pool,
        options(
            "MLAB_NDT",
            PerfImportFormat::Json,
            "mlab-resolution-2",
            None,
            false,
        ),
        &bytes,
    )
    .await
    .expect("idempotent rerun");
    assert_eq!(second.accepted, 5);
    assert_eq!(second.skipped, 1);
    assert_eq!(count(&pool, "network_performance_samples").await, 5);
    let updated_at: DateTimeUtcAlias = sqlx::query_scalar(
        "SELECT fetched_at FROM network_performance_samples
         WHERE source_key = 'MLAB_NDT' AND operator_key = 'asn:64500'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(updated_at > detail.1);
}

type DateTimeUtcAlias = chrono::DateTime<chrono::Utc>;

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn performance_soft_delete_rollback_and_all_rejected(pool: PgPool) {
    let (warsaw, _berlin, _krakow, _operator) = seed_base_rows(&pool).await;
    let untouched_before = untouched_counts(&pool).await;
    let old_ookla: i64 = sqlx::query_scalar(
        "INSERT INTO network_performance_samples
             (source_key, country_code, city_id, city_name, operator_id, operator_key,
              operator_name, network_kind, period_start, period_end, sample_count,
              median_download_mbps, median_upload_mbps, median_latency_ms,
              fetched_at, active)
         VALUES ('OOKLA_OPEN', 'PL', $1, 'Warszawa', NULL, 'name:old operator',
                 'Old Operator', 'FIXED', '2025-01-01', '2025-03-31', 150,
                 50.0, 10.0, 20.0, now() - interval '1 day', true)
         RETURNING id",
    )
    .bind(warsaw)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO network_performance_samples
             (source_key, country_code, city_id, city_name, operator_id, operator_key,
              operator_name, network_kind, period_start, period_end, sample_count,
              median_download_mbps, median_upload_mbps, median_latency_ms,
              fetched_at, active)
         VALUES ('MLAB_NDT', 'PL', $1, 'Warszawa', NULL, 'name:other source',
                 'Other Source', 'ALL', '2025-01-01', '2025-03-31', 150,
                 60.0, 12.0, 22.0, now() - interval '1 day', true)",
    )
    .bind(warsaw)
    .execute(&pool)
    .await
    .unwrap();
    let other_fetched: DateTimeUtcAlias = sqlx::query_scalar(
        "SELECT fetched_at FROM network_performance_samples WHERE source_key = 'MLAB_NDT'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let fixed_bytes = fixture("ookla_fixed.csv");
    let summary = import_performance(
        &pool,
        options("OOKLA_OPEN", PerfImportFormat::Csv, "ookla-v1", None, false),
        &fixed_bytes,
    )
    .await
    .expect("ookla v1");
    assert_eq!(summary.accepted, 2);
    assert_eq!(summary.deactivated, 1);
    let old_active: bool =
        sqlx::query_scalar("SELECT active FROM network_performance_samples WHERE id = $1")
            .bind(old_ookla)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!old_active, "own source old row soft-deleted");
    let other_row: (bool, DateTimeUtcAlias) = sqlx::query_as(
        "SELECT active, fetched_at FROM network_performance_samples WHERE source_key = 'MLAB_NDT'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(other_row.0, "other source rows stay active");
    assert_eq!(
        other_row.1, other_fetched,
        "other source fetched_at untouched"
    );

    let update_bytes = csv_with_rows(&[
        "PL,geonames:756135,Warszawa,,Synthetic Fixed Alpha,FIXED,2026-01-01,2026-03-31,400,222.0,80.0,12.0",
    ]);
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let summary = import_performance(
        &pool,
        options("OOKLA_OPEN", PerfImportFormat::Csv, "ookla-v2", None, false),
        &update_bytes,
    )
    .await
    .expect("ookla v2");
    assert_eq!(summary.accepted, 1);
    assert_eq!(summary.deactivated, 1, "DE row missing from new snapshot");
    let (value, active): (f64, bool) = sqlx::query_as(
        "SELECT median_download_mbps::float8, active FROM network_performance_samples
         WHERE source_key = 'OOKLA_OPEN' AND city_id = $1 AND network_kind = 'FIXED'
           AND operator_key = 'name:synthetic fixed alpha' AND period_start = '2026-01-01'",
    )
    .bind(warsaw)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(value, 222.0);
    assert!(active);
    let de_active: Option<bool> = sqlx::query_scalar(
        "SELECT active FROM network_performance_samples
         WHERE source_key = 'OOKLA_OPEN' AND country_code = 'DE' AND period_start = '2026-01-01'",
    )
    .fetch_optional(&pool)
    .await
    .unwrap();
    assert_eq!(de_active, Some(false));

    let rows_before = count(&pool, "network_performance_samples").await;
    let active_before = count(&pool, "network_performance_samples_active").await;
    let runs_before = count(&pool, "network_import_runs").await;
    let invalid = csv_with_rows(&[
        "PL,,,64500,Synthetic Operator,ALL,2026-01-01,2026-01-31,99,10.0,20.0,30.0",
    ]);
    for dry_run in [true, false] {
        let error = import_performance(
            &pool,
            options(
                "MLAB_NDT",
                PerfImportFormat::Csv,
                "all-rejected",
                None,
                dry_run,
            ),
            &invalid,
        )
        .await
        .expect_err("all rejected rows must error");
        assert!(!error.to_string().is_empty());
    }
    let empty = csv_with_rows(&[]);
    for dry_run in [true, false] {
        assert!(
            import_performance(
                &pool,
                options("MLAB_NDT", PerfImportFormat::Csv, "empty", None, dry_run),
                &empty,
            )
            .await
            .is_err()
        );
    }
    assert_eq!(
        count(&pool, "network_performance_samples").await,
        rows_before
    );
    assert_eq!(
        count(&pool, "network_performance_samples_active").await,
        active_before
    );
    assert_eq!(count(&pool, "network_import_runs").await, runs_before);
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
async fn performance_cli_validation_gate_and_write(pool: PgPool) {
    let _ = seed_base_rows(&pool).await;
    let database_url = test_database_url(&pool).await;
    let binary = env!("CARGO_BIN_EXE_network-performance-import");
    let valid_path = fixture_path("mlab_samples.csv");
    let untouched_before = untouched_counts(&pool).await;

    let dry = std::process::Command::new(binary)
        .args([
            "--source",
            "MLAB_NDT",
            "--format",
            "csv",
            "--file",
            valid_path.to_str().unwrap(),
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
    assert_eq!(summary["rejected"], 0);
    assert_eq!(count(&pool, "network_performance_samples").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);

    let write = std::process::Command::new(binary)
        .args([
            "--source",
            "MLAB_NDT",
            "--format",
            "csv",
            "--file",
            valid_path.to_str().unwrap(),
            "--dataset-name",
            "cli-write",
            "--dataset-version",
            "2026-Q1",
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
    assert_eq!(count(&pool, "network_performance_samples_active").await, 3);
    assert_eq!(count(&pool, "network_import_runs").await, 1);

    let dir = tempfile::tempdir().unwrap();
    let invalid_path = dir.path().join("invalid.csv");
    std::fs::write(
        &invalid_path,
        csv_with_rows(&[
            "PL,,,,secret@example.invalid,ALL,2026-01-01,2026-01-31,99,10.0,20.0,30.0",
        ]),
    )
    .unwrap();
    let invalid = std::process::Command::new(binary)
        .args([
            "--source",
            "MLAB_NDT",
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
    assert!(!stderr.contains("secret@example.invalid"), "{stderr}");
    assert_eq!(count(&pool, "network_performance_samples_active").await, 3);
    assert_eq!(count(&pool, "network_import_runs").await, 1);

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'MLAB_NDT'")
        .execute(&pool)
        .await
        .unwrap();
    let blocked = std::process::Command::new(binary)
        .args([
            "--source",
            "MLAB_NDT",
            "--format",
            "csv",
            "--file",
            valid_path.to_str().unwrap(),
            "--dataset-name",
            "cli-blocked",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert_eq!(blocked.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&blocked.stderr);
    assert!(stderr.contains("source gate blocked: MLAB_NDT"), "{stderr}");
    assert_eq!(count(&pool, "network_import_runs").await, 1);
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}
