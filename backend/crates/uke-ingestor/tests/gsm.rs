//! GSM network-site parser tests.
//!
//! Fixtures are generated in memory: one ZIP with one XLSX workbook per band,
//! using the real dataset `1075` column headers. The two canonical rows come
//! from the published `5G700` and `GSM-R` workbooks.

use std::io::{Cursor, Write};

use bytes::Bytes;
use chrono::{NaiveDate, TimeZone, Utc};
use core_models::coords::parse_coordinate_dms;
use core_models::enums::{NetworkType, SourceType, StationStatus};
use core_models::models::NetworkSiteDraft;
use rust_xlsxwriter::{Workbook, Worksheet};
use uke_ingestor::archive::RawArchive;
use uke_ingestor::dane::Snapshot;
use uke_ingestor::drafts::{IssueSeverity, ParseContext, ParseResult, ParsedData};
use uke_ingestor::sources::gsm;
use uke_ingestor::{IngestError, Source};

/// Headers observed in the dataset `1075` workbooks.
///
/// `Data wydania` is optional; the other ten columns are required.
const HEADERS: [&str; 11] = [
    "Nazwa operatora",
    "Nr decyzji",
    "Rodzaj decyzji",
    "Data wydania",
    "Data ważności",
    "Dł geogr stacji",
    "Szer geogr stacji",
    "Miejscowość",
    "Lokalizacja",
    "IdStacji",
    "TERYT",
];

const ORANGE_PERMIT: &str = "DZC.WAN.5111.1.2025.2";
const PKP_PERMIT: &str = "DZC.WAN.5111.2.2025";

const ORANGE_LAT: &str = "52N04'44\"";
const ORANGE_LON: &str = "21E04'59\"";
const PKP_LAT: &str = "51N12'54\"";
const PKP_LON: &str = "16E21'06\"";

#[derive(Clone)]
struct Row {
    operator: &'static str,
    permit: &'static str,
    decision_kind: &'static str,
    valid_from: Option<&'static str>,
    valid_to: &'static str,
    lon: &'static str,
    lat: &'static str,
    city: &'static str,
    location: &'static str,
    site_ref: &'static str,
    teryt: &'static str,
}

/// The canonical `5G700` row from the published workbook.
fn orange_row() -> Row {
    Row {
        operator: "Orange",
        permit: ORANGE_PERMIT,
        decision_kind: "zmP",
        valid_from: Some("2025-01-01"),
        valid_to: "2035-12-31",
        lon: ORANGE_LON,
        lat: ORANGE_LAT,
        city: "Konstancin",
        location: "Leśna 15/17, 4",
        site_ref: "14841",
        teryt: "1418023",
    }
}

/// The canonical `GSM-R` row from the published workbook.
fn pkp_row() -> Row {
    Row {
        operator: "PKP PLK",
        permit: PKP_PERMIT,
        decision_kind: "P",
        valid_from: None,
        valid_to: "2035-03-31",
        lon: PKP_LON,
        lat: PKP_LAT,
        city: "Szczedrzykowice",
        location: "Dworcowa 1",
        site_ref: "11033",
        teryt: "0209073",
    }
}

fn snapshot_date() -> NaiveDate {
    date(2026, 9, 30)
}

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
}

