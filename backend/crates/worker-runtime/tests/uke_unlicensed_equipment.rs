//! UKE unlicensed-radio-equipment parser and database upsert tests.

use std::io::{Cursor, Write};

use chrono::{NaiveDate, Utc};
use rust_xlsxwriter::Workbook as XlsxWriter;
use serde_json::{Value, json};
use sqlx::PgPool;
use tempfile::NamedTempFile;
use worker_runtime::sources::uke_unlicensed_equipment::{
    EquipmentStation, load_entry_ids, parse_workbook, upsert, upsert_station_batch,
};

const WPISY_HEADERS: [&str; 11] = [
    "Nr kolejny wpisu",
    "Data otrzymania wniosku",
    "Data dokonania wpisu",
    "Nazwa Podmiotu",
    "Adres podmiotu",
    "Forma prawna",
    "Nr decyzji w sprawie rezerwacji częstotliwości",
    "Przewidywana data rozpoczęcia używania",
    "Nr wpływu",
    "Nr alternatywny",
    "Status",
];

const WARUNKI_HEADERS: [&str; 35] = [
    "Nr alternatywny",
    "Numer operatora",
    "Data wniosku operatora",
    "Nr alternatywny wniosku",
    "Nr modyfikacji",
    "Rodzaj wniosku",
    "Id stacji",
    "Nazwa stacji",
    "Miejscowość",
    "Ulica",
    "Nr domu",
    "Dodatkowy opis lokalizacji",
    "Dł geogr.",
    "Szer. geogr.",
    "H terenu",
    "AAS",
    "NCC",
    "LAC",
    "MNC",
    "Kod GUS",
    "Rodzaj systemu komórki",
    "Typ komórki",
    "H anteny",
    "Polaryzacja",
    "ERP",
    "DSB",
    "Chka poz",
    "Chka pion",
    "Azymut",
    "Elewacja",
    "Dl geogr. śr.",
    "Szer. geogr. śr.",
    "R obszaru",
    "Urządzenia",
    "Dane kanału (P) lub lub dane zakresu (Z)",
];

const P4_ALT: &str = "REJ/4/0659/1/16";
const P4_ALT_2: &str = "REJ/4/0086/4/26";

