//! RRL snapshot parser tests.
//!
//! The fixtures are generated in memory so the tests stay hermetic: a ZIP with
//! two small XLSX workbooks that use the real 24 RRL column headers.

use std::io::{Cursor, Write};

use bytes::Bytes;
use chrono::{Datelike, NaiveDate, TimeZone, Utc};
use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, Polarization, SourceType, StationKind,
    StationStatus,
};
use core_models::keys::business_key;
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
use serde_json::json;
use uke_ingestor::archive::RawArchive;
use uke_ingestor::dane::Snapshot;
use uke_ingestor::drafts::{ParseContext, ParsedData};
use uke_ingestor::sources::rrl;
use uke_ingestor::{IngestError, Source};

const HEADERS: [&str; 24] = [
    "Nr referencyjny",
    "Ważna do",
    "Nazwa stacji",
    "Rodz stacji",
    "Rodz sieci",
    "Dł geo",
    "Szer geo",
    "R obsł",
    "Lokalizacja stacji",
    "ERP",
    "Azymut",
    "Elewacja",
    "Polar",
    "Zysk ant",
    "H anteny",
    "H terenu",
    "Ch-ka poz",
    "Ch-ka pion",
    "Częstotliwości nadawcze",
    "Częstotliwości odbiorcze",
    "Szer kanałów nad",
    "Szer kanałów odb",
    "Operator",
    "Adres operatora",
];

const ROW_1: [&str; 24] = [
    "RRL/A/A/0001/2017",
    "2027-01-10",
    "Starachowice 1",
    "FB",
    "A",
    "21E03'40\"",
    "51N02'21\"",
    "5",
    "Starachowice, 1 Maja 12",
    "6",
    "",
    "",
    "V",
    "2",
    "3",
    "260",
    "1",
    "2",
    "448.68750, 448.70000",
    "448.68750, 448.70000",
    "12.50, 12.50",
    "12.50, 12.50",
    "SECURITAS POLSKA Sp. z o.o.",
    "ul. Testowa 1, 00-001 Warszawa",
];

const ROW_2: [&str; 24] = [
    "RRL/A/A/0001/2017",
    "2027-01-10",
    "ML",
    "ML",
    "A",
    "21E03'40\"",
    "51N02'21\"",
    "5",
    "Starachowice, 1 Maja 12",
    "6",
    "",
    "",
    "V",
    "2",
    "3",
    "260",
    "1",
    "2",
    "168.58750, 168.67500",
    "168.58750, 168.67500",
    "12.50, 12.50",
    "12.50, 12.50",
    "SECURITAS POLSKA Sp. z o.o.",
    "ul. Testowa 1, 00-001 Warszawa",
];

const ROW_3: [&str; 24] = [
    "RRL/A/A/0002/2017",
    "2020-01-01",
    "Bez wspolrzednych",
    "MO",
    "A",
    "",
    "",
    "",
    "Testowo",
    "3",
    "",
    "",
    "H",
    "0",
    "10",
    "100",
    "1",
    "2",
    "151.00000",
    "151.00000",
    "12.50",
    "12.50",
    "Test Operator",
    "ul. Inna 2, 00-002 Testowo",
];

fn snapshot_date() -> NaiveDate {
    date(2026, 9, 30)
}

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
}

fn snapshot() -> Snapshot {
    Snapshot {
        source: Source::Rrl,
        dataset_id: "1070".to_string(),
        snapshot_date: snapshot_date(),
        resource_url: "https://api.dane.gov.pl/resources/300/file".to_string(),
        filename: "1070-300.zip".to_string(),
        format: "zip".to_string(),
        title: "Wykaz pozwolen radiowych".to_string(),
        license: "CC BY 4.0".to_string(),
    }
}

fn context() -> ParseContext {
    ParseContext::new(
        snapshot(),
        Utc.with_ymd_and_hms(2026, 10, 1, 12, 0, 0)
            .single()
            .expect("valid test timestamp"),
    )
}

enum FixtureCell {
    Text(String),
    Number(f64),
    Date(NaiveDate),
}

