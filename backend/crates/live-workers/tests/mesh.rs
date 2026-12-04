//! Meshtastic and MeshCore parser fixture tests. No network and no database.
//!
//! The raw node objects are verbatim public snapshots recorded by the C6
//! research probe. The Meshtastic snapshot is keyed by the decimal node number;
//! the MeshCore snapshot is an array of node records.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde_json::{Map, Value};

use live_workers::sources::mesh::{
    MESHCORE_MIN_NODES, MESHTASTIC_MIN_NODES, SOURCE_MESHCORE, SOURCE_MESHTASTIC, filter_optouts,
    parse_meshcore, parse_meshtastic, validate_snapshot,
};

const MESHTASTIC_FIXTURE: &str = include_str!("fixtures/meshtastic_samples.json");
const MESHCORE_FIXTURE: &str = include_str!("fixtures/meshcore_samples.json");

fn fixture_time() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-12-04T02:10:00Z")
        .expect("fixture timestamp")
        .with_timezone(&Utc)
}

/// Rebuild the Meshtastic endpoint object from the fixture's raw samples.
fn meshtastic_body() -> String {
    let fixture: Value =
        serde_json::from_str(MESHTASTIC_FIXTURE).expect("Meshtastic fixture parses");
    let mut root = Map::new();
    for sample in fixture["samples"].as_array().expect("samples") {
        let native = sample["node_id_native"]
            .as_str()
            .expect("native node id")
            .to_string();
        root.insert(native, sample["raw"].clone());
    }
    Value::Object(root).to_string()
}

/// Rebuild the MeshCore endpoint array from the fixture's raw samples.
fn meshcore_body() -> String {
    let fixture: Value = serde_json::from_str(MESHCORE_FIXTURE).expect("MeshCore fixture parses");
    let nodes: Vec<Value> = fixture["samples"]
        .as_array()
        .expect("samples")
        .iter()
        .map(|sample| sample["raw"].clone())
        .collect();
    Value::Array(nodes).to_string()
}

fn close(actual: Option<f64>, expected: f64) -> bool {
    actual.is_some_and(|value| (value - expected).abs() < 1e-6)
}

#[test]
fn meshtastic_fixture_parses_int32_coordinates_and_seen_by() {
    let parsed = parse_meshtastic(&meshtastic_body(), fixture_time()).expect("fixture parses");
    assert_eq!(parsed.source, SOURCE_MESHTASTIC);
    assert_eq!(parsed.nodes.len(), 3);
    assert_eq!(parsed.skipped, 0);

    let sandia = parsed
        .nodes
        .iter()
        .find(|node| node.node_id == "!010b5c24")
        .expect("SAND node");
    assert_eq!(sandia.node_id_native.as_deref(), Some("17521700"));
    assert_eq!(sandia.long_name.as_deref(), Some("W7FED SANDIA"));
    assert_eq!(sandia.short_name.as_deref(), Some("SAND"));
    assert_eq!(sandia.role.as_deref(), Some("ROUTER"));
    assert_eq!(sandia.hardware.as_deref(), Some("PORTDUINO"));
    assert_eq!(sandia.firmware.as_deref(), Some("2.7.26"));
    assert_eq!(sandia.region.as_deref(), Some("US"));
    assert_eq!(sandia.modem_preset.as_deref(), Some("LONG_FAST"));
    assert!(close(sandia.lat, 35.2059392), "lat {:?}", sandia.lat);
    assert!(close(sandia.lon, -106.4566784), "lon {:?}", sandia.lon);
    assert_eq!(sandia.altitude_m, Some(3252));
    assert_eq!(sandia.precision_bits, Some(13));
    assert_eq!(
        sandia.last_seen_at,
        DateTime::parse_from_rfc3339("2026-12-04T00:04:13Z")
            .expect("timestamp")
            .with_timezone(&Utc)
    );
    assert_eq!(
        sandia.last_position_at,
        Some(
            DateTime::parse_from_rfc3339("2026-12-04T00:04:06Z")
                .expect("timestamp")
                .with_timezone(&Utc)
        )
    );
    assert_eq!(sandia.confidence, 0.7);

    // The public REST snapshot carries no node-level SNR/RSSI/hops.
    assert_eq!(sandia.snr, None);
    assert_eq!(sandia.rssi, None);
    assert_eq!(sandia.hops, None);
    assert_eq!(sandia.radio_params, None);
}

