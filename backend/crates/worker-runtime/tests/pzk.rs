//! PZK `rpts.json` parser tests. The fixture is a seven-row sample derived from
//! the real export: PL DMR, PL D-STAR+C4FM, a German row, a PL row with null
//! text fields, a mislabeled foreign callsign with `country = "pl"`, a row
//! whose exact point is zero but whose locator point is usable, and a row with
//! no usable point at all.

use chrono::{TimeZone, Utc};
use serde_json::{Value, json};
use worker_runtime::sources::pzk::{decode_modes, decode_status, parse, within_poland_bbox};

const FIXTURE: &[u8] = include_bytes!("fixtures/c8a/pzk_rpts.json");

const RAW_KEYS: &[&str] = &[
    "band_txt",
    "country",
    "deleted",
    "hash",
    "id",
    "lat",
    "latitude",
    "lng",
    "locator",
    "longitude",
    "mode",
    "mode_txt",
    "qra",
    "qrg_rx",
    "qrg_tx",
    "qth",
    "status",
    "updated_at",
    "visible",
];

fn row(overrides: Value) -> Value {
    let mut base = json!({
        "id": "9001",
        "qra": "SR9TST",
        "status": "1",
        "visible": "1",
        "deleted": "0",
        "qrg_tx": 438.5,
        "qrg_rx": 430.9,
        "mode": "4",
        "mode_txt": "FM",
        "band_txt": "70cm",
        "qth": "Test",
        "country": "pl",
        "latitude": "52.0",
        "longitude": "21.0",
        "lat": "52.0",
        "lng": "21.0",
        "locator": "KO02AA",
        "updated_at": "2026-12-01 10:00:00",
        "hash": "0123456789abcdef",
        "notes": null,
        "urls": null,
    });
    let object = base.as_object_mut().expect("base row is an object");
    for (key, value) in overrides.as_object().expect("overrides are an object") {
        object.insert(key.clone(), value.clone());
    }
    base
}

fn body(rows: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "generated": "2026-12-05 00:49:01",
        "masks": {"mode": [], "status": []},
        "repeaters": rows,
    }))
    .unwrap()
}

fn fixture_repeater<'a>(
    snapshot: &'a worker_runtime::sources::pzk::PzkSnapshot,
    callsign: &str,
) -> &'a worker_runtime::sources::pzk::PzkRepeater {
    snapshot
        .repeaters
        .iter()
        .find(|repeater| repeater.callsign == callsign)
        .unwrap_or_else(|| panic!("{callsign} is in the fixture"))
}

#[test]
fn fixture_drops_foreign_and_mislabeled_rows_and_keeps_five_polish_repeaters() {
    let snapshot = parse(FIXTURE).expect("the real PZK envelope parses");

    assert_eq!(snapshot.generated, "2026-12-05 00:49:01");
    assert_eq!(snapshot.repeaters.len(), 5);
    assert_eq!(snapshot.skipped, 2);

    let callsigns: Vec<&str> = snapshot
        .repeaters
        .iter()
        .map(|repeater| repeater.callsign.as_str())
        .collect();
    assert_eq!(callsigns, ["SR0LU", "SR1ASR", "SR9RR", "SR0GOL", "SR3DKA"]);
    assert!(
        snapshot
            .repeaters
            .iter()
            .all(|repeater| repeater.country_code == "PL"),
        "every stored row is normalised to PL"
    );
}

#[test]
fn parses_a_polish_dmr_repeater_with_an_exact_point() {
    let snapshot = parse(FIXTURE).unwrap();
    let repeater = fixture_repeater(&snapshot, "SR1ASR");

    assert_eq!(repeater.external_id, "1906");
    assert_eq!(repeater.name.as_deref(), Some("Szczecin"));
    assert_eq!(repeater.location_text.as_deref(), Some("Szczecin"));
    assert_eq!(repeater.country_code, "PL");
    assert_eq!(repeater.modes, ["DMR"]);
    assert_eq!(repeater.status.as_deref(), Some("on_air"));
    assert_eq!(repeater.freq_hz, Some(438_625_000));
    assert_eq!(repeater.offset_hz, Some(-7_600_000));
    assert_eq!(repeater.confidence, "HIGH");
    assert_eq!(
        repeater.last_seen_at,
        Some(Utc.with_ymd_and_hms(2026, 7, 6, 0, 31, 36).unwrap())
    );
    let (latitude, longitude) = repeater.location.expect("exact point");
    assert!((latitude - 53.456806).abs() < 1e-9);
    assert!((longitude - 14.547729).abs() < 1e-9);
}

#[test]
fn falls_back_to_locator_coordinates_when_exact_point_is_zero() {
    let snapshot = parse(FIXTURE).unwrap();
    let repeater = fixture_repeater(&snapshot, "SR0LU");

    assert_eq!(repeater.external_id, "1902");
    assert_eq!(repeater.name.as_deref(), Some("Lubawa"));
    assert_eq!(repeater.confidence, "MEDIUM");
    let (latitude, longitude) = repeater.location.expect("locator fallback point");
    assert!((latitude - 53.520833).abs() < 1e-9);
    assert!((longitude - 19.791667).abs() < 1e-9);
    assert_eq!(repeater.status.as_deref(), Some("building"));
}

