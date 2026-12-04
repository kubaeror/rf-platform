//! Unit tests for the CelesTrak CSV/OMM adapter.
//!
//! The fixtures use the exact 17-column header and values published by
//! CelesTrak, including leading-dot/scientific numbers and a six-digit NORAD
//! catalog number. No network or database is required.

use worker_runtime::sources::celestrak::{
    CelestrakRow, is_not_updated_body, merge_groups, parse_group,
};

const HEADER: &str = "OBJECT_NAME,OBJECT_ID,EPOCH,MEAN_MOTION,ECCENTRICITY,INCLINATION,RA_OF_ASC_NODE,ARG_OF_PERICENTER,MEAN_ANOMALY,EPHEMERIS_TYPE,CLASSIFICATION_TYPE,NORAD_CAT_ID,ELEMENT_SET_NO,REV_AT_EPOCH,BSTAR,MEAN_MOTION_DOT,MEAN_MOTION_DDOT\n";

const ROWS: &str = "OPS 6582 (TRANSIT 5B-5),1964-083D,2026-12-03T14:29:06.088416,13.57025984,.00427854,90.0871,204.5067,140.3155,246.8620,0,U,965,999,6659,.61318086E-4,.53E-6,0\n\
LES-1,1965-008C,2026-12-03T03:12:09.199584,9.88354737,.00147474,32.1489,4.4813,160.8285,199.2768,0,U,1002,999,23290,.52075029E-3,.12E-6,0\n\
SOLRAD 7B,1965-016D,2026-12-03T11:26:13.259040,13.94992695,.00238784,70.0792,236.3453,260.2787,99.5621,0,U,1291,999,14031,.23789487E-4,-.2E-6,0\n";

fn body(rows: &str) -> String {
    format!("{HEADER}{rows}")
}

#[test]
fn parses_the_published_csv_as_typed_omm() {
    let rows = parse_group("active", body(ROWS).as_bytes()).expect("CSV parses");
    assert_eq!(rows.len(), 3);

    let first = &rows[0];
    assert_eq!(first.norad_cat_id, 965);
    assert_eq!(first.name, "OPS 6582 (TRANSIT 5B-5)");
    assert_eq!(first.object_id.as_deref(), Some("1964-083D"));
    assert_eq!(first.categories, vec!["active"]);
    assert_eq!(first.epoch.to_rfc3339(), "2026-12-03T14:29:06.088416+00:00");

    assert_eq!(first.omm["NORAD_CAT_ID"], 965);
    assert_eq!(first.omm["OBJECT_ID"], "1964-083D");
    assert_eq!(first.omm["EPOCH"], "2026-12-03T14:29:06.088416");
    assert_eq!(first.omm["CLASSIFICATION_TYPE"], "U");
    assert_eq!(first.omm["EPHEMERIS_TYPE"], 0);
    assert_eq!(first.omm["ELEMENT_SET_NO"], 999);
    assert_eq!(first.omm["REV_AT_EPOCH"], 6659);
    assert_eq!(first.omm["MEAN_MOTION"], 13.57025984);
    assert_eq!(first.omm["ECCENTRICITY"], 0.00427854);
    assert_eq!(first.omm["BSTAR"], 0.000061318086);
    assert_eq!(first.omm["MEAN_MOTION_DDOT"], 0.0);
}

#[test]
fn six_digit_norad_ids_are_parsed_from_csv() {
    let rows = "SIDLOC PQ-06,2026-063A,2026-12-03T10:00:00.000000,15.1,.001,97.5,10.0,20.0,30.0,0,U,101400,999,100,.0001,.0000001,0\n";
    let parsed = parse_group("active", body(rows).as_bytes()).expect("six-digit CSV parses");
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].norad_cat_id, 101_400);
    assert_eq!(parsed[0].omm["NORAD_CAT_ID"], 101_400);
}

#[test]
fn merge_unions_group_categories_without_duplicates() {
    let active = parse_group("active", body(ROWS).as_bytes()).expect("active");
    let amateur_row = "OPS 6582 (TRANSIT 5B-5),1964-083D,2026-12-03T14:29:06.088416,13.57025984,.00427854,90.0871,204.5067,140.3155,246.8620,0,U,965,999,6659,.61318086E-4,.53E-6,0\n";
    let amateur = parse_group("amateur", body(amateur_row).as_bytes()).expect("amateur");
    let weather = parse_group("weather", body(amateur_row).as_bytes()).expect("weather");

    let merged = merge_groups(&[
        ("active".to_string(), active),
        ("amateur".to_string(), amateur.clone()),
        ("amateur".to_string(), amateur),
        ("weather".to_string(), weather),
    ]);
    assert_eq!(merged.len(), 3);

    let row: &CelestrakRow = merged
        .iter()
        .find(|row| row.norad_cat_id == 965)
        .expect("merged satellite");
    assert_eq!(
        row.categories,
        vec!["active", "amateur", "weather"],
        "categories are sorted and deduplicated"
    );
}

#[test]
fn a_missing_omm_column_is_rejected() {
    let short =
        "OBJECT_NAME,OBJECT_ID,EPOCH,NORAD_CAT_ID\nISS,1998-067A,2026-12-03T10:00:00,25544\n";
    let error = parse_group("active", short.as_bytes()).expect_err("short header must fail");
    assert!(
        error.to_string().contains("missing column"),
        "unexpected error: {error}"
    );
}

#[test]
fn an_empty_snapshot_is_rejected() {
    let error = parse_group("active", HEADER.as_bytes()).expect_err("header-only snapshot");
    assert!(
        error.to_string().contains("no rows"),
        "unexpected error: {error}"
    );
}

#[test]
fn an_invalid_epoch_is_rejected() {
    let rows = "ISS,1998-067A,not-a-date,15.5,.0001,51.6,0,0,0,0,U,25544,999,1,0,0,0\n";
    let error = parse_group("active", body(rows).as_bytes()).expect_err("bad epoch");
    assert!(
        error.to_string().contains("invalid EPOCH"),
        "unexpected error: {error}"
    );
}

#[test]
fn the_repeat_download_403_body_is_not_modified() {
    let body = b"GP data has not updated since your last successful\ndownload of GROUP=active at 2026-12-04 02:11:13 UTC.\nData is updated once every 2 hours.\n";
    assert!(is_not_updated_body(body));
    assert!(!is_not_updated_body(b"Forbidden"));
}
