use chrono::NaiveDate;
use core_models::coords::Coordinate;
use core_models::enums::{
    ChannelRole, LocationPrecision, Modulation, ModulationSource, SourceType, StationKind,
    StationStatus,
};
use core_models::models::{ChannelDraft, StationDraft};

#[test]
fn station_defaults_match_database_defaults() {
    let station = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    assert_eq!(station.location_precision, LocationPrecision::Unknown);
    assert_eq!(station.status, StationStatus::Active);
    assert_eq!(station.occurrence_count, 1);
    assert!(station.channels.is_empty());
    assert_eq!(station.location, None);
}

#[test]
fn channel_defaults_match_database_defaults() {
    let channel = ChannelDraft::new(145_500_000);
    assert_eq!(channel.modulation, Modulation::Unknown);
    assert_eq!(channel.modulation_source, ModulationSource::None);
    assert_eq!(channel.channel_role, ChannelRole::Tx);
    assert_eq!(channel.status, StationStatus::Active);
    assert_eq!(channel.freq_rx_hz, None);
}

#[test]
fn location_null_requires_unknown_precision() {
    let mut station = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    station.location_precision = LocationPrecision::Exact;
    assert!(station.validate().is_err());
    station.location_precision = LocationPrecision::Unknown;
    assert!(station.validate().is_ok());
}

#[test]
fn location_present_with_unknown_precision_is_allowed() {
    let mut station = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    station.location = Some(Coordinate::new(52.0, 21.0).unwrap());
    station.location_precision = LocationPrecision::Unknown;
    assert!(station.validate().is_ok());
}

#[test]
fn rejects_invalid_validity_window() {
    let mut station = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    station.valid_from = Some(NaiveDate::from_ymd_opt(2026, 2, 1).unwrap());
    station.valid_to = Some(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
    assert!(station.validate().is_err());
}

#[test]
fn point_b_requires_link_group_key() {
    let mut station = StationDraft::new(SourceType::Radiolink, StationKind::Link);
    station.point_b_location = Some(Coordinate::new(52.1, 21.1).unwrap());
    assert!(station.validate().is_err());
    station.link_group_key = Some("abc".into());
    assert!(station.validate().is_ok());
}

#[test]
fn point_b_rejects_blank_link_group_key() {
    let mut station = StationDraft::new(SourceType::Radiolink, StationKind::Link);
    station.point_b_location = Some(Coordinate::new(52.1, 21.1).unwrap());
    station.link_group_key = Some("   ".into());
    assert!(station.validate().is_err());
    station.link_group_key = Some("\t\n".into());
    assert!(station.validate().is_err());
}

#[test]
fn channel_validation_rejects_bad_frequencies_and_bandwidth() {
    let mut channel = ChannelDraft::new(0);
    assert!(channel.validate().is_err());
    channel.freq_tx_hz = 145_500_000;
    channel.freq_rx_hz = Some(0);
    assert!(channel.validate().is_err());
    channel.freq_rx_hz = Some(145_100_000);
    channel.bandwidth_hz = Some(0);
    assert!(channel.validate().is_err());
    channel.bandwidth_hz = Some(12_500);
    assert!(channel.validate().is_ok());
}

#[test]
fn station_validation_propagates_channel_errors() {
    let mut station = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    station.channels.push(ChannelDraft::new(0));
    assert!(station.validate().is_err());
}
