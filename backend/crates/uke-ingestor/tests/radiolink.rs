//! Radiolink snapshot parser tests.
//!
//! The synthetic fixtures are generated in memory so most tests stay hermetic:
//! a ZIP with one XLSX workbook that uses the real 18-column radiolink headers
//! and sheet name. `fixtures/radiolink_28.zip` is a sanitized real 28-column
//! workbook from the dane.gov.pl export; see `parses_real_28_column_workbook`.

use std::io::{Cursor, Read, Write};

use bytes::Bytes;
use chrono::{Datelike, NaiveDate, TimeZone, Utc};
use core_models::coords::{Coordinate, parse_latitude_dms, parse_longitude_dms};
use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, Polarization, SourceType, StationKind,
    StationStatus,
};
use core_models::geo::{haversine_km, initial_bearing_deg};
use core_models::keys::{business_key, canonical_link_endpoints, link_group_key, station_row_hash};
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
use serde_json::json;
use uke_ingestor::archive::RawArchive;
use uke_ingestor::common::read_xlsx_table_named;
use uke_ingestor::dane::Snapshot;
use uke_ingestor::drafts::{ParseContext, ParsedData, StationAccumulator};
use uke_ingestor::sources::radiolink;
use uke_ingestor::{IngestError, Source};

const SHEET: &str = "wykaz_pozwolen_na_strone_intern";

const HEADERS: [&str; 18] = [
    "Dl_geo_Tx",
    "Sz_geo_Tx",
    "Miejscowość Tx",
    "Dl_geo_Rx",
    "Sz_geo_Rx",
    "Miejscowość Rx",
    "f [GHz]",
    "Nr_kan",
    "Szer_kan [MHz]",
    "Polaryzacja",
    "EIRP [dBm]",
    "H_ant_Tx [m npt]",
    "H_ant_Rx [m npt]",
    "Operator",
    "Nr_pozw/dec",
    "Rodz_dec",
    "Data_wydania",
    "Data_ważn_pozw/dec",
];

// Two sites near Gdańsk: A is canonically lower than B.
const A_LAT: &str = "54N20'45.3''";
const A_LON: &str = "18E43'49.2''";
const B_LAT: &str = "54N21'10.0''";
const B_LON: &str = "18E44'00.0''";
const A_CITY: &str = "Gdańsk";
const B_CITY: &str = "Sopot";

// Two sites for the unrelated permit: C is canonically lower than D.
const C_LAT: &str = "50N03'40.0''";
const C_LON: &str = "19E56'10.0''";
const D_LAT: &str = "52N13'45.0''";
const D_LON: &str = "21E00'30.0''";
const C_CITY: &str = "Kraków";
const D_CITY: &str = "Warszawa";

const PERMIT_AB: &str = "4071.2019.5";
const PERMIT_CD: &str = "4072.2019.5";

#[derive(Clone)]
struct Row {
    permit: &'static str,
    lon_tx: &'static str,
    lat_tx: &'static str,
    city_tx: &'static str,
    lon_rx: &'static str,
    lat_rx: &'static str,
    city_rx: &'static str,
    freq_ghz: f64,
    channel_no: &'static str,
    bandwidth_mhz: f64,
    polarization: &'static str,
    eirp_dbm: f64,
    antenna_tx: f64,
    antenna_rx: f64,
    operator: &'static str,
    permit_status: &'static str,
    valid_from: NaiveDate,
    valid_to: NaiveDate,
}

fn ab_row(freq_ghz: f64, channel_no: &'static str) -> Row {
    Row {
        permit: PERMIT_AB,
        lon_tx: A_LON,
        lat_tx: A_LAT,
        city_tx: A_CITY,
        lon_rx: B_LON,
        lat_rx: B_LAT,
        city_rx: B_CITY,
        freq_ghz,
        channel_no,
        bandwidth_mhz: 3.5,
        polarization: "V",
        eirp_dbm: 55.0,
        antenna_tx: 15.0,
        antenna_rx: 15.0,
        operator: "Operator AB",
        permit_status: "Pozwolenie",
        valid_from: date(2019, 5, 15),
        valid_to: date(2029, 5, 15),
    }
}

