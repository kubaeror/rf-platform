//! Committed fixture-set coverage.
//!
//! `regenerate_fixtures` is ignored and rewrites the small, valid archives
//! under `tests/fixtures`; the remaining tests assert that the committed
//! manifest covers every source and that every fixture still parses.

use std::collections::HashSet;
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use bytes::Bytes;
use chrono::NaiveDate;
use core_models::enums::{LocationPrecision, NetworkType};
use rust_xlsxwriter::Workbook;
use uke_ingestor::archive::RawArchive;
use uke_ingestor::config::Config;
use uke_ingestor::dane::Snapshot;
use uke_ingestor::drafts::{ParseResult, ParsedData};
use uke_ingestor::pipeline::{IngestContext, RunOptions, load_fixture_snapshots};
use uke_ingestor::sources::Source;

const SNAPSHOT_DATE: &str = "2026-09-30";

const RRL_HEADERS: [&str; 24] = [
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

const RADIOLINK_SHEET: &str = "wykaz_pozwolen_na_strone_intern";

const RADIOLINK_HEADERS: [&str; 18] = [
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

const PWP_HEADERS: [&str; 19] = [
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

const GSM_HEADERS: [&str; 11] = [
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

const LINE_HEADERS: [&str; 7] = [
    "Nr linii",
    "Nazwa",
    "Nazwa początku linii",
    "Km początku",
    "Nazwa końca linii",
    "Km końca",
    "Uwagi",
];

const GSM_R_HEADERS: [&str; 6] = [
    "Zakład Linii Kolejowych",
    "Nr linii",
    "Wersja wzorca GSM-R",
    "Początek obszaru GSM-R",
    "Koniec obszaru GSM-R",
    "Uwagi",
];

const MANIFEST: &str = r#"{
  "snapshots": [
    {
      "source": "RRL",
      "dataset_id": "1070",
      "snapshot_date": "2026-09-30",
      "resource_url": "fixture://rrl.zip",
      "filename": "rrl.zip",
      "format": "zip",
      "title": "Wykaz pozwolen radiowych",
      "license": "CC BY 4.0"
    },
    {
      "source": "RADIOLINK",
      "dataset_id": "1066",
      "snapshot_date": "2026-09-30",
      "resource_url": "fixture://radiolink.zip",
      "filename": "radiolink.zip",
      "format": "zip",
      "title": "Linie radiowe",
      "license": "CC BY 4.0"
    },
    {
      "source": "PWP",
      "dataset_id": "940",
      "snapshot_date": "2026-09-30",
      "resource_url": "fixture://pwp.xlsx",
      "filename": "pwp.xlsx",
      "format": "xlsx",
      "title": "Wykaz pozwolen PWP",
      "license": "CC BY 4.0"
    },
    {
      "source": "BROADCAST_RADIO",
      "dataset_id": "723",
      "snapshot_date": "2026-09-30",
      "resource_url": "fixture://radio.zip",
      "filename": "radio.zip",
      "format": "zip",
      "title": "Stacje radiofoniczne",
      "license": "CC BY 4.0"
    },
    {
      "source": "BROADCAST_TV",
      "dataset_id": "994",
      "snapshot_date": "2026-09-30",
      "resource_url": "fixture://tv.zip",
      "filename": "tv.zip",
      "format": "zip",
      "title": "Stacje telewizyjne",
      "license": "CC BY 4.0"
    },
    {
      "source": "AMATEUR",
      "dataset_id": "1051",
      "snapshot_date": "2026-09-30",
      "resource_url": "fixture://amateur.zip",
      "filename": "amateur.zip",
      "format": "zip",
      "title": "Pozwolenia amatorskie",
      "license": "CC BY 4.0"
    },
    {
      "source": "GSM",
      "dataset_id": "1075",
      "snapshot_date": "2026-09-30",
      "resource_url": "fixture://gsm.zip",
      "filename": "gsm.zip",
      "format": "zip",
      "title": "Stacje sieci komórkowych",
      "license": "CC BY 4.0"
    },
    {
      "source": "AIRPORT",
      "dataset_id": "BIP_AIRPORT",
      "snapshot_date": "2026-09-30",
      "resource_url": "fixture://airport.txt",
      "filename": "airport.txt",
      "format": "txt",
      "title": "Stacje lotniskowe",
      "license": "UKE BIP"
    },
    {
      "source": "REGISTRY",
      "dataset_id": "BIP_SHIP",
      "snapshot_date": "2026-09-30",
      "resource_url": "fixture://ship.txt",
      "filename": "ship.txt",
      "format": "txt",
      "title": "Wykaz pozwoleń radiowych - statki",
      "license": "UKE BIP"
    },
    {
      "source": "REGISTRY",
      "dataset_id": "BIP_COAST",
      "snapshot_date": "2026-09-30",
      "resource_url": "fixture://coast.txt",
      "filename": "coast.txt",
      "format": "txt",
      "title": "Wykaz pozwoleń radiowych - stacje nadbrzeżne",
      "license": "UKE BIP"
    },
    {
      "source": "REGISTRY",
      "dataset_id": "BIP_AIRCRAFT",
      "snapshot_date": "2026-09-30",
      "resource_url": "fixture://aircraft.txt",
      "filename": "aircraft.txt",
      "format": "txt",
      "title": "Wykaz pozwoleń radiowych - statki powietrzne",
      "license": "UKE BIP"
    },
    {
      "source": "REGISTRY",
      "dataset_id": "BIP_RLOC",
      "snapshot_date": "2026-09-30",
      "resource_url": "fixture://rlok.txt",
      "filename": "rlok.txt",
      "format": "txt",
      "title": "Wykaz pozwoleń radiowych - radiolokacja",
      "license": "UKE BIP"
    },
    {
      "source": "PKP",
      "dataset_id": "PKP_LINES",
      "snapshot_date": "2026-09-30",
      "resource_url": "fixture://pkp_lines.xlsx",
      "filename": "pkp_lines.xlsx",
      "format": "xlsx",
      "title": "Regulamin sieci PLK - linie kolejowe",
      "license": "PLK"
    },
    {
      "source": "PKP",
      "dataset_id": "PKP_GSM_R",
      "snapshot_date": "2026-09-30",
      "resource_url": "fixture://pkp_gsm_r.xlsx",
      "filename": "pkp_gsm_r.xlsx",
      "format": "xlsx",
      "title": "Regulamin sieci PLK - obszary GSM-R",
      "license": "PLK"
    }
  ]
}"#;

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
}

fn fixture_path(snapshot: &Snapshot) -> PathBuf {
    let directory = fixtures_dir();
    [
        directory.join(&snapshot.filename),
        directory
            .join(snapshot.source.as_str())
            .join(&snapshot.filename),
        directory
            .join(&snapshot.dataset_id)
            .join(&snapshot.filename),
    ]
    .into_iter()
    .find(|path| path.is_file())
    .unwrap_or_else(|| panic!("fixture {} is missing", snapshot.filename))
}

fn load_snapshots() -> Vec<Snapshot> {
    load_fixture_snapshots(&fixtures_dir()).expect("load fixture manifest")
}

fn snapshot_for(source: Source) -> Snapshot {
    load_snapshots()
        .into_iter()
        .find(|snapshot| snapshot.source == source)
        .unwrap_or_else(|| panic!("manifest has no {} snapshot", source.as_str()))
}

fn fixture_context() -> IngestContext {
    let config = Config::from_lookup(|_| None).expect("config defaults");
    IngestContext::new(
        config,
        RunOptions {
            dry_run: true,
            fixture_dir: Some(fixtures_dir()),
            ..RunOptions::default()
        },
        None,
        None,
    )
    .expect("fixture context")
}

fn parse_snapshot(snapshot: &Snapshot) -> ParseResult {
    let bytes = fs::read(fixture_path(snapshot)).expect("read fixture");
    let archive = RawArchive::from_bytes(snapshot, Bytes::from(bytes), u64::MAX)
        .expect("build fixture archive");
    snapshot
        .source
        .parse(&archive, &fixture_context())
        .unwrap_or_else(|error| panic!("{} failed to parse: {error}", snapshot.source.as_str()))
}

fn rows(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

fn workbook_bytes(sheet_name: Option<&str>, headers: &[&str], rows: &[Vec<String>]) -> Vec<u8> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    if let Some(name) = sheet_name {
        sheet.set_name(name).expect("name worksheet");
    }

    for (column, header) in headers.iter().enumerate() {
        sheet
            .write_string(0, column as u16, *header)
            .expect("write header");
    }

    for (row_index, row) in rows.iter().enumerate() {
        for (column, value) in row.iter().enumerate() {
            if value.is_empty() {
                continue;
            }
            sheet
                .write_string((row_index + 1) as u32, column as u16, value)
                .expect("write cell");
        }
    }

    workbook.save_to_buffer().expect("serialize workbook")
}

fn pkp_workbook_bytes(headers: &[&str], rows: &[Vec<String>]) -> Vec<u8> {
    const METADATA_ROWS: u32 = 5;

    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name("dane").expect("name worksheet");

    for row in 0..METADATA_ROWS {
        sheet
            .write_string(
                row,
                0,
                format!("REGULAMIN SIECI 2026/2027 - wiersz {}", row + 1),
            )
            .expect("write metadata row");
    }

    for (column, header) in headers.iter().enumerate() {
        sheet
            .write_string(METADATA_ROWS, column as u16, *header)
            .expect("write header");
    }

    for (row_index, row) in rows.iter().enumerate() {
        let row_index = METADATA_ROWS + 1 + row_index as u32;
        for (column, value) in row.iter().enumerate() {
            if value.is_empty() {
                continue;
            }
            sheet
                .write_string(row_index, column as u16, value)
                .expect("write cell");
        }
    }

    workbook.save_to_buffer().expect("serialize workbook")
}

fn csv_bytes(headers: &[String], rows: &[Vec<String>], windows_1250: bool) -> Vec<u8> {
    let mut text = String::new();
    text.push_str(&headers.join(";"));
    text.push('\n');
    for row in rows {
        text.push_str(&row.join(";"));
        text.push('\n');
    }

    if windows_1250 {
        let (bytes, _, had_errors) = encoding_rs::WINDOWS_1250.encode(&text);
        assert!(!had_errors, "fixture must encode as Windows-1250");
        bytes.into_owned()
    } else {
        text.into_bytes()
    }
}

fn zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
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
    cursor.into_inner()
}

fn write_fixture(name: &str, bytes: &[u8]) {
    fs::write(fixtures_dir().join(name), bytes).expect("write fixture");
}

fn rrl_row_one() -> Vec<String> {
    rows(&[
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
    ])
}

fn rrl_row_two() -> Vec<String> {
    rows(&[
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
    ])
}

/// A published-data row whose frequency and bandwidth cells are all `-`.
fn rrl_row_dash() -> Vec<String> {
    rows(&[
        "RRL/A/A/0003/2017",
        "2027-01-10",
        "Dash Station",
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
        "-",
        "-",
        "-",
        "-",
        "Dash Operator",
        "ul. Testowa 2, 00-001 Warszawa",
    ])
}

fn rrl_zip(with_removed_station: bool) -> Vec<u8> {
    let mut data = vec![rrl_row_one(), rrl_row_dash()];
    if with_removed_station {
        data.push(rrl_row_two());
    }
    let workbook = workbook_bytes(None, &RRL_HEADERS, &data);
    zip_bytes(&[("rrl-1.xlsx", &workbook)])
}

fn radiolink_zip() -> Vec<u8> {
    let ab = rows(&[
        "18E43'49.2''",
        "54N20'45.3''",
        "Gdańsk",
        "18E44'00.0''",
        "54N21'10.0''",
        "Sopot",
        "22.1165",
        "1",
        "3.5",
        "V",
        "55",
        "15",
        "15",
        "Operator AB",
        "4071.2019.5",
        "Pozwolenie",
        "2019-05-15",
        "2029-05-15",
    ]);
    let ba = rows(&[
        "18E44'00.0''",
        "54N21'10.0''",
        "Sopot",
        "18E43'49.2''",
        "54N20'45.3''",
        "Gdańsk",
        "23.1245",
        "2",
        "3.5",
        "V",
        "55",
        "15",
        "15",
        "Operator AB",
        "4071.2019.5",
        "Pozwolenie",
        "2019-05-15",
        "2029-05-15",
    ]);
    let workbook = workbook_bytes(Some(RADIOLINK_SHEET), &RADIOLINK_HEADERS, &[ab, ba]);
    zip_bytes(&[("linie_radiowe_stan_na_2026-09-30.xlsx", &workbook)])
}

fn pwp_row(frequency_ghz: &str, azimuth: &str) -> Vec<String> {
    rows(&[
        "Gmina Chrzanów",
        "DC.WSZ.5101.18037.2021.2",
        "Pozwolenie (nowe)",
        "13-01-2021",
        "13-01-2031",
        "192405",
        "500828",
        "8.5",
        "Chrzanów",
        "Henryka 20",
        "120303",
        frequency_ghz,
        frequency_ghz,
        "L6T7",
        "21",
        "5",
        azimuth,
        "90",
        "90",
    ])
}

fn pwp_xlsx() -> Vec<u8> {
    workbook_bytes(
        Some("Arkusz1"),
        &PWP_HEADERS,
        &[
            pwp_row("6246.04", "45"),
            pwp_row("6253.04", "45"),
            pwp_row("6260.04", "135"),
        ],
    )
}

fn direction_headers() -> Vec<String> {
    (0..36).map(|index| format!("{}°", index * 10)).collect()
}

fn direction_values(value: &str) -> Vec<String> {
    vec![value.to_string(); 36]
}

fn ukf_csv() -> Vec<u8> {
    let mut headers: Vec<String> = UKF_BASE_HEADERS
        .iter()
        .map(|header| (*header).to_string())
        .collect();
    headers.extend(direction_headers());

    let mut row = rows(&[
        "99.5",
        "Radio Łódź",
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
        "POZ/1/2020",
        "Pozwolenie",
        "2020-01-01",
        "2030-12-31",
    ]);
    row.extend(direction_values("1.0"));

    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend(csv_bytes(&headers, &[row], false));
    bytes
}

fn dab_csv() -> Vec<u8> {
    let mut headers: Vec<String> = DAB_BASE_HEADERS
        .iter()
        .map(|header| (*header).to_string())
        .collect();
    headers.extend((1..=12).map(|index| format!("Kolumna {index}")));
    headers.extend(direction_headers());

    let mut row = rows(&[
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
    ]);
    row.extend((0..12).map(|_| String::new()));
    row.extend(direction_values("0"));

    csv_bytes(&headers, &[row], true)
}

fn lw_csv() -> Vec<u8> {
    let mut headers: Vec<String> = LW_BASE_HEADERS
        .iter()
        .map(|header| (*header).to_string())
        .collect();
    headers.extend(direction_headers());

    let mut row = rows(&[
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
    ]);
    row.extend(direction_values("2.0"));

    csv_bytes(&headers, &[row], true)
}

fn radio_zip() -> Vec<u8> {
    zip_bytes(&[
        ("ukf_2026.csv", &ukf_csv()),
        ("multipleksy_dab.csv", &dab_csv()),
        ("fale_dlugie_lw.csv", &lw_csv()),
    ])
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
    let mut row = rows(&[
        frequency,
        "8",
        multiplex,
        station,
        location,
        longitude,
        latitude,
        erp_dbw,
        erp_kw,
        characteristic,
        "150",
        "H",
        system,
        "Nadawca TV",
        permit,
        "Pozwolenie",
        "2020-01-01",
        "2030-12-31",
    ]);
    row.extend((0..12).map(|_| String::new()));
    row.extend(direction_values(direction));
    row
}

fn tv_zip() -> Vec<u8> {
    let mut headers: Vec<String> = TV_BASE_HEADERS
        .iter()
        .map(|header| (*header).to_string())
        .collect();
    headers.extend((1..=12).map(|index| format!("Kolumna {index}")));
    headers.extend(direction_headers());

    let data = vec![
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
        ),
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
        ),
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
        ),
    ];

    zip_bytes(&[("pozwolenia_ntc_h1.csv", &csv_bytes(&headers, &data, true))])
}

