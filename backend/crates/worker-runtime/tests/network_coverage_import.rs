//! Parser, CLI, and database tests for the offline `network-coverage-import` CLI.
//!
//! Run database tests with a local PostGIS database:
//! `set -a; . ./.env; set +a; cargo test -p worker-runtime --test network_coverage_import -- --ignored --test-threads=1`

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use worker_runtime::network_coverage::{
    CoverageFormat, CoverageImportOptions, CoverageStatRow, import_coverage,
    import_coverage_with_source_bytes, parse_coverage_areas_geojson, parse_coverage_csv,
    parse_coverage_json,
};
use worker_runtime::network_refs::ImportIssue;

const PACKS: [(&str, &str, &str, usize, usize); 4] = [
    ("ARCEP_COVERAGE", "FR", "fr_stats.csv", 4, 2),
    ("OFCOM_CONNECTED_NATIONS", "GB", "uk_stats.csv", 3, 1),
    ("RTR_BROADBAND_ATLAS", "AT", "at_stats.csv", 3, 2),
    ("ANACOM_COVERAGE", "PT", "pt_stats.csv", 3, 1),
];

const UNRELATED_TABLES: &[&str] = &[
    "network_sites",
    "stations",
    "network_routes",
    "network_route_segments",
    "network_landing_points",
    "network_facilities",
    "network_outage_events",
    "network_network_metrics",
    "network_asns",
    "network_prefixes",
    "network_peering_edges",
    "network_routing_observations",
    "network_ixp_traffic_samples",
    "network_country_bandwidth",
    "network_performance_samples",
    "network_cities",
    "network_operators",
    "network_ixps",
    "network_facility_energy",
    "network_facility_context",
    "network_watchlist",
    "network_curation_rules",
    "network_city_external_refs",
];

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/coverage")
        .join(name)
}

fn fixture(name: &str) -> Vec<u8> {
    let path = fixture_path(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn codes(issues: &[ImportIssue]) -> Vec<&str> {
    issues.iter().map(|issue| issue.code.as_str()).collect()
}

fn assert_no_secret_text(text: &str, secrets: &[&str]) {
    for secret in secrets {
        assert!(
            !text.contains(secret),
            "sensitive/raw input leaked into output: {secret}"
        );
    }
}

fn csv(rows: &[&str]) -> Vec<u8> {
    let mut text =
        "unit_code,unit_name,level,technology,metric,value,unit,period_date,geography_type\n"
            .to_string();
    for row in rows {
        text.push_str(row);
        text.push('\n');
    }
    text.into_bytes()
}

fn coverage_options<'a>(
    source_key: &'a str,
    format: CoverageFormat,
    areas_geojson: Option<&'a Path>,
    dataset_name: &'a str,
    dataset_version: Option<&'a str>,
    dry_run: bool,
) -> CoverageImportOptions<'a> {
    CoverageImportOptions {
        source_key,
        format,
        areas_geojson,
        dataset_name,
        dataset_version,
        dry_run,
    }
}

#[allow(clippy::too_many_arguments)]
fn row(
    unit_code: &str,
    unit_name: &str,
    level: &str,
    technology: &str,
    metric: &str,
    value: f64,
    unit: &str,
    period_date: &str,
    geography_type: &str,
) -> CoverageStatRow {
    CoverageStatRow {
        unit_code: unit_code.to_string(),
        unit_name: unit_name.to_string(),
        level: level.to_string(),
        technology: technology.to_string(),
        metric: metric.to_string(),
        value,
        unit: unit.to_string(),
        period_date: NaiveDate::parse_from_str(period_date, "%Y-%m-%d").unwrap(),
        geography_type: geography_type.to_string(),
    }
}

#[test]
fn parses_all_four_synthetic_csv_fixtures_and_manifest() {
    let manifest: Value = serde_json::from_slice(&fixture("manifest.json")).expect("manifest");
    assert_eq!(manifest["synthetic"], true);
    let manifest_packs = manifest["packs"].as_array().expect("manifest packs");
    assert_eq!(manifest_packs.len(), 4);
    assert_eq!(manifest["areas"], "areas.geojson");

    for (index, (source_key, country_code, file, row_count, unit_count)) in
        PACKS.into_iter().enumerate()
    {
        let entry = &manifest_packs[index];
        assert_eq!(entry["source_key"], source_key);
        assert_eq!(entry["country_code"], country_code);
        assert_eq!(entry["file"], file);
        assert_eq!(
            entry["dataset_version"], "2026-Q3-synthetic",
            "{source_key}"
        );

        let bytes = fixture(file);
        let (rows, issues) = parse_coverage_csv(&bytes).expect("parse csv fixture");
        assert!(issues.is_empty(), "{source_key}: {issues:?}");
        assert_eq!(rows.len(), row_count, "{source_key}");
        assert_eq!(
            rows.iter()
                .map(|row| (row.unit_code.as_str(), row.level.as_str()))
                .collect::<HashSet<_>>()
                .len(),
            unit_count,
            "{source_key}"
        );
        for parsed in &rows {
            assert!(!parsed.unit_code.trim().is_empty());
            assert!(!parsed.unit_name.trim().is_empty());
            assert!(
                ["COUNTRY", "NUTS", "LAU", "MUNICIPALITY"].contains(&parsed.level.as_str()),
                "{source_key}"
            );
            assert!(parsed.value.is_finite() && parsed.value >= 0.0);
            assert!(
                (2015..=2100).contains(
                    &parsed
                        .period_date
                        .format("%Y")
                        .to_string()
                        .parse::<i32>()
                        .unwrap()
                )
            );
        }
    }

    let (fr_rows, _) = parse_coverage_csv(&fixture("fr_stats.csv")).unwrap();
    assert_eq!(fr_rows[0].unit_code, "FR-SYN-0001");
    assert_eq!(fr_rows[0].unit_name, "Testbourg");
    assert_eq!(fr_rows[0].technology, "FTTH");
    assert_eq!(fr_rows[0].metric, "COVERAGE_PCT");
    assert_eq!(fr_rows[0].value, 72.5);
    assert_eq!(fr_rows[0].unit, "percent");
    assert_eq!(
        fr_rows[0].period_date,
        NaiveDate::from_ymd_opt(2026, 9, 30).unwrap()
    );
    assert_eq!(fr_rows[0].geography_type, "PREMISES");
    assert_eq!(fr_rows[2].geography_type, "OUTDOOR");
    assert_eq!(fr_rows[3].metric, "MAX_DOWNLOAD_MBPS");
    assert_eq!(fr_rows[3].unit, "Mbps");

    let (uk_rows, _) = parse_coverage_csv(&fixture("uk_stats.csv")).unwrap();
    assert_eq!(uk_rows[0].unit_name, "Testburg");
    assert_eq!(uk_rows[1].metric, "TAKEUP_PCT");
    assert_eq!(uk_rows[2].technology, "5G_SA");
    assert_eq!(uk_rows[2].geography_type, "INDOOR");

    let (at_rows, _) = parse_coverage_csv(&fixture("at_stats.csv")).unwrap();
    assert_eq!(at_rows[2].level, "COUNTRY");
    assert_eq!(at_rows[2].metric, "MEDIAN_DOWNLOAD_MBPS");

    let (pt_rows, _) = parse_coverage_csv(&fixture("pt_stats.csv")).unwrap();
    assert_eq!(pt_rows[0].unit_name, "Testópolis");
    assert_eq!(pt_rows[0].technology, "HFC");
}

#[test]
fn parses_json_rows_with_default_geography_type_and_rejects_bad_shapes() {
    let payload = json!({
        "rows": [
            {
                "unit_code": "FR-SYN-0001",
                "unit_name": "Testbourg",
                "level": "lau",
                "technology": "ftth",
                "metric": "coverage_pct",
                "value": 72.5,
                "unit": "percent",
                "period_date": "2026-09-30"
            },
            {
                "unit_code": "FR-SYN-0001",
                "unit_name": "Testbourg",
                "level": "LAU",
                "technology": "4G",
                "metric": "COVERAGE_PCT",
                "value": "88",
                "unit": "percent",
                "period_date": "2026-09-30",
                "geography_type": "outdoor"
            }
        ]
    });
    let (rows, issues) =
        parse_coverage_json(&serde_json::to_vec(&payload).unwrap()).expect("parse json");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].level, "LAU");
    assert_eq!(rows[0].technology, "FTTH");
    assert_eq!(rows[0].metric, "COVERAGE_PCT");
    assert_eq!(rows[0].geography_type, "PREMISES");
    assert_eq!(rows[1].value, 88.0);
    assert_eq!(rows[1].geography_type, "OUTDOOR");

    let table = b"unit_code,unit_name,level,technology,metric,value,unit,period_date,geography_type\nFR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,1,percent,2026-09-30,PREMISES\n";
    let (from_csv, _) = parse_coverage_csv(table).unwrap();
    let canonical_json = json!({"rows": from_csv});
    let (from_json, issues) =
        parse_coverage_json(&serde_json::to_vec(&canonical_json).unwrap()).unwrap();
    assert!(issues.is_empty());
    assert_eq!(from_json, from_csv);

    let error = parse_coverage_json(b"not json SECRET_JSON_RAW").expect_err("malformed json");
    let message = error.to_string();
    assert!(message.contains("invalid_coverage_json"), "{message}");
    assert_no_secret_text(&message, &["SECRET_JSON_RAW"]);

    for bad in [
        br#"[]"#.as_slice(),
        br#"{"meta":"SECRET_ROOT_VALUE"}"#.as_slice(),
        br#"{"rows":"SECRET_NOT_ROWS"}"#.as_slice(),
    ] {
        let error = parse_coverage_json(bad).expect_err("bad json shape");
        assert_no_secret_text(
            &error.to_string(),
            &["SECRET_ROOT_VALUE", "SECRET_NOT_ROWS"],
        );
    }

    let unexpected = json!({"rows": [{
        "unit_code": "FR-SYN-0001",
        "unit_name": "Testbourg",
        "level": "LAU",
        "technology": "FTTH",
        "metric": "COVERAGE_PCT",
        "value": 1,
        "unit": "percent",
        "period_date": "2026-09-30",
        "unexpected_secret": "SECRET_UNEXPECTED_VALUE"
    }]});
    let error =
        parse_coverage_json(&serde_json::to_vec(&unexpected).unwrap()).expect_err("unexpected");
    assert!(error.to_string().contains("unexpected_field"), "{error}");
    assert_no_secret_text(&error.to_string(), &["SECRET_UNEXPECTED_VALUE"]);
}