#[test]
fn meshtastic_fixture_preserves_battery_voltage_and_nullable_telemetry() {
    let parsed = parse_meshtastic(&meshtastic_body(), fixture_time()).expect("fixture parses");
    let sputnik = parsed
        .nodes
        .iter()
        .find(|node| node.node_id == "!02e741a8")
        .expect("CLIENT node");
    assert_eq!(sputnik.battery_pct, Some(101));
    assert!(close(sputnik.voltage_v, 4.347));
    assert_eq!(sputnik.confidence, 0.9);

    let sensor = parsed
        .nodes
        .iter()
        .find(|node| node.node_id == "!9e75e878")
        .expect("SENSOR node");
    assert_eq!(sensor.role.as_deref(), Some("SENSOR"));
    assert_eq!(sensor.battery_pct, Some(101));
    assert!(close(sensor.voltage_v, 4.527));
    assert_eq!(sensor.confidence, 0.9);
}

#[test]
fn meshcore_fixture_parses_types_radio_params_and_last_advert() {
    let parsed = parse_meshcore(&meshcore_body(), fixture_time()).expect("fixture parses");
    assert_eq!(parsed.source, SOURCE_MESHCORE);
    assert_eq!(parsed.nodes.len(), 4);
    assert_eq!(parsed.skipped, 0);

    let brett = parsed
        .nodes
        .iter()
        .find(|node| node.node_id.starts_with("6d4938fe"))
        .expect("client node");
    assert_eq!(brett.long_name.as_deref(), Some("Brett"));
    assert_eq!(brett.role.as_deref(), Some("CLIENT"));
    assert!(close(brett.lat, 34.1043));
    assert!(close(brett.lon, -81.2023));
    assert_eq!(
        brett.last_seen_at,
        DateTime::parse_from_rfc3339("2026-12-04T01:00:06Z")
            .expect("timestamp")
            .with_timezone(&Utc)
    );
    assert_eq!(
        brett.source_updated_at,
        Some(
            DateTime::parse_from_rfc3339("2026-12-04T02:00:09Z")
                .expect("timestamp")
                .with_timezone(&Utc)
        )
    );
    assert_eq!(
        brett.radio_params.as_ref().expect("radio params")["freq_mhz"],
        910.525
    );
    assert_eq!(brett.confidence, 0.95);

    let repeater = parsed
        .nodes
        .iter()
        .find(|node| node.long_name.as_deref() == Some("WWL KONTEXT RPT"))
        .expect("repeater node");
    assert_eq!(repeater.role.as_deref(), Some("REPEATER"));
    assert_eq!(repeater.confidence, 0.85);

    let room = parsed
        .nodes
        .iter()
        .find(|node| node.long_name.as_deref() == Some("Chandrila (NB Chat)"))
        .expect("room server node");
    assert_eq!(room.role.as_deref(), Some("ROOM_SERVER"));

    // The stale sensor is included: `updated_date` is not liveness, so the
    // 2024 `last_advert` must drive both the timestamp and the confidence.
    let sensor = parsed
        .nodes
        .iter()
        .find(|node| node.role.as_deref() == Some("SENSOR"))
        .expect("sensor node");
    assert_eq!(
        sensor.last_seen_at,
        DateTime::parse_from_rfc3339("2024-05-23T17:52:32Z")
            .expect("timestamp")
            .with_timezone(&Utc)
    );
    assert!((sensor.confidence - 0.05).abs() < 0.001);

    // Neither source exposes altitude, battery, voltage, SNR, RSSI, or hops.
    for node in &parsed.nodes {
        assert_eq!(node.altitude_m, None);
        assert_eq!(node.battery_pct, None);
        assert_eq!(node.voltage_v, None);
        assert_eq!(node.snr, None);
        assert_eq!(node.rssi, None);
        assert_eq!(node.hops, None);
    }
}

#[test]
fn malformed_nodes_are_skipped_without_failing_the_snapshot() {
    let mut root: Value = serde_json::from_str(&meshtastic_body()).expect("body");
    let object = root.as_object_mut().expect("object");
    object.insert(
        "0".to_string(),
        Value::Object(Map::from_iter([("latitude".to_string(), Value::from(1))])),
    );
    object.insert(
        "4294967295".to_string(),
        serde_json::json!({
            "longName": "No position",
            "shortName": "NOP",
            "role": "CLIENT",
            "hwModel": "HELTEC_V3",
            "seenBy": {"msh/US/2/map/": 1796342653},
            "latitude": 0,
            "longitude": 0
        }),
    );

    let parsed = parse_meshtastic(&root.to_string(), fixture_time()).expect("snapshot parses");
    assert_eq!(parsed.nodes.len(), 3);
    assert_eq!(parsed.skipped, 2);
}

