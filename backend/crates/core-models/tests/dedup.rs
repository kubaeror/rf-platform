use core_models::coords::Coordinate;
use core_models::dedup::{deduplicate_network_sites, deduplicate_sources, deduplicate_stations};
use core_models::enums::{LocationPrecision, NetworkType, SourceType, StationKind};
use core_models::keys::link_group_key;
use core_models::models::{ChannelDraft, NetworkSiteDraft, SourceDraft, StationDraft};
use serde_json::json;

fn station(name: &str) -> StationDraft {
    let mut s = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    s.station_name = Some(name.into());
    s.channels = vec![ChannelDraft::new(145_500_000)];
    s
}

fn radiolink(a: Coordinate, b: Coordinate) -> StationDraft {
    let mut s = StationDraft::new(SourceType::Radiolink, StationKind::Link);
    s.permit_number = Some("RL/2026/1".into());
    s.location = Some(a);
    s.location_precision = LocationPrecision::Exact;
    s.point_b_location = Some(b);
    s.link_group_key = Some(link_group_key(Some("RL/2026/1"), a, b));
    s.channels = vec![ChannelDraft::new(7_100_000_000)];
    s
}

#[test]
fn reversed_radiolink_rows_are_collapsed_as_one_station() {
    let a = Coordinate::new(52.1, 21.1).unwrap();
    let b = Coordinate::new(52.2, 21.2).unwrap();
    let out = deduplicate_stations(vec![radiolink(a, b), radiolink(b, a)]);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].occurrence_count, 2);
}

#[test]
fn exact_station_duplicates_are_collapsed_and_counted() {
    let out = deduplicate_stations(vec![
        station("Site A"),
        station("Site A"),
        station("Site B"),
    ]);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].station_name.as_deref(), Some("Site A"));
    assert_eq!(out[0].occurrence_count, 2);
    assert_eq!(out[1].occurrence_count, 1);
}

#[test]
fn same_business_key_with_different_row_hash_is_not_collapsed() {
    let a = station("Site A");
    let mut b = station("Site A");
    b.channels[0].freq_tx_hz = 145_600_000;
    assert_eq!(deduplicate_stations(vec![a, b]).len(), 2);
}

#[test]
fn source_duplicates_are_collapsed_by_identity_and_raw_hash() {
    let a = SourceDraft::new(SourceType::Rrl, json!({"freq": "145,500"}));
    let b = SourceDraft::new(SourceType::Rrl, json!({"freq": "145,500"}));
    let mut c = SourceDraft::new(SourceType::Rrl, json!({"freq": "145,600"}));
    c.source_record_id = Some("1".into());
    let out = deduplicate_sources(vec![a, b, c]);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].occurrence_count, 2);
}

#[test]
fn network_site_exact_duplicates_are_collapsed() {
    let mut a = NetworkSiteDraft::new(SourceType::Gsm, NetworkType::Lte);
    a.site_ref = Some("WAW123".into());
    let b = a.clone();
    assert_eq!(deduplicate_network_sites(vec![a, b]).len(), 1);
}

#[test]
fn empty_inputs_produce_empty_outputs() {
    assert!(deduplicate_stations(vec![]).is_empty());
    assert!(deduplicate_sources(vec![]).is_empty());
    assert!(deduplicate_network_sites(vec![]).is_empty());
}