fn xlsx() -> Vec<u8> {
    let mut workbook = XlsxWriter::new();

    let wpisy = workbook.add_worksheet();
    wpisy.set_name("Wpisy").unwrap();
    for (column, header) in WPISY_HEADERS.iter().enumerate() {
        wpisy.write_string(0, column as u16, *header).unwrap();
    }
    wpisy.write_number(1, 0, 3692).unwrap();
    wpisy.write_number(1, 1, 42552).unwrap();
    wpisy.write_number(1, 2, 42566).unwrap();
    wpisy.write_string(1, 3, "P4 sp. z o.o.").unwrap();
    wpisy
        .write_string(1, 4, "ul. Taśmowa 7, 02-677 Warszawa")
        .unwrap();
    wpisy
        .write_string(1, 5, "spółka z ograniczoną odpowiedzialnością")
        .unwrap();
    wpisy
        .write_string(
            1,
            6,
            "decyzja Prezesa UKE nr DZC.WAP.514.50.2016.30 z dnia 23 czerwca 2016 r.",
        )
        .unwrap();
    wpisy.write_number(1, 7, 42567).unwrap();
    wpisy
        .write_string(1, 8, "DZC.WSR.5102.3263.2016.1")
        .unwrap();
    wpisy.write_string(1, 9, P4_ALT).unwrap();
    wpisy.write_string(1, 10, "aktualny").unwrap();

    wpisy.write_number(2, 0, 3693).unwrap();
    wpisy.write_number(2, 1, 46042).unwrap();
    wpisy.write_number(2, 2, 46050).unwrap();
    wpisy.write_string(2, 3, "P4 sp. z o.o.").unwrap();
    wpisy
        .write_string(2, 4, "ul. Taśmowa 7, 02-677 Warszawa")
        .unwrap();
    wpisy
        .write_string(2, 5, "spółka z ograniczoną odpowiedzialnością")
        .unwrap();
    wpisy
        .write_string(2, 6, "decyzja Prezesa UKE nr DZC.WAP.514.7.2026.2")
        .unwrap();
    wpisy.write_number(2, 7, 46051).unwrap();
    wpisy.write_string(2, 8, "DZC.WSR.5102.12.2026.1").unwrap();
    wpisy.write_string(2, 9, P4_ALT_2).unwrap();
    wpisy.write_string(2, 10, "aktualny").unwrap();

    let warunki = workbook.add_worksheet();
    warunki.set_name("Warunki wykorzystania").unwrap();
    for (column, header) in WARUNKI_HEADERS.iter().enumerate() {
        warunki.write_string(0, column as u16, *header).unwrap();
    }

    // Station 1: the P4 fixture from the UKE research, with a `Z` range in the
    // first frequency column and a `P` channel in the next (unlabeled) column.
    warunki.write_string(1, 0, P4_ALT).unwrap();
    warunki.write_number(1, 1, 4).unwrap();
    warunki.write_number(1, 2, 42552).unwrap();
    warunki.write_number(1, 3, 659).unwrap();
    warunki.write_number(1, 4, 1).unwrap();
    warunki.write_string(1, 5, "N").unwrap();
    warunki.write_string(1, 6, "KRA0082").unwrap();
    warunki.write_string(1, 7, "KRA0082").unwrap();
    warunki.write_string(1, 8, "Kraków").unwrap();
    warunki.write_string(1, 9, "Skarżyńskiego").unwrap();
    warunki.write_number(1, 10, 5).unwrap();
    warunki.write_number(1, 12, 195949).unwrap();
    warunki.write_number(1, 13, 500507).unwrap();
    warunki.write_number(1, 14, 222).unwrap();
    warunki.write_number(1, 19, 1261011).unwrap();
    warunki.write_string(1, 20, "LTE800").unwrap();
    warunki.write_string(1, 21, "Z").unwrap();
    warunki.write_number(1, 22, 37).unwrap();
    warunki.write_string(1, 23, "SR").unwrap();
    warunki.write_number(1, 24, 33).unwrap();
    warunki.write_string(1, 26, "034EA06").unwrap();
    warunki.write_string(1, 27, "005EA20").unwrap();
    warunki.write_number(1, 28, 50).unwrap();
    warunki.write_number(1, 29, 0).unwrap();
    warunki.write_number(1, 30, 200122).unwrap();
    warunki.write_number(1, 31, 500620).unwrap();
    warunki.write_number(1, 32, 3).unwrap();
    warunki
        .write_string(
            1,
            33,
            "BS3xxx | Huawei, RBS6xxx | Ericsson, FlexiMultiradio | NSN, CDUxx | Samsung",
        )
        .unwrap();
    warunki
        .write_string(1, 34, "Z,801,806,842,847,803.5,844.5,O")
        .unwrap();
    warunki.write_string(1, 35, "P,91,N").unwrap();
    warunki.write_string(1, 36, "").unwrap();

    // Station 2: a 5G700 row with a dirty frequency cell followed by a valid
    // range. The dirty token must be quarantined without dropping the row.
    warunki.write_string(2, 0, P4_ALT_2).unwrap();
    warunki.write_number(2, 1, 4).unwrap();
    warunki.write_number(2, 2, 46042).unwrap();
    warunki.write_number(2, 3, 86).unwrap();
    warunki.write_number(2, 4, 4).unwrap();
    warunki.write_string(2, 5, "M").unwrap();
    warunki.write_string(2, 6, "GDA0098").unwrap();
    warunki.write_string(2, 7, "GDA0098D").unwrap();
    warunki.write_string(2, 8, "Gdańsk").unwrap();
    warunki.write_string(2, 9, "Lubczykowa").unwrap();
    warunki.write_string(2, 10, "5/7").unwrap();
    warunki.write_number(2, 12, 183041).unwrap();
    warunki.write_number(2, 13, 542103).unwrap();
    warunki.write_number(2, 14, 135).unwrap();
    warunki.write_number(2, 15, 0).unwrap();
    warunki.write_number(2, 19, 126101).unwrap();
    warunki.write_string(2, 20, "5G700").unwrap();
    warunki.write_string(2, 21, "Z").unwrap();
    warunki.write_number(2, 22, 23).unwrap();
    warunki.write_string(2, 23, "SR").unwrap();
    warunki.write_number(2, 24, 27.7).unwrap();
    warunki.write_number(2, 25, 0).unwrap();
    warunki.write_string(2, 26, "034EA10").unwrap();
    warunki.write_string(2, 27, "008EA20").unwrap();
    warunki.write_number(2, 28, 0).unwrap();
    warunki.write_number(2, 29, 0).unwrap();
    warunki.write_number(2, 30, 183041).unwrap();
    warunki.write_number(2, 31, 542256).unwrap();
    warunki.write_number(2, 32, 3).unwrap();
    warunki
        .write_string(2, 33, "BS3xxx | Huawei, BS5xxx | Huawei, BS8xxx | ZTE")
        .unwrap();
    warunki.write_string(2, 34, "55659").unwrap();
    warunki
        .write_string(2, 35, "Z,723,728,778,783,725.5,780.5,N")
        .unwrap();

    workbook.save_to_buffer().unwrap()
}

