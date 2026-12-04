//! Unit tests for the Packet Broker Mapper gateway parser.
//!
//! The fixtures are static and anonymised. No test here touches the network or
//! a database; they pin the source's bare-array shape, optional fields, contact
//! scrubbing, uppercase identifiers, and the Poland bounding-box rule.

use chrono::{TimeZone, Utc};
use worker_runtime::sources::lorawan::{
    PacketBrokerGateway, external_id, normalize_gateway, parse_gateways, within_poland_bbox,
};

const PAGE1: &[u8] = include_bytes!("fixtures/pb_gateways_page1.json");
const PAGE2: &[u8] = include_bytes!("fixtures/pb_gateways_page2.json");
const EMPTY: &[u8] = include_bytes!("fixtures/pb_gateways_empty.json");
const DETAILS_CONTACTS: &[u8] = include_bytes!("fixtures/details_contacts.json");

fn parsed_page1() -> Vec<PacketBrokerGateway> {
    parse_gateways(PAGE1).expect("page 1 parses")
}

#[test]
fn parses_complete_sparse_and_optional_rows() {
    let gateways = parsed_page1();
    assert_eq!(gateways.len(), 3);

    let complete = &gateways[0];
    assert_eq!(complete.net_id, "000013");
    assert_eq!(complete.tenant_id, "example-tenant");
    assert_eq!(complete.gateway_id, "test-gw-01");
    assert_eq!(complete.eui.as_deref(), Some("0000000000000001"));
    assert_eq!(complete.cluster_id.as_deref(), Some("eu1.example.invalid"));
    assert_eq!(
        complete.updated_at,
        Some(Utc.with_ymd_and_hms(2026, 12, 4, 9, 18, 32).unwrap())
    );
    let location = complete.location.as_ref().expect("location");
    assert_eq!(location.latitude, 52.10);
    assert_eq!(location.longitude, 19.20);
    assert_eq!(location.altitude, Some(120.0));
    assert_eq!(location.accuracy, Some(5.0));
    assert_eq!(complete.antenna_placement.as_deref(), Some("OUTDOOR"));
    assert_eq!(complete.antenna_count, Some(1));
    assert_eq!(complete.fine_timestamps, Some(false));
    assert_eq!(complete.online, Some(true));
    assert_eq!(
        complete.raw["unexpectedField"]["nested"],
        serde_json::Value::Bool(true),
        "unknown fields are ignored by the typed parser and retained in raw"
    );

    let sparse = &gateways[1];
    assert_eq!(sparse.eui, None);
    assert_eq!(sparse.cluster_id, None);
    assert_eq!(sparse.antenna_placement, None);
    assert_eq!(sparse.antenna_count, None);
    assert_eq!(sparse.fine_timestamps, None);
    assert_eq!(sparse.online, Some(false));
    let location = sparse.location.as_ref().expect("location");
    assert_eq!(location.altitude, Some(0.0));
    assert_eq!(location.accuracy, Some(0.0));

    let third = &gateways[2];
    assert_eq!(third.net_id, "C00082", "net IDs are uppercased");
    assert_eq!(third.eui.as_deref(), Some("000000000000000B"));
    assert_eq!(
        third.online, None,
        "a missing online flag stays unknown, not false"
    );
}

#[test]
fn ids_are_packet_broker_scoped_and_uppercase_the_network() {
    let gateways = parsed_page1();
    assert_eq!(
        external_id(&gateways[0]),
        "pb:000013:example-tenant:test-gw-01"
    );
    assert_eq!(
        external_id(&gateways[2]),
        "pb:C00082:example-tenant:test-gw-03"
    );

    let page2 = parse_gateways(PAGE2).expect("page 2 parses");
    assert_eq!(
        external_id(&page2[0]),
        external_id(&gateways[0]),
        "the boundary duplicate shares one external_id"
    );
}

#[test]
fn contacts_never_reach_the_scrubbed_raw_payload() {
    let gateways = parse_gateways(DETAILS_CONTACTS).expect("details with contacts parses");
    assert_eq!(gateways.len(), 1);
    let gateway = &gateways[0];

    assert!(gateway.raw.get("administrativeContact").is_none());
    assert!(gateway.raw.get("technicalContact").is_none());
    let serialized = gateway.raw.to_string();
    assert!(!serialized.contains("administrativeContact"));
    assert!(!serialized.contains("technicalContact"));
    assert!(!serialized.contains("test@example.invalid"));

    let normalized = normalize_gateway(gateway, Utc::now()).expect("row normalizes");
    assert!(normalized.raw.get("administrativeContact").is_none());
    assert!(normalized.raw.get("technicalContact").is_none());
    assert!(!normalized.raw.to_string().contains("test@example.invalid"));
}

#[test]
fn a_complete_row_normalizes_to_the_database_shape() {
    let gateways = parsed_page1();
    let now = Utc.with_ymd_and_hms(2026, 12, 4, 12, 0, 0).unwrap();
    let gateway = normalize_gateway(&gateways[0], now).expect("row normalizes");

    assert_eq!(gateway.external_id, "pb:000013:example-tenant:test-gw-01");
    assert_eq!(gateway.net_id, "000013");
    assert_eq!(gateway.tenant_id, "example-tenant");
    assert_eq!(gateway.gateway_id, "test-gw-01");
    assert_eq!(gateway.eui.as_deref(), Some("0000000000000001"));
    assert_eq!(gateway.cluster_id.as_deref(), Some("eu1.example.invalid"));
    assert_eq!(gateway.latitude, 52.10);
    assert_eq!(gateway.longitude, 19.20);
    assert_eq!(gateway.altitude_m, Some(120.0));
    assert_eq!(gateway.accuracy_m, Some(5.0));
    assert_eq!(gateway.online, Some(true));
    assert_eq!(gateway.antenna_placement.as_deref(), Some("OUTDOOR"));
    assert_eq!(gateway.antenna_count, Some(1));
    assert_eq!(gateway.fine_timestamps, Some(false));
    assert_eq!(gateway.frequency_plan.as_deref(), Some("EU_863_870"));
    assert_eq!(gateway.frequency_plan_source, "inferred_pl");
    assert_eq!(
        gateway.source_updated_at,
        Utc.with_ymd_and_hms(2026, 12, 4, 9, 18, 32).unwrap(),
        "source_updated_at is the source's updatedAt, never the sync time"
    );
    assert_eq!(gateway.raw_hash.len(), 64);
    assert!(
        gateway
            .raw_hash
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    );

    let same = normalize_gateway(&gateways[0], now).expect("row normalizes");
    assert_eq!(
        gateway.raw_hash, same.raw_hash,
        "the same payload hashes deterministically"
    );
}

