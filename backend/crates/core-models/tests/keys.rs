use chrono::NaiveDate;
use core_models::coords::Coordinate;
use core_models::enums::{
    ChannelRole, LocationPrecision, NetworkType, RegistryType, SourceType, StationKind,
    StationStatus,
};
use core_models::keys::{
    business_key, canonical_link_endpoints, channel_key, channel_row_hash, link_group_key,
    network_site_business_key, network_site_row_hash, registry_entry_business_key,
    registry_entry_row_hash, source_row_hash, station_row_hash,
};
use core_models::models::{
    ChannelDraft, NetworkSiteDraft, RegistryEntryDraft, SourceDraft, StationDraft,
};
use serde_json::json;

fn station() -> StationDraft {
    let mut s = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    s.station_name = Some("Radio Łódź".into());
    s.permit_number = Some("ABC/1/2026".into());
    s.location = Some(Coordinate::new(51.759, 19.456).unwrap());
    s.location_precision = LocationPrecision::Exact;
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
    s.channels = vec![
        ChannelDraft::new(7_100_000_000),
        ChannelDraft::new(7_200_000_000),
    ];
    s
}

#[test]
fn golden_business_and_channel_keys_are_stable() {
    assert_eq!(
        business_key(&station()),
        "5033c8657349b9b11a5815ce3c6a41ece594f8fab7946c5af2ebd694a18f74ad"
    );
    assert_eq!(
        channel_key(&ChannelDraft::new(145_500_000)),
        "d82cfea1d5c17bef4b8cba20d061cf67e9843407457423ef50c8b53a65bf4f8d"
    );
}

#[test]
fn golden_station_row_hash_is_stable() {
    assert_eq!(
        station_row_hash(&station()),
        "ce496e8bcc6e05e088cc7c893d69bb6adf69f5b8f78977fd6bd2540771965d32"
    );
}

