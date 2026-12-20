//! End-to-end UKE equipment worker run against a local mock HTTP server.

use std::io::{Cursor, Write};
use std::sync::Arc;

use blob_store::ManualImportStore;
use chrono::Utc;
use rust_xlsxwriter::Workbook as XlsxWriter;
use serde_json::Value;
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::{WorkerSource, run_once};

const P4_ALT: &str = "REJ/4/0659/1/16";
const P4_ALT_2: &str = "REJ/4/0086/4/26";

#[allow(clippy::type_complexity)]
type MockResponse = (&'static str, Vec<(&'static str, &'static str)>, Vec<u8>);

fn xlsx_with_city(city: &str) -> Vec<u8> {
    let mut workbook = XlsxWriter::new();
    let wpisy = workbook.add_worksheet();
    wpisy.set_name("Wpisy").unwrap();
    let entry_headers = [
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
    for (column, header) in entry_headers.iter().enumerate() {
        wpisy.write_string(0, column as u16, *header).unwrap();
    }
    let entries = [(3692, 42566, P4_ALT, 42567), (3693, 46050, P4_ALT_2, 46051)];
    for (row, (entry_no, entry_date, alt, planned)) in entries.iter().enumerate() {
        let row = row as u32 + 1;
        wpisy.write_number(row, 0, *entry_no).unwrap();
        wpisy.write_number(row, 1, *entry_date - 14).unwrap();
        wpisy.write_number(row, 2, *entry_date).unwrap();
        wpisy.write_string(row, 3, "P4 sp. z o.o.").unwrap();
        wpisy
            .write_string(row, 4, "ul. Taśmowa 7, 02-677 Warszawa")
            .unwrap();
        wpisy
            .write_string(row, 5, "spółka z ograniczoną odpowiedzialnością")
            .unwrap();
        wpisy
            .write_string(row, 6, "decyzja Prezesa UKE nr DZC.WAP.514.50.2016.30")
            .unwrap();
        wpisy.write_number(row, 7, *planned).unwrap();
        wpisy
            .write_string(row, 8, "DZC.WSR.5102.3263.2016.1")
            .unwrap();
        wpisy.write_string(row, 9, *alt).unwrap();
        wpisy.write_string(row, 10, "aktualny").unwrap();
    }

    let warunki = workbook.add_worksheet();
    warunki.set_name("Warunki wykorzystania").unwrap();
    let station_headers = [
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
    for (column, header) in station_headers.iter().enumerate() {
        warunki.write_string(0, column as u16, *header).unwrap();
    }

    warunki.write_string(1, 0, P4_ALT).unwrap();
    warunki.write_number(1, 1, 4).unwrap();
    warunki.write_number(1, 2, 42552).unwrap();
    warunki.write_number(1, 4, 1).unwrap();
    warunki.write_string(1, 5, "N").unwrap();
    warunki.write_string(1, 6, "KRA0082").unwrap();
    warunki.write_string(1, 7, "KRA0082").unwrap();
    warunki.write_string(1, 8, city).unwrap();
    warunki.write_string(1, 9, "Skarżyńskiego").unwrap();
    warunki.write_number(1, 10, 5).unwrap();
    warunki.write_number(1, 12, 195949).unwrap();
    warunki.write_number(1, 13, 500507).unwrap();
    warunki.write_number(1, 19, 1261011).unwrap();
    warunki.write_string(1, 20, "LTE800").unwrap();
    warunki.write_string(1, 21, "Z").unwrap();
    warunki.write_number(1, 22, 37).unwrap();
    warunki.write_string(1, 23, "SR").unwrap();
    warunki.write_number(1, 24, 33).unwrap();
    warunki
        .write_string(1, 33, "BS3xxx | Huawei, RBS6xxx | Ericsson")
        .unwrap();
    warunki
        .write_string(1, 34, "Z,801,806,842,847,803.5,844.5,O")
        .unwrap();

    warunki.write_string(2, 0, P4_ALT_2).unwrap();
    warunki.write_number(2, 1, 4).unwrap();
    warunki.write_number(2, 4, 4).unwrap();
    warunki.write_string(2, 5, "M").unwrap();
    warunki.write_string(2, 6, "GDA0098").unwrap();
    warunki.write_string(2, 8, "Gdańsk").unwrap();
    warunki.write_number(2, 10, 5).unwrap();
    warunki.write_number(2, 12, 183041).unwrap();
    warunki.write_number(2, 13, 542103).unwrap();
    warunki.write_number(2, 19, 2261011).unwrap();
    warunki.write_string(2, 20, "5G700").unwrap();
    warunki.write_string(2, 21, "Z").unwrap();
    warunki.write_number(2, 22, 23).unwrap();
    warunki.write_string(2, 23, "SR").unwrap();
    warunki.write_number(2, 24, 27.7).unwrap();
    warunki.write_string(2, 33, "BS8xxx | ZTE").unwrap();
    warunki.write_string(2, 34, "55659").unwrap();
    warunki
        .write_string(2, 35, "Z,723,728,778,783,725.5,780.5,N")
        .unwrap();

    workbook.save_to_buffer().unwrap()
}

fn zip_bytes() -> Vec<u8> {
    zip_bytes_with_city("Kraków")
}

fn zip_bytes_with_city(city: &str) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("2026-10-29_P4.xlsx", options).unwrap();
        zip.write_all(&xlsx_with_city(city)).unwrap();
        zip.finish().unwrap();
    }
    cursor.into_inner()
}

async fn mock_http(
    status: &'static str,
    headers: Vec<(&'static str, &'static str)>,
    body: Vec<u8>,
    captured: Arc<Mutex<Option<String>>>,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = vec![0u8; 8192];
        let read = stream.read(&mut request).await.unwrap();
        *captured.lock().await = Some(String::from_utf8_lossy(&request[..read]).to_string());

        let mut response = format!("HTTP/1.1 {status}\r\n");
        for (name, value) in headers {
            response.push_str(&format!("{name}: {value}\r\n"));
        }
        response.push_str(&format!(
            "Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        ));
        stream.write_all(response.as_bytes()).await.unwrap();
        stream.write_all(&body).await.unwrap();
    });
    format!("http://{address}/equipment.zip")
}

async fn mock_sequence(responses: Vec<MockResponse>, captured: Arc<Mutex<Vec<String>>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for (status, headers, body) in responses {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = vec![0u8; 8192];
            let read = stream.read(&mut request).await.unwrap();
            captured
                .lock()
                .await
                .push(String::from_utf8_lossy(&request[..read]).to_string());

            let mut response = format!("HTTP/1.1 {status}\r\n");
            for (name, value) in headers {
                response.push_str(&format!("{name}: {value}\r\n"));
            }
            response.push_str(&format!(
                "Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            ));
            stream.write_all(response.as_bytes()).await.unwrap();
            stream.write_all(&body).await.unwrap();
        }
    });
    format!("http://{address}/equipment.zip")
}

async fn set_source_url(pool: &PgPool, url: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = 10
         WHERE key = 'UKE_UNLICENSED_EQUIPMENT'",
    )
    .bind(url)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn equipment_run_downloads_and_upserts(pool: PgPool) {
    let captured = Arc::new(Mutex::new(None));
    let url = mock_http(
        "200 OK",
        vec![("Content-Type", "application/zip"), ("ETag", "\"v1\"")],
        zip_bytes(),
        captured,
    )
    .await;
    set_source_url(&pool, &url).await;

    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::UkeUnlicensedEquipment)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 4, "two entries plus two stations");
    assert_eq!(stats.changed, 4);
    assert!(!stats.skipped);

    let (entries, stations, heartbeat, last_success, freshness): (
        i64,
        i64,
        String,
        Option<chrono::DateTime<Utc>>,
        Option<chrono::DateTime<Utc>>,
    ) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_equipment
                  WHERE source = 'UKE_UNLICENSED_EQUIPMENT'),
                (SELECT count(*) FROM external_equipment_stations
                  WHERE source = 'UKE_UNLICENSED_EQUIPMENT'),
                (SELECT status FROM worker_heartbeats
                  WHERE worker = 'uke-unlicensed-equipment-worker'),
                (SELECT last_success_at FROM worker_heartbeats
                  WHERE worker = 'uke-unlicensed-equipment-worker'),
                (SELECT last_success_at FROM source_freshness
                  WHERE source_key = 'UKE_UNLICENSED_EQUIPMENT')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(entries, 2);
    assert_eq!(stations, 2);
    assert_eq!(heartbeat, "OK");
    assert!(last_success.is_some());
    assert!(freshness.is_some());

    let (counts, specs, equipment): (Vec<i32>, Value, Value) = sqlx::query_as(
        "SELECT array_agg(station_count ORDER BY external_id),
                (SELECT frequency_specs FROM external_equipment_stations
                  WHERE source = 'UKE_UNLICENSED_EQUIPMENT' AND station_id = 'KRA0082'),
                (SELECT equipment FROM external_equipment_stations
                  WHERE source = 'UKE_UNLICENSED_EQUIPMENT' AND station_id = 'KRA0082')
         FROM external_equipment
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let (geo_lon, geo_lat): (f64, f64) = sqlx::query_as(
        "SELECT ST_X(location::geometry), ST_Y(location::geometry)
         FROM external_equipment_stations
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT' AND station_id = 'KRA0082'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, vec![1, 1]);
    assert_eq!(specs.as_array().unwrap().len(), 1);
    assert_eq!(equipment.as_array().unwrap().len(), 2);
    assert!((geo_lon - 19.996_944_4).abs() < 1e-6);
    assert!((geo_lat - 50.085_277_8).abs() < 1e-6);

    let quarantined: Value = sqlx::query_scalar(
        "SELECT raw->'quarantined_frequency_tokens'
         FROM external_equipment_stations
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT' AND station_id = 'GDA0098'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(quarantined, serde_json::json!(["55659"]));

    let (cache, run): (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM fetch_cache
                  WHERE source_key = 'UKE_UNLICENSED_EQUIPMENT'),
                (SELECT status FROM worker_runs
                 WHERE worker = 'uke-unlicensed-equipment-worker'
                 ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, "OK");
    assert_eq!(run, "OK");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn equipment_304_does_not_rewrite_rows(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let url = mock_sequence(
        vec![
            (
                "200 OK",
                vec![
                    ("ETag", "\"v1\""),
                    ("Last-Modified", "Wed, 03 Dec 2026 10:00:00 GMT"),
                ],
                zip_bytes(),
            ),
            ("304 Not Modified", vec![], Vec::new()),
        ],
        captured.clone(),
    )
    .await;
    set_source_url(&pool, &url).await;
    let store = ManualImportStore::in_memory();
    run_once(&pool, &store, WorkerSource::UkeUnlicensedEquipment)
        .await
        .unwrap()
        .unwrap();

    let before: Vec<(String, chrono::DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, fetched_at FROM external_equipment
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let before_stations: Vec<(String, chrono::DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, fetched_at FROM external_equipment_stations
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let first_success: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM worker_heartbeats
         WHERE worker = 'uke-unlicensed-equipment-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(first_success.is_some());

    let stats = run_once(&pool, &store, WorkerSource::UkeUnlicensedEquipment)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 0);
    assert_eq!(stats.changed, 0);

    let requests = captured.lock().await.clone();
    assert_eq!(requests.len(), 2);
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("if-none-match: \"v1\""),
        "conditional ETag missing: {}",
        requests[1]
    );

    let after: Vec<(String, chrono::DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, fetched_at FROM external_equipment
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let after_stations: Vec<(String, chrono::DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, fetched_at FROM external_equipment_stations
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(after, before, "304 must not rewrite equipment entries");
    assert_eq!(
        after_stations, before_stations,
        "304 must not rewrite equipment stations"
    );
    let cache: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'UKE_UNLICENSED_EQUIPMENT'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, "NOT_MODIFIED");
    let (status, second_success): (String, Option<chrono::DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, last_success_at FROM worker_heartbeats
         WHERE worker = 'uke-unlicensed-equipment-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "OK");
    assert!(second_success > first_success);
    let run: String = sqlx::query_scalar(
        "SELECT status FROM worker_runs
         WHERE worker = 'uke-unlicensed-equipment-worker' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, "OK");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn equipment_429_sets_next_allowed_and_returns_error(pool: PgPool) {
    let captured = Arc::new(Mutex::new(None));
    let url = mock_http(
        "429 Too Many Requests",
        vec![("Retry-After", "60")],
        Vec::new(),
        captured,
    )
    .await;
    set_source_url(&pool, &url).await;

    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::UkeUnlicensedEquipment)
        .await
        .expect_err("429 must fail the run");
    assert!(error.to_string().contains("rate"));

    let next_allowed: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_budget
         WHERE source_key = 'UKE_UNLICENSED_EQUIPMENT'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(next_allowed.is_some_and(|value| value > Utc::now()));
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_equipment
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 0);
    let (heartbeat, cache): (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats
                  WHERE worker = 'uke-unlicensed-equipment-worker'),
                (SELECT status FROM fetch_cache
                  WHERE source_key = 'UKE_UNLICENSED_EQUIPMENT')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "FAILED");
    assert_eq!(cache, "RATE_LIMITED");
    let run: String = sqlx::query_scalar(
        "SELECT status FROM worker_runs
         WHERE worker = 'uke-unlicensed-equipment-worker' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, "FAILED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn exhausted_budget_skips_http(pool: PgPool) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, daily_budget = 0, refresh_interval_secs = 0
         WHERE key = 'UKE_UNLICENSED_EQUIPMENT'",
    )
    .bind(format!("http://{address}/equipment.zip"))
    .execute(&pool)
    .await
    .unwrap();

    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::UkeUnlicensedEquipment)
        .await
        .unwrap()
        .unwrap();
    assert!(stats.skipped);
    assert_eq!(stats.seen, 0);

    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), listener.accept())
            .await
            .is_err(),
        "budget exhaustion must not contact the server"
    );

    let (heartbeat, success): (String, Option<chrono::DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, last_success_at FROM worker_heartbeats
         WHERE worker = 'uke-unlicensed-equipment-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "DEGRADED");
    assert!(success.is_none());
    let run: String = sqlx::query_scalar(
        "SELECT status FROM worker_runs
         WHERE worker = 'uke-unlicensed-equipment-worker' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, "DEGRADED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn corrupt_200_records_cache_error_and_keeps_last_good_snapshot(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let url = mock_sequence(
        vec![
            ("200 OK", vec![("ETag", "\"v1\"")], zip_bytes()),
            (
                "200 OK",
                vec![("ETag", "\"v2\"")],
                b"this is not a zip archive".to_vec(),
            ),
        ],
        captured,
    )
    .await;
    set_source_url(&pool, &url).await;
    let store = ManualImportStore::in_memory();
    run_once(&pool, &store, WorkerSource::UkeUnlicensedEquipment)
        .await
        .unwrap()
        .unwrap();

    let error = run_once(&pool, &store, WorkerSource::UkeUnlicensedEquipment)
        .await
        .expect_err("a corrupt archive must fail the run");
    assert!(error.to_string().to_ascii_lowercase().contains("zip"));

    let cache: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'UKE_UNLICENSED_EQUIPMENT'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, "ERROR");
    let (etag, hash): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT etag, content_sha256 FROM fetch_cache
         WHERE source_key = 'UKE_UNLICENSED_EQUIPMENT'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        etag.as_deref(),
        Some("\"v1\""),
        "failed 200 keeps the last good ETag"
    );
    assert!(hash.is_some(), "failed 200 keeps the last good hash");
    let (entries, stations): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_equipment
                  WHERE source = 'UKE_UNLICENSED_EQUIPMENT'),
                (SELECT count(*) FROM external_equipment_stations
                  WHERE source = 'UKE_UNLICENSED_EQUIPMENT')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(entries, 2, "the last good snapshot must survive");
    assert_eq!(stations, 2, "the last good snapshot must survive");
    let heartbeat: String = sqlx::query_scalar(
        "SELECT status FROM worker_heartbeats
         WHERE worker = 'uke-unlicensed-equipment-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "FAILED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn equipment_identical_200_hash_skips_rewrite_and_changed_200_writes(pool: PgPool) {
    let original = zip_bytes();
    let changed = zip_bytes_with_city("Kraków v2");
    let captured = Arc::new(Mutex::new(Vec::new()));
    let url = mock_sequence(
        vec![
            ("200 OK", vec![("ETag", "\"v1\"")], original.clone()),
            ("200 OK", vec![("ETag", "\"v2\"")], original),
            ("200 OK", vec![("ETag", "\"v3\"")], changed),
        ],
        captured.clone(),
    )
    .await;
    set_source_url(&pool, &url).await;
    let store = ManualImportStore::in_memory();
    let first = run_once(&pool, &store, WorkerSource::UkeUnlicensedEquipment)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.seen, 4);
    let before: Vec<(String, chrono::DateTime<Utc>, chrono::DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, fetched_at, updated_at FROM external_equipment
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let before_stations: Vec<(String, chrono::DateTime<Utc>, chrono::DateTime<Utc>)> =
        sqlx::query_as(
            "SELECT external_id, fetched_at, updated_at FROM external_equipment_stations
             WHERE source = 'UKE_UNLICENSED_EQUIPMENT' ORDER BY external_id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();

    let second = run_once(&pool, &store, WorkerSource::UkeUnlicensedEquipment)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.seen, 0, "identical 200 ZIP skips parse/upsert");
    assert_eq!(second.changed, 0);
    let after: Vec<(String, chrono::DateTime<Utc>, chrono::DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, fetched_at, updated_at FROM external_equipment
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let after_stations: Vec<(String, chrono::DateTime<Utc>, chrono::DateTime<Utc>)> =
        sqlx::query_as(
            "SELECT external_id, fetched_at, updated_at FROM external_equipment_stations
             WHERE source = 'UKE_UNLICENSED_EQUIPMENT' ORDER BY external_id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(after, before, "identical 200 ZIP does not rewrite entries");
    assert_eq!(
        after_stations, before_stations,
        "identical 200 ZIP does not rewrite stations"
    );
    let cache: (String, Option<String>, Option<i32>) = sqlx::query_as(
        "SELECT status, etag, length(content_sha256)::int
         FROM fetch_cache WHERE source_key = 'UKE_UNLICENSED_EQUIPMENT'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "NOT_MODIFIED");
    assert_eq!(cache.1.as_deref(), Some("\"v1\""));
    assert_eq!(cache.2, Some(64));

    let third = run_once(&pool, &store, WorkerSource::UkeUnlicensedEquipment)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(third.seen, 4);
    assert_eq!(third.changed, 4);
    let city: String = sqlx::query_scalar(
        "SELECT city FROM external_equipment_stations
         WHERE source = 'UKE_UNLICENSED_EQUIPMENT' AND station_id = 'KRA0082'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(city, "Kraków v2");
    let cache: (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache WHERE source_key = 'UKE_UNLICENSED_EQUIPMENT'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "OK");
    assert_eq!(cache.1.as_deref(), Some("\"v3\""));
}
