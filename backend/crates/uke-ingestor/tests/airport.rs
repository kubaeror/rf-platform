//! Airport PDF parser tests.
//!
//! `pdftotext` is not installed on the test host, so these tests exercise the
//! pure text parser against a `pdftotext -layout` fixture and the plain-text
//! archive path. The fixture keeps the three published rows verbatim, with the
//! repeated table header and page footers that `pdftotext` emits around a page
//! break.

use bytes::Bytes;
use chrono::{NaiveDate, TimeZone, Utc};
use core_models::coords::parse_packed_coordinate;
use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, Modulation, ModulationSource, SourceType,
    StationKind, StationStatus,
};
use uke_ingestor::archive::RawArchive;
use uke_ingestor::dane::Snapshot;
use uke_ingestor::drafts::{IssueSeverity, ParseContext, ParseResult, ParsedData, ParsedStation};
use uke_ingestor::pdf::PdfWord;
use uke_ingestor::sources::airport;
use uke_ingestor::{IngestError, Source};

const FIXTURE: &str = include_str!("fixtures/airport/airport_layout.txt");

const MIELEC_DOCUMENT: &str = "DC.WML.5101.3328.2026.6";
const MAZURY_DOCUMENT: &str = "DZC.WML.5101.508.2017.2";
const KRAKOW_DOCUMENT: &str = "DC.WML.5101.1610.2020.6";

/// Synthetic bbox column centres matching the real UKE table layout.
const BBOX_CENTERS: [f64; 14] = [
    75.5, 111.3, 141.9, 178.9, 227.2, 300.0, 384.3, 446.1, 487.9, 537.9, 593.2, 664.0, 729.7, 770.3,
];

const BBOX_LABELS: [&[&str]; 14] = [
    &["Częstotliwość", "[MHz]"],
    &["Offset"],
    &["Szerokość", "kanału", "[kHz]"],
    &["Klasa", "emisji"],
    &["Znak", "wywoławczy"],
    &["Rodzaj", "stacji"],
    &["Przeznaczenie", "stacji"],
    &["Długość", "geograficzna"],
    &["Szerokość", "geograficzna"],
    &["Adres", "stacji"],
    &["Informacje", "dodatkowe"],
    &["Znak", "dokumentu", "(decyzji)"],
    &["Rodzaj", "decyzji"],
    &["Ważna", "do"],
];

const BBOX_COLUMN_FREQUENCY: usize = 0;
const BBOX_COLUMN_BANDWIDTH: usize = 2;
const BBOX_COLUMN_EMISSION: usize = 3;
const BBOX_COLUMN_CALLSIGN: usize = 4;
const BBOX_COLUMN_STATION_TYPE: usize = 5;
const BBOX_COLUMN_PURPOSE: usize = 6;
const BBOX_COLUMN_LONGITUDE: usize = 7;
const BBOX_COLUMN_LATITUDE: usize = 8;
const BBOX_COLUMN_ADDRESS: usize = 9;
const BBOX_COLUMN_INFO: usize = 10;
const BBOX_COLUMN_DOCUMENT: usize = 11;
const BBOX_COLUMN_DECISION: usize = 12;
const BBOX_COLUMN_VALID_TO: usize = 13;

fn bbox_word(page: usize, text: &str, x_center: f64, y: f64) -> PdfWord {
    PdfWord {
        page,
        text: text.to_string(),
        x_min: x_center - 4.0,
        x_max: x_center + 4.0,
        y_min: y,
        y_max: y + 8.0,
    }
}

fn bbox_cell(page: usize, text: &str, column: usize, y: f64) -> Vec<PdfWord> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.is_empty() {
        return Vec::new();
    }
    let width = tokens.len() as f64 * 10.0 - 2.0;
    let start = BBOX_CENTERS[column] - width / 2.0;
    tokens
        .iter()
        .enumerate()
        .map(|(index, token)| {
            let x_min = start + index as f64 * 10.0;
            PdfWord {
                page,
                text: (*token).to_string(),
                x_min,
                x_max: x_min + 8.0,
                y_min: y,
                y_max: y + 8.0,
            }
        })
        .collect()
}

fn bbox_row(page: usize, y: f64, fields: &[(usize, &str)]) -> Vec<PdfWord> {
    fields
        .iter()
        .flat_map(|(column, text)| bbox_cell(page, text, *column, y))
        .collect()
}

fn bbox_header(page: usize) -> Vec<PdfWord> {
    let mut words = Vec::new();
    for (column, labels) in BBOX_LABELS.iter().enumerate() {
        let width = labels.len() as f64 * 10.0 - 2.0;
        let start = BBOX_CENTERS[column] - width / 2.0;
        for (index, label) in labels.iter().enumerate() {
            let x_min = start + index as f64 * 10.0;
            words.push(PdfWord {
                page,
                text: (*label).to_string(),
                x_min,
                x_max: x_min + 8.0,
                y_min: 60.0,
                y_max: 68.0,
            });
        }
    }
    words
}

fn parse_bbox(words: &[PdfWord], ctx: &ParseContext) -> ParseResult {
    airport::parse_words(words, &ctx.snapshot.filename, ctx).expect("parse bbox words")
}

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
}

