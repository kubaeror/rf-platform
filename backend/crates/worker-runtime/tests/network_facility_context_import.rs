//! Parser, CLI, and database tests for the offline
//! `network-facility-context-import` CLI.
//!
//! Run database tests with a local PostGIS database:
//! `set -a; . ./.env; set +a; cargo test -p worker-runtime --test network_facility_context_import -- --ignored --test-threads=1`

use std::path::PathBuf;

use chrono::{DateTime, Utc};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use worker_runtime::network_facility_context::{
    FacilityContextFormat, FacilityContextImportOptions, FacilityContextKind, FacilityContextRow,
    FacilityEnergyRow, ParsedFacilityContextRows, import_context, import_energy, parse_context_csv,
    parse_context_json, parse_energy_csv, parse_energy_json, parse_facility_context_input,
    parse_grid_csv, parse_grid_json, parse_power_plant_csv, parse_power_plant_json,
    validate_kind_source,
};
use worker_runtime::network_refs::ImportIssue;

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/facility_context")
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
            "raw/sensitive input leaked into output: {secret}"
        );
    }
}

fn energy_csv(rows: &[&str]) -> Vec<u8> {
    let mut text = "facility_ref,metric,value,unit,period_year,provenance,source_url\n".to_string();
    for row in rows {
        text.push_str(row);
        text.push('\n');
    }
    text.into_bytes()
}

fn context_csv(rows: &[&str]) -> Vec<u8> {
    let mut text = "facility_ref,context_type,value,unit,period_year,provenance\n".to_string();
    for row in rows {
        text.push_str(row);
        text.push('\n');
    }
    text.into_bytes()
}

fn grid_csv(rows: &[&str]) -> Vec<u8> {
    let mut text = "facility_ref,distance_km,max_voltage_kv,period_year\n".to_string();
    for row in rows {
        text.push_str(row);
        text.push('\n');
    }
    text.into_bytes()
}

fn power_plant_csv(rows: &[&str]) -> Vec<u8> {
    let mut text = "facility_ref,distance_km,period_year,nearest_plant_id\n".to_string();
    for row in rows {
        text.push_str(row);
        text.push('\n');
    }
    text.into_bytes()
}

fn options<'a>(
    source_key: &'a str,
    kind: FacilityContextKind,
    format: FacilityContextFormat,
    dataset_name: &'a str,
    dataset_version: Option<&'a str>,
    dry_run: bool,
) -> FacilityContextImportOptions<'a> {
    FacilityContextImportOptions {
        source_key,
        kind,
        format,
        dataset_name,
        dataset_version,
        dry_run,
    }
}

#[test]
fn parses_energy_fixture_csv_and_json_with_exact_contract() {
    let bytes = fixture("energy.csv");
    let (rows, issues) = parse_energy_csv(&bytes).expect("parse energy csv");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0],
        FacilityEnergyRow {
            facility_ref: "fac:alpha".to_string(),
            metric: "IT_POWER_KW".to_string(),
            value: 500.0,
            unit: "kW".to_string(),
            period_year: 2024,
            provenance: "SOURCE".to_string(),
            source_url: Some("https://example.test/disclosures/alpha-power-2024".to_string()),
        }
    );
    assert_eq!(rows[1].metric, "PUE");
    assert_eq!(rows[1].value, 1.4);
    assert_eq!(rows[1].unit, "ratio");
    assert_eq!(rows[1].provenance, "OPERATOR_DISCLOSURE");
    assert_eq!(rows[2].facility_ref, "fac:beta");
    assert_eq!(rows[2].metric, "WATER_M3_YEAR");
    assert_eq!(rows[2].value, 12000.0);
    assert_eq!(rows[2].unit, "m3");
    assert_eq!(rows[2].provenance, "SELF_REPORTED");
    assert!(rows[2].source_url.is_none());

    let canonical = json!({"rows": rows});
    let (from_json, issues) =
        parse_energy_json(&serde_json::to_vec(&canonical).unwrap()).expect("parse energy json");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(from_json, rows);

    let payload = json!({
        "rows": [
            {
                "facility_ref": "fac:alpha",
                "metric": "it_power_kw",
                "value": 500,
                "unit": "KW",
                "period_year": 2024,
                "provenance": "source",
                "source_url": ""
            },
            {
                "facility_ref": "fac:beta",
                "metric": "PUE",
                "value": "1.4",
                "unit": "ratio",
                "period_year": "2024",
                "provenance": "operator_disclosure"
            }
        ]
    });
    let (parsed, issues) =
        parse_energy_json(&serde_json::to_vec(&payload).unwrap()).expect("parse inline json");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].metric, "IT_POWER_KW");
    assert_eq!(parsed[0].unit, "kW");
    assert_eq!(parsed[0].provenance, "SOURCE");
    assert!(parsed[0].source_url.is_none());
    assert_eq!(parsed[1].value, 1.4);
    assert_eq!(parsed[1].period_year, 2024);
    assert_eq!(parsed[1].provenance, "OPERATOR_DISCLOSURE");
    assert!(parsed[1].source_url.is_none());
}

