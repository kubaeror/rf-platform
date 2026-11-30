//! Amateur snapshot parser tests.
//!
//! The fixtures are built in memory so the tests stay hermetic: four
//! Windows-1250 CSV files mirroring the real UKE amateur exports, packed into
//! one ZIP archive.

use std::io::{Cursor, Write};

use bytes::Bytes;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, Modulation, ModulationSource, SourceType,
    StationKind, StationStatus,
};
use core_models::units::watts_to_dbw;
use serde_json::json;
use uke_ingestor::archive::RawArchive;
use uke_ingestor::dane::Snapshot;
use uke_ingestor::drafts::{IssueSeverity, ParseContext, ParseResult, ParsedData, ParsedStation};
use uke_ingestor::sources::amateur;
use uke_ingestor::{IngestError, Source};

const INDIVIDUALS_HEADERS: [&str; 6] = [
    "number",
    "valid_to",
    "call_sign",
    "category",
    "transmitter_power",
    "station_location",
];

const CLUBS_HEADERS: [&str; 22] = [
    "number",
    "valid_to",
    "call_sign",
    "category",
    "transmitter_power",
    "station_location",
    "station_city",
    "lat",
    "lng",
    "applicant_first_name",
    "applicant_last_name",
    "applicant_street",
    "applicant_house",
    "applicant_number",
    "enduser_first_name",
    "enduser_last_name",
    "enduser_street",
    "enduser_house",
    "enduser_number",
    "station_street",
    "station_house",
    "station_number",
];

const DEVICES_HEADERS: [&str; 10] = [
    "number",
    "valid_to",
    "call_sign",
    "category",
    "transmitter_power",
    "name_type_station",
    "emission",
    "input_frequency",
    "output_frequency",
    "station_location",
];

const CLUB_DEVICES_HEADERS: [&str; 13] = [
    "number",
    "valid_to",
    "call_sign",
    "category",
    "transmitter_power",
    "name_type_station",
    "emission",
    "input_frequency",
    "output_frequency",
    "station_location",
    "station_city",
    "lat",
    "lng",
];

const PERSONAL_VALUES: [&str; 13] = [
    "Janina", "Kowalska", "Prywatna", "7A", "111", "Zbigniew", "Nowacki", "Tajna", "9B", "222",
    "Stacyjna", "Hala7", "SN-4242",
];

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
}

fn snapshot_date() -> NaiveDate {
    date(2026, 10, 1)
}

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 2, 12, 0, 0)
        .single()
        .expect("valid test timestamp")
}

fn snapshot() -> Snapshot {
    Snapshot {
        source: Source::Amateur,
        dataset_id: "1051".to_string(),
        snapshot_date: snapshot_date(),
        resource_url: "https://api.dane.gov.pl/resources/1051/file".to_string(),
        filename: "1051-amateur.zip".to_string(),
        format: "zip".to_string(),
        title: "Amateur stations".to_string(),
        license: "CC BY 4.0".to_string(),
    }
}

fn context() -> ParseContext {
    ParseContext::new(snapshot(), now())
}

fn csv(headers: &[&str], rows: &[Vec<&str>]) -> String {
    let mut output = String::new();
    output.push_str(&headers.join(";"));
    output.push('\n');
    for row in rows {
        output.push_str(&row.join(";"));
        output.push('\n');
    }
    output
}

fn cp1250(text: &str) -> Vec<u8> {
    let (bytes, _, had_errors) = encoding_rs::WINDOWS_1250.encode(text);
    assert!(!had_errors, "fixture must encode as Windows-1250");
    bytes.into_owned()
}

fn zip_bytes(entries: &[(&str, &[u8])]) -> Bytes {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, contents) in entries {
            writer.start_file(*name, options).expect("start ZIP entry");
            writer.write_all(contents).expect("write ZIP entry");
        }
        writer.finish().expect("finish ZIP");
    }
    Bytes::from(cursor.into_inner())
}

fn individuals_csv() -> Vec<u8> {
    cp1250(&csv(
        &INDIVIDUALS_HEADERS,
        &[vec![
            "14/I/C/2016",
            "2026-09-20",
            "SQ4TES",
            "Kategoria1",
            "500",
            "Kleosin",
        ]],
    ))
}