fn snapshot() -> Snapshot {
    Snapshot {
        source: Source::Airport,
        dataset_id: "BIP_AIRPORT".to_string(),
        snapshot_date: date(2026, 9, 30),
        resource_url: "https://bip.uke.gov.pl/pliki/stacje_lotniskowe_09_2026.pdf".to_string(),
        filename: "stacje_lotniskowe_09_2026.pdf".to_string(),
        format: "pdf".to_string(),
        title: "Stacje lotniskowe".to_string(),
        license: "UKE BIP".to_string(),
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

fn parse_fixture(ctx: &ParseContext) -> ParseResult {
    airport::parse_text(FIXTURE, ctx)
}

fn stations(result: &ParseResult) -> &[ParsedStation] {
    let ParsedData::Stations(stations) = &result.data else {
        panic!("expected stations, got {:?}", result.data);
    };
    stations
}

fn archive_with(name: &str, bytes: Bytes, ctx: &ParseContext) -> RawArchive {
    let snapshot = Snapshot {
        filename: name.to_string(),
        format: name
            .rsplit_once('.')
            .map(|(_, ext)| ext)
            .unwrap_or("txt")
            .to_string(),
        ..ctx.snapshot.clone()
    };
    RawArchive::from_bytes(&snapshot, bytes, u64::MAX).expect("build archive")
}

#[test]
fn parses_airport_fixture() {
    let ctx = context();
    let result = parse_fixture(&ctx);

    assert_eq!(result.rows_read, 3);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let stations = stations(&result);
    assert_eq!(stations.len(), 3);

    let mielec = &stations[0].station;
    assert_eq!(mielec.source_type, SourceType::Airport);
    assert_eq!(mielec.station_kind, StationKind::Airport);
    assert_eq!(mielec.station_name.as_deref(), Some("MIELEC TEST"));
    assert_eq!(mielec.callsign.as_deref(), Some("MIELEC TEST"));
    assert_eq!(mielec.network_type.as_deref(), Some("LOTNICZA"));
    assert_eq!(mielec.location_name.as_deref(), Some("Mielec EPML"));
    assert_eq!(
        mielec.location,
        Some(parse_packed_coordinate("501920", "212744").expect("valid packed coordinate"))
    );
    assert_eq!(mielec.location_precision, LocationPrecision::PackedDms);
    assert_eq!(mielec.permit_number.as_deref(), Some(MIELEC_DOCUMENT));
    assert_eq!(mielec.permit_status.as_deref(), Some("Pozwolenie"));
    assert_eq!(mielec.source_record_id.as_deref(), Some(MIELEC_DOCUMENT));
    assert_eq!(mielec.valid_from, None);
    assert_eq!(mielec.valid_to, Some(date(2036, 6, 25)));
    assert_eq!(mielec.status, StationStatus::Active);
    assert_eq!(mielec.data_quality, DataQuality::High);
    assert_eq!(mielec.occurrence_count, 1);
    assert_eq!(mielec.first_seen_snapshot, Some(ctx.snapshot.snapshot_date));
    assert_eq!(mielec.last_seen_snapshot, Some(ctx.snapshot.snapshot_date));
    assert_eq!(mielec.last_confirmed_at, Some(ctx.now));
    assert_eq!(mielec.source_dataset.as_deref(), Some("BIP_AIRPORT"));
    assert_eq!(
        mielec.source_file.as_deref(),
        Some("stacje_lotniskowe_09_2026.pdf")
    );
    assert_eq!(
        mielec.source_url.as_deref(),
        Some("https://bip.uke.gov.pl/pliki/stacje_lotniskowe_09_2026.pdf")
    );
    assert_eq!(mielec.source_license.as_deref(), Some("UKE BIP"));
    assert_eq!(mielec.retrieved_at, Some(ctx.now));

    assert_eq!(mielec.channels.len(), 1);
    let mielec_channel = &mielec.channels[0];
    assert_eq!(mielec_channel.freq_tx_hz, 3_400_000);
    assert_eq!(mielec_channel.freq_rx_hz, None);
    assert_eq!(mielec_channel.bandwidth_hz, None);
    assert_eq!(mielec_channel.emission_code.as_deref(), Some("J3E"));
    assert_eq!(mielec_channel.modulation, Modulation::Ssb);
    assert_eq!(mielec_channel.modulation_source, ModulationSource::Itu);
    assert_eq!(mielec_channel.channel_role, ChannelRole::Tx);
    assert_eq!(mielec_channel.status, StationStatus::Active);
    assert_eq!(mielec_channel.valid_to, Some(date(2036, 6, 25)));
    assert_eq!(
        mielec_channel.last_seen_snapshot,
        Some(ctx.snapshot.snapshot_date)
    );

    assert_eq!(stations[0].sources.len(), 1);
    assert_eq!(
        stations[0].sources[0].source_record_id.as_deref(),
        Some(MIELEC_DOCUMENT)
    );
    assert_eq!(stations[0].sources[0].source_type, SourceType::Airport);

    let mazury = &stations[1].station;
    assert_eq!(mazury.callsign.as_deref(), Some("MAZURY TOWER"));
    assert_eq!(
        mazury.location,
        Some(parse_packed_coordinate("532905", "205600").expect("valid packed coordinate"))
    );
    assert_eq!(
        mazury.location_name.as_deref(),
        Some("Olsztyn-Mazury Port Lotniczy Olsztyn-Mazury")
    );
    assert_eq!(mazury.permit_number.as_deref(), Some(MAZURY_DOCUMENT));
    assert_eq!(mazury.valid_to, Some(date(2027, 4, 12)));
    assert_eq!(mazury.channels.len(), 1);
    let mazury_channel = &mazury.channels[0];
    assert_eq!(mazury_channel.freq_tx_hz, 118_025_000);
    assert_eq!(mazury_channel.bandwidth_hz, Some(25_000));
    assert_eq!(mazury_channel.emission_code.as_deref(), Some("5K00A3EJN"));
    assert_eq!(mazury_channel.modulation, Modulation::Am);
    assert_eq!(mazury_channel.modulation_source, ModulationSource::Itu);

    let krakow = &stations[2].station;
    assert_eq!(krakow.callsign.as_deref(), Some("KRW"));
    assert_eq!(krakow.station_name.as_deref(), Some("KRW"));
    let krakow_location = krakow.location.expect("Kraków-Balice has a location");
    assert!((krakow_location.lon() - 19.7847).abs() < 1e-4);
    assert!((krakow_location.lat() - 50.0778).abs() < 1e-4);
    let address = krakow.location_name.as_deref().expect("joined address");
    assert!(address.contains("Balice"), "address: {address}");
    assert!(
        address.contains("Międzynarodowy Port Lotniczy"),
        "address: {address}"
    );
    assert!(
        address.contains("im. Jana Pawła II Kraków - Balice"),
        "address: {address}"
    );
    assert_eq!(krakow.permit_number.as_deref(), Some(KRAKOW_DOCUMENT));
    assert_eq!(krakow.valid_to, Some(date(2030, 7, 28)));
    assert_eq!(krakow.channels.len(), 1);
    let krakow_channel = &krakow.channels[0];
    assert_eq!(krakow_channel.freq_tx_hz, 110_300_000);
    assert_eq!(krakow_channel.bandwidth_hz, None);
    assert_eq!(krakow_channel.emission_code.as_deref(), Some("A8XXF"));
    assert_eq!(krakow_channel.modulation, Modulation::Am);
    assert_eq!(krakow_channel.modulation_source, ModulationSource::Itu);
}

#[test]
fn missing_coordinates_warn_but_still_import() {
    // The first record has a document and date but no packed coordinates; the
    // second has coordinates but no document number.
    let text = "\
118,025 25 5K00A3EJN BROKEN TOWER nadawczo-odbiorcza bez wspolrzednych DC.WML.5101.9999.2020.1 Pozwolenie 28.07.2030
110,300 A8XXF KRW radiodalmierz DME do radionawigacji lotniczej 194705 500440 Balice Pozwolenie 28.07.2030
";

    let result = airport::parse_text(text, &context());

    assert_eq!(result.rows_read, 2);
    assert_eq!(result.rows_skipped, 1);
    let stations = stations(&result);
    assert_eq!(stations.len(), 1, "the row without coordinates is kept");

    let station = &stations[0].station;
    assert_eq!(station.callsign.as_deref(), Some("BROKEN TOWER"));
    assert_eq!(station.location, None);
    assert_eq!(station.location_precision, LocationPrecision::Unknown);
    assert_eq!(
        station.location_name.as_deref(),
        Some("bez wspolrzednych"),
        "the coordinate-less tail is kept as the address"
    );
    assert_eq!(station.valid_to, Some(date(2030, 7, 28)));
    assert_eq!(station.channels[0].valid_to, Some(date(2030, 7, 28)));
    assert_eq!(
        stations[0].sources[0].raw["purpose"], "bez wspolrzednych",
        "purpose comes from the remaining middle tokens"
    );
    assert_eq!(
        stations[0].sources[0].raw["address"], "bez wspolrzednych",
        "address mirrors the purpose when no coordinates mark the split"
    );

    assert_eq!(result.issues.len(), 2);
    assert_eq!(result.issues[0].row, 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
    assert!(
        result.issues[0].message.contains("coordinate"),
        "unexpected issue: {}",
        result.issues[0].message
    );
    assert_eq!(result.issues[1].row, 2);
    assert_eq!(result.issues[1].severity, IssueSeverity::Skipped);
    assert!(
        result.issues[1].message.contains("document"),
        "unexpected issue: {}",
        result.issues[1].message
    );
}

#[test]
fn missing_valid_to_date_imports_active() {
    let text = "118,025 25 5K00A3EJN NO DATE TOWER nadawczo-odbiorcza wieża mobilna 205600 532905 Olsztyn DZC.WML.5101.508.2017.2 Pozwolenie";

    let result = airport::parse_text(text, &context());

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    let station = &stations[0].station;
    assert_eq!(station.callsign.as_deref(), Some("NO DATE TOWER"));
    assert_eq!(station.permit_number.as_deref(), Some(MAZURY_DOCUMENT));
    assert_eq!(station.permit_status.as_deref(), Some("Pozwolenie"));
    assert_eq!(
        station.location,
        Some(parse_packed_coordinate("532905", "205600").expect("valid packed coordinate"))
    );
    assert_eq!(station.location_name.as_deref(), Some("Olsztyn"));
    assert_eq!(station.status, StationStatus::Active);
    assert_eq!(station.valid_to, None);
    assert_eq!(station.channels.len(), 1);
    assert_eq!(station.channels[0].status, StationStatus::Active);
    assert_eq!(station.channels[0].valid_to, None);

    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].row, 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
    assert!(
        result.issues[0].message.contains("valid-to"),
        "unexpected issue: {}",
        result.issues[0].message
    );
}

#[test]
fn date_less_record_at_page_boundary_drops_page_number() {
    // Date-less records end with their decision type; a bare page-number line
    // that follows must be dropped rather than appended as a continuation.
    let text = "\
118,025 25 5K00A3EJN NO DATE TOWER nadawczo-odbiorcza wieża mobilna 205600 532905 Olsztyn DZC.WML.5101.508.2017.2 Pozwolenie
1
110,300 A8XXF LAST TOWER nadawczo-odbiorcza wieża mobilna 212744 501920 Mielec DC.WML.5101.1610.2020.6 Decyzja zmieniająca
1
";

    let result = airport::parse_text(text, &context());

    assert_eq!(result.rows_read, 2);
    assert_eq!(result.rows_skipped, 0);
    let stations = stations(&result);
    assert_eq!(stations.len(), 2);

    let first = &stations[0].station;
    assert_eq!(first.callsign.as_deref(), Some("NO DATE TOWER"));
    assert_eq!(first.status, StationStatus::Active);
    assert_eq!(first.valid_to, None);

    let second = &stations[1].station;
    assert_eq!(second.callsign.as_deref(), Some("LAST TOWER"));
    assert_eq!(second.permit_status.as_deref(), Some("Decyzja zmieniająca"));
    assert_eq!(second.status, StationStatus::Active);
    assert_eq!(second.valid_to, None);

    assert_eq!(result.issues.len(), 2);
    assert!(
        result
            .issues
            .iter()
            .all(|issue| issue.severity == IssueSeverity::Warning),
        "issues: {:?}",
        result.issues
    );
    assert!(
        result
            .issues
            .iter()
            .all(|issue| issue.message.contains("valid-to")),
        "issues: {:?}",
        result.issues
    );
}

#[test]
fn malformed_coordinate_pair_keeps_row_with_warning() {
    // Both tokens look like packed coordinates, so `find_packed_coordinates`
    // selects them, but the latitude is out of range and must not drop the row.
    let text = "118,025 25 5K00A3EJN BAD COORDS TOWER nadawczo-odbiorcza wieża mobilna 212744 911920 Mielec DZC.WML.5101.508.2017.2 Pozwolenie 12.04.2027";

    let result = airport::parse_text(text, &context());

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    let station = &stations[0].station;
    assert_eq!(station.callsign.as_deref(), Some("BAD COORDS TOWER"));
    assert_eq!(station.location, None);
    assert_eq!(station.location_precision, LocationPrecision::Unknown);
    assert_eq!(station.status, StationStatus::Active);
    assert_eq!(station.valid_to, Some(date(2027, 4, 12)));
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
    assert!(
        result.issues[0]
            .message
            .contains("invalid packed coordinates"),
        "unexpected issue: {}",
        result.issues[0].message
    );
}

#[test]
fn missing_coordinates_import_with_null_location() {
    let text = "118,025 25 5K00A3EJN NO COORDS TOWER nadawczo-odbiorcza wieża mobilna Olsztyn DZC.WML.5101.508.2017.2 Pozwolenie 12.04.2027";

    let result = airport::parse_text(text, &context());

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    let station = &stations[0].station;
    assert_eq!(station.callsign.as_deref(), Some("NO COORDS TOWER"));
    assert_eq!(station.location, None);
    assert_eq!(station.location_precision, LocationPrecision::Unknown);
    assert_eq!(
        station.location_name.as_deref(),
        Some("wieża mobilna Olsztyn"),
        "the coordinate-less tail is kept as the address"
    );
    assert_eq!(station.valid_to, Some(date(2027, 4, 12)));
    assert_eq!(station.channels.len(), 1);
    assert_eq!(station.channels[0].freq_tx_hz, 118_025_000);
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
    assert!(
        result.issues[0]
            .message
            .contains("missing packed DMS coordinates"),
        "unexpected issue: {}",
        result.issues[0].message
    );
    assert_eq!(
        stations[0].sources[0].raw["purpose"], "wieża mobilna Olsztyn",
        "purpose comes from the remaining middle tokens"
    );
    assert_eq!(
        stations[0].sources[0].raw["address"], "wieża mobilna Olsztyn",
        "address mirrors the purpose when no coordinates mark the split"
    );
}

#[test]
fn marks_expired_when_valid_to_before_snapshot() {
    let text = "118,025 25 5K00A3EJN OLD TOWER nadawczo-odbiorcza wieża mobilna 205600 532905 Olsztyn DZC.WML.5101.508.2017.2 Pozwolenie 12.04.2020";

    let result = airport::parse_text(text, &context());

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    assert_eq!(stations[0].station.status, StationStatus::Expired);
    assert_eq!(stations[0].station.valid_to, Some(date(2020, 4, 12)));
    assert_eq!(
        stations[0].station.channels[0].status,
        StationStatus::Expired
    );
}

#[test]
fn parses_offset_then_channel_width() {
    let text = "121,500 0,5 25 J3E TWO NUMBERS nadawczo-odbiorcza 212744 501920 Mielec DC.WML.5101.1.2020.1 Pozwolenie 01.01.2030";

    let result = airport::parse_text(text, &context());

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    let channel = &stations[0].station.channels[0];
    assert_eq!(channel.freq_tx_hz, 121_500_000);
    assert_eq!(channel.bandwidth_hz, Some(25_000));
    assert_eq!(channel.emission_code.as_deref(), Some("J3E"));
}

#[test]
fn accepts_changing_decision_and_missing_emission() {
    let text = "121,500 25 NO CODE nadawczo-odbiorcza 212744 501920 Mielec DC.WML.5101.1.2020.2 Decyzja zmieniająca 01.01.2030";

    let result = airport::parse_text(text, &context());

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    assert_eq!(
        stations[0].station.permit_status.as_deref(),
        Some("Decyzja zmieniająca")
    );
    let channel = &stations[0].station.channels[0];
    assert_eq!(channel.bandwidth_hz, Some(25_000));
    assert_eq!(channel.emission_code, None);
    assert_eq!(channel.modulation, Modulation::Unknown);
    assert_eq!(channel.modulation_source, ModulationSource::None);
}

#[test]
fn limit_counts_records() {
    let mut ctx = context();
    ctx.limit = Some(2);

    let result = parse_fixture(&ctx);

    assert_eq!(result.rows_read, 2);
    let stations = stations(&result);
    assert_eq!(stations.len(), 2);
    assert_eq!(stations[0].station.callsign.as_deref(), Some("MIELEC TEST"));
    assert_eq!(
        stations[1].station.callsign.as_deref(),
        Some("MAZURY TOWER")
    );
}

#[test]
fn parses_plain_text_archive_entry() {
    let ctx = context();
    let archive = archive_with(
        "airport_layout.txt",
        Bytes::from_static(FIXTURE.as_bytes()),
        &ctx,
    );

    let result = airport::parse(&archive, &ctx).expect("parse text archive");

    let stations = stations(&result);
    assert_eq!(stations.len(), 3);
    assert_eq!(
        stations[0].station.source_file.as_deref(),
        Some("airport_layout.txt")
    );
}

#[test]
fn decodes_cp1250_text_archive_entry() {
    let (encoded, _, had_errors) = encoding_rs::WINDOWS_1250.encode(FIXTURE);
    assert!(!had_errors, "fixture must be representable as Windows-1250");

    let ctx = context();
    let archive = archive_with(
        "airport_layout.txt",
        Bytes::from(encoded.into_owned()),
        &ctx,
    );

    let result = airport::parse(&archive, &ctx).expect("parse Windows-1250 text archive");

    let stations = stations(&result);
    assert_eq!(stations.len(), 3);
    let address = stations[2]
        .station
        .location_name
        .as_deref()
        .expect("joined address");
    assert!(
        address.contains("im. Jana Pawła II Kraków - Balice"),
        "address: {address}"
    );
}

#[test]
fn keeps_wrapped_channel_width_continuation() {
    // `pdftotext` can wrap the channel width onto its own line.
    let text = "\
118,025
25
5K00A3EJN MAZURY TOWER nadawczo-odbiorcza wieża mobilna 205600 532905 Olsztyn-Mazury Port Lotniczy Olsztyn-Mazury DZC.WML.5101.508.2017.2 Pozwolenie 12.04.2027
";

    let result = airport::parse_text(text, &context());

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    let station = &stations[0].station;
    assert_eq!(station.callsign.as_deref(), Some("MAZURY TOWER"));
    assert_eq!(
        station.location_name.as_deref(),
        Some("Olsztyn-Mazury Port Lotniczy Olsztyn-Mazury")
    );
    let channel = &station.channels[0];
    assert_eq!(channel.freq_tx_hz, 118_025_000);
    assert_eq!(channel.bandwidth_hz, Some(25_000));
}

#[test]
fn keeps_wrapped_coordinates_continuation() {
    // Both packed DMS coordinates arrive on separate bare-digit lines.
    let text = "\
3,400 8,33 J3E MIELEC TEST nadawczo-odbiorcza do łączności ze statkami powietrznymi
212744
501920
Mielec EPML DC.WML.5101.3328.2026.6 Pozwolenie 25.06.2036
";

    let result = airport::parse_text(text, &context());

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    let station = &stations[0].station;
    assert_eq!(
        station.location,
        Some(parse_packed_coordinate("501920", "212744").expect("valid packed coordinate"))
    );
    assert_eq!(station.location_name.as_deref(), Some("Mielec EPML"));
    assert_eq!(station.channels[0].freq_tx_hz, 3_400_000);
    assert_eq!(station.channels[0].bandwidth_hz, None);
}

#[test]
fn parses_record_with_wrapped_address_after_main_line() {
    // The real UKE PDF wraps long addresses onto lines *after* the main row.
    // The trailing document/decision/date must still be read from the main
    // line, not from the address fragments that follow it.
    let text = "\
  108,300   20K0A9W  IMDX  radiodalmierz DME  do radionawigacji lotniczej  203907  522704  Nowy Dwór Mazowiecki  Lotniczy Warszawa-  DC.WML.5101.4355.2022.9  Pozwolenie  20.12.2032
                                                                                                                                                    Mazowiecki
                                                                                                                                                Modlin
";

    let result = airport::parse_text(text, &context());

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    let station = &stations[0].station;
    assert_eq!(station.callsign.as_deref(), Some("IMDX"));
    assert_eq!(
        station.permit_number.as_deref(),
        Some("DC.WML.5101.4355.2022.9")
    );
    assert_eq!(station.permit_status.as_deref(), Some("Pozwolenie"));
    assert_eq!(station.valid_to, Some(date(2032, 12, 20)));
    assert_eq!(station.status, StationStatus::Active);
    assert_eq!(
        station.location,
        Some(parse_packed_coordinate("522704", "203907").expect("valid packed coordinate"))
    );
    let address = station.location_name.as_deref().expect("address");
    assert!(address.contains("Lotniczy Warszawa-"), "address: {address}");
    assert_eq!(station.channels[0].freq_tx_hz, 108_300_000);
    assert_eq!(station.channels[0].valid_to, Some(date(2032, 12, 20)));
}

#[test]
fn parses_main_line_with_wrapped_date_continuation() {
    // The date-less main lines carry `do <date>` on a continuation line in the
    // date column. The main line is authoritative for the decision, but the
    // wrapped date must be consumed instead of importing Active/None.
    let text = "\
  118,440                  8,33      5K00A3EJN       UNISŁAW DISPLAY         nadawczo-odbiorcza                                             182117        531225           Unisław                                DC.WML.5103.23.2026.6       Zezwolenie
                                                                                                                  powietrznymi                                                                                                                                do 29.08.2026
  125,860                  8,33       5K00A3E        RUDNIKI DISPLAY          nadawczo-odbiorcza                                        191211        505305              Ułęż                                DC.WML.5103.9.2026.9       Zezwolenie           do
                                                                                                                     powietrznymi                                                                                                                               01.09.2026
";

    let result = airport::parse_text(text, &context());

    assert_eq!(result.rows_read, 2);
    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let stations = stations(&result);
    assert_eq!(stations.len(), 2);
    let station = &stations[0].station;
    assert_eq!(station.callsign.as_deref(), Some("UNISŁAW DISPLAY"));
    assert_eq!(station.permit_status.as_deref(), Some("Zezwolenie"));
    assert_eq!(station.status, StationStatus::Expired);
    assert_eq!(station.valid_to, Some(date(2026, 8, 29)));
    assert_eq!(station.channels[0].valid_to, Some(date(2026, 8, 29)));

    let station = &stations[1].station;
    assert_eq!(station.callsign.as_deref(), Some("RUDNIKI DISPLAY"));
    assert_eq!(station.permit_status.as_deref(), Some("Zezwolenie"));
    assert_eq!(station.status, StationStatus::Expired);
    assert_eq!(station.valid_to, Some(date(2026, 9, 1)));

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
}

#[test]
fn parses_wrapped_changing_decision_around_main_line() {
    // In the real PDF the `Decyzja` / `zmieniająca` pair is split into the
    // decision column above and below the main row when it wraps.
    let text = "\
118,025 25 5K00A3EJN PREV TOWER nadawczo-odbiorcza wieża mobilna 205600 532905 Olsztyn DZC.WML.5101.508.2017.2 Pozwolenie 12.04.2027
                                                                                                                  Warszawa Okęcie                                      Decyzja
  110,300                              A8XXF             WA           radiolatarnia kierunku ILS   do radionawigacji lotniczej     205802         520957           Warszawa                                 DC.WML.5101.5076.2023.5                      30.08.2033
                                                                                                                                                     im. Fryderyka                                   zmieniająca
";

    let result = airport::parse_text(text, &context());

    assert_eq!(result.rows_read, 2);
    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let stations = stations(&result);
    assert_eq!(stations.len(), 2);
    let station = &stations[1].station;
    assert_eq!(station.callsign.as_deref(), Some("WA"));
    assert_eq!(
        station.permit_status.as_deref(),
        Some("Decyzja zmieniająca")
    );
    assert_eq!(station.valid_to, Some(date(2033, 8, 30)));
    assert_eq!(station.status, StationStatus::Active);
}

#[test]
fn parses_wrapped_operator_change_decision_around_main_line() {
    // `Zmiana operatora` wraps the same way in the 131,725 MHz rows.
    let text = "\
118,025 25 5K00A3EJN PREV TOWER nadawczo-odbiorcza wieża mobilna 205600 532905 Olsztyn DZC.WML.5101.508.2017.2 Pozwolenie 12.04.2027
                                                                                                                                                                                                                                         Zmiana
  131,725                   25          A2D              WAW1               nadawczo-odbiorcza                                       n/d            n/d                     Warszawa, Al. Krakowska 106                                 DC.WML.5101.1442.2021.7                     19.07.2031
                                                                                                                                                                                                                                        operatora
";

    let result = airport::parse_text(text, &context());

    assert_eq!(result.rows_read, 2);
    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let stations = stations(&result);
    assert_eq!(stations.len(), 2);
    let station = &stations[1].station;
    assert_eq!(station.callsign.as_deref(), Some("WAW1"));
    assert_eq!(station.permit_status.as_deref(), Some("Zmiana operatora"));
    assert_eq!(station.valid_to, Some(date(2031, 7, 19)));
    assert_eq!(station.status, StationStatus::Active);
}

#[test]
fn drops_bare_page_number_after_complete_record() {
    let text = "\
118,025 25 5K00A3EJN MAZURY TOWER nadawczo-odbiorcza wieża mobilna 205600 532905 Olsztyn-Mazury DZC.WML.5101.508.2017.2 Pozwolenie 12.04.2027
1
";

    let result = airport::parse_text(text, &context());

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    assert_eq!(
        stations[0].station.callsign.as_deref(),
        Some("MAZURY TOWER")
    );
    assert_eq!(stations[0].station.channels[0].bandwidth_hz, Some(25_000));
}

#[test]
fn errors_when_archive_has_no_airport_document() {
    let ctx = context();
    let archive = archive_with("airport_layout.csv", Bytes::from_static(b"a,b,c\n"), &ctx);

    let error = airport::parse(&archive, &ctx).expect_err("missing PDF/text must fail");

    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };
    assert!(
        message.contains("airport_layout.csv"),
        "error must list the archive entries: {message}"
    );
}

#[test]
fn bbox_parses_wrapped_callsign_station_type_address_and_date() {
    let ctx = context();
    let mut words = bbox_header(1);
    words.extend(bbox_row(
        1,
        112.0,
        &[
            (BBOX_COLUMN_CALLSIGN, "BALTIC POWER"),
            (BBOX_COLUMN_STATION_TYPE, "nadawczo-odbiorcza"),
            (BBOX_COLUMN_ADDRESS, "Łódź,"),
            (BBOX_COLUMN_VALID_TO, "do"),
        ],
    ));
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "118,025"),
            (BBOX_COLUMN_BANDWIDTH, "25"),
            (BBOX_COLUMN_EMISSION, "5K00A3EJN"),
            (BBOX_COLUMN_CALLSIGN, "WEST"),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_LONGITUDE, "205600"),
            (BBOX_COLUMN_LATITUDE, "532905"),
            (BBOX_COLUMN_DOCUMENT, "DZC.WML.5101.508.2017.2"),
            (BBOX_COLUMN_DECISION, "Zezwolenie"),
        ],
    ));
    words.extend(bbox_row(
        1,
        128.0,
        &[
            (BBOX_COLUMN_CALLSIGN, "RADIO"),
            (BBOX_COLUMN_STATION_TYPE, "zdalnie sterowana"),
            (BBOX_COLUMN_ADDRESS, "Port Lotniczy"),
            (BBOX_COLUMN_VALID_TO, "29.08.2026"),
        ],
    ));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    let station = &stations[0].station;
    assert_eq!(station.callsign.as_deref(), Some("BALTIC POWER WEST RADIO"));
    assert_eq!(
        station.station_name.as_deref(),
        Some("BALTIC POWER WEST RADIO")
    );
    assert_eq!(
        station.location_name.as_deref(),
        Some("Łódź, Port Lotniczy"),
        "leading and trailing address fragments must join"
    );
    assert_eq!(station.permit_number.as_deref(), Some(MAZURY_DOCUMENT));
    assert_eq!(station.permit_status.as_deref(), Some("Zezwolenie"));
    assert_eq!(station.valid_to, Some(date(2026, 8, 29)));
    assert_eq!(station.status, StationStatus::Expired);

    let stations_json = &stations[0].sources[0].raw;
    assert_eq!(stations_json["source"], "bbox");
    assert_eq!(
        stations_json["cells"]["station_type"],
        "nadawczo-odbiorcza zdalnie sterowana"
    );
    assert_eq!(
        stations_json["cells"]["callsign"],
        "BALTIC POWER WEST RADIO"
    );
}