fn snapshot() -> Snapshot {
    Snapshot {
        source: Source::Gsm,
        dataset_id: "1075".to_string(),
        snapshot_date: snapshot_date(),
        resource_url: "https://api.dane.gov.pl/resources/500/file".to_string(),
        filename: "1075-500.zip".to_string(),
        format: "zip".to_string(),
        title: "Stacje sieci komórkowych".to_string(),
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

fn build_workbook(headers: &[&str], rows: &[Row]) -> Vec<u8> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();

    for (column, header) in headers.iter().enumerate() {
        sheet
            .write_string(0, column as u16, *header)
            .expect("write header");
    }

    for (row_index, row) in rows.iter().enumerate() {
        let row_index = (row_index + 1) as u32;
        write_text(sheet, row_index, headers, "Nazwa operatora", row.operator);
        write_text(sheet, row_index, headers, "Nr decyzji", row.permit);
        write_text(
            sheet,
            row_index,
            headers,
            "Rodzaj decyzji",
            row.decision_kind,
        );
        if let Some(valid_from) = row.valid_from {
            write_text(sheet, row_index, headers, "Data wydania", valid_from);
        }
        write_text(sheet, row_index, headers, "Data ważności", row.valid_to);
        write_text(sheet, row_index, headers, "Dł geogr stacji", row.lon);
        write_text(sheet, row_index, headers, "Szer geogr stacji", row.lat);
        write_text(sheet, row_index, headers, "Miejscowość", row.city);
        write_text(sheet, row_index, headers, "Lokalizacja", row.location);
        write_text(sheet, row_index, headers, "IdStacji", row.site_ref);
        write_text(sheet, row_index, headers, "TERYT", row.teryt);
    }

    workbook.save_to_buffer().expect("serialize workbook")
}

fn write_text(sheet: &mut Worksheet, row: u32, headers: &[&str], header: &str, value: &str) {
    if let Some(column) = column(headers, header) {
        sheet
            .write_string(row, column, value)
            .expect("write text value");
    }
}

fn column(headers: &[&str], header: &str) -> Option<u16> {
    headers
        .iter()
        .position(|candidate| *candidate == header)
        .map(|index| index as u16)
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

fn workbook_archive(name: &str, rows: &[Row]) -> Bytes {
    zip_bytes(&[(name, &build_workbook(&HEADERS, rows))])
}

fn parse_archive(bytes: Bytes, ctx: &ParseContext) -> Result<ParseResult, IngestError> {
    let archive = RawArchive::from_bytes(&snapshot(), bytes, u64::MAX).expect("build archive");
    gsm::parse(&archive, ctx)
}

fn sites(result: &ParseResult) -> &[NetworkSiteDraft] {
    let ParsedData::NetworkSites(sites) = &result.data else {
        panic!("expected network sites, got {:?}", result.data);
    };
    sites
}

fn location(lat: &str, lon: &str) -> core_models::coords::Coordinate {
    parse_coordinate_dms(lat, lon).expect("valid DMS coordinate")
}

#[test]
fn parses_5g700_network_sites() {
    let result = parse_archive(workbook_archive("5G700.xlsx", &[orange_row()]), &context())
        .expect("parse 5G700 workbook");

    assert_eq!(result.rows_read, 1);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let sites = sites(&result);
    assert_eq!(sites.len(), 1);
    let site = &sites[0];

    assert_eq!(site.source_type, SourceType::Gsm);
    assert_eq!(site.network_type, NetworkType::Nr);
    assert_eq!(site.band_min_hz, Some(703_000_000));
    assert_eq!(site.band_max_hz, Some(803_000_000));
    assert_eq!(site.center_hz, Some(753_000_000));
    assert_eq!(site.source_record_id.as_deref(), Some(ORANGE_PERMIT));
    assert_eq!(site.permit_number.as_deref(), Some(ORANGE_PERMIT));
    assert_eq!(site.operator_name.as_deref(), Some("Orange"));
    assert_eq!(site.site_ref.as_deref(), Some("14841"));
    assert_eq!(site.teryt_code.as_deref(), Some("1418023"));
    assert_eq!(site.location_name.as_deref(), Some("Konstancin"));
    // A location is present, so precision is implicitly EXACT.
    assert_eq!(site.location, Some(location(ORANGE_LAT, ORANGE_LON)));
    assert_eq!(site.status, StationStatus::Active);
    assert_eq!(site.valid_from, Some(date(2025, 1, 1)));
    assert_eq!(site.valid_to, Some(date(2035, 12, 31)));
    assert_eq!(site.last_seen_snapshot, Some(snapshot_date()));
    assert_eq!(site.source_dataset.as_deref(), Some("1075"));
    assert_eq!(site.source_file.as_deref(), Some("5G700.xlsx"));
    assert_eq!(
        site.source_url.as_deref(),
        Some("https://api.dane.gov.pl/resources/500/file")
    );
    assert_eq!(site.source_license.as_deref(), Some("CC BY 4.0"));
    assert_eq!(site.retrieved_at, Some(context().now));
}

#[test]
fn parses_gsm_r_network_sites() {
    let result = parse_archive(workbook_archive("GSM-R.xlsx", &[pkp_row()]), &context())
        .expect("parse GSM-R workbook");

    assert_eq!(result.rows_read, 1);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let sites = sites(&result);
    assert_eq!(sites.len(), 1);
    let site = &sites[0];

    assert_eq!(site.source_type, SourceType::Gsm);
    assert_eq!(site.network_type, NetworkType::GsmR);
    assert_eq!(site.band_min_hz, Some(876_000_000));
    assert_eq!(site.band_max_hz, Some(925_000_000));
    assert_eq!(site.center_hz, Some(900_500_000));
    assert_eq!(site.operator_name.as_deref(), Some("PKP PLK"));
    assert_eq!(site.site_ref.as_deref(), Some("11033"));
    assert_eq!(site.teryt_code.as_deref(), Some("0209073"));
    assert_eq!(site.location_name.as_deref(), Some("Szczedrzykowice"));
    assert_eq!(site.location, Some(location(PKP_LAT, PKP_LON)));
    assert_eq!(site.status, StationStatus::Active);
    assert_eq!(site.valid_to, Some(date(2035, 3, 31)));
    assert_eq!(site.source_file.as_deref(), Some("GSM-R.xlsx"));
}

#[test]
fn iot900_maps_to_iot_with_880_960_band() {
    let result = parse_archive(workbook_archive("IOT900.xlsx", &[orange_row()]), &context())
        .expect("parse IOT900 workbook");

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let sites = sites(&result);
    assert_eq!(sites.len(), 1);
    let site = &sites[0];
    assert_eq!(site.network_type, NetworkType::Iot);
    assert_eq!(site.band_min_hz, Some(880_000_000));
    assert_eq!(site.band_max_hz, Some(960_000_000));
    assert_eq!(site.center_hz, Some(920_000_000));
}

#[test]
fn gsm_r_prefix_wins_over_gsm900() {
    let result = parse_archive(
        workbook_archive("GSM-R-GSM900.xlsx", &[pkp_row()]),
        &context(),
    )
    .expect("parse GSM-R workbook");

    let sites = sites(&result);
    assert_eq!(sites.len(), 1);
    assert_eq!(sites[0].network_type, NetworkType::GsmR);
    assert_eq!(sites[0].band_min_hz, Some(876_000_000));
    assert_eq!(sites[0].band_max_hz, Some(925_000_000));
}

#[test]
fn gsm_r_network_type_round_trips() {
    assert_eq!(NetworkType::GsmR.as_str(), "GSM-R");
    assert_eq!("GSM-R".parse::<NetworkType>(), Ok(NetworkType::GsmR));
}

#[test]
fn collapses_duplicate_rows_in_one_file() {
    let result = parse_archive(
        workbook_archive("5G700.xlsx", &[orange_row(), orange_row()]),
        &context(),
    )
    .expect("parse duplicate rows");

    assert_eq!(result.rows_read, 2);
    assert_eq!(sites(&result).len(), 1, "exact duplicates must collapse");
}

#[test]
fn keeps_same_site_ref_across_network_types() {
    let mut pkp = pkp_row();
    pkp.site_ref = "14841";

    let bytes = zip_bytes(&[
        ("5G700.xlsx", &build_workbook(&HEADERS, &[orange_row()])),
        ("GSM-R.xlsx", &build_workbook(&HEADERS, &[pkp])),
    ]);
    let result = parse_archive(bytes, &context()).expect("parse both workbooks");

    let sites = sites(&result);
    assert_eq!(sites.len(), 2, "different network types stay distinct");
    assert_eq!(sites[0].network_type, NetworkType::Nr);
    assert_eq!(sites[1].network_type, NetworkType::GsmR);
    assert_eq!(sites[0].site_ref.as_deref(), Some("14841"));
    assert_eq!(sites[1].site_ref.as_deref(), Some("14841"));
}

#[test]
fn marks_expired_when_valid_to_before_snapshot() {
    let mut row = orange_row();
    row.valid_to = "2020-01-31";
    row.site_ref = "22222";

    let result = parse_archive(workbook_archive("5G700.xlsx", &[row]), &context())
        .expect("parse expired row");

    let sites = sites(&result);
    assert_eq!(sites.len(), 1);
    assert_eq!(sites[0].status, StationStatus::Expired);
    assert_eq!(sites[0].valid_to, Some(date(2020, 1, 31)));
}

#[test]
fn invalid_coordinates_import_without_location_and_warn() {
    let mut row = orange_row();
    row.lon = "not-a-coordinate";

    let result = parse_archive(workbook_archive("5G700.xlsx", &[row]), &context())
        .expect("coordinate warnings are non-fatal");

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    let sites = sites(&result);
    assert_eq!(sites.len(), 1);
    assert_eq!(sites[0].location, None);
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
    assert_eq!(result.issues[0].file, "5G700.xlsx");
    assert_eq!(result.issues[0].row, 1);
    assert!(
        result.issues[0].message.contains("coordinates"),
        "unexpected issue message: {}",
        result.issues[0].message
    );
}

#[test]
fn strict_mode_fails_on_malformed_row_and_skip_invalid_collects_issue() {
    let mut row = orange_row();
    row.valid_to = "not-a-date";
    let bytes = workbook_archive("5G700.xlsx", &[row]);

    let error = parse_archive(bytes.clone(), &context()).expect_err("strict parse must fail");
    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };
    assert!(
        message.contains("5G700.xlsx"),
        "unexpected message: {message}"
    );
    assert!(message.contains("row 1"), "unexpected message: {message}");

    let mut ctx = context();
    ctx.skip_invalid = true;
    let result = parse_archive(bytes, &ctx).expect("skip_invalid parse must succeed");
    assert_eq!(result.rows_skipped, 1, "one malformed source row");
    assert!(sites(&result).is_empty());
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].row, 1);
}