fn clubs_csv() -> Vec<u8> {
    cp1250(&csv(
        &CLUBS_HEADERS,
        &[
            vec![
                "CLUB/1",
                "2030-01-01",
                "SP1ABC",
                "Kategoria1",
                "100",
                "UL. TAJNA 12",
                "STAROGARD GDAŃSKI",
                "53.9",
                "18.7",
                "Janina",
                "Kowalska",
                "Prywatna",
                "7A",
                "111",
                "Zbigniew",
                "Nowacki",
                "Tajna",
                "9B",
                "222",
                "Stacyjna",
                "Hala7",
                "SN-4242",
            ],
            vec![
                "CLUB/2",
                "2030-01-01",
                "SP2ABC",
                "Kategoria1",
                "100",
                "",
                "Wieś",
                "",
                "",
                "Janina",
                "Kowalska",
                "Prywatna",
                "7A",
                "111",
                "Zbigniew",
                "Nowacki",
                "Tajna",
                "9B",
                "222",
                "Stacyjna",
                "Hala7",
                "SN-4242",
            ],
        ],
    ))
}

fn individual_devices_csv() -> Vec<u8> {
    cp1250(&csv(
        &DEVICES_HEADERS,
        &[
            vec![
                "DC.WML...",
                "2030-12-01",
                "SR9UAL",
                "Kategoria5",
                "15",
                "PrzemiennikFMDV",
                "\"\"",
                "431.05",
                "438.65",
                "Łódź",
            ],
            vec![
                "APRS/1",
                "2030-12-01",
                "SP9APR",
                "Kategoria5",
                "10",
                "APRS DIGI",
                "\"\"",
                "",
                "\"439.875, 144.8\"",
                "Kraków",
            ],
        ],
    ))
}

fn club_devices_csv() -> Vec<u8> {
    cp1250(&csv(
        &CLUB_DEVICES_HEADERS,
        &[vec![
            "CD/1",
            "2030-01-01",
            "SP3CLB",
            "Kategoria5",
            "25",
            "Klubowy przekaźnik",
            "\"\"",
            "145.6",
            "145.0",
            "ULICA SEKRETNA 7",
            "Gdańsk",
            "54.35",
            "18.65",
        ]],
    ))
}

fn fixture_archive() -> Bytes {
    let individuals = individuals_csv();
    let clubs = clubs_csv();
    let individual_devices = individual_devices_csv();
    let club_devices = club_devices_csv();

    zip_bytes(&[
        ("individuals_2026.csv", &individuals),
        ("clubs_2026.csv", &clubs),
        ("individual_devices_2026.csv", &individual_devices),
        ("club_devices_2026.csv", &club_devices),
        ("readme.txt", b"unrelated file"),
    ])
}

fn parse_bytes(bytes: Bytes, ctx: &ParseContext) -> Result<ParseResult, IngestError> {
    let archive = RawArchive::from_bytes(&ctx.snapshot, bytes, u64::MAX).expect("build archive");
    amateur::parse(&archive, ctx)
}

fn stations(result: &ParseResult) -> &[ParsedStation] {
    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    stations
}

fn station_by_callsign<'a>(stations: &'a [ParsedStation], callsign: &str) -> &'a ParsedStation {
    stations
        .iter()
        .find(|parsed| parsed.station.callsign.as_deref() == Some(callsign))
        .unwrap_or_else(|| panic!("no station with callsign {callsign}"))
}