#[test]
fn bbox_main_line_address_wins_over_continuations() {
    let ctx = context();
    let mut words = bbox_header(1);
    words.extend(bbox_row(
        1,
        112.0,
        &[(BBOX_COLUMN_ADDRESS, "Port Lotniczy")],
    ));
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "118,025"),
            (BBOX_COLUMN_CALLSIGN, "MIELEC TEST"),
            (BBOX_COLUMN_STATION_TYPE, "nadawczo-odbiorcza"),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_LONGITUDE, "212744"),
            (BBOX_COLUMN_LATITUDE, "501920"),
            (BBOX_COLUMN_ADDRESS, "Mielec"),
            (BBOX_COLUMN_DOCUMENT, MIELEC_DOCUMENT),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "25.06.2036"),
        ],
    ));
    words.extend(bbox_row(1, 128.0, &[(BBOX_COLUMN_ADDRESS, "Łódź")]));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    assert_eq!(
        stations(&result)[0].station.location_name.as_deref(),
        Some("Mielec"),
        "a non-empty main-line address is authoritative"
    );
    let fragments = stations(&result)[0].sources[0].raw["cells"]["address_fragments"]
        .as_array()
        .expect("address fragments are preserved in raw cells");
    assert!(
        fragments
            .iter()
            .any(|fragment| fragment.as_str() == Some("Port Lotniczy")),
        "wrapped leading address is still auditable: {fragments:?}"
    );
    assert!(
        fragments
            .iter()
            .any(|fragment| fragment.as_str() == Some("Łódź")),
        "wrapped trailing address is still auditable: {fragments:?}"
    );
}