fn amateur_zip() -> Vec<u8> {
    let individuals = csv_bytes(
        &INDIVIDUALS_HEADERS
            .iter()
            .map(|header| (*header).to_string())
            .collect::<Vec<_>>(),
        &[rows(&[
            "14/I/C/2016",
            "2026-09-20",
            "SQ4TES",
            "Kategoria1",
            "500",
            "Kleosin",
        ])],
        true,
    );

    let clubs = csv_bytes(
        &CLUBS_HEADERS
            .iter()
            .map(|header| (*header).to_string())
            .collect::<Vec<_>>(),
        &[
            rows(&[
                "CLUB/1",
                "2030-01-01",
                "SP1ABC",
                "Kategoria1",
                "100",
                "",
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
            ]),
            rows(&[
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
            ]),
        ],
        true,
    );

    let individual_devices = csv_bytes(
        &DEVICES_HEADERS
            .iter()
            .map(|header| (*header).to_string())
            .collect::<Vec<_>>(),
        &[
            rows(&[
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
            ]),
            rows(&[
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
            ]),
        ],
        true,
    );

    let club_devices = csv_bytes(
        &CLUB_DEVICES_HEADERS
            .iter()
            .map(|header| (*header).to_string())
            .collect::<Vec<_>>(),
        &[rows(&[
            "CD/1",
            "2030-01-01",
            "SP3CLB",
            "Kategoria5",
            "25",
            "Klubowy przekaźnik",
            "\"\"",
            "145.6",
            "145.0",
            "",
            "Gdańsk",
            "54.35",
            "18.65",
        ])],
        true,
    );

    zip_bytes(&[
        ("individuals_2026.csv", &individuals),
        ("clubs_2026.csv", &clubs),
        ("individual_devices_2026.csv", &individual_devices),
        ("club_devices_2026.csv", &club_devices),
    ])
}

