//! Broadcast radio snapshot parser tests.
//!
//! The fixtures are built in memory so the tests stay hermetic: UTF-8 with a
//! byte-order mark and Windows-1250 CSV files that mirror the real UKE
//! broadcast exports (UKF, DAB, and longwave).

use std::io::{Cursor, Write};

use bytes::Bytes;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, Modulation, ModulationSource, Polarization,
    SourceType, StationKind, StationStatus,
};
use serde_json::json;
use uke_ingestor::archive::RawArchive;
use uke_ingestor::dane::Snapshot;
use uke_ingestor::drafts::{IssueSeverity, ParseContext, ParseResult, ParsedData, ParsedStation};
use uke_ingestor::sources::broadcast;
use uke_ingestor::{IngestError, Source};

const UKF_BASE_HEADERS: [&str; 16] = [
    "F [MHz]",
    "Nazwa stacji",
    "Lokalizacja stacji",
    "Dł. geogr.",
    "Sz. geogr.",
    "H ant.",
    "Pol.",
    "Syst.",
    "ERP[dBW]",
    "ERP[kW]",
    "Char.",
    "Nadawca",
    "Nr pozwolenia",
    "Status",
    "Data wydania",
    "Data ważności",
];

const DAB_BASE_HEADERS: [&str; 18] = [
    "Czestotliwość środkowa [MHz]",
    "Szerokość kanału [MHz]",
    "Nazwa multipleksu",
    "Nazwa stacji",
    "Lokalizacja stacji",
    "Dł.geogr. (WGS84)",
    "Sz.geogr. (WGS84)",
    "ERP[dBW]",
    "ERP[kW]",
    "Charakterystyka",
    "H ant.",
    "Pol.",
    "System emisji",
    "Nadawca",
    "Nr pozwolenia",
    "Status",
    "Data wydania",
    "Data ważności",
];

const LW_BASE_HEADERS: [&str; 14] = [
    "F [kHz]",
    "Nazwa stacji",
    "Lokalizacja stacji",
    "M1 Dł.geogr. WGS84",
    "M1 Sz.geogr. WGS84",
    "ERP[kW]",
    "ERP[dBW]",
    "Char.",
    "System emisji",
    "Nadawca",
    "Nr decyzji",
    "Status",
    "Data wydania",
    "Data ważności",
];

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
}

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 2, 12, 0, 0)
        .single()
        .expect("valid test timestamp")
}

fn snapshot(filename: &str) -> Snapshot {
    Snapshot {
        source: Source::BroadcastRadio,
        dataset_id: "723".to_string(),
        snapshot_date: date(2026, 10, 1),
        resource_url: "https://api.dane.gov.pl/resources/723/file".to_string(),
        filename: filename.to_string(),
        format: "zip".to_string(),
        title: "Broadcast radio".to_string(),
        license: "CC BY 4.0".to_string(),
    }
}

fn context(filename: &str) -> ParseContext {
    ParseContext::new(snapshot(filename), now())
}

fn direction_headers() -> Vec<String> {
    (0..36).map(|index| format!("{}°", index * 10)).collect()
}

fn direction_values(value: &str) -> Vec<String> {
    vec![value.to_string(); 36]
}

fn csv(headers: &[String], rows: &[Vec<String>]) -> String {
    let mut output = String::new();
    output.push_str(&headers.join(";"));
    output.push('\n');
    for row in rows {
        output.push_str(&row.join(";"));
        output.push('\n');
    }
    output
}

fn ukf_headers() -> Vec<String> {
    let mut headers: Vec<String> = UKF_BASE_HEADERS
        .iter()
        .map(|header| (*header).to_string())
        .collect();
    headers.extend(direction_headers());
    headers
}