#[test]
fn bbox_imports_records_without_callsign_or_station_type() {
    let ctx = context();
    let mut words = bbox_header(1);
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "118,025"),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_LONGITUDE, "205600"),
            (BBOX_COLUMN_LATITUDE, "532905"),
            (BBOX_COLUMN_ADDRESS, "Olsztyn"),
            (BBOX_COLUMN_DOCUMENT, "DZC.WML.5101.508.2017.2"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));
    words.extend(bbox_row(
        1,
        140.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "118,050"),
            (BBOX_COLUMN_PURPOSE, "do radionawigacji lotniczej"),
            (BBOX_COLUMN_LONGITUDE, "205600"),
            (BBOX_COLUMN_LATITUDE, "532905"),
            (BBOX_COLUMN_DOCUMENT, "DZC.WML.5101.508.2017.3"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_read, 2);
    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let stations = stations(&result);
    assert_eq!(stations.len(), 2);

    let first = &stations[0].station;
    assert_eq!(first.callsign, None);
    assert_eq!(first.station_name.as_deref(), Some("Olsztyn"));
    assert_eq!(first.location_name.as_deref(), Some("Olsztyn"));

    let second = &stations[1].station;
    assert_eq!(second.callsign, None);
    assert_eq!(
        second.station_name.as_deref(),
        Some("do radionawigacji lotniczej")
    );

    assert_eq!(result.issues.len(), 4);
    assert!(
        result
            .issues
            .iter()
            .all(|issue| issue.severity == IssueSeverity::Warning
                && (issue.message.contains("missing callsign")
                    || issue.message.contains("missing station type"))),
        "issues: {:?}",
        result.issues
    );
}