fn gsm_zip() -> Vec<u8> {
    let orange = rows(&[
        "Orange",
        "DZC.WAN.5111.1.2025.2",
        "zmP",
        "2025-01-01",
        "2035-12-31",
        "21E04'59\"",
        "52N04'44\"",
        "Konstancin",
        "Leśna 15/17, 4",
        "14841",
        "1418023",
    ]);
    let pkp = rows(&[
        "PKP PLK",
        "DZC.WAN.5111.2.2025",
        "P",
        "",
        "2035-03-31",
        "16E21'06\"",
        "51N12'54\"",
        "Szczedrzykowice",
        "Dworcowa 1",
        "11033",
        "0209073",
    ]);

    let five_g = workbook_bytes(None, &GSM_HEADERS, &[orange]);
    let gsm_r = workbook_bytes(None, &GSM_HEADERS, &[pkp]);

    zip_bytes(&[("5G700.xlsx", &five_g), ("GSM-R.xlsx", &gsm_r)])
}

fn pkp_lines_xlsx() -> Vec<u8> {
    pkp_workbook_bytes(
        &LINE_HEADERS,
        &[
            rows(&[
                "1",
                "WARSZAWA ZACHODNIA - KATOWICE",
                "WARSZAWA ZACHODNIA",
                "2.405",
                "KATOWICE",
                "318.686",
                "line one note",
            ]),
            rows(&[
                "2",
                "WARSZAWA ZACHODNIA - TERESPOL",
                "WARSZAWA ZACHODNIA",
                "-2.425",
                "GRANICA PAŃSTWA",
                "211.657",
                "line two note",
            ]),
            rows(&[
                "9",
                "WARSZAWA - GDAŃSK",
                "WARSZAWA",
                "0",
                "GDAŃSK",
                "330.000",
                "gsm-r line",
            ]),
        ],
    )
}