#[test]
fn energy_parser_rejects_invalid_rows_and_forbidden_fields_safely() {
    let valid_header = "facility_ref,metric,value,unit,period_year,provenance,source_url";
    for forbidden in [
        "contact_email",
        "email",
        "phone",
        "address",
        "postcode",
        "latitude",
        "longitude",
        "raw_payload",
        "notes",
        "name",
    ] {
        let bytes = format!(
            "{valid_header},{forbidden}\nfac:alpha,IT_POWER_KW,1,kW,2024,SOURCE,,SECRET_{forbidden}\n"
        );
        let error = parse_energy_csv(bytes.as_bytes()).expect_err("forbidden energy column");
        let message = error.to_string();
        assert!(
            message.contains("forbidden_pii_field"),
            "{forbidden}: {message}"
        );
        assert_no_secret_text(&message, &[&format!("SECRET_{forbidden}")]);
    }

    let unexpected =
        format!("{valid_header},weather\nfac:alpha,IT_POWER_KW,1,kW,2024,SOURCE,,SECRET_WEATHER\n");
    let error = parse_energy_csv(unexpected.as_bytes()).expect_err("unexpected energy column");
    assert!(error.to_string().contains("unexpected_column"), "{error}");
    assert_no_secret_text(&error.to_string(), &["SECRET_WEATHER"]);

    let missing = b"facility_ref,metric,value,unit,period_year,provenance\n\
fac:alpha,IT_POWER_KW,1,kW,2024,SOURCE\n";
    let error = parse_energy_csv(missing).expect_err("missing energy column");
    assert!(error.to_string().contains("missing_csv_column"), "{error}");

    let duplicate = b"facility_ref,metric,value,unit,period_year,provenance,source_url,metric\n";
    let error = parse_energy_csv(duplicate).expect_err("duplicate energy column");
    assert!(error.to_string().contains("duplicate_column"), "{error}");

    let error = parse_energy_csv(b"").expect_err("empty csv");
    assert!(!error.to_string().is_empty());

    let long_url = format!("https://example.test/{}", "a".repeat(500));
    let cases: Vec<(String, &str, Vec<&str>)> = vec![
        (
            ",IT_POWER_KW,1,kW,2024,SOURCE,".to_string(),
            "invalid_facility_ref",
            vec![],
        ),
        (
            "fac:alpha,SECRET_METRIC,1,kW,2024,SOURCE,".to_string(),
            "invalid_metric",
            vec!["SECRET_METRIC"],
        ),
        (
            "fac:alpha,IT_POWER_KW,-1,kW,2024,SOURCE,".to_string(),
            "invalid_value",
            vec!["-1"],
        ),
        (
            "fac:alpha,IT_POWER_KW,NaN,kW,2024,SOURCE,".to_string(),
            "invalid_value",
            vec!["NaN"],
        ),
        (
            "fac:alpha,IT_POWER_KW,inf,kW,2024,SOURCE,".to_string(),
            "invalid_value",
            vec!["inf"],
        ),
        (
            "fac:alpha,IT_POWER_KW,1e20,kW,2024,SOURCE,".to_string(),
            "invalid_value",
            vec!["1e20"],
        ),
        (
            "fac:alpha,PUE,0.9,ratio,2024,SOURCE,".to_string(),
            "invalid_value",
            vec!["0.9"],
        ),
        (
            "fac:alpha,PUE,0,ratio,2024,SOURCE,".to_string(),
            "invalid_value",
            vec!["0"],
        ),
        (
            "fac:alpha,IT_POWER_KW,1,MW,2024,SOURCE,".to_string(),
            "invalid_unit",
            vec!["MW"],
        ),
        (
            "fac:alpha,PUE,1.2,kW,2024,SOURCE,".to_string(),
            "invalid_unit",
            vec!["kW"],
        ),
        (
            "fac:alpha,IT_POWER_KW,1,kW,1999,SOURCE,".to_string(),
            "invalid_period_year",
            vec!["1999"],
        ),
        (
            "fac:alpha,IT_POWER_KW,1,kW,2101,SOURCE,".to_string(),
            "invalid_period_year",
            vec!["2101"],
        ),
        (
            "fac:alpha,IT_POWER_KW,1,kW,2024.5,SOURCE,".to_string(),
            "invalid_period_year",
            vec!["2024.5"],
        ),
        (
            "fac:alpha,IT_POWER_KW,1,kW,,SOURCE,".to_string(),
            "invalid_period_year",
            vec![],
        ),
        (
            "fac:alpha,IT_POWER_KW,1,kW,2024,SECRET_PROVENANCE,".to_string(),
            "invalid_provenance",
            vec!["SECRET_PROVENANCE"],
        ),
        (
            "fac:alpha,IT_POWER_KW,1,kW,2024,SOURCE,ftp://example.test/SECRET_URL".to_string(),
            "invalid_source_url",
            vec!["SECRET_URL"],
        ),
        (
            "fac:alpha,IT_POWER_KW,1,kW,2024,SOURCE,https://user:SECRET_PASS@example.test/x"
                .to_string(),
            "invalid_source_url",
            vec!["SECRET_PASS"],
        ),
        (
            "fac:alpha,IT_POWER_KW,1,kW,2024,SOURCE,http://example.test/SECRET SPACE".to_string(),
            "invalid_source_url",
            vec!["SECRET SPACE"],
        ),
        (
            format!("fac:alpha,IT_POWER_KW,1,kW,2024,SOURCE,{long_url}"),
            "invalid_source_url",
            vec!["aaaa"],
        ),
    ];
    for (line, expected, secrets) in &cases {
        let (rows, issues) = parse_energy_csv(&energy_csv(&[line.as_str()])).expect("row issues");
        assert!(rows.is_empty(), "{line}");
        let found = codes(&issues);
        assert!(
            found.contains(expected),
            "{line}: expected {expected}, got {issues:?}"
        );
        let serialized = serde_json::to_string(&issues).unwrap();
        assert_no_secret_text(&serialized, secrets);
        assert_no_secret_text(&format!("{issues:?}"), secrets);
    }

    let valid_rows = [
        "fac:alpha,IT_POWER_KW,0,kW,2000,SOURCE,http://example.test/a",
        "fac:alpha,TOTAL_POWER_MW,1.5,MW,2024,SOURCE,",
        "fac:alpha,ENERGY_KWH_YEAR,1000,kWh/year,2024,SELF_REPORTED,",
        "fac:alpha,PUE,1,ratio,2024,OPERATOR_DISCLOSURE,https://example.test/pue",
        "fac:alpha,WUE_L_PER_KWH,1.8,L/kWh,2024,SOURCE,",
        "fac:alpha,ERF,0,ratio,2024,SOURCE,",
        "fac:alpha,REF,1,ratio,2024,SOURCE,",
        "fac:alpha,WATER_M3_YEAR,0,m3,2024,SOURCE,",
        "fac:alpha,RACK_COUNT,10,racks,2024,SOURCE,",
        "fac:alpha,OCCUPANCY_PCT,100,percent,2024,SOURCE,",
        "fac:alpha,TIER,3,tier,2100,SOURCE,",
        "fac:alpha,WATER_M3_YEAR,100,m3/year,2024,SOURCE,",
        "fac:alpha,WATER_M3_YEAR,100,m³,2024,SOURCE,",
    ];
    let (rows, issues) = parse_energy_csv(&energy_csv(&valid_rows)).expect("valid energy rows");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(rows.len(), valid_rows.len());
    assert_eq!(rows.iter().filter(|row| row.metric == "PUE").count(), 1);
    assert_eq!(
        rows.iter()
            .filter(|row| row.metric == "WATER_M3_YEAR")
            .count(),
        3
    );

    let forbidden_json = json!({
        "rows": [{
            "facility_ref": "fac:alpha",
            "metric": "IT_POWER_KW",
            "value": 1,
            "unit": "kW",
            "period_year": 2024,
            "provenance": "SOURCE",
            "source_url": "",
            "contact_email": "SECRET_JSON_EMAIL"
        }]
    });
    let error = parse_energy_json(&serde_json::to_vec(&forbidden_json).unwrap())
        .expect_err("forbidden json field");
    assert!(error.to_string().contains("forbidden_pii_field"), "{error}");
    assert_no_secret_text(&error.to_string(), &["SECRET_JSON_EMAIL"]);

    let forbidden_root = json!({
        "rows": [],
        "email": "SECRET_ROOT_EMAIL"
    });
    let error = parse_energy_json(&serde_json::to_vec(&forbidden_root).unwrap())
        .expect_err("forbidden json root");
    assert!(error.to_string().contains("forbidden_pii_field"), "{error}");
    assert_no_secret_text(&error.to_string(), &["SECRET_ROOT_EMAIL"]);

    let unexpected_json = json!({
        "rows": [{
            "facility_ref": "fac:alpha",
            "metric": "IT_POWER_KW",
            "value": 1,
            "unit": "kW",
            "period_year": 2024,
            "provenance": "SOURCE",
            "source_url": "",
            "weather": "SECRET_WEATHER"
        }]
    });
    let error = parse_energy_json(&serde_json::to_vec(&unexpected_json).unwrap())
        .expect_err("unexpected json field");
    assert!(error.to_string().contains("unexpected_field"), "{error}");
    assert_no_secret_text(&error.to_string(), &["SECRET_WEATHER"]);

    let error = parse_energy_json(b"not json SECRET_JSON_RAW").expect_err("malformed json");
    assert!(
        error.to_string().contains("invalid_facility_context_json"),
        "{error}"
    );
    assert_no_secret_text(&error.to_string(), &["SECRET_JSON_RAW"]);

    let error = parse_energy_json(br#"{"rows": [], "ROWS": []}"#).expect_err("duplicate json root");
    assert!(error.to_string().contains("duplicate_field"), "{error}");

    let bad_rows = json!({
        "rows": [
            {
                "facility_ref": "fac:alpha",
                "metric": "SECRET_BAD_METRIC",
                "value": 1,
                "unit": "kW",
                "period_year": 2024,
                "provenance": "SOURCE"
            },
            {
                "facility_ref": "fac:alpha",
                "metric": "IT_POWER_KW",
                "value": -5,
                "unit": "kW",
                "period_year": 2024,
                "provenance": "SOURCE"
            },
            {
                "facility_ref": "fac:alpha",
                "metric": "IT_POWER_KW",
                "value": 1,
                "unit": "SECRET_UNIT",
                "period_year": 2024,
                "provenance": "SOURCE"
            },
            {
                "facility_ref": "fac:alpha",
                "metric": "IT_POWER_KW",
                "value": 1,
                "unit": "kW",
                "period_year": 1999,
                "provenance": "SOURCE"
            },
            {
                "facility_ref": "fac:alpha",
                "metric": "IT_POWER_KW",
                "value": 1,
                "unit": "kW",
                "period_year": 2024,
                "provenance": "SECRET_PROVENANCE"
            },
            {
                "facility_ref": "fac:alpha",
                "metric": "IT_POWER_KW",
                "value": 1,
                "unit": "kW",
                "period_year": 2024,
                "provenance": "SOURCE",
                "source_url": "ftp://example.test/SECRET_JSON_URL"
            },
            "SECRET_NOT_OBJECT"
        ]
    });
    let (rows, issues) =
        parse_energy_json(&serde_json::to_vec(&bad_rows).unwrap()).expect("json row issues");
    assert!(rows.is_empty());
    let found = codes(&issues);
    for expected in [
        "invalid_metric",
        "invalid_value",
        "invalid_unit",
        "invalid_period_year",
        "invalid_provenance",
        "invalid_source_url",
        "invalid_row",
    ] {
        assert!(found.contains(&expected), "missing {expected}: {issues:?}");
    }
    let serialized = serde_json::to_string(&issues).unwrap();
    assert_no_secret_text(
        &serialized,
        &[
            "SECRET_BAD_METRIC",
            "SECRET_UNIT",
            "SECRET_PROVENANCE",
            "SECRET_JSON_URL",
            "-5",
            "1999",
            "SECRET_NOT_OBJECT",
        ],
    );
}

#[test]
fn context_parser_accepts_all_types_nullable_year_and_csv_json_equivalence() {
    let bytes = fixture("context.json");
    let (rows, issues) = parse_context_json(&bytes).expect("parse context json");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0],
        FacilityContextRow {
            facility_ref: "fac:alpha".to_string(),
            context_type: "WATER_RISK".to_string(),
            value: 2.1,
            unit: "score".to_string(),
            period_year: Some(2024),
            provenance: "SOURCE".to_string(),
        }
    );
    assert_eq!(rows[1].value, 2.4);
    assert_eq!(rows[1].period_year, None);
    assert_eq!(rows[2].value, 1.8);
    assert_eq!(rows[2].period_year, Some(2023));
    assert_eq!(rows[2].provenance, "DERIVED");

    let csv_rows = [
        "fac:alpha,WATER_RISK,2.1,score,2024,SOURCE",
        "fac:alpha,WATER_RISK,2.4,score,,SOURCE",
        "fac:alpha,WATER_RISK,1.8,score,2023,DERIVED",
    ];
    let (from_csv, issues) = parse_context_csv(&context_csv(&csv_rows)).expect("parse context csv");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(from_csv, rows);

    let canonical = json!({"rows": rows});
    let (from_json, issues) =
        parse_context_json(&serde_json::to_vec(&canonical).unwrap()).expect("parse canonical");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(from_json, rows);

    let all_types = [
        "fac:alpha,GRID_PROXIMITY,1.2,km,2024,DERIVED",
        "fac:alpha,WATER_RISK,2.1,score,2024,SOURCE",
        "fac:alpha,SOLAR_PVOUT,3.2,kWh/kWp/day,2024,SOURCE",
        "fac:alpha,WIND_POWER_DENSITY,420,W/m2,2024,SOURCE",
        "fac:alpha,POWER_PLANT_PROXIMITY,8.4,km,2021,DERIVED",
        "fac:beta,WATER_RISK,0,ratio,,SOURCE",
    ];
    let (rows, issues) = parse_context_csv(&context_csv(&all_types)).expect("all context types");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(rows.len(), 6);
    assert_eq!(
        rows.iter()
            .map(|row| row.context_type.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len(),
        5
    );
    assert_eq!(rows[0].unit, "km");
    assert_eq!(rows[1].unit, "score");
    assert_eq!(rows[2].unit, "kWh/kWp/day");
    assert_eq!(rows[3].unit, "W/m2");
    assert_eq!(rows[4].unit, "km");
    assert_eq!(rows[5].unit, "ratio");
    assert_eq!(rows[5].period_year, None);

    for forbidden in [
        "contact", "email", "notes", "address", "raw_data", "latitude",
    ] {
        let bytes = format!(
            "facility_ref,context_type,value,unit,period_year,provenance,{forbidden}\n\
             fac:alpha,WATER_RISK,1,score,2024,SOURCE,SECRET_{forbidden}\n"
        );
        let error = parse_context_csv(bytes.as_bytes()).expect_err("forbidden context column");
        assert!(error.to_string().contains("forbidden_pii_field"), "{error}");
        assert_no_secret_text(&error.to_string(), &[&format!("SECRET_{forbidden}")]);
    }
    let unexpected = b"facility_ref,context_type,value,unit,period_year,provenance,weather\n\
fac:alpha,WATER_RISK,1,score,2024,SOURCE,SECRET_WEATHER\n";
    let error = parse_context_csv(unexpected).expect_err("unexpected context column");
    assert!(error.to_string().contains("unexpected_column"), "{error}");
    assert_no_secret_text(&error.to_string(), &["SECRET_WEATHER"]);
    let missing = b"facility_ref,context_type,value,unit,period_year\n\
fac:alpha,WATER_RISK,1,score,2024\n";
    let error = parse_context_csv(missing).expect_err("missing context column");
    assert!(error.to_string().contains("missing_csv_column"), "{error}");
    let duplicate = b"facility_ref,context_type,value,unit,period_year,provenance,provenance\n";
    let error = parse_context_csv(duplicate).expect_err("duplicate context column");
    assert!(error.to_string().contains("duplicate_column"), "{error}");

    let row_cases: Vec<(String, &str, Vec<&str>)> = vec![
        (
            ",WATER_RISK,1,score,2024,SOURCE".to_string(),
            "invalid_facility_ref",
            vec![],
        ),
        (
            "fac:alpha,SECRET_TYPE,1,score,2024,SOURCE".to_string(),
            "invalid_context_type",
            vec!["SECRET_TYPE"],
        ),
        (
            "fac:alpha,WATER_RISK,1,km,2024,SOURCE".to_string(),
            "invalid_unit",
            vec!["km"],
        ),
        (
            "fac:alpha,GRID_PROXIMITY,1,score,2024,DERIVED".to_string(),
            "invalid_unit",
            vec!["score"],
        ),
        (
            "fac:alpha,WATER_RISK,-1,score,2024,SOURCE".to_string(),
            "invalid_value",
            vec!["-1"],
        ),
        (
            "fac:alpha,WATER_RISK,NaN,score,2024,SOURCE".to_string(),
            "invalid_value",
            vec!["NaN"],
        ),
        (
            "fac:alpha,WATER_RISK,1,score,1999,SOURCE".to_string(),
            "invalid_period_year",
            vec!["1999"],
        ),
        (
            "fac:alpha,WATER_RISK,1,score,2101,SOURCE".to_string(),
            "invalid_period_year",
            vec!["2101"],
        ),
        (
            "fac:alpha,WATER_RISK,1,score,2024.0,SOURCE".to_string(),
            "invalid_period_year",
            vec!["2024.0"],
        ),
        (
            "fac:alpha,WATER_RISK,1,score,2024,SELF_REPORTED".to_string(),
            "invalid_provenance",
            vec!["SELF_REPORTED"],
        ),
    ];
    for (line, expected, secrets) in &row_cases {
        let (rows, issues) =
            parse_context_csv(&context_csv(&[line.as_str()])).expect("context row issues");
        assert!(rows.is_empty());
        assert!(codes(&issues).contains(expected), "{line}: {issues:?}");
        let serialized = serde_json::to_string(&issues).unwrap();
        assert_no_secret_text(&serialized, secrets);
    }

    let forbidden_json = json!({
        "rows": [{
            "facility_ref": "fac:alpha",
            "context_type": "WATER_RISK",
            "value": 1,
            "unit": "score",
            "period_year": 2024,
            "provenance": "SOURCE",
            "notes": "SECRET_CONTEXT_NOTES"
        }]
    });
    let error = parse_context_json(&serde_json::to_vec(&forbidden_json).unwrap())
        .expect_err("forbidden context json");
    assert!(error.to_string().contains("forbidden_pii_field"), "{error}");
    assert_no_secret_text(&error.to_string(), &["SECRET_CONTEXT_NOTES"]);

    let bad_json_rows = json!({
        "rows": [
            {
                "facility_ref": "fac:alpha",
                "context_type": "SECRET_BAD_TYPE",
                "value": 1,
                "unit": "score",
                "period_year": 2024,
                "provenance": "SOURCE"
            },
            {
                "facility_ref": "fac:alpha",
                "context_type": "WATER_RISK",
                "value": -2,
                "unit": "score",
                "period_year": 2024,
                "provenance": "SOURCE"
            },
            {
                "facility_ref": "fac:alpha",
                "context_type": "WATER_RISK",
                "unit": "score",
                "period_year": 2024,
                "provenance": "SOURCE"
            },
            "SECRET_ROW"
        ]
    });
    let (rows, issues) =
        parse_context_json(&serde_json::to_vec(&bad_json_rows).unwrap()).expect("row issues");
    assert!(rows.is_empty());
    let found = codes(&issues);
    for expected in ["invalid_context_type", "invalid_value", "invalid_row"] {
        assert!(found.contains(&expected), "missing {expected}: {issues:?}");
    }
    assert_no_secret_text(
        &serde_json::to_string(&issues).unwrap(),
        &["SECRET_BAD_TYPE", "-2", "SECRET_ROW"],
    );

    let null_year_json = json!({
        "rows": [{
            "facility_ref": "fac:alpha",
            "context_type": "water_risk",
            "value": "2.1",
            "unit": "score",
            "period_year": "",
            "provenance": "source"
        }]
    });
    let (rows, issues) =
        parse_context_json(&serde_json::to_vec(&null_year_json).unwrap()).expect("nullable year");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].period_year, None);
    assert_eq!(rows[0].context_type, "WATER_RISK");
    assert_eq!(rows[0].provenance, "SOURCE");

    let error = parse_context_json(b"not json SECRET_CTX_RAW").expect_err("malformed context");
    assert!(
        error.to_string().contains("invalid_facility_context_json"),
        "{error}"
    );
    assert_no_secret_text(&error.to_string(), &["SECRET_CTX_RAW"]);
}

#[test]
fn grid_parser_maps_derived_km_and_validates_voltage_and_period() {
    let bytes = fixture("grid.csv");
    let (rows, issues) = parse_grid_csv(&bytes).expect("parse grid csv");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        FacilityContextRow {
            facility_ref: "fac:alpha".to_string(),
            context_type: "GRID_PROXIMITY".to_string(),
            value: 1.2,
            unit: "km".to_string(),
            period_year: Some(2024),
            provenance: "DERIVED".to_string(),
        }
    );
    assert_eq!(rows[1].facility_ref, "fac:beta");
    assert_eq!(rows[1].context_type, "GRID_PROXIMITY");
    assert_eq!(rows[1].value, 2.5);
    assert_eq!(rows[1].unit, "km");
    assert_eq!(rows[1].period_year, Some(2023));
    assert_eq!(rows[1].provenance, "DERIVED");

    let payload = json!({
        "rows": [
            {
                "facility_ref": "fac:alpha",
                "distance_km": 1.2,
                "max_voltage_kv": 400,
                "period_year": 2024
            },
            {
                "facility_ref": "fac:beta",
                "distance_km": 2.5,
                "max_voltage_kv": null,
                "period_year": 2023
            }
        ]
    });
    let (from_json, issues) =
        parse_grid_json(&serde_json::to_vec(&payload).unwrap()).expect("parse grid json");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(from_json, rows);

    let generic = [
        "fac:alpha,GRID_PROXIMITY,1.2,km,2024,DERIVED",
        "fac:beta,GRID_PROXIMITY,2.5,km,2023,DERIVED",
    ];
    let (generic_rows, issues) =
        parse_context_csv(&context_csv(&generic)).expect("generic grid context");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(generic_rows, rows);

    let (optional_columns, issues) =
        parse_grid_csv(b"facility_ref,distance_km\nfac:alpha,1\n").expect("optional grid columns");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(optional_columns.len(), 1);
    assert_eq!(optional_columns[0].period_year, None);
    assert_eq!(optional_columns[0].unit, "km");
    assert_eq!(optional_columns[0].provenance, "DERIVED");

    let row_cases: Vec<(String, &str, Vec<&str>)> = vec![
        (
            "fac:alpha,-1,400,2024".to_string(),
            "invalid_value",
            vec!["-1"],
        ),
        (
            "fac:alpha,NaN,400,2024".to_string(),
            "invalid_value",
            vec!["NaN"],
        ),
        (
            "fac:alpha,abc,400,2024".to_string(),
            "invalid_value",
            vec!["abc"],
        ),
        (
            "fac:alpha,1,SECRET_VOLTAGE,2024".to_string(),
            "invalid_max_voltage",
            vec!["SECRET_VOLTAGE"],
        ),
        (
            "fac:alpha,1,-5,2024".to_string(),
            "invalid_max_voltage",
            vec!["-5"],
        ),
        (
            "fac:alpha,1,NaN,2024".to_string(),
            "invalid_max_voltage",
            vec!["NaN"],
        ),
        (
            "fac:alpha,1,400,1999".to_string(),
            "invalid_period_year",
            vec!["1999"],
        ),
        (
            "fac:alpha,1,400,2101".to_string(),
            "invalid_period_year",
            vec!["2101"],
        ),
        (",1,400,2024".to_string(), "invalid_facility_ref", vec![]),
    ];
    for (line, expected, secrets) in &row_cases {
        let (rows, issues) = parse_grid_csv(&grid_csv(&[line.as_str()])).expect("grid row issues");
        assert!(rows.is_empty(), "{line}");
        assert!(codes(&issues).contains(expected), "{line}: {issues:?}");
        assert_no_secret_text(&serde_json::to_string(&issues).unwrap(), secrets);
    }

    let forbidden = b"facility_ref,distance_km,max_voltage_kv,period_year,email\n\
fac:alpha,1,400,2024,SECRET_GRID_EMAIL\n";
    let error = parse_grid_csv(forbidden).expect_err("forbidden grid column");
    assert!(error.to_string().contains("forbidden_pii_field"), "{error}");
    assert_no_secret_text(&error.to_string(), &["SECRET_GRID_EMAIL"]);
    let unexpected = b"facility_ref,distance_km,max_voltage_kv,period_year,weather\n";
    let error = parse_grid_csv(unexpected).expect_err("unexpected grid column");
    assert!(error.to_string().contains("unexpected_column"), "{error}");
    let missing = b"facility_ref,max_voltage_kv,period_year\nfac:alpha,400,2024\n";
    let error = parse_grid_csv(missing).expect_err("missing grid column");
    assert!(error.to_string().contains("missing_csv_column"), "{error}");
    let duplicate = b"facility_ref,distance_km,distance_km\n";
    let error = parse_grid_csv(duplicate).expect_err("duplicate grid column");
    assert!(error.to_string().contains("duplicate_column"), "{error}");

    let forbidden_json = json!({
        "rows": [{
            "facility_ref": "fac:alpha",
            "distance_km": 1,
            "notes": "SECRET_GRID_NOTE"
        }]
    });
    let error = parse_grid_json(&serde_json::to_vec(&forbidden_json).unwrap())
        .expect_err("forbidden grid json");
    assert!(error.to_string().contains("forbidden_pii_field"), "{error}");
    assert_no_secret_text(&error.to_string(), &["SECRET_GRID_NOTE"]);

    let bad_json = json!({
        "rows": [
            {
                "facility_ref": "fac:alpha",
                "distance_km": -1,
                "max_voltage_kv": 400,
                "period_year": 2024
            },
            {
                "facility_ref": "fac:alpha",
                "distance_km": 1,
                "max_voltage_kv": true,
                "period_year": 2024
            },
            {
                "facility_ref": "fac:alpha",
                "distance_km": 1,
                "period_year": false
            },
            {
                "distance_km": 1
            }
        ]
    });
    let (rows, issues) =
        parse_grid_json(&serde_json::to_vec(&bad_json).unwrap()).expect("grid json row issues");
    assert!(rows.is_empty());
    let found = codes(&issues);
    for expected in [
        "invalid_value",
        "invalid_max_voltage",
        "invalid_period_year",
        "invalid_row",
    ] {
        assert!(found.contains(&expected), "missing {expected}: {issues:?}");
    }

    let error = parse_grid_json(b"not json SECRET_GRID_RAW").expect_err("malformed grid json");
    assert!(
        error.to_string().contains("invalid_facility_context_json"),
        "{error}"
    );
    assert_no_secret_text(&error.to_string(), &["SECRET_GRID_RAW"]);
}