#[test]
fn normalize_revalidates_identifiers_for_hand_built_rows() {
    let mut gateway = parsed_page1()[0].clone();
    gateway.net_id = "c00082".to_string();
    gateway.eui = Some("00000000000000ab".to_string());
    gateway.antenna_count = Some(0);

    let normalized = normalize_gateway(&gateway, Utc::now()).expect("row normalizes");
    assert_eq!(normalized.net_id, "C00082");
    assert_eq!(normalized.eui.as_deref(), Some("00000000000000AB"));
    assert_eq!(normalized.antenna_count, None);
    assert_eq!(
        normalized.external_id,
        "pb:C00082:example-tenant:test-gw-01"
    );

    gateway.net_id = "not-hex".to_string();
    assert!(normalize_gateway(&gateway, Utc::now()).is_none());
    gateway.net_id = "000013".to_string();
    gateway.eui = Some("not-hex".to_string());
    let normalized = normalize_gateway(&gateway, Utc::now()).expect("bad EUI is dropped");
    assert_eq!(normalized.eui, None);
}

#[test]
fn rows_outside_poland_get_no_inferred_frequency_plan() {
    let mut gateway = parsed_page1()[0].clone();
    gateway.location = Some(worker_runtime::sources::lorawan::Location {
        latitude: 48.0,
        longitude: 20.0,
        altitude: None,
        accuracy: None,
    });

    let normalized = normalize_gateway(&gateway, Utc::now()).expect("row still normalizes");
    assert_eq!(normalized.frequency_plan, None);
    assert_eq!(normalized.frequency_plan_source, "unknown");
}

#[test]
fn the_bbox_is_inclusive_on_every_edge() {
    assert!(within_poland_bbox(49.0, 14.1));
    assert!(within_poland_bbox(54.9, 24.2));
    assert!(within_poland_bbox(52.0, 19.2));

    assert!(!within_poland_bbox(48.9999, 19.2));
    assert!(!within_poland_bbox(55.0, 19.2));
    assert!(!within_poland_bbox(52.0, 14.0999));
    assert!(!within_poland_bbox(52.0, 24.2001));
}

#[test]
fn rows_missing_required_fields_are_skipped_not_fatal() {
    let body = br#"[
      {"tenantID":"example-tenant","id":"no-net","updatedAt":"2026-12-04T00:00:00Z","location":{"latitude":52.0,"longitude":19.0}},
      {"netID":"000013","id":"no-tenant","updatedAt":"2026-12-04T00:00:00Z","location":{"latitude":52.0,"longitude":19.0}},
      {"netID":"000013","tenantID":"example-tenant","updatedAt":"2026-12-04T00:00:00Z","location":{"latitude":52.0,"longitude":19.0}},
      {"netID":"ZZZZZZ","tenantID":"example-tenant","id":"bad-net","updatedAt":"2026-12-04T00:00:00Z","location":{"latitude":52.0,"longitude":19.0}},
      {"netID":"000013","tenantID":"example-tenant","id":"no-location","updatedAt":"2026-12-04T00:00:00Z"}
    ]"#;

    let gateways = parse_gateways(body).expect("a page of sparse rows is not a parse error");
    assert!(
        gateways.is_empty(),
        "required identifiers and location are enforced per row"
    );
}

#[test]
fn malformed_optional_values_do_not_crash_the_parser() {
    let body = br#"[
      {
        "netID": "000013",
        "tenantID": "example-tenant",
        "id": "bad-optionals",
        "eui": "not-hex",
        "clusterID": "",
        "location": {"latitude": 52.0, "longitude": 19.0, "altitude": "high"},
        "antennaCount": 0
      }
    ]"#;

    let gateways = parse_gateways(body).expect("bad optional fields do not fail the page");
    assert_eq!(gateways.len(), 1);
    assert_eq!(gateways[0].eui, None);
    assert_eq!(gateways[0].cluster_id, None);
    assert_eq!(gateways[0].antenna_count, None);
    let location = gateways[0].location.as_ref().expect("location");
    assert_eq!(location.altitude, None, "a non-numeric altitude is unknown");
    assert_eq!(
        gateways[0].updated_at, None,
        "a missing updatedAt leaves the row un-normalizable"
    );
    assert!(
        normalize_gateway(&gateways[0], Utc::now()).is_none(),
        "a row without updatedAt cannot satisfy source_updated_at"
    );
}

#[test]
fn the_response_must_be_a_bare_json_array() {
    assert!(parse_gateways(b"{\"gateways\":[]}").is_err());
    assert!(parse_gateways(b"not json").is_err());
    assert!(parse_gateways(b"").is_err());

    assert_eq!(
        parse_gateways(EMPTY).expect("an empty page is valid").len(),
        0
    );
}
