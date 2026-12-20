//! Parser, validation, CLI, and database tests for offline IXP traffic and PCH directory import.
//!
//! Run ignored database/CLI tests with:
//! `set -a; . ./.env; set +a; cargo test -p worker-runtime --test network_ixp_traffic_import -- --ignored --test-threads=1`

use std::path::PathBuf;

use chrono::NaiveDate;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use worker_runtime::network_ixp_traffic_import::{
    IxpTrafficImportFormat, IxpTrafficImportOptions, SOURCE_IXP_OPTIONAL, SOURCE_PCH,
    check_ixp_source_gate, import_ixp_traffic, parse_ixp_traffic_csv, parse_ixp_traffic_json,
    parse_pch_directory_csv, parse_pch_directory_json,
};
use worker_runtime::network_sources::SourceGateState;

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ixp_traffic")
        .join(name)
}

fn fixture(name: &str) -> Vec<u8> {
    let path = fixture_path(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn options<'a>(
    source_key: &'a str,
    format: IxpTrafficImportFormat,
    dataset_name: &'a str,
    dataset_version: Option<&'a str>,
    dry_run: bool,
) -> IxpTrafficImportOptions<'a> {
    IxpTrafficImportOptions {
        source_key,
        format,
        dataset_name,
        dataset_version,
        dry_run,
    }
}

fn traffic_csv(rows: &[&str]) -> Vec<u8> {
    let mut text =
        "ixp_external_id,ixp_name,metric,period_start,period_end,value,sample_kind,unit\n"
            .to_string();
    for row in rows {
        text.push_str(row);
        text.push('\n');
    }
    text.into_bytes()
}

#[test]
fn parses_ixp_traffic_csv_and_json_fixtures_and_pch_traffic() {
    let csv = parse_ixp_traffic_csv(&fixture("samples.csv")).expect("samples csv");
    assert!(csv.1.is_empty(), "{:?}", csv.1);
    assert_eq!(csv.0.len(), 2);
    let first = &csv.0[0];
    assert_eq!(first.ixp_external_id, "ix:pl-waw");
    assert_eq!(first.ixp_name.as_deref(), Some("PCH IXP Warszawa"));
    assert_eq!(first.metric, "TRAFFIC_GBPS_AVG");
    assert_eq!(
        first.period_start,
        NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()
    );
    assert_eq!(
        first.period_end,
        NaiveDate::from_ymd_opt(2026, 12, 2).unwrap()
    );
    assert_eq!(first.value, 123.456);
    assert_eq!(first.sample_kind, "PUBLIC_STATS");
    assert_eq!(first.unit.as_deref(), Some("Gbps"));
    assert_eq!(csv.0[1].sample_kind, "CUSTOMER_SCOPED");

    let json = parse_ixp_traffic_json(&fixture("manifest.json")).expect("manifest json");
    assert!(json.1.is_empty(), "{:?}", json.1);
    assert_eq!(json.0, csv.0);

    let pch = parse_ixp_traffic_csv(&fixture("pch_traffic.csv")).expect("pch traffic");
    assert!(pch.1.is_empty(), "{:?}", pch.1);
    assert_eq!(pch.0.len(), 2);
    assert!(pch.0.iter().all(|row| row.sample_kind == "PUBLIC_STATS"));
    assert!(pch.0.iter().all(|row| row.unit.as_deref() == Some("Gbps")));
    assert_eq!(pch.0[1].metric, "TRAFFIC_GBPS_95TH");

    let omitted_unit =
        b"ixp_external_id,ixp_name,metric,period_start,period_end,value,sample_kind\n\
ix:pl-waw,,TRAFFIC_GBPS_AVG,2026-12-01,2026-12-02,12.5,PUBLIC_STATS\n";
    let parsed = parse_ixp_traffic_csv(omitted_unit).expect("optional unit column absent");
    assert!(parsed.1.is_empty(), "{:?}", parsed.1);
    assert_eq!(parsed.0.len(), 1);
    assert_eq!(parsed.0[0].ixp_name, None);
    assert_eq!(parsed.0[0].unit, None);
}