#[test]
fn power_plant_parser_defaults_2021_ignores_plant_id_and_validates() {
    let bytes = fixture("power_plant.csv");
    let (rows, issues) = parse_power_plant_csv(&bytes).expect("parse power plant csv");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        FacilityContextRow {
            facility_ref: "fac:alpha".to_string(),
            context_type: "POWER_PLANT_PROXIMITY".to_string(),
            value: 8.4,
            unit: "km".to_string(),
            period_year: Some(2021),
            provenance: "DERIVED".to_string(),
        }
    );
    assert_eq!(rows[1].facility_ref, "fac:beta");
    assert_eq!(rows[1].context_type, "POWER_PLANT_PROXIMITY");
    assert_eq!(rows[1].value, 12.5);
    assert_eq!(rows[1].unit, "km");
    assert_eq!(rows[1].period_year, Some(2021));
    assert_eq!(rows[1].provenance, "DERIVED");

    let minimal = b"facility_ref,distance_km\nfac:alpha,8.4\n";
    let (rows, issues) = parse_power_plant_csv(minimal).expect("power plant without period column");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].period_year, Some(2021));

    let optional_id = b"facility_ref,distance_km,period_year,nearest_plant_id\n\
fac:alpha,8.4,2024,plant-syn-9\n";
    let (rows, issues) = parse_power_plant_csv(optional_id).expect("power plant with plant id");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(rows[0].period_year, Some(2024));

    let payload = json!({
        "rows": [
            {
                "facility_ref": "fac:alpha",
                "distance_km": 8.4,
                "period_year": null,
                "nearest_plant_id": "SECRET_PLANT_ID"
            },
            {
                "facility_ref": "fac:beta",
                "distance_km": 12.5
            }
        ]
    });
    let (rows, issues) =
        parse_power_plant_json(&serde_json::to_vec(&payload).unwrap()).expect("power json");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].period_year, Some(2021));
    assert_eq!(rows[1].period_year, Some(2021));
    assert_no_secret_text(&serde_json::to_string(&rows).unwrap(), &["SECRET_PLANT_ID"]);

    let row_cases: Vec<(String, &str, Vec<&str>)> = vec![
        (
            "fac:alpha,-0.1,2021,plant".to_string(),
            "invalid_value",
            vec!["-0.1"],
        ),
        (
            "fac:alpha,NaN,2021,plant".to_string(),
            "invalid_value",
            vec!["NaN"],
        ),
        (
            "fac:alpha,abc,2021,plant".to_string(),
            "invalid_value",
            vec!["abc"],
        ),
        (
            "fac:alpha,1,1999,plant".to_string(),
            "invalid_period_year",
            vec!["1999"],
        ),
        (
            "fac:alpha,1,2101,plant".to_string(),
            "invalid_period_year",
            vec!["2101"],
        ),
        (
            "fac:alpha,1,2021.5,plant".to_string(),
            "invalid_period_year",
            vec!["2021.5"],
        ),
        (",1,2021,plant".to_string(), "invalid_facility_ref", vec![]),
    ];
    for (line, expected, secrets) in &row_cases {
        let (rows, issues) =
            parse_power_plant_csv(&power_plant_csv(&[line.as_str()])).expect("row issues");
        assert!(rows.is_empty(), "{line}");
        assert!(codes(&issues).contains(expected), "{line}: {issues:?}");
        assert_no_secret_text(&serde_json::to_string(&issues).unwrap(), secrets);
    }

    let forbidden = b"facility_ref,distance_km,period_year,notes\n\
fac:alpha,1,2021,SECRET_PP_NOTES\n";
    let error = parse_power_plant_csv(forbidden).expect_err("forbidden power plant column");
    assert!(error.to_string().contains("forbidden_pii_field"), "{error}");
    assert_no_secret_text(&error.to_string(), &["SECRET_PP_NOTES"]);
    let unexpected = b"facility_ref,distance_km,period_year,weather\n";
    let error = parse_power_plant_csv(unexpected).expect_err("unexpected power plant column");
    assert!(error.to_string().contains("unexpected_column"), "{error}");
    let missing = b"facility_ref,period_year\nfac:alpha,2021\n";
    let error = parse_power_plant_csv(missing).expect_err("missing distance column");
    assert!(error.to_string().contains("missing_csv_column"), "{error}");
    let duplicate = b"facility_ref,distance_km,distance_km\n";
    let error = parse_power_plant_csv(duplicate).expect_err("duplicate distance column");
    assert!(error.to_string().contains("duplicate_column"), "{error}");

    let forbidden_json = json!({
        "rows": [{
            "facility_ref": "fac:alpha",
            "distance_km": 1,
            "contact": "SECRET_PP_CONTACT"
        }]
    });
    let error = parse_power_plant_json(&serde_json::to_vec(&forbidden_json).unwrap())
        .expect_err("forbidden power json");
    assert!(error.to_string().contains("forbidden_pii_field"), "{error}");
    assert_no_secret_text(&error.to_string(), &["SECRET_PP_CONTACT"]);

    let bad_json = json!({
        "rows": [
            {"facility_ref": "fac:alpha", "distance_km": -1, "period_year": 2021},
            {"facility_ref": "fac:alpha", "distance_km": 1, "period_year": 1999},
            {"facility_ref": "fac:alpha", "distance_km": 1, "period_year": 2101},
            {"facility_ref": "fac:alpha"}
        ]
    });
    let (rows, issues) = parse_power_plant_json(&serde_json::to_vec(&bad_json).unwrap())
        .expect("power json row issues");
    assert!(rows.is_empty());
    let found = codes(&issues);
    for expected in ["invalid_value", "invalid_period_year", "invalid_row"] {
        assert!(found.contains(&expected), "missing {expected}: {issues:?}");
    }

    let error =
        parse_power_plant_json(b"not json SECRET_PP_RAW").expect_err("malformed power json");
    assert!(
        error.to_string().contains("invalid_facility_context_json"),
        "{error}"
    );
    assert_no_secret_text(&error.to_string(), &["SECRET_PP_RAW"]);
}

#[test]
fn kind_source_contract_helpers_and_input_dispatch_match_contract() {
    assert_eq!(FacilityContextKind::Energy.as_str(), "energy");
    assert_eq!(FacilityContextKind::WaterRisk.as_str(), "water-risk");
    assert_eq!(FacilityContextKind::Solar.as_str(), "solar");
    assert_eq!(FacilityContextKind::Wind.as_str(), "wind");
    assert_eq!(FacilityContextKind::Grid.as_str(), "grid");
    assert_eq!(FacilityContextKind::PowerPlant.as_str(), "power-plant");
    for kind in [
        FacilityContextKind::Energy,
        FacilityContextKind::WaterRisk,
        FacilityContextKind::Solar,
        FacilityContextKind::Wind,
        FacilityContextKind::Grid,
        FacilityContextKind::PowerPlant,
    ] {
        assert_eq!(kind.import_kind(), "ENERGY");
    }
    assert_eq!(FacilityContextKind::Energy.expected_source(), None);
    assert_eq!(
        FacilityContextKind::WaterRisk.expected_source(),
        Some("WRI_AQUEDUCT")
    );
    assert_eq!(
        FacilityContextKind::Solar.expected_source(),
        Some("GLOBAL_SOLAR_ATLAS")
    );
    assert_eq!(
        FacilityContextKind::Wind.expected_source(),
        Some("GLOBAL_WIND_ATLAS")
    );
    assert_eq!(FacilityContextKind::Grid.expected_source(), Some("OSM"));
    assert_eq!(
        FacilityContextKind::PowerPlant.expected_source(),
        Some("WRI_POWER_PLANTS")
    );
    assert_eq!(FacilityContextKind::Energy.context_type(), None);
    assert_eq!(
        FacilityContextKind::WaterRisk.context_type(),
        Some("WATER_RISK")
    );
    assert_eq!(
        FacilityContextKind::Solar.context_type(),
        Some("SOLAR_PVOUT")
    );
    assert_eq!(
        FacilityContextKind::Wind.context_type(),
        Some("WIND_POWER_DENSITY")
    );
    assert_eq!(
        FacilityContextKind::Grid.context_type(),
        Some("GRID_PROXIMITY")
    );
    assert_eq!(
        FacilityContextKind::PowerPlant.context_type(),
        Some("POWER_PLANT_PROXIMITY")
    );

    validate_kind_source(FacilityContextKind::Energy, "TEST_ENERGY_DISCLOSURE")
        .expect("energy source arbitrary approved");
    validate_kind_source(FacilityContextKind::Grid, "OSM").expect("grid OSM");
    validate_kind_source(FacilityContextKind::PowerPlant, "WRI_POWER_PLANTS")
        .expect("power plant WRI");
    let error = validate_kind_source(FacilityContextKind::Grid, "WRI_AQUEDUCT")
        .expect_err("mismatched source");
    assert!(
        error.to_string().contains("source does not match kind"),
        "{error}"
    );

    let parsed = parse_facility_context_input(
        FacilityContextKind::Energy,
        FacilityContextFormat::Csv,
        &fixture("energy.csv"),
    )
    .expect("dispatch energy");
    match parsed {
        ParsedFacilityContextRows::Energy(rows, issues) => {
            assert!(issues.is_empty());
            assert_eq!(rows.len(), 3);
        }
        ParsedFacilityContextRows::Context(_, _) => panic!("expected energy rows"),
    }

    let parsed = parse_facility_context_input(
        FacilityContextKind::WaterRisk,
        FacilityContextFormat::Json,
        &fixture("context.json"),
    )
    .expect("dispatch context");
    match parsed {
        ParsedFacilityContextRows::Context(rows, issues) => {
            assert!(issues.is_empty());
            assert_eq!(rows.len(), 3);
        }
        ParsedFacilityContextRows::Energy(_, _) => panic!("expected context rows"),
    }

    let parsed = parse_facility_context_input(
        FacilityContextKind::Grid,
        FacilityContextFormat::Csv,
        &fixture("grid.csv"),
    )
    .expect("dispatch grid");
    match parsed {
        ParsedFacilityContextRows::Context(rows, issues) => {
            assert!(issues.is_empty());
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].context_type, "GRID_PROXIMITY");
        }
        ParsedFacilityContextRows::Energy(_, _) => panic!("expected context rows"),
    }

    let parsed = parse_facility_context_input(
        FacilityContextKind::PowerPlant,
        FacilityContextFormat::Csv,
        &fixture("power_plant.csv"),
    )
    .expect("dispatch power plant");
    match parsed {
        ParsedFacilityContextRows::Context(rows, issues) => {
            assert!(issues.is_empty());
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].period_year, Some(2021));
        }
        ParsedFacilityContextRows::Energy(_, _) => panic!("expected context rows"),
    }

    let parsed = parse_facility_context_input(
        FacilityContextKind::Grid,
        FacilityContextFormat::Json,
        br#"{"rows":[{"facility_ref":"fac:alpha","distance_km":1.2,"period_year":2024}]}"#,
    )
    .expect("dispatch grid json");
    match parsed {
        ParsedFacilityContextRows::Context(rows, issues) => {
            assert!(issues.is_empty());
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].provenance, "DERIVED");
        }
        ParsedFacilityContextRows::Energy(_, _) => panic!("expected context rows"),
    }

    let parsed = parse_facility_context_input(
        FacilityContextKind::Grid,
        FacilityContextFormat::Csv,
        &context_csv(&["fac:alpha,GRID_PROXIMITY,1.2,km,2024,DERIVED"]),
    )
    .expect("dispatch generic context grid");
    match parsed {
        ParsedFacilityContextRows::Context(rows, issues) => {
            assert!(issues.is_empty());
            assert_eq!(rows.len(), 1);
        }
        ParsedFacilityContextRows::Energy(_, _) => panic!("expected context rows"),
    }

    let parsed = parse_facility_context_input(
        FacilityContextKind::Energy,
        FacilityContextFormat::Json,
        br#"{"rows":[{"facility_ref":"fac:alpha","metric":"PUE","value":1.2,"unit":"ratio","period_year":2024,"provenance":"SOURCE"}]}"#,
    )
    .expect("dispatch energy json");
    match parsed {
        ParsedFacilityContextRows::Energy(rows, issues) => {
            assert!(issues.is_empty());
            assert_eq!(rows.len(), 1);
        }
        ParsedFacilityContextRows::Context(_, _) => panic!("expected energy rows"),
    }
}

