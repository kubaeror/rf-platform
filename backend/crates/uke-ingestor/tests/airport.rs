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
use uke_ingestor::sources::airport;
use uke_ingestor::{IngestError, Source};

const FIXTURE: &str = include_str!("fixtures/airport/airport_layout.txt");

const MIELEC_DOCUMENT: &str = "DC.WML.5101.3328.2026.6";
const MAZURY_DOCUMENT: &str = "DZC.WML.5101.508.2017.2";
const KRAKOW_DOCUMENT: &str = "DC.WML.5101.1610.2020.6";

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
fn parses_date_less_main_line_with_wrapped_continuations() {
    // The six date-less rows in the real PDF carry their date on a later
    // line. The main line is authoritative: the station is imported active
    // and the wrapped date must not be mistaken for the valid-to date.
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
    assert_eq!(station.status, StationStatus::Active);
    assert_eq!(station.valid_to, None);
    assert_eq!(station.channels[0].valid_to, None);

    let station = &stations[1].station;
    assert_eq!(station.callsign.as_deref(), Some("RUDNIKI DISPLAY"));
    assert_eq!(station.permit_status.as_deref(), Some("Zezwolenie"));
    assert_eq!(station.status, StationStatus::Active);
    assert_eq!(station.valid_to, None);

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