fn build_xlsx(headers: &[&str], rows: &[Vec<&str>]) -> Vec<u8> {
    let rows: Vec<Vec<FixtureCell>> = rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|value| FixtureCell::Text((*value).to_string()))
                .collect()
        })
        .collect();
    build_typed_xlsx(headers, &rows)
}

fn build_typed_xlsx(headers: &[&str], rows: &[Vec<FixtureCell>]) -> Vec<u8> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    let date_format = Format::new().set_num_format("yyyy-mm-dd");

    for (column, header) in headers.iter().enumerate() {
        sheet
            .write_string(0, column as u16, *header)
            .expect("write header");
    }

    for (row_index, row) in rows.iter().enumerate() {
        for (column, value) in row.iter().enumerate() {
            let row_index = (row_index + 1) as u32;
            let column = column as u16;
            match value {
                FixtureCell::Text(value) if value.is_empty() => {}
                FixtureCell::Text(value) => {
                    sheet
                        .write_string(row_index, column, value)
                        .expect("write text value");
                }
                FixtureCell::Number(value) => {
                    sheet
                        .write_number(row_index, column, *value)
                        .expect("write numeric value");
                }
                FixtureCell::Date(value) => {
                    let excel_date = ExcelDateTime::from_ymd(
                        value.year() as u16,
                        value.month() as u8,
                        value.day() as u8,
                    )
                    .expect("valid Excel date");
                    sheet
                        .write_datetime_with_format(row_index, column, excel_date, &date_format)
                        .expect("write date value");
                }
            }
        }
    }

    workbook.save_to_buffer().expect("serialize workbook")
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

fn parse_archive(
    bytes: Bytes,
    ctx: &ParseContext,
) -> Result<uke_ingestor::drafts::ParseResult, IngestError> {
    let archive = RawArchive::from_bytes(&snapshot(), bytes, u64::MAX).expect("build archive");
    rrl::parse(&archive, ctx)
}

fn two_workbook_archive() -> Bytes {
    let first = build_xlsx(&HEADERS, &[ROW_1.to_vec(), ROW_2.to_vec()]);
    let second = build_xlsx(&HEADERS, &[ROW_3.to_vec()]);
    zip_bytes(&[("rrl-1.xlsx", &first), ("rrl-2.xlsx", &second)])
}

fn archive_with_row(row: Vec<&str>) -> Bytes {
    zip_bytes(&[("rrl-row.xlsx", &build_xlsx(&HEADERS, &[row]))])
}