fn ba_row(freq_ghz: f64, channel_no: &'static str) -> Row {
    Row {
        permit: PERMIT_AB,
        lon_tx: B_LON,
        lat_tx: B_LAT,
        city_tx: B_CITY,
        lon_rx: A_LON,
        lat_rx: A_LAT,
        city_rx: A_CITY,
        ..ab_row(freq_ghz, channel_no)
    }
}

fn cd_row() -> Row {
    Row {
        permit: PERMIT_CD,
        lon_tx: C_LON,
        lat_tx: C_LAT,
        city_tx: C_CITY,
        lon_rx: D_LON,
        lat_rx: D_LAT,
        city_rx: D_CITY,
        freq_ghz: 12.807,
        channel_no: "2",
        bandwidth_mhz: 3.5,
        polarization: "H",
        eirp_dbm: 50.0,
        antenna_tx: 20.0,
        antenna_rx: 20.0,
        operator: "Operator CD",
        permit_status: "Pozwolenie",
        valid_from: date(2020, 2, 1),
        valid_to: date(2030, 2, 1),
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
        source: Source::Radiolink,
        dataset_id: "1066".to_string(),
        snapshot_date: snapshot_date(),
        resource_url: "https://api.dane.gov.pl/resources/400/file".to_string(),
        filename: "1066-400.zip".to_string(),
        format: "zip".to_string(),
        title: "Linie radiowe".to_string(),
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

fn coordinate(lat: &str, lon: &str) -> Coordinate {
    Coordinate::new(
        parse_latitude_dms(lat).expect("valid latitude"),
        parse_longitude_dms(lon).expect("valid longitude"),
    )
    .expect("valid coordinate")
}

fn build_xlsx(rows: &[Row]) -> Vec<u8> {
    build_workbook(&HEADERS, rows, Some(SHEET))
}

fn build_default_sheet_xlsx(rows: &[Row]) -> Vec<u8> {
    build_workbook(&HEADERS, rows, None)
}

fn build_xlsx_with_headers(headers: &[&str], rows: &[Row]) -> Vec<u8> {
    build_workbook(headers, rows, Some(SHEET))
}

fn build_workbook(headers: &[&str], rows: &[Row], sheet_name: Option<&str>) -> Vec<u8> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    if let Some(sheet_name) = sheet_name {
        sheet.set_name(sheet_name).expect("name worksheet");
    }
    let date_format = Format::new().set_num_format("yyyy-mm-dd");

    for (column, header) in headers.iter().enumerate() {
        sheet
            .write_string(0, column as u16, *header)
            .expect("write header");
    }

    for (row_index, row) in rows.iter().enumerate() {
        let row_index = (row_index + 1) as u32;
        write_cell(sheet, row_index, headers, "Dl_geo_Tx", row.lon_tx);
        write_cell(sheet, row_index, headers, "Sz_geo_Tx", row.lat_tx);
        write_cell(sheet, row_index, headers, "Miejscowość Tx", row.city_tx);
        write_cell(sheet, row_index, headers, "Dl_geo_Rx", row.lon_rx);
        write_cell(sheet, row_index, headers, "Sz_geo_Rx", row.lat_rx);
        write_cell(sheet, row_index, headers, "Miejscowość Rx", row.city_rx);
        write_number(sheet, row_index, headers, "f [GHz]", row.freq_ghz);
        write_cell(sheet, row_index, headers, "Nr_kan", row.channel_no);
        write_number(
            sheet,
            row_index,
            headers,
            "Szer_kan [MHz]",
            row.bandwidth_mhz,
        );
        write_cell(sheet, row_index, headers, "Polaryzacja", row.polarization);
        write_number(sheet, row_index, headers, "EIRP [dBm]", row.eirp_dbm);
        write_number(
            sheet,
            row_index,
            headers,
            "H_ant_Tx [m npt]",
            row.antenna_tx,
        );
        write_number(
            sheet,
            row_index,
            headers,
            "H_ant_Rx [m npt]",
            row.antenna_rx,
        );
        write_cell(sheet, row_index, headers, "Operator", row.operator);
        write_cell(sheet, row_index, headers, "Nr_pozw/dec", row.permit);
        write_cell(sheet, row_index, headers, "Rodz_dec", row.permit_status);
        write_date(
            sheet,
            row_index,
            headers,
            "Data_wydania",
            row.valid_from,
            &date_format,
        );
        write_date(
            sheet,
            row_index,
            headers,
            "Data_ważn_pozw/dec",
            row.valid_to,
            &date_format,
        );
    }

    workbook.save_to_buffer().expect("serialize workbook")
}

fn write_cell(
    sheet: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    headers: &[&str],
    header: &str,
    value: &str,
) {
    if let Some(column) = column(headers, header) {
        sheet
            .write_string(row, column, value)
            .expect("write text value");
    }
}

fn write_number(
    sheet: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    headers: &[&str],
    header: &str,
    value: f64,
) {
    if let Some(column) = column(headers, header) {
        sheet
            .write_number(row, column, value)
            .expect("write numeric value");
    }
}

fn write_date(
    sheet: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    headers: &[&str],
    header: &str,
    value: NaiveDate,
    format: &Format,
) {
    if let Some(column) = column(headers, header) {
        let excel_date =
            ExcelDateTime::from_ymd(value.year() as u16, value.month() as u8, value.day() as u8)
                .expect("valid Excel date");
        sheet
            .write_datetime_with_format(row, column, excel_date, format)
            .expect("write date value");
    }
}

fn column(headers: &[&str], header: &str) -> Option<u16> {
    headers
        .iter()
        .position(|candidate| *candidate == header)
        .map(|index| index as u16)
}

fn unrelated_xlsx() -> Vec<u8> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet
        .write_string(0, 0, "unrelated")
        .expect("write unrelated header");
    sheet
        .write_string(0, 1, "data")
        .expect("write unrelated header");
    sheet
        .write_string(0, 2, "here")
        .expect("write unrelated header");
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

fn archive(rows: &[Row]) -> Bytes {
    zip_bytes(&[("linie_radiowe_stan_na_2026-09-30.xlsx", &build_xlsx(rows))])
}

fn archive_with_headers(headers: &[&str]) -> Bytes {
    zip_bytes(&[(
        "linie_radiowe_stan_na_2026-09-30.xlsx",
        &build_xlsx_with_headers(headers, &[]),
    )])
}

fn parse_archive(
    bytes: Bytes,
    ctx: &ParseContext,
) -> Result<uke_ingestor::drafts::ParseResult, IngestError> {
    let archive = RawArchive::from_bytes(&snapshot(), bytes, u64::MAX).expect("build archive");
    radiolink::parse(&archive, ctx)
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

#[test]
fn parses_radiolink_zip_into_canonical_link_groups() {
    let result = parse_archive(
        archive(&[
            ab_row(22.1165, "1"),
            ba_row(22.1165, "1"),
            ab_row(23.1245, "1"),
            cd_row(),
        ]),
        &context(),
    )
    .expect("parse radiolink archive");

    assert_eq!(result.rows_read, 4);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let stations = stations(&result);
    assert_eq!(stations.len(), 2, "AB/BA rows must collapse into one link");

    let a = coordinate(A_LAT, A_LON);
    let b = coordinate(B_LAT, B_LON);
    let (first, second) = canonical_link_endpoints(a, b);
    let bearing = initial_bearing_deg(first, second);
    let group_key = link_group_key(Some(PERMIT_AB), a, b);

    let ab = &stations[0];
    let station = &ab.station;
    assert_eq!(station.source_type, SourceType::Radiolink);
    assert_eq!(station.source_record_id.as_deref(), Some(PERMIT_AB));
    assert_eq!(station.permit_number.as_deref(), Some(PERMIT_AB));
    assert_eq!(station.permit_status.as_deref(), Some("Pozwolenie"));
    assert_eq!(station.station_kind, StationKind::Link);
    assert_eq!(station.network_type.as_deref(), Some("PUNKT-PUNKT"));
    assert_eq!(station.station_name.as_deref(), Some("Gdańsk - Sopot"));
    assert_eq!(station.location_name.as_deref(), Some(A_CITY));
    assert_eq!(station.location, Some(first));
    assert_eq!(station.point_b_location, Some(second));
    assert_eq!(station.link_group_key.as_deref(), Some(group_key.as_str()));
    assert_eq!(station.location_precision, LocationPrecision::Exact);
    assert_eq!(station.data_quality, DataQuality::High);
    assert_eq!(
        station.occurrence_count, 3,
        "the canonical link group spans three source rows"
    );
    assert_eq!(station.callsign, None);
    assert_eq!(station.coverage_radius_km, None);
    assert_eq!(station.operator_name.as_deref(), Some("Operator AB"));
    assert_eq!(station.status, StationStatus::Active);
    assert_eq!(station.valid_from, Some(date(2019, 5, 15)));
    assert_eq!(station.valid_to, Some(date(2029, 5, 15)));
    approx(
        station.link_length_km.expect("link length"),
        haversine_km(first, second),
    );
    approx(station.link_bearing_deg.expect("link bearing"), bearing);
    assert_eq!(station.first_seen_snapshot, Some(snapshot_date()));
    assert_eq!(station.last_seen_snapshot, Some(snapshot_date()));
    assert_eq!(station.source_dataset.as_deref(), Some("1066"));
    assert_eq!(
        station.source_file.as_deref(),
        Some("linie_radiowe_stan_na_2026-09-30.xlsx")
    );
    assert_eq!(station.source_license.as_deref(), Some("CC BY 4.0"));

    assert_eq!(station.channels.len(), 2);
    let freqs: Vec<i64> = station
        .channels
        .iter()
        .map(|channel| channel.freq_tx_hz)
        .collect();
    assert_eq!(freqs, vec![22_116_500_000, 23_124_500_000]);
    for channel in &station.channels {
        assert_eq!(channel.freq_rx_hz, None);
        assert_eq!(channel.bandwidth_hz, Some(3_500_000));
        assert_eq!(channel.erp_dbw, None);
        assert_eq!(channel.eirp_dbm, Some(55.0));
        assert_eq!(channel.antenna_height_agl, Some(15.0));
        assert_eq!(channel.polarization, Some(Polarization::Vertical));
        assert_eq!(channel.channel_role, ChannelRole::Link);
        assert_eq!(channel.status, StationStatus::Active);
        assert_eq!(channel.valid_from, Some(date(2019, 5, 15)));
        assert_eq!(channel.valid_to, Some(date(2029, 5, 15)));
        assert_eq!(channel.last_seen_snapshot, Some(snapshot_date()));
        approx(channel.azimuth_deg.expect("channel azimuth"), bearing);
    }

    assert_eq!(ab.sources.len(), 3);
    for source in &ab.sources {
        assert_eq!(source.source_type, SourceType::Radiolink);
        assert_eq!(source.source_record_id.as_deref(), Some(PERMIT_AB));
        assert_eq!(source.source_dataset.as_deref(), Some("1066"));
        assert_eq!(source.source_license.as_deref(), Some("CC BY 4.0"));
    }
    assert_eq!(ab.sources[0].raw["nr_pozw/dec"], json!(PERMIT_AB));
    assert_eq!(ab.sources[0].raw["f [ghz]"], json!(22.1165));
    assert_eq!(
        ab.sources[0].raw["nr_kan"],
        json!("1"),
        "numeric-looking text must stay a JSON string"
    );
    assert_eq!(ab.sources[0].raw["miejscowość tx"], json!(A_CITY));
    assert_eq!(ab.sources[0].raw["miejscowość rx"], json!(B_CITY));
    assert_eq!(ab.sources[0].raw["data_wydania"], json!("2019-05-15"));
    assert_eq!(ab.sources[1].raw["miejscowość tx"], json!(B_CITY));

    let c = coordinate(C_LAT, C_LON);
    let d = coordinate(D_LAT, D_LON);
    let (c_first, c_second) = canonical_link_endpoints(c, d);
    let cd = &stations[1].station;
    assert_eq!(cd.permit_number.as_deref(), Some(PERMIT_CD));
    assert_eq!(cd.station_name.as_deref(), Some("Kraków - Warszawa"));
    assert_eq!(cd.location, Some(c_first));
    assert_eq!(cd.point_b_location, Some(c_second));
    assert_eq!(cd.channels.len(), 1);
    assert_eq!(cd.channels[0].freq_tx_hz, 12_807_000_000);
    assert_eq!(cd.channels[0].bandwidth_hz, Some(3_500_000));
    assert_eq!(cd.channels[0].polarization, Some(Polarization::Horizontal));
    assert_eq!(cd.channels[0].eirp_dbm, Some(50.0));
    assert_eq!(cd.channels[0].antenna_height_agl, Some(20.0));
}

#[test]
fn parses_real_28_column_workbook() {
    // Source: dane.gov.pl dataset 1066, resource published 2026-09-30
    // (`linie_radiowe_stan_na_2026-09-25.xlsx`). Sanitized on 2026-11-07:
    // operator names, permit numbers, and street addresses were replaced with
    // synthetic values; coordinates, frequencies, dates, cell types, the sheet
    // name, and blank patterns are from the real export.
    const REAL_HEADERS: [&str; 28] = [
        "l.p.",
        "dl_geo_tx",
        "sz_geo_tx",
        "h_t_tx [m npm]",
        "miejscowość tx",
        "województwo tx",
        "ulica tx",
        "opis położenia tx",
        "dl_geo_rx",
        "sz_geo_rx",
        "h_t_rx [m npm]",
        "miejscowość rx",
        "województwo rx",
        "ulica rx",
        "opis położenia rx",
        "f [ghz]",
        "nr_kan",
        "symbol_planu",
        "szer_kan [mhz]",
        "polaryzacja",
        "eirp [dbm]",
        "h_ant_tx [m npt]",
        "h_ant_rx [m npt]",
        "operator",
        "nr_pozw/dec",
        "rodz_dec",
        "data_wydania",
        "data_ważn_pozw/dec",
    ];

    let bytes = include_bytes!("fixtures/radiolink_28.zip");
    let result = parse_archive(Bytes::copy_from_slice(bytes), &context())
        .expect("real 28-column workbook parses");
    assert_eq!(result.rows_read, 6);
    assert_eq!(
        result.issues,
        Vec::new(),
        "sanitized fixture must parse cleanly"
    );
    let stations = stations(&result);
    assert_eq!(stations.len(), 3, "AB/BA rows collapse into three links");

    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).expect("fixture is a ZIP");
    let mut workbook = Vec::new();
    zip.by_name("linie_radiowe_stan_na_2026-09-25.xlsx")
        .expect("workbook entry")
        .read_to_end(&mut workbook)
        .expect("read workbook");
    let table = read_xlsx_table_named(&workbook, SHEET).expect("named sheet parses");
    let expected: Vec<String> = REAL_HEADERS
        .iter()
        .map(|header| header.to_string())
        .collect();
    assert_eq!(
        table.headers, expected,
        "the real 28 columns must keep their order"
    );

    let gdansk_tx = coordinate("54N20'45.3''", "18E43'49.2''");
    let gdansk_rx = coordinate("54N23'57.5''", "18E41'18.7''");
    let (first, second) = canonical_link_endpoints(gdansk_tx, gdansk_rx);

    let first_station = &stations[0].station;
    assert_eq!(
        first_station.source_record_id.as_deref(),
        Some("9001.2021.5")
    );
    assert_eq!(first_station.permit_number.as_deref(), Some("9001.2021.5"));
    assert_eq!(first_station.permit_status.as_deref(), Some("zmP"));
    assert_eq!(
        first_station.operator_name.as_deref(),
        Some("Operator Alpha Sp. z o.o.")
    );
    assert_eq!(
        first_station.station_name.as_deref(),
        Some("Gdańsk - Gdańsk")
    );
    assert_eq!(first_station.location, Some(first));
    assert_eq!(first_station.point_b_location, Some(second));
    assert_eq!(first_station.valid_from, Some(date(2021, 10, 18)));
    assert_eq!(first_station.valid_to, Some(date(2030, 2, 7)));
    assert_eq!(
        first_station.source_file.as_deref(),
        Some("linie_radiowe_stan_na_2026-09-25.xlsx")
    );
    assert_eq!(first_station.channels.len(), 2);
    assert_eq!(first_station.channels[0].freq_tx_hz, 22_116_500_000);
    assert_eq!(first_station.channels[1].freq_tx_hz, 23_124_500_000);
    for channel in &first_station.channels {
        assert_eq!(channel.bandwidth_hz, Some(3_500_000));
        assert_eq!(channel.eirp_dbm, Some(55.0));
        assert_eq!(channel.antenna_height_agl, Some(15.0));
        assert_eq!(channel.polarization, Some(Polarization::Vertical));
    }

    // The extra columns beyond the 18 required headers must reach the raw
    // source payload without a schema rewrite.
    assert_eq!(stations[0].sources.len(), 2);
    let raw = &stations[0].sources[0].raw;
    assert_eq!(raw["l.p."], json!(1.0));
    assert_eq!(raw["h_t_tx [m npm]"], json!(3.0));
    assert_eq!(raw["województwo tx"], json!("pomorskie"));
    assert_eq!(raw["ulica tx"], json!("ul. Przykładowa 135"));
    assert_eq!(raw["symbol_planu"], json!("23A3.5"));
    assert_eq!(raw["nr_pozw/dec"], json!("9001.2021.5"));
    assert_eq!(raw["opis położenia tx"], json!(null));

    let second_station = &stations[1].station;
    assert_eq!(second_station.permit_number.as_deref(), Some("9002.2024.2"));
    assert_eq!(
        second_station.operator_name.as_deref(),
        Some("Operator Beta Sp. z o.o.")
    );
    assert_eq!(second_station.channels.len(), 2);
    assert_eq!(second_station.channels[0].freq_tx_hz, 12_807_000_000);
    assert_eq!(second_station.channels[1].freq_tx_hz, 13_073_000_000);
    assert_eq!(second_station.channels[0].bandwidth_hz, Some(7_000_000));

    let third_station = &stations[2].station;
    assert_eq!(third_station.permit_number.as_deref(), Some("9003.2017.4"));
    assert_eq!(
        third_station.operator_name.as_deref(),
        Some("Operator Gamma S.C.")
    );
    assert_eq!(third_station.channels.len(), 2);
    assert_eq!(third_station.channels[0].freq_tx_hz, 17_941_000_000);
    assert_eq!(third_station.channels[1].freq_tx_hz, 18_949_000_000);
    assert_eq!(third_station.valid_to, Some(date(2027, 9, 18)));
}

#[test]
fn parses_workbook_with_default_sheet_name() {
    let bytes = zip_bytes(&[(
        "linie_radiowe_stan_na_2026-09-30.xlsx",
        &build_default_sheet_xlsx(&[ab_row(22.1165, "1")]),
    )]);

    let result = parse_archive(bytes, &context()).expect("parse default-sheet workbook");
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    assert_eq!(stations[0].station.channels.len(), 1);
}

#[test]
fn channels_use_canonical_row_technical_values() {
    // The canonical direction row (A -> B) is second in the file; the BA row
    // carries a frequency that appears only in the reverse direction.
    let mut ab = ab_row(22.1165, "1");
    ab.eirp_dbm = 55.0;
    ab.polarization = "V";
    ab.antenna_tx = 15.0;
    ab.antenna_rx = 11.0;

    let mut ba = ba_row(23.1245, "2");
    ba.eirp_dbm = 42.0;
    ba.polarization = "H";
    ba.antenna_tx = 30.0;
    ba.antenna_rx = 25.0;

    let result = parse_archive(archive(&[ba, ab]), &context()).expect("parse mixed rows");
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let station = &stations(&result)[0].station;
    assert_eq!(station.channels.len(), 2);
    let mut freqs: Vec<i64> = station
        .channels
        .iter()
        .map(|channel| channel.freq_tx_hz)
        .collect();
    freqs.sort_unstable();
    assert_eq!(freqs, vec![22_116_500_000, 23_124_500_000]);

    for channel in &station.channels {
        assert_eq!(channel.eirp_dbm, Some(55.0));
        assert_eq!(channel.antenna_height_agl, Some(15.0));
        assert_eq!(channel.polarization, Some(Polarization::Vertical));
    }
}

#[test]
fn ignores_unrelated_xlsx_in_archive() {
    let bytes = zip_bytes(&[
        (
            "linie_radiowe_stan_na_2026-09-30.xlsx",
            &build_xlsx(&[ab_row(22.1165, "1")]),
        ),
        ("notes.xlsx", &unrelated_xlsx()),
    ]);

    let result = parse_archive(bytes, &context()).expect("ignore unrelated XLSX");
    assert_eq!(result.rows_read, 1);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );
    assert_eq!(stations(&result).len(), 1);
}

