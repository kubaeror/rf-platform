//! AllStarLink `allmondb.php` parser tests. The fixture is a ten-line slice
//! derived from the real AllMon export: two Polish nodes, four foreign or
//! non-callsign rows, one malformed five-column row, one row without a
//! callsign, one empty line, and the generated footer. AllMon has no IPs; only
//! the public node number, callsign, description, and free-text location are
//! ever parsed.

use serde_json::{Map, Value, json};
use worker_runtime::sources::allstar::{AllstarSnapshot, MIN_POLISH_NODES, ensure_complete, parse};

const FIXTURE: &[u8] = include_bytes!("fixtures/c8a/allstar_allmon.txt");

fn body(lines: &[&str]) -> Vec<u8> {
    lines.join("\n").into_bytes()
}

fn snapshot(count: usize) -> AllstarSnapshot {
    let lines: Vec<String> = (1..=count)
        .map(|id| format!("{id}|SP9T{id:03}|Node {id}|Site {id}"))
        .collect();
    parse(lines.join("\n").as_bytes()).expect("generated AllMon lines parse")
}

#[test]
fn fixture_parses_two_polish_nodes_and_counts_the_rejected_lines() {
    let parsed = parse(FIXTURE).expect("the AllMon fixture parses");

    assert_eq!(parsed.nodes.len(), 2);
    assert_eq!(
        parsed
            .nodes
            .iter()
            .map(|node| node.external_id.as_str())
            .collect::<Vec<_>>(),
        ["41491", "45136"]
    );
    assert_eq!(
        parsed
            .nodes
            .iter()
            .map(|node| node.callsign.as_str())
            .collect::<Vec<_>>(),
        ["SP9TT", "SP0E"]
    );
    assert_eq!(parsed.source_rows, 8, "empty and footer lines are ignored");
    assert_eq!(
        parsed.skipped, 6,
        "four foreign/non-callsign rows, one five-column row, one missing callsign"
    );
}

#[test]
fn parses_a_polish_node_without_inventing_coordinates_or_radio_fields() {
    let parsed = parse(FIXTURE).unwrap();
    let node = parsed
        .nodes
        .iter()
        .find(|node| node.external_id == "41491")
        .expect("SP9TT is in the fixture");

    assert_eq!(node.callsign, "SP9TT");
    assert_eq!(node.name, None);
    assert_eq!(node.location_text.as_deref(), Some("Tarnowskie Gory"));
    assert_eq!(node.raw["node"], "41491");
    assert_eq!(node.raw["callsign"], "SP9TT");
    assert_eq!(node.raw["description"], Value::Null);
    assert_eq!(node.raw["location"], "Tarnowskie Gory");
    let raw = node.raw.as_object().expect("raw is an object");
    for key in ["latitude", "longitude", "lat", "lon", "ip", "ipv4"] {
        assert!(!raw.contains_key(key), "raw must not contain {key}");
    }
}

#[test]
fn parses_description_and_free_text_location_for_the_second_polish_node() {
    let parsed = parse(FIXTURE).unwrap();
    let node = parsed
        .nodes
        .iter()
        .find(|node| node.external_id == "45136")
        .expect("SP0E is in the fixture");

    assert_eq!(node.callsign, "SP0E");
    assert_eq!(node.name.as_deref(), Some("145.375"));
    assert_eq!(node.location_text.as_deref(), Some("Warszawa"));
}

#[test]
fn polish_prefix_must_be_followed_by_a_district_digit() {
    let parsed = parse(&body(&[
        "1|SP9TT|a|b",
        "2|SQ5FBI|a|b",
        "3|SR5P|a|b",
        "4|SN0X|a|b",
        "5|SO5MI|a|b",
        "6|HF4ALL|a|b",
        "7|3Z9TEST|a|b",
        "8|DL1ABC|a|b",
        "9|SPARE|a|b",
        "10|SPOTNIK-ASL|a|b",
        "11|SP|a|b",
    ]))
    .unwrap();

    assert_eq!(
        parsed
            .nodes
            .iter()
            .map(|node| node.external_id.as_str())
            .collect::<Vec<_>>(),
        ["1", "2", "3", "4", "5", "6", "7"]
    );
    assert_eq!(parsed.source_rows, 11);
    assert_eq!(parsed.skipped, 4);
}

#[test]
fn short_rows_and_invalid_nodes_are_skipped_without_failing_the_snapshot() {
    let parsed = parse(&body(&[
        "1|SP9TT|ok|site",
        "2|SP9TT",
        "not-numeric|SP9TT|bad|node",
        "0|SP9TT|zero|node",
        "4||missing callsign|site",
    ]))
    .unwrap();

    assert_eq!(parsed.nodes.len(), 1);
    assert_eq!(parsed.nodes[0].external_id, "1");
    assert_eq!(parsed.source_rows, 5);
    assert_eq!(parsed.skipped, 4);
}