fn approx(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn parses_every_selected_amateur_file() {
    let result = parse_bytes(fixture_archive(), &context()).expect("parse amateur archive");

    assert_eq!(result.rows_read, 6);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let stations = stations(&result);
    assert_eq!(stations.len(), 6);

    let individual = station_by_callsign(stations, "SQ4TES").station.clone();
    assert_eq!(individual.source_type, SourceType::Amateur);
    assert_eq!(individual.station_kind, StationKind::Site);
    assert_eq!(individual.station_name.as_deref(), Some("SQ4TES"));
    assert_eq!(individual.callsign.as_deref(), Some("SQ4TES"));
    assert_eq!(individual.location_name.as_deref(), Some("Kleosin"));
    assert_eq!(individual.location, None);
    assert_eq!(individual.location_precision, LocationPrecision::Unknown);
    assert!(individual.channels.is_empty());
    assert_eq!(individual.data_quality, DataQuality::Low);
    assert_eq!(individual.status, StationStatus::Expired);
    assert_eq!(individual.valid_to, Some(date(2026, 9, 20)));
    assert_eq!(individual.operator_name, None);
    assert_eq!(individual.permit_number.as_deref(), Some("14/I/C/2016"));
    assert_eq!(individual.source_record_id.as_deref(), Some("14/I/C/2016"));
    assert_eq!(individual.occurrence_count, 1);
    assert_eq!(individual.first_seen_snapshot, Some(snapshot_date()));
    assert_eq!(individual.last_seen_snapshot, Some(snapshot_date()));
    assert_eq!(individual.last_confirmed_at, Some(now()));
    assert_eq!(individual.source_dataset.as_deref(), Some("1051"));
    assert_eq!(
        individual.source_file.as_deref(),
        Some("individuals_2026.csv")
    );
    assert_eq!(
        individual.source_url.as_deref(),
        Some("https://api.dane.gov.pl/resources/1051/file")
    );
    assert_eq!(individual.source_license.as_deref(), Some("CC BY 4.0"));

    let club = station_by_callsign(stations, "SP1ABC").station.clone();
    assert_eq!(club.station_kind, StationKind::Site);
    assert_eq!(club.station_name.as_deref(), Some("SP1ABC"));
    assert_eq!(club.location_name.as_deref(), Some("STAROGARD GDAŃSKI"));
    let club_location = club.location.expect("club location");
    approx(club_location.lat(), 53.9);
    approx(club_location.lon(), 18.7);
    assert_eq!(club.location_precision, LocationPrecision::Exact);
    assert_eq!(club.data_quality, DataQuality::Medium);
    assert_eq!(club.status, StationStatus::Active);
    assert!(club.channels.is_empty());
    assert_eq!(club.operator_name, None);

    let club_without_coords = station_by_callsign(stations, "SP2ABC").station.clone();
    assert_eq!(club_without_coords.location, None);
    assert_eq!(
        club_without_coords.location_precision,
        LocationPrecision::Unknown
    );
    assert_eq!(club_without_coords.location_name.as_deref(), Some("Wieś"));

    let device = station_by_callsign(stations, "SR9UAL").station.clone();
    assert_eq!(device.station_kind, StationKind::Repeater);
    assert_eq!(device.station_name.as_deref(), Some("PrzemiennikFMDV"));
    assert_eq!(device.callsign.as_deref(), Some("SR9UAL"));
    assert_eq!(device.location_name.as_deref(), Some("Łódź"));
    assert_eq!(device.location, None);
    assert_eq!(device.location_precision, LocationPrecision::Unknown);
    assert_eq!(device.data_quality, DataQuality::Low);
    assert_eq!(device.status, StationStatus::Active);
    assert_eq!(device.valid_to, Some(date(2030, 12, 1)));
    assert_eq!(device.channels.len(), 1);

    let channel = &device.channels[0];
    assert_eq!(channel.freq_tx_hz, 438_650_000);
    assert_eq!(channel.freq_rx_hz, Some(431_050_000));
    assert_eq!(channel.channel_role, ChannelRole::Tx);
    assert_eq!(channel.erp_watts, Some(15.0));
    assert_eq!(channel.erp_dbw, Some(watts_to_dbw(15.0)));
    assert_eq!(channel.emission_code, None);
    assert_eq!(channel.bandwidth_hz, None);
    assert_eq!(channel.modulation, Modulation::Unknown);
    assert_eq!(channel.is_digital, None);
    assert_eq!(channel.modulation_source, ModulationSource::None);
    assert_eq!(channel.status, StationStatus::Active);
    assert_eq!(channel.valid_from, None);
    assert_eq!(channel.valid_to, Some(date(2030, 12, 1)));
    assert_eq!(channel.last_seen_snapshot, Some(snapshot_date()));

    let aprs = station_by_callsign(stations, "SP9APR").station.clone();
    assert_eq!(aprs.station_kind, StationKind::Repeater);
    assert_eq!(aprs.channels.len(), 2);
    assert_eq!(aprs.channels[0].freq_tx_hz, 439_875_000);
    assert_eq!(aprs.channels[0].freq_rx_hz, None);
    assert_eq!(aprs.channels[0].channel_role, ChannelRole::Tx);
    assert_eq!(aprs.channels[1].freq_tx_hz, 144_800_000);
    assert_eq!(aprs.channels[1].freq_rx_hz, None);
    assert_eq!(aprs.channels[1].channel_role, ChannelRole::Tx);

    let club_device = station_by_callsign(stations, "SP3CLB").station.clone();
    assert_eq!(club_device.station_kind, StationKind::Repeater);
    assert_eq!(
        club_device.station_name.as_deref(),
        Some("Klubowy przekaźnik")
    );
    assert_eq!(club_device.location_name.as_deref(), Some("Gdańsk"));
    let club_device_location = club_device.location.expect("club device location");
    approx(club_device_location.lat(), 54.35);
    approx(club_device_location.lon(), 18.65);
    assert_eq!(club_device.location_precision, LocationPrecision::Exact);
    assert_eq!(club_device.data_quality, DataQuality::Medium);
    assert_eq!(club_device.channels.len(), 1);
    assert_eq!(club_device.channels[0].freq_tx_hz, 145_000_000);
    assert_eq!(club_device.channels[0].freq_rx_hz, Some(145_600_000));
    assert_eq!(club_device.channels[0].channel_role, ChannelRole::Tx);
}

#[test]
fn input_only_frequency_produces_rx_channel() {
    let bytes = cp1250(&csv(
        &DEVICES_HEADERS,
        &[vec![
            "RX/1",
            "2030-12-01",
            "SP9RX",
            "Kategoria1",
            "5",
            "Odbiornik",
            "\"\"",
            "145.6",
            "",
            "Poznań",
        ]],
    ));
    let result = parse_bytes(zip_bytes(&[("individual_devices.csv", &bytes)]), &context())
        .expect("parse input-only device");

    let station = &stations(&result)[0].station;
    assert_eq!(station.station_kind, StationKind::Site);
    assert_eq!(station.channels.len(), 1);
    assert_eq!(station.channels[0].freq_tx_hz, 145_600_000);
    assert_eq!(station.channels[0].freq_rx_hz, None);
    assert_eq!(station.channels[0].channel_role, ChannelRole::Rx);
}

#[test]
fn club_personal_fields_are_not_persisted() {
    let result = parse_bytes(fixture_archive(), &context()).expect("parse amateur archive");
    let parsed = station_by_callsign(stations(&result), "SP1ABC");

    let raw = &parsed.sources[0].raw;
    let raw_json = serde_json::to_string(raw).expect("serialize raw");
    let station_json = serde_json::to_string(&parsed.station).expect("serialize station");
    let source_json = serde_json::to_string(&parsed.sources[0]).expect("serialize source");

    for value in PERSONAL_VALUES {
        assert!(!raw_json.contains(value), "raw contains personal {value:?}");
        assert!(
            !station_json.contains(value),
            "station contains personal {value:?}"
        );
        assert!(
            !source_json.contains(value),
            "source contains personal {value:?}"
        );
    }

    let allowed = [
        "number",
        "valid_to",
        "call_sign",
        "category",
        "transmitter_power",
        "station_city",
        "lat",
        "lng",
    ];
    let raw_object = raw.as_object().expect("raw object");
    for key in raw_object.keys() {
        assert!(
            allowed.contains(&key.as_str()),
            "unexpected raw key {key:?}"
        );
    }

    assert_eq!(raw["number"], json!("CLUB/1"));
    assert_eq!(raw["call_sign"], json!("SP1ABC"));
    assert_eq!(raw["station_city"], json!("STAROGARD GDAŃSKI"));
    assert_eq!(raw["lat"], json!("53.9"));
    assert_eq!(raw["lng"], json!("18.7"));
    assert_eq!(parsed.station.operator_name, None);
    assert_eq!(parsed.station.station_name.as_deref(), Some("SP1ABC"));
}

#[test]
fn club_station_location_is_ignored_in_name_and_raw_source() {
    let result = parse_bytes(fixture_archive(), &context()).expect("parse amateur archive");

    for (callsign, sensitive_location, expected_city) in [
        ("SP1ABC", "UL. TAJNA 12", "STAROGARD GDAŃSKI"),
        ("SP3CLB", "ULICA SEKRETNA 7", "Gdańsk"),
    ] {
        let parsed = station_by_callsign(stations(&result), callsign);
        assert_eq!(parsed.station.location_name.as_deref(), Some(expected_city));

        let raw = serde_json::to_string(&parsed.sources[0].raw).expect("serialize raw");
        let source = serde_json::to_string(&parsed.sources[0]).expect("serialize source");
        assert!(!raw.contains(sensitive_location), "raw contains address");
        assert!(
            !source.contains(sensitive_location),
            "source contains address"
        );
        assert!(
            !parsed.sources[0]
                .raw
                .as_object()
                .unwrap()
                .contains_key("station_location"),
            "club raw payload contains station_location"
        );
    }
}

#[test]
fn amateur_city_only_is_unknown() {
    let result =
        parse_bytes(zip_bytes(&[("clubs.csv", &clubs_csv())]), &context()).expect("parse clubs");

    let station = &station_by_callsign(stations(&result), "SP2ABC").station;
    assert_eq!(station.location_name.as_deref(), Some("Wieś"));
    assert_eq!(station.location, None);
    assert_eq!(station.location_precision, LocationPrecision::Unknown);
}

#[test]
fn malformed_club_coordinates_retain_station_and_warn() {
    let bytes = cp1250(&csv(
        &CLUBS_HEADERS,
        &[vec![
            "CLUB/BAD",
            "2030-01-01",
            "SP9BAD",
            "Kategoria1",
            "100",
            "",
            "Wieś",
            "not-a-latitude",
            "18.7",
        ]],
    ));

    let result = parse_bytes(zip_bytes(&[("clubs.csv", &bytes)]), &context())
        .expect("a malformed coordinate must not fail a strict run");

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    let stations = stations(&result);
    assert_eq!(stations.len(), 1, "the station must be retained");
    let station = &stations[0].station;
    assert_eq!(station.callsign.as_deref(), Some("SP9BAD"));
    assert_eq!(station.location, None);
    assert_eq!(station.location_precision, LocationPrecision::Unknown);
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
    assert!(
        result.issues[0].message.contains("invalid coordinates"),
        "issue: {:?}",
        result.issues[0]
    );
}

#[test]
fn rejects_archive_without_amateur_csv() {
    let bytes = zip_bytes(&[("readme.txt", b"nothing here")]);
    let error = parse_bytes(bytes, &context()).expect_err("archive must be rejected");
    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };
    assert!(message.contains("no amateur CSV"), "{message}");
    assert!(message.contains("readme.txt"), "{message}");
}