fn pkp_gsm_r_xlsx() -> Vec<u8> {
    pkp_workbook_bytes(
        &GSM_R_HEADERS,
        &[rows(&[
            "IZ WARSZAWA",
            "9",
            "Baseline 1",
            "16.79",
            "70.55",
            "note",
        ])],
    )
}

/// Rewrites every committed fixture from the in-memory builders.
///
/// This test is ignored and additionally requires `REGENERATE_FIXTURES=1`, so
/// running all ignored tests (for example `make ingest-test-db`) never dirties
/// tracked fixture files.
#[test]
#[ignore = "regenerates committed fixtures"]
fn regenerate_fixtures() {
    if std::env::var("REGENERATE_FIXTURES").as_deref() != Ok("1") {
        eprintln!("set REGENERATE_FIXTURES=1 to rewrite tracked fixture files");
        return;
    }

    fs::create_dir_all(fixtures_dir()).expect("create fixtures directory");

    write_fixture("rrl.zip", &rrl_zip(true));
    write_fixture("rrl_removed.zip", &rrl_zip(false));
    write_fixture("radiolink.zip", &radiolink_zip());
    write_fixture("pwp.xlsx", &pwp_xlsx());
    write_fixture("radio.zip", &radio_zip());
    write_fixture("tv.zip", &tv_zip());
    write_fixture("amateur.zip", &amateur_zip());
    write_fixture("gsm.zip", &gsm_zip());
    write_fixture(
        "airport.txt",
        include_bytes!("fixtures/airport/airport_layout.txt"),
    );
    write_fixture("ship.txt", include_bytes!("fixtures/registry/ship.txt"));
    write_fixture("coast.txt", include_bytes!("fixtures/registry/coast.txt"));
    write_fixture(
        "aircraft.txt",
        include_bytes!("fixtures/registry/aircraft.txt"),
    );
    write_fixture("rlok.txt", include_bytes!("fixtures/registry/rlok.txt"));
    write_fixture("pkp_lines.xlsx", &pkp_lines_xlsx());
    write_fixture("pkp_gsm_r.xlsx", &pkp_gsm_r_xlsx());
    write_fixture("manifest.json", MANIFEST.as_bytes());
}