fn zip_bytes() -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("2026-10-29_P4.xlsx", options).unwrap();
        zip.write_all(&xlsx()).unwrap();
        zip.finish().unwrap();
    }
    cursor.into_inner()
}

fn zip_file() -> NamedTempFile {
    let mut file = NamedTempFile::new().unwrap();
    file.write_all(&zip_bytes()).unwrap();
    file.flush().unwrap();
    file
}

fn parsed() -> (
    Vec<worker_runtime::sources::uke_unlicensed_equipment::EquipmentEntry>,
    Vec<EquipmentStation>,
    worker_runtime::sources::uke_unlicensed_equipment::ParseStats,
) {
    let file = zip_file();
    let mut entries = Vec::new();
    let mut stations = Vec::new();
    let stats = parse_workbook(
        file.path(),
        |entry| {
            entries.push(entry);
            Ok(())
        },
        |station| {
            stations.push(station);
            Ok(())
        },
    )
    .unwrap();
    (entries, stations, stats)
}

#[test]
fn parses_entries_stations_and_frequency_specs() {
    let (entries, stations, stats) = parsed();
    assert_eq!(stats.entries, 2);
    assert_eq!(stats.stations, 2);
    assert_eq!(stats.quarantined_frequency_tokens, 1);
    assert_eq!(stats.skipped_rows, 0);

    let first = &entries[0];
    assert_eq!(first.external_id, P4_ALT);
    assert_eq!(first.entity_name, "P4 sp. z o.o.");
    assert_eq!(first.status, "aktualny");
    assert_eq!(first.entry_no.as_deref(), Some("3692"));
    assert_eq!(
        first.entry_date,
        Some(NaiveDate::from_ymd_opt(2016, 7, 15).unwrap())
    );
    assert_eq!(
        first.planned_use_start_date,
        Some(NaiveDate::from_ymd_opt(2016, 7, 16).unwrap())
    );
    assert_eq!(
        first.application_no.as_deref(),
        Some("DZC.WSR.5102.3263.2016.1")
    );
    assert!(
        first
            .decision_text
            .as_deref()
            .unwrap()
            .contains("DZC.WAP.514.50.2016.30")
    );
    assert_eq!(first.raw["Nazwa Podmiotu"], json!("P4 sp. z o.o."));

    let second = &entries[1];
    assert_eq!(second.external_id, P4_ALT_2);
    assert_eq!(
        second.entry_date,
        Some(NaiveDate::from_ymd_opt(2026, 1, 28).unwrap())
    );

    let station = &stations[0];
    assert_eq!(station.equipment_external_id, P4_ALT);
    assert_eq!(station.station_id.as_deref(), Some("KRA0082"));
    assert_eq!(station.modification_no.as_deref(), Some("1"));
    assert_eq!(station.request_type.as_deref(), Some("N"));
    assert_eq!(station.operator_no.as_deref(), Some("4"));
    assert_eq!(station.house_no.as_deref(), Some("5"));
    assert_eq!(station.gus_code.as_deref(), Some("1261011"));
    assert_eq!(station.system_type.as_deref(), Some("LTE800"));
    assert_eq!(station.cell_type.as_deref(), Some("Z"));
    assert_eq!(station.polarization.as_deref(), Some("SR"));
    assert_eq!(station.antenna_height_m, Some(37.0));
    assert_eq!(station.erp, Some(33.0));
    assert_eq!(station.azimuth_deg, Some(50.0));
    assert_eq!(station.elevation_deg, Some(0.0));
    assert_eq!(station.area_radius_km, Some(3.0));
    assert!((station.longitude.unwrap() - 19.996_944_4).abs() < 1e-6);
    assert!((station.latitude.unwrap() - 50.085_277_8).abs() < 1e-6);
    assert_eq!(station.external_id.len(), 64);
    assert!(station.external_id.chars().all(|c| c.is_ascii_hexdigit()));

    let equipment = station.equipment.as_array().unwrap();
    assert_eq!(equipment.len(), 4);
    assert_eq!(
        equipment[0],
        json!({"model": "BS3xxx", "manufacturer": "Huawei"})
    );
    assert_eq!(
        equipment[2],
        json!({"model": "FlexiMultiradio", "manufacturer": "NSN"})
    );

    let specs = station.frequency_specs.as_array().unwrap();
    assert_eq!(specs.len(), 2);
    assert_eq!(
        specs[0],
        json!({
            "type": "Z",
            "low1": 801.0,
            "high1": 806.0,
            "low2": 842.0,
            "high2": 847.0,
            "center1": 803.5,
            "center2": 844.5,
            "flag": "O",
        })
    );
    assert_eq!(specs[1], json!({"type": "P", "channel": "91", "flag": "N"}));

    let station2 = &stations[1];
    assert_eq!(station2.station_id.as_deref(), Some("GDA0098"));
    assert_eq!(station2.house_no.as_deref(), Some("5/7"));
    assert_eq!(station2.gus_code.as_deref(), Some("0126101"));
    assert_eq!(station2.erp, Some(27.7));
    assert!((station2.longitude.unwrap() - 18.511_388_9).abs() < 1e-6);
    assert!((station2.latitude.unwrap() - 54.350_833_3).abs() < 1e-6);
    let specs2 = station2.frequency_specs.as_array().unwrap();
    assert_eq!(
        specs2,
        &[json!({
            "type": "Z",
            "low1": 723.0,
            "high1": 728.0,
            "low2": 778.0,
            "high2": 783.0,
            "center1": 725.5,
            "center2": 780.5,
            "flag": "N",
        })]
    );
    assert_eq!(
        station2.raw["quarantined_frequency_tokens"],
        json!(["55659"])
    );
}

