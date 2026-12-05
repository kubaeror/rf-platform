//! PZK `rpts.json` parser tests. The fixture is a five-row sample derived from
//! the real export: PL DMR, PL D-STAR+C4FM, a German row, a PL row with null
//! text fields, and a mislabeled foreign callsign with `country = "pl"`.

use chrono::{TimeZone, Utc};
use serde_json::{Value, json};
use worker_runtime::sources::pzk::{decode_modes, decode_status, parse, within_poland_bbox};

const FIXTURE: &[u8] = include_bytes!("fixtures/c8a/pzk_rpts.json");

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
        "qth": "Test",
        "country": "pl",
        "latitude": "52.0",
        "longitude": "21.0",
        "updated_at": "2026-12-01 10:00:00",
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

#[test]
fn fixture_drops_foreign_and_mislabeled_rows_and_keeps_three_polish_repeaters() {
    let snapshot = parse(FIXTURE).expect("the real PZK envelope parses");

    assert_eq!(snapshot.generated, "2026-12-05 00:49:01");
    assert_eq!(snapshot.repeaters.len(), 3);
    assert_eq!(snapshot.skipped, 2);

    let callsigns: Vec<&str> = snapshot
        .repeaters
        .iter()
        .map(|repeater| repeater.callsign.as_str())
        .collect();
    assert_eq!(callsigns, ["SR0GOL", "SR1ASR", "SR3DKA"]);
    assert!(
        snapshot
            .repeaters
            .iter()
            .all(|repeater| repeater.country_code == "PL"),
        "every stored row is normalised to PL"
    );
}

#[test]
fn parses_a_polish_dmr_repeater() {
    let snapshot = parse(FIXTURE).unwrap();
    let repeater = snapshot
        .repeaters
        .iter()
        .find(|repeater| repeater.callsign == "SR1ASR")
        .expect("SR1ASR is in the fixture");

    assert_eq!(repeater.external_id, "1906");
    assert_eq!(repeater.name.as_deref(), Some("Szczecin"));
    assert_eq!(repeater.location_text.as_deref(), Some("Szczecin"));
    assert_eq!(repeater.country_code, "PL");
    assert_eq!(repeater.modes, ["DMR"]);
    assert_eq!(repeater.status.as_deref(), Some("on_air"));
    assert_eq!(repeater.freq_hz, Some(438_625_000));
    assert_eq!(repeater.offset_hz, Some(-7_600_000));
    assert_eq!(
        repeater.last_seen_at,
        Some(Utc.with_ymd_and_hms(2026, 7, 6, 0, 31, 36).unwrap())
    );
    assert!((repeater.latitude - 53.456806).abs() < 1e-9);
    assert!((repeater.longitude - 14.547729).abs() < 1e-9);
}

#[test]
fn parses_a_multimode_dstar_and_c4fm_repeater_in_mask_order() {
    let snapshot = parse(FIXTURE).unwrap();
    let repeater = snapshot
        .repeaters
        .iter()
        .find(|repeater| repeater.callsign == "SR3DKA")
        .expect("SR3DKA is in the fixture");

    assert_eq!(repeater.modes, ["D-STAR", "C4FM"]);
    assert_eq!(repeater.freq_hz, Some(438_400_000));
    assert_eq!(repeater.offset_hz, Some(-7_600_000));
}

#[test]
fn keeps_a_polish_row_with_null_text_fields() {
    let snapshot = parse(FIXTURE).unwrap();
    let repeater = snapshot
        .repeaters
        .iter()
        .find(|repeater| repeater.callsign == "SR0GOL")
        .expect("SR0GOL is in the fixture");

    assert_eq!(repeater.name, None);
    assert_eq!(repeater.location_text, None);
    assert_eq!(repeater.modes, ["FM"]);
    assert_eq!(repeater.status.as_deref(), Some("on_air"));
    assert!(repeater.freq_hz.is_some());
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
fn bbox_and_callsign_prefix_are_independent_filters() {
    let rows = vec![
        row(json!({"id": "1", "qra": "SR1OUT", "latitude": "47.0"})),
        row(json!({"id": "2", "qra": "DL1ABC"})),
        row(json!({"id": "3", "qra": "SR2OK"})),
    ];
    let snapshot = parse(&body(rows)).unwrap();
    assert_eq!(snapshot.repeaters.len(), 1);
    assert_eq!(snapshot.repeaters[0].external_id, "3");
    assert_eq!(snapshot.skipped, 2);
}

#[test]
fn deleted_invisible_and_missing_identity_rows_are_skipped_without_failing_the_snapshot() {
    let rows = vec![
        row(json!({"id": "1", "deleted": "1"})),
        row(json!({"id": "2", "visible": "0"})),
        row(json!({"id": null})),
        row(json!({"id": "4", "qra": null})),
        row(json!({"id": "5", "latitude": null})),
        row(json!({"id": "6", "qra": "3Z9TEST"})),
    ];
    let snapshot = parse(&body(rows)).unwrap();
    assert_eq!(snapshot.repeaters.len(), 1);
    assert_eq!(snapshot.repeaters[0].external_id, "6");
    assert_eq!(snapshot.skipped, 5);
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