#[test]
fn manifest_covers_every_source() {
    let snapshots = load_snapshots();
    let sources: HashSet<Source> = snapshots.iter().map(|snapshot| snapshot.source).collect();
    let expected: HashSet<Source> = Source::all().iter().copied().collect();

    assert_eq!(
        sources, expected,
        "manifest must cover exactly Source::all()"
    );
    assert_eq!(
        snapshots
            .iter()
            .filter(|snapshot| snapshot.source == Source::Registry)
            .count(),
        4,
        "registry needs four BIP snapshots"
    );
    assert_eq!(
        snapshots
            .iter()
            .filter(|snapshot| snapshot.source == Source::Pkp)
            .count(),
        2,
        "PKP needs the line and GSM-R workbooks"
    );

    let cutoff = date(2026, 1, 1);
    for snapshot in &snapshots {
        assert!(
            snapshot.snapshot_date >= cutoff,
            "{} fixture date {} is before the cutoff",
            snapshot.source.as_str(),
            snapshot.snapshot_date
        );
        assert_eq!(
            snapshot.snapshot_date.to_string(),
            SNAPSHOT_DATE,
            "fixtures use one snapshot date"
        );
    }
}

#[test]
fn fixture_files_exist() {
    for snapshot in load_snapshots() {
        let path = fixture_path(&snapshot);
        assert!(
            path.is_file(),
            "{} fixture {} is missing",
            snapshot.source.as_str(),
            path.display()
        );
    }
}