fn approx(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn parses_rrl_zip_with_two_workbooks() {
    let result = parse_archive(two_workbook_archive(), &context()).expect("parse RRL archive");

    assert_eq!(result.rows_read, 3);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    assert_eq!(stations.len(), 3);
    assert_eq!(
        stations
            .iter()
            .map(|parsed| parsed.station.channels.len())
            .sum::<usize>(),
        5
    );

    let mut keys: Vec<String> = stations
        .iter()
        .map(|parsed| business_key(&parsed.station))
        .collect();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), 3, "stations must have distinct business keys");

    let station = &stations[0].station;
    assert_eq!(station.source_type, SourceType::Rrl);
    assert_eq!(
        station.source_record_id.as_deref(),
        Some("RRL/A/A/0001/2017")
    );
    assert_eq!(station.permit_number.as_deref(), Some("RRL/A/A/0001/2017"));
    assert_eq!(station.station_name.as_deref(), Some("Starachowice 1"));
    assert_eq!(station.station_kind, StationKind::Fb);
    assert_eq!(station.network_type.as_deref(), Some("A"));
    assert_eq!(station.location_precision, LocationPrecision::Exact);
    let location = station.location.expect("exact location");
    approx(location.lat(), 51.0 + 2.0 / 60.0 + 21.0 / 3600.0);
    approx(location.lon(), 21.0 + 3.0 / 60.0 + 40.0 / 3600.0);
    assert_eq!(station.coverage_radius_km, Some(5.0));
    assert_eq!(
        station.operator_name.as_deref(),
        Some("SECURITAS POLSKA Sp. z o.o.")
    );
    assert_eq!(station.valid_to, Some(date(2027, 1, 10)));
    assert_eq!(station.status, StationStatus::Active);
    assert_eq!(station.data_quality, DataQuality::High);
    assert_eq!(station.occurrence_count, 1);
    assert_eq!(station.first_seen_snapshot, Some(snapshot_date()));
    assert_eq!(station.last_seen_snapshot, Some(snapshot_date()));
    assert_eq!(station.source_dataset.as_deref(), Some("1070"));
    assert_eq!(station.source_file.as_deref(), Some("rrl-1.xlsx"));
    assert_eq!(station.source_license.as_deref(), Some("CC BY 4.0"));

    let channels = &station.channels;
    assert_eq!(channels.len(), 2);
    let channel = &channels[0];
    assert_eq!(channel.freq_tx_hz, 448_687_500);
    assert_eq!(channel.freq_rx_hz, Some(448_687_500));
    assert_eq!(channel.bandwidth_hz, Some(12_500));
    assert_eq!(channel.erp_dbw, Some(6.0));
    approx(channel.erp_watts.expect("watts"), 3.981_071_705_534_972);
    assert_eq!(channel.polarization, Some(Polarization::Vertical));
    assert_eq!(channel.channel_role, ChannelRole::Tx);
    assert_eq!(channel.antenna_height_agl, Some(3.0));
    assert_eq!(channel.antenna_gain_db, Some(2.0));
    assert_eq!(channel.azimuth_deg, None);
    assert_eq!(channel.elevation_deg, None);
    assert_eq!(channel.valid_to, Some(date(2027, 1, 10)));
    assert_eq!(channel.status, StationStatus::Active);
    assert_eq!(channel.last_seen_snapshot, Some(snapshot_date()));
    assert_eq!(channels[1].freq_tx_hz, 448_700_000);
    assert_eq!(channels[1].freq_rx_hz, Some(448_700_000));
    assert_eq!(channels[1].bandwidth_hz, Some(12_500));

    let source = &stations[0].sources[0];
    assert_eq!(
        source.source_record_id.as_deref(),
        Some("RRL/A/A/0001/2017")
    );
    assert_eq!(source.source_file.as_deref(), Some("rrl-1.xlsx"));
    assert_eq!(source.raw["h terenu"], "260");
    assert_eq!(source.raw["ch-ka poz"], "1");
    assert_eq!(source.raw["ch-ka pion"], "2");
    assert_eq!(
        source.raw["adres operatora"],
        "ul. Testowa 1, 00-001 Warszawa"
    );
    assert_eq!(
        source.raw["częstotliwości nadawcze"],
        "448.68750, 448.70000"
    );

    let station = &stations[1].station;
    assert_eq!(station.station_kind, StationKind::Ml);
    assert_eq!(station.station_name.as_deref(), Some("ML"));
    assert_eq!(station.channels.len(), 2);
    assert_eq!(station.channels[0].freq_tx_hz, 168_587_500);
    assert_eq!(station.channels[1].freq_tx_hz, 168_675_000);

    let station = &stations[2].station;
    assert_eq!(station.location, None);
    assert_eq!(station.location_precision, LocationPrecision::Unknown);
    assert_eq!(station.coverage_radius_km, None);
    assert_eq!(station.valid_to, Some(date(2020, 1, 1)));
    assert_eq!(station.status, StationStatus::Expired);
    assert_eq!(station.channels.len(), 1);
    assert_eq!(station.channels[0].freq_tx_hz, 151_000_000);
    assert_eq!(station.channels[0].status, StationStatus::Expired);
}