#[test]
fn limit_counts_rows_across_files() {
    let bytes = zip_bytes(&[
        ("5G700.xlsx", &build_workbook(&HEADERS, &[orange_row()])),
        ("GSM-R.xlsx", &build_workbook(&HEADERS, &[pkp_row()])),
    ]);
    let mut ctx = context();
    ctx.limit = Some(1);

    let result = parse_archive(bytes, &ctx).expect("parse with limit");

    assert_eq!(result.rows_read, 1);
    assert_eq!(sites(&result).len(), 1);
    assert_eq!(sites(&result)[0].source_file.as_deref(), Some("5G700.xlsx"));
}

#[test]
fn limit_zero_reads_nothing() {
    let bytes = zip_bytes(&[
        ("5G700.xlsx", &build_workbook(&HEADERS, &[orange_row()])),
        ("GSM-R.xlsx", &build_workbook(&HEADERS, &[pkp_row()])),
    ]);
    let mut ctx = context();
    ctx.limit = Some(0);

    let result = parse_archive(bytes, &ctx).expect("parse with zero limit");

    assert_eq!(result.rows_read, 0);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    assert!(sites(&result).is_empty());
}

#[test]
fn blank_coordinates_import_without_location_and_warn() {
    let mut row = orange_row();
    row.lon = "";

    let result = parse_archive(workbook_archive("5G700.xlsx", &[row]), &context())
        .expect("blank coordinates are non-fatal");

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    let sites = sites(&result);
    assert_eq!(sites.len(), 1);
    assert_eq!(sites[0].location, None);
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
    assert_eq!(result.issues[0].file, "5G700.xlsx");
    assert_eq!(result.issues[0].row, 1);
    assert!(
        result.issues[0].message.contains("missing coordinates"),
        "unexpected issue message: {}",
        result.issues[0].message
    );
}