#[test]
fn bbox_skips_record_without_identifying_fields() {
    let ctx = context();
    let mut words = bbox_header(1);
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "118,025"),
            (BBOX_COLUMN_LONGITUDE, "205600"),
            (BBOX_COLUMN_LATITUDE, "532905"),
            (BBOX_COLUMN_DOCUMENT, "DZC.WML.5101.508.2017.2"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 1);
    assert!(stations(&result).is_empty());
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Skipped);
    assert!(
        result.issues[0].message.contains("missing callsign"),
        "unexpected issue: {}",
        result.issues[0].message
    );
}

#[test]
fn bbox_skips_page_number_footer() {
    let ctx = context();
    let mut words = bbox_header(1);
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "118,025"),
            (BBOX_COLUMN_CALLSIGN, "MAZURY TOWER"),
            (BBOX_COLUMN_STATION_TYPE, "nadawczo-odbiorcza"),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_LONGITUDE, "205600"),
            (BBOX_COLUMN_LATITUDE, "532905"),
            (BBOX_COLUMN_ADDRESS, "Olsztyn"),
            (BBOX_COLUMN_DOCUMENT, MAZURY_DOCUMENT),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));
    words.extend(bbox_row(1, 300.0, &[(BBOX_COLUMN_VALID_TO, "1")]));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    assert!(result.issues.is_empty(), "issues: {:?}", result.issues);
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    assert_eq!(
        stations[0].sources[0].raw["cells"]["valid_to"], "12.04.2027",
        "the bare footer page number must not be appended"
    );
}