#[test]
fn keeps_a_repeater_without_a_usable_point_as_low_confidence() {
    let snapshot = parse(FIXTURE).unwrap();
    let repeater = fixture_repeater(&snapshot, "SR9RR");

    assert_eq!(repeater.external_id, "2418");
    assert_eq!(repeater.name, None);
    assert_eq!(repeater.location, None);
    assert_eq!(repeater.confidence, "LOW");
    assert_eq!(repeater.modes, ["FM", "DMR"]);
    assert_eq!(repeater.status.as_deref(), Some("testing"));
}

#[test]
fn parses_a_multimode_dstar_and_c4fm_repeater_in_mask_order() {
    let snapshot = parse(FIXTURE).unwrap();
    let repeater = fixture_repeater(&snapshot, "SR3DKA");

    assert_eq!(repeater.modes, ["D-STAR", "C4FM"]);
    assert_eq!(repeater.freq_hz, Some(438_400_000));
    assert_eq!(repeater.offset_hz, Some(-7_600_000));
}

#[test]
fn keeps_a_polish_row_with_null_text_fields() {
    let snapshot = parse(FIXTURE).unwrap();
    let repeater = fixture_repeater(&snapshot, "SR0GOL");

    assert_eq!(repeater.name, None);
    assert_eq!(repeater.location_text, None);
    assert_eq!(repeater.modes, ["FM"]);
    assert_eq!(repeater.status.as_deref(), Some("on_air"));
    assert!(repeater.freq_hz.is_some());
    assert_eq!(repeater.confidence, "HIGH");
}

#[test]
fn exact_coordinates_are_preferred_over_the_locator_fallback() {
    let snapshot = parse(&body(vec![row(json!({
        "latitude": "52.5",
        "longitude": "20.5",
        "lat": "50.0",
        "lng": "19.0",
    }))]))
    .unwrap();

    let repeater = &snapshot.repeaters[0];
    assert_eq!(repeater.confidence, "HIGH");
    let (latitude, longitude) = repeater.location.unwrap();
    assert!((latitude - 52.5).abs() < 1e-9);
    assert!((longitude - 20.5).abs() < 1e-9);
}

#[test]
fn decodes_all_documented_mode_masks() {
    assert_eq!(decode_modes(4), ["FM"]);
    assert_eq!(decode_modes(32), ["D-STAR"]);
    assert_eq!(decode_modes(256), ["ATV"]);
    assert_eq!(decode_modes(1024), ["DMR"]);
    assert_eq!(decode_modes(2048), ["P25"]);
    assert_eq!(decode_modes(4096), ["C4FM"]);
    assert_eq!(decode_modes(8192), ["TETRA"]);
    assert_eq!(decode_modes(16384), ["M17"]);
    assert_eq!(
        decode_modes(4 + 32 + 256 + 1024 + 2048 + 4096 + 8192 + 16384),
        ["FM", "D-STAR", "ATV", "DMR", "P25", "C4FM", "TETRA", "M17"]
    );
}

#[test]
fn decodes_all_documented_status_masks() {
    assert_eq!(decode_status(1), Some("on_air"));
    assert_eq!(decode_status(2), Some("off_air"));
    assert_eq!(decode_status(4), Some("unknown"));
    assert_eq!(decode_status(8), Some("testing"));
    assert_eq!(decode_status(16), Some("building"));
    assert_eq!(decode_status(32), Some("planned"));
    assert_eq!(decode_status(0), None);
    assert_eq!(decode_status(64), None);
    assert_eq!(
        decode_status(1 | 2),
        Some("on_air"),
        "a combined status mask picks the first known bit"
    );
}

#[test]
fn unknown_mode_bits_are_ignored_and_a_zero_mask_has_no_modes() {
    assert_eq!(decode_modes(0), Vec::<String>::new());
    assert_eq!(decode_modes(5120), ["DMR", "C4FM"]);
    assert_eq!(decode_modes(1 << 20), Vec::<String>::new());
}

#[test]
fn a_zero_mode_row_is_retained_with_empty_modes() {
    let snapshot = parse(&body(vec![row(json!({"mode": "0", "mode_txt": null}))])).unwrap();
    assert_eq!(snapshot.repeaters.len(), 1);
    assert!(snapshot.repeaters[0].modes.is_empty());
    assert_eq!(snapshot.repeaters[0].status.as_deref(), Some("on_air"));
}