#[test]
fn json_rows_report_invalid_fields_without_echoing_values() {
    let bad_rows = json!({
        "rows": [
            {
                "unit_code": "FR-SYN-0001",
                "unit_name": "Testbourg",
                "level": "SECRET_BAD_LEVEL",
                "technology": "FTTH",
                "metric": "COVERAGE_PCT",
                "value": 1,
                "unit": "percent",
                "period_date": "2026-09-30"
            },
            {
                "unit_code": "FR-SYN-0001",
                "unit_name": "SECRET_BAD_METRIC_NAME",
                "level": "LAU",
                "technology": "FTTH",
                "metric": "COVERAGE_PCT",
                "value": 101,
                "unit": "percent",
                "period_date": "2026-09-30"
            },
            {
                "unit_code": "FR-SYN-0001",
                "unit_name": "Testbourg",
                "level": "LAU",
                "technology": "FTTH",
                "metric": "COVERAGE_PCT",
                "value": 1,
                "unit": "percent",
                "period_date": "2014-12-31"
            },
            {
                "unit_code": "FR-SYN-0001",
                "unit_name": "Testbourg",
                "level": "LAU",
                "technology": "FTTH",
                "metric": "COVERAGE_PCT",
                "value": 1,
                "unit": "percent",
                "period_date": "2026-09-30",
                "geography_type": "ADDRESS"
            },
            {
                "unit_code": "FR-SYN-0001",
                "unit_name": "Testbourg",
                "level": "LAU",
                "technology": "FTTH",
                "metric": "COVERAGE_PCT",
                "unit": "percent",
                "period_date": "2026-09-30"
            },
            "not-an-object"
        ]
    });
    let (rows, issues) =
        parse_coverage_json(&serde_json::to_vec(&bad_rows).unwrap()).expect("row issues");
    assert!(rows.is_empty());
    let found = codes(&issues);
    for expected in [
        "invalid_level",
        "invalid_value",
        "invalid_period_date",
        "invalid_geography_type",
        "invalid_row",
    ] {
        assert!(found.contains(&expected), "missing {expected}: {issues:?}");
    }
    let serialized = serde_json::to_string(&issues).unwrap();
    assert_no_secret_text(
        &serialized,
        &[
            "SECRET_BAD_LEVEL",
            "SECRET_BAD_METRIC_NAME",
            "2014-12-31",
            "ADDRESS",
        ],
    );
}

#[test]
fn csv_rejects_forbidden_pii_columns_without_echoing_values() {
    let header_columns =
        "unit_code,unit_name,level,technology,metric,value,unit,period_date,geography_type";
    let forbidden_columns = [
        "postcode",
        "postcode_outward",
        "address",
        "address1",
        "latitude",
        "longitude",
        "lat",
        "lon",
        "email",
        "phone",
        "operator_customer",
        "operator_customer_name",
        "raw",
        "raw_payload",
        "contact",
        "contact_email",
    ];
    for forbidden in forbidden_columns {
        let header = format!("{header_columns},{forbidden}\n");
        let body = format!(
            "FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES,SECRET-{forbidden}-VALUE\n"
        );
        let error = parse_coverage_csv(format!("{header}{body}").as_bytes())
            .expect_err("forbidden column must reject file");
        let message = error.to_string();
        assert!(
            message.contains("forbidden_pii_field"),
            "{forbidden}: {message}"
        );
        assert_no_secret_text(&message, &[&format!("SECRET-{forbidden}-VALUE")]);
        assert!(!message.contains(&format!("SECRET-{forbidden}-VALUE")));
    }

    let generic_name = format!(
        "{header_columns},name\nFR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES,SECRET_NAME_VALUE\n"
    );
    let error = parse_coverage_csv(generic_name.as_bytes())
        .expect_err("generic name column is outside the contract");
    assert!(error.to_string().contains("unexpected_column"), "{error}");
    assert_no_secret_text(&error.to_string(), &["SECRET_NAME_VALUE"]);

    let unit_name_ok =
        csv(&["FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES"]);
    let (rows, issues) = parse_coverage_csv(&unit_name_ok).expect("unit_name is allowed");
    assert!(issues.is_empty());
    assert_eq!(rows.len(), 1);

    let json_forbidden = json!({
        "rows": [{
            "unit_code": "FR-SYN-0001",
            "unit_name": "Testbourg",
            "level": "LAU",
            "technology": "FTTH",
            "metric": "COVERAGE_PCT",
            "value": 50,
            "unit": "percent",
            "period_date": "2026-09-30",
            "postcode": "SECRET_POSTCODE_VALUE"
        }]
    });
    let error = parse_coverage_json(&serde_json::to_vec(&json_forbidden).unwrap())
        .expect_err("forbidden json key");
    assert!(error.to_string().contains("forbidden_pii_field"), "{error}");
    assert_no_secret_text(&error.to_string(), &["SECRET_POSTCODE_VALUE"]);
}

#[test]
fn csv_header_errors_and_row_keys_are_strict() {
    let missing = b"unit_code,unit_name,level,technology,metric,value,unit,period_date\nFR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30\n";
    let error = parse_coverage_csv(missing).expect_err("missing geology column");
    assert!(error.to_string().contains("missing_csv_column"), "{error}");

    let unexpected = b"unit_code,unit_name,level,technology,metric,value,unit,period_date,geography_type,notes\nFR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES,SECRET_NOTES\n";
    let error = parse_coverage_csv(unexpected).expect_err("unexpected column");
    assert!(error.to_string().contains("unexpected_column"), "{error}");
    assert_no_secret_text(&error.to_string(), &["SECRET_NOTES"]);

    let duplicate = b"unit_code,unit_name,level,technology,metric,value,unit,period_date,geography_type,unit_code\n";
    let error = parse_coverage_csv(duplicate).expect_err("duplicate column");
    assert!(error.to_string().contains("duplicate_column"), "{error}");

    let error = parse_coverage_csv(b"").expect_err("empty input");
    assert!(!error.to_string().is_empty());

    let bad_row = csv(&["FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30"]);
    let (rows, issues) = parse_coverage_csv(&bad_row).expect("wrong column count is row issue");
    assert!(rows.is_empty());
    assert!(codes(&issues).contains(&"invalid_csv_row"), "{issues:?}");
}

