//! PWP snapshot parser tests.
//!
//! The fixtures are generated in memory so the tests stay hermetic: XLSX
//! workbooks use the real PWP column headers and either a ZIP or a bare file.

use std::io::{Cursor, Write};

use bytes::Bytes;
use chrono::{Datelike, NaiveDate, TimeZone, Utc};
use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, SourceType, StationKind, StationStatus,
};
use core_models::units::dbm_to_watts;
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
use serde_json::json;
use uke_ingestor::archive::{RawArchive, RawFile, sha256_hex};
use uke_ingestor::dane::Snapshot;
use uke_ingestor::drafts::{IssueSeverity, ParseContext, ParsedData};
use uke_ingestor::sources::pwp;
use uke_ingestor::{IngestError, Source};

const HEADERS: [&str; 19] = [
    "Nazwa Operatora",
    "Nr Decyzji",
    "Rodzaj decyzji",
    "Data wydania",
    "Data ważności",
    "Dł geogr stacji",
    "Szer geogr stacji",
    "H_ant [m npt]",
    "Miejscowość",
    "Ulica nr",
    "Kod GUS gminy",
    "f nad [GHz]",
    "f odb [GHz]",
    "Symbol planu",
    "Moc_nad [dBm]",
    "Promień [km]",
    "Azymut sektora [°]",
    "Elewacja anteny [°]",
    "Szer. głównej wiązki anteny [°]",
];

const WORKBOOK: &str = "Wykaz_pozwolen_PWP_2026-09-30.xlsx";
const PERMIT: &str = "DC.WSZ.5101.18037.2021.2";
const OPERATOR: &str = "Gmina Chrzanów";
const CITY: &str = "Chrzanów";
const LAT: &str = "500828";
const LON: &str = "192405";

#[derive(Clone)]
struct Row {
    operator: &'static str,
    permit: &'static str,
    permit_status: &'static str,
    valid_from: &'static str,
    valid_to: &'static str,
    lon: &'static str,
    lat: &'static str,
    antenna_height: f64,
    city: &'static str,
    street: &'static str,
    teryt: &'static str,
    freq_tx_ghz: f64,
    freq_rx_ghz: f64,
    symbol: &'static str,
    eirp_dbm: f64,
    coverage_km: f64,
    azimuth_deg: f64,
    elevation_deg: f64,
    beamwidth_deg: f64,
}

fn row(freq_ghz: f64, azimuth_deg: f64) -> Row {
    Row {
        operator: OPERATOR,
        permit: PERMIT,
        permit_status: "Pozwolenie (nowe)",
        valid_from: "13-01-2021",
        valid_to: "13-01-2031",
        lon: LON,
        lat: LAT,
        antenna_height: 8.5,
        city: CITY,
        street: "Henryka 20",
        teryt: "120303",
        freq_tx_ghz: freq_ghz,
        freq_rx_ghz: freq_ghz,
        symbol: "L6T7",
        eirp_dbm: 21.0,
        coverage_km: 5.0,
        azimuth_deg,
        elevation_deg: 90.0,
        beamwidth_deg: 90.0,
    }
}

fn brief_rows() -> Vec<Row> {
    vec![row(6246.04, 45.0), row(6253.04, 45.0), row(6260.04, 135.0)]
}

fn snapshot_date() -> NaiveDate {
    date(2026, 9, 30)
}

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
}

fn now() -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 1, 12, 0, 0)
        .single()
        .expect("valid test timestamp")
}

fn snapshot() -> Snapshot {
    Snapshot {
        source: Source::Pwp,
        dataset_id: "940".to_string(),
        snapshot_date: snapshot_date(),
        resource_url: "https://api.dane.gov.pl/resources/500/file".to_string(),
        filename: "940-500.zip".to_string(),
        format: "zip".to_string(),
        title: "Wykaz pozwolen PWP".to_string(),
        license: "CC BY 4.0".to_string(),
    }
}

fn context() -> ParseContext {
    ParseContext::new(snapshot(), now())
}

fn context_with_filename(filename: &str) -> ParseContext {
    ParseContext::new(
        Snapshot {
            filename: filename.to_string(),
            ..snapshot()
        },
        now(),
    )
}