#[test]
fn all_fixtures_parse_without_fatal_errors() {
    for snapshot in load_snapshots() {
        let result = parse_snapshot(&snapshot);
        assert!(
            result.issues.is_empty(),
            "{} fixture has parse issues: {:?}",
            snapshot.source.as_str(),
            result.issues
        );
        assert!(
            !result.data.is_empty(),
            "{} fixture parsed no rows",
            snapshot.source.as_str()
        );
        assert!(
            result.rows_read > 0,
            "{} fixture read no rows",
            snapshot.source.as_str()
        );
    }
}

#[test]
fn amateur_fixture_has_no_personal_fields() {
    let snapshot = snapshot_for(Source::Amateur);
    let result = parse_snapshot(&snapshot);
    let ParsedData::Stations(stations) = result.data else {
        panic!("expected amateur stations");
    };

    let forbidden_keys = [
        "applicant",
        "enduser",
        "end_user",
        "street",
        "house",
        "station_number",
    ];
    let personal_values = [
        "Janina", "Kowalska", "Prywatna", "7A", "Zbigniew", "Nowacki", "Tajna", "9B", "SN-4242",
    ];

    let mut source_rows = 0;
    for station in &stations {
        for source in &station.sources {
            source_rows += 1;
            let raw = serde_json::to_string(&source.raw).expect("serialize raw");
            let normalized = raw.to_lowercase();
            for key in forbidden_keys {
                assert!(
                    !normalized.contains(key),
                    "amateur raw contains personal field {key:?}: {raw}"
                );
            }
            for value in personal_values {
                assert!(
                    !raw.contains(value),
                    "amateur raw contains personal value {value:?}: {raw}"
                );
            }
        }
    }
    assert!(source_rows > 0, "amateur fixture produced no source rows");
}