fn ukf_row_named(name: &str, permit: &str) -> Vec<String> {
    let mut row: Vec<String> = vec![
        "99.5",
        name,
        "Łódź",
        "19E27'30.0''",
        "51N45'12.5''",
        "120",
        "V",
        "",
        "20",
        "0.1",
        "D",
        "Nadawca UKF",
        permit,
        "Pozwolenie",
        "2020-01-01",
        "2030-12-31",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    row.extend(direction_values("1.0"));
    row
}

fn ukf_csv(rows: &[Vec<String>]) -> String {
    csv(&ukf_headers(), rows)
}

fn dab_headers() -> Vec<String> {
    let mut headers: Vec<String> = DAB_BASE_HEADERS
        .iter()
        .map(|header| (*header).to_string())
        .collect();
    headers.extend((1..=12).map(|index| format!("Kolumna {index}")));
    headers.extend(direction_headers());
    assert_eq!(headers.len(), 66, "DAB fixture must have 66 columns");
    headers
}

fn dab_row() -> Vec<String> {
    let mut row: Vec<String> = vec![
        "201.072",
        "1.536",
        "MUX Łódź",
        "Radio Łódź",
        "Łódź",
        "19.4559",
        "51.7592",
        "40",
        "10",
        "ND",
        "150",
        "H",
        "T-DAB",
        "Nadawca DAB",
        "POZ/DAB/1",
        "Pozwolenie",
        "2020-01-01",
        "2030-12-31",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    row.extend((0..12).map(|_| String::new()));
    row.extend(direction_values("0"));
    row
}

fn dab_csv(rows: &[Vec<String>]) -> String {
    csv(&dab_headers(), rows)
}

fn lw_headers() -> Vec<String> {
    let mut headers: Vec<String> = LW_BASE_HEADERS
        .iter()
        .map(|header| (*header).to_string())
        .collect();
    headers.extend(direction_headers());
    headers
}

fn lw_row() -> Vec<String> {
    let mut row: Vec<String> = vec![
        "225.0",
        "Radio Longwave",
        "Raszyn",
        "21.0122",
        "52.2297",
        "1000",
        "",
        "D",
        "AM",
        "Nadawca LW",
        "DEC/LW/1",
        "Pozwolenie",
        "2020-01-01",
        "2030-12-31",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    row.extend(direction_values("2.0"));
    row
}

fn lw_csv(rows: &[Vec<String>]) -> String {
    csv(&lw_headers(), rows)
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

fn archive(entries: &[(&str, &[u8])]) -> Bytes {
    zip_bytes(entries)
}

fn parse_archive(bytes: Bytes, ctx: &ParseContext) -> Result<ParseResult, IngestError> {
    let archive = RawArchive::from_bytes(&ctx.snapshot, bytes, u64::MAX).expect("build archive");
    broadcast::parse(&archive, ctx)
}

fn stations(result: &ParseResult) -> &[ParsedStation] {
    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    stations
}

fn approx(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn parses_ukf_directional_row() {
    let bytes = ukf_csv(&[ukf_row_named("Radio Łódź", "POZ/1/2020")]);
    let result = parse_archive(
        archive(&[("ukf_2026.csv", bytes.as_bytes())]),
        &context("723-ukf.zip"),
    )
    .expect("parse UKF archive");

    assert_eq!(result.rows_read, 1);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    let station = &stations[0].station;

    assert_eq!(station.source_type, SourceType::BroadcastRadio);
    assert_eq!(station.station_kind, StationKind::Broadcast);
    assert_eq!(station.network_type.as_deref(), Some("UKF"));
    assert_eq!(station.station_name.as_deref(), Some("Radio Łódź"));
    assert_eq!(station.location_name.as_deref(), Some("Łódź"));
    assert_eq!(station.location_precision, LocationPrecision::Exact);
    assert_eq!(station.data_quality, DataQuality::High);
    assert_eq!(station.permit_number.as_deref(), Some("POZ/1/2020"));
    assert_eq!(station.source_record_id.as_deref(), Some("POZ/1/2020"));
    assert_eq!(station.permit_status.as_deref(), Some("Pozwolenie"));
    assert_eq!(station.operator_name.as_deref(), Some("Nadawca UKF"));
    assert_eq!(station.status, StationStatus::Active);
    assert_eq!(station.valid_from, Some(date(2020, 1, 1)));
    assert_eq!(station.valid_to, Some(date(2030, 12, 31)));

    let location = station.location.expect("station location");
    approx(location.lat(), 51.753_472_222_222_22);
    approx(location.lon(), 19.458_333_333_333_334);

    assert_eq!(station.channels.len(), 36);
    for (index, channel) in station.channels.iter().enumerate() {
        assert_eq!(channel.azimuth_deg, Some((index * 10) as f64));
        assert_eq!(channel.freq_tx_hz, 99_500_000);
        assert_eq!(channel.erp_dbw, Some(20.0));
        assert_eq!(channel.erp_watts, Some(100.0));
        assert_eq!(channel.polarization, Some(Polarization::Vertical));
        assert_eq!(channel.channel_role, ChannelRole::Tx);
        assert_eq!(channel.status, StationStatus::Active);
        assert_eq!(channel.valid_from, Some(date(2020, 1, 1)));
        assert_eq!(channel.valid_to, Some(date(2030, 12, 31)));
    }

    let raw = &stations[0].sources[0].raw;
    assert_eq!(raw["nazwa stacji"], json!("Radio Łódź"));
    assert_eq!(raw["0°"], json!("1.0"));
    assert_eq!(raw["350°"], json!("1.0"));
}

#[test]
fn parses_dab_omnidirectional_row() {
    let bytes = dab_csv(&[dab_row()]);
    let result = parse_archive(
        archive(&[("multipleksy_dab.csv", bytes.as_bytes())]),
        &context("723-dab.zip"),
    )
    .expect("parse DAB archive");

    assert_eq!(result.rows_read, 1);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    let station = &stations[0].station;

    assert_eq!(station.source_type, SourceType::BroadcastRadio);
    assert_eq!(station.station_kind, StationKind::Broadcast);
    assert_eq!(station.network_type.as_deref(), Some("DAB"));
    assert_eq!(station.station_name.as_deref(), Some("MUX Łódź"));
    assert_eq!(station.location_name.as_deref(), Some("Łódź"));
    assert_eq!(station.location_precision, LocationPrecision::Exact);
    assert_eq!(station.data_quality, DataQuality::High);

    assert_eq!(station.channels.len(), 1);
    let channel = &station.channels[0];
    assert_eq!(channel.freq_tx_hz, 201_072_000);
    assert_eq!(channel.bandwidth_hz, Some(1_536_000));
    assert_eq!(channel.modulation, Modulation::Ofdm);
    assert_eq!(channel.modulation_source, ModulationSource::Source);
    assert_eq!(channel.azimuth_deg, None);
    assert_eq!(channel.erp_dbw, Some(40.0));
    assert_eq!(channel.erp_watts, Some(10_000.0));
    assert_eq!(channel.polarization, Some(Polarization::Horizontal));
    assert_eq!(channel.channel_role, ChannelRole::Tx);
}

#[test]
fn nd_characteristic_wins_over_nonzero_dab_pattern() {
    let mut row = dab_row();
    for value in row.iter_mut().skip(30) {
        *value = "1.0".to_string();
    }
    let bytes = dab_csv(&[row]);
    let result = parse_archive(
        archive(&[("multipleksy_dab.csv", bytes.as_bytes())]),
        &context("723-dab.zip"),
    )
    .expect("parse DAB archive");

    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    assert_eq!(stations[0].station.channels.len(), 1);
    assert_eq!(stations[0].station.channels[0].azimuth_deg, None);
}

#[test]
fn parses_longwave_directional_row() {
    let bytes = lw_csv(&[lw_row()]);
    let result = parse_archive(
        archive(&[("fale_dlugie_lw.csv", bytes.as_bytes())]),
        &context("723-lw.zip"),
    )
    .expect("parse longwave archive");

    assert_eq!(result.rows_read, 1);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    let station = &stations[0].station;

    assert_eq!(station.source_type, SourceType::BroadcastRadio);
    assert_eq!(station.station_kind, StationKind::Broadcast);
    assert_eq!(station.network_type.as_deref(), Some("LW"));
    assert_eq!(station.station_name.as_deref(), Some("Radio Longwave"));
    assert_eq!(station.location_name.as_deref(), Some("Raszyn"));
    assert_eq!(station.location_precision, LocationPrecision::Exact);

    assert_eq!(station.channels.len(), 36);
    for (index, channel) in station.channels.iter().enumerate() {
        assert_eq!(channel.azimuth_deg, Some((index * 10) as f64));
        assert_eq!(channel.freq_tx_hz, 225_000);
        assert_eq!(channel.erp_watts, Some(1_000_000.0));
        approx(channel.erp_dbw.expect("erp dbw"), 60.0);
        assert_eq!(channel.modulation, Modulation::Am);
        assert_eq!(channel.modulation_source, ModulationSource::Source);
        assert_eq!(channel.channel_role, ChannelRole::Tx);
    }
}

#[test]
fn generic_longwave_filename_defaults_to_lw() {
    let bytes = lw_csv(&[lw_row()]);
    let result = parse_archive(
        archive(&[("723-2026.csv", bytes.as_bytes())]),
        &context("723-2026.zip"),
    )
    .expect("parse generically named longwave archive");

    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    assert_eq!(stations[0].station.network_type.as_deref(), Some("LW"));
    assert_eq!(stations[0].station.channels.len(), 36);
}

#[test]
fn decodes_utf8_bom_and_cp1250() {
    let ukf_csv = ukf_csv(&[ukf_row_named("Radio Łódź", "POZ/1/2020")]);
    let mut ukf_bytes = vec![0xEF, 0xBB, 0xBF];
    ukf_bytes.extend_from_slice(ukf_csv.as_bytes());

    let ukf = parse_archive(
        archive(&[("ukf_bom.csv", &ukf_bytes)]),
        &context("723-ukf.zip"),
    )
    .expect("parse UTF-8 BOM UKF archive");
    assert_eq!(
        stations(&ukf)[0].station.location_name.as_deref(),
        Some("Łódź")
    );

    let dab_csv = dab_csv(&[dab_row()]);
    let (dab_bytes, _, had_errors) = encoding_rs::WINDOWS_1250.encode(&dab_csv);
    assert!(!had_errors, "fixture must encode as Windows-1250");

    let dab = parse_archive(
        archive(&[("dab_cp1250.csv", &dab_bytes)]),
        &context("723-dab.zip"),
    )
    .expect("parse CP1250 DAB archive");
    assert_eq!(
        stations(&dab)[0].station.location_name.as_deref(),
        Some("Łódź")
    );
    assert_eq!(
        stations(&dab)[0].station.station_name.as_deref(),
        Some("MUX Łódź")
    );
}

#[test]
fn maps_itu_emission_designator_and_mediumwave_filename() {
    let mut row = ukf_row_named("Radio MW", "POZ/MW");
    row[0] = "999.0".to_string();
    row[7] = "20K0F3E".to_string();
    let bytes = ukf_csv(&[row]);

    let result = parse_archive(
        archive(&[("fale_srednie_mw.csv", bytes.as_bytes())]),
        &context("723-mw.zip"),
    )
    .expect("parse mediumwave archive");

    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    let station = &stations[0].station;
    assert_eq!(station.network_type.as_deref(), Some("MW"));

    let channel = &station.channels[0];
    assert_eq!(channel.freq_tx_hz, 999_000_000);
    assert_eq!(channel.modulation, Modulation::Fm);
    assert_eq!(channel.modulation_source, ModulationSource::Itu);
    assert_eq!(channel.emission_code.as_deref(), Some("20K0F3E"));
}

#[test]
fn rejects_unknown_header_set() {
    let bytes = csv(
        &["A".to_string(), "B".to_string(), "C".to_string()],
        &[vec!["1".to_string(), "2".to_string(), "3".to_string()]],
    );

    let error = parse_archive(
        archive(&[("unknown.csv", bytes.as_bytes())]),
        &context("723-unknown.zip"),
    )
    .unwrap_err();

    assert!(
        matches!(&error, IngestError::Parse(message) if message.contains("unknown.csv")),
        "unexpected error: {error:?}"
    );
}

#[test]
fn rejects_missing_direction_headers() {
    let mut headers = ukf_headers();
    headers.pop();
    let mut row = ukf_row_named("Radio Łódź", "POZ/1/2020");
    row.pop();
    let bytes = csv(&headers, &[row]);

    let error = parse_archive(
        archive(&[("ukf_missing_direction.csv", bytes.as_bytes())]),
        &context("723-ukf.zip"),
    )
    .unwrap_err();

    assert!(
        matches!(
            &error,
            IngestError::Parse(message)
                if message.contains("ukf_missing_direction.csv") && message.contains("direction")
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn rejects_archive_without_csv() {
    let error = parse_archive(
        archive(&[("readme.txt", b"nothing to parse")]),
        &context("723-empty.zip"),
    )
    .unwrap_err();

    assert!(
        matches!(&error, IngestError::Parse(message) if message.contains("723-empty.zip")),
        "unexpected error: {error:?}"
    );
}

#[test]
fn invalid_coordinates_keep_row_with_medium_quality() {
    let mut row = ukf_row_named("Radio Łódź", "POZ/1/2020");
    row[3] = "not-a-longitude".to_string();
    row[4] = "not-a-latitude".to_string();
    let bytes = ukf_csv(&[row]);

    let result = parse_archive(
        archive(&[("ukf_bad_coords.csv", bytes.as_bytes())]),
        &context("723-ukf.zip"),
    )
    .expect("coordinate problems are non-fatal");

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    let station = &stations[0].station;
    assert_eq!(station.location, None);
    assert_eq!(station.location_precision, LocationPrecision::Unknown);
    assert_eq!(station.data_quality, DataQuality::Medium);
    assert_eq!(station.channels.len(), 36);
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
    assert_eq!(result.issues[0].file, "ukf_bad_coords.csv");
    assert_eq!(result.issues[0].row, 1);
    assert!(
        result.issues[0].message.contains("coordinates"),
        "unexpected issue: {:?}",
        result.issues[0]
    );
}

#[test]
fn missing_coordinates_keep_row() {
    let mut row = ukf_row_named("Radio Łódź", "POZ/1/2020");
    row[3] = String::new();
    row[4] = String::new();
    let bytes = ukf_csv(&[row]);

    let result = parse_archive(
        archive(&[("ukf_missing_coords.csv", bytes.as_bytes())]),
        &context("723-ukf.zip"),
    )
    .expect("missing coordinates are non-fatal");

    assert_eq!(result.rows_skipped, 0);
    let station = &stations(&result)[0].station;
    assert_eq!(station.location, None);
    assert_eq!(station.location_precision, LocationPrecision::Unknown);
    assert_eq!(station.data_quality, DataQuality::Medium);
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
    assert!(
        result.issues[0].message.contains("missing coordinates"),
        "unexpected issue: {:?}",
        result.issues[0]
    );
}

#[test]
fn coordinate_warning_does_not_block_expiration() {
    let mut row = ukf_row_named("Radio Old", "POZ/OLD");
    row[3] = String::new();
    row[4] = String::new();
    row[15] = "2020-01-01".to_string();
    let bytes = ukf_csv(&[row]);

    let result = parse_archive(
        archive(&[("ukf_expired.csv", bytes.as_bytes())]),
        &context("723-ukf.zip"),
    )
    .expect("a coordinate warning must not fail a strict run");

    let station = &stations(&result)[0].station;
    assert_eq!(station.status, StationStatus::Expired);
    assert_eq!(station.valid_to, Some(date(2020, 1, 1)));
    assert_eq!(station.channels.len(), 36);
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
}

#[test]
fn limit_counts_rows_across_files() {
    let first = ukf_csv(&[
        ukf_row_named("Radio A", "POZ/A"),
        ukf_row_named("Radio B", "POZ/B"),
    ]);
    let second = ukf_csv(&[ukf_row_named("Radio C", "POZ/C")]);

    let mut ctx = context("723-limit.zip");
    ctx.limit = Some(2);

    let result = parse_archive(
        archive(&[
            ("a_ukf.csv", first.as_bytes()),
            ("b_ukf.csv", second.as_bytes()),
        ]),
        &ctx,
    )
    .expect("parse limited archive");

    assert_eq!(result.rows_read, 2);
    assert_eq!(stations(&result).len(), 2);
}

#[test]
fn malformed_row_values_respect_skip_invalid() {
    let mut row = ukf_row_named("Radio Łódź", "POZ/1/2020");
    row[0] = "not-a-frequency".to_string();
    let bytes = ukf_csv(&[row]);

    let error = parse_archive(
        archive(&[("ukf_bad_frequency.csv", bytes.as_bytes())]),
        &context("723-ukf.zip"),
    )
    .unwrap_err();
    assert!(
        matches!(&error, IngestError::Parse(message) if message.contains("ukf_bad_frequency.csv")),
        "unexpected error: {error:?}"
    );

    let mut ctx = context("723-ukf.zip");
    ctx.skip_invalid = true;
    let result = parse_archive(
        archive(&[("ukf_bad_frequency.csv", bytes.as_bytes())]),
        &ctx,
    )
    .expect("skip invalid row");
    assert_eq!(result.rows_read, 1);
    assert!(stations(&result).is_empty());
    assert_eq!(result.issues.len(), 1);
}

#[test]
fn blank_longwave_separator_rows_do_not_fail_the_snapshot() {
    let blank = vec![String::new(); ukf_headers().len()];
    let bytes = ukf_csv(&[
        blank.clone(),
        ukf_row_named("Radio Łódź", "POZ/BLANK/1"),
        blank,
    ]);
    let result = parse_archive(
        archive(&[("pozwolenia_faledlugie_2026.csv", bytes.as_bytes())]),
        &context("723-radio.zip"),
    )
    .expect("blank rows are skipped");

    assert_eq!(result.rows_read, 1);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    assert_eq!(stations(&result).len(), 1);
}

#[test]
fn east_latitude_is_read_as_north() {
    let mut row = ukf_row_named("Radio Łódź", "POZ/EAST/1");
    row[3] = "14E56'04\"".to_string();
    row[4] = "53E01'11\"".to_string();
    let bytes = ukf_csv(&[row]);
    let result = parse_archive(
        archive(&[("pozwolenie_ukf_r_2026.csv", bytes.as_bytes())]),
        &context("723-radio.zip"),
    )
    .expect("east latitude is normalized");

    assert_eq!(result.rows_read, 1);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let station = &stations(&result)[0].station;
    let location = station.location.expect("station location");
    approx(location.lat(), 53.0 + 1.0 / 60.0 + 11.0 / 3600.0);
    approx(location.lon(), 14.0 + 56.0 / 60.0 + 4.0 / 3600.0);
    assert_eq!(station.location_precision, LocationPrecision::Exact);
}
