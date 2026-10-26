use core_models::coords::{parse_coordinate_dms, parse_packed_coordinate};
use core_models::enums::{
    ChannelRole, LocationPrecision, ModulationSource, NetworkType, SourceType, StationKind,
};
use core_models::frequency::{FrequencyUnit, parse_frequency_hz, parse_frequency_list_hz};
use core_models::itu::parse_emission_code;
use core_models::keys::{business_key, channel_key, link_group_key, network_site_business_key};
use core_models::models::{ChannelDraft, NetworkSiteDraft, StationDraft};

#[test]
fn rrl_station_with_frequency_list_builds_three_channels() {
    let freqs = parse_frequency_list_hz("145,500, 145,600, 145,700", FrequencyUnit::MHz).unwrap();
    let mut station = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    station.location = Some(parse_coordinate_dms("51N02'21\"", "21E03'40\"").unwrap());
    station.location_precision = LocationPrecision::Exact;
    station.channels = freqs.into_iter().map(ChannelDraft::new).collect();
    assert_eq!(station.channels.len(), 3);
    station.validate().unwrap();
    assert_eq!(business_key(&station).len(), 64);
}

#[test]
fn radiolink_reverse_rows_share_link_group_key() {
    let a = parse_coordinate_dms("54N20'45.3''", "18E43'49.2''").unwrap();
    let b = parse_coordinate_dms("54N21'10.0''", "18E44'00.0''").unwrap();
    let key_ab = link_group_key(Some("RL/2026/1"), a, b);
    assert_eq!(key_ab, link_group_key(Some("RL/2026/1"), b, a));

    let mut station = StationDraft::new(SourceType::Radiolink, StationKind::Link);
    station.location = Some(a);
    station.location_precision = LocationPrecision::Exact;
    station.point_b_location = Some(b);
    station.link_group_key = Some(key_ab);
    station.channels = vec![
        ChannelDraft::new(7_100_000_000),
        ChannelDraft::new(7_200_000_000),
    ];
    assert_eq!(station.channels.len(), 2);
    let keys: std::collections::HashSet<_> = station.channels.iter().map(channel_key).collect();
    assert_eq!(keys.len(), 2);
    station.validate().unwrap();
}

#[test]
fn airport_packed_dms_and_itu_code_compose() {
    let coord = parse_packed_coordinate("501920", "212744").unwrap();
    let emission = parse_emission_code("5K00A3EJN").unwrap();
    let mut channel = ChannelDraft::new(118_100_000);
    channel.emission_code = Some(emission.raw.clone());
    channel.bandwidth_hz = emission.bandwidth_hz;
    channel.modulation = emission.modulation;
    channel.modulation_source = ModulationSource::Itu;
    channel.is_digital = emission.is_digital;

    let mut station = StationDraft::new(SourceType::Airport, StationKind::Airport);
    station.location = Some(coord);
    station.location_precision = LocationPrecision::PackedDms;
    station.channels = vec![channel];
    station.validate().unwrap();
}

#[test]
fn broadcast_station_with_36_directions_has_unique_channel_keys() {
    let mut station = StationDraft::new(SourceType::BroadcastTv, StationKind::Broadcast);
    station.location = Some(parse_coordinate_dms("49N51'00\"", "19E19'41\"").unwrap());
    station.location_precision = LocationPrecision::Exact;
    for i in 0..36 {
        let mut channel = ChannelDraft::new(474_000_000);
        channel.azimuth_deg = Some((i * 10) as f64);
        channel.channel_role = ChannelRole::Broadcast;
        station.channels.push(channel);
    }
    let keys: std::collections::HashSet<_> = station.channels.iter().map(channel_key).collect();
    assert_eq!(keys.len(), 36);
    station.validate().unwrap();
}

#[test]
fn pwp_station_with_packed_dms_and_ghz_channel() {
    let coord = parse_packed_coordinate("500828", "192405").unwrap();
    let freq = parse_frequency_hz("7,100", FrequencyUnit::GHz).unwrap();
    let mut station = StationDraft::new(SourceType::Pwp, StationKind::Fb);
    station.location = Some(coord);
    station.location_precision = LocationPrecision::PackedDms;
    station.teryt_code = Some("140000".into());
    station.coverage_radius_km = Some(10.0);
    station.channels = vec![ChannelDraft::new(freq)];
    station.validate().unwrap();
    assert_eq!(station.channels[0].freq_tx_hz, 7_100_000_000);
}

#[test]
fn gsm_network_site_has_no_station_channels() {
    let mut site = NetworkSiteDraft::new(SourceType::Gsm, NetworkType::Lte);
    site.site_ref = Some("WAW123".into());
    site.location = Some(parse_coordinate_dms("52N04'44\"", "21E04'59\"").unwrap());
    site.validate().unwrap();
    assert_eq!(network_site_business_key(&site).len(), 64);
}