#[test]
fn rrl_fixture_covers_dash_frequency_cells() {
    let snapshot = snapshot_for(Source::Rrl);
    let result = parse_snapshot(&snapshot);
    let ParsedData::Stations(stations) = result.data else {
        panic!("expected RRL stations");
    };

    assert_eq!(stations.len(), 3, "RRL fixture has three stations");
    let dash = stations
        .iter()
        .find(|parsed| parsed.station.station_name.as_deref() == Some("Dash Station"))
        .expect("RRL fixture has the published dash-frequency row");
    assert!(
        dash.station.channels.is_empty(),
        "a whole-cell dash must produce no channels"
    );
    assert!(
        dash.sources.iter().any(|source| {
            source.raw["częstotliwości nadawcze"].as_str() == Some("-")
                && source.raw["szer kanałów nad"].as_str() == Some("-")
        }),
        "the dash source row must preserve the raw `-` cells"
    );

    let with_channels = stations
        .iter()
        .filter(|parsed| !parsed.station.channels.is_empty())
        .count();
    assert_eq!(
        with_channels, 2,
        "the other RRL stations keep their channels"
    );
}

#[test]
fn fixtures_cover_packed_dms_and_gsm_r() {
    let pwp = parse_snapshot(&snapshot_for(Source::Pwp));
    let ParsedData::Stations(pwp_stations) = pwp.data else {
        panic!("expected PWP stations");
    };
    assert!(
        pwp_stations
            .iter()
            .any(|parsed| parsed.station.location_precision == LocationPrecision::PackedDms),
        "PWP fixture must contain packed DMS coordinates"
    );

    let airport = parse_snapshot(&snapshot_for(Source::Airport));
    let ParsedData::Stations(airport_stations) = airport.data else {
        panic!("expected airport stations");
    };
    assert!(
        airport_stations
            .iter()
            .any(|parsed| parsed.station.location_precision == LocationPrecision::PackedDms),
        "airport fixture must contain packed DMS coordinates"
    );

    let gsm = parse_snapshot(&snapshot_for(Source::Gsm));
    let ParsedData::NetworkSites(sites) = gsm.data else {
        panic!("expected GSM network sites");
    };
    assert!(
        sites
            .iter()
            .any(|site| site.network_type == NetworkType::GsmR),
        "GSM fixture must contain a GSM-R network site"
    );
}