#[test]
fn blank_optional_fields_are_absent() {
    let mut row = ROW_1.to_vec();
    row[1] = "";
    row[5] = "";
    row[6] = "";
    row[7] = "";
    row[8] = "";
    row[9] = "";
    row[10] = "";
    row[11] = "";
    row[12] = "";
    row[13] = "";
    row[14] = "";
    row[15] = "";
    row[16] = "";
    row[17] = "";
    row[18] = "";
    row[19] = "";
    row[20] = "";
    row[21] = "";
    row[22] = "";
    row[23] = "";
    let result =
        parse_archive(archive_with_row(row), &context()).expect("parse blank optional fields");

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    assert_eq!(stations.len(), 1);
    let station = &stations[0].station;
    assert_eq!(station.station_kind, StationKind::Fb);
    assert_eq!(station.location, None);
    assert_eq!(station.location_precision, LocationPrecision::Unknown);
    assert_eq!(station.location_name, None);
    assert_eq!(station.operator_name, None);
    assert_eq!(station.coverage_radius_km, None);
    assert_eq!(station.valid_to, None);
    assert_eq!(station.status, StationStatus::Active);
    assert!(
        station.channels.is_empty(),
        "blank lists must produce no channels"
    );

    let raw = &stations[0].sources[0].raw;
    for header in [
        "ważna do",
        "dł geo",
        "szer geo",
        "r obsł",
        "erp",
        "polar",
        "częstotliwości nadawcze",
        "częstotliwości odbiorcze",
        "operator",
    ] {
        assert!(
            raw.get(header).is_none(),
            "blank {header:?} must be absent from raw JSON"
        );
    }
}

#[test]
fn missing_station_kind_is_rejected_or_collected() {
    let mut row = ROW_1.to_vec();
    row[3] = "";
    let bytes = archive_with_row(row);

    let error = parse_archive(bytes.clone(), &context()).expect_err("blank kind must fail");
    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };
    assert!(
        message.contains("missing rodz stacji"),
        "message: {message}"
    );

    let ctx = ParseContext {
        skip_invalid: true,
        ..context()
    };
    let result = parse_archive(bytes, &ctx).expect("skip invalid row");
    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 1);
    assert_eq!(result.issues.len(), 1);
    assert_eq!(
        result.issues[0].severity,
        uke_ingestor::drafts::IssueSeverity::Skipped
    );
    assert!(
        result.issues[0].message.contains("missing rodz stacji"),
        "issue: {:?}",
        result.issues[0]
    );
    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    assert!(stations.is_empty());
}

#[test]
fn rrl_missing_coordinates_are_unknown() {
    let bytes = zip_bytes(&[("rrl-missing.xlsx", &build_xlsx(&HEADERS, &[ROW_3.to_vec()]))]);
    let result = parse_archive(bytes, &context()).expect("parse RRL archive");

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    assert_eq!(stations.len(), 1);
    assert_eq!(stations[0].station.location, None);
    assert_eq!(
        stations[0].station.location_precision,
        LocationPrecision::Unknown
    );
}

#[test]
fn rejects_unknown_rrl_header() {
    let headers: Vec<&str> = HEADERS
        .iter()
        .copied()
        .filter(|header| *header != "Częstotliwości nadawcze")
        .collect();
    let bytes = zip_bytes(&[("rrl-bad.xlsx", &build_xlsx(&headers, &[]))]);

    let error = parse_archive(bytes, &context()).expect_err("missing header must fail");

    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };
    assert!(message.contains("rrl-bad.xlsx"), "message: {message}");
    assert!(
        message.to_lowercase().contains("częstotliwości nadawcze"),
        "message: {message}"
    );
}

#[test]
fn limit_zero_still_rejects_a_malformed_header() {
    let headers: Vec<&str> = HEADERS
        .iter()
        .copied()
        .filter(|header| *header != "Częstotliwości nadawcze")
        .collect();
    let bytes = zip_bytes(&[("rrl-bad-limit.xlsx", &build_xlsx(&headers, &[]))]);
    let ctx = ParseContext {
        limit: Some(0),
        ..context()
    };

    let error = parse_archive(bytes, &ctx)
        .expect_err("a zero limit must not hide a malformed archive header");
    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };
    assert!(message.contains("rrl-bad-limit.xlsx"), "message: {message}");
    assert!(
        message.to_lowercase().contains("częstotliwości nadawcze"),
        "message: {message}"
    );
}

#[test]
fn limit_stops_after_source_rows() {
    let ctx = ParseContext {
        limit: Some(1),
        ..context()
    };
    let result = parse_archive(two_workbook_archive(), &ctx).expect("parse limited archive");

    assert_eq!(result.rows_read, 1);
    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    assert_eq!(stations.len(), 1);
}

