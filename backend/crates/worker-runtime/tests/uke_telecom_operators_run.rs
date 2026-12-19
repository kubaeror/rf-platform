use std::sync::Arc;

use blob_store::ManualImportStore;
use chrono::{NaiveDate, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::{WorkerSource, run_once};

const HEADERS: [&str; 23] = [
    "nr_pt",
    "data_wpisu_do_rejestru",
    "data_wykreslenia_z_rejestru",
    "nazwa_pt",
    "nip",
    "forma_prawna",
    "kraj",
    "wojewodztwo",
    "powiat",
    "gmina",
    "kod_pocztowy",
    "miejscowosc",
    "ulica",
    "nr_domu",
    "nr_lokalu",
    "dzialalnosci_uslugi",
    "dzialalnosci_sieci",
    "obszar_dzialalnosci",
    "adres_strony_www",
    "planowana_data_rozpoczecia_dzialalnosci",
    "planowana_data_zakonczenia_dzialalnosci",
    "data_wplywu_wniosku_o_wpis",
    "dzialalnosc_prawo_telekomunikacyjne",
];

const MOBILE_NETWORK: &str = "Standardowa sieć komórkowa (np. 2G, 3G, 4G, 5G)";

#[allow(clippy::type_complexity)]
type MockResponse = (&'static str, Vec<(&'static str, &'static str)>, Vec<u8>);

/// Builds a full 23-column register row, overriding only the named columns.
fn row(overrides: &[(&str, &str)]) -> Vec<String> {
    let mut values = vec![String::new(); HEADERS.len()];
    for (name, value) in overrides {
        let index = HEADERS
            .iter()
            .position(|header| header == name)
            .unwrap_or_else(|| panic!("unknown fixture column {name}"));
        values[index] = (*value).to_string();
    }
    values
}

/// Writes the source layout: UTF-8 BOM, semicolon delimiter, 23 columns.
fn csv(rows: &[Vec<String>]) -> Vec<u8> {
    let mut writer = csv::WriterBuilder::new()
        .delimiter(b';')
        .from_writer(Vec::new());
    writer.write_record(HEADERS).unwrap();
    for values in rows {
        assert_eq!(values.len(), HEADERS.len());
        writer.write_record(values).unwrap();
    }
    let body = writer.into_inner().unwrap();
    let mut bytes = Vec::with_capacity(body.len() + '\u{feff}'.len_utf8());
    bytes.extend_from_slice("\u{feff}".as_bytes());
    bytes.extend_from_slice(&body);
    bytes
}

fn sample_rows() -> Vec<Vec<String>> {
    vec![
        row(&[
            ("nr_pt", "1"),
            ("data_wpisu_do_rejestru", "2006-01-01"),
            ("nazwa_pt", "Orange Polska S.A."),
            ("nip", "5261040828"),
            ("forma_prawna", "spółka akcyjna"),
            ("kraj", "POLSKA"),
            ("wojewodztwo", "MAZOWIECKIE"),
            ("powiat", "m.st. Warszawa"),
            ("gmina", "Warszawa"),
            ("kod_pocztowy", "02-326"),
            ("miejscowosc", "Warszawa"),
            ("ulica", "al. Jerozolimskie"),
            ("nr_domu", "160"),
            ("dzialalnosci_uslugi", "Usługa A, Usługa B"),
            (
                "dzialalnosci_sieci",
                "Standardowa sieć komórkowa (np. 2G, 3G, 4G, 5G), Sieć stacjonarna",
            ),
            ("obszar_dzialalnosci", "POLSKA"),
            ("adres_strony_www", "www.orange.pl"),
            ("data_wplywu_wniosku_o_wpis", "2005-12-01"),
            ("dzialalnosc_prawo_telekomunikacyjne", "TAK"),
        ]),
        row(&[
            ("nr_pt", "2"),
            ("data_wpisu_do_rejestru", "2010-05-05"),
            ("data_wykreslenia_z_rejestru", "2026-12-02"),
            ("nazwa_pt", "Petrotel Sp. z o.o."),
            ("nip", "1234567890"),
            ("forma_prawna", "spółka z ograniczoną odpowiedzialnością"),
            ("kraj", "POLSKA"),
            ("wojewodztwo", "DOLNOŚLĄSKIE"),
            ("dzialalnosci_uslugi", "Usługa D"),
            ("dzialalnosci_sieci", "Sieć stacjonarna"),
            ("adres_strony_www", "Nie posiada"),
            ("data_wplywu_wniosku_o_wpis", "2010-04-01"),
            ("dzialalnosc_prawo_telekomunikacyjne", "TAK"),
        ]),
    ]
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
    format!("http://{address}/operators.csv")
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
    format!("http://{address}/operators.csv")
}

async fn set_source_url(pool: &PgPool, url: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = 10
         WHERE key = 'UKE_TELECOM_OPERATORS'",
    )
    .bind(url)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
#[allow(clippy::type_complexity)]
async fn operators_run_downloads_and_upserts(pool: PgPool) {
    let captured = Arc::new(Mutex::new(None));
    let url = mock_http(
        "200 OK",
        vec![
            ("Content-Type", "text/csv; charset=utf-8"),
            ("ETag", "\"v1\""),
        ],
        csv(&sample_rows()),
        captured,
    )
    .await;
    set_source_url(&pool, &url).await;

    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::UkeTelecomOperators)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 2);
    assert_eq!(stats.changed, 2);
    assert!(!stats.skipped);

    let (rows, heartbeat, last_success, freshness): (
        i64,
        String,
        Option<chrono::DateTime<Utc>>,
        Option<chrono::DateTime<Utc>>,
    ) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_operators
                  WHERE source = 'UKE_TELECOM_OPERATORS'),
                (SELECT status FROM worker_heartbeats
                  WHERE worker = 'uke-telecom-operators-worker'),
                (SELECT last_success_at FROM worker_heartbeats
                  WHERE worker = 'uke-telecom-operators-worker'),
                (SELECT last_success_at FROM source_freshness
                  WHERE source_key = 'UKE_TELECOM_OPERATORS')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 2);
    assert_eq!(heartbeat, "OK");
    assert!(last_success.is_some());
    assert!(freshness.is_some());

    let (
        name,
        nip,
        status,
        services,
        networks,
        website,
        entry_date,
        removal_date,
        raw,
        license,
        attribution,
        confidence,
    ): (
        String,
        Option<String>,
        String,
        Value,
        Value,
        Option<String>,
        Option<NaiveDate>,
        Option<NaiveDate>,
        Value,
        String,
        String,
        String,
    ) = sqlx::query_as(
        "SELECT name, nip, status, services, networks, website, entry_date,
                removal_date, raw, license, attribution, confidence
         FROM external_operators
         WHERE source = 'UKE_TELECOM_OPERATORS' AND external_id = '1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(name, "Orange Polska S.A.");
    assert_eq!(nip.as_deref(), Some("5261040828"));
    assert_eq!(status, "active");
    assert_eq!(services, json!(["Usługa A", "Usługa B"]));
    assert_eq!(networks, json!([MOBILE_NETWORK, "Sieć stacjonarna"]));
    assert_eq!(website.as_deref(), Some("https://www.orange.pl"));
    assert_eq!(entry_date, NaiveDate::from_ymd_opt(2006, 1, 1));
    assert_eq!(removal_date, None);
    assert_eq!(raw.as_object().unwrap().len(), 23);
    assert_eq!(raw["nip"], json!("5261040828"));
    assert_eq!(license, "CC0 1.0");
    assert_eq!(attribution, "Urząd Komunikacji Elektronicznej");
    assert_eq!(confidence, "HIGH");

    let removed: String = sqlx::query_scalar(
        "SELECT status FROM external_operators
         WHERE source = 'UKE_TELECOM_OPERATORS' AND external_id = '2'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(removed, "removed", "removed register rows are kept");

    let (cache, run): (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM fetch_cache
                  WHERE source_key = 'UKE_TELECOM_OPERATORS'),
                (SELECT status FROM worker_runs
                 WHERE worker = 'uke-telecom-operators-worker'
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
async fn operators_304_does_not_rewrite_rows(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let url = mock_sequence(
        vec![
            (
                "200 OK",
                vec![
                    ("ETag", "\"v1\""),
                    ("Last-Modified", "Wed, 03 Dec 2026 10:00:00 GMT"),
                ],
                csv(&sample_rows()),
            ),
            ("304 Not Modified", vec![], Vec::new()),
        ],
        captured.clone(),
    )
    .await;
    set_source_url(&pool, &url).await;
    let store = ManualImportStore::in_memory();
    run_once(&pool, &store, WorkerSource::UkeTelecomOperators)
        .await
        .unwrap()
        .unwrap();

    let before: Vec<(String, chrono::DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, fetched_at FROM external_operators
         WHERE source = 'UKE_TELECOM_OPERATORS' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let first_success: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM worker_heartbeats
         WHERE worker = 'uke-telecom-operators-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(first_success.is_some());

    let stats = run_once(&pool, &store, WorkerSource::UkeTelecomOperators)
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
        "SELECT external_id, fetched_at FROM external_operators
         WHERE source = 'UKE_TELECOM_OPERATORS' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(after, before, "304 must not rewrite operator rows");
    let cache: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'UKE_TELECOM_OPERATORS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, "NOT_MODIFIED");
    let (status, second_success): (String, Option<chrono::DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, last_success_at FROM worker_heartbeats
         WHERE worker = 'uke-telecom-operators-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "OK");
    assert!(second_success > first_success);
    let freshness: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness
         WHERE source_key = 'UKE_TELECOM_OPERATORS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(freshness > first_success);
    let run: String = sqlx::query_scalar(
        "SELECT status FROM worker_runs
         WHERE worker = 'uke-telecom-operators-worker' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, "OK");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn operators_429_sets_next_allowed_and_returns_error(pool: PgPool) {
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
    let error = run_once(&pool, &store, WorkerSource::UkeTelecomOperators)
        .await
        .expect_err("429 must fail the run");
    assert!(error.to_string().contains("rate"));

    let next_allowed: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_budget WHERE source_key = 'UKE_TELECOM_OPERATORS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(next_allowed.is_some_and(|value| value > Utc::now()));
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_operators WHERE source = 'UKE_TELECOM_OPERATORS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 0);
    let (heartbeat, cache): (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats
                  WHERE worker = 'uke-telecom-operators-worker'),
                (SELECT status FROM fetch_cache
                  WHERE source_key = 'UKE_TELECOM_OPERATORS')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "FAILED");
    assert_eq!(cache, "RATE_LIMITED");
    let run: String = sqlx::query_scalar(
        "SELECT status FROM worker_runs
         WHERE worker = 'uke-telecom-operators-worker' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, "FAILED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn exhausted_budget_skips_http_and_does_not_mark_success(pool: PgPool) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, daily_budget = 0, refresh_interval_secs = 0
         WHERE key = 'UKE_TELECOM_OPERATORS'",
    )
    .bind(format!("http://{address}/operators.csv"))
    .execute(&pool)
    .await
    .unwrap();

    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::UkeTelecomOperators)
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
         WHERE worker = 'uke-telecom-operators-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "DEGRADED");
    assert!(success.is_none());
    let run: String = sqlx::query_scalar(
        "SELECT status FROM worker_runs
         WHERE worker = 'uke-telecom-operators-worker' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, "DEGRADED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn empty_200_records_cache_error_and_keeps_last_good_snapshot(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let url = mock_sequence(
        vec![
            ("200 OK", vec![("ETag", "\"v1\"")], csv(&sample_rows())),
            ("200 OK", vec![("ETag", "\"v2\"")], csv(&[])),
        ],
        captured,
    )
    .await;
    set_source_url(&pool, &url).await;

    let store = ManualImportStore::in_memory();
    run_once(&pool, &store, WorkerSource::UkeTelecomOperators)
        .await
        .unwrap()
        .unwrap();
    let (first_etag, first_hash): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT etag, content_sha256 FROM fetch_cache
         WHERE source_key = 'UKE_TELECOM_OPERATORS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(first_etag.as_deref(), Some("\"v1\""));
    assert!(first_hash.is_some());

    let error = run_once(&pool, &store, WorkerSource::UkeTelecomOperators)
        .await
        .expect_err("a CSV without operator rows must fail");
    assert!(error.to_string().contains("no valid operator rows"));

    let cache: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'UKE_TELECOM_OPERATORS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, "ERROR");
    let (etag, hash): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT etag, content_sha256 FROM fetch_cache
         WHERE source_key = 'UKE_TELECOM_OPERATORS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(etag, first_etag, "failed 200 must keep the last good ETag");
    assert_eq!(hash, first_hash, "failed 200 must keep the last good hash");

    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_operators WHERE source = 'UKE_TELECOM_OPERATORS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 2, "the last good snapshot must survive");
    let (heartbeat, heartbeat_error): (String, Option<String>) = sqlx::query_as(
        "SELECT status, last_error FROM worker_heartbeats
         WHERE worker = 'uke-telecom-operators-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "FAILED");
    assert!(heartbeat_error.unwrap().contains("no valid operator rows"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_error_does_not_persist_the_source_url(pool: PgPool) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = 'http://127.0.0.1:9/secret-token.csv',
             refresh_interval_secs = 0, daily_budget = 10
         WHERE key = 'UKE_TELECOM_OPERATORS'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::UkeTelecomOperators)
        .await
        .expect_err("connection refused must fail");
    assert!(!error.to_string().contains("127.0.0.1"));
    assert!(!error.to_string().contains("secret-token"));

    let (heartbeat_error, freshness_error): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT (SELECT last_error FROM worker_heartbeats
                  WHERE worker = 'uke-telecom-operators-worker'),
                (SELECT last_error FROM source_freshness
                  WHERE source_key = 'UKE_TELECOM_OPERATORS')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    for message in [heartbeat_error, freshness_error].into_iter().flatten() {
        assert!(!message.contains("127.0.0.1"), "persisted URL: {message}");
        assert!(
            !message.contains("secret-token"),
            "persisted secret: {message}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn operators_identical_200_hash_skips_rewrite_and_changed_200_writes(pool: PgPool) {
    let original = csv(&sample_rows());
    let mut changed_rows = sample_rows();
    changed_rows[0][3] = "Orange Polska S.A. v2".to_string();
    let changed = csv(&changed_rows);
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
    let first = run_once(&pool, &store, WorkerSource::UkeTelecomOperators)
        .await
        .unwrap()
        .unwrap();
    assert!(first.seen > 0);
    let before: Vec<(String, String, chrono::DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, name, updated_at FROM external_operators
         WHERE source = 'UKE_TELECOM_OPERATORS' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    let second = run_once(&pool, &store, WorkerSource::UkeTelecomOperators)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.seen, 0, "identical 200 CSV skips parse/upsert");
    assert_eq!(second.changed, 0);
    let after: Vec<(String, String, chrono::DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, name, updated_at FROM external_operators
         WHERE source = 'UKE_TELECOM_OPERATORS' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(after, before, "identical 200 CSV does not rewrite rows");
    let cache: (String, Option<String>, Option<i32>) = sqlx::query_as(
        "SELECT status, etag, length(content_sha256)::int
         FROM fetch_cache WHERE source_key = 'UKE_TELECOM_OPERATORS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "NOT_MODIFIED");
    assert_eq!(cache.1.as_deref(), Some("\"v1\""));
    assert_eq!(cache.2, Some(64));

    let third = run_once(&pool, &store, WorkerSource::UkeTelecomOperators)
        .await
        .unwrap()
        .unwrap();
    assert!(third.seen > 0);
    assert!(third.changed > 0);
    let name: String = sqlx::query_scalar(
        "SELECT name FROM external_operators
         WHERE source = 'UKE_TELECOM_OPERATORS' AND name = 'Orange Polska S.A. v2'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(name, "Orange Polska S.A. v2");
    let cache: (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache WHERE source_key = 'UKE_TELECOM_OPERATORS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "OK");
    assert_eq!(cache.1.as_deref(), Some("\"v3\""));
}