#[test]
fn cli_parse_help_and_db_free_dry_run_validate_without_database() {
    let binary = env!("CARGO_BIN_EXE_network-facility-context-import");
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
        "--kind",
        "--source",
        "--format",
        "--file",
        "--dataset-name",
        "--dataset-version",
        "--dry-run",
    ] {
        assert!(help_text.contains(expected), "missing {expected} in help");
    }

    let dir = tempfile::tempdir().unwrap();

    let dry_run = |args: &[&str]| {
        std::process::Command::new(binary)
            .args(args)
            .current_dir(dir.path())
            .env_remove("DATABASE_URL")
            .output()
            .unwrap()
    };

    let energy = dry_run(&[
        "--kind",
        "energy",
        "--source",
        "TEST_ENERGY_DISCLOSURE",
        "--format",
        "csv",
        "--file",
        fixture_path("energy.csv").to_str().unwrap(),
        "--dataset-name",
        "energy-synthetic",
        "--dataset-version",
        "2026.12",
        "--dry-run",
    ]);
    assert!(
        energy.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&energy.stderr)
    );
    let summary: Value = serde_json::from_slice(&energy.stdout).unwrap();
    assert_eq!(summary["accepted"], 3);
    assert_eq!(summary["rejected"], 0);
    assert_eq!(summary["skipped"], 0);
    assert_eq!(summary["deactivated"], 0);
    assert_eq!(summary["errors"], json!([]));

    let context = dry_run(&[
        "--kind",
        "water-risk",
        "--source",
        "WRI_AQUEDUCT",
        "--format",
        "json",
        "--file",
        fixture_path("context.json").to_str().unwrap(),
        "--dataset-name",
        "water-synthetic",
        "--dry-run",
    ]);
    assert!(
        context.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&context.stderr)
    );
    let summary: Value = serde_json::from_slice(&context.stdout).unwrap();
    assert_eq!(summary["accepted"], 3);

    let grid = dry_run(&[
        "--kind",
        "grid",
        "--source",
        "OSM",
        "--format",
        "csv",
        "--file",
        fixture_path("grid.csv").to_str().unwrap(),
        "--dataset-name",
        "grid-synthetic",
        "--dry-run",
    ]);
    assert!(
        grid.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&grid.stderr)
    );
    let summary: Value = serde_json::from_slice(&grid.stdout).unwrap();
    assert_eq!(summary["accepted"], 2);

    let power = dry_run(&[
        "--kind",
        "power-plant",
        "--source",
        "WRI_POWER_PLANTS",
        "--format",
        "csv",
        "--file",
        fixture_path("power_plant.csv").to_str().unwrap(),
        "--dataset-name",
        "power-synthetic",
        "--dry-run",
    ]);
    assert!(
        power.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&power.stderr)
    );
    let summary: Value = serde_json::from_slice(&power.stdout).unwrap();
    assert_eq!(summary["accepted"], 2);

    let solar_path = dir.path().join("solar.json");
    std::fs::write(
        &solar_path,
        br#"{"rows":[{"facility_ref":"fac:alpha","context_type":"SOLAR_PVOUT","value":3.2,"unit":"kWh/kWp/day","period_year":2024,"provenance":"SOURCE"}]}"#,
    )
    .unwrap();
    let solar = dry_run(&[
        "--kind",
        "solar",
        "--source",
        "GLOBAL_SOLAR_ATLAS",
        "--format",
        "json",
        "--file",
        solar_path.to_str().unwrap(),
        "--dataset-name",
        "solar-synthetic",
        "--dry-run",
    ]);
    assert!(
        solar.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&solar.stderr)
    );
    let summary: Value = serde_json::from_slice(&solar.stdout).unwrap();
    assert_eq!(summary["accepted"], 1);

    let wind_path = dir.path().join("wind.csv");
    std::fs::write(
        &wind_path,
        context_csv(&["fac:alpha,WIND_POWER_DENSITY,420,W/m2,2024,SOURCE"]),
    )
    .unwrap();
    let wind = dry_run(&[
        "--kind",
        "wind",
        "--source",
        "GLOBAL_WIND_ATLAS",
        "--format",
        "csv",
        "--file",
        wind_path.to_str().unwrap(),
        "--dataset-name",
        "wind-synthetic",
        "--dry-run",
    ]);
    assert!(
        wind.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&wind.stderr)
    );
    let summary: Value = serde_json::from_slice(&wind.stdout).unwrap();
    assert_eq!(summary["accepted"], 1);

    // DB-free dry-run applies the same kind-specific context mapping as the
    // DB import path: mismatched context_type and invalid provenance reject,
    // generic power-plant rows default period_year without changing counts.
    let wrong_kind_path = dir.path().join("wrong_kind.csv");
    std::fs::write(
        &wrong_kind_path,
        context_csv(&["fac:alpha,SOLAR_PVOUT,3.2,kWh/kWp/day,2024,SOURCE"]),
    )
    .unwrap();
    let wrong_kind = dry_run(&[
        "--kind",
        "water-risk",
        "--source",
        "WRI_AQUEDUCT",
        "--format",
        "csv",
        "--file",
        wrong_kind_path.to_str().unwrap(),
        "--dataset-name",
        "wrong-kind",
        "--dry-run",
    ]);
    assert_eq!(wrong_kind.status.code(), Some(1));
    assert!(wrong_kind.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&wrong_kind.stderr);
    assert!(stderr.contains("no accepted rows"), "{stderr}");
    assert!(stderr.contains("context_type_mismatch"), "{stderr}");

    let grid_source_path = dir.path().join("grid_source.csv");
    std::fs::write(
        &grid_source_path,
        context_csv(&["fac:alpha,GRID_PROXIMITY,1.2,km,2024,SOURCE"]),
    )
    .unwrap();
    let grid_source = dry_run(&[
        "--kind",
        "grid",
        "--source",
        "OSM",
        "--format",
        "csv",
        "--file",
        grid_source_path.to_str().unwrap(),
        "--dataset-name",
        "grid-source",
        "--dry-run",
    ]);
    assert_eq!(grid_source.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&grid_source.stderr).contains("invalid_provenance"));

    let generic_power_path = dir.path().join("generic_power.csv");
    std::fs::write(
        &generic_power_path,
        context_csv(&["fac:alpha,POWER_PLANT_PROXIMITY,8.4,km,,DERIVED"]),
    )
    .unwrap();
    let generic_power = dry_run(&[
        "--kind",
        "power-plant",
        "--source",
        "WRI_POWER_PLANTS",
        "--format",
        "csv",
        "--file",
        generic_power_path.to_str().unwrap(),
        "--dataset-name",
        "generic-power",
        "--dry-run",
    ]);
    assert!(
        generic_power.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&generic_power.stderr)
    );
    let summary: Value = serde_json::from_slice(&generic_power.stdout).unwrap();
    assert_eq!(summary["accepted"], 1);
    assert_eq!(summary["rejected"], 0);

    let forbidden_path = dir.path().join("forbidden.csv");
    std::fs::write(
        &forbidden_path,
        "facility_ref,metric,value,unit,period_year,provenance,source_url,email\n\
fac:alpha,IT_POWER_KW,1,kW,2024,SOURCE,,SECRET_CLI_EMAIL\n",
    )
    .unwrap();
    let forbidden = dry_run(&[
        "--kind",
        "energy",
        "--source",
        "TEST_ENERGY_DISCLOSURE",
        "--format",
        "csv",
        "--file",
        forbidden_path.to_str().unwrap(),
        "--dataset-name",
        "forbidden",
        "--dry-run",
    ]);
    assert_eq!(forbidden.status.code(), Some(1));
    assert!(forbidden.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&forbidden.stderr);
    assert!(stderr.contains("forbidden_pii_field"), "{stderr}");
    assert_no_secret_text(&stderr, &["SECRET_CLI_EMAIL"]);

    let invalid_path = dir.path().join("invalid_energy.csv");
    std::fs::write(
        &invalid_path,
        energy_csv(&["fac:alpha,PUE,0.9,ratio,2024,SOURCE,"]),
    )
    .unwrap();
    let invalid = dry_run(&[
        "--kind",
        "energy",
        "--source",
        "TEST_ENERGY_DISCLOSURE",
        "--format",
        "csv",
        "--file",
        invalid_path.to_str().unwrap(),
        "--dataset-name",
        "invalid",
        "--dry-run",
    ]);
    assert_eq!(invalid.status.code(), Some(1));
    assert!(invalid.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&invalid.stderr);
    assert!(stderr.contains("no accepted rows"), "{stderr}");
    assert!(stderr.contains("invalid_value"), "{stderr}");
    assert_no_secret_text(&stderr, &["0.9"]);

    let blank_dataset = dry_run(&[
        "--kind",
        "energy",
        "--source",
        "TEST_ENERGY_DISCLOSURE",
        "--format",
        "csv",
        "--file",
        fixture_path("energy.csv").to_str().unwrap(),
        "--dataset-name",
        "   ",
        "--dry-run",
    ]);
    assert_eq!(blank_dataset.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&blank_dataset.stderr).contains("dataset_name must not be empty")
    );

    let mismatch = dry_run(&[
        "--kind",
        "grid",
        "--source",
        "WRI_AQUEDUCT",
        "--format",
        "csv",
        "--file",
        fixture_path("grid.csv").to_str().unwrap(),
        "--dataset-name",
        "mismatch",
        "--dry-run",
    ]);
    assert_eq!(mismatch.status.code(), Some(1));
    assert!(mismatch.stdout.is_empty());
    assert!(String::from_utf8_lossy(&mismatch.stderr).contains("source does not match kind"));

    for args in [
        vec![
            "--kind",
            "bogus",
            "--source",
            "OSM",
            "--format",
            "csv",
            "--file",
            "/tmp/x",
            "--dataset-name",
            "x",
        ],
        vec![
            "--kind",
            "grid",
            "--source",
            "OSM",
            "--format",
            "xml",
            "--file",
            "/tmp/x",
            "--dataset-name",
            "x",
        ],
        vec![
            "--kind", "grid", "--source", "OSM", "--format", "csv", "--file", "/tmp/x",
        ],
    ] {
        let output = std::process::Command::new(binary)
            .args(&args)
            .current_dir(dir.path())
            .env_remove("DATABASE_URL")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "args: {args:?}");
        assert!(output.stdout.is_empty());
    }
}

// ---------------------------------------------------------------------------
// Database-backed tests (`#[ignore]`).
// ---------------------------------------------------------------------------

const TEST_SOURCE: &str = "TEST_ENERGY_DISCLOSURE";
const TEST_SOURCE_ALT: &str = "TEST_ENERGY_DISCLOSURE_ALT";

struct FacilityFixture {
    alpha: i64,
    beta: i64,
    inactive: i64,
}

async fn seed_test_source(pool: &PgPool, key: &str) {
    sqlx::query(
        "INSERT INTO source_catalog (
             key, name, category, license, attribution, enabled, auth_mode,
             key_free, terms_url, license_status, privacy_review,
             data_freshness, refresh_interval_secs, daily_budget,
             stale_after_secs, confidence, consent_required
         ) VALUES (
             $1, $1, 'NETWORK_INFRA', 'Synthetic test license',
             'Synthetic test attribution', true, 'FREE_NO_KEY', true,
             'https://example.test/terms', 'approved',
             'Synthetic test fixture source; no PII/raw.', 'YEARLY',
             31536000, 1, 31536000, 'MEDIUM', false
         )",
    )
    .bind(key)
    .execute(pool)
    .await
    .unwrap_or_else(|error| panic!("insert test source {key}: {error}"));
    sqlx::query(
        "INSERT INTO source_freshness (source_key, data_freshness)
         VALUES ($1, 'YEARLY') ON CONFLICT (source_key) DO NOTHING",
    )
    .bind(key)
    .execute(pool)
    .await
    .expect("insert test source freshness");
}

async fn insert_facility(pool: &PgPool, source_key: &str, external_id: &str, active: bool) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_facilities (
             source_key, external_id, name, facility_type, country_code,
             location_precision, status, active
         ) VALUES (
             $1, $2, 'Synthetic Facility', 'DATACENTER', 'PL', 'UNKNOWN',
             'ACTIVE', $3
         )
         RETURNING id",
    )
    .bind(source_key)
    .bind(external_id)
    .bind(active)
    .fetch_one(pool)
    .await
    .unwrap_or_else(|error| panic!("insert facility {external_id}: {error}"))
}

async fn seed_fixture(pool: &PgPool) -> FacilityFixture {
    seed_test_source(pool, TEST_SOURCE).await;
    seed_test_source(pool, TEST_SOURCE_ALT).await;
    let alpha = insert_facility(pool, "PEERINGDB", "fac:alpha", true).await;
    let beta = insert_facility(pool, "PEERINGDB", "fac:beta", true).await;
    let inactive = insert_facility(pool, "PEERINGDB", "fac:inactive", false).await;
    FacilityFixture {
        alpha,
        beta,
        inactive,
    }
}

async fn unrelated_counts(pool: &PgPool) -> Vec<i64> {
    let tables = [
        "network_facilities",
        "network_operators",
        "network_cities",
        "network_ixps",
        "network_routes",
        "network_route_segments",
        "network_landing_points",
        "network_coverage_units",
        "network_coverage_stats",
        "network_performance_samples",
        "network_network_metrics",
        "network_outage_events",
        "network_watchlist",
        "network_curation_rules",
        "source_catalog",
    ];
    let mut counts = Vec::with_capacity(tables.len());
    for table in tables {
        let query = format!("SELECT count(*) FROM {table}");
        let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(query))
            .fetch_one(pool)
            .await
            .unwrap_or_else(|error| panic!("count {table}: {error}"));
        counts.push(count);
    }
    counts
}

async fn scalar_list_count(pool: &PgPool, table: &str, source_key: &str) -> i64 {
    let query = format!("SELECT count(*) FROM {table} WHERE source_key = $1");
    sqlx::query_scalar(sqlx::AssertSqlSafe(query))
        .bind(source_key)
        .fetch_one(pool)
        .await
        .unwrap_or_else(|error| panic!("count {table} for {source_key}: {error}"))
}

async fn audit_rows_count(pool: &PgPool, source_key: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM network_import_runs WHERE source_key = $1")
        .bind(source_key)
        .fetch_one(pool)
        .await
        .expect("count audit rows")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::type_complexity)]