#[test]
fn limit_zero_reads_nothing() {
    let ctx = ParseContext {
        limit: Some(0),
        ..context()
    };
    let result = parse_archive(two_workbook_archive(), &ctx).expect("parse zero-limited archive");

    assert_eq!(result.rows_read, 0);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    assert!(stations.is_empty());
}

#[test]
fn skip_invalid_collects_issues() {
    let mut row = ROW_1.to_vec();
    row[3] = "ZZ";
    let bytes = zip_bytes(&[("rrl-invalid.xlsx", &build_xlsx(&HEADERS, &[row]))]);

    let error = parse_archive(bytes.clone(), &context()).expect_err("invalid kind must fail");
    assert!(matches!(error, IngestError::Parse(_)));

    let ctx = ParseContext {
        skip_invalid: true,
        ..context()
    };
    let result = parse_archive(bytes, &ctx).expect("skip invalid row");
    assert_eq!(result.rows_read, 1);
    assert_eq!(result.issues.len(), 1);
    assert!(
        result.issues[0].message.contains("rodz stacji"),
        "issue: {:?}",
        result.issues[0]
    );

    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    assert!(stations.is_empty());
}

#[test]
fn invalid_date_and_number_are_rejected_or_collected() {
    for (column, value, needle, field) in [
        (1usize, "not-a-date", "invalid date", "ważna do"),
        (9usize, "not-a-number", "invalid number", "erp"),
    ] {
        let mut row = ROW_1.to_vec();
        row[column] = value;
        let bytes = archive_with_row(row);

        let error =
            parse_archive(bytes.clone(), &context()).expect_err("invalid value must fail strictly");
        let IngestError::Parse(message) = error else {
            panic!("expected parse error, got {error:?}");
        };
        assert!(
            message.contains(needle),
            "column {column}: unexpected message: {message}"
        );
        assert!(
            message.contains(field),
            "column {column}: message must name the field {field:?}: {message}"
        );

        let ctx = ParseContext {
            skip_invalid: true,
            ..context()
        };
        let result = parse_archive(bytes, &ctx).expect("skip invalid row");
        assert_eq!(result.rows_read, 1);
        assert_eq!(result.issues.len(), 1);
        assert!(
            result.issues[0].message.contains(needle),
            "column {column}: issue: {:?}",
            result.issues[0]
        );
        assert!(
            result.issues[0].message.contains(field),
            "column {column}: issue must name the field {field:?}: {:?}",
            result.issues[0]
        );
        let ParsedData::Stations(stations) = &result.data else {
            panic!("expected stations, got {:?}", result.data);
        };
        assert!(stations.is_empty());
    }
}

#[test]
fn raw_json_distinguishes_numeric_cells_from_numeric_text() {
    let mut row: Vec<FixtureCell> = ROW_1
        .iter()
        .map(|value| FixtureCell::Text((*value).to_string()))
        .collect();
    row[15] = FixtureCell::Number(260.0);
    row[16] = FixtureCell::Text("1".to_string());
    let bytes = zip_bytes(&[("rrl-cell-types.xlsx", &build_typed_xlsx(&HEADERS, &[row]))]);

    let result = parse_archive(bytes, &context()).expect("parse mixed cell types");
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    let raw = &stations[0].sources[0].raw;
    assert_eq!(
        raw["h terenu"],
        json!(260.0),
        "a real numeric cell must become a JSON number"
    );
    assert_eq!(
        raw["ch-ka poz"],
        json!("1"),
        "a numeric-looking text cell must stay a JSON string"
    );
}

#[test]
fn unparseable_longitude_degrades_to_unknown() {
    let mut row = ROW_1.to_vec();
    row[5] = "not-a-coordinate";
    let result = parse_archive(archive_with_row(row), &context())
        .expect("an unparseable coordinate must not abort the row");

    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    assert_eq!(stations.len(), 1);
    assert_eq!(stations[0].station.location, None);
    assert_eq!(
        stations[0].station.location_precision,
        LocationPrecision::Unknown
    );
    assert_eq!(result.rows_skipped, 0);
    assert_eq!(result.issues.len(), 1);
    assert_eq!(
        result.issues[0].severity,
        uke_ingestor::drafts::IssueSeverity::Warning
    );
    assert!(
        result.issues[0].message.contains("dł geo"),
        "issue: {:?}",
        result.issues[0]
    );
}