#[test]
fn rejects_missing_required_header() {
    let bytes = cp1250(&csv(
        &[
            "number",
            "valid_to",
            "call_sign",
            "category",
            "transmitter_power",
        ],
        &[vec![
            "14/I/C/2016",
            "2026-09-20",
            "SQ4TES",
            "Kategoria1",
            "500",
        ]],
    ));
    let error = parse_bytes(zip_bytes(&[("individuals.csv", &bytes)]), &context())
        .expect_err("missing header must be rejected");
    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };
    assert!(message.contains("station_location"), "{message}");
}

#[test]
fn limit_zero_reads_nothing() {
    let mut ctx = context();
    ctx.limit = Some(0);

    let result = parse_bytes(fixture_archive(), &ctx).expect("parse with zero limit");

    assert_eq!(result.rows_read, 0);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    assert!(stations(&result).is_empty());
}

#[test]
fn blank_device_fields_are_absent() {
    let bytes = cp1250(&csv(
        &DEVICES_HEADERS,
        &[vec!["BLANK/1", "", "SP9BLK", "", "", "", "", "", "", ""]],
    ));
    let result = parse_bytes(zip_bytes(&[("individual_devices.csv", &bytes)]), &context())
        .expect("parse blank device row");

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let station = &stations(&result)[0].station;
    assert_eq!(station.station_kind, StationKind::Site);
    assert_eq!(station.station_name.as_deref(), Some("SP9BLK"));
    assert_eq!(station.callsign.as_deref(), Some("SP9BLK"));
    assert_eq!(station.location, None);
    assert_eq!(station.location_precision, LocationPrecision::Unknown);
    assert_eq!(station.location_name, None);
    assert_eq!(station.valid_to, None);
    assert_eq!(station.status, StationStatus::Active);
    assert!(
        station.channels.is_empty(),
        "blank frequency lists must produce no channels"
    );
}