#[test]
fn csv_validates_all_allowlists_metric_unit_ranges_and_dates() {
    let cases: &[(&str, &str)] = &[
        (
            ",Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES",
            "invalid_unit_code",
        ),
        (
            "FR-SYN-0001,,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES",
            "invalid_unit_name",
        ),
        (
            "FR-SYN-0001,Testbourg,REGION,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES",
            "invalid_level",
        ),
        (
            "FR-SYN-0001,Testbourg,LAU,SATELLITE,COVERAGE_PCT,50,percent,2026-09-30,PREMISES",
            "invalid_technology",
        ),
        (
            "FR-SYN-0001,Testbourg,LAU,FTTH,SPEED,50,percent,2026-09-30,PREMISES",
            "invalid_metric",
        ),
        (
            "FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,ratio,2026-09-30,PREMISES",
            "invalid_unit",
        ),
        (
            "FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,premises,2026-09-30,PREMISES",
            "invalid_unit",
        ),
        (
            "FR-SYN-0001,Testbourg,LAU,FTTH,PREMISES_COVERED,50,percent,2026-09-30,PREMISES",
            "invalid_unit",
        ),
        (
            "FR-SYN-0001,Testbourg,LAU,FTTH,MAX_DOWNLOAD_MBPS,50,percent,2026-09-30,PREMISES",
            "invalid_unit",
        ),
        (
            "FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,-1,percent,2026-09-30,PREMISES",
            "invalid_value",
        ),
        (
            "FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,100.5,percent,2026-09-30,PREMISES",
            "invalid_value",
        ),
        (
            "FR-SYN-0001,Testbourg,LAU,FTTH,TAKEUP_PCT,101,percent,2026-09-30,PREMISES",
            "invalid_value",
        ),
        (
            "FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,NaN,percent,2026-09-30,PREMISES",
            "invalid_value",
        ),
        (
            "FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,inf,percent,2026-09-30,PREMISES",
            "invalid_value",
        ),
        (
            "FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,not-number,percent,2026-09-30,PREMISES",
            "invalid_value",
        ),
        (
            "FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2014-12-31,PREMISES",
            "invalid_period_date",
        ),
        (
            "FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2101-01-01,PREMISES",
            "invalid_period_date",
        ),
        (
            "FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-02-30,PREMISES",
            "invalid_period_date",
        ),
        (
            "FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,ADDRESS",
            "invalid_geography_type",
        ),
    ];
    for (line, expected) in cases {
        let (rows, issues) = parse_coverage_csv(&csv(&[line])).expect("row issue");
        assert!(rows.is_empty(), "{line}");
        assert!(
            codes(&issues).contains(expected),
            "{line}: expected {expected}, got {issues:?}"
        );
        let text = serde_json::to_string(&issues).unwrap();
        assert_no_secret_text(
            &text,
            &[
                "not-number",
                "2014-12-31",
                "2101-01-01",
                "2026-02-30",
                "ADDRESS",
            ],
        );
        assert!(!text.contains("SATELLITE"));
    }

    let long_code = "A".repeat(101);
    let long_name = "B".repeat(201);
    let long_code_csv =
        format!("{long_code},Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES");
    let (rows, issues) = parse_coverage_csv(&csv(&[long_code_csv.as_str()])).unwrap();
    assert!(rows.is_empty());
    assert!(codes(&issues).contains(&"invalid_unit_code"));

    let long_name_csv =
        format!("FR-SYN-0001,{long_name},LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES");
    let (rows, issues) = parse_coverage_csv(&csv(&[long_name_csv.as_str()])).unwrap();
    assert!(rows.is_empty());
    assert!(codes(&issues).contains(&"invalid_unit_name"));

    let mut valid = Vec::new();
    for (metric, value, unit) in [
        ("COVERAGE_PCT", "0", "percent"),
        ("TAKEUP_PCT", "100", "percent"),
        ("PREMISES_COVERED", "0", "premises"),
        ("PREMISES_TOTAL", "2500", "premises"),
        ("MAX_DOWNLOAD_MBPS", "1000.5", "Mbps"),
        ("MEDIAN_DOWNLOAD_MBPS", "245.5", "Mbps"),
    ] {
        valid.push(format!(
            "FR-SYN-0001,Testbourg,LAU,FTTH,{metric},{value},{unit},2026-09-30,PREMISES"
        ));
    }
    valid.push(
        "FR-SYN-0002,Testbourg Nord,MUNICIPALITY,GIGABIT,COVERAGE_PCT,50,percent,2015-01-01,INDOOR"
            .to_string(),
    );
    let lines: Vec<&str> = valid.iter().map(String::as_str).collect();
    let (rows, issues) = parse_coverage_csv(&csv(&lines)).unwrap();
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(rows.len(), 7);
    assert!(rows.iter().all(|row| row.period_date.year() >= 2015));
}

#[test]
fn parses_areas_geojson_and_surfaces_invalid_geometry_safely() {
    let bytes = fixture("areas.geojson");
    let areas = parse_coverage_areas_geojson(&bytes).expect("areas fixture");
    assert_eq!(areas.len(), 4);
    let codes: Vec<(&str, &str, &str)> = areas
        .iter()
        .map(|(unit_code, unit_name, level, _)| {
            (unit_code.as_str(), unit_name.as_str(), level.as_str())
        })
        .collect();
    assert_eq!(
        codes,
        vec![
            ("FR-SYN-0001", "Testbourg", "LAU"),
            ("GB-SYN-0001", "Testburg", "LAU"),
            ("AT-SYN-0001", "Testtal", "LAU"),
            ("PT-SYN-0001", "Testópolis", "LAU"),
        ]
    );
    let first: Value = serde_json::from_str(&areas[0].3).unwrap();
    assert_eq!(first["type"], "Polygon");
    let second: Value = serde_json::from_str(&areas[1].3).unwrap();
    assert_eq!(second["type"], "MultiPolygon");

    for bad in [
        b"not json SECRET_AREA_RAW".as_slice(),
        br#"{"type":"FeatureCollection","features":"SECRET_FEATURES"}"#.as_slice(),
        br#"{"type":"Polygon","features":[]}"#.as_slice(),
    ] {
        let error = parse_coverage_areas_geojson(bad).expect_err("bad root");
        assert_no_secret_text(&error.to_string(), &["SECRET_AREA_RAW", "SECRET_FEATURES"]);
    }

    let valid_props = json!({"unit_code": "FR-SYN-0001", "unit_name": "Testbourg", "level": "LAU"});
    let invalid_geometries: Vec<Value> = vec![
        json!({"type": "Point", "coordinates": [0, 0]}),
        json!({"type": "Polygon", "coordinates": []}),
        json!({"type": "Polygon", "coordinates": [[[0, 0], [1, 0], [1, 1], [0, 1]]]}),
        json!({"type": "Polygon", "coordinates": [[[0, 0], [1, 0], [1, 1], [0, 1], [0, 0], [999, 0]]]}),
        json!({"type": "Polygon", "coordinates": [[[0, 0], [181, 0], [181, 1], [0, 0]]]}),
        json!({"type": "MultiPolygon", "coordinates": []}),
        json!({"type": "Polygon", "coordinates": "SECRET_COORDS"}),
    ];
    for geometry in invalid_geometries {
        let payload = json!({
            "type": "FeatureCollection",
            "features": [{
                "type": "Feature",
                "properties": valid_props,
                "geometry": geometry
            }]
        });
        let error = parse_coverage_areas_geojson(&serde_json::to_vec(&payload).unwrap())
            .expect_err("invalid geometry");
        let message = error.to_string();
        assert!(message.contains("invalid_geometry"), "{message}");
        assert_no_secret_text(&message, &["SECRET_COORDS"]);
    }

    for (properties, expected) in [
        (
            json!({"unit_name": "Testbourg", "level": "LAU"}),
            "missing_unit_code",
        ),
        (
            json!({"unit_code": "FR-SYN-0001", "unit_name": " ", "level": "LAU"}),
            "invalid_unit_name",
        ),
        (
            json!({"unit_code": "FR-SYN-0001", "unit_name": "Testbourg", "level": "REGION"}),
            "invalid_level",
        ),
    ] {
        let payload = json!({
            "type": "FeatureCollection",
            "features": [{
                "type": "Feature",
                "properties": properties,
                "geometry": {
                    "type": "Polygon",
                    "coordinates": [[[0, 0], [1, 0], [1, 1], [0, 1], [0, 0]]]
                }
            }]
        });
        let error = parse_coverage_areas_geojson(&serde_json::to_vec(&payload).unwrap())
            .expect_err("invalid properties");
        assert!(error.to_string().contains(expected), "{error}");
    }

    let forbidden = json!({
        "type": "FeatureCollection",
        "features": [{
            "type": "Feature",
            "properties": {
                "unit_code": "FR-SYN-0001",
                "unit_name": "Testbourg",
                "level": "LAU",
                "address": "SECRET_AREA_ADDRESS"
            },
            "geometry": {
                "type": "Polygon",
                "coordinates": [[[0, 0], [1, 0], [1, 1], [0, 1], [0, 0]]]
            }
        }]
    });
    let error = parse_coverage_areas_geojson(&serde_json::to_vec(&forbidden).unwrap())
        .expect_err("forbidden area property");
    assert!(error.to_string().contains("forbidden_pii_field"), "{error}");
    assert_no_secret_text(&error.to_string(), &["SECRET_AREA_ADDRESS"]);
}

#[test]
fn json_duplicate_keys_are_rejected_and_generic_area_name_is_ignored() {
    let duplicate_row = br#"{"rows":[{"unit_code":"FR-SYN-0001","unit_code":"FR-SYN-0002","unit_name":"Testbourg","level":"LAU","technology":"FTTH","metric":"COVERAGE_PCT","value":50,"unit":"percent","period_date":"2026-09-30"}]}"#;
    let error = parse_coverage_json(duplicate_row).expect_err("duplicate row key");
    assert!(error.to_string().contains("duplicate_field"), "{error}");
    assert_no_secret_text(&error.to_string(), &["FR-SYN-0002"]);

    let duplicate_root = br#"{"rows":[],"rows":[]}"#;
    let error = parse_coverage_json(duplicate_root).expect_err("duplicate root key");
    assert!(error.to_string().contains("duplicate_field"), "{error}");

    let duplicate_area = br#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"unit_code":"FR-SYN-0001","unit_code":"FR-SYN-0002","unit_name":"Testbourg","level":"LAU"},"geometry":{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,1],[0,0]]]}}]}"#;
    let error = parse_coverage_areas_geojson(duplicate_area).expect_err("duplicate area key");
    assert!(error.to_string().contains("duplicate_field"), "{error}");
    assert_no_secret_text(&error.to_string(), &["FR-SYN-0002"]);

    let named_area = json!({
        "type": "FeatureCollection",
        "features": [{
            "type": "Feature",
            "properties": {
                "unit_code": "FR-SYN-0001",
                "unit_name": "Testbourg",
                "level": "LAU",
                "name": "SECRET_BOUNDARY_NAME"
            },
            "geometry": {
                "type": "Polygon",
                "coordinates": [[[0, 0], [1, 0], [1, 1], [0, 1], [0, 0]]]
            }
        }]
    });
    let areas = parse_coverage_areas_geojson(&serde_json::to_vec(&named_area).unwrap())
        .expect("generic feature name property is ignored, not stored");
    assert_eq!(areas.len(), 1);
    assert_eq!(areas[0].0, "FR-SYN-0001");
    assert_no_secret_text(
        &serde_json::to_string(&areas).unwrap(),
        &["SECRET_BOUNDARY_NAME"],
    );
}