#[test]
fn blank_optional_fields_are_absent() {
    let mut row = orange_row();
    row.valid_from = None;
    row.valid_to = "";
    row.operator = "";
    row.city = "";
    row.location = "";
    row.site_ref = "";
    row.teryt = "";

    let result = parse_archive(workbook_archive("5G700.xlsx", &[row]), &context())
        .expect("parse blank optional fields");

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let site = &sites(&result)[0];
    assert_eq!(site.operator_name, None);
    assert_eq!(site.site_ref, None);
    assert_eq!(site.teryt_code, None);
    assert_eq!(site.location_name, None);
    assert_eq!(site.valid_from, None);
    assert_eq!(site.valid_to, None);
    assert_eq!(site.status, StationStatus::Active);
    assert_eq!(site.location, Some(location(ORANGE_LAT, ORANGE_LON)));
}

#[test]
fn unknown_filename_prefix_imports_unknown_with_warning() {
    let result = parse_archive(
        workbook_archive("UNKNOWN.xlsx", &[orange_row()]),
        &context(),
    )
    .expect("unknown prefixes must not fail the workbook");

    assert_eq!(result.rows_read, 1);
    let sites = sites(&result);
    assert_eq!(sites.len(), 1);
    assert_eq!(sites[0].network_type, NetworkType::Unknown);
    assert_eq!(sites[0].band_min_hz, None);
    assert_eq!(sites[0].band_max_hz, None);
    assert_eq!(sites[0].center_hz, None);

    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
    assert_eq!(result.issues[0].file, "UNKNOWN.xlsx");
    assert_eq!(result.issues[0].row, 0, "workbook warnings use row 0");
    assert!(
        result.issues[0]
            .message
            .contains("unknown GSM network prefix"),
        "unexpected issue message: {}",
        result.issues[0].message
    );
}

#[test]
fn errors_when_archive_has_no_xlsx() {
    let bytes = zip_bytes(&[("notes.csv", b"a;b;c\n")]);

    let error = parse_archive(bytes, &context()).expect_err("missing XLSX must fail");

    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };
    assert!(
        message.contains("1075-500.zip"),
        "error must name the archive: {message}"
    );
}

#[test]
fn errors_when_required_header_is_missing() {
    let headers: Vec<&str> = HEADERS
        .iter()
        .copied()
        .filter(|header| *header != "TERYT")
        .collect();
    let bytes = zip_bytes(&[("5G700.xlsx", &build_workbook(&headers, &[orange_row()]))]);

    let error = parse_archive(bytes, &context()).expect_err("missing header must fail");

    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };
    assert!(
        message.contains("5G700.xlsx"),
        "unexpected message: {message}"
    );
    assert!(message.contains("teryt"), "unexpected message: {message}");
}