#[test]
fn bbox_reuses_header_and_carries_leading_address_across_page_boundary() {
    let ctx = context();
    let mut words = bbox_header(1);
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "118,025"),
            (BBOX_COLUMN_CALLSIGN, "PAGE ONE"),
            (BBOX_COLUMN_STATION_TYPE, "nadawczo-odbiorcza"),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_LONGITUDE, "205600"),
            (BBOX_COLUMN_LATITUDE, "532905"),
            (BBOX_COLUMN_DOCUMENT, "DZC.WML.5101.508.2017.2"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));
    // Page two has no repeated header; its leading address belongs to the
    // first page's record, whose main-line address is blank.
    words.extend(bbox_row(
        2,
        100.0,
        &[(BBOX_COLUMN_ADDRESS, "Port Lotniczy")],
    ));
    words.extend(bbox_row(
        2,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "118,050"),
            (BBOX_COLUMN_CALLSIGN, "PAGE TWO"),
            (BBOX_COLUMN_STATION_TYPE, "nadawczo-odbiorcza"),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_LONGITUDE, "205600"),
            (BBOX_COLUMN_LATITUDE, "532905"),
            (BBOX_COLUMN_ADDRESS, "Mielec"),
            (BBOX_COLUMN_DOCUMENT, "DZC.WML.5101.508.2017.3"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_read, 2);
    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let stations = stations(&result);
    assert_eq!(stations.len(), 2);
    assert_eq!(
        stations[0].station.location_name.as_deref(),
        Some("Port Lotniczy")
    );
    assert_eq!(stations[1].station.location_name.as_deref(), Some("Mielec"));
}

#[test]
fn bbox_repairs_purpose_overflow_from_adjacent_columns() {
    let ctx = context();
    let mut words = bbox_header(1);
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "118,025"),
            (BBOX_COLUMN_CALLSIGN, "TEST TOWER"),
            (BBOX_COLUMN_STATION_TYPE, "nadawczo-odbiorcza zdalnie"),
            (BBOX_COLUMN_PURPOSE, "łączności ze statkami"),
            (BBOX_COLUMN_LONGITUDE, "205600"),
            (BBOX_COLUMN_LATITUDE, "532905"),
            (BBOX_COLUMN_DOCUMENT, "DZC.WML.5101.508.2017.2"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));
    // `do` overflows left into the station-type column; `powietrznymi`
    // overflows right into the longitude column.
    words.push(bbox_word(1, "do", 330.0, 120.0));
    words.push(bbox_word(1, "powietrznymi", 430.0, 120.0));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    let station = &stations[0].station;
    assert_eq!(
        stations[0].sources[0].raw["station_type"],
        "nadawczo-odbiorcza zdalnie"
    );
    assert_eq!(
        stations[0].sources[0].raw["purpose"],
        "do łączności ze statkami powietrznymi"
    );
    assert_eq!(
        stations[0].sources[0].raw["cells"]["station_type"], "nadawczo-odbiorcza zdalnie do",
        "raw cells keep the reconstructed provenance before repair"
    );
    assert!(station.location.is_some());
}

#[test]
fn bbox_parses_hemisphere_coordinates_with_overflowing_seconds() {
    let ctx = context();
    let mut words = bbox_header(1);
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "1030,000"),
            (BBOX_COLUMN_STATION_TYPE, "system MLAT/ADS-B"),
            (BBOX_COLUMN_PURPOSE, "do radionawigacji lotniczej"),
            (BBOX_COLUMN_LONGITUDE, "20E3930"),
            (BBOX_COLUMN_LATITUDE, "52N2672"),
            (BBOX_COLUMN_ADDRESS, "Nowy Dwór Mazowiecki"),
            (BBOX_COLUMN_DOCUMENT, "DC.WLA.5101.855.2026.2"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "28.10.2036"),
        ],
    ));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let stations = stations(&result);
    let station = &stations[0].station;
    let location = station.location.expect("hemisphere coordinates parse");
    assert!((location.lon() - 20.6583).abs() < 1e-4);
    assert!((location.lat() - 52.4533).abs() < 1e-4);
    assert_eq!(station.location_precision, LocationPrecision::PackedDms);
}

#[test]
fn bbox_invalid_date_warns_and_imports_active() {
    let ctx = context();
    let mut words = bbox_header(1);
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "1030,000"),
            (BBOX_COLUMN_CALLSIGN, "TEST"),
            (BBOX_COLUMN_STATION_TYPE, "system MLAT/ADS-B"),
            (BBOX_COLUMN_PURPOSE, "do radionawigacji lotniczej"),
            (BBOX_COLUMN_LONGITUDE, "205802"),
            (BBOX_COLUMN_LATITUDE, "520957"),
            (BBOX_COLUMN_ADDRESS, "Warszawa"),
            (BBOX_COLUMN_DOCUMENT, "DC.WLA.5101.855.2026.2"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "28.10.20236"),
        ],
    ));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let stations = stations(&result);
    assert_eq!(stations[0].station.valid_to, None);
    assert_eq!(stations[0].station.status, StationStatus::Active);
    assert_eq!(result.issues.len(), 1);
    assert!(result.issues[0].severity == IssueSeverity::Warning);
    assert!(
        result.issues[0].message.contains("invalid valid-to date"),
        "unexpected issue: {}",
        result.issues[0].message
    );
}

#[test]
fn drops_page_number_after_wrapped_zmiana_operatora() {
    // Adapted from the `Zmiana operatora` rows: the decision wraps around the
    // main line and a bare page number follows. `record_is_complete` must
    // recognize the pair through DECISION_PAIRS and drop the footer.
    let text = "\
118,025 25 5K00A3EJN WARSZAWA TOWER nadawczo-odbiorcza wieża mobilna 205802 520957 Warszawa DC.WML.5101.1.2020.1
                                                                                                  Zmiana
                                                                                                  operatora
1
";

    let result = airport::parse_text(text, &context());

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    assert_eq!(
        stations[0].station.permit_status.as_deref(),
        Some("Zmiana operatora")
    );
    let raw_record = stations[0].sources[0].raw["record"]
        .as_str()
        .expect("raw record string");
    assert!(
        raw_record.ends_with("operatora"),
        "page number must not be appended: {raw_record}"
    );
    assert_eq!(result.issues.len(), 1);
    assert!(result.issues[0].message.contains("valid-to"));
}