#[derive(Clone)]
enum FixtureCell {
    Text(String),
    Number(f64),
    Date(NaiveDate),
}

fn text(value: &str) -> FixtureCell {
    FixtureCell::Text(value.to_string())
}

fn row_cells(row: &Row) -> Vec<FixtureCell> {
    vec![
        text(row.operator),
        text(row.permit),
        text(row.permit_status),
        text(row.valid_from),
        text(row.valid_to),
        text(row.lon),
        text(row.lat),
        FixtureCell::Number(row.antenna_height),
        text(row.city),
        text(row.street),
        text(row.teryt),
        FixtureCell::Number(row.freq_tx_ghz),
        FixtureCell::Number(row.freq_rx_ghz),
        text(row.symbol),
        FixtureCell::Number(row.eirp_dbm),
        FixtureCell::Number(row.coverage_km),
        FixtureCell::Number(row.azimuth_deg),
        FixtureCell::Number(row.elevation_deg),
        FixtureCell::Number(row.beamwidth_deg),
    ]
}

fn build_xlsx(headers: &[&str], rows: &[Vec<FixtureCell>]) -> Vec<u8> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name("Arkusz1").expect("name worksheet");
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

fn workbook(rows: &[Row]) -> Vec<u8> {
    let cells: Vec<Vec<FixtureCell>> = rows.iter().map(row_cells).collect();
    build_xlsx(&HEADERS, &cells)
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

fn archive(rows: &[Row]) -> Bytes {
    zip_bytes(&[(WORKBOOK, &workbook(rows))])
}

fn parse_archive(
    bytes: Bytes,
    ctx: &ParseContext,
) -> Result<uke_ingestor::drafts::ParseResult, IngestError> {
    let archive = RawArchive::from_bytes(&ctx.snapshot, bytes, u64::MAX).expect("build archive");
    pwp::parse(&archive, ctx)
}

/// Builds the archive shape the pipeline uses for a bare XLSX download: one
/// file named after the snapshot.
fn bare_xlsx_archive(bytes: Vec<u8>, ctx: &ParseContext) -> RawArchive {
    let bytes = Bytes::from(bytes);
    RawArchive {
        snapshot: ctx.snapshot.clone(),
        sha256: sha256_hex(&bytes),
        bytes: bytes.clone(),
        files: vec![RawFile {
            name: ctx.snapshot.filename.clone(),
            bytes,
        }],
    }
}

fn stations(result: &uke_ingestor::drafts::ParseResult) -> &[uke_ingestor::drafts::ParsedStation] {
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

fn replace_cell(cells: &mut [FixtureCell], header: &str, value: FixtureCell) {
    let index = HEADERS
        .iter()
        .position(|candidate| *candidate == header)
        .expect("header exists");
    cells[index] = value;
}

fn unrelated_xlsx() -> Vec<u8> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    for (column, header) in ["a", "b", "c"].iter().enumerate() {
        sheet
            .write_string(0, column as u16, *header)
            .expect("write unrelated header");
    }
    workbook.save_to_buffer().expect("serialize workbook")
}

#[test]
fn parses_grouped_pwp_rows() {
    let result = parse_archive(archive(&brief_rows()), &context()).expect("parse PWP archive");

    assert_eq!(result.rows_read, 3);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    let parsed = &stations[0];
    let station = &parsed.station;

    assert_eq!(station.source_type, SourceType::Pwp);
    assert_eq!(station.station_kind, StationKind::Fb);
    assert_eq!(station.source_record_id.as_deref(), Some(PERMIT));
    assert_eq!(station.permit_number.as_deref(), Some(PERMIT));
    assert_eq!(station.permit_status.as_deref(), Some("Pozwolenie (nowe)"));
    assert_eq!(station.operator_name.as_deref(), Some(OPERATOR));
    assert_eq!(
        station.station_name.as_deref(),
        Some("Gmina Chrzanów - Chrzanów")
    );
    assert_eq!(station.network_type.as_deref(), Some("PWP"));
    assert_eq!(station.location_name.as_deref(), Some(CITY));
    assert_eq!(station.location_precision, LocationPrecision::PackedDms);
    assert_eq!(station.teryt_code.as_deref(), Some("120303"));
    assert_eq!(station.coverage_radius_km, Some(5.0));
    assert_eq!(station.valid_from, Some(date(2021, 1, 13)));
    assert_eq!(station.valid_to, Some(date(2031, 1, 13)));
    assert_eq!(station.status, StationStatus::Active);
    assert_eq!(station.data_quality, DataQuality::Medium);
    assert_eq!(station.occurrence_count, 3, "one occurrence per source row");
    assert_eq!(station.first_seen_snapshot, Some(snapshot_date()));
    assert_eq!(station.last_seen_snapshot, Some(snapshot_date()));
    assert_eq!(station.last_confirmed_at, Some(now()));
    assert_eq!(station.source_dataset.as_deref(), Some("940"));
    assert_eq!(station.source_file.as_deref(), Some(WORKBOOK));
    assert_eq!(
        station.source_url.as_deref(),
        Some("https://api.dane.gov.pl/resources/500/file")
    );
    assert_eq!(station.source_license.as_deref(), Some("CC BY 4.0"));
    assert_eq!(station.retrieved_at, Some(now()));

    let location = station.location.expect("packed DMS location");
    approx(location.lat(), 50.0 + 8.0 / 60.0 + 28.0 / 3600.0);
    approx(location.lon(), 19.0 + 24.0 / 60.0 + 5.0 / 3600.0);

    let channels = &station.channels;
    assert_eq!(channels.len(), 3);
    let expected_frequencies = [6_246_040_000_000, 6_253_040_000_000, 6_260_040_000_000];
    let expected_azimuths = [45.0, 45.0, 135.0];
    for (channel, (frequency, azimuth)) in channels
        .iter()
        .zip(expected_frequencies.into_iter().zip(expected_azimuths))
    {
        assert_eq!(channel.freq_tx_hz, frequency);
        assert_eq!(channel.freq_rx_hz, Some(frequency));
        assert_eq!(channel.eirp_dbm, Some(21.0));
        approx(channel.erp_watts.expect("erp watts"), dbm_to_watts(21.0));
        approx(
            channel.erp_watts.expect("erp watts"),
            0.125_892_541_179_416_74,
        );
        assert_eq!(channel.antenna_height_agl, Some(8.5));
        assert_eq!(channel.azimuth_deg, Some(azimuth));
        assert_eq!(channel.elevation_deg, Some(90.0));
        assert_eq!(channel.channel_role, ChannelRole::Tx);
        assert_eq!(channel.status, StationStatus::Active);
        assert_eq!(channel.valid_from, Some(date(2021, 1, 13)));
        assert_eq!(channel.valid_to, Some(date(2031, 1, 13)));
        assert_eq!(channel.last_seen_snapshot, Some(snapshot_date()));
    }

    assert_eq!(parsed.sources.len(), 3);
    for source in &parsed.sources {
        assert_eq!(source.source_type, SourceType::Pwp);
        assert_eq!(source.source_record_id.as_deref(), Some(PERMIT));
        assert_eq!(source.source_dataset.as_deref(), Some("940"));
        assert_eq!(source.source_file.as_deref(), Some(WORKBOOK));
        assert_eq!(source.source_license.as_deref(), Some("CC BY 4.0"));
        assert_eq!(source.retrieved_at, Some(now()));
        assert_eq!(source.raw["ulica nr"], json!("Henryka 20"));
        assert_eq!(source.raw["symbol planu"], json!("L6T7"));
        assert_eq!(
            source.raw["kod gus gminy"],
            json!("120303"),
            "numeric-looking text must stay a JSON string"
        );
        assert_eq!(source.raw["szer. głównej wiązki anteny [°]"], json!(90.0));
        assert_eq!(source.raw["moc_nad [dbm]"], json!(21.0));
        assert_eq!(
            source.raw.as_object().expect("raw object").len(),
            HEADERS.len()
        );
    }
}

#[test]
fn pwp_packed_dms_precision() {
    let result = parse_archive(archive(&[row(6246.04, 45.0)]), &context()).expect("parse PWP");

    let stations = stations(&result);
    let station = &stations[0].station;
    assert_eq!(station.location_precision.to_string(), "PACKED_DMS");
    assert_eq!(station.location_precision, LocationPrecision::PackedDms);

    let location = station.location.expect("packed DMS location");
    approx(location.lat(), 50.141_111_111_111_11);
    approx(location.lon(), 19.401_388_888_888_89);
}

#[test]
fn invalid_packed_dms_keeps_row_without_location() {
    let mut invalid = row(6253.04, 45.0);
    invalid.lon = "19240X";
    let bytes = archive(&[row(6246.04, 45.0), invalid]);

    for skip_invalid in [false, true] {
        let ctx = ParseContext {
            skip_invalid,
            ..context()
        };
        let result = parse_archive(bytes.clone(), &ctx).expect("invalid DMS stays non-fatal");

        assert_eq!(result.rows_read, 2);
        assert_eq!(result.rows_skipped, 0);
        assert_eq!(result.issues.len(), 1);
        assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
        assert_eq!(result.issues[0].row, 2);
        assert!(
            result.issues[0].message.contains("dł geogr stacji"),
            "issue: {:?}",
            result.issues[0]
        );

        let stations = stations(&result);
        assert_eq!(stations.len(), 2);
        assert!(stations[0].station.location.is_some());
        assert_eq!(stations[1].station.location, None);
        assert_eq!(
            stations[1].station.location_precision,
            LocationPrecision::Unknown
        );
        assert_eq!(stations[0].station.channels.len(), 1);
        assert_eq!(stations[1].station.channels.len(), 1);
    }
}

#[test]
fn lenient_packed_dms_values_are_kept_with_a_warning() {
    for (lat, lon, expected_lat, expected_lon) in [
        (
            "5240 1",
            "192405",
            52.0 + 40.0 / 60.0 + 1.0 / 3600.0,
            19.0 + 24.0 / 60.0 + 5.0 / 3600.0,
        ),
        (
            "515881",
            "212744",
            51.0 + 59.0 / 60.0 + 21.0 / 3600.0,
            21.0 + 27.0 / 60.0 + 44.0 / 3600.0,
        ),
    ] {
        let mut cells = row_cells(&row(6246.04, 45.0));
        replace_cell(&mut cells, "Szer geogr stacji", text(lat));
        replace_cell(&mut cells, "Dł geogr stacji", text(lon));
        let bytes = zip_bytes(&[(WORKBOOK, &build_xlsx(&HEADERS, &[cells]))]);

        let result = parse_archive(bytes, &context()).expect("lenient coordinates must parse");

        assert_eq!(result.rows_skipped, 0);
        let stations = stations(&result);
        assert_eq!(stations.len(), 1, "lat={lat:?}");
        let station = &stations[0].station;
        assert_eq!(station.location_precision, LocationPrecision::PackedDms);
        let location = station.location.expect("lenient coordinate is kept");
        approx(location.lat(), expected_lat);
        approx(location.lon(), expected_lon);
        assert_eq!(result.issues.len(), 1);
        assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
        assert!(
            result.issues[0].message.contains("normalized"),
            "issue: {:?}",
            result.issues[0]
        );
    }
}

#[test]
fn missing_coordinates_import_with_unknown_precision() {
    let mut cells = row_cells(&row(6246.04, 45.0));
    replace_cell(&mut cells, "Szer geogr stacji", text(""));
    replace_cell(&mut cells, "Dł geogr stacji", text(""));
    let bytes = zip_bytes(&[(WORKBOOK, &build_xlsx(&HEADERS, &[cells]))]);

    let result = parse_archive(bytes, &context()).expect("missing coordinates are non-fatal");

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    let station = &stations[0].station;
    assert_eq!(station.location, None);
    assert_eq!(station.location_precision, LocationPrecision::Unknown);
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
    assert!(
        result.issues[0]
            .message
            .contains("missing packed coordinates"),
        "issue: {:?}",
        result.issues[0]
    );
}

#[test]
fn parses_day_first_dash_dates() {
    let mut cells = row_cells(&row(6246.04, 45.0));
    replace_cell(&mut cells, "Data wydania", text("13-01-2021"));
    replace_cell(
        &mut cells,
        "Data ważności",
        FixtureCell::Date(date(2031, 1, 13)),
    );
    let bytes = zip_bytes(&[(WORKBOOK, &build_xlsx(&HEADERS, &[cells]))]);

    let result = parse_archive(bytes, &context()).expect("parse day-first and typed dates");
    let stations = stations(&result);
    let station = &stations[0].station;
    assert_eq!(station.valid_from, Some(date(2021, 1, 13)));
    assert_eq!(station.valid_to, Some(date(2031, 1, 13)));
    assert_eq!(station.channels[0].valid_from, Some(date(2021, 1, 13)));
    assert_eq!(station.channels[0].valid_to, Some(date(2031, 1, 13)));
}

#[test]
fn rejects_missing_pwp_header() {
    let headers: Vec<&str> = HEADERS
        .iter()
        .copied()
        .filter(|header| *header != "Moc_nad [dBm]")
        .collect();
    let bytes = zip_bytes(&[(WORKBOOK, &build_xlsx(&headers, &[]))]);

    let error = parse_archive(bytes, &context()).expect_err("missing header must fail");

    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };
    assert!(message.contains(WORKBOOK), "message: {message}");
    assert!(
        message.to_lowercase().contains("moc_nad [dbm]"),
        "message: {message}"
    );
}

