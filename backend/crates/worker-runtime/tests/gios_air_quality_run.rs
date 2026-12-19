//! End-to-end GIOŚ air-quality worker tests against a mock v1 API.
//!
//! Run with a local PostGIS database:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p worker-runtime --test gios_air_quality_run -- --ignored`

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use blob_store::ManualImportStore;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::{WorkerSource, run_once};

const STATION_LIST_ENDPOINT: &str =
    "https://api.gios.gov.pl/pjp-api/v1/rest/station/findAll?page=0&size=1000";

#[derive(Clone)]
struct MockReply {
    status: &'static str,
    body: Vec<u8>,
    delay: Duration,
}

impl MockReply {
    fn ok(body: Vec<u8>) -> Self {
        Self {
            status: "200 OK",
            body,
            delay: Duration::ZERO,
        }
    }

    fn status(status: &'static str) -> Self {
        Self {
            status,
            body: Vec::new(),
            delay: Duration::ZERO,
        }
    }
}

struct MockState {
    pages: Mutex<Vec<Vec<Value>>>,
    indices: Mutex<HashMap<String, MockReply>>,
    requests: Mutex<Vec<String>>,
    active: AtomicUsize,
    max_active: AtomicUsize,
    delay: Duration,
}

struct MockGios {
    base_url: String,
    state: Arc<MockState>,
}

impl MockGios {
    async fn start(
        pages: Vec<Vec<Value>>,
        indices: HashMap<String, MockReply>,
        delay: Duration,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let state = Arc::new(MockState {
            pages: Mutex::new(pages),
            indices: Mutex::new(indices),
            requests: Mutex::new(Vec::new()),
            active: AtomicUsize::new(0),
            max_active: AtomicUsize::new(0),
            delay,
        });
        let server_state = state.clone();
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let connection_state = server_state.clone();
                tokio::spawn(async move {
                    serve_once(stream, connection_state).await;
                });
            }
        });
        Self {
            base_url: format!("http://{address}/pjp-api/v1/rest"),
            state,
        }
    }

    async fn set_indices(&self, indices: HashMap<String, MockReply>) {
        *self.state.indices.lock().await = indices;
    }

    async fn set_pages(&self, pages: Vec<Vec<Value>>) {
        *self.state.pages.lock().await = pages;
    }

    async fn requests(&self) -> Vec<String> {
        self.state.requests.lock().await.clone()
    }

    fn max_active(&self) -> usize {
        self.state.max_active.load(Ordering::SeqCst)
    }
}

async fn serve_once(mut stream: tokio::net::TcpStream, state: Arc<MockState>) {
    let mut buffer = vec![0u8; 16 * 1024];
    let Ok(read) = stream.read(&mut buffer).await else {
        return;
    };
    let request = String::from_utf8_lossy(&buffer[..read]);
    let Some(path) = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
    else {
        return;
    };
    state.requests.lock().await.push(path.to_string());

    let current = state.active.fetch_add(1, Ordering::SeqCst) + 1;
    state.max_active.fetch_max(current, Ordering::SeqCst);

    let reply = reply_for(&state, path).await;
    let delay = if state.delay.is_zero() {
        reply.delay
    } else {
        state.delay.max(reply.delay)
    };
    if !delay.is_zero() {
        tokio::time::sleep(delay).await;
    }

    let head = format!(
        "HTTP/1.1 {}\r\nContent-Type: application/ld+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        reply.status,
        reply.body.len()
    );
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(&reply.body).await;
    state.active.fetch_sub(1, Ordering::SeqCst);
}

async fn reply_for(state: &MockState, path: &str) -> MockReply {
    if path.starts_with("/pjp-api/v1/rest/station/findAll") {
        let page = query_param(path, "page").unwrap_or(0);
        let pages = state.pages.lock().await.clone();
        let rows = pages.get(page).cloned().unwrap_or_default();
        let total_pages = pages.len().max(1);
        let body = serde_json::to_vec(&json!({
            "Lista stacji pomiarowych": rows,
            "totalPages": total_pages,
        }))
        .unwrap();
        return MockReply::ok(body);
    }
    if let Some(rest) = path.strip_prefix("/pjp-api/v1/rest/aqindex/getIndex/") {
        let id = rest.split('?').next().unwrap_or_default();
        return state
            .indices
            .lock()
            .await
            .get(id)
            .cloned()
            .unwrap_or_else(|| MockReply::status("404 Not Found"));
    }
    MockReply::status("404 Not Found")
}