#[test]
fn extra_pipes_are_kept_in_the_free_text_location() {
    let parsed = parse(&body(&[
        "41491|SP9TT|Node|Tarnowskie Gory | Poland",
        "45136|SP0E|Radio|Warszawa | Mazowieckie | PL",
    ]))
    .unwrap();

    assert_eq!(parsed.nodes.len(), 2);
    assert_eq!(
        parsed.nodes[0].location_text.as_deref(),
        Some("Tarnowskie Gory | Poland")
    );
    assert_eq!(
        parsed.nodes[1].location_text.as_deref(),
        Some("Warszawa | Mazowieckie | PL")
    );
    assert_eq!(
        parsed.nodes[1].raw["location"],
        "Warszawa | Mazowieckie | PL"
    );
    assert_eq!(parsed.source_rows, 2);
    assert_eq!(parsed.skipped, 0);
}

#[test]
fn blank_and_footer_lines_are_ignored() {
    let parsed = parse(&body(&[
        "",
        "   ",
        ";Generated 42580 records in 0.236 seconds.",
        ";Generated at 2026-12-05 11:58:54 UTC by aws-east1a-portal0",
    ]))
    .unwrap();

    assert!(parsed.nodes.is_empty());
    assert_eq!(parsed.source_rows, 0);
    assert_eq!(parsed.skipped, 0);
}

#[test]
fn empty_description_and_location_are_retained_as_none() {
    let parsed = parse(&body(&["1234|SP1ABC||"])).unwrap();
    let node = &parsed.nodes[0];

    assert_eq!(node.name, None);
    assert_eq!(node.location_text, None);
    assert_eq!(node.raw["description"], Value::Null);
    assert_eq!(node.raw["location"], Value::Null);
}

#[test]
fn fields_are_trimmed_and_node_numbers_are_canonicalised() {
    let parsed = parse(&body(&[
        " 041491 | SP9TT |  Node One  |  Tarnowskie Gory  ",
        "45136|sq0e|lower|case",
    ]))
    .unwrap();

    let node = &parsed.nodes[0];
    assert_eq!(node.external_id, "41491");
    assert_eq!(node.callsign, "SP9TT");
    assert_eq!(node.name.as_deref(), Some("Node One"));
    assert_eq!(node.location_text.as_deref(), Some("Tarnowskie Gory"));
    assert_eq!(
        parsed.nodes[1].callsign, "SQ0E",
        "callsigns are normalised to uppercase"
    );
}

#[test]
fn duplicate_node_numbers_collapse_to_the_last_line_and_are_counted() {
    let parsed = parse(&body(&[
        "41491|SP9TT|First|A",
        "041491|SP0E|Second|B",
        "45136|SQ5FBI|Third|C",
    ]))
    .unwrap();

    assert_eq!(parsed.nodes.len(), 2);
    assert_eq!(parsed.skipped, 1);
    let node = parsed
        .nodes
        .iter()
        .find(|node| node.external_id == "41491")
        .unwrap();
    assert_eq!(node.callsign, "SP0E");
    assert_eq!(node.name.as_deref(), Some("Second"));
}

#[test]
fn raw_is_a_public_four_field_whitelist() {
    let parsed = parse(&body(&["41491|SP9TT|Node|Site"])).unwrap();
    let raw = parsed.nodes[0].raw.as_object().expect("raw is an object");
    let mut keys: Vec<&str> = raw.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["callsign", "description", "location", "node"]);

    let coordinates: Map<String, Value> = raw
        .iter()
        .filter(|(key, _)| matches!(key.as_str(), "lat" | "lon" | "ip" | "ipv4"))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    assert!(coordinates.is_empty());
    assert_eq!(raw["node"], json!("41491"));
}

#[test]
fn invalid_utf8_is_rejected() {
    assert!(parse(&[0xff, 0xfe, 0x00, 0x7c]).is_err());
}

#[test]
fn ensure_complete_requires_thirty_polish_nodes() {
    assert_eq!(MIN_POLISH_NODES, 30);

    let short = snapshot(MIN_POLISH_NODES - 1);
    let error = ensure_complete(&short, 0).expect_err("29 Polish nodes are incomplete");
    assert!(
        error.to_string().contains("below the 30-node minimum"),
        "unexpected error: {error}"
    );

    ensure_complete(&snapshot(MIN_POLISH_NODES), 0).expect("30 Polish nodes are complete");
    ensure_complete(&snapshot(70), 0).expect("a first ingest is complete");
}

#[test]
fn ensure_complete_rejects_snapshots_below_half_of_current() {
    let error = ensure_complete(&snapshot(34), 70).expect_err("34 is below half of 70");
    assert!(
        error.to_string().contains("below half of the current 70"),
        "unexpected error: {error}"
    );

    ensure_complete(&snapshot(35), 70).expect("exactly half is still complete");
    ensure_complete(&snapshot(40), 70).expect("above half is complete");
}