#[test]
fn selects_matching_workbook_from_zip() {
    let bytes = zip_bytes(&[
        ("readme.txt", b"not a workbook"),
        ("other.xlsx", &unrelated_xlsx()),
        (WORKBOOK, &workbook(&brief_rows())),
    ]);

    let result = parse_archive(bytes, &context()).expect("select PWP workbook");
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    assert_eq!(stations[0].station.channels.len(), 3);
    assert_eq!(stations[0].station.source_file.as_deref(), Some(WORKBOOK));
}

#[test]
fn rejects_ambiguous_archive_without_pwp_workbook() {
    let bytes = zip_bytes(&[
        ("alpha.xlsx", &unrelated_xlsx()),
        ("beta.xlsx", &unrelated_xlsx()),
    ]);

    let error = parse_archive(bytes, &context()).expect_err("ambiguous workbook must fail");

    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };
    assert!(message.contains("alpha.xlsx"), "message: {message}");
    assert!(message.contains("beta.xlsx"), "message: {message}");
    assert!(
        message.to_lowercase().contains("wykaz pozwolen pwp"),
        "message: {message}"
    );
}

#[test]
fn rejects_archive_without_xlsx() {
    let bytes = zip_bytes(&[("readme.txt", b"no workbook here")]);

    let error = parse_archive(bytes, &context()).expect_err("missing workbook must fail");

    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };
    assert!(
        message.to_lowercase().contains("no xlsx"),
        "message: {message}"
    );
    assert!(message.contains("readme.txt"), "message: {message}");
}