fn query_param(path: &str, key: &str) -> Option<usize> {
    let query = path.split_once('?')?.1;
    query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name == key).then(|| value.parse().ok()).flatten()
    })
}

fn station_row(id: i64, name: &str, latitude: f64, longitude: f64) -> Value {
    let mut row = station_without_location(id, name);
    row["WGS84 φ N"] = json!(format!("{latitude:.6}"));
    row["WGS84 λ E"] = json!(format!("{longitude:.6}"));
    row
}

fn station_without_location(id: i64, name: &str) -> Value {
    json!({
        "Identyfikator stacji": id,
        "Kod stacji": format!("Test{id}"),
        "Nazwa stacji": name,
        "Identyfikator miasta": id,
        "Nazwa miasta": name,
        "Gmina": name,
        "Powiat": name,
        "Województwo": "MAZOWIECKIE",
        "Ulica": format!("ul. Testowa {id}"),
    })
}

fn index_body(id: i64, overall: i64, category: &str) -> Vec<u8> {
    let mut payload = json!({
        "Identyfikator stacji pomiarowej": id,
        "Data wykonania obliczeń indeksu": "2026-12-04 10:20:23",
        "Wartość indeksu": overall,
        "Nazwa kategorii indeksu": category,
        "Data danych źródłowych, z których policzono wartość indeksu dla wskaźnika st": "2026-12-04 10:00:00",
        "Status indeksu ogólnego dla stacji pomiarowej": overall >= 0,
        "Kod zanieczyszczenia krytycznego": "PYL",
        "Data wykonania obliczeń indeksu dla wskaźnika PM10": "2026-12-04 10:20:23",
        "Wartość indeksu dla wskaźnika PM10": overall,
        "Nazwa kategorii indeksu dla wskażnika PM10": category,
        "Data danych źródłowych, z których policzono wartość indeksu dla wskaźnika PM10": "2026-12-04 10:00:00",
    });
    if overall < 0 {
        payload["Wartość indeksu dla wskaźnika PM10"] = Value::Null;
        payload["Nazwa kategorii indeksu dla wskażnika PM10"] = Value::Null;
    }
    serde_json::to_vec(&json!({ "AqIndex": payload, "totalPages": 1 })).unwrap()
}

fn indices(values: &[(i64, i64, &str)]) -> HashMap<String, MockReply> {
    values
        .iter()
        .map(|(id, value, category)| {
            (
                id.to_string(),
                MockReply::ok(index_body(*id, *value, category)),
            )
        })
        .collect()
}

async fn configure_source(pool: &PgPool, base_url: &str, refresh_interval_secs: i32) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = $2
         WHERE key = 'GIOS'",
    )
    .bind(base_url)
    .bind(refresh_interval_secs)
    .execute(pool)
    .await
    .unwrap();
}