#[test]
fn raw_is_a_technical_whitelist_and_never_contains_notes_emails() {
    let email = "przemiennik@sr3sn.pl";
    let snapshot = parse(&body(vec![row(json!({
        "qth": "Bezpieczna nazwa",
        "notes": format!("Kontakt: {email}"),
        "urls": "https://example.test/contact",
        "source_id": "sensitive",
    }))]))
    .unwrap();

    let repeater = &snapshot.repeaters[0];
    assert_eq!(repeater.name.as_deref(), Some("Bezpieczna nazwa"));
    assert_eq!(repeater.location_text.as_deref(), Some("Bezpieczna nazwa"));
    assert!(!repeater.name.as_deref().unwrap_or_default().contains('@'));
    assert!(
        !repeater
            .location_text
            .as_deref()
            .unwrap_or_default()
            .contains('@')
    );

    let raw = repeater.raw.as_object().expect("raw is an object");
    assert!(!raw.contains_key("notes"));
    assert!(!raw.contains_key("urls"));
    assert!(!raw.contains_key("source_id"));
    assert_eq!(raw["qra"], "SR9TST");
    assert_eq!(raw["locator"], "KO02AA");
    for key in raw.keys() {
        assert!(RAW_KEYS.contains(&key.as_str()), "unexpected raw key {key}");
    }
    assert!(
        !serde_json::to_string(&repeater.raw).unwrap().contains('@'),
        "no email may survive into raw"
    );
    assert!(
        !serde_json::to_string(&repeater.raw)
            .unwrap()
            .contains(email)
    );
}

#[test]
fn polish_prefix_filters_rows_while_unusable_points_are_kept_as_low_confidence() {
    let rows = vec![
        row(json!({
            "id": "1",
            "qra": "SR1OUT",
            "latitude": "47.0",
            "longitude": "10.0",
            "lat": null,
            "lng": null,
        })),
        row(json!({"id": "2", "qra": "DL1ABC"})),
        row(json!({"id": "3", "qra": "SR2OK"})),
    ];
    let snapshot = parse(&body(rows)).unwrap();
    assert_eq!(snapshot.repeaters.len(), 2);
    assert_eq!(snapshot.skipped, 1);
    let outside = snapshot
        .repeaters
        .iter()
        .find(|repeater| repeater.external_id == "1")
        .unwrap();
    assert_eq!(outside.location, None);
    assert_eq!(outside.confidence, "LOW");
    let inside = snapshot
        .repeaters
        .iter()
        .find(|repeater| repeater.external_id == "3")
        .unwrap();
    assert!(inside.location.is_some());
    assert_eq!(inside.confidence, "HIGH");
}

#[test]
fn deleted_invisible_and_missing_identity_rows_are_skipped_without_failing_the_snapshot() {
    let rows = vec![
        row(json!({"id": "1", "deleted": "1"})),
        row(json!({"id": "2", "visible": "0"})),
        row(json!({"id": null})),
        row(json!({"id": "4", "qra": null})),
        row(json!({"id": "5", "latitude": null, "longitude": null})),
        row(json!({"id": "6", "qra": "3Z9TEST"})),
    ];
    let snapshot = parse(&body(rows)).unwrap();
    assert_eq!(snapshot.repeaters.len(), 2);
    assert_eq!(snapshot.skipped, 4);
    let fallback = snapshot
        .repeaters
        .iter()
        .find(|repeater| repeater.external_id == "5")
        .unwrap();
    assert_eq!(fallback.confidence, "MEDIUM", "missing exact uses lat/lng");
    assert!(fallback.location.is_some());
    assert!(
        snapshot
            .repeaters
            .iter()
            .any(|repeater| repeater.external_id == "6")
    );
}

#[test]
fn duplicate_ids_collapse_to_the_last_row_and_count_as_skipped() {
    let snapshot = parse(&body(vec![
        row(json!({"id": "7", "qth": "First"})),
        row(json!({"id": "7", "qth": "Second"})),
    ]))
    .unwrap();

    assert_eq!(snapshot.repeaters.len(), 1);
    assert_eq!(snapshot.repeaters[0].name.as_deref(), Some("Second"));
    assert_eq!(snapshot.skipped, 1);
}

#[test]
fn timestamp_accepts_a_utc_suffix() {
    let snapshot = parse(&body(vec![row(
        json!({"updated_at": "2026-12-01 10:00:00 UTC"}),
    )]))
    .unwrap();
    assert_eq!(
        snapshot.repeaters[0].last_seen_at,
        Some(Utc.with_ymd_and_hms(2026, 12, 1, 10, 0, 0).unwrap())
    );
}

#[test]
fn required_envelope_fields_are_enforced() {
    for payload in [
        json!({"repeaters": [], "masks": {}}),
        json!({"generated": "now", "masks": {}}),
        json!({"generated": "now", "repeaters": []}),
        json!({"generated": "now", "masks": {}, "repeaters": {}}),
    ] {
        assert!(
            parse(&serde_json::to_vec(&payload).unwrap()).is_err(),
            "payload must be rejected: {payload}"
        );
    }
}

#[test]
fn poland_bbox_is_inclusive_and_uses_lon_lat_order() {
    assert!(within_poland_bbox(52.0, 21.0));
    assert!(within_poland_bbox(48.9, 14.0));
    assert!(within_poland_bbox(55.0, 24.3));
    assert!(!within_poland_bbox(50.882701, 13.336909), "DB0FBG");
    assert!(!within_poland_bbox(52.0, 25.0));
    assert!(!within_poland_bbox(48.89, 21.0));
}