#[test]
fn invalid_meshtastic_shapes_are_rejected() {
    for body in [
        "[]",
        "{\"0\": {}}",
        "{\"1\": {\"seenBy\": {\"x\": \"not a number\"}, \"latitude\": 1, \"longitude\": 1}}",
        "{\"1\": {\"seenBy\": {\"x\": 1}, \"latitude\": 900000001, \"longitude\": 1}}",
    ] {
        let parsed = parse_meshtastic(body, fixture_time());
        assert!(
            parsed.is_err() || parsed.expect("parsed").nodes.is_empty(),
            "{body:?} must not produce a usable node"
        );
    }
}

#[test]
fn invalid_meshcore_shapes_are_rejected() {
    let valid = meshcore_body();

    let mut bad_key: Vec<Value> = serde_json::from_str(&valid).expect("array");
    bad_key[0]["public_key"] = Value::from("abc");
    let parsed = parse_meshcore(&Value::Array(bad_key).to_string(), fixture_time())
        .expect("other nodes still parse");
    assert_eq!(parsed.nodes.len(), 3);
    assert_eq!(parsed.skipped, 1);

    let mut bad_type: Vec<Value> = serde_json::from_str(&valid).expect("array");
    bad_type[0]["type"] = Value::from(9);
    let parsed = parse_meshcore(&Value::Array(bad_type).to_string(), fixture_time())
        .expect("snapshot still parses");
    assert_eq!(parsed.nodes.len(), 3);
    assert_eq!(parsed.skipped, 1);

    assert!(parse_meshcore("{\"not\": \"an array\"}", fixture_time()).is_err());
}

#[test]
fn snapshot_validation_rejects_truncated_and_tiny_bodies() {
    let meshtastic = parse_meshtastic(&meshtastic_body(), fixture_time()).expect("fixture");
    let error = validate_snapshot(&meshtastic, None).expect_err("3 < 1000 nodes");
    assert!(error.to_string().contains("at least 1000"), "{error}");

    let meshcore = parse_meshcore(&meshcore_body(), fixture_time()).expect("fixture");
    let error = validate_snapshot(&meshcore, None).expect_err("4 < 10000 nodes");
    assert!(error.to_string().contains("at least 10000"), "{error}");

    let mut large = meshtastic;
    let template = large.nodes[0].clone();
    large.nodes = (1..=MESHTASTIC_MIN_NODES + 10)
        .map(|index| {
            let mut node = template.clone();
            node.node_id = format!("!{index:08x}");
            node
        })
        .collect();
    assert_eq!(MESHTASTIC_MIN_NODES, 1000);
    validate_snapshot(&large, None).expect("a large snapshot passes");
    let error = validate_snapshot(&large, Some(i32::try_from(large.nodes.len()).unwrap() * 2))
        .expect_err("a >30% drop is rejected");
    assert!(error.to_string().contains("drop"), "{error}");

    let mut large_core = meshcore;
    let template = large_core.nodes[0].clone();
    large_core.nodes = (0..MESHCORE_MIN_NODES + 10)
        .map(|index| {
            let mut node = template.clone();
            node.node_id = format!("{index:064x}");
            node
        })
        .collect();
    validate_snapshot(&large_core, None).expect("a large MeshCore snapshot passes");
}

#[test]
fn optouts_filter_matches_source_and_node_id() {
    let mut parsed = parse_meshtastic(&meshtastic_body(), fixture_time()).expect("fixture");
    parsed.nodes.push({
        let mut node = parsed.nodes[0].clone();
        node.source = SOURCE_MESHCORE.to_string();
        node.node_id = "a".repeat(64);
        node
    });

    let optouts = HashSet::from([
        (SOURCE_MESHTASTIC.to_string(), "!010b5c24".to_string()),
        (SOURCE_MESHCORE.to_string(), "a".repeat(64)),
    ]);
    let filtered = filter_optouts(parsed.nodes, &optouts);
    assert_eq!(filtered.len(), 2);
    assert!(
        filtered
            .iter()
            .all(|node| node.node_id != "!010b5c24" && node.node_id != "a".repeat(64))
    );
}

#[test]
fn row_hash_is_stable_and_covers_typed_metadata() {
    let parsed = parse_meshtastic(&meshtastic_body(), fixture_time()).expect("fixture");
    let first = parsed.nodes[0].clone();
    assert_eq!(first.row_hash.len(), 64);
    assert_eq!(first.row_hash, first.clone().row_hash);

    let mut changed = first.clone();
    changed.long_name = Some("Renamed node".to_string());
    changed.row_hash = live_workers::sources::mesh::mesh_row_hash(&changed);
    assert_ne!(first.row_hash, changed.row_hash);
}