async fn run_gios(pool: &PgPool) -> anyhow::Result<Option<worker_runtime::RunStats>> {
    let store = ManualImportStore::in_memory();
    run_once(pool, &store, WorkerSource::GiosAirQuality).await
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn gios_source_and_worker_are_seeded_enabled_and_approved(pool: PgPool) {
    let source: (bool, String, String, i32, i32, i32, String, String) = sqlx::query_as(
        "SELECT enabled, license_status, auth_mode, refresh_interval_secs,
                daily_budget, stale_after_secs, category, attribution
         FROM source_catalog WHERE key = 'GIOS'",
    )
    .fetch_one(&pool)
    .await
    .expect("GIOS source row");
    assert!(source.0, "GIOS is enabled");
    assert_eq!(source.1, "approved");
    assert_eq!(source.2, "FREE_NO_KEY");
    assert_eq!(source.3, 3600);
    assert_eq!(source.4, 24, "24 hourly cycles per day");
    assert_eq!(source.5, 10_800);
    assert_eq!(source.6, "ENVIRONMENT");
    assert_eq!(source.7, "Źródło danych: GIOŚ - EKOINFONET");

    let worker: (bool, String, String, String, bool, bool) = sqlx::query_as(
        "SELECT enabled, fetch_mode, schedule, endpoint, needs_network, needs_secrets
         FROM worker_catalog WHERE worker = 'gios-air-quality'",
    )
    .fetch_one(&pool)
    .await
    .expect("gios-air-quality worker row");
    assert!(worker.0);
    assert_eq!(worker.1, "HTTP_JSON");
    assert_eq!(worker.2, "3600s");
    assert_eq!(worker.3, STATION_LIST_ENDPOINT);
    assert!(worker.4);
    assert!(!worker.5, "GIOŚ needs no new secrets");

    let freshness: String =
        sqlx::query_scalar("SELECT data_freshness FROM source_freshness WHERE source_key = 'GIOS'")
            .fetch_one(&pool)
            .await
            .expect("GIOS freshness row");
    assert_eq!(freshness, "LIVE");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn full_run_upserts_stations_and_current_rows(pool: PgPool) {
    let pages = vec![vec![
        station_row(52, "Legnica", 51.204503, 16.180513),
        station_row(900001, "Zero", 0.0, 0.0),
        station_without_location(900002, "Missing"),
        station_row(900003, "Vienna", 48.208174, 16.373819),
    ]];
    let mock = MockGios::start(pages, indices(&[(52, 1, "Dobry")]), Duration::ZERO).await;
    configure_source(&pool, &mock.base_url, 0).await;

    let stats = run_gios(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 4);
    assert_eq!(stats.changed, 1);
    assert!(!stats.skipped);

    type StationRow = (
        String,
        String,
        Option<String>,
        String,
        Option<String>,
        Option<String>,
        Option<f64>,
        Option<f64>,
    );
    let stations: Vec<StationRow> = sqlx::query_as(
        "SELECT external_id, name, city, location_precision, license, attribution,
                ST_Y(location::geometry), ST_X(location::geometry)
         FROM env_stations
         WHERE source_key = 'GIOS'
         ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(stations.len(), 4);
    let legnica = stations
        .iter()
        .find(|row| row.0 == "52")
        .expect("station 52");
    assert_eq!(legnica.1, "Legnica");
    assert_eq!(legnica.2.as_deref(), Some("Legnica"));
    assert_eq!(legnica.3, "EXACT");
    assert_eq!(legnica.4.as_deref(), Some("CC BY 4.0"));
    assert_eq!(
        legnica.5.as_deref(),
        Some("Źródło danych: GIOŚ - EKOINFONET")
    );
    assert!((legnica.6.unwrap() - 51.204503).abs() < 1e-9);
    assert!((legnica.7.unwrap() - 16.180513).abs() < 1e-9);
    for external_id in ["900001", "900002", "900003"] {
        let row = stations
            .iter()
            .find(|row| row.0 == external_id)
            .unwrap_or_else(|| panic!("station {external_id}"));
        assert_eq!(row.3, "UNKNOWN");
        assert_eq!(row.6, None, "no station is stored at a fake point");
        assert_eq!(row.7, None);
    }

    type CurrentRow = (
        String,
        Option<f64>,
        String,
        Option<DateTime<Utc>>,
        String,
        Value,
    );
    let current: Vec<CurrentRow> = sqlx::query_as(
        "SELECT c.variable, c.value, c.unit, c.observed_at, c.quality, c.detail
         FROM env_current c
         JOIN env_stations s ON s.id = c.station_id
         WHERE s.external_id = '52'
         ORDER BY c.variable",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(current.len(), 8, "AQI plus seven sub-index variables");
    let aqi = current.iter().find(|row| row.0 == "aqi").expect("aqi row");
    assert_eq!(aqi.1, Some(1.0));
    assert_eq!(aqi.2, "index");
    assert_eq!(
        aqi.3,
        Some(chrono::TimeZone::with_ymd_and_hms(&Utc, 2026, 12, 4, 9, 20, 23).unwrap()),
        "10:20:23 Europe/Warsaw is 09:20:23Z in December"
    );
    assert_eq!(aqi.4, "OK");
    assert_eq!(aqi.5["category"], "Dobry");
    assert_eq!(aqi.5["critical"], "PYL");
    let pm10 = current
        .iter()
        .find(|row| row.0 == "aqi_pm10")
        .expect("PM10 row");
    assert_eq!(pm10.1, Some(1.0));
    assert_eq!(pm10.2, "index");
    assert_eq!(pm10.4, "OK");
    assert_eq!(pm10.5["category"], "Dobry");
    let co = current
        .iter()
        .find(|row| row.0 == "aqi_co")
        .expect("CO row");
    assert_eq!(co.1, None, "null sub-indices are missing, not zero");
    assert_eq!(co.4, "MISSING");
    assert!(co.5["category"].is_null());

    let other_current: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM env_current c
         JOIN env_stations s ON s.id = c.station_id
         WHERE s.source_key = 'GIOS' AND s.external_id <> '52'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        other_current, 0,
        "stations without a usable location are not index-polled"
    );

    let budget: (i64, Option<i64>) = sqlx::query_as(
        "SELECT used_today, daily_limit FROM fetch_budget WHERE source_key = 'GIOS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        budget.0, 2,
        "one reservation per request: station-list page plus station index"
    );
    assert_eq!(budget.1, Some(24));

    let cache: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT status, content_sha256, request_key FROM fetch_cache
         WHERE source_key = 'GIOS' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cache.len(), 2, "list page and station index rows");
    for (status, hash, key) in &cache {
        assert_eq!(status, "OK");
        assert_eq!(hash.len(), 64);
        assert!(!key.contains("http"), "no raw URL in key: {key}");
    }
    assert!(cache.iter().any(|(_, _, key)| key == "gios:list:page:0"));
    assert!(cache.iter().any(|(_, _, key)| key == "gios:index:52"));

    let heartbeat: (String, String, i64) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'gios-air-quality'),
                (SELECT status FROM worker_runs WHERE worker = 'gios-air-quality'
                 ORDER BY id DESC LIMIT 1),
                (SELECT count(*) FROM worker_runs WHERE worker = 'gios-air-quality')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat.0, "OK");
    assert_eq!(heartbeat.1, "OK");
    assert_eq!(heartbeat.2, 1);

    let freshness: (Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT last_success_at, last_error FROM source_freshness WHERE source_key = 'GIOS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(freshness.0.is_some());
    assert!(freshness.1.is_none());

    let requests = mock.requests().await;
    assert_eq!(
        requests
            .iter()
            .filter(|path| path.contains("/station/findAll"))
            .count(),
        1,
        "size=1000 fetches the whole station list in one request"
    );
    assert_eq!(
        requests
            .iter()
            .filter(|path| path.contains("/aqindex/getIndex/52"))
            .count(),
        1
    );
    assert!(
        !requests
            .iter()
            .any(|path| path.contains("/aqindex/getIndex/9000")),
        "invalid-location stations are not polled"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_list_without_usable_locations_fails_without_index_requests(pool: PgPool) {
    let pages = vec![vec![
        station_row(900001, "Zero", 0.0, 0.0),
        station_without_location(900002, "Missing"),
    ]];
    let mock = MockGios::start(pages, HashMap::new(), Duration::ZERO).await;
    configure_source(&pool, &mock.base_url, 0).await;

    let error = run_gios(&pool)
        .await
        .expect_err("a list with no usable points is a data-quality failure");
    assert!(
        error
            .to_string()
            .contains("no stations with a usable Poland location"),
        "unexpected error: {error}"
    );

    let (stations, current): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM env_stations WHERE source_key = 'GIOS'),
                (SELECT count(*) FROM env_current c
                 JOIN env_stations s ON s.id = c.station_id
                 WHERE s.source_key = 'GIOS')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stations, 2, "the station rows are still stored as UNKNOWN");
    assert_eq!(current, 0);
    assert!(
        !mock
            .requests()
            .await
            .iter()
            .any(|path| path.contains("/aqindex/getIndex/")),
        "no index is requested for stations without a usable point"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn failed_index_keeps_last_good_and_alerts_above_ten_percent(pool: PgPool) {
    let pages = vec![vec![
        station_row(52, "Legnica", 51.204503, 16.180513),
        station_row(53, "Wrocław", 51.1, 17.0),
        station_row(54, "Kraków", 50.06, 19.94),
    ]];
    let first = MockGios::start(
        pages.clone(),
        indices(&[
            (52, 1, "Dobry"),
            (53, 2, "Umiarkowany"),
            (54, 3, "Dostateczny"),
        ]),
        Duration::ZERO,
    )
    .await;
    configure_source(&pool, &first.base_url, 0).await;
    run_gios(&pool).await.unwrap().unwrap();

    type BeforeRow = (String, Option<f64>, DateTime<Utc>);
    let before: Vec<BeforeRow> = sqlx::query_as(
        "SELECT s.external_id, c.value, c.fetched_at
         FROM env_current c
         JOIN env_stations s ON s.id = c.station_id
         WHERE c.variable = 'aqi'
         ORDER BY s.external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let before_last_seen: DateTime<Utc> =
        sqlx::query_scalar("SELECT last_seen_at FROM env_stations WHERE external_id = '53'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let before_last_success: DateTime<Utc> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'GIOS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let mut second_indices = indices(&[(52, 4, "Zły")]);
    second_indices.insert(
        "53".to_string(),
        MockReply::status("500 Internal Server Error"),
    );
    second_indices.insert(
        "54".to_string(),
        MockReply::status("500 Internal Server Error"),
    );
    let second = MockGios::start(pages, second_indices, Duration::ZERO).await;
    sqlx::query("UPDATE source_catalog SET bulk_source_url = $1 WHERE key = 'GIOS'")
        .bind(&second.base_url)
        .execute(&pool)
        .await
        .unwrap();

    let error = run_gios(&pool)
        .await
        .expect_err("2 of 3 failed stations exceed the 10% alert threshold");
    assert!(
        error.to_string().contains("index sweep failed"),
        "unexpected error: {error}"
    );

    let after: Vec<BeforeRow> = sqlx::query_as(
        "SELECT s.external_id, c.value, c.fetched_at
         FROM env_current c
         JOIN env_stations s ON s.id = c.station_id
         WHERE c.variable = 'aqi'
         ORDER BY s.external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(after.len(), 3);
    for row in &after {
        let old = before.iter().find(|old| old.0 == row.0).unwrap();
        match row.0.as_str() {
            "52" => {
                assert_eq!(row.1, Some(4.0), "the successful station is updated");
                assert!(row.2 > old.2, "the successful row gets a new fetched_at");
            }
            "53" | "54" => {
                assert_eq!(row.1, old.1, "a failed index keeps the previous value");
                assert_eq!(row.2, old.2, "a failed index keeps the previous fetched_at");
            }
            other => panic!("unexpected station {other}"),
        }
    }

    let (last_error, last_success): (Option<String>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT last_error, last_success_at FROM source_freshness WHERE source_key = 'GIOS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        last_error
            .as_deref()
            .is_some_and(|message| message.contains("index sweep failed")),
        "source freshness records the partial-sweep alert: {last_error:?}"
    );
    assert_eq!(
        last_success,
        Some(before_last_success),
        "a failed sweep must not advance last_success_at"
    );

    let (heartbeat, run_status): (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'gios-air-quality'),
                (SELECT status FROM worker_runs WHERE worker = 'gios-air-quality'
                 ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "FAILED");
    assert_eq!(run_status, "FAILED");
    let failed_keys: Vec<String> = sqlx::query_scalar(
        "SELECT request_key FROM fetch_cache WHERE source_key = 'GIOS'
         AND status = 'ERROR' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        failed_keys,
        vec![
            "gios:index:53".to_string(),
            "gios:index:54".to_string(),
            "gios:list:page:0".to_string(),
        ],
        "each failed station index and the swept list record an error"
    );

    let after_last_seen: DateTime<Utc> =
        sqlx::query_scalar("SELECT last_seen_at FROM env_stations WHERE external_id = '53'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        after_last_seen >= before_last_seen,
        "the station list still refreshes last_seen_at"
    );

    let requests = second.requests().await;
    assert_eq!(
        requests
            .iter()
            .filter(|path| path.contains("/aqindex/getIndex/"))
            .count(),
        3,
        "each station is attempted once, with no retry storm"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn manual_no_data_is_missing_and_not_counted_as_failure(pool: PgPool) {
    let pages = vec![vec![
        station_row(52, "Legnica", 51.204503, 16.180513),
        station_row(53, "Manual", 51.1, 17.0),
    ]];
    let first = MockGios::start(
        pages.clone(),
        indices(&[(52, 1, "Dobry"), (53, 2, "Umiarkowany")]),
        Duration::ZERO,
    )
    .await;
    configure_source(&pool, &first.base_url, 0).await;
    run_gios(&pool).await.unwrap().unwrap();

    let mut second_indices = indices(&[(52, 4, "Zły")]);
    second_indices.insert(
        "53".to_string(),
        MockReply::ok(include_bytes!("fixtures/gios/index_manual_error.json").to_vec()),
    );
    let second = MockGios::start(pages, second_indices, Duration::ZERO).await;
    sqlx::query("UPDATE source_catalog SET bulk_source_url = $1 WHERE key = 'GIOS'")
        .bind(&second.base_url)
        .execute(&pool)
        .await
        .unwrap();

    let stats = run_gios(&pool)
        .await
        .expect("API-ERR-100003 is expected no-data, not a sweep failure")
        .unwrap();
    assert_eq!(stats.seen, 2);
    assert_eq!(
        stats.changed, 1,
        "only the data-bearing station counts as changed"
    );

    type CurrentRow = (String, Option<f64>, String);
    let manual: Vec<CurrentRow> = sqlx::query_as(
        "SELECT c.variable, c.value, c.quality
         FROM env_current c
         JOIN env_stations s ON s.id = c.station_id
         WHERE s.external_id = '53'
         ORDER BY c.variable",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(manual.len(), 8);
    assert!(
        manual
            .iter()
            .all(|row| row.1.is_none() && row.2 == "MISSING"),
        "manual-only index rows are stored as MISSING: {manual:?}"
    );
    let good: Option<f64> = sqlx::query_scalar(
        "SELECT c.value
         FROM env_current c
         JOIN env_stations s ON s.id = c.station_id
         WHERE s.external_id = '52' AND c.variable = 'aqi'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(good, Some(4.0));

    let (last_error, heartbeat, cache): (Option<String>, String, String) = sqlx::query_as(
        "SELECT (SELECT last_error FROM source_freshness WHERE source_key = 'GIOS'),
                (SELECT status FROM worker_heartbeats WHERE worker = 'gios-air-quality'),
                (SELECT status FROM fetch_cache WHERE source_key = 'GIOS'
                 ORDER BY fetched_at DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(last_error.is_none(), "manual no-data is not a source error");
    assert_eq!(heartbeat, "OK");
    assert_eq!(cache, "OK");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn total_failure_sweep_does_not_mark_source_fresh(pool: PgPool) {
    let pages = vec![vec![
        station_row(52, "Legnica", 51.204503, 16.180513),
        station_row(53, "Wrocław", 51.1, 17.0),
    ]];
    let failing: HashMap<String, MockReply> = ["52", "53"]
        .iter()
        .map(|id| {
            (
                (*id).to_string(),
                MockReply::status("500 Internal Server Error"),
            )
        })
        .collect();
    let mock = MockGios::start(pages, failing, Duration::ZERO).await;
    configure_source(&pool, &mock.base_url, 0).await;

    let error = run_gios(&pool)
        .await
        .expect_err("a total index failure must fail the run");
    assert!(
        error.to_string().contains("index sweep failed"),
        "unexpected error: {error}"
    );

    let (last_success, last_error, last_attempt): (
        Option<DateTime<Utc>>,
        Option<String>,
        Option<DateTime<Utc>>,
    ) = sqlx::query_as(
        "SELECT last_success_at, last_error, last_attempt_at
         FROM source_freshness WHERE source_key = 'GIOS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        last_success.is_none(),
        "a failed sweep must not look fresh: {last_success:?}"
    );
    assert!(
        last_error
            .as_deref()
            .is_some_and(|message| message.contains("index sweep failed")),
        "unexpected last_error: {last_error:?}"
    );
    assert!(last_attempt.is_some());

    let (cache, current_rows, heartbeats): (String, i64, String) = sqlx::query_as(
        "SELECT (SELECT status FROM fetch_cache WHERE source_key = 'GIOS'
                 ORDER BY fetched_at DESC LIMIT 1),
                (SELECT count(*) FROM env_current c
                 JOIN env_stations s ON s.id = c.station_id
                 WHERE s.source_key = 'GIOS'),
                (SELECT status FROM worker_heartbeats WHERE worker = 'gios-air-quality')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, "ERROR");
    assert_eq!(current_rows, 0);
    assert_eq!(heartbeats, "FAILED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn partial_sweep_at_ten_percent_or_less_succeeds(pool: PgPool) {
    let stations: Vec<Value> = (0..11)
        .map(|index| {
            station_row(
                1000 + index,
                &format!("Station {index}"),
                52.0 + index as f64 * 0.01,
                21.0 + index as f64 * 0.01,
            )
        })
        .collect();
    let pages = vec![stations];
    let first_indices: Vec<(i64, i64, &str)> =
        (0..11).map(|index| (1000 + index, 1, "Dobry")).collect();
    let first = MockGios::start(pages.clone(), indices(&first_indices), Duration::ZERO).await;
    configure_source(&pool, &first.base_url, 0).await;
    run_gios(&pool).await.unwrap().unwrap();

    let mut second_indices: HashMap<String, MockReply> = (0..10)
        .map(|index| {
            (
                format!("{}", 1000 + index),
                MockReply::ok(index_body(1000 + index, 4, "Zły")),
            )
        })
        .collect();
    second_indices.insert(
        "1010".to_string(),
        MockReply::status("500 Internal Server Error"),
    );
    let second = MockGios::start(pages, second_indices, Duration::ZERO).await;
    sqlx::query("UPDATE source_catalog SET bulk_source_url = $1 WHERE key = 'GIOS'")
        .bind(&second.base_url)
        .execute(&pool)
        .await
        .unwrap();

    let stats = run_gios(&pool)
        .await
        .expect("1 of 11 failures is at most 10%")
        .unwrap();
    assert_eq!(stats.seen, 11);
    assert_eq!(stats.changed, 10);

    let values: Vec<(String, Option<f64>)> = sqlx::query_as(
        "SELECT s.external_id, c.value
         FROM env_current c
         JOIN env_stations s ON s.id = c.station_id
         WHERE c.variable = 'aqi'
         ORDER BY s.external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(values.len(), 11);
    for (external_id, value) in values {
        if external_id == "1010" {
            assert_eq!(value, Some(1.0), "the failed station keeps last good");
        } else {
            assert_eq!(value, Some(4.0));
        }
    }

    let (last_error, heartbeat): (Option<String>, String) = sqlx::query_as(
        "SELECT (SELECT last_error FROM source_freshness WHERE source_key = 'GIOS'),
                (SELECT status FROM worker_heartbeats WHERE worker = 'gios-air-quality')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        last_error.is_none(),
        "a small partial failure is only logged"
    );
    assert_eq!(heartbeat, "OK");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn repeated_runs_are_idempotent_and_refresh_last_seen(pool: PgPool) {
    let pages = vec![vec![station_row(52, "Legnica", 51.204503, 16.180513)]];
    let mock = MockGios::start(pages, indices(&[(52, 1, "Dobry")]), Duration::ZERO).await;
    configure_source(&pool, &mock.base_url, 0).await;

    let first = run_gios(&pool).await.unwrap().unwrap();
    assert_eq!(first.seen, 1);
    let (first_seen, first_last_seen): (DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
        "SELECT first_seen_at, last_seen_at FROM env_stations WHERE external_id = '52'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    tokio::time::sleep(Duration::from_millis(5)).await;
    mock.set_indices(indices(&[(52, 5, "Bardzo zły")])).await;
    mock.set_pages(vec![vec![station_row(
        52,
        "Legnica refreshed",
        51.204503,
        16.180513,
    )]])
    .await;
    let second = run_gios(&pool).await.unwrap().unwrap();
    assert_eq!(second.seen, 1);

    let (station_count, current_count): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM env_stations WHERE source_key = 'GIOS'),
                (SELECT count(*) FROM env_current c
                 JOIN env_stations s ON s.id = c.station_id
                 WHERE s.source_key = 'GIOS')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(station_count, 1);
    assert_eq!(current_count, 8, "the unique station/variable upsert holds");

    let (after_first_seen, after_last_seen, value): (DateTime<Utc>, DateTime<Utc>, Option<f64>) =
        sqlx::query_as(
            "SELECT s.first_seen_at, s.last_seen_at, c.value
             FROM env_stations s
             JOIN env_current c ON c.station_id = s.id AND c.variable = 'aqi'
             WHERE s.external_id = '52'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after_first_seen, first_seen);
    assert!(after_last_seen > first_last_seen);
    assert_eq!(value, Some(5.0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn budget_is_reserved_per_request_and_blocks_after_exhaustion(pool: PgPool) {
    let pages = vec![vec![station_row(52, "Legnica", 51.204503, 16.180513)]];
    let mock = MockGios::start(pages, indices(&[(52, 1, "Dobry")]), Duration::ZERO).await;
    configure_source(&pool, &mock.base_url, 0).await;
    sqlx::query("UPDATE source_catalog SET daily_budget = 2 WHERE key = 'GIOS'")
        .execute(&pool)
        .await
        .unwrap();

    let stats = run_gios(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 1);
    let requests_after_first = mock.requests().await.len();
    assert_eq!(requests_after_first, 2, "station list plus one index");

    let skipped = run_gios(&pool).await.unwrap().unwrap();
    assert!(skipped.skipped, "the daily request budget is exhausted");
    assert_eq!(
        mock.requests().await.len(),
        requests_after_first,
        "a skipped run makes no network requests"
    );

    let (used_today, heartbeat): (i64, String) = sqlx::query_as(
        "SELECT (SELECT used_today FROM fetch_budget WHERE source_key = 'GIOS'),
                (SELECT status FROM worker_heartbeats WHERE worker = 'gios-air-quality')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        used_today, 2,
        "one reservation per HTTP request, so the run stops at the cap"
    );
    assert_eq!(heartbeat, "DEGRADED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn index_fetches_use_bounded_concurrency(pool: PgPool) {
    let stations: Vec<Value> = (0..8)
        .map(|index| {
            station_row(
                2000 + index,
                &format!("Station {index}"),
                52.0 + index as f64 * 0.01,
                21.0 + index as f64 * 0.01,
            )
        })
        .collect();
    let all_indices: Vec<(i64, i64, &str)> = (0..8)
        .map(|index| (2000 + index, 2, "Umiarkowany"))
        .collect();
    let mock = MockGios::start(
        vec![stations],
        indices(&all_indices),
        Duration::from_millis(60),
    )
    .await;
    configure_source(&pool, &mock.base_url, 0).await;

    run_gios(&pool).await.unwrap().unwrap();

    assert!(
        mock.max_active() <= 4,
        "at most four station-index requests may be in flight, saw {}",
        mock.max_active()
    );
    assert!(
        mock.max_active() >= 2,
        "the sweep must actually overlap requests, saw {}",
        mock.max_active()
    );
    assert_eq!(
        mock.requests()
            .await
            .iter()
            .filter(|path| path.contains("/aqindex/getIndex/"))
            .count(),
        8
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn rate_limited_index_stops_the_sweep_and_keeps_last_good(pool: PgPool) {
    let stations: Vec<Value> = (0..8)
        .map(|index| {
            station_row(
                3000 + index,
                &format!("Station {index}"),
                52.0 + index as f64 * 0.01,
                21.0 + index as f64 * 0.01,
            )
        })
        .collect();
    let pages = vec![stations];
    let all_indices: Vec<(i64, i64, &str)> =
        (0..8).map(|index| (3000 + index, 1, "Dobry")).collect();
    let first = MockGios::start(pages.clone(), indices(&all_indices), Duration::ZERO).await;
    configure_source(&pool, &first.base_url, 0).await;
    run_gios(&pool).await.unwrap().unwrap();

    let second_indices: HashMap<String, MockReply> = (0..8)
        .map(|index| {
            (
                format!("{}", 3000 + index),
                MockReply::status("429 Too Many Requests"),
            )
        })
        .collect();
    let second = MockGios::start(pages, second_indices, Duration::ZERO).await;
    sqlx::query("UPDATE source_catalog SET bulk_source_url = $1 WHERE key = 'GIOS'")
        .bind(&second.base_url)
        .execute(&pool)
        .await
        .unwrap();

    let error = run_gios(&pool)
        .await
        .expect_err("a rate-limited sweep is a failed run");
    assert!(
        error.to_string().contains("index sweep failed"),
        "unexpected error: {error}"
    );

    let values: Vec<Option<f64>> = sqlx::query_scalar(
        "SELECT c.value
         FROM env_current c
         JOIN env_stations s ON s.id = c.station_id
         WHERE c.variable = 'aqi' AND s.source_key = 'GIOS'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(values.len(), 8);
    assert!(
        values.iter().all(|value| *value == Some(1.0)),
        "a 429 keeps every previous index value"
    );

    let index_requests = second
        .requests()
        .await
        .iter()
        .filter(|path| path.contains("/aqindex/getIndex/"))
        .count();
    assert!(
        (1..=4).contains(&index_requests),
        "at most the in-flight concurrency window is attempted after a 429, saw {index_requests}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_list_pagination_is_followed(pool: PgPool) {
    let pages = vec![
        vec![
            station_row(52, "Legnica", 51.204503, 16.180513),
            station_row(53, "Wrocław", 51.1, 17.0),
        ],
        vec![station_row(54, "Kraków", 50.06, 19.94)],
    ];
    let mock = MockGios::start(
        pages,
        indices(&[
            (52, 1, "Dobry"),
            (53, 2, "Umiarkowany"),
            (54, 3, "Dostateczny"),
        ]),
        Duration::ZERO,
    )
    .await;
    configure_source(&pool, &mock.base_url, 0).await;

    let stats = run_gios(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 3);
    let stations: i64 =
        sqlx::query_scalar("SELECT count(*) FROM env_stations WHERE source_key = 'GIOS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stations, 3);

    let requests = mock.requests().await;
    assert!(
        requests
            .iter()
            .any(|path| path.contains("/station/findAll?page=0&size=1000"))
    );
    assert!(
        requests
            .iter()
            .any(|path| path.contains("/station/findAll?page=1&size=1000")),
        "the declared second station page is fetched"
    );
}