#[test]
fn one_valid_and_one_invalid_coordinate_degrades_to_unknown() {
    let mut row = ROW_1.to_vec();
    row[6] = "not-a-coordinate";
    let result = parse_archive(archive_with_row(row), &context())
        .expect("an unparseable coordinate must not abort the row");

    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    assert_eq!(stations.len(), 1);
    assert_eq!(stations[0].station.location, None);
    assert_eq!(
        stations[0].station.location_precision,
        LocationPrecision::Unknown
    );
    assert_eq!(result.rows_skipped, 0);
    assert_eq!(result.issues.len(), 1);
    assert_eq!(
        result.issues[0].severity,
        uke_ingestor::drafts::IssueSeverity::Warning
    );
    assert!(
        result.issues[0].message.contains("szer geo"),
        "issue: {:?}",
        result.issues[0]
    );
}

#[test]
fn dash_coordinates_are_missing() {
    let mut row = ROW_1.to_vec();
    row[5] = "-";
    row[6] = "-";
    let result = parse_archive(archive_with_row(row), &context()).expect("parse dash coordinates");

    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    assert_eq!(stations.len(), 1);
    assert_eq!(stations[0].station.location, None);
    assert_eq!(
        stations[0].station.location_precision,
        LocationPrecision::Unknown
    );
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
}

#[test]
fn dash_frequency_and_bandwidth_lists_are_absent() {
    let mut row = ROW_1.to_vec();
    row[18] = "-";
    row[19] = "-";
    row[20] = "-";
    row[21] = "-";
    let result =
        parse_archive(archive_with_row(row), &context()).expect("parse dash frequency row");

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    assert_eq!(stations.len(), 1);
    assert!(
        stations[0].station.channels.is_empty(),
        "dash frequency lists must produce no channels"
    );
}

#[test]
fn dash_tokens_inside_frequency_lists_are_ignored() {
    let mut row = ROW_1.to_vec();
    row[18] = "-, 448.70000";
    row[19] = "448.70000";
    row[20] = "-, 12.50";
    row[21] = "12.50";
    let result = parse_archive(archive_with_row(row), &context())
        .expect("parse a mixed dash frequency list");

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    assert_eq!(stations.len(), 1);
    let channels = &stations[0].station.channels;
    assert_eq!(channels.len(), 1);
    assert_eq!(channels[0].freq_tx_hz, 448_700_000);
    assert_eq!(channels[0].freq_rx_hz, Some(448_700_000));
    assert_eq!(channels[0].bandwidth_hz, Some(12_500));
}

#[test]
fn trailing_dash_tokens_are_ignored() {
    let mut row = ROW_1.to_vec();
    row[18] = "145.5, -";
    row[19] = "- , 145.5";
    row[20] = "12.5, -";
    row[21] = "- , 12.5";
    let result = parse_archive(archive_with_row(row), &context())
        .expect("parse trailing dash frequency lists");

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    let channels = &stations[0].station.channels;
    assert_eq!(channels.len(), 1);
    assert_eq!(channels[0].freq_tx_hz, 145_500_000);
    assert_eq!(channels[0].freq_rx_hz, Some(145_500_000));
    assert_eq!(channels[0].bandwidth_hz, Some(12_500));
}

#[test]
fn comma_decimal_frequency_lists_are_preserved() {
    let mut row = ROW_1.to_vec();
    row[18] = "145,500, 145,600";
    row[19] = "145,500, 145,600";
    row[20] = "12.50, 12.50";
    row[21] = "12.50, 12.50";
    let result = parse_archive(archive_with_row(row), &context())
        .expect("parse comma-decimal frequency lists");

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    let freqs: Vec<i64> = stations[0]
        .station
        .channels
        .iter()
        .map(|channel| channel.freq_tx_hz)
        .collect();
    assert_eq!(freqs, vec![145_500_000, 145_600_000]);
}