async fn energy_import_upserts_soft_deletes_idempotently_audits_and_preserves_other_sources(
    pool: PgPool,
) {
    let seeded = seed_fixture(&pool).await;
    let unrelated_before = unrelated_counts(&pool).await;

    let alt_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_facility_energy (
             facility_id, source_key, metric, value, unit, period_year, provenance
         ) VALUES ($1, $2, 'IT_POWER_KW', 111, 'kW', 2024, 'SOURCE')
         RETURNING id",
    )
    .bind(seeded.alpha)
    .bind(TEST_SOURCE_ALT)
    .fetch_one(&pool)
    .await
    .expect("insert alternate source energy row");

    let bytes = fixture("energy.csv");
    let first = import_energy(
        &pool,
        options(
            TEST_SOURCE,
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "energy-synthetic-v1",
            Some("2026.12"),
            false,
        ),
        &bytes,
    )
    .await
    .expect("first energy import");
    assert_eq!(first.accepted, 3);
    assert_eq!(first.rejected, 0);
    assert_eq!(first.skipped, 0);
    assert_eq!(first.deactivated, 0);
    assert!(first.errors.is_empty());

    let rows: Vec<(String, i64, f64, String, i16, String, Option<String>, bool)> = sqlx::query_as(
        "SELECT metric, facility_id, value::float8, unit, period_year,
                provenance, source_url, active
         FROM network_facility_energy
         WHERE source_key = $1
         ORDER BY metric",
    )
    .bind(TEST_SOURCE)
    .fetch_all(&pool)
    .await
    .expect("read energy rows");
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0],
        (
            "IT_POWER_KW".to_string(),
            seeded.alpha,
            500.0,
            "kW".to_string(),
            2024,
            "SOURCE".to_string(),
            Some("https://example.test/disclosures/alpha-power-2024".to_string()),
            true,
        )
    );
    assert_eq!(
        rows[1],
        (
            "PUE".to_string(),
            seeded.alpha,
            1.4,
            "ratio".to_string(),
            2024,
            "OPERATOR_DISCLOSURE".to_string(),
            Some("https://example.test/disclosures/alpha-pue-2024".to_string()),
            true,
        )
    );
    assert_eq!(
        rows[2],
        (
            "WATER_M3_YEAR".to_string(),
            seeded.beta,
            12000.0,
            "m3".to_string(),
            2024,
            "SELF_REPORTED".to_string(),
            None,
            true,
        )
    );

    let alt: (f64, bool) =
        sqlx::query_as("SELECT value::float8, active FROM network_facility_energy WHERE id = $1")
            .bind(alt_id)
            .fetch_one(&pool)
            .await
            .expect("read alternate source row");
    assert_eq!(alt, (111.0, true), "other source rows must be preserved");

    let audit: (
        String,
        String,
        Option<String>,
        String,
        String,
        Value,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT import_kind::text, status::text, dataset_version,
                    file_sha256::text, dataset_name, record_counts, error
             FROM network_import_runs
             WHERE source_key = $1
             ORDER BY id DESC LIMIT 1",
    )
    .bind(TEST_SOURCE)
    .fetch_one(&pool)
    .await
    .expect("read energy audit row");
    assert_eq!(audit.0, "ENERGY");
    assert_eq!(audit.1, "SUCCEEDED");
    assert_eq!(audit.2.as_deref(), Some("2026.12"));
    assert_eq!(audit.3, sha256_hex(&bytes));
    assert_eq!(audit.4, "energy-synthetic-v1");
    assert_eq!(audit.5["accepted"], 3);
    assert_eq!(audit.5["rejected"], 0);
    assert_eq!(audit.5["skipped"], 0);
    assert_eq!(audit.5["deactivated"], 0);
    assert!(audit.6.is_none());

    let before: Vec<(i64, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, fetched_at FROM network_facility_energy
         WHERE source_key = $1 ORDER BY id",
    )
    .bind(TEST_SOURCE)
    .fetch_all(&pool)
    .await
    .expect("capture timestamps");
    let second_same = import_energy(
        &pool,
        options(
            TEST_SOURCE,
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "energy-synthetic-v1",
            Some("2026.12"),
            false,
        ),
        &bytes,
    )
    .await
    .expect("idempotent energy re-import");
    assert_eq!(second_same.accepted, 3);
    assert_eq!(second_same.deactivated, 0);
    assert_eq!(
        scalar_list_count(&pool, "network_facility_energy", TEST_SOURCE).await,
        3
    );
    let after_same: Vec<(i64, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, fetched_at FROM network_facility_energy
         WHERE source_key = $1 ORDER BY id",
    )
    .bind(TEST_SOURCE)
    .fetch_all(&pool)
    .await
    .expect("read timestamps after reimport");
    assert_eq!(
        after_same.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        before.iter().map(|(id, _)| *id).collect::<Vec<_>>()
    );
    for (new, old) in after_same.iter().zip(before.iter()) {
        assert!(new.1 > old.1, "re-import must advance fetched_at");
    }
    assert_eq!(audit_rows_count(&pool, TEST_SOURCE).await, 2);

    let it_power_id: i64 = sqlx::query_scalar(
        "SELECT id FROM network_facility_energy
         WHERE source_key = $1 AND metric = 'IT_POWER_KW' AND period_year = 2024",
    )
    .bind(TEST_SOURCE)
    .fetch_one(&pool)
    .await
    .expect("read IT power id");
    let old_it_fetched: DateTime<Utc> =
        sqlx::query_scalar("SELECT fetched_at FROM network_facility_energy WHERE id = $1")
            .bind(it_power_id)
            .fetch_one(&pool)
            .await
            .expect("read old IT fetched_at");
    let pue_id: i64 = sqlx::query_scalar(
        "SELECT id FROM network_facility_energy
         WHERE source_key = $1 AND metric = 'PUE'",
    )
    .bind(TEST_SOURCE)
    .fetch_one(&pool)
    .await
    .expect("read PUE id");

    let second_bytes = b"facility_ref,metric,value,unit,period_year,provenance,source_url\n\
fac:alpha,IT_POWER_KW,550,kW,2024,SOURCE,https://example.test/disclosures/alpha-power-2024-v2\n\
fac:beta,WATER_M3_YEAR,13000,m3,2024,SELF_REPORTED,\n\
fac:alpha,RACK_COUNT,42,racks,2025,SELF_REPORTED,\n"
        .to_vec();
    let modified = import_energy(
        &pool,
        options(
            TEST_SOURCE,
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "energy-synthetic-v2",
            Some("2027.01"),
            false,
        ),
        &second_bytes,
    )
    .await
    .expect("modified energy import");
    assert_eq!(modified.accepted, 3);
    assert_eq!(modified.rejected, 0);
    assert_eq!(modified.skipped, 0);
    assert_eq!(modified.deactivated, 1);

    let updated: (i64, f64, String, bool, DateTime<Utc>) = sqlx::query_as(
        "SELECT id, value::float8, source_url, active, fetched_at
         FROM network_facility_energy
         WHERE source_key = $1 AND metric = 'IT_POWER_KW' AND period_year = 2024",
    )
    .bind(TEST_SOURCE)
    .fetch_one(&pool)
    .await
    .expect("read updated IT row");
    assert_eq!(updated.0, it_power_id, "upsert must update in place");
    assert_eq!(updated.1, 550.0);
    assert_eq!(
        updated.2,
        "https://example.test/disclosures/alpha-power-2024-v2"
    );
    assert!(updated.3);
    assert!(updated.4 > old_it_fetched);
    let pue_active: bool =
        sqlx::query_scalar("SELECT active FROM network_facility_energy WHERE id = $1")
            .bind(pue_id)
            .fetch_one(&pool)
            .await
            .expect("read PUE active");
    assert!(!pue_active, "omitted metric must be soft-deleted");
    let rack: (f64, String, i16, bool) = sqlx::query_as(
        "SELECT value::float8, unit, period_year, active
         FROM network_facility_energy
         WHERE source_key = $1 AND metric = 'RACK_COUNT' AND period_year = 2025",
    )
    .bind(TEST_SOURCE)
    .fetch_one(&pool)
    .await
    .expect("read new rack row");
    assert_eq!(rack, (42.0, "racks".to_string(), 2025, true));
    let active_inactive: (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE active), count(*) FILTER (WHERE NOT active)
         FROM network_facility_energy WHERE source_key = $1",
    )
    .bind(TEST_SOURCE)
    .fetch_one(&pool)
    .await
    .expect("count active/inactive energy");
    assert_eq!(active_inactive, (3, 1));
    let alt_after: (f64, bool) =
        sqlx::query_as("SELECT value::float8, active FROM network_facility_energy WHERE id = $1")
            .bind(alt_id)
            .fetch_one(&pool)
            .await
            .expect("read alternate source after import");
    assert_eq!(alt_after, (111.0, true));

    let latest_audit: (String, Value) = sqlx::query_as(
        "SELECT file_sha256::text, record_counts FROM network_import_runs
         WHERE source_key = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(TEST_SOURCE)
    .fetch_one(&pool)
    .await
    .expect("read latest audit");
    assert_eq!(latest_audit.0, sha256_hex(&second_bytes));
    assert_eq!(latest_audit.1["deactivated"], 1);

    let third = import_energy(
        &pool,
        options(
            TEST_SOURCE,
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "energy-synthetic-v2",
            Some("2027.01"),
            false,
        ),
        &second_bytes,
    )
    .await
    .expect("second idempotent energy import");
    assert_eq!(third.accepted, 3);
    assert_eq!(third.deactivated, 0);
    assert_eq!(
        scalar_list_count(&pool, "network_facility_energy", TEST_SOURCE).await,
        4
    );
    assert_eq!(audit_rows_count(&pool, TEST_SOURCE).await, 4);
    assert_eq!(unrelated_counts(&pool).await, unrelated_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::type_complexity)]