#[test]
fn station_ids_are_stable_across_parses() {
    let (_, first, _) = parsed();
    let (_, second, _) = parsed();
    assert_eq!(
        first.iter().map(|row| &row.external_id).collect::<Vec<_>>(),
        second
            .iter()
            .map(|row| &row.external_id)
            .collect::<Vec<_>>()
    );
    assert_ne!(first[0].external_id, first[1].external_id);
}

#[test]
fn rejects_coordinates_outside_poland() {
    let mut workbook = XlsxWriter::new();
    let wpisy = workbook.add_worksheet();
    wpisy.set_name("Wpisy").unwrap();
    wpisy.write_string(0, 9, "Nr alternatywny").unwrap();
    wpisy.write_string(0, 3, "Nazwa Podmiotu").unwrap();
    wpisy.write_string(1, 9, P4_ALT).unwrap();
    wpisy.write_string(1, 3, "P4 sp. z o.o.").unwrap();

    let warunki = workbook.add_worksheet();
    warunki.set_name("Warunki wykorzystania").unwrap();
    warunki.write_string(0, 0, "Nr alternatywny").unwrap();
    warunki.write_string(0, 6, "Id stacji").unwrap();
    warunki.write_string(0, 12, "Dł geogr.").unwrap();
    warunki.write_string(0, 13, "Szer. geogr.").unwrap();
    warunki.write_string(1, 0, P4_ALT).unwrap();
    warunki.write_string(1, 6, "BAD001").unwrap();
    warunki.write_number(1, 12, 300000).unwrap();
    warunki.write_number(1, 13, 500000).unwrap();
    warunki.write_string(2, 0, P4_ALT).unwrap();
    warunki.write_string(2, 6, "BAD002").unwrap();
    warunki.write_number(2, 12, 190000).unwrap();
    warunki.write_number(2, 13, 600000).unwrap();

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("bad.xlsx", options).unwrap();
        zip.write_all(&workbook.save_to_buffer().unwrap()).unwrap();
        zip.finish().unwrap();
    }
    let mut file = NamedTempFile::new().unwrap();
    file.write_all(&cursor.into_inner()).unwrap();
    file.flush().unwrap();

    let mut stations = Vec::new();
    parse_workbook(
        file.path(),
        |_| Ok(()),
        |station| {
            stations.push(station);
            Ok(())
        },
    )
    .unwrap();

    assert_eq!(stations.len(), 2);
    assert_eq!(stations[0].longitude, None);
    assert_eq!(stations[0].latitude, Some(50.0));
    assert_eq!(stations[1].longitude, Some(19.0));
    assert_eq!(stations[1].latitude, None);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::type_complexity)]