#[test]
fn comma_decimal_bandwidth_lists_are_preserved() {
    let mut row = ROW_1.to_vec();
    row[18] = "145.500, 145.600";
    row[19] = "145.500, 145.600";
    row[20] = "12,50, 12,50";
    row[21] = "12,50, 12,50";
    let result = parse_archive(archive_with_row(row), &context())
        .expect("parse comma-decimal bandwidth lists");

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    let bandwidths: Vec<Option<i32>> = stations[0]
        .station
        .channels
        .iter()
        .map(|channel| channel.bandwidth_hz)
        .collect();
    assert_eq!(bandwidths, vec![Some(12_500), Some(12_500)]);
}

#[test]
fn published_unknown_polarizations_degrade_to_absent() {
    for value in ["U", "u", "SR", "sr", "CR", "cr"] {
        let mut row = ROW_1.to_vec();
        row[12] = value;
        let result = parse_archive(archive_with_row(row), &context())
            .expect("a published unknown polarization must parse");

        assert!(
            result.issues.is_empty(),
            "unexpected issues for {value:?}: {:?}",
            result.issues
        );
        let ParsedData::Stations(stations) = &result.data else {
            panic!("expected stations, got {:?}", result.data);
        };
        assert_eq!(stations.len(), 1);
        assert_eq!(stations[0].station.channels.len(), 2);
        assert!(
            stations[0]
                .station
                .channels
                .iter()
                .all(|channel| channel.polarization.is_none()),
            "{value:?} must be stored as absent"
        );
        assert_eq!(
            stations[0].sources[0].raw["polar"],
            json!(value),
            "the raw polarization cell must be preserved"
        );
    }
}

#[test]
fn arbitrary_unknown_polarization_is_an_error() {
    let mut row = ROW_1.to_vec();
    row[12] = "ZZ";
    let error = parse_archive(archive_with_row(row.clone()), &context())
        .expect_err("an arbitrary unknown polarization must fail in strict mode");
    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };
    assert!(message.contains("invalid polar"), "message: {message}");

    let ctx = ParseContext {
        skip_invalid: true,
        ..context()
    };
    let result = parse_archive(archive_with_row(row), &ctx).expect("skip invalid row");
    assert_eq!(result.issues.len(), 1);
    assert!(
        result.issues[0].message.contains("invalid polar"),
        "issue: {:?}",
        result.issues[0]
    );
    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    assert!(stations.is_empty());
}

#[test]
fn rx_only_frequencies_use_rx_role() {
    let mut row = ROW_1.to_vec();
    row[18] = "";
    let result = parse_archive(archive_with_row(row), &context()).expect("parse RX-only row");

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    let channels = &stations[0].station.channels;
    assert_eq!(channels.len(), 2);
    assert_eq!(channels[0].freq_tx_hz, 448_687_500);
    assert_eq!(channels[0].freq_rx_hz, None);
    assert_eq!(channels[0].channel_role, ChannelRole::Rx);
    assert_eq!(channels[0].bandwidth_hz, Some(12_500));
    assert_eq!(channels[1].freq_tx_hz, 448_700_000);
    assert_eq!(channels[1].freq_rx_hz, None);
    assert_eq!(channels[1].channel_role, ChannelRole::Rx);
}

#[test]
fn tx_longer_than_rx_leaves_second_rx_empty() {
    let mut row = ROW_1.to_vec();
    row[19] = "448.68750";
    let result = parse_archive(archive_with_row(row), &context()).expect("parse unequal lists");

    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    let channels = &stations[0].station.channels;
    assert_eq!(channels.len(), 2);
    assert_eq!(channels[0].freq_tx_hz, 448_687_500);
    assert_eq!(channels[0].freq_rx_hz, Some(448_687_500));
    assert_eq!(channels[0].channel_role, ChannelRole::Tx);
    assert_eq!(channels[1].freq_tx_hz, 448_700_000);
    assert_eq!(channels[1].freq_rx_hz, None);
    assert_eq!(channels[1].channel_role, ChannelRole::Tx);
}

#[test]
fn bandwidth_falls_back_to_rx_list() {
    let mut row = ROW_1.to_vec();
    row[20] = "12.50";
    row[21] = "12.50, 25.00";
    let result = parse_archive(archive_with_row(row), &context()).expect("parse bandwidth lists");

    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    let channels = &stations[0].station.channels;
    assert_eq!(channels.len(), 2);
    assert_eq!(channels[0].bandwidth_hz, Some(12_500));
    assert_eq!(channels[1].bandwidth_hz, Some(25_000));
}