#[test]
fn hashes_are_lowercase_sha256_hex() {
    let key = business_key(&station());
    assert_eq!(key.len(), 64);
    assert!(
        key.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
}

#[test]
fn business_key_is_stable_across_whitespace_and_case() {
    let a = station();
    let mut b = a.clone();
    b.station_name = Some("  RADIO   ŁÓDŹ ".into());
    b.permit_number = Some("  ABC/1/2026 ".into());
    assert_eq!(business_key(&a), business_key(&b));
}

#[test]
fn city_centroid_does_not_split_the_business_key() {
    let mut unknown = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    unknown.station_name = Some("City Only".into());
    unknown.location_name = Some("Warszawa".into());
    unknown.location_precision = LocationPrecision::Unknown;

    let mut city = unknown.clone();
    city.location = Some(Coordinate::new(52.2297, 21.0122).unwrap());
    city.location_precision = LocationPrecision::City;

    assert_eq!(business_key(&unknown), business_key(&city));
    assert_ne!(station_row_hash(&unknown), station_row_hash(&city));
}

#[test]
fn business_key_uses_callsign_for_amateur_stations() {
    let mut a = StationDraft::new(SourceType::Amateur, StationKind::Repeater);
    a.callsign = Some("SP5ABC".into());
    a.location_name = Some("Warszawa".into());
    let mut b = a.clone();
    b.callsign = Some("SP5XYZ".into());
    assert_ne!(business_key(&a), business_key(&b));
}

#[test]
fn source_record_id_is_only_a_fallback() {
    let mut a = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    a.station_name = Some("Site A".into());
    a.source_record_id = Some("1".into());
    let mut b = a.clone();
    b.source_record_id = Some("2".into());
    assert_eq!(business_key(&a), business_key(&b));

    let mut c = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    c.source_record_id = Some("1".into());
    let mut d = c.clone();
    d.source_record_id = Some("2".into());
    assert_ne!(business_key(&c), business_key(&d));
}

#[test]
fn channel_key_depends_on_technical_fields() {
    let a = ChannelDraft::new(145_500_000);
    let mut b = a.clone();
    b.azimuth_deg = Some(90.0);
    assert_ne!(channel_key(&a), channel_key(&b));
    b.azimuth_deg = None;
    b.channel_role = ChannelRole::Link;
    assert_ne!(channel_key(&a), channel_key(&b));
}

#[test]
fn station_row_hash_ignores_channel_order_and_provenance() {
    let mut a = station();
    a.channels = vec![
        ChannelDraft::new(145_500_000),
        ChannelDraft::new(145_600_000),
    ];
    let mut b = a.clone();
    b.channels.reverse();
    b.occurrence_count = 9;
    b.source_file = Some("other.csv".into());
    assert_eq!(station_row_hash(&a), station_row_hash(&b));
}

#[test]
fn station_row_hash_changes_when_technical_data_changes() {
    let a = station();
    let mut b = a.clone();
    b.channels[0].freq_tx_hz = 145_700_000;
    assert_ne!(station_row_hash(&a), station_row_hash(&b));
}

#[test]
fn station_row_hash_covers_channel_fields_outside_channel_key() {
    let a = station();
    let mut b = a.clone();
    b.channels[0].emission_code = Some("5K00A3EJN".into());
    assert_ne!(station_row_hash(&a), station_row_hash(&b));
}

#[test]
fn channel_row_hash_changes_on_emission_code_but_ignores_last_seen() {
    let mut a = ChannelDraft::new(145_500_000);
    a.emission_code = Some("5K00A3EJN".into());
    let mut b = a.clone();
    b.last_seen_snapshot = Some(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
    assert_eq!(channel_row_hash(&a), channel_row_hash(&b));
    b.emission_code = Some("6K80A3EJN".into());
    assert_ne!(channel_row_hash(&a), channel_row_hash(&b));
}

#[test]
fn source_row_hash_is_stable_for_json_key_order() {
    let a = SourceDraft::new(SourceType::Rrl, json!({"a": 1, "b": 2}));
    let b = SourceDraft::new(SourceType::Rrl, json!({"b": 2, "a": 1}));
    assert_eq!(source_row_hash(&a), source_row_hash(&b));
    let c = SourceDraft::new(SourceType::Rrl, json!({"a": 1, "b": 3}));
    assert_ne!(source_row_hash(&a), source_row_hash(&c));
}

#[test]
fn link_group_key_is_order_independent() {
    let a = Coordinate::new(52.1, 21.1).unwrap();
    let b = Coordinate::new(52.2, 21.2).unwrap();
    assert_eq!(
        link_group_key(Some("ABC/1"), a, b),
        link_group_key(Some("ABC/1"), b, a)
    );
    assert_ne!(
        link_group_key(Some("ABC/1"), a, b),
        link_group_key(Some("ABC/2"), a, b)
    );
}

#[test]
fn canonical_link_endpoints_are_order_independent() {
    let a = Coordinate::new(52.1, 21.1).unwrap();
    let b = Coordinate::new(52.2, 21.2).unwrap();
    assert_eq!(
        canonical_link_endpoints(a, b),
        canonical_link_endpoints(b, a)
    );
    assert_eq!(
        canonical_link_endpoints(a, b),
        (a, b),
        "the lower endpoint should come first"
    );
}

#[test]
fn reversed_radiolink_rows_share_business_key_and_row_hash() {
    let a = Coordinate::new(52.1, 21.1).unwrap();
    let b = Coordinate::new(52.2, 21.2).unwrap();
    let ab = radiolink(a, b);
    let ba = radiolink(b, a);
    assert_eq!(business_key(&ab), business_key(&ba));
    assert_eq!(station_row_hash(&ab), station_row_hash(&ba));
}

#[test]
fn network_site_keys_are_deterministic() {
    let mut site = NetworkSiteDraft::new(SourceType::Gsm, NetworkType::Lte);
    site.site_ref = Some("WAW123".into());
    site.location = Some(Coordinate::new(52.1, 21.1).unwrap());
    let mut other = site.clone();
    other.location_name = Some("Warszawa".into());
    assert_eq!(
        network_site_business_key(&site),
        network_site_business_key(&other)
    );
    assert_ne!(network_site_row_hash(&site), network_site_row_hash(&other));
}

#[test]
fn network_site_business_key_distinguishes_bands() {
    let mut site = NetworkSiteDraft::new(SourceType::Gsm, NetworkType::Lte);
    site.permit_number = Some("PERMIT-1".into());
    site.site_ref = Some("WAW123".into());
    site.location = Some(Coordinate::new(52.1, 21.1).unwrap());
    site.band_min_hz = Some(1_710_000_000);
    site.band_max_hz = Some(1_880_000_000);

    let same_band = site.clone();
    let mut other_band = site.clone();
    other_band.band_min_hz = Some(2_500_000_000);
    other_band.band_max_hz = Some(2_690_000_000);

    assert_eq!(
        network_site_business_key(&site),
        network_site_business_key(&same_band)
    );
    assert_ne!(
        network_site_business_key(&site),
        network_site_business_key(&other_band)
    );
}

#[test]
fn non_finite_numeric_values_do_not_panic() {
    let mut s = station();
    s.coverage_radius_km = Some(f64::NAN);
    assert_eq!(business_key(&s).len(), 64);
    assert_eq!(station_row_hash(&s).len(), 64);
}

#[test]
fn registry_business_key_ignores_state_but_row_hash_covers_it() {
    let mut entry = RegistryEntryDraft::new(RegistryType::MaritimeShip, SourceType::Registry);
    entry.name = Some("PAS-74".into());

    let mut other = entry.clone();
    other.status = StationStatus::Expired;
    other.valid_to = Some(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap());
    assert_eq!(
        registry_entry_business_key(&entry),
        registry_entry_business_key(&other)
    );
    assert_ne!(
        registry_entry_row_hash(&entry),
        registry_entry_row_hash(&other)
    );
}