#[test]
fn matches_workbook_name_case_insensitively() {
    let bytes = zip_bytes(&[(
        "LINIE_RADIOWE_STAN_NA_2026-09-30.XLSX",
        &build_xlsx(&[ab_row(22.1165, "1")]),
    )]);

    let result = parse_archive(bytes, &context()).expect("match workbook case-insensitively");
    assert_eq!(stations(&result).len(), 1);
}

#[test]
fn rejects_archive_without_radiolink_workbook() {
    let bytes = zip_bytes(&[("notes.xlsx", &unrelated_xlsx())]);
    let error = parse_archive(bytes, &context()).expect_err("unrelated workbook must fail");

    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };
    assert!(
        message.contains("no radiolink workbook"),
        "message: {message}"
    );
    assert!(message.contains("notes.xlsx"), "message: {message}");
}

#[test]
fn reverse_radiolink_rows_share_business_key_and_row_hash() {
    let ab = parse_archive(archive(&[ab_row(22.1165, "1")]), &context()).expect("parse AB row");
    let ba = parse_archive(archive(&[ba_row(22.1165, "1")]), &context()).expect("parse BA row");

    let ab = &stations(&ab)[0];
    let ba = &stations(&ba)[0];

    assert_eq!(business_key(&ab.station), business_key(&ba.station));
    assert_eq!(station_row_hash(&ab.station), station_row_hash(&ba.station));
    assert_eq!(ab.station.link_group_key, ba.station.link_group_key);
    assert_eq!(ab.station.location, ba.station.location);
    assert_eq!(ab.station.point_b_location, ba.station.point_b_location);
    assert_eq!(ab.station.station_name, ba.station.station_name);
    assert_eq!(ab.station.link_length_km, ba.station.link_length_km);
    assert_eq!(ab.station.link_bearing_deg, ba.station.link_bearing_deg);
    assert_eq!(ab.station.channels.len(), 1);
    assert_eq!(ba.station.channels.len(), 1);
    assert_eq!(
        ab.station.channels[0].freq_tx_hz,
        ba.station.channels[0].freq_tx_hz
    );
}