async fn context_import_all_kinds_upserts_and_soft_deletes_only_own_source_and_type(pool: PgPool) {
    let seeded = seed_fixture(&pool).await;
    let unrelated_before = unrelated_counts(&pool).await;

    let hidden_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_facility_context (
             facility_id, source_key, context_type, value, unit, period_year, provenance
         ) VALUES ($1, 'GLOBAL_ENERGY_MONITOR', 'WATER_RISK', 9.9, 'score', 2024, 'SOURCE')
         RETURNING id",
    )
    .bind(seeded.alpha)
    .fetch_one(&pool)
    .await
    .expect("insert other-source context row");

    let water_bytes = fixture("context.json");
    let water = import_context(
        &pool,
        options(
            "WRI_AQUEDUCT",
            FacilityContextKind::WaterRisk,
            FacilityContextFormat::Json,
            "water-synthetic-v1",
            Some("2026.12"),
            false,
        ),
        &water_bytes,
    )
    .await
    .expect("water risk import");
    assert_eq!(water.accepted, 3);
    assert_eq!(water.rejected, 0);
    assert_eq!(water.deactivated, 0);
    let water_rows: Vec<(i64, f64, String, Option<i16>, String, bool)> = sqlx::query_as(
        "SELECT facility_id, value::float8, provenance, period_year, unit, active
         FROM network_facility_context
         WHERE source_key = 'WRI_AQUEDUCT' AND context_type = 'WATER_RISK'
         ORDER BY period_year NULLS FIRST, id",
    )
    .fetch_all(&pool)
    .await
    .expect("read water rows");
    assert_eq!(
        water_rows,
        vec![
            (
                seeded.alpha,
                2.4,
                "SOURCE".to_string(),
                None,
                "score".to_string(),
                true
            ),
            (
                seeded.alpha,
                1.8,
                "DERIVED".to_string(),
                Some(2023),
                "score".to_string(),
                true
            ),
            (
                seeded.alpha,
                2.1,
                "SOURCE".to_string(),
                Some(2024),
                "score".to_string(),
                true
            ),
        ]
    );
    let water_audit: (String, String, String, Value) = sqlx::query_as(
        "SELECT import_kind::text, file_sha256::text, dataset_name, record_counts
         FROM network_import_runs WHERE source_key = 'WRI_AQUEDUCT' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("read water audit");
    assert_eq!(water_audit.0, "ENERGY");
    assert_eq!(water_audit.1, sha256_hex(&water_bytes));
    assert_eq!(water_audit.2, "water-synthetic-v1");
    assert_eq!(water_audit.3["accepted"], 3);

    let grid_bytes = fixture("grid.csv");
    let grid = import_context(
        &pool,
        options(
            "OSM",
            FacilityContextKind::Grid,
            FacilityContextFormat::Csv,
            "grid-synthetic-v1",
            None,
            false,
        ),
        &grid_bytes,
    )
    .await
    .expect("grid import");
    assert_eq!(grid.accepted, 2);
    assert_eq!(grid.deactivated, 0);
    let grid_rows: Vec<(i64, f64, String, Option<i16>, String, String, bool)> = sqlx::query_as(
        "SELECT facility_id, value::float8, unit, period_year, provenance, context_type, active
         FROM network_facility_context
         WHERE source_key = 'OSM'
         ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .expect("read grid rows");
    assert_eq!(
        grid_rows,
        vec![
            (
                seeded.alpha,
                1.2,
                "km".to_string(),
                Some(2024),
                "DERIVED".to_string(),
                "GRID_PROXIMITY".to_string(),
                true,
            ),
            (
                seeded.beta,
                2.5,
                "km".to_string(),
                Some(2023),
                "DERIVED".to_string(),
                "GRID_PROXIMITY".to_string(),
                true,
            ),
        ]
    );
    let grid_alpha_id: i64 = sqlx::query_scalar(
        "SELECT id FROM network_facility_context
         WHERE source_key = 'OSM' AND facility_id = $1",
    )
    .bind(seeded.alpha)
    .fetch_one(&pool)
    .await
    .expect("read grid alpha id");
    let grid_beta_id: i64 = sqlx::query_scalar(
        "SELECT id FROM network_facility_context
         WHERE source_key = 'OSM' AND facility_id = $1",
    )
    .bind(seeded.beta)
    .fetch_one(&pool)
    .await
    .expect("read grid beta id");

    let power_bytes = fixture("power_plant.csv");
    let power = import_context(
        &pool,
        options(
            "WRI_POWER_PLANTS",
            FacilityContextKind::PowerPlant,
            FacilityContextFormat::Csv,
            "power-synthetic-v1",
            Some("v1.3.0"),
            false,
        ),
        &power_bytes,
    )
    .await
    .expect("power plant import");
    assert_eq!(power.accepted, 2);
    assert_eq!(power.deactivated, 0);
    let power_rows: Vec<(i64, f64, String, Option<i16>, String, bool)> = sqlx::query_as(
        "SELECT facility_id, value::float8, unit, period_year, provenance, active
         FROM network_facility_context
         WHERE source_key = 'WRI_POWER_PLANTS'
         ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .expect("read power plant rows");
    assert_eq!(
        power_rows,
        vec![
            (
                seeded.alpha,
                8.4,
                "km".to_string(),
                Some(2021),
                "DERIVED".to_string(),
                true,
            ),
            (
                seeded.beta,
                12.5,
                "km".to_string(),
                Some(2021),
                "DERIVED".to_string(),
                true,
            ),
        ]
    );
    let power_audit: (String, String) = sqlx::query_as(
        "SELECT file_sha256::text, import_kind::text FROM network_import_runs
         WHERE source_key = 'WRI_POWER_PLANTS' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("read power audit");
    assert_eq!(
        power_audit,
        (sha256_hex(&power_bytes), "ENERGY".to_string())
    );

    let solar_payload = json!({
        "rows": [{
            "facility_ref": "fac:alpha",
            "context_type": "SOLAR_PVOUT",
            "value": 3.2,
            "unit": "kWh/kWp/day",
            "period_year": 2024,
            "provenance": "SOURCE"
        }]
    });
    let solar = import_context(
        &pool,
        options(
            "GLOBAL_SOLAR_ATLAS",
            FacilityContextKind::Solar,
            FacilityContextFormat::Json,
            "solar-synthetic",
            None,
            false,
        ),
        &serde_json::to_vec(&solar_payload).unwrap(),
    )
    .await
    .expect("solar import");
    assert_eq!(solar.accepted, 1);

    let wind_bytes = context_csv(&["fac:alpha,WIND_POWER_DENSITY,420,W/m2,2024,SOURCE"]);
    let wind = import_context(
        &pool,
        options(
            "GLOBAL_WIND_ATLAS",
            FacilityContextKind::Wind,
            FacilityContextFormat::Csv,
            "wind-synthetic",
            None,
            false,
        ),
        &wind_bytes,
    )
    .await
    .expect("wind import");
    assert_eq!(wind.accepted, 1);

    let type_counts: Vec<(String, i64)> = sqlx::query_as(
        "SELECT context_type, count(*) FILTER (WHERE active)
         FROM network_facility_context
         GROUP BY context_type
         ORDER BY context_type",
    )
    .fetch_all(&pool)
    .await
    .expect("count context types");
    assert_eq!(
        type_counts,
        vec![
            ("GRID_PROXIMITY".to_string(), 2),
            ("POWER_PLANT_PROXIMITY".to_string(), 2),
            ("SOLAR_PVOUT".to_string(), 1),
            ("WATER_RISK".to_string(), 4),
            ("WIND_POWER_DENSITY".to_string(), 1),
        ]
    );
    let hidden_still: (f64, bool) =
        sqlx::query_as("SELECT value::float8, active FROM network_facility_context WHERE id = $1")
            .bind(hidden_id)
            .fetch_one(&pool)
            .await
            .expect("read other-source context row");
    assert_eq!(hidden_still, (9.9, true));

    let reduced_grid = b"facility_ref,distance_km,max_voltage_kv,period_year\n\
fac:alpha,1.5,400,2024\n"
        .to_vec();
    let grid_v2 = import_context(
        &pool,
        options(
            "OSM",
            FacilityContextKind::Grid,
            FacilityContextFormat::Csv,
            "grid-synthetic-v2",
            None,
            false,
        ),
        &reduced_grid,
    )
    .await
    .expect("reduced grid import");
    assert_eq!(grid_v2.accepted, 1);
    assert_eq!(grid_v2.deactivated, 1);
    let grid_alpha: (i64, f64, bool) = sqlx::query_as(
        "SELECT id, value::float8, active FROM network_facility_context
         WHERE source_key = 'OSM' AND facility_id = $1",
    )
    .bind(seeded.alpha)
    .fetch_one(&pool)
    .await
    .expect("read updated grid alpha");
    assert_eq!(grid_alpha, (grid_alpha_id, 1.5, true));
    let grid_beta_active: bool =
        sqlx::query_scalar("SELECT active FROM network_facility_context WHERE id = $1")
            .bind(grid_beta_id)
            .fetch_one(&pool)
            .await
            .expect("read grid beta active");
    assert!(!grid_beta_active, "omitted grid row must be soft-deleted");

    for (source, table, expected_active) in [
        ("WRI_AQUEDUCT", "water", 3_i64),
        ("WRI_POWER_PLANTS", "power", 2_i64),
        ("GLOBAL_SOLAR_ATLAS", "solar", 1_i64),
        ("GLOBAL_WIND_ATLAS", "wind", 1_i64),
        ("OSM", "grid", 1_i64),
    ] {
        let active: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM network_facility_context
             WHERE source_key = $1 AND active",
        )
        .bind(source)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("count {table} active: {error}"));
        assert_eq!(active, expected_active, "{table} active rows preserved");
    }
    let hidden_after: (f64, bool) =
        sqlx::query_as("SELECT value::float8, active FROM network_facility_context WHERE id = $1")
            .bind(hidden_id)
            .fetch_one(&pool)
            .await
            .expect("read other-source context after grid reimport");
    assert_eq!(hidden_after, (9.9, true));

    let grid_audit: Value = sqlx::query_scalar(
        "SELECT record_counts FROM network_import_runs
         WHERE source_key = 'OSM' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("read latest grid audit");
    assert_eq!(grid_audit["deactivated"], 1);
    assert_eq!(grid_audit["accepted"], 1);

    let power_again = import_context(
        &pool,
        options(
            "WRI_POWER_PLANTS",
            FacilityContextKind::PowerPlant,
            FacilityContextFormat::Csv,
            "power-synthetic-v2",
            Some("v1.3.0"),
            false,
        ),
        &power_bytes,
    )
    .await
    .expect("idempotent power plant import");
    assert_eq!(power_again.accepted, 2);
    assert_eq!(power_again.deactivated, 0);
    assert_eq!(audit_rows_count(&pool, "WRI_POWER_PLANTS").await, 2);
    assert_eq!(audit_rows_count(&pool, "WRI_AQUEDUCT").await, 1);
    assert_eq!(audit_rows_count(&pool, "OSM").await, 2);
    assert_eq!(audit_rows_count(&pool, "GLOBAL_SOLAR_ATLAS").await, 1);
    assert_eq!(audit_rows_count(&pool, "GLOBAL_WIND_ATLAS").await, 1);
    assert_eq!(unrelated_counts(&pool).await, unrelated_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn dry_run_and_source_gates_block_writes_and_preserve_existing_rows(pool: PgPool) {
    let seeded = seed_fixture(&pool).await;
    sqlx::query(
        "INSERT INTO source_catalog (
             key, name, category, license, attribution, enabled, auth_mode,
             key_free, terms_url, license_status, privacy_review,
             data_freshness, refresh_interval_secs, daily_budget,
             stale_after_secs, confidence, consent_required,
             consent_reference, consent_date
         ) VALUES (
             'TEST_ENERGY_CONSENT', 'Synthetic consent source', 'NETWORK_INFRA',
             'Synthetic consent license', 'Synthetic consent attribution', true,
             'FREE_NO_KEY', true, 'https://example.test/terms', 'pending',
             'Synthetic consent fixture; no PII/raw.', 'YEARLY', 31536000, 1,
             31536000, 'MEDIUM', true, NULL, NULL
         )",
    )
    .execute(&pool)
    .await
    .expect("insert pending consent-required source");
    let unrelated_before = unrelated_counts(&pool).await;
    let energy_bytes = fixture("energy.csv");
    let context_bytes = fixture("context.json");

    let energy_dry = import_energy(
        &pool,
        options(
            TEST_SOURCE,
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "dry-energy",
            None,
            true,
        ),
        &energy_bytes,
    )
    .await
    .expect("dry-run energy");
    assert_eq!(energy_dry.accepted, 3);
    assert_eq!(energy_dry.deactivated, 0);
    assert_eq!(
        scalar_list_count(&pool, "network_facility_energy", TEST_SOURCE).await,
        0
    );
    assert_eq!(audit_rows_count(&pool, TEST_SOURCE).await, 0);

    let context_dry = import_context(
        &pool,
        options(
            "WRI_AQUEDUCT",
            FacilityContextKind::WaterRisk,
            FacilityContextFormat::Json,
            "dry-water",
            None,
            true,
        ),
        &context_bytes,
    )
    .await
    .expect("dry-run context");
    assert_eq!(context_dry.accepted, 3);
    assert_eq!(
        scalar_list_count(&pool, "network_facility_context", "WRI_AQUEDUCT").await,
        0
    );
    assert_eq!(audit_rows_count(&pool, "WRI_AQUEDUCT").await, 0);

    let baseline = import_energy(
        &pool,
        options(
            TEST_SOURCE,
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "baseline-energy",
            None,
            false,
        ),
        &energy_bytes,
    )
    .await
    .expect("baseline energy import");
    assert_eq!(baseline.accepted, 3);
    let baseline_rows: Vec<(i64, f64, bool, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, value::float8, active, fetched_at
         FROM network_facility_energy WHERE source_key = $1 ORDER BY id",
    )
    .bind(TEST_SOURCE)
    .fetch_all(&pool)
    .await
    .expect("capture baseline energy rows");
    let modified = b"facility_ref,metric,value,unit,period_year,provenance,source_url\n\
fac:alpha,IT_POWER_KW,999,kW,2024,SOURCE,\n"
        .to_vec();
    let modified_dry = import_energy(
        &pool,
        options(
            TEST_SOURCE,
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "modified-dry",
            None,
            true,
        ),
        &modified,
    )
    .await
    .expect("dry-run modified energy");
    assert_eq!(modified_dry.accepted, 1);
    assert_eq!(modified_dry.deactivated, 0);
    let after_dry: Vec<(i64, f64, bool, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, value::float8, active, fetched_at
         FROM network_facility_energy WHERE source_key = $1 ORDER BY id",
    )
    .bind(TEST_SOURCE)
    .fetch_all(&pool)
    .await
    .expect("read energy rows after dry-run");
    assert_eq!(after_dry, baseline_rows);
    assert_eq!(audit_rows_count(&pool, TEST_SOURCE).await, 1);

    for (source, dry_run) in [
        ("FACILITY_ENERGY_PUBLIC", false),
        ("FACILITY_ENERGY_PUBLIC", true),
        ("GLOBAL_ENERGY_MONITOR", false),
        ("EU_EED_DC_REPORTING", true),
    ] {
        let error = import_energy(
            &pool,
            options(
                source,
                FacilityContextKind::Energy,
                FacilityContextFormat::Csv,
                "blocked",
                None,
                dry_run,
            ),
            &energy_bytes,
        )
        .await
        .expect_err("blocked energy source");
        assert_eq!(error.to_string(), format!("source gate blocked: {source}"));
    }
    let missing = import_energy(
        &pool,
        options(
            "NO_SUCH_ENERGY_SOURCE",
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "missing",
            None,
            false,
        ),
        &energy_bytes,
    )
    .await
    .expect_err("missing energy source");
    assert_eq!(
        missing.to_string(),
        "source not found: NO_SUCH_ENERGY_SOURCE"
    );

    for (kind, source, bytes, format) in [
        (
            FacilityContextKind::WaterRisk,
            "WRI_AQUEDUCT",
            context_bytes.clone(),
            FacilityContextFormat::Json,
        ),
        (
            FacilityContextKind::Solar,
            "GLOBAL_SOLAR_ATLAS",
            context_csv(&["fac:alpha,SOLAR_PVOUT,3.2,kWh/kWp/day,2024,SOURCE"]),
            FacilityContextFormat::Csv,
        ),
        (
            FacilityContextKind::Wind,
            "GLOBAL_WIND_ATLAS",
            context_csv(&["fac:alpha,WIND_POWER_DENSITY,420,W/m2,2024,SOURCE"]),
            FacilityContextFormat::Csv,
        ),
        (
            FacilityContextKind::Grid,
            "OSM",
            fixture("grid.csv"),
            FacilityContextFormat::Csv,
        ),
        (
            FacilityContextKind::PowerPlant,
            "WRI_POWER_PLANTS",
            fixture("power_plant.csv"),
            FacilityContextFormat::Csv,
        ),
    ] {
        sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = $1")
            .bind(source)
            .execute(&pool)
            .await
            .expect("disable context source");
        let error = import_context(
            &pool,
            options(source, kind, format, "blocked-context", None, false),
            &bytes,
        )
        .await
        .expect_err("disabled context source");
        assert_eq!(error.to_string(), format!("source gate blocked: {source}"));
        sqlx::query("UPDATE source_catalog SET enabled = true WHERE key = $1")
            .bind(source)
            .execute(&pool)
            .await
            .expect("restore context source");
    }

    // An approved consent-required facility source needs recorded consent
    // evidence: without it the gate must reject both dry runs and writes.
    let missing_consent_error = import_energy(
        &pool,
        options(
            "TEST_ENERGY_CONSENT",
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "consent-missing-dry",
            None,
            true,
        ),
        &energy_bytes,
    )
    .await
    .expect_err("missing consent must block dry run");
    assert_eq!(
        missing_consent_error.to_string(),
        "source gate blocked: TEST_ENERGY_CONSENT"
    );
    let missing_consent_write = import_energy(
        &pool,
        options(
            "TEST_ENERGY_CONSENT",
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "consent-missing-write",
            None,
            false,
        ),
        &energy_bytes,
    )
    .await
    .expect_err("missing consent must block write");
    assert_eq!(
        missing_consent_write.to_string(),
        "source gate blocked: TEST_ENERGY_CONSENT"
    );
    assert_eq!(
        scalar_list_count(&pool, "network_facility_energy", "TEST_ENERGY_CONSENT").await,
        0
    );
    assert_eq!(audit_rows_count(&pool, "TEST_ENERGY_CONSENT").await, 0);

    sqlx::query(
        "UPDATE source_catalog
         SET license_status = 'approved', consent_reference = 'synthetic-consent',
             consent_date = '2026-12-01'
         WHERE key = 'TEST_ENERGY_CONSENT'",
    )
    .execute(&pool)
    .await
    .expect("approve consent-required source with evidence");

    let consent_import = import_energy(
        &pool,
        options(
            "TEST_ENERGY_CONSENT",
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "consent-energy",
            None,
            false,
        ),
        &energy_bytes,
    )
    .await
    .expect("approved consent-required source imports");
    assert_eq!(consent_import.accepted, 3);
    assert_eq!(
        scalar_list_count(&pool, "network_facility_energy", "TEST_ENERGY_CONSENT").await,
        3
    );

    let mismatch = import_context(
        &pool,
        options(
            "WRI_AQUEDUCT",
            FacilityContextKind::Grid,
            FacilityContextFormat::Csv,
            "mismatch",
            None,
            false,
        ),
        &fixture("grid.csv"),
    )
    .await
    .expect_err("kind/source mismatch");
    assert!(
        mismatch.to_string().contains("source does not match kind"),
        "{mismatch}"
    );
    let missing_context = import_context(
        &pool,
        options(
            "NO_SUCH_CONTEXT_SOURCE",
            FacilityContextKind::WaterRisk,
            FacilityContextFormat::Json,
            "missing-context",
            None,
            false,
        ),
        &context_bytes,
    )
    .await
    .expect_err("missing context source");
    assert_eq!(
        missing_context.to_string(),
        "source not found: NO_SUCH_CONTEXT_SOURCE"
    );

    let energy_with_context_options = import_energy(
        &pool,
        options(
            "WRI_AQUEDUCT",
            FacilityContextKind::WaterRisk,
            FacilityContextFormat::Json,
            "wrong-import",
            None,
            false,
        ),
        &context_bytes,
    )
    .await
    .expect_err("import_energy requires energy kind");
    assert!(
        energy_with_context_options
            .to_string()
            .contains("kind energy is required"),
        "{energy_with_context_options}"
    );
    let context_with_energy_options = import_context(
        &pool,
        options(
            TEST_SOURCE,
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "wrong-import",
            None,
            false,
        ),
        &energy_bytes,
    )
    .await
    .expect_err("import_context requires context kind");
    assert!(
        context_with_energy_options
            .to_string()
            .contains("kind energy must use"),
        "{context_with_energy_options}"
    );

    assert_eq!(
        scalar_list_count(&pool, "network_facility_energy", TEST_SOURCE).await,
        3
    );
    for source in [
        "WRI_AQUEDUCT",
        "GLOBAL_SOLAR_ATLAS",
        "GLOBAL_WIND_ATLAS",
        "OSM",
        "WRI_POWER_PLANTS",
        "FACILITY_ENERGY_PUBLIC",
        "GLOBAL_ENERGY_MONITOR",
        "EU_EED_DC_REPORTING",
    ] {
        assert_eq!(
            scalar_list_count(&pool, "network_facility_context", source).await,
            0,
            "{source} must have no context rows"
        );
    }
    assert_eq!(audit_rows_count(&pool, "WRI_AQUEDUCT").await, 0);
    assert_eq!(audit_rows_count(&pool, "OSM").await, 0);
    assert_eq!(unrelated_counts(&pool).await, unrelated_before);
    let _ = seeded;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::type_complexity)]
async fn facility_resolution_by_id_external_id_issues_without_fabricating(pool: PgPool) {
    let seeded = seed_fixture(&pool).await;
    let _ = insert_facility(&pool, "PEERINGDB", "fac:ambig", true).await;
    let _ = insert_facility(&pool, "OSM", "fac:ambig", true).await;
    let facilities_before: i64 = sqlx::query_scalar("SELECT count(*) FROM network_facilities")
        .fetch_one(&pool)
        .await
        .expect("count facilities");
    let unrelated_before = unrelated_counts(&pool).await;

    let alpha_ref = seeded.alpha.to_string();
    let inactive_ref = seeded.inactive.to_string();
    let energy_bytes = format!(
        "facility_ref,metric,value,unit,period_year,provenance,source_url\n\
{alpha_ref},IT_POWER_KW,100,kW,2024,SOURCE,\n\
fac:beta,PUE,1.2,ratio,2024,SOURCE,\n\
SECRET_MISSING_REF,TOTAL_POWER_MW,1,MW,2024,SOURCE,\n\
fac:ambig,TOTAL_POWER_MW,2,MW,2024,SOURCE,\n\
fac:inactive,TOTAL_POWER_MW,3,MW,2024,SOURCE,\n\
{inactive_ref},TOTAL_POWER_MW,4,MW,2024,SOURCE,\n\
{alpha_ref},IT_POWER_KW,200,kW,2024,SOURCE,\n\
9999999,TOTAL_POWER_MW,5,MW,2024,SOURCE,\n"
    )
    .into_bytes();
    let summary = import_energy(
        &pool,
        options(
            TEST_SOURCE,
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "resolution-energy",
            None,
            false,
        ),
        &energy_bytes,
    )
    .await
    .expect("energy import with resolution issues");
    assert_eq!(summary.accepted, 2);
    assert_eq!(summary.rejected, 5);
    assert_eq!(summary.skipped, 1);
    let error_codes = codes(&summary.errors);
    assert_eq!(
        error_codes
            .iter()
            .filter(|code| **code == "unresolved_facility")
            .count(),
        4,
        "{summary:?}"
    );
    assert_eq!(
        error_codes
            .iter()
            .filter(|code| **code == "ambiguous_facility")
            .count(),
        1,
        "{summary:?}"
    );
    let issue_json = serde_json::to_string(&summary.errors).unwrap();
    assert_no_secret_text(&issue_json, &["SECRET_MISSING_REF"]);
    assert!(
        summary.errors.iter().all(|issue| issue.row.is_some()),
        "all issues preserve row numbers"
    );
    assert_eq!(
        summary
            .errors
            .iter()
            .map(|issue| issue.row.expect("row number"))
            .collect::<Vec<_>>(),
        vec![4, 5, 6, 7, 9],
        "import-level issues must keep original mixed-file row numbers"
    );

    let stored: Vec<(i64, String, f64)> = sqlx::query_as(
        "SELECT facility_id, metric, value::float8
         FROM network_facility_energy
         WHERE source_key = $1
         ORDER BY metric",
    )
    .bind(TEST_SOURCE)
    .fetch_all(&pool)
    .await
    .expect("read resolved energy rows");
    assert_eq!(
        stored,
        vec![
            (seeded.alpha, "IT_POWER_KW".to_string(), 100.0),
            (seeded.beta, "PUE".to_string(), 1.2),
        ],
        "first duplicate wins and unresolved rows are skipped"
    );
    let resolution_audit: Value = sqlx::query_scalar(
        "SELECT record_counts FROM network_import_runs
         WHERE source_key = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(TEST_SOURCE)
    .fetch_one(&pool)
    .await
    .expect("read resolution audit");
    assert_eq!(resolution_audit["accepted"], 2);
    assert_eq!(resolution_audit["rejected"], 5);
    assert_eq!(resolution_audit["skipped"], 1);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM network_facilities")
            .fetch_one(&pool)
            .await
            .expect("count facilities"),
        facilities_before,
        "importer must not fabricate facilities"
    );

    let context_bytes = b"facility_ref,context_type,value,unit,period_year,provenance\n\
fac:alpha,WATER_RISK,2.1,score,2024,SOURCE\n\
fac:alpha,WATER_RISK,2.4,score,,SOURCE\n\
fac:alpha,WATER_RISK,2.5,score,,SOURCE\n\
SECRET_CTX_MISSING,WATER_RISK,1,score,2024,SOURCE\n\
fac:ambig,WATER_RISK,1,score,2024,SOURCE\n"
        .to_vec();
    let context_summary = import_context(
        &pool,
        options(
            "WRI_AQUEDUCT",
            FacilityContextKind::WaterRisk,
            FacilityContextFormat::Csv,
            "resolution-context",
            None,
            false,
        ),
        &context_bytes,
    )
    .await
    .expect("context import with resolution issues");
    assert_eq!(context_summary.accepted, 2);
    assert_eq!(context_summary.rejected, 2);
    assert_eq!(context_summary.skipped, 1);
    let context_codes = codes(&context_summary.errors);
    assert!(context_codes.contains(&"unresolved_facility"));
    assert!(context_codes.contains(&"ambiguous_facility"));
    assert_eq!(
        context_summary
            .errors
            .iter()
            .map(|issue| issue.row.expect("row number"))
            .collect::<Vec<_>>(),
        vec![5, 6],
        "context import-level issues keep original mixed-file row numbers"
    );
    assert_no_secret_text(
        &serde_json::to_string(&context_summary.errors).unwrap(),
        &["SECRET_CTX_MISSING"],
    );
    let context_rows: Vec<(i64, f64, Option<i16>)> = sqlx::query_as(
        "SELECT facility_id, value::float8, period_year
         FROM network_facility_context
         WHERE source_key = 'WRI_AQUEDUCT' AND context_type = 'WATER_RISK'
         ORDER BY period_year NULLS FIRST",
    )
    .fetch_all(&pool)
    .await
    .expect("read resolved context rows");
    assert_eq!(
        context_rows,
        vec![(seeded.alpha, 2.4, None), (seeded.alpha, 2.1, Some(2024))]
    );
    let context_audit: Value = sqlx::query_scalar(
        "SELECT record_counts FROM network_import_runs
         WHERE source_key = 'WRI_AQUEDUCT' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("read context audit");
    assert_eq!(context_audit["accepted"], 2);
    assert_eq!(context_audit["rejected"], 2);
    assert_eq!(context_audit["skipped"], 1);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM network_facilities")
            .fetch_one(&pool)
            .await
            .expect("count facilities after context"),
        facilities_before
    );
    assert_eq!(unrelated_counts(&pool).await, unrelated_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn invalid_forbidden_and_mismatched_inputs_fail_cleanly_without_writes(pool: PgPool) {
    let seeded = seed_fixture(&pool).await;
    let _ = seeded;
    let energy_bytes = fixture_bytes("energy.csv");
    let context_bytes = fixture_bytes("context.json");

    let baseline_energy = import_energy(
        &pool,
        options(
            TEST_SOURCE,
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "baseline",
            None,
            false,
        ),
        &energy_bytes,
    )
    .await
    .expect("baseline energy");
    assert_eq!(baseline_energy.accepted, 3);
    let baseline_context = import_context(
        &pool,
        options(
            "WRI_AQUEDUCT",
            FacilityContextKind::WaterRisk,
            FacilityContextFormat::Json,
            "baseline",
            None,
            false,
        ),
        &context_bytes,
    )
    .await
    .expect("baseline context");
    assert_eq!(baseline_context.accepted, 3);
    let energy_before: Vec<(i64, f64, bool, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, value::float8, active, fetched_at
         FROM network_facility_energy WHERE source_key = $1 ORDER BY id",
    )
    .bind(TEST_SOURCE)
    .fetch_all(&pool)
    .await
    .expect("capture energy baseline");
    let context_before: Vec<(i64, f64, bool, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, value::float8, active, fetched_at
         FROM network_facility_context WHERE source_key = 'WRI_AQUEDUCT' ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .expect("capture context baseline");

    let invalid_energy = energy_csv(&[
        "fac:alpha,PUE,0.9,ratio,2024,SOURCE,",
        "fac:alpha,IT_POWER_KW,-5,kW,2024,SOURCE,",
        "fac:alpha,SECRET_BAD_METRIC,1,kW,2024,SOURCE,",
        "fac:alpha,IT_POWER_KW,1,MW,2024,SOURCE,",
        "fac:alpha,IT_POWER_KW,1,kW,1999,SOURCE,",
        "fac:alpha,IT_POWER_KW,1,kW,2024,SECRET_BAD_PROV,",
        "fac:alpha,IT_POWER_KW,1,kW,2024,SOURCE,https://user:SECRET_PASS@example.test/x",
    ]);
    let error = import_energy(
        &pool,
        options(
            TEST_SOURCE,
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "invalid-energy",
            None,
            false,
        ),
        &invalid_energy,
    )
    .await
    .expect_err("all invalid energy rows");
    let message = error.to_string();
    assert!(message.contains("no accepted rows"), "{message}");
    for expected in [
        "invalid_value",
        "invalid_metric",
        "invalid_unit",
        "invalid_period_year",
        "invalid_provenance",
        "invalid_source_url",
    ] {
        assert!(message.contains(expected), "missing {expected}: {message}");
    }
    assert_no_secret_text(
        &message,
        &[
            "SECRET_BAD_METRIC",
            "SECRET_BAD_PROV",
            "SECRET_PASS",
            "0.9",
            "-5",
            "1999",
        ],
    );
    assert_eq!(
        sqlx::query_as::<_, (i64, f64, bool, DateTime<Utc>)>(
            "SELECT id, value::float8, active, fetched_at
             FROM network_facility_energy WHERE source_key = $1 ORDER BY id",
        )
        .bind(TEST_SOURCE)
        .fetch_all(&pool)
        .await
        .expect("read energy after failure"),
        energy_before
    );
    assert_eq!(audit_rows_count(&pool, TEST_SOURCE).await, 1);

    let invalid_context = context_csv(&[
        "fac:alpha,WATER_RISK,0.9,SECRET_UNIT,2024,SOURCE",
        "fac:alpha,SECRET_CONTEXT_TYPE,1,score,2024,SOURCE",
        "fac:alpha,WATER_RISK,-5,score,2024,SOURCE",
        "fac:alpha,WATER_RISK,1,score,1999,SOURCE",
        "fac:alpha,WATER_RISK,1,score,2024,SECRET_PROVENANCE",
    ]);
    let error = import_context(
        &pool,
        options(
            "WRI_AQUEDUCT",
            FacilityContextKind::WaterRisk,
            FacilityContextFormat::Csv,
            "invalid-context",
            None,
            false,
        ),
        &invalid_context,
    )
    .await
    .expect_err("all invalid context rows");
    let message = error.to_string();
    assert!(message.contains("no accepted rows"), "{message}");
    for expected in [
        "invalid_unit",
        "invalid_context_type",
        "invalid_value",
        "invalid_period_year",
        "invalid_provenance",
    ] {
        assert!(message.contains(expected), "missing {expected}: {message}");
    }
    assert_no_secret_text(
        &message,
        &[
            "SECRET_UNIT",
            "SECRET_CONTEXT_TYPE",
            "SECRET_PROVENANCE",
            "-5",
            "1999",
        ],
    );
    assert_eq!(
        sqlx::query_as::<_, (i64, f64, bool, DateTime<Utc>)>(
            "SELECT id, value::float8, active, fetched_at
             FROM network_facility_context WHERE source_key = 'WRI_AQUEDUCT' ORDER BY id",
        )
        .fetch_all(&pool)
        .await
        .expect("read context after failure"),
        context_before
    );
    assert_eq!(audit_rows_count(&pool, "WRI_AQUEDUCT").await, 1);

    let forbidden_energy =
        b"facility_ref,metric,value,unit,period_year,provenance,source_url,email\n\
fac:alpha,IT_POWER_KW,1,kW,2024,SOURCE,,SECRET_DB_EMAIL\n";
    let error = import_energy(
        &pool,
        options(
            TEST_SOURCE,
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "forbidden-energy",
            None,
            false,
        ),
        forbidden_energy,
    )
    .await
    .expect_err("forbidden energy column");
    assert!(error.to_string().contains("forbidden_pii_field"), "{error}");
    assert_no_secret_text(&error.to_string(), &["SECRET_DB_EMAIL"]);

    let forbidden_context = json!({
        "rows": [{
            "facility_ref": "fac:alpha",
            "context_type": "WATER_RISK",
            "value": 1,
            "unit": "score",
            "period_year": 2024,
            "provenance": "SOURCE",
            "notes": "SECRET_DB_NOTES"
        }]
    });
    let error = import_context(
        &pool,
        options(
            "WRI_AQUEDUCT",
            FacilityContextKind::WaterRisk,
            FacilityContextFormat::Json,
            "forbidden-context",
            None,
            false,
        ),
        &serde_json::to_vec(&forbidden_context).unwrap(),
    )
    .await
    .expect_err("forbidden context field");
    assert!(error.to_string().contains("forbidden_pii_field"), "{error}");
    assert_no_secret_text(&error.to_string(), &["SECRET_DB_NOTES"]);

    let error = import_energy(
        &pool,
        options(
            TEST_SOURCE,
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "malformed",
            None,
            false,
        ),
        b"not,csv SECRET_RAW_HEADER\n",
    )
    .await
    .expect_err("unexpected/missing header");
    assert_no_secret_text(&error.to_string(), &["SECRET_RAW_HEADER"]);

    let mismatch_grid = context_csv(&["fac:alpha,WATER_RISK,1,score,2024,SOURCE"]);
    let error = import_context(
        &pool,
        options(
            "OSM",
            FacilityContextKind::Grid,
            FacilityContextFormat::Csv,
            "mismatch-grid",
            None,
            false,
        ),
        &mismatch_grid,
    )
    .await
    .expect_err("grid kind with water context type");
    assert!(
        error.to_string().contains("context_type_mismatch"),
        "{error}"
    );

    let sourced_grid = context_csv(&["fac:alpha,GRID_PROXIMITY,1,km,2024,SOURCE"]);
    let error = import_context(
        &pool,
        options(
            "OSM",
            FacilityContextKind::Grid,
            FacilityContextFormat::Csv,
            "sourced-grid",
            None,
            false,
        ),
        &sourced_grid,
    )
    .await
    .expect_err("grid kind with SOURCE provenance");
    assert!(error.to_string().contains("invalid_provenance"), "{error}");

    let grid_for_water = fixture_bytes("grid.csv");
    let error = import_context(
        &pool,
        options(
            "WRI_AQUEDUCT",
            FacilityContextKind::WaterRisk,
            FacilityContextFormat::Csv,
            "grid-for-water",
            None,
            false,
        ),
        &grid_for_water,
    )
    .await
    .expect_err("water risk kind with grid rows");
    assert!(error.to_string().contains("unexpected_column"), "{error}");

    let generic_power = context_csv(&["fac:alpha,POWER_PLANT_PROXIMITY,8.4,km,,DERIVED"]);
    let power = import_context(
        &pool,
        options(
            "WRI_POWER_PLANTS",
            FacilityContextKind::PowerPlant,
            FacilityContextFormat::Csv,
            "generic-power",
            None,
            false,
        ),
        &generic_power,
    )
    .await
    .expect("generic power plant context defaults 2021");
    assert_eq!(power.accepted, 1);
    let power_year: Option<i16> = sqlx::query_scalar(
        "SELECT period_year FROM network_facility_context
         WHERE source_key = 'WRI_POWER_PLANTS' AND context_type = 'POWER_PLANT_PROXIMITY'",
    )
    .fetch_one(&pool)
    .await
    .expect("read power year");
    assert_eq!(power_year, Some(2021));

    let mixed = energy_csv(&[
        "fac:alpha,IT_POWER_KW,500,kW,2024,SOURCE,https://example.test/disclosures/alpha-power-2024",
        "fac:beta,WATER_M3_YEAR,12000,m3,2024,SELF_REPORTED,",
        "fac:alpha,RACK_COUNT,42,racks,2025,SELF_REPORTED,",
        "fac:alpha,PUE,0.9,ratio,2025,SOURCE,",
    ]);
    let mixed_summary = import_energy(
        &pool,
        options(
            TEST_SOURCE,
            FacilityContextKind::Energy,
            FacilityContextFormat::Csv,
            "mixed-energy",
            None,
            false,
        ),
        &mixed,
    )
    .await
    .expect("mixed valid/invalid energy import");
    assert_eq!(mixed_summary.accepted, 3);
    assert_eq!(mixed_summary.rejected, 1);
    assert_eq!(
        mixed_summary.deactivated, 0,
        "mixed snapshot with rejected rows must not soft-delete omitted rows"
    );
    assert_eq!(mixed_summary.errors[0].code, "invalid_value");
    assert_eq!(
        mixed_summary.errors[0].row,
        Some(5),
        "parser issue keeps original CSV line number"
    );
    assert_no_secret_text(
        &serde_json::to_string(&mixed_summary.errors).unwrap(),
        &["0.9"],
    );
    let old_pue_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_facility_energy
         WHERE source_key = $1 AND metric = 'PUE' AND period_year = 2024 AND active",
    )
    .bind(TEST_SOURCE)
    .fetch_one(&pool)
    .await
    .expect("count valid PUE");
    let invalid_pue_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_facility_energy
         WHERE source_key = $1 AND metric = 'PUE' AND period_year = 2025",
    )
    .bind(TEST_SOURCE)
    .fetch_one(&pool)
    .await
    .expect("count invalid PUE");
    assert_eq!(
        old_pue_count, 1,
        "existing PUE omitted from a mixed snapshot stays active"
    );
    assert_eq!(invalid_pue_count, 0);
    let rack_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_facility_energy
         WHERE source_key = $1 AND metric = 'RACK_COUNT' AND period_year = 2025 AND active",
    )
    .bind(TEST_SOURCE)
    .fetch_one(&pool)
    .await
    .expect("count accepted rack row");
    assert_eq!(rack_count, 1);
}

fn fixture_bytes(name: &str) -> Vec<u8> {
    fixture(name)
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
#[allow(clippy::too_many_lines)]
async fn cli_with_database_imports_gates_and_surfaces_safe_errors(pool: PgPool) {
    seed_fixture(&pool).await;
    let database_url = test_database_url(&pool).await;
    let binary = env!("CARGO_BIN_EXE_network-facility-context-import");
    let unrelated_before = unrelated_counts(&pool).await;

    let energy_bytes = fixture("energy.csv");
    let imported = std::process::Command::new(binary)
        .args([
            "--kind",
            "energy",
            "--source",
            TEST_SOURCE,
            "--format",
            "csv",
            "--file",
            fixture_path("energy.csv").to_str().unwrap(),
            "--dataset-name",
            "cli-energy",
            "--dataset-version",
            "2026.12",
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
    assert_eq!(summary["accepted"], 3);
    assert_eq!(summary["rejected"], 0);
    assert_eq!(summary["skipped"], 0);
    assert_eq!(
        scalar_list_count(&pool, "network_facility_energy", TEST_SOURCE).await,
        3
    );
    let audit: (String, String, String, Option<String>) = sqlx::query_as(
        "SELECT import_kind::text, status::text, file_sha256::text, dataset_version
         FROM network_import_runs WHERE source_key = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(TEST_SOURCE)
    .fetch_one(&pool)
    .await
    .expect("read CLI energy audit");
    assert_eq!(
        audit,
        (
            "ENERGY".to_string(),
            "SUCCEEDED".to_string(),
            sha256_hex(&energy_bytes),
            Some("2026.12".to_string())
        )
    );

    for (kind, source, format, file, expected) in [
        ("water-risk", "WRI_AQUEDUCT", "json", "context.json", 3),
        ("grid", "OSM", "csv", "grid.csv", 2),
        (
            "power-plant",
            "WRI_POWER_PLANTS",
            "csv",
            "power_plant.csv",
            2,
        ),
    ] {
        let bytes = fixture(file);
        let output = std::process::Command::new(binary)
            .args([
                "--kind",
                kind,
                "--source",
                source,
                "--format",
                format,
                "--file",
                fixture_path(file).to_str().unwrap(),
                "--dataset-name",
                &format!("cli-{kind}"),
            ])
            .env("DATABASE_URL", &database_url)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{kind}: stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let summary: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(summary["accepted"], expected, "{kind}");
        let audit_hash: String = sqlx::query_scalar(
            "SELECT file_sha256::text FROM network_import_runs
             WHERE source_key = $1 ORDER BY id DESC LIMIT 1",
        )
        .bind(source)
        .fetch_one(&pool)
        .await
        .unwrap_or_else(|error| panic!("read audit hash for {source}: {error}"));
        assert_eq!(audit_hash, sha256_hex(&bytes), "{kind} audit hash");
    }
    let power_year: Option<i16> = sqlx::query_scalar(
        "SELECT period_year FROM network_facility_context
         WHERE source_key = 'WRI_POWER_PLANTS' AND context_type = 'POWER_PLANT_PROXIMITY'
         ORDER BY id LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("read CLI power plant year");
    assert_eq!(power_year, Some(2021));

    let dir = tempfile::tempdir().unwrap();
    let modified_path = dir.path().join("modified_energy.csv");
    std::fs::write(
        &modified_path,
        energy_csv(&["fac:alpha,IT_POWER_KW,999,kW,2024,SOURCE,"]),
    )
    .unwrap();
    let energy_before: Vec<(i64, f64, bool, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, value::float8, active, fetched_at
         FROM network_facility_energy WHERE source_key = $1 ORDER BY id",
    )
    .bind(TEST_SOURCE)
    .fetch_all(&pool)
    .await
    .expect("capture CLI energy baseline");
    let dry = std::process::Command::new(binary)
        .args([
            "--kind",
            "energy",
            "--source",
            TEST_SOURCE,
            "--format",
            "csv",
            "--file",
            modified_path.to_str().unwrap(),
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
    let dry_summary: Value = serde_json::from_slice(&dry.stdout).unwrap();
    assert_eq!(dry_summary["accepted"], 1);
    assert_eq!(
        sqlx::query_as::<_, (i64, f64, bool, DateTime<Utc>)>(
            "SELECT id, value::float8, active, fetched_at
             FROM network_facility_energy WHERE source_key = $1 ORDER BY id",
        )
        .bind(TEST_SOURCE)
        .fetch_all(&pool)
        .await
        .expect("read energy after CLI dry-run"),
        energy_before
    );
    assert_eq!(audit_rows_count(&pool, TEST_SOURCE).await, 1);

    for (args, expected_stderr) in [
        (
            vec![
                "--kind",
                "energy",
                "--source",
                "FACILITY_ENERGY_PUBLIC",
                "--format",
                "csv",
                "--file",
                fixture_path("energy.csv").to_str().unwrap(),
                "--dataset-name",
                "cli-pending",
            ],
            "source gate blocked: FACILITY_ENERGY_PUBLIC",
        ),
        (
            vec![
                "--kind",
                "energy",
                "--source",
                "FACILITY_ENERGY_PUBLIC",
                "--format",
                "csv",
                "--file",
                fixture_path("energy.csv").to_str().unwrap(),
                "--dataset-name",
                "cli-pending-dry",
                "--dry-run",
            ],
            "source gate blocked: FACILITY_ENERGY_PUBLIC",
        ),
        (
            vec![
                "--kind",
                "energy",
                "--source",
                "GLOBAL_ENERGY_MONITOR",
                "--format",
                "csv",
                "--file",
                fixture_path("energy.csv").to_str().unwrap(),
                "--dataset-name",
                "cli-disabled",
            ],
            "source gate blocked: GLOBAL_ENERGY_MONITOR",
        ),
        (
            vec![
                "--kind",
                "energy",
                "--source",
                "NO_SUCH_SOURCE",
                "--format",
                "csv",
                "--file",
                fixture_path("energy.csv").to_str().unwrap(),
                "--dataset-name",
                "cli-missing",
            ],
            "source not found: NO_SUCH_SOURCE",
        ),
        (
            vec![
                "--kind",
                "grid",
                "--source",
                "WRI_AQUEDUCT",
                "--format",
                "csv",
                "--file",
                fixture_path("grid.csv").to_str().unwrap(),
                "--dataset-name",
                "cli-mismatch",
            ],
            "source does not match kind",
        ),
    ] {
        let output = std::process::Command::new(binary)
            .args(&args)
            .env("DATABASE_URL", &database_url)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(expected_stderr), "{stderr}");
    }
    for source in [
        "FACILITY_ENERGY_PUBLIC",
        "GLOBAL_ENERGY_MONITOR",
        "NO_SUCH_SOURCE",
    ] {
        assert_eq!(
            scalar_list_count(&pool, "network_facility_energy", source).await,
            0,
            "{source} must have no rows"
        );
        assert_eq!(audit_rows_count(&pool, source).await, 0);
    }
    assert_eq!(
        scalar_list_count(&pool, "network_facility_context", "WRI_AQUEDUCT").await,
        3,
        "mismatch must not alter water rows"
    );

    let forbidden_path = dir.path().join("forbidden.csv");
    std::fs::write(
        &forbidden_path,
        "facility_ref,metric,value,unit,period_year,provenance,source_url,email\n\
fac:alpha,IT_POWER_KW,1,kW,2024,SOURCE,,SECRET_CLI_DB_EMAIL\n",
    )
    .unwrap();
    let forbidden = std::process::Command::new(binary)
        .args([
            "--kind",
            "energy",
            "--source",
            TEST_SOURCE,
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
    assert_no_secret_text(&stderr, &["SECRET_CLI_DB_EMAIL"]);

    let invalid_path = dir.path().join("invalid.csv");
    std::fs::write(
        &invalid_path,
        energy_csv(&["fac:alpha,PUE,0.9,ratio,2024,SOURCE,"]),
    )
    .unwrap();
    let invalid = std::process::Command::new(binary)
        .args([
            "--kind",
            "energy",
            "--source",
            TEST_SOURCE,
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
    assert!(stderr.contains("no accepted rows"), "{stderr}");
    assert!(stderr.contains("invalid_value"), "{stderr}");
    assert_no_secret_text(&stderr, &["0.9"]);

    assert_eq!(audit_rows_count(&pool, TEST_SOURCE).await, 1);
    assert_eq!(
        sqlx::query_as::<_, (i64, f64, bool, DateTime<Utc>)>(
            "SELECT id, value::float8, active, fetched_at
             FROM network_facility_energy WHERE source_key = $1 ORDER BY id",
        )
        .bind(TEST_SOURCE)
        .fetch_all(&pool)
        .await
        .expect("read energy after CLI failures"),
        energy_before
    );
    assert_eq!(
        unrelated_counts(&pool).await,
        unrelated_before,
        "CLI imports and failures must not touch unrelated tables"
    );
}
