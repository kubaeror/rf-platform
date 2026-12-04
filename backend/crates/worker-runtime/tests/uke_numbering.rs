//! Parser fixtures for the UKE numbering-plan tables (B6).
//!
//! The fixtures mirror the exact JSON row shapes served by
//! `https://numeracja.uke.gov.pl/pl/{category}_tables.json`: every value is a
//! string, empty optional fields are `""`, and range scopes keep their
//! parentheses. The parser must preserve those strings verbatim.

use chrono::NaiveDate;
use serde_json::{Value, json};
use worker_runtime::sources::uke_numbering::{CATEGORIES, parse_category};

fn date(year: i32, month: u32, day: u32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(year, month, day)
}

/// Wraps rows in the DataTables envelope returned by the UKE endpoint.
fn body(rows: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "recordsTotal": rows.len(),
        "recordsFiltered": rows.len(),
        "data": rows,
    }))
    .unwrap()
}

fn pstn_body() -> Vec<u8> {
    body(vec![json!({
        "id": "1",
        "scope": "12(5,7)",
        "provider_id": "99991",
        "provider_name": "Rezerwa regulacyjna",
        "zone_ab": "12",
        "zone_name": "KRAKÓW",
        "zone_symbol": "SN-KR",
        "numbering_area": "CAŁA SN",
        "modification": "2015-07-20"
    })])
}

fn mnc_body() -> Vec<u8> {
    body(vec![json!({
        "id": "1",
        "number": "01",
        "provider_id": "3",
        "provider_name": "Polkomtel Sp. z o.o.",
        "network": "",
        "modification": "2015-06-25"
    })])
}

fn aus_body() -> Vec<u8> {
    body(vec![json!({
        "id": "1",
        "number": "19007",
        "provider_id": "748",
        "provider_name": "Intelligent Technologies S.A.",
        "service_description": "informacja usługowo-handlowa",
        "zone_ab": "12",
        "zone_name": "KRAKÓW",
        "zone_symbol": "SN-KR",
        "modification": "2023-12-06"
    })])
}

fn nrnp_body() -> Vec<u8> {
    body(vec![json!({
        "id": "1",
        "routing_number": "C0101",
        "routing_number_type": "Ruting niegeograficzny",
        "zone_ab": ".RP",
        "zone_symbol": "RP",
        "provider_id": "3",
        "provider_name": "Polkomtel Sp. z o.o.",
        "numbering_area": "",
        "modification": "2015-06-25"
    })])
}

fn orvc_body() -> Vec<u8> {
    body(vec![
        json!({
            "id": "1",
            "phone_number": "225341802",
            "date_added": "2026-10-16",
            "date_deletion": ""
        }),
        json!({
            "id": "2",
            "phone_number": "225984050",
            "date_added": "2026-03-25",
            "date_deletion": "2026-11-01"
        }),
    ])
}

#[test]
fn category_list_matches_the_fourteen_uke_tables() {
    assert_eq!(
        CATEGORIES,
        [
            "pstn", "plmn", "mnc", "ndsi", "aus", "hesc", "ndin", "nds", "ispc", "nspc", "voip",
            "nrnp", "m2m", "orvc",
        ]
    );
}

#[test]
fn parses_pstn_range_scope_without_expanding_it() {
    let plans = parse_category("pstn", &pstn_body()).unwrap();
    assert_eq!(plans.len(), 1);

    let plan = &plans[0];
    assert_eq!(plan.category, "PSTN");
    assert_eq!(plan.number_raw, "12(5,7)");
    assert_eq!(plan.number_prefix.as_deref(), Some("12"));
    assert_eq!(plan.number_pattern.as_deref(), Some("5,7"));
    assert_eq!(plan.provider_id.as_deref(), Some("99991"));
    assert_eq!(plan.provider_name.as_deref(), Some("Rezerwa regulacyjna"));
    assert_eq!(plan.zone_ab.as_deref(), Some("12"));
    assert_eq!(plan.zone_name.as_deref(), Some("KRAKÓW"));
    assert_eq!(plan.zone_symbol.as_deref(), Some("SN-KR"));
    assert_eq!(plan.numbering_area.as_deref(), Some("CAŁA SN"));
    assert_eq!(plan.modified_at, date(2015, 7, 20));

    assert_eq!(plan.external_id.len(), 64);
    assert!(plan.external_id.chars().all(|c| c.is_ascii_hexdigit()));

    let repeated = parse_category("pstn", &pstn_body()).unwrap();
    assert_eq!(
        repeated[0].external_id, plan.external_id,
        "external_id must be stable for the same row"
    );
}