#[test]
fn invalid_numeric_and_date_values_are_rejected_or_collected() {
    for (column, value, needle) in [
        (4usize, "not-a-number", "transmitter_power"),
        (1usize, "not-a-date", "valid_to"),
    ] {
        let mut row = vec![
            "DEV/1",
            "2030-01-01",
            "SP9DEV",
            "Kategoria1",
            "10",
            "Repeater",
            "\"\"",
            "145.0",
            "145.6",
            "Poznań",
        ];
        row[column] = value;
        let csv_bytes = cp1250(&csv(&DEVICES_HEADERS, &[row]));
        let bytes = zip_bytes(&[("individual_devices.csv", &csv_bytes)]);

        let error = parse_bytes(bytes.clone(), &context()).expect_err("invalid value must fail");
        let IngestError::Parse(message) = error else {
            panic!("expected parse error, got {error:?}");
        };
        assert!(
            message.contains(needle),
            "column {column}: unexpected message: {message}"
        );

        let mut ctx = context();
        ctx.skip_invalid = true;
        let result = parse_bytes(bytes, &ctx).expect("skip invalid row");
        assert_eq!(result.rows_read, 1);
        assert_eq!(result.rows_skipped, 1);
        assert_eq!(result.issues.len(), 1);
        assert_eq!(
            result.issues[0].severity,
            uke_ingestor::drafts::IssueSeverity::Skipped
        );
        assert!(
            result.issues[0].message.contains(needle),
            "column {column}: issue: {:?}",
            result.issues[0]
        );
        assert!(stations(&result).is_empty());
    }
}