#[test]
fn cli_help_and_db_free_dry_run_validate_without_database() {
    let binary = env!("CARGO_BIN_EXE_network-coverage-import");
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
        "--areas",
        "--dataset-name",
        "--dataset-version",
        "--dry-run",
    ] {
        assert!(help_text.contains(expected), "missing {expected} in help");
    }

    let output = std::process::Command::new(binary)
        .args([
            "--source",
            "ARCEP_COVERAGE",
            "--format",
            "csv",
            "--file",
            fixture_path("fr_stats.csv").to_str().unwrap(),
            "--areas",
            fixture_path("areas.geojson").to_str().unwrap(),
            "--dataset-name",
            "arcep-synthetic",
            "--dataset-version",
            "2026-Q3-synthetic",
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
    assert_eq!(summary["accepted"], 4);
    assert_eq!(summary["rejected"], 0);
    assert_eq!(summary["skipped"], 0);

    let dir = tempfile::tempdir().unwrap();
    let json_path = dir.path().join("rows.json");
    let json_rows = json!({"rows": [{
        "unit_code": "AT-SYN-0001",
        "unit_name": "Testtal",
        "level": "LAU",
        "technology": "FTTH",
        "metric": "COVERAGE_PCT",
        "value": 50,
        "unit": "percent",
        "period_date": "2026-09-30"
    }]});
    std::fs::write(&json_path, serde_json::to_vec(&json_rows).unwrap()).unwrap();
    let json_dry = std::process::Command::new(binary)
        .args([
            "--source",
            "RTR_BROADBAND_ATLAS",
            "--format",
            "json",
            "--file",
            json_path.to_str().unwrap(),
            "--dataset-name",
            "rtr-synthetic",
            "--dry-run",
        ])
        .env_remove("DATABASE_URL")
        .output()
        .unwrap();
    assert!(
        json_dry.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&json_dry.stderr)
    );
    let json_summary: Value = serde_json::from_slice(&json_dry.stdout).unwrap();
    assert_eq!(json_summary["accepted"], 1);

    let forbidden_path = dir.path().join("forbidden.csv");
    std::fs::write(
        &forbidden_path,
        "unit_code,unit_name,level,technology,metric,value,unit,period_date,geography_type,postcode\nFR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES,SECRET_POSTCODE\n",
    )
    .unwrap();
    let forbidden = std::process::Command::new(binary)
        .args([
            "--source",
            "ARCEP_COVERAGE",
            "--format",
            "csv",
            "--file",
            forbidden_path.to_str().unwrap(),
            "--dataset-name",
            "forbidden",
            "--dry-run",
        ])
        .env_remove("DATABASE_URL")
        .output()
        .unwrap();
    assert_eq!(forbidden.status.code(), Some(1));
    assert!(forbidden.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&forbidden.stderr);
    assert!(stderr.contains("forbidden_pii_field"), "{stderr}");
    assert_no_secret_text(&stderr, &["SECRET_POSTCODE"]);

    let bad_areas_path = dir.path().join("bad_areas.geojson");
    std::fs::write(
        &bad_areas_path,
        br#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"unit_code":"FR-SYN-0001","unit_name":"Testbourg","level":"LAU"},"geometry":{"type":"Point","coordinates":[0,0]}}]}"#,
    )
    .unwrap();
    let bad_areas = std::process::Command::new(binary)
        .args([
            "--source",
            "ARCEP_COVERAGE",
            "--format",
            "csv",
            "--file",
            fixture_path("fr_stats.csv").to_str().unwrap(),
            "--areas",
            bad_areas_path.to_str().unwrap(),
            "--dataset-name",
            "bad-areas",
            "--dry-run",
        ])
        .env_remove("DATABASE_URL")
        .output()
        .unwrap();
    assert_eq!(bad_areas.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&bad_areas.stderr);
    assert!(stderr.contains("invalid_geometry"), "{stderr}");

    let empty_dataset = std::process::Command::new(binary)
        .args([
            "--source",
            "ARCEP_COVERAGE",
            "--format",
            "csv",
            "--file",
            fixture_path("fr_stats.csv").to_str().unwrap(),
            "--dataset-name",
            "   ",
            "--dry-run",
        ])
        .env_remove("DATABASE_URL")
        .output()
        .unwrap();
    assert_eq!(empty_dataset.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&empty_dataset.stderr).contains("dataset_name must not be empty")
    );

    let trimmed_source = std::process::Command::new(binary)
        .args([
            "--source",
            " arcep_coverage ",
            "--format",
            "csv",
            "--file",
            fixture_path("fr_stats.csv").to_str().unwrap(),
            "--dataset-name",
            "trimmed-source",
            "--dry-run",
        ])
        .env_remove("DATABASE_URL")
        .output()
        .unwrap();
    assert!(
        trimmed_source.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&trimmed_source.stderr)
    );
    let trimmed_summary: Value = serde_json::from_slice(&trimmed_source.stdout).unwrap();
    assert_eq!(trimmed_summary["accepted"], 4);

    for bad_source in [
        "NO_SUCH_COVERAGE",
        "EU_BROADBAND_COVERAGE",
        "IT_AGCOM_COVERAGE",
        "",
    ] {
        let unsupported = std::process::Command::new(binary)
            .args([
                "--source",
                bad_source,
                "--format",
                "csv",
                "--file",
                fixture_path("fr_stats.csv").to_str().unwrap(),
                "--dataset-name",
                "unsupported-source",
                "--dry-run",
            ])
            .env_remove("DATABASE_URL")
            .output()
            .unwrap();
        assert_eq!(unsupported.status.code(), Some(1), "{bad_source}");
        assert!(unsupported.stdout.is_empty(), "{bad_source}");
        let stderr = String::from_utf8_lossy(&unsupported.stderr);
        assert!(stderr.contains("source must be one of"), "{stderr}");
    }

    let duplicate_path = dir.path().join("duplicate.csv");
    std::fs::write(
        &duplicate_path,
        "unit_code,unit_name,level,technology,metric,value,unit,period_date,geography_type\n\
FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES\n\
FR-SYN-0002,Testbourg Nord,LAU,FTTH,MAX_DOWNLOAD_MBPS,300,Mbps,2026-09-30,PREMISES\n\
FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES\n",
    )
    .unwrap();
    let duplicate_dry = std::process::Command::new(binary)
        .args([
            "--source",
            "ARCEP_COVERAGE",
            "--format",
            "csv",
            "--file",
            duplicate_path.to_str().unwrap(),
            "--dataset-name",
            "duplicate-dry",
            "--dry-run",
        ])
        .env_remove("DATABASE_URL")
        .output()
        .unwrap();
    assert!(
        duplicate_dry.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&duplicate_dry.stderr)
    );
    let duplicate_summary: Value = serde_json::from_slice(&duplicate_dry.stdout).unwrap();
    assert_eq!(duplicate_summary["accepted"], 2);
    assert_eq!(duplicate_summary["skipped"], 1);
    assert_eq!(duplicate_summary["rejected"], 0);

    let mixed_path = dir.path().join("mixed.csv");
    std::fs::write(
        &mixed_path,
        "unit_code,unit_name,level,technology,metric,value,unit,period_date,geography_type\n\
FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES\n\
FR-SYN-0002,Testbourg Nord,REGION,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES\n",
    )
    .unwrap();
    let mixed_dry = std::process::Command::new(binary)
        .args([
            "--source",
            "ARCEP_COVERAGE",
            "--format",
            "csv",
            "--file",
            mixed_path.to_str().unwrap(),
            "--dataset-name",
            "mixed-dry",
            "--dry-run",
        ])
        .env_remove("DATABASE_URL")
        .output()
        .unwrap();
    assert!(
        mixed_dry.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&mixed_dry.stderr)
    );
    let mixed_summary: Value = serde_json::from_slice(&mixed_dry.stdout).unwrap();
    assert_eq!(mixed_summary["accepted"], 1);
    assert_eq!(mixed_summary["rejected"], 1);
    assert_eq!(mixed_summary["skipped"], 0);
    assert_eq!(mixed_summary["errors"][0]["code"], "invalid_level");

    for args in [
        vec![
            "--source",
            "ARCEP_COVERAGE",
            "--format",
            "xml",
            "--file",
            "/tmp/x",
            "--dataset-name",
            "x",
        ],
        vec![
            "--source",
            "ARCEP_COVERAGE",
            "--file",
            "/tmp/x",
            "--dataset-name",
            "x",
        ],
        vec![
            "--source",
            "ARCEP_COVERAGE",
            "--format",
            "csv",
            "--file",
            "/tmp/x",
        ],
    ] {
        let output = std::process::Command::new(binary)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
    }
}

