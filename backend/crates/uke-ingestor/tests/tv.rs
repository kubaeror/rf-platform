//! TV snapshot parser tests.
//!
//! The fixtures are built in memory so the tests stay hermetic. The TV export
//! is a Windows-1250 CSV with the same 66-column DAB/TV shape used by the
//! broadcast parser: station identity, WGS84 coordinates, technical parameters,
//! and a 36-column directional radiation pattern.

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
use uke_ingestor::sources::tv;
use uke_ingestor::{IngestError, Source};

const TV_BASE_HEADERS: [&str; 18] = [
    "Częstotliwość środkowa [MHz]",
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
        source: Source::BroadcastTv,
        dataset_id: "994".to_string(),
        snapshot_date: date(2026, 10, 1),
        resource_url: "https://api.dane.gov.pl/resources/994/file".to_string(),
        filename: filename.to_string(),
        format: "zip".to_string(),
        title: "Broadcast TV".to_string(),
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

fn tv_headers() -> Vec<String> {
    let mut headers: Vec<String> = TV_BASE_HEADERS
        .iter()
        .map(|header| (*header).to_string())
        .collect();
    headers.extend((1..=12).map(|index| format!("Kolumna {index}")));
    headers.extend(direction_headers());
    assert_eq!(headers.len(), 66, "TV fixture must have 66 columns");
    headers
}

#[allow(clippy::too_many_arguments)]
fn tv_row(
    frequency: &str,
    multiplex: &str,
    station: &str,
    location: &str,
    longitude: &str,
    latitude: &str,
    erp_dbw: &str,
    erp_kw: &str,
    characteristic: &str,
    system: &str,
    permit: &str,
    direction: &str,
) -> Vec<String> {
    let mut row: Vec<String> = vec![
        frequency.to_string(),
        "8".to_string(),
        multiplex.to_string(),
        station.to_string(),
        location.to_string(),
        longitude.to_string(),
        latitude.to_string(),
        erp_dbw.to_string(),
        erp_kw.to_string(),
        characteristic.to_string(),
        "150".to_string(),
        "H".to_string(),
        system.to_string(),
        "Nadawca TV".to_string(),
        permit.to_string(),
        "Pozwolenie".to_string(),
        "2020-01-01".to_string(),
        "2030-12-31".to_string(),
    ];
    row.extend((0..12).map(|_| String::new()));
    row.extend(direction_values(direction));
    row
}

fn five_g_row() -> Vec<String> {
    tv_row(
        "634",
        "",
        "5G Broadcast - eksperyment",
        "Warszawa",
        "21.0122",
        "52.2297",
        "40",
        "10",
        "D",
        "5G Broadcast",
        "POZ/TV/5G",
        "1.0",
    )
}

fn dvb_t2_row() -> Vec<String> {
    tv_row(
        "474",
        "MUX DVB-T2",
        "TVP2",
        "Łódź",
        "19.4559",
        "51.7592",
        "30",
        "1",
        "D",
        "DVB-T2",
        "POZ/TV/DVB",
        "0.8",
    )
}

fn nd_row() -> Vec<String> {
    tv_row(
        "522",
        "MUX ND",
        "TVP3",
        "Kraków",
        "19.9450",
        "50.0647",
        "20",
        "0.1",
        "ND",
        "DVB-T",
        "POZ/TV/ND",
        "0",
    )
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

fn tv_csv(rows: &[Vec<String>]) -> String {
    csv(&tv_headers(), rows)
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

fn parse_archive(bytes: Bytes, ctx: &ParseContext) -> Result<ParseResult, IngestError> {
    let archive = RawArchive::from_bytes(&ctx.snapshot, bytes, u64::MAX).expect("build archive");
    tv::parse(&archive, ctx)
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
fn parses_tv_stations_and_channels() {
    let bytes = cp1250(&tv_csv(&[five_g_row(), dvb_t2_row(), nd_row()]));
    let result = parse_archive(
        zip_bytes(&[
            ("pozwolenia_ntc_h1.csv", &bytes),
            ("unrelated.csv", b"a;b\n1;2\n"),
        ]),
        &context("994-tv.zip"),
    )
    .expect("parse TV archive");

    assert_eq!(result.rows_read, 3);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let stations = stations(&result);
    assert_eq!(stations.len(), 3);

    let five_g = &stations[0].station;
    assert_eq!(five_g.source_type, SourceType::BroadcastTv);
    assert_eq!(five_g.station_kind, StationKind::Broadcast);
    assert_eq!(five_g.network_type.as_deref(), Some("5G Broadcast"));
    assert_eq!(
        five_g.station_name.as_deref(),
        Some("5G Broadcast - eksperyment")
    );
    assert_eq!(five_g.location_name.as_deref(), Some("Warszawa"));
    assert_eq!(five_g.location_precision, LocationPrecision::Exact);
    assert_eq!(five_g.data_quality, DataQuality::High);
    assert_eq!(five_g.permit_number.as_deref(), Some("POZ/TV/5G"));
    assert_eq!(five_g.source_record_id.as_deref(), Some("POZ/TV/5G"));
    assert_eq!(five_g.permit_status.as_deref(), Some("Pozwolenie"));
    assert_eq!(five_g.operator_name.as_deref(), Some("Nadawca TV"));
    assert_eq!(five_g.status, StationStatus::Active);
    assert_eq!(five_g.valid_from, Some(date(2020, 1, 1)));
    assert_eq!(five_g.valid_to, Some(date(2030, 12, 31)));

    let location = five_g.location.expect("station location");
    approx(location.lat(), 52.2297);
    approx(location.lon(), 21.0122);

    assert_eq!(five_g.channels.len(), 36);
    for (index, channel) in five_g.channels.iter().enumerate() {
        assert_eq!(channel.azimuth_deg, Some((index * 10) as f64));
        assert_eq!(channel.freq_tx_hz, 634_000_000);
        assert_eq!(channel.bandwidth_hz, Some(8_000_000));
        assert_eq!(channel.modulation, Modulation::Digital);
        assert_eq!(channel.modulation_source, ModulationSource::Source);
        assert_eq!(channel.erp_dbw, Some(40.0));
        assert_eq!(channel.erp_watts, Some(10_000.0));
        assert_eq!(channel.antenna_height_agl, Some(150.0));
        assert_eq!(channel.polarization, Some(Polarization::Horizontal));
        assert_eq!(channel.channel_role, ChannelRole::Tx);
        assert_eq!(channel.status, StationStatus::Active);
        assert_eq!(channel.valid_from, Some(date(2020, 1, 1)));
        assert_eq!(channel.valid_to, Some(date(2030, 12, 31)));
        assert_eq!(channel.last_seen_snapshot, Some(date(2026, 10, 1)));
    }

    let raw = &stations[0].sources[0].raw;
    assert_eq!(raw["częstotliwość środkowa [mhz]"], json!("634"));
    assert_eq!(raw["nazwa stacji"], json!("5G Broadcast - eksperyment"));
    assert_eq!(raw["0°"], json!("1.0"));
    assert_eq!(raw["350°"], json!("1.0"));

    let dvb_t2 = &stations[1].station;
    assert_eq!(dvb_t2.source_type, SourceType::BroadcastTv);
    assert_eq!(dvb_t2.station_kind, StationKind::Broadcast);
    assert_eq!(dvb_t2.network_type.as_deref(), Some("DVB-T"));
    assert_eq!(dvb_t2.station_name.as_deref(), Some("MUX DVB-T2"));
    assert_eq!(dvb_t2.location_name.as_deref(), Some("Łódź"));
    assert_eq!(dvb_t2.channels.len(), 36);
    for channel in &dvb_t2.channels {
        assert_eq!(channel.freq_tx_hz, 474_000_000);
        assert_eq!(channel.bandwidth_hz, Some(8_000_000));
        assert_eq!(channel.modulation, Modulation::Ofdm);
        assert_eq!(channel.modulation_source, ModulationSource::Source);
    }

    let nd = &stations[2].station;
    assert_eq!(nd.source_type, SourceType::BroadcastTv);
    assert_eq!(nd.station_kind, StationKind::Broadcast);
    assert_eq!(nd.network_type.as_deref(), Some("DVB-T"));
    assert_eq!(nd.station_name.as_deref(), Some("MUX ND"));
    assert_eq!(nd.channels.len(), 1);
    assert_eq!(nd.channels[0].azimuth_deg, None);
    assert_eq!(nd.channels[0].freq_tx_hz, 522_000_000);
    assert_eq!(nd.channels[0].bandwidth_hz, Some(8_000_000));
    assert_eq!(nd.channels[0].modulation, Modulation::Ofdm);
}

#[test]
fn tv_direction_policy_is_d_or_any_nonzero() {
    let nd_nonzero = tv_row(
        "530",
        "MUX ND 5G",
        "TVP4",
        "Gdańsk",
        "18.6466",
        "54.3520",
        "10",
        "0.01",
        "ND",
        "5G Broadcast",
        "POZ/TV/ND-5G",
        "3.0",
    );
    let d_zero = tv_row(
        "538",
        "MUX D ZERO",
        "TVP5",
        "Poznań",
        "16.9252",
        "52.4064",
        "10",
        "0.01",
        "D",
        "DVB-T2",
        "POZ/TV/D-ZERO",
        "0",
    );
    let bytes = cp1250(&tv_csv(&[nd_nonzero, d_zero]));
    let result = parse_archive(
        zip_bytes(&[("pozwolenia_ntc_h1.csv", &bytes)]),
        &context("994-tv.zip"),
    )
    .expect("parse TV direction-policy archive");

    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let stations = stations(&result);
    assert_eq!(stations.len(), 2);

    let nd_nonzero = &stations[0].station;
    assert_eq!(nd_nonzero.channels.len(), 36);
    assert_eq!(nd_nonzero.channels[0].azimuth_deg, Some(0.0));
    assert_eq!(nd_nonzero.channels[35].azimuth_deg, Some(350.0));

    let d_zero = &stations[1].station;
    assert_eq!(d_zero.channels.len(), 36);
    assert_eq!(d_zero.channels[0].azimuth_deg, Some(0.0));
    assert_eq!(d_zero.channels[35].azimuth_deg, Some(350.0));
}

#[test]
fn rejects_unknown_tv_header() {
    let bytes = csv(
        &["A".to_string(), "B".to_string(), "C".to_string()],
        &[vec!["1".to_string(), "2".to_string(), "3".to_string()]],
    );

    let error = parse_archive(
        zip_bytes(&[("pozwolenia_ntc_h9.csv", bytes.as_bytes())]),
        &context("994-unknown.zip"),
    )
    .unwrap_err();

    assert!(
        matches!(
            &error,
            IngestError::Parse(message)
                if message.contains("pozwolenia_ntc_h9.csv")
                    && message.contains("unknown broadcast header set")
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn rejects_archive_without_tv_csv() {
    let error = parse_archive(
        zip_bytes(&[
            ("readme.txt", b"nothing to parse"),
            ("unrelated.csv", b"a;b\n1;2\n"),
        ]),
        &context("994-empty.zip"),
    )
    .unwrap_err();

    assert!(
        matches!(
            &error,
            IngestError::Parse(message)
                if message.contains("994-empty.zip")
                    && message.contains("unrelated.csv")
                    && message.contains("pozwolenia_ntc")
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn invalid_coordinates_keep_row_with_medium_quality() {
    let mut bad = five_g_row();
    bad[5] = "not-a-longitude".to_string();
    let bytes = cp1250(&tv_csv(&[bad, dvb_t2_row(), nd_row()]));

    let result = parse_archive(
        zip_bytes(&[("pozwolenia_ntc_h1.csv", &bytes)]),
        &context("994-tv.zip"),
    )
    .expect("coordinate problems are non-fatal");

    assert_eq!(result.rows_read, 3);
    assert_eq!(result.rows_skipped, 0);
    let stations = stations(&result);
    assert_eq!(stations.len(), 3);
    let bad = &stations[0].station;
    assert_eq!(bad.location, None);
    assert_eq!(bad.location_precision, LocationPrecision::Unknown);
    assert_eq!(bad.data_quality, DataQuality::Medium);
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].severity, IssueSeverity::Warning);
    assert_eq!(result.issues[0].file, "pozwolenia_ntc_h1.csv");
    assert_eq!(result.issues[0].row, 1);
    assert!(
        result.issues[0].message.contains("coordinates"),
        "unexpected issue: {:?}",
        result.issues[0]
    );
}

#[test]
fn missing_coordinates_keep_row() {
    let mut row = five_g_row();
    row[5] = String::new();
    row[6] = String::new();
    let bytes = cp1250(&tv_csv(&[row]));

    let result = parse_archive(
        zip_bytes(&[("pozwolenia_ntc_h1.csv", &bytes)]),
        &context("994-tv.zip"),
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
fn malformed_row_values_respect_skip_invalid() {
    let mut bad = five_g_row();
    bad[0] = "not-a-frequency".to_string();
    let bytes = cp1250(&tv_csv(&[bad]));

    let error = parse_archive(
        zip_bytes(&[("pozwolenia_ntc_h1.csv", &bytes)]),
        &context("994-tv.zip"),
    )
    .unwrap_err();
    assert!(
        matches!(&error, IngestError::Parse(message) if message.contains("pozwolenia_ntc_h1.csv")),
        "unexpected error: {error:?}"
    );

    let mut ctx = context("994-tv.zip");
    ctx.skip_invalid = true;
    let result = parse_archive(zip_bytes(&[("pozwolenia_ntc_h1.csv", &bytes)]), &ctx)
        .expect("skip invalid row");
    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 1, "one malformed source row");
    assert!(stations(&result).is_empty());
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].row, 1);
}

#[test]
fn limit_counts_rows_across_files() {
    let first = cp1250(&tv_csv(&[five_g_row(), dvb_t2_row()]));
    let second = cp1250(&tv_csv(&[nd_row()]));

    let mut ctx = context("994-limit.zip");
    ctx.limit = Some(2);

    let result = parse_archive(
        zip_bytes(&[
            ("pozwolenia_ntc_h1.csv", &first),
            ("pozwolenia_ntc_h2.csv", &second),
        ]),
        &ctx,
    )
    .expect("parse limited archive");

    assert_eq!(result.rows_read, 2);
    assert_eq!(stations(&result).len(), 2);
}