#[test]
fn ixp_traffic_validates_metrics_dates_values_units_and_forbidden_fields() {
    for (row, code) in [
        (
            "ix:pl-waw,,TRAFFIC_AVG,2026-12-01,2026-12-02,12.5,PUBLIC_STATS,Gbps",
            "invalid_metric",
        ),
        (
            "ix:pl-waw,,TRAFFIC_GBPS_AVG,2026-12-01,2026-12-02,-1,PUBLIC_STATS,Gbps",
            "invalid_value",
        ),
        (
            "ix:pl-waw,,TRAFFIC_GBPS_AVG,2026-12-01,2026-12-02,NaN,PUBLIC_STATS,Gbps",
            "invalid_value",
        ),
        (
            "ix:pl-waw,,TRAFFIC_GBPS_AVG,2026-12-02,2026-12-01,12.5,PUBLIC_STATS,Gbps",
            "invalid_period",
        ),
        (
            "ix:pl-waw,,TRAFFIC_GBPS_AVG,2026-13-01,2026-12-02,12.5,PUBLIC_STATS,Gbps",
            "invalid_date",
        ),
        (
            "ix:pl-waw,,TRAFFIC_GBPS_AVG,2026-12-01,2026-12-02,12.5,PRIVATE,Gbps",
            "invalid_sample_kind",
        ),
        (
            "ix:pl-waw,,TRAFFIC_GBPS_AVG,2026-12-01,2026-12-02,12.5,PUBLIC_STATS,bytes",
            "unverified_unit",
        ),
        (
            "ix:pl-waw,,TRAFFIC_GBPS_AVG,2026-12-01,2026-12-02,12.5,PUBLIC_STATS,Mbps",
            "invalid_unit",
        ),
        (
            ",,TRAFFIC_GBPS_AVG,2026-12-01,2026-12-02,12.5,PUBLIC_STATS,Gbps",
            "invalid_ixp_external_id",
        ),
        (
            "ix:pl-waw,bad@example.invalid,TRAFFIC_GBPS_AVG,2026-12-01,2026-12-02,12.5,PUBLIC_STATS,Gbps",
            "invalid_ixp_name",
        ),
    ] {
        let (rows, issues) = parse_ixp_traffic_csv(&traffic_csv(&[row])).expect("row issues");
        assert!(rows.is_empty(), "{row}");
        assert!(
            issues.iter().any(|issue| issue.code == code),
            "{row}: expected {code}, got {issues:?}"
        );
        let text = serde_json::to_string(&issues).unwrap();
        assert!(!text.contains("bad@example.invalid"), "{text}");
    }
    let bytes_error = parse_ixp_traffic_csv(&traffic_csv(&[
        "ix:pl-waw,,TRAFFIC_GBPS_AVG,2026-12-01,2026-12-02,12.5,PUBLIC_STATS,bytes",
    ]))
    .expect("unit issue");
    let rendered = format!("{:?} {}", bytes_error.0, bytes_error.1[0].message);
    assert!(
        rendered.contains("invalid_unit") || rendered.contains("unverified_unit"),
        "{rendered}"
    );

    for forbidden in ["raw", "ip", "email", "contact_email", "probe_id"] {
        let header = format!(
            "ixp_external_id,metric,period_start,period_end,value,sample_kind,unit,{forbidden}\n"
        );
        let body = format!(
            "ix:pl-waw,TRAFFIC_GBPS_AVG,2026-12-01,2026-12-02,12.5,PUBLIC_STATS,Gbps,SECRET-{forbidden}\n"
        );
        let error = parse_ixp_traffic_csv(format!("{header}{body}").as_bytes())
            .expect_err("forbidden traffic column rejected");
        let message = error.to_string();
        assert!(
            message.contains("forbidden_field"),
            "{forbidden}: {message}"
        );
        assert!(
            !message.contains(&format!("SECRET-{forbidden}")),
            "{message}"
        );

        let payload = json!({"rows":[{
            "ixp_external_id":"ix:pl-waw","metric":"TRAFFIC_GBPS_AVG",
            "period_start":"2026-12-01","period_end":"2026-12-02","value":12.5,
            "sample_kind":"PUBLIC_STATS","unit":"Gbps",
            forbidden: format!("SECRET-JSON-{forbidden}")
        }]});
        let error = parse_ixp_traffic_json(&serde_json::to_vec(&payload).unwrap())
            .expect_err("forbidden traffic json key rejected");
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
    let extra = b"ixp_external_id,metric,period_start,period_end,value,sample_kind,notes\nix:pl-waw,TRAFFIC_GBPS_AVG,2026-12-01,2026-12-02,12.5,PUBLIC_STATS,SECRET-NOTE\n";
    let error = parse_ixp_traffic_csv(extra).expect_err("unexpected column rejected");
    assert!(error.to_string().contains("unexpected_column"), "{error}");
    assert!(!error.to_string().contains("SECRET-NOTE"));
    let extra_json = json!({"rows":[{
        "ixp_external_id":"ix:pl-waw","metric":"TRAFFIC_GBPS_AVG",
        "period_start":"2026-12-01","period_end":"2026-12-02","value":12.5,
        "sample_kind":"PUBLIC_STATS","unit":"Gbps",
        "notes":"SECRET-JSON-NOTE"
    }]});
    let error = parse_ixp_traffic_json(&serde_json::to_vec(&extra_json).unwrap())
        .expect_err("unexpected JSON row key rejected like CSV");
    assert!(error.to_string().contains("unexpected_field"), "{error}");
    assert!(!error.to_string().contains("SECRET-JSON-NOTE"));
    assert!(parse_ixp_traffic_csv(b"").is_err());
    let error = parse_ixp_traffic_json(b"not json SECRET_JSON").expect_err("malformed json");
    assert!(!error.to_string().contains("SECRET_JSON"));
    assert!(parse_ixp_traffic_json(br#"{"rows":"bad"}"#).is_err());
}

#[test]
fn parses_pch_directory_csv_and_json_ignoring_unsafe_extra_fields() {
    let csv = parse_pch_directory_csv(&fixture("pch_directory.csv")).expect("pch directory csv");
    assert!(csv.1.is_empty(), "{:?}", csv.1);
    assert_eq!(csv.0.len(), 4);
    let first = &csv.0[0];
    assert_eq!(first.external_id, "id-1");
    assert_eq!(first.country_code, "PL");
    assert_eq!(first.city_name.as_deref(), Some("Warszawa"));
    assert_eq!(first.name, "Synthetic Warsaw IXP");
    assert_eq!(first.status, "ACTIVE");
    assert_eq!(first.net_count, Some(12));
    assert_eq!(first.latitude, Some(52.2297));
    assert_eq!(first.longitude, Some(21.0122));
    let second = &csv.0[1];
    assert_eq!(second.external_id, "id-2");
    assert_eq!(second.status, "PLANNED");
    assert_eq!(second.latitude, None);
    assert_eq!(second.longitude, None);
    let fourth = &csv.0[3];
    assert_eq!(fourth.external_id, "id-4");
    assert_eq!(fourth.status, "DECOMMISSIONED");
    assert_eq!(
        fourth.latitude, None,
        "out-of-range coordinates are dropped"
    );
    assert_eq!(fourth.longitude, None);
    let debug = format!("{csv:?}");
    for forbidden in [
        "IGNORED_TRAF",
        "IGNORED_AVG",
        "IGNORED_TRGH",
        "https://example.invalid",
    ] {
        assert!(!debug.contains(forbidden), "ignored field leaked: {debug}");
    }

    let json = parse_pch_directory_json(&fixture("pch_directory.json")).expect("pch json");
    assert!(json.1.is_empty(), "{:?}", json.1);
    assert_eq!(json.0.len(), 3);
    assert_eq!(json.0[0].external_id, "id-1");
    assert_eq!(json.0[0].latitude, Some(52.2297));
    assert_eq!(json.0[1].latitude, None);
    assert_eq!(json.0[2].status, "DECOMMISSIONED");
    assert_eq!(json.0[2].latitude, None);
    let json_debug = format!("{json:?}");
    assert!(!json_debug.contains("IGNORED_TRAF"));

    let inline = b"id,ctry,cit,name,stat,date,prts,lat,lon,updt,url,rank,contact_email,raw\n\
id-9,pl,Warszawa,Inline IXP,unknown,2026-12-01,,10.0,20.0,2026-12-18,https://example.invalid,7,bad@example.invalid,IGNORED_RAW\n";
    let parsed = parse_pch_directory_csv(inline).expect("inline directory csv");
    assert!(parsed.1.is_empty(), "{:?}", parsed.1);
    assert_eq!(parsed.0.len(), 1);
    assert_eq!(parsed.0[0].country_code, "PL");
    assert_eq!(parsed.0[0].status, "UNKNOWN");
    assert_eq!(parsed.0[0].net_count, None);
    let debug = format!("{:?}", parsed.0);
    for forbidden in [
        "bad@example.invalid",
        "IGNORED_RAW",
        "https://example.invalid",
    ] {
        assert!(!debug.contains(forbidden), "{debug}");
    }

    for (csv_text, code) in [
        (
            "id,ctry,cit,name,stat,lat,lon\n,PL,Warszawa,Missing Id,active,1,2\n",
            "invalid_id",
        ),
        (
            "id,ctry,cit,name,stat,lat,lon\nid-1,P,Warszawa,Bad Country,active,1,2\n",
            "invalid_country_code",
        ),
        (
            "id,ctry,cit,name,stat,lat,lon\nid-1,PL,Warszawa,,active,1,2\n",
            "invalid_name",
        ),
        (
            "id,ctry,cit,name,stat,prts\nid-1,PL,Warszawa,Bad Prts,active,not-a-number\n",
            "invalid_net_count",
        ),
    ] {
        let (rows, issues) =
            parse_pch_directory_csv(csv_text.as_bytes()).expect("directory issues");
        assert!(rows.is_empty(), "{csv_text}");
        assert!(
            issues.iter().any(|issue| issue.code == code),
            "{csv_text}: expected {code}, got {issues:?}"
        );
    }
}

#[test]
fn ixp_cli_help_and_unsupported_source_without_database() {
    let binary = env!("CARGO_BIN_EXE_network-ixp-traffic-import");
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

    let unsupported = std::process::Command::new(binary)
        .args([
            "--source",
            "OONI",
            "--format",
            "csv",
            "--file",
            fixture_path("samples.csv").to_str().unwrap(),
            "--dataset-name",
            "unsupported",
            "--dry-run",
        ])
        .env_remove("DATABASE_URL")
        .output()
        .unwrap();
    assert_eq!(unsupported.status.code(), Some(1));
    assert!(unsupported.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&unsupported.stderr).contains("unsupported traffic source"),
        "{}",
        String::from_utf8_lossy(&unsupported.stderr)
    );
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    let query = match table {
        "network_ixp_traffic_samples" => "SELECT count(*) FROM network_ixp_traffic_samples",
        "network_ixp_traffic_samples_active" => {
            "SELECT count(*) FROM network_ixp_traffic_samples WHERE active"
        }
        "network_ixps" => "SELECT count(*) FROM network_ixps",
        "network_ixps_active" => "SELECT count(*) FROM network_ixps WHERE active",
        "network_import_runs" => "SELECT count(*) FROM network_import_runs",
        "network_sites" => "SELECT count(*) FROM network_sites",
        "stations" => "SELECT count(*) FROM stations",
        "network_routes" => "SELECT count(*) FROM network_routes",
        "network_operators" => "SELECT count(*) FROM network_operators",
        "network_cities" => "SELECT count(*) FROM network_cities",
        "network_outage_events" => "SELECT count(*) FROM network_outage_events",
        "network_network_metrics" => "SELECT count(*) FROM network_network_metrics",
        other => panic!("unexpected table in test helper: {other}"),
    };
    sqlx::query_scalar(query)
        .fetch_one(pool)
        .await
        .unwrap_or_else(|error| panic!("count {table}: {error}"))
}

async fn untouched_counts(pool: &PgPool) -> [i64; 7] {
    [
        count(pool, "network_sites").await,
        count(pool, "stations").await,
        count(pool, "network_routes").await,
        count(pool, "network_operators").await,
        count(pool, "network_cities").await,
        count(pool, "network_outage_events").await,
        count(pool, "network_network_metrics").await,
    ]
}

async fn insert_source(
    pool: &PgPool,
    key: &str,
    enabled: bool,
    status: &str,
    consent_required: bool,
    consent_reference: Option<&str>,
    consent_date: Option<&str>,
) {
    sqlx::query(
        "INSERT INTO source_catalog
             (key, name, category, license, attribution, enabled, auth_mode, key_free,
              terms_url, license_status, privacy_review, data_freshness,
              refresh_interval_secs, daily_budget, stale_after_secs, confidence,
              consent_required, consent_reference, consent_date)
         VALUES ($1, $2, 'NETWORK_INFRA', 'Synthetic test licence',
                 'Synthetic test attribution', $3, 'FREE_KEY', false,
                 'https://example.invalid/terms', $4, 'Synthetic privacy review',
                 'UNKNOWN', 86400, 1, 86400, 'LOW', $5, $6, $7::date)",
    )
    .bind(key)
    .bind(format!("{key} synthetic source"))
    .bind(enabled)
    .bind(status)
    .bind(consent_required)
    .bind(consent_reference)
    .bind(consent_date)
    .execute(pool)
    .await
    .expect("insert synthetic source");
}

async fn insert_ixp(
    pool: &PgPool,
    source_key: &str,
    external_id: &str,
    name: &str,
    country: &str,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_ixps
             (source_key, external_id, name, city_name, country_code,
              location, location_precision, status, active)
         VALUES ($1, $2, $3, NULL, $4, NULL, 'UNKNOWN', 'ACTIVE', true)
         RETURNING id",
    )
    .bind(source_key)
    .bind(external_id)
    .bind(name)
    .bind(country)
    .fetch_one(pool)
    .await
    .expect("insert IXP")
}

async fn insert_city(pool: &PgPool, city_key: &str, name: &str, country: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_cities
             (country_code, city_key, name, normalized_name, location, source_key,
              external_id, fetched_at, active)
         VALUES ($1, $2, $3, rf_unaccent(lower($3)),
                 ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
                 'GEONAMES', $2, now(), true)
         RETURNING id",
    )
    .bind(country)
    .bind(city_key)
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("insert city")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ixp_traffic_import_upserts_resolves_soft_deletes_and_audits(pool: PgPool) {
    insert_source(
        &pool,
        "TEST_IXP_TRAFFIC",
        true,
        "approved",
        true,
        Some("SYNTHETIC-IXP-CONSENT"),
        Some("2026-12-18"),
    )
    .await;
    let warsaw_ixp = insert_ixp(&pool, SOURCE_PCH, "ix:pl-waw", "PCH IXP Warszawa", "PL").await;
    let frankfurt_ixp = insert_ixp(
        &pool,
        "OONI",
        "other:de-fra",
        "Synthetic Frankfurt IXP",
        "DE",
    )
    .await;
    let untouched_before = untouched_counts(&pool).await;

    assert_eq!(
        check_ixp_source_gate(&pool, "TEST_IXP_TRAFFIC")
            .await
            .unwrap(),
        SourceGateState::Approved
    );
    let bytes = fixture("samples.csv");
    let summary = import_ixp_traffic(
        &pool,
        options(
            "TEST_IXP_TRAFFIC",
            IxpTrafficImportFormat::Csv,
            "ixp-samples",
            Some("2026-12"),
            false,
        ),
        &bytes,
    )
    .await
    .expect("traffic import");
    assert_eq!(summary.accepted, 2);
    assert_eq!(summary.rejected, 0);
    assert_eq!(summary.skipped, 0);
    assert_eq!(summary.deactivated, 0);
    assert!(summary.errors.is_empty(), "{:?}", summary.errors);

    type Row = (
        Option<i64>,
        String,
        String,
        String,
        String,
        String,
        f64,
        String,
        bool,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT ixp_id, ixp_external_id, metric, period_start::text, period_end::text,
                sample_kind, value::float8, source_key, active
         FROM network_ixp_traffic_samples WHERE source_key = 'TEST_IXP_TRAFFIC'
         ORDER BY ixp_external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    let de = &rows[0];
    assert_eq!(de.0, Some(frankfurt_ixp), "unique name resolves ixp_id");
    assert_eq!(de.1, "ix:de-fra");
    assert_eq!(de.2, "TRAFFIC_GBPS_PEAK");
    assert_eq!(de.3, "2026-12-01");
    assert_eq!(de.4, "2026-12-02");
    assert_eq!(de.5, "CUSTOMER_SCOPED");
    assert_eq!(de.6, 456.789);
    assert!(de.8);
    let pl = &rows[1];
    assert_eq!(pl.0, Some(warsaw_ixp), "external_id resolves ixp_id");
    assert_eq!(pl.2, "TRAFFIC_GBPS_AVG");
    assert_eq!(pl.5, "PUBLIC_STATS");
    assert_eq!(pl.6, 123.456);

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
         FROM network_import_runs WHERE source_key = 'TEST_IXP_TRAFFIC'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit.0, "METRICS");
    assert_eq!(audit.1, "ixp-samples");
    assert_eq!(audit.2.as_deref(), Some("2026-12"));
    assert_eq!(audit.3.as_deref(), Some(sha256_hex(&bytes).as_str()));
    assert_eq!(audit.4, json!({"accepted": 2, "rejected": 0, "skipped": 0}));
    assert_eq!(audit.5, "SUCCEEDED");
    assert_eq!(audit.6, None);
    assert_eq!(untouched_counts(&pool).await, untouched_before);

    for table in ["network_ixp_traffic_samples", "network_import_runs"] {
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
                "raw", "email", "phone", "contact", "uuid", "ip", "probe", "client",
            ] {
                assert!(
                    !lower.contains(forbidden),
                    "{table}.{column} exposes forbidden {forbidden}"
                );
            }
        }
    }

    let first_fetched: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT min(fetched_at) FROM network_ixp_traffic_samples
         WHERE source_key = 'TEST_IXP_TRAFFIC'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let json_bytes = fixture("manifest.json");
    let summary = import_ixp_traffic(
        &pool,
        options(
            "TEST_IXP_TRAFFIC",
            IxpTrafficImportFormat::Json,
            "ixp-samples-json",
            Some("2026-12b"),
            false,
        ),
        &json_bytes,
    )
    .await
    .expect("traffic json import");
    assert_eq!(summary.accepted, 2);
    assert_eq!(count(&pool, "network_ixp_traffic_samples").await, 2);
    let second_fetched: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT min(fetched_at) FROM network_ixp_traffic_samples
         WHERE source_key = 'TEST_IXP_TRAFFIC'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(second_fetched > first_fetched);
    let last_sha: Option<String> = sqlx::query_scalar(
        "SELECT file_sha256::text FROM network_import_runs
         WHERE source_key = 'TEST_IXP_TRAFFIC' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(last_sha.as_deref(), Some(sha256_hex(&json_bytes).as_str()));

    sqlx::query(
        "INSERT INTO network_ixp_traffic_samples
             (source_key, ixp_id, ixp_external_id, metric, period_start, period_end,
              value, sample_kind, fetched_at, active)
         VALUES
             ('TEST_IXP_TRAFFIC', NULL, 'ix:old', 'TRAFFIC_GBPS_AVG',
              '2025-01-01', '2025-01-02', 1, 'PUBLIC_STATS',
              now() - interval '1 day', true),
             ('PCH_IXP_DIRECTORY', $1, 'ix:pl-waw', 'TRAFFIC_GBPS_AVG',
              '2026-12-01', '2026-12-02', 1, 'PUBLIC_STATS',
              now() - interval '1 day', true)",
    )
    .bind(warsaw_ixp)
    .execute(&pool)
    .await
    .unwrap();
    let one_row = traffic_csv(&[
        "ix:pl-waw,PCH IXP Warszawa,TRAFFIC_GBPS_AVG,2026-12-01,2026-12-02,130.5,PUBLIC_STATS,Gbps",
    ]);
    let summary = import_ixp_traffic(
        &pool,
        options(
            "TEST_IXP_TRAFFIC",
            IxpTrafficImportFormat::Csv,
            "ixp-short",
            None,
            false,
        ),
        &one_row,
    )
    .await
    .expect("traffic short import");
    assert_eq!(summary.accepted, 1);
    assert_eq!(summary.deactivated, 2);
    let active_test: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_ixp_traffic_samples
         WHERE source_key = 'TEST_IXP_TRAFFIC' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(active_test, 1);
    let other_active: bool = sqlx::query_scalar(
        "SELECT active FROM network_ixp_traffic_samples
         WHERE source_key = 'PCH_IXP_DIRECTORY' AND ixp_external_id = 'ix:pl-waw'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(other_active, "other source rows are never soft-deleted");
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ixp_traffic_gate_consent_pending_and_dry_run_are_enforced(pool: PgPool) {
    let _ = seed_reference_for_gate(&pool).await;
    let untouched_before = untouched_counts(&pool).await;
    let bytes = fixture("samples.csv");

    assert_eq!(
        check_ixp_source_gate(&pool, SOURCE_IXP_OPTIONAL)
            .await
            .unwrap(),
        SourceGateState::Pending
    );
    let dry_pending = import_ixp_traffic(
        &pool,
        options(
            SOURCE_IXP_OPTIONAL,
            IxpTrafficImportFormat::Csv,
            "ixp-dry-pending",
            None,
            true,
        ),
        &bytes,
    )
    .await
    .expect("dry run allowed for existing pending source");
    assert_eq!(dry_pending.accepted, 2);
    assert_eq!(count(&pool, "network_ixp_traffic_samples").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);
    let error = import_ixp_traffic(
        &pool,
        options(
            SOURCE_IXP_OPTIONAL,
            IxpTrafficImportFormat::Csv,
            "ixp-blocked",
            None,
            false,
        ),
        &bytes,
    )
    .await
    .expect_err("pending IXP traffic write blocked");
    assert_eq!(
        error.to_string(),
        "source gate blocked: IXP_TRAFFIC_OPTIONAL"
    );

    sqlx::query(
        "UPDATE source_catalog SET enabled = true, license_status = 'approved',
                consent_required = false, consent_reference = NULL, consent_date = NULL
         WHERE key = 'IXP_TRAFFIC_OPTIONAL'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = import_ixp_traffic(
        &pool,
        options(
            SOURCE_IXP_OPTIONAL,
            IxpTrafficImportFormat::Csv,
            "ixp-no-consent",
            None,
            false,
        ),
        &bytes,
    )
    .await
    .expect_err("IXP_TRAFFIC_OPTIONAL requires written consent reference/date");
    assert_eq!(
        error.to_string(),
        "source gate blocked: IXP_TRAFFIC_OPTIONAL"
    );
    sqlx::query(
        "UPDATE source_catalog SET consent_reference = 'SYNTHETIC-IXP-CONSENT',
                consent_date = DATE '2026-12-18'
         WHERE key = 'IXP_TRAFFIC_OPTIONAL'",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        check_ixp_source_gate(&pool, SOURCE_IXP_OPTIONAL)
            .await
            .unwrap(),
        SourceGateState::Approved
    );
    let summary = import_ixp_traffic(
        &pool,
        options(
            SOURCE_IXP_OPTIONAL,
            IxpTrafficImportFormat::Csv,
            "ixp-consented",
            None,
            false,
        ),
        &bytes,
    )
    .await
    .expect("consented IXP traffic import");
    assert_eq!(summary.accepted, 2);
    assert_eq!(count(&pool, "network_ixp_traffic_samples_active").await, 2);

    insert_source(
        &pool,
        "TEST_PENDING_IXP",
        false,
        "pending",
        true,
        None,
        None,
    )
    .await;
    assert_eq!(
        check_ixp_source_gate(&pool, "TEST_PENDING_IXP")
            .await
            .unwrap(),
        SourceGateState::Pending
    );
    let error = import_ixp_traffic(
        &pool,
        options(
            "TEST_PENDING_IXP",
            IxpTrafficImportFormat::Csv,
            "temp-pending",
            None,
            false,
        ),
        &bytes,
    )
    .await
    .expect_err("pending temp source write blocked");
    assert_eq!(error.to_string(), "source gate blocked: TEST_PENDING_IXP");

    let error = import_ixp_traffic(
        &pool,
        options(
            "OONI",
            IxpTrafficImportFormat::Csv,
            "unsupported",
            None,
            false,
        ),
        &bytes,
    )
    .await
    .expect_err("unsupported traffic source");
    assert!(error.to_string().contains("unsupported traffic source"));
    let error = import_ixp_traffic(
        &pool,
        options(SOURCE_PCH, IxpTrafficImportFormat::Csv, "   ", None, false),
        &fixture("pch_traffic.csv"),
    )
    .await
    .expect_err("empty dataset name");
    assert!(error.to_string().contains("dataset_name"));
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

async fn seed_reference_for_gate(pool: &PgPool) -> (i64, i64) {
    let warsaw = insert_ixp(pool, SOURCE_PCH, "ix:pl-waw", "PCH IXP Warszawa", "PL").await;
    let frankfurt = insert_ixp(
        pool,
        "OONI",
        "other:de-fra",
        "Synthetic Frankfurt IXP",
        "DE",
    )
    .await;
    (warsaw, frankfurt)
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pch_traffic_requires_verified_gbps_and_public_stats(pool: PgPool) {
    let _ = seed_reference_for_gate(&pool).await;
    let untouched_before = untouched_counts(&pool).await;
    let pch_bytes = fixture("pch_traffic.csv");
    let summary = import_ixp_traffic(
        &pool,
        options(
            SOURCE_PCH,
            IxpTrafficImportFormat::Csv,
            "pch-public",
            Some("2026-12"),
            false,
        ),
        &pch_bytes,
    )
    .await
    .expect("pch public traffic");
    assert_eq!(summary.accepted, 2);
    assert_eq!(summary.rejected, 0);
    let rows: Vec<(String, String, String, f64)> = sqlx::query_as(
        "SELECT ixp_external_id, metric, sample_kind, value::float8
         FROM network_ixp_traffic_samples WHERE source_key = 'PCH_IXP_DIRECTORY'
         ORDER BY ixp_external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row.2 == "PUBLIC_STATS"));
    let audit_kind: String = sqlx::query_scalar(
        "SELECT import_kind FROM network_import_runs
         WHERE source_key = 'PCH_IXP_DIRECTORY' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit_kind, "METRICS");
    assert_eq!(untouched_counts(&pool).await, untouched_before);
    let runs_before = count(&pool, "network_import_runs").await;
    let samples_before = count(&pool, "network_ixp_traffic_samples").await;

    for (label, bytes, expected) in [
        (
            "bytes unit",
            traffic_csv(&[
                "ix:pl-waw,,TRAFFIC_GBPS_AVG,2026-12-01,2026-12-02,12.5,PUBLIC_STATS,bytes",
            ]),
            "invalid_unit",
        ),
        (
            "missing unit",
            traffic_csv(&["ix:pl-waw,,TRAFFIC_GBPS_AVG,2026-12-01,2026-12-02,12.5,PUBLIC_STATS,"]),
            "invalid_unit",
        ),
        (
            "customer scoped",
            traffic_csv(&[
                "ix:pl-waw,,TRAFFIC_GBPS_AVG,2026-12-01,2026-12-02,12.5,CUSTOMER_SCOPED,Gbps",
            ]),
            "invalid_sample_kind",
        ),
    ] {
        let error = import_ixp_traffic(
            &pool,
            options(
                SOURCE_PCH,
                IxpTrafficImportFormat::Csv,
                "pch-invalid",
                None,
                false,
            ),
            &bytes,
        )
        .await
        .unwrap_err();
        let message = error.to_string();
        assert!(
            message.contains(expected)
                || (expected == "invalid_unit" && message.contains("unverified_unit")),
            "{label}: {message}"
        );
        assert_eq!(
            count(&pool, "network_import_runs").await,
            runs_before,
            "{label}"
        );
        assert_eq!(
            count(&pool, "network_ixp_traffic_samples").await,
            samples_before,
            "{label}"
        );
    }

    let raw_csv = b"ixp_external_id,metric,period_start,period_end,value,sample_kind,unit,traf,avg,trgh\nix:pl-waw,TRAFFIC_GBPS_AVG,2026-12-01,2026-12-02,12.5,PUBLIC_STATS,Gbps,SECRET_TRAF,SECRET_AVG,SECRET_TRGH\n";
    let error = import_ixp_traffic(
        &pool,
        options(
            SOURCE_PCH,
            IxpTrafficImportFormat::Csv,
            "pch-raw",
            None,
            false,
        ),
        raw_csv,
    )
    .await
    .unwrap_err();
    let message = error.to_string();
    assert!(message.contains("forbidden_field"), "{message}");
    assert!(
        !message.contains("SECRET_TRAF") && !message.contains("SECRET_AVG"),
        "{message}"
    );
    assert_eq!(count(&pool, "network_import_runs").await, runs_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ixp_traffic_ambiguous_resolution_keeps_null_ixp_id_and_deduplicates(pool: PgPool) {
    insert_source(
        &pool,
        "TEST_IXP_TRAFFIC",
        true,
        "approved",
        true,
        Some("SYNTHETIC-IXP-CONSENT"),
        Some("2026-12-18"),
    )
    .await;
    let dup_a = insert_ixp(&pool, SOURCE_PCH, "ix:dup-a", "Duplicate IXP Name", "PL").await;
    let dup_b = insert_ixp(&pool, "OONI", "ix:dup-b", "Duplicate IXP Name", "DE").await;
    assert_ne!(dup_a, dup_b);
    let unique = insert_ixp(&pool, SOURCE_PCH, "ix:unique", "Unique IXP Name", "PL").await;
    let payload = json!({
        "rows": [
            {
                "ixp_external_id": "ix:unknown",
                "ixp_name": "Duplicate IXP Name",
                "metric": "TRAFFIC_GBPS_AVG",
                "period_start": "2026-12-01",
                "period_end": "2026-12-02",
                "value": 10.5,
                "sample_kind": "PUBLIC_STATS",
                "unit": "Gbps"
            },
            {
                "ixp_external_id": "ix:unknown-2",
                "ixp_name": "Unique IXP Name",
                "metric": "TRAFFIC_GBPS_AVG",
                "period_start": "2026-12-01",
                "period_end": "2026-12-02",
                "value": 11.5,
                "sample_kind": "PUBLIC_STATS",
                "unit": "Gbps"
            },
            {
                "ixp_external_id": "ix:unknown-2",
                "ixp_name": "Unique IXP Name",
                "metric": "TRAFFIC_GBPS_AVG",
                "period_start": "2026-12-01",
                "period_end": "2026-12-02",
                "value": 11.5,
                "sample_kind": "PUBLIC_STATS",
                "unit": "Gbps"
            }
        ]
    });
    let summary = import_ixp_traffic(
        &pool,
        options(
            "TEST_IXP_TRAFFIC",
            IxpTrafficImportFormat::Json,
            "ixp-ambiguous",
            None,
            false,
        ),
        &serde_json::to_vec(&payload).unwrap(),
    )
    .await
    .expect("ambiguous resolution import");
    assert_eq!(summary.accepted, 2);
    assert_eq!(summary.skipped, 1);
    let rows: Vec<(Option<i64>, String)> = sqlx::query_as(
        "SELECT ixp_id, ixp_external_id FROM network_ixp_traffic_samples
         WHERE source_key = 'TEST_IXP_TRAFFIC' ORDER BY ixp_external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, None, "ambiguous name keeps ixp_id NULL");
    assert_eq!(rows[0].1, "ix:unknown");
    assert_eq!(rows[1].0, Some(unique));
    assert_eq!(rows[1].1, "ix:unknown-2");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pch_directory_import_upserts_ixps_soft_deletes_and_audits(pool: PgPool) {
    let _warsaw_city = insert_city(&pool, "geonames:756135", "Warszawa", "PL").await;
    let berlin_city = insert_city(&pool, "seed:berlin", "Berlin", "DE").await;
    let _krakow_city = insert_city(&pool, "seed:krakow", "Kraków", "PL").await;
    let untouched_before = untouched_counts(&pool).await;

    let csv = fixture("pch_directory.csv");
    let summary = import_ixp_traffic(
        &pool,
        options(
            SOURCE_PCH,
            IxpTrafficImportFormat::DirectoryCsv,
            "pch-directory",
            Some("2026-12-18"),
            false,
        ),
        &csv,
    )
    .await
    .expect("pch directory import");
    assert_eq!(summary.accepted, 3);
    assert_eq!(summary.rejected, 0);
    assert_eq!(summary.skipped, 1, "US out-of-scope row is skipped");
    assert_eq!(summary.deactivated, 0);

    type Row = (
        String,
        String,
        String,
        Option<String>,
        Option<i64>,
        Option<String>,
        Option<String>,
        String,
        Option<i32>,
        bool,
        String,
        Option<f64>,
        Option<f64>,
        Option<i32>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT external_id, name, status, country_code::text, city_id,
                city_name, location_precision, source_key, net_count, active,
                COALESCE(ST_SRID(location::geometry)::text, ''),
                ST_Y(location::geometry), ST_X(location::geometry), fac_count
         FROM network_ixps WHERE source_key = 'PCH_IXP_DIRECTORY'
         ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 3);
    let one = &rows[0];
    assert_eq!(one.0, "id-1");
    assert_eq!(one.1, "Synthetic Warsaw IXP");
    assert_eq!(one.2, "ACTIVE");
    assert_eq!(one.3.as_deref(), Some("PL"));
    assert!(one.4.is_some(), "city resolves by name+country");
    assert_eq!(one.5.as_deref(), Some("Warszawa"));
    assert_eq!(one.6.as_deref(), Some("EXACT_PUBLIC"));
    assert_eq!(one.7, SOURCE_PCH);
    assert_eq!(one.8, Some(12));
    assert!(one.9);
    assert_eq!(one.10, "4326");
    assert!((one.11.unwrap() - 52.2297).abs() < 1e-6);
    assert!((one.12.unwrap() - 21.0122).abs() < 1e-6);
    assert_eq!(one.13, None);

    let two = &rows[1];
    assert_eq!(two.0, "id-2");
    assert_eq!(two.2, "PLANNED");
    assert_eq!(two.3.as_deref(), Some("DE"));
    assert_eq!(two.4, Some(berlin_city));
    assert_eq!(two.6.as_deref(), Some("CITY"));
    assert_eq!(two.8, Some(5));
    assert_eq!(two.10, "");
    assert_eq!(two.11, None);
    assert_eq!(two.12, None);

    let four = &rows[2];
    assert_eq!(four.0, "id-4");
    assert_eq!(four.2, "DECOMMISSIONED");
    assert_eq!(four.6.as_deref(), Some("CITY"));
    assert_eq!(four.8, Some(3));
    assert_eq!(four.10, "");
    assert_eq!(
        four.11, None,
        "out-of-range coordinates produce NULL location"
    );
    assert_eq!(four.12, None);

    let audit: (
        String,
        String,
        Option<String>,
        Option<String>,
        Value,
        String,
    ) = sqlx::query_as(
        "SELECT import_kind, dataset_name, dataset_version, file_sha256::text,
                record_counts, status
         FROM network_import_runs WHERE source_key = 'PCH_IXP_DIRECTORY'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit.0, "FACILITIES");
    assert_eq!(audit.1, "pch-directory");
    assert_eq!(audit.2.as_deref(), Some("2026-12-18"));
    assert_eq!(audit.3.as_deref(), Some(sha256_hex(&csv).as_str()));
    assert_eq!(audit.4, json!({"accepted": 3, "rejected": 0, "skipped": 1}));
    assert_eq!(audit.5, "SUCCEEDED");

    let debug_text: String = sqlx::query_scalar(
        "SELECT coalesce(string_agg(concat_ws('|', external_id, name, city_name, status), ';'), '')
         FROM network_ixps WHERE source_key = 'PCH_IXP_DIRECTORY'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    for forbidden in ["IGNORED_TRAF", "IGNORED_AVG", "https://example.invalid"] {
        assert!(!debug_text.contains(forbidden), "{debug_text}");
    }
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = 'network_ixps'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    for column in &columns {
        let lower = column.to_ascii_lowercase();
        for forbidden in ["url", "rank", "raw", "email", "phone", "contact", "traf"] {
            assert!(
                !lower.contains(forbidden),
                "network_ixps.{column} exposes forbidden {forbidden}"
            );
        }
    }
    assert_eq!(untouched_counts(&pool).await, untouched_before);

    sqlx::query(
        "INSERT INTO network_ixps
             (source_key, external_id, name, country_code, location_precision, status,
              fetched_at, active)
         VALUES ('PCH_IXP_DIRECTORY', 'id-old', 'Old IXP', 'PL', 'UNKNOWN', 'UNKNOWN',
                 now() - interval '1 day', true)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let first_fetched: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_ixps WHERE source_key = 'PCH_IXP_DIRECTORY'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let json_bytes = fixture("pch_directory.json");
    let summary = import_ixp_traffic(
        &pool,
        options(
            SOURCE_PCH,
            IxpTrafficImportFormat::DirectoryJson,
            "pch-directory-json",
            None,
            false,
        ),
        &json_bytes,
    )
    .await
    .expect("pch directory json import");
    assert_eq!(summary.accepted, 3);
    assert_eq!(summary.skipped, 0);
    assert_eq!(summary.deactivated, 1, "old PCH row soft-deleted");
    let active_pch: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_ixps WHERE source_key = 'PCH_IXP_DIRECTORY' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(active_pch, 3);
    let inactive_old: bool = sqlx::query_scalar(
        "SELECT active FROM network_ixps
         WHERE source_key = 'PCH_IXP_DIRECTORY' AND external_id = 'id-old'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!inactive_old);
    let second_fetched: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT max(fetched_at) FROM network_ixps
         WHERE source_key = 'PCH_IXP_DIRECTORY' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(second_fetched > first_fetched);
    let last_run: (String, Option<String>, Value) = sqlx::query_as(
        "SELECT import_kind, file_sha256::text, record_counts
         FROM network_import_runs WHERE source_key = 'PCH_IXP_DIRECTORY'
         ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(last_run.0, "FACILITIES");
    assert_eq!(
        last_run.1.as_deref(),
        Some(sha256_hex(&json_bytes).as_str())
    );
    assert_eq!(
        last_run.2,
        json!({"accepted": 3, "rejected": 0, "skipped": 0})
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pch_directory_dry_run_gate_and_format_rules(pool: PgPool) {
    let csv = fixture("pch_directory.csv");
    let json_bytes = fixture("pch_directory.json");
    let dry = import_ixp_traffic(
        &pool,
        options(
            SOURCE_PCH,
            IxpTrafficImportFormat::DirectoryCsv,
            "pch-dry",
            None,
            true,
        ),
        &csv,
    )
    .await
    .expect("pch directory dry run");
    assert_eq!(dry.accepted, 3);
    assert_eq!(dry.skipped, 1);
    assert_eq!(count(&pool, "network_ixps").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);

    let error = import_ixp_traffic(
        &pool,
        options(
            SOURCE_IXP_OPTIONAL,
            IxpTrafficImportFormat::DirectoryCsv,
            "not-pch",
            None,
            true,
        ),
        &csv,
    )
    .await
    .expect_err("directory mode requires PCH source");
    assert!(error.to_string().contains("PCH_IXP_DIRECTORY"), "{error}");
    let error = import_ixp_traffic(
        &pool,
        options(
            SOURCE_PCH,
            IxpTrafficImportFormat::Csv,
            "pch-csv-wrong-format",
            None,
            false,
        ),
        &json_bytes,
    )
    .await
    .expect_err("csv format on directory JSON must fail");
    assert!(!error.to_string().is_empty());

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'PCH_IXP_DIRECTORY'")
        .execute(&pool)
        .await
        .unwrap();
    let dry_disabled = import_ixp_traffic(
        &pool,
        options(
            SOURCE_PCH,
            IxpTrafficImportFormat::DirectoryCsv,
            "pch-dry-disabled",
            None,
            true,
        ),
        &csv,
    )
    .await
    .expect("dry run allowed for disabled existing source");
    assert_eq!(dry_disabled.accepted, 3);
    let error = import_ixp_traffic(
        &pool,
        options(
            SOURCE_PCH,
            IxpTrafficImportFormat::DirectoryCsv,
            "pch-disabled",
            None,
            false,
        ),
        &csv,
    )
    .await
    .expect_err("disabled PCH write blocked");
    assert_eq!(error.to_string(), "source gate blocked: PCH_IXP_DIRECTORY");
    assert_eq!(count(&pool, "network_ixps").await, 0);
    assert_eq!(count(&pool, "network_import_runs").await, 0);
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
async fn ixp_cli_traffic_directory_gate_and_validation(pool: PgPool) {
    let database_url = test_database_url(&pool).await;
    let binary = env!("CARGO_BIN_EXE_network-ixp-traffic-import");
    let pch_traffic = fixture_path("pch_traffic.csv");
    let pch_directory = fixture_path("pch_directory.csv");
    let pch_directory_json = fixture_path("pch_directory.json");
    let samples = fixture_path("samples.csv");

    let dry = std::process::Command::new(binary)
        .args([
            "--source",
            "PCH_IXP_DIRECTORY",
            "--format",
            "csv",
            "--file",
            pch_traffic.to_str().unwrap(),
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
    assert_eq!(summary["accepted"], 2);
    assert_eq!(count(&pool, "network_ixp_traffic_samples").await, 0);

    let write = std::process::Command::new(binary)
        .args([
            "--source",
            "PCH_IXP_DIRECTORY",
            "--format",
            "csv",
            "--file",
            pch_traffic.to_str().unwrap(),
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
    assert_eq!(summary["accepted"], 2);
    assert_eq!(count(&pool, "network_ixp_traffic_samples_active").await, 2);
    assert_eq!(count(&pool, "network_import_runs").await, 1);

    let pending = std::process::Command::new(binary)
        .args([
            "--source",
            "IXP_TRAFFIC_OPTIONAL",
            "--format",
            "csv",
            "--file",
            samples.to_str().unwrap(),
            "--dataset-name",
            "cli-pending",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert_eq!(pending.status.code(), Some(1));
    assert!(pending.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&pending.stderr)
            .contains("source gate blocked: IXP_TRAFFIC_OPTIONAL"),
        "{}",
        String::from_utf8_lossy(&pending.stderr)
    );

    let dir = tempfile::tempdir().unwrap();
    let bad_unit_path = dir.path().join("bad_unit.csv");
    std::fs::write(
        &bad_unit_path,
        traffic_csv(&["ix:pl-waw,,TRAFFIC_GBPS_AVG,2026-12-01,2026-12-02,12.5,PUBLIC_STATS,bytes"]),
    )
    .unwrap();
    let bad = std::process::Command::new(binary)
        .args([
            "--source",
            "PCH_IXP_DIRECTORY",
            "--format",
            "csv",
            "--file",
            bad_unit_path.to_str().unwrap(),
            "--dataset-name",
            "cli-bad-unit",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(1));
    assert!(bad.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(
        stderr.contains("invalid_unit") || stderr.contains("unverified_unit"),
        "{stderr}"
    );
    assert_eq!(count(&pool, "network_import_runs").await, 1);

    let directory_dry = std::process::Command::new(binary)
        .args([
            "--source",
            "PCH_IXP_DIRECTORY",
            "--format",
            "directory-json",
            "--file",
            pch_directory_json.to_str().unwrap(),
            "--dataset-name",
            "cli-dir-dry",
            "--dry-run",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert!(
        directory_dry.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&directory_dry.stderr)
    );
    let summary: Value = serde_json::from_slice(&directory_dry.stdout).unwrap();
    assert_eq!(summary["accepted"], 3);
    assert_eq!(count(&pool, "network_ixps").await, 0);

    let directory_write = std::process::Command::new(binary)
        .args([
            "--source",
            "PCH_IXP_DIRECTORY",
            "--format",
            "directory-csv",
            "--file",
            pch_directory.to_str().unwrap(),
            "--dataset-name",
            "cli-dir-write",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert!(
        directory_write.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&directory_write.stderr)
    );
    let summary: Value = serde_json::from_slice(&directory_write.stdout).unwrap();
    assert_eq!(summary["accepted"], 3);
    assert_eq!(summary["skipped"], 1);
    assert_eq!(count(&pool, "network_ixps_active").await, 3);
    assert_eq!(count(&pool, "network_import_runs").await, 2);
    let kinds: Vec<String> = sqlx::query_scalar(
        "SELECT import_kind FROM network_import_runs
         WHERE source_key = 'PCH_IXP_DIRECTORY' ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(kinds, vec!["METRICS".to_string(), "FACILITIES".to_string()]);
}