async fn upsert_is_idempotent_updates_station_count_and_prunes(pool: PgPool) {
    let (entries, stations, _) = parsed();
    let run_start = Utc::now();
    let first = upsert(&pool, &entries, &stations, run_start).await.unwrap();
    assert_eq!(first.seen, 4);
    assert_eq!(first.changed, 4);
    assert!(!first.skipped);

    let equipment_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_equipment WHERE source = 'UKE_UNLICENSED_EQUIPMENT'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(equipment_count, 2);

    let (
        name,
        status,
        entry_date,
        planned,
        decision,
        application,
        license,
        attribution,
        confidence,
    ): (
        String,
        String,
        Option<NaiveDate>,
        Option<NaiveDate>,
        Option<String>,
        Option<String>,
        String,
        String,
        String,
    ) = sqlx::query_as(
        "SELECT entity_name, status, entry_date, planned_use_start_date, decision_text,
                application_no, license, attribution, confidence
         FROM external_equipment
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT' AND external_id = $1",
    )
    .bind(P4_ALT)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(name, "P4 sp. z o.o.");
    assert_eq!(status, "aktualny");
    assert_eq!(entry_date, NaiveDate::from_ymd_opt(2016, 7, 15));
    assert_eq!(planned, NaiveDate::from_ymd_opt(2016, 7, 16));
    assert!(decision.unwrap().contains("DZC.WAP.514.50.2016.30"));
    assert_eq!(application.as_deref(), Some("DZC.WSR.5102.3263.2016.1"));
    assert_eq!(license, "CC BY 4.0");
    assert_eq!(attribution, "Urząd Komunikacji Elektronicznej");
    assert_eq!(confidence, "HIGH");

    let station_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_equipment_stations
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(station_count, 2);

    let counts: Vec<(String, i32)> = sqlx::query_as(
        "SELECT external_id, station_count FROM external_equipment
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(counts.len(), 2);
    assert_eq!(counts[0].1, 1, "{counts:?}");
    assert_eq!(counts[1].1, 1, "{counts:?}");

    let (gus, house, lon, lat, geo_lon, geo_lat, specs, equipment): (
        Option<String>,
        Option<String>,
        Option<f64>,
        Option<f64>,
        Option<f64>,
        Option<f64>,
        Value,
        Value,
    ) = sqlx::query_as(
        "SELECT gus_code, house_no, longitude, latitude,
                ST_X(location::geometry), ST_Y(location::geometry),
                frequency_specs, equipment
         FROM external_equipment_stations
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT' AND station_id = 'KRA0082'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(gus.as_deref(), Some("1261011"));
    assert_eq!(house.as_deref(), Some("5"));
    assert!((lon.unwrap() - 19.996_944_4).abs() < 1e-6);
    assert!((lat.unwrap() - 50.085_277_8).abs() < 1e-6);
    assert!((geo_lon.unwrap() - 19.996_944_4).abs() < 1e-6);
    assert!((geo_lat.unwrap() - 50.085_277_8).abs() < 1e-6);
    assert_eq!(specs.as_array().unwrap().len(), 2);
    assert_eq!(equipment.as_array().unwrap().len(), 4);

    // A second identical snapshot must not duplicate rows.
    let second = upsert(&pool, &entries, &stations, Utc::now())
        .await
        .unwrap();
    assert_eq!(second.seen, 4);
    let (equipment_count, station_count): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_equipment
                  WHERE source = 'UKE_UNLICENSED_EQUIPMENT'),
                (SELECT count(*) FROM external_equipment_stations
                  WHERE source = 'UKE_UNLICENSED_EQUIPMENT')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(equipment_count, 2);
    assert_eq!(station_count, 2);

    // A stale station older than the run start exists in the table. One new
    // station is less than half of the current three rows, so it must survive.
    let equipment_id: uuid::Uuid = sqlx::query_scalar(
        "SELECT id FROM external_equipment
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT' AND external_id = $1",
    )
    .bind(P4_ALT)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO external_equipment_stations
             (equipment_id, source, external_id, station_id, fetched_at, updated_at)
         VALUES ($1, 'UKE_UNLICENSED_EQUIPMENT', 'stale-station', 'STALE', $2, $2)",
    )
    .bind(equipment_id)
    .bind(run_start - chrono::Duration::hours(1))
    .execute(&pool)
    .await
    .unwrap();

    let guard_run = Utc::now();
    upsert(&pool, &entries, &stations[..1], guard_run)
        .await
        .unwrap();
    let stale: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_equipment_stations
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT' AND external_id = 'stale-station'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stale, 1, "a shrunk snapshot must not prune stale rows");

    // Two new stations versus three existing rows crosses the 50% guard, so
    // the stale row is removed.
    let full_run = Utc::now();
    upsert(&pool, &entries, &stations, full_run).await.unwrap();
    let stale: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_equipment_stations
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT' AND external_id = 'stale-station'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stale, 0);
    let counts: Vec<(String, i32)> = sqlx::query_as(
        "SELECT external_id, station_count FROM external_equipment
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        counts,
        vec![(P4_ALT_2.to_string(), 1), (P4_ALT.to_string(), 1)]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn orphan_stations_are_skipped_and_counted(pool: PgPool) {
    let (entries, stations, _) = parsed();
    let run_start = Utc::now();
    upsert(&pool, &entries, &stations, run_start).await.unwrap();
    let entry_ids = load_entry_ids(&pool).await.unwrap();

    let mut orphan = stations[0].clone();
    orphan.external_id = "orphan-station".to_string();
    orphan.equipment_external_id = "MISSING-ENTRY".to_string();
    let stats = upsert_station_batch(&pool, &entry_ids, &[orphan], Utc::now())
        .await
        .unwrap();
    assert_eq!(stats.orphans, 1);
    assert_eq!(stats.written, 0);

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_equipment_stations
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 2);
}