#[test]
fn bbox_accepts_four_digit_and_bare_integer_frequencies() {
    let ctx = context();
    let mut words = bbox_header(1);
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "1030,000"),
            (BBOX_COLUMN_CALLSIGN, "RADAR ONE"),
            (BBOX_COLUMN_STATION_TYPE, "radar pierwotny"),
            (BBOX_COLUMN_PURPOSE, "do radiolokacji lotniczej"),
            (BBOX_COLUMN_LONGITUDE, "205802"),
            (BBOX_COLUMN_LATITUDE, "520957"),
            (BBOX_COLUMN_ADDRESS, "Warszawa"),
            (BBOX_COLUMN_DOCUMENT, "DC.WLA.5101.1.2026.1"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));
    words.extend(bbox_row(
        1,
        140.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "2740"),
            (BBOX_COLUMN_BANDWIDTH, "145"),
            (BBOX_COLUMN_CALLSIGN, "RADAR TWO"),
            (BBOX_COLUMN_STATION_TYPE, "radar pierwotny"),
            (BBOX_COLUMN_PURPOSE, "do radionawigacji lotniczej"),
            (BBOX_COLUMN_LONGITUDE, "182739"),
            (BBOX_COLUMN_LATITUDE, "542258"),
            (BBOX_COLUMN_ADDRESS, "Gdańsk"),
            (BBOX_COLUMN_DOCUMENT, "DC.WLA.5101.2.2026.1"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_read, 2);
    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let stations = stations(&result);
    assert_eq!(stations.len(), 2);
    assert_eq!(stations[0].station.channels[0].freq_tx_hz, 1_030_000_000);
    assert_eq!(stations[1].station.channels[0].freq_tx_hz, 2_740_000_000);
    assert_eq!(
        stations[1].station.channels[0].bandwidth_hz,
        Some(145_000),
        "a bare four-digit frequency is not a wrapped channel width"
    );
}

#[test]
fn bbox_normalizes_no_data_callsign_to_none() {
    let ctx = context();
    let mut words = bbox_header(1);
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "329,600"),
            (BBOX_COLUMN_CALLSIGN, "-"),
            (
                BBOX_COLUMN_STATION_TYPE,
                "radiolatarnia ścieżki schodzenia ILS",
            ),
            (BBOX_COLUMN_PURPOSE, "do radionawigacji lotniczej"),
            (BBOX_COLUMN_LONGITUDE, "145408"),
            (BBOX_COLUMN_LATITUDE, "533505"),
            (BBOX_COLUMN_ADDRESS, "Glewice"),
            (BBOX_COLUMN_DOCUMENT, "DC.WML.5101.5581.2024.7"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "16.10.2034"),
        ],
    ));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let stations = stations(&result);
    let station = &stations[0].station;
    assert_eq!(station.callsign, None);
    assert_eq!(
        station.station_name.as_deref(),
        Some("radiolatarnia ścieżki schodzenia ILS"),
        "the station type is the fallback name"
    );
    assert_eq!(
        stations[0].sources[0].raw["cells"]["callsign"], "-",
        "the published marker stays in raw cells"
    );
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
    assert!(
        result.issues[0].message.contains("missing callsign"),
        "unexpected issue: {}",
        result.issues[0].message
    );
}

#[test]
fn bbox_missing_decision_warns_without_permit_status() {
    let ctx = context();
    let mut words = bbox_header(1);
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "118,025"),
            (BBOX_COLUMN_CALLSIGN, "NO DECISION"),
            (BBOX_COLUMN_STATION_TYPE, "nadawczo-odbiorcza"),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_LONGITUDE, "205600"),
            (BBOX_COLUMN_LATITUDE, "532905"),
            (BBOX_COLUMN_ADDRESS, "Olsztyn"),
            (BBOX_COLUMN_DOCUMENT, "DZC.WML.5101.508.2017.2"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let station = &stations(&result)[0].station;
    assert_eq!(station.permit_status, None);
    assert_eq!(station.valid_to, Some(date(2027, 4, 12)));
    assert_eq!(result.issues.len(), 1);
    assert!(result.issues[0].message.contains("decision"));
}

#[test]
fn bbox_no_data_and_missing_coordinates_warn() {
    let ctx = context();
    let mut words = bbox_header(1);
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "118,025"),
            (BBOX_COLUMN_CALLSIGN, "NO DATA"),
            (BBOX_COLUMN_STATION_TYPE, "nadawczo-odbiorcza"),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_LONGITUDE, "n/d"),
            (BBOX_COLUMN_LATITUDE, "n/d"),
            (BBOX_COLUMN_ADDRESS, "Olsztyn"),
            (BBOX_COLUMN_DOCUMENT, "DZC.WML.5101.508.2017.2"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));
    words.extend(bbox_row(
        1,
        140.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "118,050"),
            (BBOX_COLUMN_CALLSIGN, "NO COORDS"),
            (BBOX_COLUMN_STATION_TYPE, "nadawczo-odbiorcza"),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_ADDRESS, "Mielec"),
            (BBOX_COLUMN_DOCUMENT, "DZC.WML.5101.508.2017.3"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let stations = stations(&result);
    for station in stations {
        assert_eq!(station.station.location, None);
        assert_eq!(
            station.station.location_precision,
            LocationPrecision::Unknown
        );
    }
    assert_eq!(result.issues.len(), 2);
    assert!(
        result
            .issues
            .iter()
            .all(|issue| issue.message.contains("missing packed DMS coordinates")),
        "issues: {:?}",
        result.issues
    );
}

#[test]
fn bbox_page_25_leading_info_belongs_to_next_record() {
    let ctx = context();
    let mut words = bbox_header(1);
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "128,805"),
            (BBOX_COLUMN_CALLSIGN, "PECICE"),
            (BBOX_COLUMN_STATION_TYPE, "nadawczo-odbiorcza"),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_LONGITUDE, "205843"),
            (BBOX_COLUMN_LATITUDE, "520833"),
            (BBOX_COLUMN_ADDRESS, "Pęcice"),
            (BBOX_COLUMN_DOCUMENT, "DC.WML.5101.1.2026.1"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));
    words.extend(bbox_header(2));
    words.extend(bbox_row(2, 100.0, &[(BBOX_COLUMN_INFO, "Port Lotniczy")]));
    words.extend(bbox_row(
        2,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "128,925"),
            (BBOX_COLUMN_CALLSIGN, "WROCLAW"),
            (BBOX_COLUMN_STATION_TYPE, "nadawczo-odbiorcza"),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_LONGITUDE, "165309"),
            (BBOX_COLUMN_LATITUDE, "510610"),
            (BBOX_COLUMN_ADDRESS, "Wrocław"),
            (BBOX_COLUMN_INFO, "Wrocław-"),
            (BBOX_COLUMN_DOCUMENT, "DC.WML.5101.2.2026.1"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let stations = stations(&result);
    assert_eq!(stations.len(), 2);
    assert_eq!(stations[0].sources[0].raw["info"], serde_json::Value::Null);
    assert_eq!(stations[1].sources[0].raw["info"], "Port Lotniczy Wrocław-");
}