#[test]
fn reverse_radiolink_rows_collapse_to_one_station() {
    let result = parse_archive(
        archive(&[ab_row(22.1165, "1"), ba_row(23.1245, "1")]),
        &context(),
    )
    .expect("parse reverse rows");

    let parsed = stations(&result);
    assert_eq!(parsed.len(), 1, "one ParsedStation per link group");
    assert_eq!(parsed[0].sources.len(), 2);
    assert_eq!(parsed[0].station.channels.len(), 2);

    let mut accumulator = StationAccumulator::new();
    for station in parsed {
        accumulator.add(station.clone());
    }
    let finished = accumulator.finish();

    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].sources.len(), 2);
    assert_eq!(finished[0].station.channels.len(), 2);
    let mut freqs: Vec<i64> = finished[0]
        .station
        .channels
        .iter()
        .map(|channel| channel.freq_tx_hz)
        .collect();
    freqs.sort_unstable();
    assert_eq!(freqs, vec![22_116_500_000, 23_124_500_000]);
}

#[test]
fn missing_coordinates_are_reported_and_skipped() {
    let mut row = ab_row(22.1165, "1");
    row.lon_tx = "";
    row.lat_tx = "";

    let result = parse_archive(archive(&[row, cd_row()]), &context())
        .expect("a missing coordinate must not abort the snapshot");

    assert_eq!(result.rows_read, 2);
    assert_eq!(result.rows_skipped, 1);
    assert_eq!(result.issues.len(), 1);
    assert!(
        result.issues[0].message.contains("coordinates"),
        "issue: {:?}",
        result.issues[0]
    );
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    assert_eq!(
        stations[0].station.permit_number.as_deref(),
        Some(PERMIT_CD)
    );
}