async fn table_count(pool: &PgPool, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(pool)
        .await
        .unwrap_or_else(|error| panic!("count {table}: {error}"))
}

async fn coverage_counts(pool: &PgPool) -> [i64; 3] {
    [
        table_count(pool, "network_coverage_units").await,
        table_count(pool, "network_coverage_stats").await,
        table_count(pool, "network_import_runs").await,
    ]
}

async fn unrelated_counts(pool: &PgPool) -> Vec<(String, i64)> {
    let mut counts = Vec::with_capacity(UNRELATED_TABLES.len());
    for table in UNRELATED_TABLES {
        counts.push((table.to_string(), table_count(pool, table).await));
    }
    counts
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn imports_all_four_reference_packs_with_geometry_audit_and_no_other_table_changes(
    pool: PgPool,
) {
    let unrelated_before = unrelated_counts(&pool).await;
    let areas_bytes = fixture("areas.geojson");
    let areas = parse_coverage_areas_geojson(&areas_bytes).expect("areas fixture");
    assert_eq!(areas.len(), 4);
    let manifest: Value = serde_json::from_slice(&fixture("manifest.json")).unwrap();

    for (index, (source_key, country_code, file, row_count, unit_count)) in
        PACKS.into_iter().enumerate()
    {
        let bytes = fixture(file);
        let (rows, issues) = parse_coverage_csv(&bytes).expect("parse rows");
        assert!(issues.is_empty(), "{source_key}: {issues:?}");
        assert_eq!(rows.len(), row_count);
        let dataset_name = format!("{source_key}-synthetic-import");
        assert_eq!(
            manifest["packs"][index]["dataset_name"],
            format!(
                "{}-synthetic",
                source_key.to_ascii_lowercase().replace('_', "-")
            )
        );
        let options = coverage_options(
            source_key,
            CoverageFormat::Csv,
            Some(Path::new("areas.geojson")),
            &dataset_name,
            Some("2026-Q3-synthetic"),
            false,
        );
        let summary = import_coverage_with_source_bytes(&pool, options, &rows, &areas, &bytes)
            .await
            .unwrap_or_else(|error| panic!("{source_key} import failed: {error}"));
        assert_eq!(summary.accepted, row_count, "{source_key}");
        assert_eq!(summary.rejected, 0, "{source_key}");
        assert_eq!(summary.skipped, 0, "{source_key}");
        assert!(summary.errors.is_empty(), "{source_key}");

        let country_units: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM network_coverage_units
             WHERE source_key = $1 AND country_code = $2::char(2) AND active",
        )
        .bind(source_key)
        .bind(country_code)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(country_units as usize, unit_count, "{source_key}");

        let stats_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM network_coverage_stats
             WHERE source_key = $1 AND active",
        )
        .bind(source_key)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(stats_count as usize, row_count, "{source_key}");

        let with_geom: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM network_coverage_units
             WHERE source_key = $1 AND geom IS NOT NULL AND active
               AND ST_IsValid(geom) AND ST_SRID(geom) = 4326
               AND GeometryType(geom) = 'MULTIPOLYGON'",
        )
        .bind(source_key)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            with_geom, 1,
            "{source_key} must attach one synthetic geometry"
        );

        type AuditRow = (
            String,
            String,
            String,
            String,
            Option<String>,
            Value,
            Option<String>,
            DateTime<Utc>,
            Option<DateTime<Utc>>,
        );
        let audit: AuditRow = sqlx::query_as(
            "SELECT import_kind, status, dataset_name, file_sha256::text,
                    dataset_version, record_counts, error, started_at, finished_at
             FROM network_import_runs WHERE source_key = $1",
        )
        .bind(source_key)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(audit.0, "COVERAGE");
        assert_eq!(audit.1, "SUCCEEDED");
        assert_eq!(audit.2, dataset_name);
        assert_eq!(audit.3, sha256_hex(&bytes));
        assert_eq!(audit.4.as_deref(), Some("2026-Q3-synthetic"));
        assert_eq!(audit.5["accepted"], row_count);
        assert_eq!(audit.5["rejected"], 0);
        assert_eq!(audit.5["units"], unit_count);
        assert_eq!(audit.5["stats"], row_count);
        assert_eq!(audit.6, None);
        assert!(
            audit.8.is_some_and(|finished| finished >= audit.7),
            "{source_key} audit timestamps"
        );
    }

    let fr_no_geom: Option<String> = sqlx::query_scalar(
        "SELECT ST_AsText(geom) FROM network_coverage_units
         WHERE source_key = 'ARCEP_COVERAGE' AND unit_code = 'FR-SYN-0002'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(fr_no_geom, None);

    let fr_row: (String, f64, String, NaiveDate, String, String) = sqlx::query_as(
        "SELECT technology, value::float8, unit, period_date, geography_type, source_key
         FROM network_coverage_stats
         WHERE source_key = 'ARCEP_COVERAGE' AND metric = 'COVERAGE_PCT'
           AND technology = '4G'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(fr_row.0, "4G");
    assert_eq!(fr_row.1, 88.0);
    assert_eq!(fr_row.2, "percent");
    assert_eq!(fr_row.3, NaiveDate::from_ymd_opt(2026, 9, 30).unwrap());
    assert_eq!(fr_row.4, "OUTDOOR");
    assert_eq!(fr_row.5, "ARCEP_COVERAGE");

    for table in ["network_coverage_units", "network_coverage_stats"] {
        let non_pack: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table}
             WHERE source_key NOT IN (
                 'ARCEP_COVERAGE','OFCOM_CONNECTED_NATIONS',
                 'RTR_BROADBAND_ATLAS','ANACOM_COVERAGE'
             )"
        )))
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            non_pack, 0,
            "{table} must not contain IT_AGCOM/EU/OPENCELLID rows"
        );
    }
    for key in [
        "IT_AGCOM_COVERAGE",
        "EU_BROADBAND_COVERAGE",
        "EU_DESI_DIGITAL_DECADE",
        "EU_NATIONAL_COVERAGE",
        "OPENCELLID",
    ] {
        let runs: i64 =
            sqlx::query_scalar("SELECT count(*) FROM network_import_runs WHERE source_key = $1")
                .bind(key)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(runs, 0, "{key} must not have coverage import runs");
    }

    assert_eq!(coverage_counts(&pool).await, [6, 13, 4]);
    assert_eq!(unrelated_counts(&pool).await, unrelated_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn upsert_soft_delete_idempotence_and_duplicates_scoped_to_own_source(pool: PgPool) {
    let unrelated_before = unrelated_counts(&pool).await;
    let fr_bytes = fixture("fr_stats.csv");
    let (fr_rows, issues) = parse_coverage_csv(&fr_bytes).unwrap();
    assert!(issues.is_empty());
    let summary = import_coverage_with_source_bytes(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Csv,
            None,
            "arcep-v1",
            Some("v1"),
            false,
        ),
        &fr_rows,
        &[],
        &fr_bytes,
    )
    .await
    .expect("first ARCEP import");
    assert_eq!(summary.accepted, 4);
    assert_eq!(coverage_counts(&pool).await, [2, 4, 1]);

    let uk_bytes = fixture("uk_stats.csv");
    let (uk_rows, issues) = parse_coverage_csv(&uk_bytes).unwrap();
    assert!(issues.is_empty());
    let uk_summary = import_coverage_with_source_bytes(
        &pool,
        coverage_options(
            "OFCOM_CONNECTED_NATIONS",
            CoverageFormat::Csv,
            None,
            "ofcom-v1",
            Some("v1"),
            false,
        ),
        &uk_rows,
        &[],
        &uk_bytes,
    )
    .await
    .expect("OFCOM import");
    assert_eq!(uk_summary.accepted, 3);
    assert_eq!(coverage_counts(&pool).await, [3, 7, 2]);
    let arcep_active_after_uk: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_coverage_stats WHERE source_key = 'ARCEP_COVERAGE' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        arcep_active_after_uk, 4,
        "OFCOM import must not deactivate ARCEP rows"
    );

    let old_fetched_at: DateTime<Utc> = sqlx::query_scalar(
        "SELECT min(fetched_at) FROM network_coverage_stats WHERE source_key = 'ARCEP_COVERAGE'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let uk_fetched_at: Vec<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT fetched_at FROM network_coverage_stats WHERE source_key = 'OFCOM_CONNECTED_NATIONS' ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    let second_rows: Vec<CoverageStatRow> = vec![
        row(
            "FR-SYN-0001",
            "Testbourg",
            "LAU",
            "FTTH",
            "COVERAGE_PCT",
            80.0,
            "percent",
            "2026-09-30",
            "PREMISES",
        ),
        row(
            "FR-SYN-0003",
            "Testbourg Sud",
            "LAU",
            "FTTH",
            "PREMISES_TOTAL",
            100.0,
            "premises",
            "2026-09-30",
            "PREMISES",
        ),
    ];
    let second_bytes = serde_json::to_vec(&second_rows).unwrap();
    let second_summary = import_coverage_with_source_bytes(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Json,
            None,
            "arcep-v2",
            Some("v2"),
            false,
        ),
        &second_rows,
        &[],
        &second_bytes,
    )
    .await
    .expect("second ARCEP import");
    assert_eq!(second_summary.accepted, 2);
    assert_eq!(second_summary.skipped, 0);
    assert_eq!(
        second_summary.deactivated, 4,
        "3 old stats rows and 1 old unit must be soft-deleted"
    );
    assert_eq!(coverage_counts(&pool).await, [4, 8, 3]);

    let updated: (f64, bool, DateTime<Utc>) = sqlx::query_as(
        "SELECT value::float8, active, fetched_at FROM network_coverage_stats
         WHERE source_key = 'ARCEP_COVERAGE' AND metric = 'COVERAGE_PCT'
           AND technology = 'FTTH' AND unit_id = (
               SELECT id FROM network_coverage_units
               WHERE source_key = 'ARCEP_COVERAGE' AND unit_code = 'FR-SYN-0001'
           )",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(updated.0, 80.0);
    assert!(updated.1);
    assert!(updated.2 > old_fetched_at);

    let inactive_arcep: (i64, i64) = sqlx::query_as(
        "SELECT
             (SELECT count(*) FROM network_coverage_stats
              WHERE source_key = 'ARCEP_COVERAGE' AND NOT active),
             (SELECT count(*) FROM network_coverage_units
              WHERE source_key = 'ARCEP_COVERAGE' AND NOT active)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(inactive_arcep, (3, 1));
    let old_unit_inactive: bool = sqlx::query_scalar(
        "SELECT NOT active FROM network_coverage_units
         WHERE source_key = 'ARCEP_COVERAGE' AND unit_code = 'FR-SYN-0002'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(old_unit_inactive);
    let new_unit_geom: Option<String> = sqlx::query_scalar(
        "SELECT ST_AsText(geom) FROM network_coverage_units
         WHERE source_key = 'ARCEP_COVERAGE' AND unit_code = 'FR-SYN-0003'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(new_unit_geom, None);

    let uk_active: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_coverage_stats WHERE source_key = 'OFCOM_CONNECTED_NATIONS' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(uk_active, 3, "other-source rows stay active");
    let uk_fetched_after: Vec<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT fetched_at FROM network_coverage_stats WHERE source_key = 'OFCOM_CONNECTED_NATIONS' ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(uk_fetched_after, uk_fetched_at);

    let third_summary = import_coverage_with_source_bytes(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Json,
            None,
            "arcep-v2-idempotent",
            Some("v2"),
            false,
        ),
        &second_rows,
        &[],
        &second_bytes,
    )
    .await
    .expect("idempotent ARCEP re-import");
    assert_eq!(third_summary.accepted, 2);
    assert_eq!(third_summary.deactivated, 0);
    assert_eq!(coverage_counts(&pool).await, [4, 8, 4]);

    let duplicate_csv =
        b"unit_code,unit_name,level,technology,metric,value,unit,period_date,geography_type\n\
FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,80.5,percent,2026-09-30,PREMISES\n\
FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,81.5,percent,2026-09-30,PREMISES\n\
FR-SYN-0003,Testbourg Sud,LAU,FTTH,PREMISES_TOTAL,2600,premises,2026-09-30,PREMISES\n";
    let (dup_rows, issues) = parse_coverage_csv(duplicate_csv).expect("duplicate csv");
    assert!(issues.is_empty());
    assert_eq!(dup_rows.len(), 3);
    let dup_summary = import_coverage_with_source_bytes(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Csv,
            None,
            "arcep-duplicates",
            None,
            false,
        ),
        &dup_rows,
        &[],
        duplicate_csv,
    )
    .await
    .expect("duplicate rows import");
    assert_eq!(dup_summary.accepted, 2);
    assert_eq!(dup_summary.skipped, 1);
    assert_eq!(dup_summary.deactivated, 0);
    assert_eq!(coverage_counts(&pool).await, [4, 8, 5]);
    let (first_stat_active, first_value): (bool, f64) = sqlx::query_as(
        "SELECT active, value::float8 FROM network_coverage_stats
         WHERE source_key = 'ARCEP_COVERAGE' AND metric = 'COVERAGE_PCT'
           AND technology = 'FTTH' AND unit_id = (
               SELECT id FROM network_coverage_units
               WHERE source_key = 'ARCEP_COVERAGE' AND unit_code = 'FR-SYN-0001'
           )",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(first_stat_active);
    assert_eq!(
        first_value, 80.5,
        "first duplicate row wins deterministically"
    );

    assert_eq!(unrelated_counts(&pool).await, unrelated_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_gate_blocks_writes_but_allows_dry_run_without_any_writes(pool: PgPool) {
    let unrelated_before = unrelated_counts(&pool).await;
    let fr_bytes = fixture("fr_stats.csv");
    let (rows, issues) = parse_coverage_csv(&fr_bytes).unwrap();
    assert!(issues.is_empty());
    let areas_bytes = fixture("areas.geojson");
    let areas = parse_coverage_areas_geojson(&areas_bytes).unwrap();

    let dry = import_coverage(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Csv,
            Some(Path::new("areas.geojson")),
            "dry-arcep",
            None,
            true,
        ),
        &rows,
        &areas,
    )
    .await
    .expect("dry run approved");
    assert_eq!(dry.accepted, 4);
    assert_eq!(dry.rejected, 0);
    assert_eq!(coverage_counts(&pool).await, [0, 0, 0]);

    let pending_dry = import_coverage(
        &pool,
        coverage_options(
            "EU_BROADBAND_COVERAGE",
            CoverageFormat::Csv,
            None,
            "dry-pending",
            None,
            true,
        ),
        &rows,
        &areas,
    )
    .await
    .expect("dry run pending source allowed");
    assert_eq!(pending_dry.accepted, 4);
    assert_eq!(coverage_counts(&pool).await, [0, 0, 0]);

    let disabled_dry = import_coverage(
        &pool,
        coverage_options(
            "IT_AGCOM_COVERAGE",
            CoverageFormat::Csv,
            None,
            "dry-disabled",
            None,
            true,
        ),
        &rows,
        &areas,
    )
    .await
    .expect("dry run disabled source allowed");
    assert_eq!(disabled_dry.accepted, 4);
    assert_eq!(coverage_counts(&pool).await, [0, 0, 0]);

    let missing_dry = import_coverage(
        &pool,
        coverage_options(
            "NO_SUCH_COVERAGE_SOURCE",
            CoverageFormat::Csv,
            None,
            "dry-missing",
            None,
            true,
        ),
        &rows,
        &areas,
    )
    .await
    .expect_err("missing source rejected even in dry run");
    assert!(
        missing_dry
            .to_string()
            .contains("source not found: NO_SUCH_COVERAGE_SOURCE"),
        "{missing_dry}"
    );

    let missing_bytes = import_coverage(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Csv,
            None,
            "missing-bytes",
            None,
            false,
        ),
        &rows,
        &areas,
    )
    .await
    .expect_err("plain library write must require explicit source bytes");
    assert!(
        missing_bytes.to_string().contains("source bytes required"),
        "{missing_bytes}"
    );
    assert_eq!(coverage_counts(&pool).await, [0, 0, 0]);

    let empty_name = import_coverage_with_source_bytes(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Csv,
            None,
            "   ",
            None,
            false,
        ),
        &rows,
        &areas,
        &fr_bytes,
    )
    .await
    .expect_err("empty dataset name");
    assert!(
        empty_name
            .to_string()
            .contains("dataset_name must not be empty"),
        "{empty_name}"
    );

    let empty_rows = import_coverage_with_source_bytes(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Csv,
            None,
            "empty",
            None,
            false,
        ),
        &[],
        &[],
        &fr_bytes,
    )
    .await
    .expect_err("empty rows");
    assert!(empty_rows.to_string().contains("no rows"), "{empty_rows}");

    let invalid_row = row(
        "FR-SYN-0001",
        "Testbourg",
        "REGION",
        "FTTH",
        "COVERAGE_PCT",
        50.0,
        "percent",
        "2026-09-30",
        "PREMISES",
    );
    let invalid_dry = import_coverage(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Json,
            None,
            "invalid-dry",
            None,
            true,
        ),
        std::slice::from_ref(&invalid_row),
        &[],
    )
    .await
    .expect("dry-run returns rejected issues");
    assert_eq!(invalid_dry.accepted, 0);
    assert_eq!(invalid_dry.rejected, 1);
    assert_eq!(invalid_dry.skipped, 0);
    assert_eq!(codes(&invalid_dry.errors), vec!["invalid_level"]);

    let mixed_dry = import_coverage(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Json,
            None,
            "mixed-dry",
            None,
            true,
        ),
        &[rows[0].clone(), invalid_row.clone(), rows[0].clone()],
        &[],
    )
    .await
    .expect("mixed dry-run returns accepted and rejected counts");
    assert_eq!(mixed_dry.accepted, 1);
    assert_eq!(mixed_dry.rejected, 1);
    assert_eq!(mixed_dry.skipped, 1);
    assert_eq!(codes(&mixed_dry.errors), vec!["invalid_level"]);
    assert_eq!(coverage_counts(&pool).await, [0, 0, 0]);

    let invalid_write = import_coverage_with_source_bytes(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Json,
            None,
            "invalid-write",
            None,
            false,
        ),
        &[invalid_row],
        &[],
        &fr_bytes,
    )
    .await
    .expect_err("invalid row write rejected");
    assert!(
        invalid_write.to_string().contains("invalid_level"),
        "{invalid_write}"
    );
    assert_eq!(coverage_counts(&pool).await, [0, 0, 0]);

    for key in ["EU_BROADBAND_COVERAGE", "IT_AGCOM_COVERAGE"] {
        let error = import_coverage_with_source_bytes(
            &pool,
            coverage_options(key, CoverageFormat::Csv, None, "blocked", None, false),
            &rows,
            &areas,
            &fr_bytes,
        )
        .await
        .expect_err("seeded pending/disabled source blocked");
        assert_eq!(error.to_string(), format!("source gate blocked: {key}"));
    }

    sqlx::query(
        "INSERT INTO source_catalog
             (key, name, category, license, attribution, enabled, auth_mode, key_free,
              terms_url, license_status, privacy_review, data_freshness,
              refresh_interval_secs, daily_budget, stale_after_secs, confidence,
              consent_required)
         VALUES ('SYNTHETIC_PENDING_COVERAGE', 'Synthetic pending coverage',
                 'NETWORK_INFRA', 'Synthetic test licence', 'Synthetic test attribution',
                 true, 'FREE_NO_KEY', true, 'https://example.invalid/terms', 'pending',
                 'Synthetic test privacy review', 'QUARTERLY', 7776000, 1, 15552000,
                 'MEDIUM', false)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let pending_synthetic = import_coverage_with_source_bytes(
        &pool,
        coverage_options(
            "SYNTHETIC_PENDING_COVERAGE",
            CoverageFormat::Csv,
            None,
            "blocked-synthetic",
            None,
            false,
        ),
        &rows,
        &areas,
        &fr_bytes,
    )
    .await
    .expect_err("synthetic pending source blocked");
    assert_eq!(
        pending_synthetic.to_string(),
        "source gate blocked: SYNTHETIC_PENDING_COVERAGE"
    );
    assert_eq!(coverage_counts(&pool).await, [0, 0, 0]);

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'ARCEP_COVERAGE'")
        .execute(&pool)
        .await
        .unwrap();
    let disabled = import_coverage_with_source_bytes(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Csv,
            None,
            "blocked-disabled",
            None,
            false,
        ),
        &rows,
        &areas,
        &fr_bytes,
    )
    .await
    .expect_err("disabled ARCEP blocked");
    assert_eq!(disabled.to_string(), "source gate blocked: ARCEP_COVERAGE");
    assert_eq!(coverage_counts(&pool).await, [0, 0, 0]);
    sqlx::query("UPDATE source_catalog SET enabled = true WHERE key = 'ARCEP_COVERAGE'")
        .execute(&pool)
        .await
        .unwrap();

    sqlx::query(
        "INSERT INTO source_catalog
             (key, name, category, license, attribution, enabled, auth_mode, key_free,
              terms_url, license_status, privacy_review, data_freshness,
              refresh_interval_secs, daily_budget, stale_after_secs, confidence,
              consent_required)
         VALUES ('SYNTHETIC_CONSENT_COVERAGE', 'Synthetic consent coverage',
                 'NETWORK_INFRA', 'Synthetic test licence', 'Synthetic test attribution',
                 true, 'FREE_NO_KEY', true, 'https://example.invalid/terms', 'pending',
                 'Synthetic test privacy review', 'QUARTERLY', 7776000, 1, 15552000,
                 'MEDIUM', true)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let consent_pending = import_coverage_with_source_bytes(
        &pool,
        coverage_options(
            "SYNTHETIC_CONSENT_COVERAGE",
            CoverageFormat::Csv,
            None,
            "blocked-consent",
            None,
            false,
        ),
        &rows,
        &areas,
        &fr_bytes,
    )
    .await
    .expect_err("consent-required pending source blocked");
    assert_eq!(
        consent_pending.to_string(),
        "source gate blocked: SYNTHETIC_CONSENT_COVERAGE"
    );
    assert_eq!(coverage_counts(&pool).await, [0, 0, 0]);

    sqlx::query(
        "UPDATE source_catalog
         SET consent_required = true, consent_reference = 'synthetic-consent',
             consent_date = '2026-12-01'
         WHERE key = 'ARCEP_COVERAGE'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let consent_ok = import_coverage_with_source_bytes(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Csv,
            None,
            "consent-recorded",
            None,
            false,
        ),
        &rows,
        &areas,
        &fr_bytes,
    )
    .await
    .expect("recorded consent allows write");
    assert_eq!(consent_ok.accepted, 4);
    assert_eq!(coverage_counts(&pool).await, [2, 4, 1]);

    assert_eq!(unrelated_counts(&pool).await, unrelated_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn invalid_geometry_returns_invalid_geometry_and_rolls_back_without_writes(pool: PgPool) {
    let unrelated_before = unrelated_counts(&pool).await;
    let fr_bytes = fixture("fr_stats.csv");
    let (rows, issues) = parse_coverage_csv(&fr_bytes).unwrap();
    assert!(issues.is_empty());
    let areas = parse_coverage_areas_geojson(&fixture("areas.geojson")).unwrap();

    for bad_geometry in [
        r#"{"type":"Polygon","coordinates":[[[0,0],[1,1],[1,0],[0,1],[0,0]]]}"#,
        r#"{"type":"Polygon","coordinates":[[[0,0],[1,0]]]}"#,
        r#"{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,1],[0,0]]"#,
        r#"{"type":"Point","coordinates":[0,0]}"#,
    ] {
        let mut bad_areas = areas.clone();
        bad_areas[0].3 = bad_geometry.to_string();
        let error = import_coverage_with_source_bytes(
            &pool,
            coverage_options(
                "ARCEP_COVERAGE",
                CoverageFormat::Csv,
                Some(Path::new("areas.geojson")),
                "bad-geometry",
                None,
                false,
            ),
            &rows,
            &bad_areas,
            &fr_bytes,
        )
        .await
        .expect_err("invalid geometry must fail");
        let message = error.to_string();
        assert!(message.contains("invalid_geometry"), "{message}");
        assert_no_secret_text(&message, &["0,0", "1,1", "coordinates"]);
        assert_eq!(
            coverage_counts(&pool).await,
            [0, 0, 0],
            "geometry failure must roll back units/stats/audit"
        );
    }

    let mut bad_areas = areas.clone();
    bad_areas[0].3 =
        r#"{"type":"Polygon","coordinates":[[[0,0],[1,1],[1,0],[0,1],[0,0]]]}"#.to_string();
    let dry_error = import_coverage(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Csv,
            None,
            "dry-bad-geometry",
            None,
            true,
        ),
        &rows,
        &bad_areas,
    )
    .await
    .expect_err("dry run validates geometry");
    assert!(
        dry_error.to_string().contains("invalid_geometry"),
        "{dry_error}"
    );
    assert_eq!(coverage_counts(&pool).await, [0, 0, 0]);
    assert_eq!(unrelated_counts(&pool).await, unrelated_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn explicit_source_bytes_hash_exact_for_identical_rows_and_transformations(pool: PgPool) {
    let unrelated_before = unrelated_counts(&pool).await;
    let csv_lf =
        b"unit_code,unit_name,level,technology,metric,value,unit,period_date,geography_type\n\
FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES\n\
FR-SYN-0002,Testbourg Nord,LAU,FTTH,MAX_DOWNLOAD_MBPS,300,Mbps,2026-09-30,PREMISES\n";
    let csv_crlf =
        b"unit_code,unit_name,level,technology,metric,value,unit,period_date,geography_type\r\n\
FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES\r\n\
FR-SYN-0002,Testbourg Nord,LAU,FTTH,MAX_DOWNLOAD_MBPS,300,Mbps,2026-09-30,PREMISES\r\n";
    let lf_hash = sha256_hex(csv_lf);
    let crlf_hash = sha256_hex(csv_crlf);
    assert_ne!(lf_hash, crlf_hash);

    let (rows_lf, issues_lf) = parse_coverage_csv(csv_lf).unwrap();
    let (rows_crlf, issues_crlf) = parse_coverage_csv(csv_crlf).unwrap();
    assert!(issues_lf.is_empty() && issues_crlf.is_empty());
    assert_eq!(rows_lf, rows_crlf, "distinct bytes parse to identical rows");

    let dry = import_coverage(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Csv,
            None,
            "dry-state",
            None,
            true,
        ),
        &rows_lf,
        &[],
    )
    .await
    .expect("dry-run does not consume or leak hash state");
    assert_eq!(dry.accepted, 2);
    assert_eq!(coverage_counts(&pool).await, [0, 0, 0]);

    let first = import_coverage_with_source_bytes(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Csv,
            None,
            "bytes-lf",
            None,
            false,
        ),
        &rows_lf,
        &[],
        csv_lf,
    )
    .await
    .expect("import LF bytes");
    assert_eq!(first.accepted, 2);

    let second = import_coverage_with_source_bytes(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Csv,
            None,
            "bytes-crlf-identical-rows",
            None,
            false,
        ),
        &rows_crlf,
        &[],
        csv_crlf,
    )
    .await
    .expect("import CRLF bytes with identical parsed rows");
    assert_eq!(second.accepted, 2);

    let mut transformed = rows_lf.clone();
    transformed.reverse();
    transformed[0].unit_name = "Transformed Synthetic Name".to_string();
    let third = import_coverage_with_source_bytes(
        &pool,
        coverage_options(
            "ARCEP_COVERAGE",
            CoverageFormat::Csv,
            None,
            "bytes-transformed-rows",
            None,
            false,
        ),
        &transformed,
        &[],
        csv_lf,
    )
    .await
    .expect("import transformed rows with explicit source bytes");
    assert_eq!(third.accepted, 2);

    for (dataset_name, expected_hash) in [
        ("bytes-lf", lf_hash.as_str()),
        ("bytes-crlf-identical-rows", crlf_hash.as_str()),
        ("bytes-transformed-rows", lf_hash.as_str()),
    ] {
        let hash: String = sqlx::query_scalar(
            "SELECT file_sha256::text FROM network_import_runs
             WHERE source_key = 'ARCEP_COVERAGE' AND dataset_name = $1",
        )
        .bind(dataset_name)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(hash, expected_hash, "{dataset_name} file_sha256");
    }
    let distinct_hashes: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT file_sha256::text FROM network_import_runs
         WHERE source_key = 'ARCEP_COVERAGE' ORDER BY file_sha256::text",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(distinct_hashes.len(), 2);
    assert_eq!(coverage_counts(&pool).await, [2, 2, 3]);
    assert_eq!(unrelated_counts(&pool).await, unrelated_before);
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
async fn cli_with_database_imports_gates_and_surfaces_safe_errors(pool: PgPool) {
    let database_url = test_database_url(&pool).await;
    let binary = env!("CARGO_BIN_EXE_network-coverage-import");
    let fr_path = fixture_path("fr_stats.csv");
    let fr_bytes = fixture("fr_stats.csv");
    let areas_path = fixture_path("areas.geojson");

    let imported = std::process::Command::new(binary)
        .args([
            "--source",
            "ARCEP_COVERAGE",
            "--format",
            "csv",
            "--file",
            fr_path.to_str().unwrap(),
            "--areas",
            areas_path.to_str().unwrap(),
            "--dataset-name",
            "cli-arcep-synthetic",
            "--dataset-version",
            "2026-Q3-synthetic",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert!(
        imported.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&imported.stderr)
    );
    let summary: Value = serde_json::from_slice(&imported.stdout).unwrap();
    assert_eq!(summary["accepted"], 4);
    assert_eq!(summary["rejected"], 0);
    assert_eq!(coverage_counts(&pool).await, [2, 4, 1]);
    let audit: (String, String, Option<String>, String) = sqlx::query_as(
        "SELECT import_kind, status, dataset_version, file_sha256::text
         FROM network_import_runs WHERE source_key = 'ARCEP_COVERAGE'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit.0, "COVERAGE");
    assert_eq!(audit.1, "SUCCEEDED");
    assert_eq!(audit.2.as_deref(), Some("2026-Q3-synthetic"));
    assert_eq!(audit.3, sha256_hex(&fr_bytes));
    let geom_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_coverage_units
         WHERE source_key = 'ARCEP_COVERAGE' AND geom IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(geom_count, 1);

    let dry = std::process::Command::new(binary)
        .args([
            "--source",
            "ARCEP_COVERAGE",
            "--format",
            "csv",
            "--file",
            fr_path.to_str().unwrap(),
            "--dataset-name",
            "cli-dry-approved",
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
    let dry_summary: Value = serde_json::from_slice(&dry.stdout).unwrap();
    assert_eq!(dry_summary["accepted"], 4);
    assert_eq!(coverage_counts(&pool).await, [2, 4, 1]);

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'RTR_BROADBAND_ATLAS'")
        .execute(&pool)
        .await
        .unwrap();
    let disabled = std::process::Command::new(binary)
        .args([
            "--source",
            "RTR_BROADBAND_ATLAS",
            "--format",
            "csv",
            "--file",
            fixture_path("at_stats.csv").to_str().unwrap(),
            "--dataset-name",
            "cli-disabled",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert_eq!(disabled.status.code(), Some(1));
    assert!(disabled.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&disabled.stderr);
    assert!(
        stderr.contains("source gate blocked: RTR_BROADBAND_ATLAS"),
        "{stderr}"
    );
    assert_eq!(coverage_counts(&pool).await, [2, 4, 1]);
    sqlx::query("UPDATE source_catalog SET enabled = true WHERE key = 'RTR_BROADBAND_ATLAS'")
        .execute(&pool)
        .await
        .unwrap();

    let missing_dry = std::process::Command::new(binary)
        .args([
            "--source",
            "NO_SUCH_COVERAGE",
            "--format",
            "csv",
            "--file",
            fr_path.to_str().unwrap(),
            "--dataset-name",
            "cli-missing",
            "--dry-run",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert_eq!(missing_dry.status.code(), Some(1));
    assert!(missing_dry.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&missing_dry.stderr);
    assert!(stderr.contains("source must be one of"), "{stderr}");

    let dir = tempfile::tempdir().unwrap();
    let duplicate_path = dir.path().join("duplicate.csv");
    std::fs::write(
        &duplicate_path,
        "unit_code,unit_name,level,technology,metric,value,unit,period_date,geography_type\n\
FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES\n\
FR-SYN-0002,Testbourg Nord,LAU,FTTH,MAX_DOWNLOAD_MBPS,300,Mbps,2026-09-30,PREMISES\n\
FR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES\n",
    )
    .unwrap();
    let duplicate_dry = std::process::Command::new(binary)
        .args([
            "--source",
            "ARCEP_COVERAGE",
            "--format",
            "csv",
            "--file",
            duplicate_path.to_str().unwrap(),
            "--dataset-name",
            "cli-duplicate-dry",
            "--dry-run",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert!(
        duplicate_dry.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&duplicate_dry.stderr)
    );
    let duplicate_summary: Value = serde_json::from_slice(&duplicate_dry.stdout).unwrap();
    assert_eq!(duplicate_summary["accepted"], 2);
    assert_eq!(duplicate_summary["skipped"], 1);
    assert_eq!(duplicate_summary["rejected"], 0);
    assert_eq!(coverage_counts(&pool).await, [2, 4, 1]);

    let forbidden_path = dir.path().join("forbidden.csv");
    std::fs::write(
        &forbidden_path,
        "unit_code,unit_name,level,technology,metric,value,unit,period_date,geography_type,address\nFR-SYN-0001,Testbourg,LAU,FTTH,COVERAGE_PCT,50,percent,2026-09-30,PREMISES,SECRET_CLI_ADDRESS\n",
    )
    .unwrap();
    let forbidden = std::process::Command::new(binary)
        .args([
            "--source",
            "ARCEP_COVERAGE",
            "--format",
            "csv",
            "--file",
            forbidden_path.to_str().unwrap(),
            "--dataset-name",
            "cli-forbidden",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert_eq!(forbidden.status.code(), Some(1));
    assert!(forbidden.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&forbidden.stderr);
    assert!(stderr.contains("forbidden_pii_field"), "{stderr}");
    assert_no_secret_text(&stderr, &["SECRET_CLI_ADDRESS"]);
    assert_eq!(coverage_counts(&pool).await, [2, 4, 1]);

    let bad_areas_path = dir.path().join("bad_areas.geojson");
    std::fs::write(
        &bad_areas_path,
        br#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"unit_code":"GB-SYN-0001","unit_name":"Testburg","level":"LAU"},"geometry":{"type":"Polygon","coordinates":[[[0,0],[1,1],[1,0],[0,1],[0,0]]]}}]}"#,
    )
    .unwrap();
    let bad_geometry = std::process::Command::new(binary)
        .args([
            "--source",
            "OFCOM_CONNECTED_NATIONS",
            "--format",
            "csv",
            "--file",
            fixture_path("uk_stats.csv").to_str().unwrap(),
            "--areas",
            bad_areas_path.to_str().unwrap(),
            "--dataset-name",
            "cli-bad-geometry",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert_eq!(bad_geometry.status.code(), Some(1));
    assert!(bad_geometry.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&bad_geometry.stderr);
    assert!(stderr.contains("invalid_geometry"), "{stderr}");
    let ofcom_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_coverage_stats WHERE source_key = 'OFCOM_CONNECTED_NATIONS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ofcom_rows, 0);
    assert_eq!(coverage_counts(&pool).await, [2, 4, 1]);
}
