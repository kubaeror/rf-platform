//! Tests for the station accumulator.

use chrono::NaiveDate;
use core_models::enums::{DataQuality, SourceType, StationKind};
use core_models::models::{ChannelDraft, SourceDraft, StationDraft};
use serde_json::json;
use uke_ingestor::drafts::{ParsedStation, StationAccumulator};

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
}

fn channel(freq_tx_hz: i64, valid_to: Option<NaiveDate>) -> ChannelDraft {
    let mut channel = ChannelDraft::new(freq_tx_hz);
    channel.valid_to = valid_to;
    channel
}

fn station(name: &str, channels: Vec<ChannelDraft>) -> ParsedStation {
    let mut station = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    station.permit_number = Some("RRL/A/A/0001/2017".to_string());
    station.station_name = Some(name.to_string());
    station.data_quality = DataQuality::High;
    station.channels = channels;

    ParsedStation {
        station,
        sources: Vec::new(),
    }
}

#[test]
fn exact_duplicates_collapse_and_count_occurrences() {
    let mut accumulator = StationAccumulator::new();
    let parsed = station("Alpha", vec![channel(100_000_000, None)]);

    accumulator.add(parsed.clone());
    accumulator.add(parsed);

    let output = accumulator.finish();

    assert_eq!(output.len(), 1);
    assert_eq!(output[0].station.occurrence_count, 2);
    assert_eq!(output[0].station.channels.len(), 1);
}

#[test]
fn same_business_key_merges_channels() {
    let mut accumulator = StationAccumulator::new();

    accumulator.add(station("Alpha", vec![channel(100_000_000, None)]));
    accumulator.add(station("Alpha", vec![channel(200_000_000, None)]));

    let output = accumulator.finish();

    assert_eq!(output.len(), 1);
    assert_eq!(output[0].station.occurrence_count, 1);
    assert_eq!(output[0].station.channels.len(), 2);
    assert_eq!(
        output[0]
            .station
            .channels
            .iter()
            .map(|channel| channel.freq_tx_hz)
            .collect::<Vec<_>>(),
        vec![100_000_000, 200_000_000]
    );
}

#[test]
fn channel_conflicts_keep_the_later_valid_to() {
    let earlier = channel(100_000_000, Some(date(2026, 1, 1)));
    let later = channel(100_000_000, Some(date(2027, 1, 1)));

    let mut accumulator = StationAccumulator::new();
    accumulator.add(station("Alpha", vec![earlier.clone()]));
    accumulator.add(station("Alpha", vec![later.clone()]));

    let conflicts = accumulator.conflict_count();
    let output = accumulator.finish();

    assert_eq!(output.len(), 1);
    assert_eq!(output[0].station.channels.len(), 1);
    assert_eq!(
        output[0].station.channels[0].valid_to,
        Some(date(2027, 1, 1))
    );
    assert_eq!(conflicts, 1);

    // Input order does not change the winner.
    let mut reversed = StationAccumulator::new();
    reversed.add(station("Alpha", vec![later]));
    reversed.add(station("Alpha", vec![earlier]));
    let reversed_conflicts = reversed.conflict_count();
    let output = reversed.finish();
    assert_eq!(
        output[0].station.channels[0].valid_to,
        Some(date(2027, 1, 1))
    );
    assert_eq!(reversed_conflicts, 1);
}

#[test]
fn equivalent_sources_are_deduplicated_per_station() {
    let source = SourceDraft::new(SourceType::Rrl, json!({ "permit": "RRL/A/A/0001/2017" }));

    let mut first = station("Alpha", vec![]);
    first.sources = vec![source.clone()];
    let mut second = station("Alpha", vec![]);
    second.sources = vec![source];

    let mut accumulator = StationAccumulator::new();
    accumulator.add(first);
    accumulator.add(second);

    let output = accumulator.finish();

    assert_eq!(output.len(), 1);
    assert_eq!(output[0].station.occurrence_count, 2);
    assert_eq!(output[0].sources.len(), 1);
    assert_eq!(output[0].sources[0].occurrence_count, 2);
}

#[test]
fn latest_metadata_wins_within_a_business_key() {
    let mut older = station("Alpha", vec![]);
    older.station.valid_to = Some(date(2026, 1, 1));
    older.station.data_quality = DataQuality::Low;

    let mut newer = station("Alpha", vec![]);
    newer.station.valid_to = Some(date(2027, 1, 1));
    newer.station.data_quality = DataQuality::High;

    let mut accumulator = StationAccumulator::new();
    accumulator.add(newer);
    accumulator.add(older);

    let output = accumulator.finish();

    assert_eq!(output.len(), 1);
    assert_eq!(output[0].station.valid_to, Some(date(2027, 1, 1)));
    assert_eq!(output[0].station.data_quality, DataQuality::High);
}

#[test]
fn occurrence_count_tracks_the_selected_variant() {
    let mut older = station("Alpha", vec![channel(100_000_000, Some(date(2026, 1, 1)))]);
    older.station.valid_to = Some(date(2026, 1, 1));

    let mut newer = station("Alpha", vec![channel(100_000_000, Some(date(2027, 1, 1)))]);
    newer.station.valid_to = Some(date(2027, 1, 1));

    let mut accumulator = StationAccumulator::new();
    accumulator.add(older.clone());
    accumulator.add(older);
    accumulator.add(newer.clone());
    accumulator.add(newer);

    let output = accumulator.finish();

    assert_eq!(output.len(), 1);
    assert_eq!(output[0].station.valid_to, Some(date(2027, 1, 1)));
    // Each variant was observed twice; the selected variant's count is 2, not
    // the sum (4) or the maximum over every row hash.
    assert_eq!(output[0].station.occurrence_count, 2);
}