#[test]
fn parses_bare_xlsx_payload() {
    let ctx = context_with_filename("940-500.xlsx");
    let bytes = workbook(&brief_rows());

    // The documented archive shape: one file named after the snapshot.
    let archive = bare_xlsx_archive(bytes.clone(), &ctx);
    let result = pwp::parse(&archive, &ctx).expect("parse bare XLSX");
    let first = stations(&result);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].station.channels.len(), 3);
    assert_eq!(
        first[0].station.source_file.as_deref(),
        Some("940-500.xlsx")
    );

    // RawArchive::from_bytes sees the XLSX ZIP magic and extracts its package
    // parts; the parser falls back to the original snapshot bytes.
    let result = parse_archive(Bytes::from(bytes), &ctx).expect("parse bare XLSX bytes");
    let second = stations(&result);
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].station.channels.len(), 3);
    assert_eq!(
        second[0].station.source_file.as_deref(),
        Some("940-500.xlsx")
    );
}

#[test]
fn limit_counts_source_rows_not_groups() {
    let ctx = ParseContext {
        limit: Some(2),
        ..context()
    };
    let result = parse_archive(archive(&brief_rows()), &ctx).expect("parse limited archive");

    assert_eq!(result.rows_read, 2);
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    assert_eq!(stations[0].station.channels.len(), 2);
}

