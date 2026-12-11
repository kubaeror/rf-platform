//! Offline tests for the pure derived-BTS matcher helpers.
//!
//! These tests never touch a database or the network. Run them with:
//! `cargo test -p worker-runtime bts_matcher`

use worker_runtime::sources::bts_matcher::{
    ATTRIBUTION, LICENSE, SOURCE, cell_site_key, haversine_m, match_radius_m, operator_key_for_mnc,
    operator_key_for_uke_name, technologies_compatible, uke_group_key, uke_site_key,
};

const METRES_PER_DEGREE_LAT: f64 = 111_195.0;

#[test]
fn bts_matcher_haversine_measures_a_north_south_offset_in_metres() {
    let lon = 21.0;
    let lat = 52.2;
    let north = lat + 500.0 / METRES_PER_DEGREE_LAT;

    let distance = haversine_m(lon, lat, lon, north);
    assert!(
        (distance - 500.0).abs() < 0.5,
        "500 m due north must measure ~500 m, got {distance}"
    );
}

#[test]
fn bts_matcher_source_constants_are_pinned() {
    assert_eq!(SOURCE, "BTS_MATCH");
    assert_eq!(LICENSE, "CC BY-SA 4.0");
    assert_eq!(
        ATTRIBUTION,
        "Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID."
    );
}

#[test]
fn bts_matcher_operator_key_for_mnc_returns_the_four_polish_keys_and_unknown() {
    assert_eq!(operator_key_for_mnc(Some(1)), "plus");
    assert_eq!(operator_key_for_mnc(Some(2)), "t-mobile");
    assert_eq!(operator_key_for_mnc(Some(3)), "orange");
    assert_eq!(operator_key_for_mnc(Some(6)), "play");

    for mnc in [None, Some(0), Some(7), Some(999)] {
        assert_eq!(
            operator_key_for_mnc(mnc),
            "unknown",
            "MNC {mnc:?} must stay OpenCelliD-only"
        );
    }
}

#[test]
fn bts_matcher_operator_key_for_uke_name_maps_only_verified_aliases() {
    assert_eq!(
        operator_key_for_uke_name(Some("Polkomtel sp. z o.o.")),
        "plus"
    );
    assert_eq!(
        operator_key_for_uke_name(Some("T-Mobile Polska S.A.")),
        "t-mobile"
    );
    assert_eq!(operator_key_for_uke_name(Some("Orange Polska")), "orange");
    assert_eq!(operator_key_for_uke_name(Some("P4 sp. z o.o.")), "play");
    assert_eq!(operator_key_for_uke_name(Some("UKE RRL")), "unknown");
    assert_eq!(operator_key_for_uke_name(None), "unknown");
}

#[test]
fn bts_matcher_match_radius_defaults_to_150m_and_clamps_to_100_500() {
    assert_eq!(match_radius_m(None), 150.0);
    assert_eq!(match_radius_m(Some(50)), 100.0);
    assert_eq!(match_radius_m(Some(800)), 500.0);
    assert_eq!(match_radius_m(Some(-4)), 100.0);
}

#[test]
fn bts_matcher_uke_site_keys_are_stable_url_safe_and_coordinate_sensitive_without_a_site_ref() {
    let key = uke_group_key(Some(42), Some("Orange Polska"), Some("WAW-01"), 52.2, 21.0);
    let hex = key
        .strip_prefix("uke:")
        .expect("a UKE key starts with the uke: prefix");
    assert_eq!(hex.len(), 16, "the keys use 16 lowercase hex characters");
    assert!(
        hex.chars()
            .all(|character| character.is_ascii_hexdigit() && !character.is_ascii_uppercase()),
        "the hash part must be lowercase hex: {key}"
    );
    assert_eq!(key.matches(':').count(), 1, "the key is URL-path safe");
    assert_eq!(key, uke_site_key("id:42", "site:WAW-01"));
    assert_eq!(
        key,
        uke_group_key(
            Some(42),
            Some("Orange Polska"),
            Some("WAW-01"),
            52.20002,
            21.00002,
        ),
        "a site_ref identity ignores coordinate drift"
    );
    assert_ne!(
        key,
        uke_group_key(Some(43), Some("Orange Polska"), Some("WAW-01"), 52.2, 21.0,),
        "different operator ids never merge"
    );

    let rounded_a = uke_group_key(None, Some("Orange Polska"), None, 52.200001, 21.000004);
    let rounded_b = uke_group_key(None, Some("Orange Polska"), None, 52.200003, 21.000001);
    assert_eq!(
        rounded_a, rounded_b,
        "a null site_ref uses coordinates rounded to five decimals"
    );
    assert_ne!(
        rounded_a,
        uke_group_key(None, Some("Orange Polska"), None, 52.2004, 21.0),
        "a different rounded position never merges"
    );
    assert_ne!(
        rounded_a,
        uke_group_key(
            None,
            Some("Polkomtel sp. z o.o."),
            None,
            52.200001,
            21.000004
        ),
        "different normalized operator names never merge"
    );
    assert_ne!(
        uke_group_key(Some(42), Some("Orange Polska"), None, 52.2, 21.0),
        uke_group_key(Some(43), Some("Orange Polska"), None, 52.2, 21.0),
        "different operator ids never merge without a site_ref"
    );
}

#[test]
fn bts_matcher_cell_site_key_is_the_raw_cell_id() {
    assert_eq!(cell_site_key(1), "cell:1");
    assert_eq!(
        cell_site_key(9_223_372_036_854_775_807),
        "cell:9223372036854775807"
    );
}

#[test]
fn bts_matcher_technologies_compatible_follows_the_radio_matrix() {
    for (uke, cell) in [
        ("LTE", "LTE"),
        ("NR", "NR"),
        ("LTE", "NR"),
        ("LTE", "GSM"),
        ("UMTS", "LTE"),
    ] {
        assert!(
            technologies_compatible(uke, cell),
            "{uke} may cross-match {cell} at the same mast"
        );
    }

    for (uke, cell) in [
        ("GSM-R", "GSM"),
        ("GSM", "GSM-R"),
        ("CDMA", "LTE"),
        ("IOT", "LTE"),
        ("UNKNOWN", "LTE"),
        ("LTE", "UNKNOWN"),
    ] {
        assert!(
            !technologies_compatible(uke, cell),
            "{uke} must not match {cell}"
        );
    }

    assert!(technologies_compatible("GSM-R", "GSM-R"));
    assert!(technologies_compatible("CDMA", "CDMA"));
    assert!(technologies_compatible("IOT", "IOT"));
}