#[test]
fn bandwidth_without_frequencies_is_an_issue() {
    let mut row = ROW_1.to_vec();
    row[18] = "";
    row[19] = "";
    let result = parse_archive(archive_with_row(row), &context())
        .expect("bandwidth-only rows stay non-fatal");

    assert_eq!(result.issues.len(), 2);
    assert_eq!(result.rows_skipped, 0);
    assert!(
        result
            .issues
            .iter()
            .all(|issue| issue.severity == uke_ingestor::drafts::IssueSeverity::Warning),
        "retained-row issues must be warnings: {:?}",
        result.issues
    );
    assert!(
        result
            .issues
            .iter()
            .all(|issue| issue.message.contains("no frequency")),
        "issues: {:?}",
        result.issues
    );
    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    assert_eq!(stations.len(), 1);
    assert!(stations[0].station.channels.is_empty());
}

#[test]
fn raw_json_preserves_numeric_and_date_cells() {
    let mut row: Vec<FixtureCell> = ROW_1
        .iter()
        .map(|value| FixtureCell::Text((*value).to_string()))
        .collect();
    row[1] = FixtureCell::Date(date(2027, 1, 10));
    row[7] = FixtureCell::Number(5.0);
    row[9] = FixtureCell::Number(6.0);
    row[10] = FixtureCell::Number(120.0);
    row[15] = FixtureCell::Number(260.0);
    row[16] = FixtureCell::Number(1.0);
    row[17] = FixtureCell::Number(2.0);
    let bytes = zip_bytes(&[("rrl-typed.xlsx", &build_typed_xlsx(&HEADERS, &[row]))]);

    let result = parse_archive(bytes, &context()).expect("parse typed cells");
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    let station = &stations[0].station;
    assert_eq!(station.valid_to, Some(date(2027, 1, 10)));
    assert_eq!(station.coverage_radius_km, Some(5.0));
    assert_eq!(station.channels[0].erp_dbw, Some(6.0));
    assert_eq!(station.channels[0].azimuth_deg, Some(120.0));

    let raw = &stations[0].sources[0].raw;
    assert_eq!(raw["ważna do"], json!("2027-01-10"));
    assert_eq!(raw["r obsł"], json!(5.0));
    assert_eq!(raw["erp"], json!(6.0));
    assert_eq!(raw["azymut"], json!(120.0));
    assert_eq!(raw["h terenu"], json!(260.0));
    assert_eq!(raw["ch-ka poz"], json!(1.0));
    assert_eq!(raw["ch-ka pion"], json!(2.0));
}

#[test]
fn extra_unknown_columns_are_parsed_and_preserved_in_raw_json() {
    // A forward-compatible workbook: the real RRL contract is 24 columns, so
    // four unknown trailing columns make the 28-column shape the deferred
    // handoff called for.
    let extras = [
        "kolumna dodatkowa a",
        "kolumna dodatkowa b",
        "kolumna dodatkowa c",
        "kolumna dodatkowa d",
    ];
    let mut headers = HEADERS.to_vec();
    headers.extend(extras);
    assert_eq!(headers.len(), 28);

    let mut row = ROW_1.to_vec();
    row.extend(extras);
    let bytes = zip_bytes(&[("rrl-extra.xlsx", &build_xlsx(&headers, &[row]))]);
    let result = parse_archive(bytes, &context()).expect("parse forward-compatible archive");

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    assert_eq!(stations.len(), 1);
    let station = &stations[0].station;
    assert_eq!(station.station_name.as_deref(), Some("Starachowice 1"));
    assert_eq!(station.station_kind, StationKind::Fb);
    assert_eq!(station.channels.len(), 2);
    assert_eq!(station.channels[0].freq_tx_hz, 448_687_500);

    let raw = &stations[0].sources[0].raw;
    for extra in extras {
        assert_eq!(
            raw[extra],
            json!(extra),
            "unknown columns stay in the sanitized raw payload"
        );
    }
}