#[test]
fn skip_invalid_collects_row_issues() {
    let mut cells = row_cells(&row(6246.04, 45.0));
    replace_cell(&mut cells, "f nad [GHz]", text("not-a-frequency"));
    let bytes = zip_bytes(&[(WORKBOOK, &build_xlsx(&HEADERS, &[cells]))]);

    let error = parse_archive(bytes.clone(), &context()).expect_err("invalid frequency must fail");
    assert!(matches!(error, IngestError::Parse(_)));

    let ctx = ParseContext {
        skip_invalid: true,
        ..context()
    };
    let result = parse_archive(bytes, &ctx).expect("skip invalid row");
    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 1, "one skipped source row");
    assert_eq!(result.issues.len(), 1);
    assert!(
        result.issues[0].message.contains("f nad [ghz]"),
        "issue: {:?}",
        result.issues[0]
    );
    assert!(stations(&result).is_empty());
}

#[test]
fn coordinate_less_rows_with_distinct_cities_stay_separate() {
    let mut first = row_cells(&row(6246.04, 45.0));
    replace_cell(&mut first, "Szer geogr stacji", text(""));
    replace_cell(&mut first, "Dł geogr stacji", text(""));
    replace_cell(&mut first, "Miejscowość", text("Chrzanów"));
    replace_cell(&mut first, "Kod GUS gminy", text("120303"));

    let mut second = row_cells(&row(6253.04, 45.0));
    replace_cell(&mut second, "Szer geogr stacji", text(""));
    replace_cell(&mut second, "Dł geogr stacji", text(""));
    replace_cell(&mut second, "Miejscowość", text("Trzebinia"));
    replace_cell(&mut second, "Kod GUS gminy", text("120305"));

    let bytes = zip_bytes(&[(WORKBOOK, &build_xlsx(&HEADERS, &[first, second]))]);
    let result = parse_archive(bytes, &context()).expect("parse coordinate-less PWP");

    assert_eq!(result.rows_read, 2);
    assert_eq!(result.rows_skipped, 0);
    let stations = stations(&result);
    assert_eq!(
        stations.len(),
        2,
        "city and TERYT split coordinate-less sites"
    );
    assert!(
        stations
            .iter()
            .all(|parsed| parsed.station.location.is_none())
    );
    let mut locations: Vec<&str> = stations
        .iter()
        .filter_map(|parsed| parsed.station.location_name.as_deref())
        .collect();
    locations.sort_unstable();
    assert_eq!(locations, ["Chrzanów", "Trzebinia"]);
}