#[test]
fn mnc_keeps_the_leading_zero() {
    let plans = parse_category("mnc", &mnc_body()).unwrap();
    assert_eq!(plans.len(), 1);

    let plan = &plans[0];
    assert_eq!(plan.category, "MNC");
    assert_eq!(plan.number_raw, "01");
    assert_eq!(plan.number_prefix.as_deref(), Some("01"));
    assert_eq!(plan.number_pattern, None);
    assert_eq!(plan.network, None, "an empty optional field is not stored");
    assert_eq!(plan.provider_id.as_deref(), Some("3"));
    assert_eq!(plan.modified_at, date(2015, 6, 25));
}

#[test]
fn aus_maps_service_description_and_zone() {
    let plans = parse_category("aus", &aus_body()).unwrap();
    assert_eq!(plans.len(), 1);

    let plan = &plans[0];
    assert_eq!(plan.category, "AUS");
    assert_eq!(plan.number_raw, "19007");
    assert_eq!(plan.number_prefix.as_deref(), Some("19007"));
    assert_eq!(plan.number_pattern, None);
    assert_eq!(
        plan.service_description.as_deref(),
        Some("informacja usługowo-handlowa")
    );
    assert_eq!(plan.zone_ab.as_deref(), Some("12"));
    assert_eq!(plan.zone_name.as_deref(), Some("KRAKÓW"));
    assert_eq!(plan.zone_symbol.as_deref(), Some("SN-KR"));
    assert_eq!(plan.modified_at, date(2023, 12, 6));
}

#[test]
fn nrnp_keeps_the_alphanumeric_routing_number() {
    let plans = parse_category("nrnp", &nrnp_body()).unwrap();
    assert_eq!(plans.len(), 1);

    let plan = &plans[0];
    assert_eq!(plan.category, "NRNP");
    assert_eq!(plan.number_raw, "C0101");
    assert_eq!(plan.number_prefix.as_deref(), Some("C0101"));
    assert_eq!(plan.number_pattern, None);
    assert_eq!(plan.number_kind.as_deref(), Some("Ruting niegeograficzny"));
    assert_eq!(plan.zone_ab.as_deref(), Some(".RP"));
    assert_eq!(plan.zone_symbol.as_deref(), Some("RP"));
    assert_eq!(plan.numbering_area, None);
    assert_eq!(plan.modified_at, date(2015, 6, 25));
}

#[test]
fn orvc_maps_date_deletion_to_date_deleted() {
    let plans = parse_category("orvc", &orvc_body()).unwrap();
    assert_eq!(plans.len(), 2);

    assert_eq!(plans[0].category, "ORVC");
    assert_eq!(plans[0].number_raw, "225341802");
    assert_eq!(plans[0].date_added, date(2026, 10, 16));
    assert_eq!(plans[0].date_deleted, None);
    assert_eq!(plans[0].modified_at, None);

    assert_eq!(plans[1].number_raw, "225984050");
    assert_eq!(plans[1].date_added, date(2026, 3, 25));
    assert_eq!(plans[1].date_deleted, date(2026, 11, 1));
    assert_ne!(plans[0].external_id, plans[1].external_id);
}

#[test]
fn identical_raw_rows_hash_to_the_same_external_id() {
    let row = json!({
        "id": "7",
        "number": "010 001",
        "provider_id": "1",
        "provider_name": "Orange Polska S.A.",
        "modification": "2015-06-25"
    });
    let body = body(vec![row.clone(), row]);
    let plans = parse_category("nspc", &body).unwrap();
    assert_eq!(plans.len(), 2);
    assert_eq!(plans[0].external_id, plans[1].external_id);
    assert_eq!(plans[0].number_raw, "010 001");
}

#[test]
fn rejects_empty_data_and_incomplete_snapshots() {
    let empty = body(Vec::new());
    let error = parse_category("pstn", &empty).unwrap_err();
    assert!(error.to_string().contains("empty"), "{error}");

    let mismatch = serde_json::to_vec(&json!({
        "recordsTotal": 2,
        "data": [{
            "id": "1",
            "scope": "12(5,7)"
        }]
    }))
    .unwrap();
    let error = parse_category("pstn", &mismatch).unwrap_err();
    assert!(error.to_string().contains("recordsTotal"), "{error}");
}

#[test]
fn rejects_unknown_categories_and_missing_number_fields() {
    let error = parse_category("unknown", &pstn_body()).unwrap_err();
    assert!(error.to_string().contains("unknown"), "{error}");

    let missing = body(vec![json!({
        "id": "1",
        "provider_id": "1",
        "provider_name": "Orange Polska S.A."
    })]);
    let error = parse_category("mnc", &missing).unwrap_err();
    assert!(error.to_string().contains("number"), "{error}");
}