#[test]
fn unparseable_coordinates_are_reported_and_skipped() {
    let mut row = ab_row(22.1165, "1");
    row.lon_rx = "not-a-coordinate";

    let result = parse_archive(archive(&[row]), &context())
        .expect("an unparseable coordinate must not abort the snapshot");

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 1);
    assert_eq!(result.issues.len(), 1);
    assert!(
        result.issues[0].message.contains("coordinates"),
        "issue: {:?}",
        result.issues[0]
    );
    assert!(stations(&result).is_empty());
}

#[test]
fn rejects_missing_required_header() {
    let headers: Vec<&str> = HEADERS
        .iter()
        .copied()
        .filter(|header| *header != "f [GHz]")
        .collect();
    let error = parse_archive(archive_with_headers(&headers), &context())
        .expect_err("missing header must fail");

    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };
    assert!(
        message.contains("linie_radiowe_stan_na_2026-09-30.xlsx"),
        "message: {message}"
    );
    assert!(
        message.to_lowercase().contains("f [ghz]"),
        "message: {message}"
    );
}

#[test]
fn limit_stops_after_source_rows() {
    let ctx = ParseContext {
        limit: Some(1),
        ..context()
    };
    let result = parse_archive(
        archive(&[
            ab_row(22.1165, "1"),
            ba_row(22.1165, "1"),
            ab_row(23.1245, "1"),
        ]),
        &ctx,
    )
    .expect("parse limited archive");

    assert_eq!(result.rows_read, 1);
    let stations = stations(&result);
    assert_eq!(stations.len(), 1);
    assert_eq!(stations[0].station.channels.len(), 1);
}

#[test]
fn skip_invalid_collects_issues() {
    let mut row = ab_row(22.1165, "1");
    row.polarization = "Z";

    let error = parse_archive(archive(&[row.clone()]), &context())
        .expect_err("invalid polarization must fail in strict mode");
    assert!(matches!(error, IngestError::Parse(_)));

    let ctx = ParseContext {
        skip_invalid: true,
        ..context()
    };
    let result = parse_archive(archive(&[row]), &ctx).expect("skip invalid row");
    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 1);
    assert_eq!(result.issues.len(), 1);
    assert!(
        result.issues[0].message.contains("polaryzacja"),
        "issue: {:?}",
        result.issues[0]
    );
    assert!(stations(&result).is_empty());
}