#[test]
fn coverage_radius_is_max_across_group() {
    let mut second = row(6253.04, 45.0);
    second.coverage_km = 7.5;
    let result = parse_archive(archive(&[row(6246.04, 45.0), second]), &context())
        .expect("parse PWP archive");

    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    assert_eq!(stations[0].station.coverage_radius_km, Some(7.5));
}

#[test]
fn expired_station_when_valid_to_is_before_snapshot() {
    let mut expired = row(6246.04, 45.0);
    expired.valid_from = "13-01-2010";
    expired.valid_to = "13-01-2020";
    let result = parse_archive(archive(&[expired]), &context()).expect("parse expired PWP");

    let stations = stations(&result);
    let station = &stations[0].station;
    assert_eq!(station.valid_from, Some(date(2010, 1, 13)));
    assert_eq!(station.valid_to, Some(date(2020, 1, 13)));
    assert_eq!(station.status, StationStatus::Expired);
    assert_eq!(station.channels[0].status, StationStatus::Expired);
}

#[test]
fn groups_stations_by_identity_fields() {
    let mut different_site = row(6253.04, 45.0);
    different_site.lon = "200000";
    let mut different_operator = row(6260.04, 135.0);
    different_operator.operator = "Inny Operator";

    let result = parse_archive(
        archive(&[row(6246.04, 45.0), different_site, different_operator]),
        &context(),
    )
    .expect("parse PWP archive");

    let stations = stations(&result);
    assert_eq!(stations.len(), 3);
    assert!(
        stations
            .iter()
            .all(|parsed| parsed.station.channels.len() == 1)
    );
}
