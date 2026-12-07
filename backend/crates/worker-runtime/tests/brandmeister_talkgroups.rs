//! BrandMeister `/v2/talkgroup` parser tests. The endpoint returns a bare JSON
//! object map `{tgid: name}`, not an array. The fixture mirrors that shape with
//! five keys: Polish `260`/`2600`/`2601`, a blank name, and a duplicate `260`
//! written with a leading zero.

use serde_json::{Map, Value, json};
use worker_runtime::sources::brandmeister_talkgroups::{
    BrandmeisterSnapshot, MIN_TALKGROUPS, ensure_complete, parse,
};

const FIXTURE: &[u8] = include_bytes!("fixtures/c8a/brandmeister_talkgroups.json");

fn body(entries: impl IntoIterator<Item = (&'static str, Value)>) -> Vec<u8> {
    let mut map = Map::new();
    for (key, value) in entries {
        map.insert(key.to_string(), value);
    }
    serde_json::to_vec(&Value::Object(map)).unwrap()
}

fn talkgroup_body(count: usize) -> Vec<u8> {
    let entries: Vec<(String, Value)> = (1..=count)
        .map(|tgid| (tgid.to_string(), Value::String(format!("Talkgroup {tgid}"))))
        .collect();
    let map: Map<String, Value> = entries.into_iter().collect();
    serde_json::to_vec(&Value::Object(map)).unwrap()
}

fn snapshot(count: usize) -> BrandmeisterSnapshot {
    parse(&talkgroup_body(count)).expect("a generated object map parses")
}

#[test]
fn fixture_parses_the_object_map_and_skips_blank_and_duplicate() {
    let snapshot = parse(FIXTURE).expect("the fixture is an object map");

    assert_eq!(snapshot.talkgroups.len(), 3);
    assert_eq!(snapshot.skipped, 2, "blank name and duplicate tgid");
    let ids: Vec<i32> = snapshot
        .talkgroups
        .iter()
        .map(|talkgroup| talkgroup.tgid)
        .collect();
    assert_eq!(ids, [260, 2600, 2601]);
}

#[test]
fn parses_polish_talkgroups_260_and_2600() {
    let snapshot = parse(FIXTURE).unwrap();

    let poland = snapshot
        .talkgroups
        .iter()
        .find(|talkgroup| talkgroup.tgid == 260)
        .expect("260 is in the fixture");
    assert_eq!(poland.external_id, "260");
    assert_eq!(poland.name, "Poland");
    assert_eq!(poland.raw, json!({"name": "Poland"}));

    let polonia = snapshot
        .talkgroups
        .iter()
        .find(|talkgroup| talkgroup.tgid == 2_600)
        .expect("2600 is in the fixture");
    assert_eq!(polonia.external_id, "2600");
    assert_eq!(polonia.name, "Polonia TG");
}

#[test]
fn blank_and_non_string_names_are_skipped() {
    let snapshot = parse(&body([
        ("260", json!("Poland")),
        ("2601", json!("   ")),
        ("2602", json!("")),
        ("2603", json!(null)),
        ("2604", json!(42)),
        ("2605", json!({"name": "object"})),
    ]))
    .unwrap();

    assert_eq!(snapshot.talkgroups.len(), 1);
    assert_eq!(snapshot.talkgroups[0].tgid, 260);
    assert_eq!(snapshot.skipped, 5);
}

#[test]
fn non_numeric_and_non_positive_keys_are_skipped() {
    let snapshot = parse(&body([
        ("260", json!("Poland")),
        ("not-a-number", json!("Invalid")),
        ("0", json!("Zero")),
        ("-260", json!("Negative")),
        ("2147483648", json!("Overflow")),
        (" 2600 ", json!("Spaced key")),
    ]))
    .unwrap();

    assert_eq!(snapshot.talkgroups.len(), 2);
    assert_eq!(snapshot.talkgroups[0].tgid, 260);
    assert_eq!(snapshot.talkgroups[1].tgid, 2_600);
    assert_eq!(snapshot.skipped, 4);
}

#[test]
fn duplicate_tgid_keys_collapse_to_the_last_parsed_value() {
    let snapshot = parse(&body([
        ("260", json!("Poland")),
        ("0260", json!("Poland duplicate")),
    ]))
    .unwrap();

    assert_eq!(snapshot.talkgroups.len(), 1);
    assert_eq!(snapshot.skipped, 1);
    assert_eq!(snapshot.talkgroups[0].tgid, 260);
    assert_eq!(
        snapshot.talkgroups[0].name, "Poland",
        "object keys iterate in lexical order; the later `260` key wins"
    );
}

#[test]
fn array_and_non_object_bodies_are_rejected() {
    for payload in [
        &br#"["260", "Poland"]"#[..],
        &br#"[{"260": "Poland"}]"#[..],
        &br#""Poland""#[..],
        &br#"260"#[..],
        &b"not json"[..],
    ] {
        assert!(
            parse(payload).is_err(),
            "payload must be rejected: {}",
            String::from_utf8_lossy(payload)
        );
    }
}

#[test]
fn empty_object_parses_to_an_empty_snapshot() {
    let snapshot = parse(br"{}").unwrap();
    assert!(snapshot.talkgroups.is_empty());
    assert_eq!(snapshot.skipped, 0);
}

#[test]
fn names_are_trimmed_and_raw_contains_only_the_name() {
    let snapshot = parse(&body([("260", json!("  Poland  "))])).unwrap();
    let talkgroup = &snapshot.talkgroups[0];

    assert_eq!(talkgroup.name, "Poland");
    let raw = talkgroup.raw.as_object().expect("raw is an object");
    assert_eq!(raw.len(), 1);
    assert_eq!(raw["name"], "Poland");
}

#[test]
fn count_guard_requires_one_thousand_talkgroups() {
    let short = snapshot(MIN_TALKGROUPS - 1);
    let error = ensure_complete(&short, 0).expect_err("999 talkgroups are incomplete");
    assert!(
        error.to_string().contains("below the 1000-row minimum"),
        "unexpected error: {error}"
    );

    let complete = snapshot(MIN_TALKGROUPS);
    ensure_complete(&complete, 0).expect("1000 talkgroups are a complete snapshot");
}

#[test]
fn count_guard_rejects_snapshots_below_half_of_current() {
    let complete = snapshot(MIN_TALKGROUPS);

    ensure_complete(&complete, 0).expect("no existing rows");
    ensure_complete(&complete, MIN_TALKGROUPS as i64 * 2)
        .expect("exactly half of the current catalog is retained");

    let error = ensure_complete(&complete, MIN_TALKGROUPS as i64 * 2 + 1)
        .expect_err("below half of the current catalog");
    assert!(
        error.to_string().contains("below half of the current"),
        "unexpected error: {error}"
    );
}