#[test]
fn bbox_page_26_leading_info_is_not_attached_to_wrapped_previous_info() {
    let ctx = context();
    let mut words = bbox_header(1);
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "129,805"),
            (BBOX_COLUMN_CALLSIGN, "SUWALKI"),
            (BBOX_COLUMN_STATION_TYPE, "nadawczo-odbiorcza"),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_LONGITUDE, "225650"),
            (BBOX_COLUMN_LATITUDE, "540508"),
            (BBOX_COLUMN_ADDRESS, "Suwałki"),
            (BBOX_COLUMN_DOCUMENT, "DC.WML.5101.3.2026.1"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));
    words.extend(bbox_row(
        1,
        128.0,
        &[(BBOX_COLUMN_INFO, "Lotnisko Suwałki, ul. WOJCZYŃSKIEGO 2A")],
    ));
    words.extend(bbox_header(2));
    words.extend(bbox_row(
        2,
        100.0,
        &[(BBOX_COLUMN_INFO, "Lotnicze Pogotowie")],
    ));
    words.extend(bbox_row(
        2,
        108.0,
        &[(BBOX_COLUMN_INFO, "Ratunkowe Filia w")],
    ));
    words.extend(bbox_row(
        2,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "129,805"),
            (BBOX_COLUMN_CALLSIGN, "LUBLIN"),
            (BBOX_COLUMN_STATION_TYPE, "nadawczo-odbiorcza"),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_LONGITUDE, "223558"),
            (BBOX_COLUMN_LATITUDE, "511515"),
            (BBOX_COLUMN_ADDRESS, "Lublin"),
            (BBOX_COLUMN_DOCUMENT, "DC.WML.5101.4.2026.1"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let stations = stations(&result);
    assert_eq!(stations.len(), 2);
    assert_eq!(
        stations[0].sources[0].raw["info"],
        "Lotnisko Suwałki, ul. WOJCZYŃSKIEGO 2A"
    );
    assert!(
        !stations[0].sources[0].raw["info"]
            .as_str()
            .unwrap_or_default()
            .contains("Lotnicze Pogotowie"),
        "leading info must not be appended to the previous record"
    );
    assert_eq!(
        stations[1].sources[0].raw["info"],
        "Lotnicze Pogotowie Ratunkowe Filia w"
    );
}

#[test]
fn bbox_page_32_leading_info_belongs_to_next_record() {
    let ctx = context();
    let mut words = bbox_header(1);
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "131,825"),
            (BBOX_COLUMN_CALLSIGN, "PYRZOWICE"),
            (
                BBOX_COLUMN_STATION_TYPE,
                "nadawczo-odbiorcza transmisja cyfrowa",
            ),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_LONGITUDE, "190448"),
            (BBOX_COLUMN_LATITUDE, "502827"),
            (BBOX_COLUMN_ADDRESS, "Pyrzowice"),
            (BBOX_COLUMN_DOCUMENT, "DC.WML.5101.5.2026.1"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));
    words.extend(bbox_row(
        1,
        128.0,
        &[(
            BBOX_COLUMN_INFO,
            "Międzynarodowy Port Lotniczy Katowice w Pyrzowicach",
        )],
    ));
    words.extend(bbox_header(2));
    words.extend(bbox_row(2, 100.0, &[(BBOX_COLUMN_INFO, "Port Lotniczy")]));
    words.extend(bbox_row(
        2,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "131,825"),
            (BBOX_COLUMN_CALLSIGN, "WROCLAW"),
            (
                BBOX_COLUMN_STATION_TYPE,
                "nadawczo-odbiorcza transmisja cyfrowa",
            ),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_LONGITUDE, "165309"),
            (BBOX_COLUMN_LATITUDE, "510610"),
            (BBOX_COLUMN_ADDRESS, "Wrocław"),
            (BBOX_COLUMN_INFO, "Wrocław- Strachowice"),
            (BBOX_COLUMN_DOCUMENT, "DC.WML.5101.6.2026.1"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let stations = stations(&result);
    assert_eq!(stations.len(), 2);
    assert_eq!(
        stations[0].sources[0].raw["info"],
        "Międzynarodowy Port Lotniczy Katowice w Pyrzowicach"
    );
    assert_eq!(
        stations[1].sources[0].raw["info"],
        "Port Lotniczy Wrocław- Strachowice"
    );
}

#[test]
fn bbox_handles_header_label_gaps_beyond_cluster_threshold() {
    let ctx = context();
    let mut words = bbox_header(1);
    for word in &mut words {
        if word.text == "Ważna" {
            word.x_min = 740.0;
            word.x_max = 748.0;
        } else if word.text == "do" {
            word.x_min = 760.0;
            word.x_max = 768.0;
        }
    }
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "118,025"),
            (BBOX_COLUMN_CALLSIGN, "WIDE HEADER"),
            (BBOX_COLUMN_STATION_TYPE, "nadawczo-odbiorcza"),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_LONGITUDE, "205600"),
            (BBOX_COLUMN_LATITUDE, "532905"),
            (BBOX_COLUMN_ADDRESS, "Olsztyn"),
            (BBOX_COLUMN_DOCUMENT, "DZC.WML.5101.508.2017.2"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    assert_eq!(
        stations(&result)[0].station.valid_to,
        Some(date(2027, 4, 12))
    );
}

#[test]
fn bbox_skips_cover_page_before_first_table_header() {
    let ctx = context();
    let mut words = vec![
        bbox_word(1, "WYKAZ", 75.0, 20.0),
        bbox_word(1, "POZWOLEŃ", 111.0, 20.0),
        bbox_word(1, "STACJE", 227.0, 20.0),
    ];
    words.extend(bbox_header(2));
    words.extend(bbox_row(
        2,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "118,025"),
            (BBOX_COLUMN_CALLSIGN, "COVER PAGE"),
            (BBOX_COLUMN_STATION_TYPE, "nadawczo-odbiorcza"),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_LONGITUDE, "205600"),
            (BBOX_COLUMN_LATITUDE, "532905"),
            (BBOX_COLUMN_ADDRESS, "Olsztyn"),
            (BBOX_COLUMN_DOCUMENT, "DZC.WML.5101.508.2017.2"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    assert_eq!(stations(&result).len(), 1);
}

#[test]
fn text_path_accepts_four_digit_and_bare_frequency_rows() {
    let text = "\
1030,000 V1DBN RADAR ONE nadawczo-odbiorcza do radiolokacji lotniczej 205802 520957 Warszawa DC.WML.5101.1.2026.1 Pozwolenie 12.04.2027
2740 145 P0N RADAR TWO nadawczo-odbiorcza do radionawigacji lotniczej 182739 542258 Gdańsk DC.WML.5101.2.2026.1 Pozwolenie 12.04.2027
";

    let result = airport::parse_text(text, &context());

    assert_eq!(result.rows_read, 2);
    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let stations = stations(&result);
    assert_eq!(stations.len(), 2);
    assert_eq!(stations[0].station.channels[0].freq_tx_hz, 1_030_000_000);
    assert_eq!(stations[1].station.channels[0].freq_tx_hz, 2_740_000_000);
}

#[test]
fn bbox_long_callsign_moves_to_station_name() {
    let ctx = context();
    let callsign = "WARSZAWA RADAR / WARSZAWA KONTROLA";
    assert!(callsign.chars().count() > 30);

    let mut words = bbox_header(1);
    words.extend(bbox_row(
        1,
        120.0,
        &[
            (BBOX_COLUMN_FREQUENCY, "118,025"),
            (BBOX_COLUMN_CALLSIGN, callsign),
            (BBOX_COLUMN_STATION_TYPE, "nadawczo-odbiorcza"),
            (BBOX_COLUMN_PURPOSE, "do łączności ze statkami powietrznymi"),
            (BBOX_COLUMN_LONGITUDE, "205600"),
            (BBOX_COLUMN_LATITUDE, "532905"),
            (BBOX_COLUMN_ADDRESS, "Warszawa"),
            (BBOX_COLUMN_DOCUMENT, "DZC.WML.5101.508.2017.2"),
            (BBOX_COLUMN_DECISION, "Pozwolenie"),
            (BBOX_COLUMN_VALID_TO, "12.04.2027"),
        ],
    ));

    let result = parse_bbox(&words, &ctx);

    assert_eq!(result.rows_skipped, 0, "issues: {:?}", result.issues);
    let stations = stations(&result);
    let station = &stations[0].station;
    assert!(station.callsign.is_none());
    assert_eq!(station.station_name.as_deref(), Some(callsign));
    assert!(station.station_name.as_ref().unwrap().chars().count() <= 255);
    assert_eq!(stations[0].sources[0].raw["cells"]["callsign"], callsign);
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
    assert!(
        result.issues[0]
            .message
            .contains("over the 30 character schema limit"),
        "unexpected issue: {}",
        result.issues[0].message
    );
}
