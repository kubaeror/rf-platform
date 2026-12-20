//! Database and mock-HTTP tests for the SatNOGS worker.
//!
//! Every test uses a local mock server; db.satnogs.org is never contacted. The
//! mock routes by endpoint (`satellites` or `transmitters`) and returns the
//! full snapshots. No test depends on the live SatNOGS API.

use std::collections::HashMap;
use std::sync::Arc;

use blob_store::ManualImportStore;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::{WorkerSource, run_once};

const ISS_TLE1: &str = "1 25544U 98067A   26337.58623248  .00006631  00000+0  12531-3 0  9999";
const ISS_TLE2: &str = "2 25544  51.6308 181.7467 0007407  91.4631 268.7206 15.49700788598014";

#[derive(Clone)]
struct MockResponse {
    status: &'static str,
    body: Vec<u8>,
}

fn ok_json(value: &Value) -> MockResponse {
    MockResponse {
        status: "200 OK",
        body: serde_json::to_vec(value).unwrap(),
    }
}

fn rate_limited() -> MockResponse {
    MockResponse {
        status: "429 Too Many Requests",
        body: Vec::new(),
    }
}

struct MockServer {
    base_url: String,
    responses: Arc<Mutex<HashMap<String, MockResponse>>>,
    requests: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl MockServer {
    async fn set(&self, endpoint: &str, response: MockResponse) {
        self.responses
            .lock()
            .await
            .insert(endpoint.to_string(), response);
    }

    async fn requests(&self) -> Vec<String> {
        self.requests.lock().await.clone()
    }
}

async fn mock_server(initial: HashMap<String, MockResponse>) -> MockServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let responses = Arc::new(Mutex::new(initial));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = requests.clone();
    let shared_responses = responses.clone();
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let captured = captured.clone();
            let responses = shared_responses.clone();
            tokio::spawn(async move {
                let mut buffer = vec![0u8; 16 * 1024];
                let read = stream.read(&mut buffer).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                let endpoint = request_endpoint(&request);
                captured.lock().await.push(request);

                let response =
                    responses
                        .lock()
                        .await
                        .get(&endpoint)
                        .cloned()
                        .unwrap_or(MockResponse {
                            status: "404 Not Found",
                            body: Vec::new(),
                        });
                let mut head = format!("HTTP/1.1 {}\r\n", response.status);
                head.push_str(&format!(
                    "Content-Length: {}\r\nConnection: close\r\n\r\n",
                    response.body.len()
                ));
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(&response.body).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    MockServer {
        base_url: format!("http://{address}"),
        responses,
        requests,
        task,
    }
}

/// Extracts `satellites` or `transmitters` from `GET /api/...`.
fn request_endpoint(request: &str) -> String {
    let path = request
        .lines()
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .nth(1)
        .unwrap_or_default();
    path.split('?')
        .next()
        .unwrap_or(path)
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn satellites_payload() -> Value {
    json!([
        {
            "sat_id": "XSKZ-5603-1870-9019-3066",
            "norad_cat_id": 25544,
            "norad_follow_id": null,
            "name": "ISS",
            "names": "ZARYA, RS0ISS, NA1SS",
            "status": "in orbit",
            "decayed": null,
            "launched": "1998-11-20T00:00:00Z",
            "website": "https://www.nasa.gov/mission_pages/station/main/index.html",
            "operator": "None",
            "countries": "RU,US",
            "updated": "2025-08-01T05:17:04.759872Z",
            "is_frequency_violator": false
        },
        {
            "sat_id": "HHSS-6325-1344-4603-7774",
            "norad_cat_id": 7530,
            "norad_follow_id": null,
            "name": "OSCAR 7",
            "names": "AO-7, AMSAT OSCAR 7",
            "status": "in orbit",
            "decayed": null,
            "launched": "1974-11-15T00:00:00Z",
            "website": "https://www.amsat.org/two-way-satellites/ao-7/",
            "operator": "AMSAT",
            "countries": "US",
            "updated": "2022-11-29T12:13:05.281288Z"
        },
        {
            "sat_id": "UNLT-7458-6697-2171-0383",
            "norad_cat_id": 101096,
            "norad_follow_id": 48956,
            "name": "SIDLOC PQ-06",
            "names": "",
            "status": "future",
            "decayed": null,
            "launched": "2026-10-01T18:32:00Z",
            "website": "",
            "operator": "None",
            "countries": "",
            "updated": "2026-11-24T10:32:50.853918Z"
        },
        {
            "sat_id": "NO-NORAD",
            "norad_cat_id": null,
            "norad_follow_id": null,
            "name": "Unknown object",
            "names": "",
            "status": "future",
            "decayed": null,
            "launched": null,
            "website": "",
            "operator": "None",
            "countries": ""
        }
    ])
}

fn transmitters_payload() -> Value {
    json!([
        {
            "uuid": "ZJxCeQmih9zDfYNVrB4wRN",
            "description": "Mode V APRS",
            "alive": true,
            "type": "Transceiver",
            "uplink_low": 145825000,
            "uplink_high": null,
            "uplink_drift": null,
            "uplink_drifted": 145825000,
            "downlink_low": 145825000,
            "downlink_high": null,
            "downlink_drift": null,
            "downlink_drifted": 145825000,
            "mode": "AFSK",
            "mode_id": 49,
            "uplink_mode": "AFSK",
            "invert": false,
            "baud": 1200.0,
            "sat_id": "XSKZ-5603-1870-9019-3066",
            "norad_cat_id": 25544,
            "status": "active",
            "updated": "2019-06-16T08:49:33.586159Z",
            "citation": "https://spaceflight.nasa.gov/station/reference/radio/",
            "service": "Unknown",
            "iaru_coordination": "N/A",
            "iaru_coordination_url": "",
            "frequency_violation": false,
            "unconfirmed": false
        },
        {
            "uuid": "aBrZNKzhZH4gguH8F75o86",
            "description": "Mode V/A (A) Lin SSB",
            "type": "Transponder",
            "uplink_low": 145850000,
            "uplink_high": 145950000,
            "uplink_drift": null,
            "uplink_drifted": 145850000,
            "downlink_low": 29400000,
            "downlink_high": 29500000,
            "downlink_drift": null,
            "downlink_drifted": 29400000,
            "mode": "USB",
            "mode_id": 9,
            "uplink_mode": "USB",
            "invert": true,
            "baud": null,
            "sat_id": "HHSS-6325-1344-4603-7774",
            "norad_cat_id": 7530,
            "status": "active",
            "updated": "2019-11-07T00:01:17.910526Z",
            "citation": "https://www.amsat.org/two-way-satellites/ao-7/",
            "service": "Amateur",
            "iaru_coordination": "N/A",
            "iaru_coordination_url": "",
            "frequency_violation": false,
            "unconfirmed": false
        },
        {
            // The NORAD is deliberately wrong so the sat_id fallback must be
            // used to attach this beacon to SIDLOC PQ-06.
            "uuid": "NpCtq9LBp2YY9Sy5sCVm65",
            "description": "Mode U - SIDLOC Beacon",
            "type": "Transmitter",
            "uplink_low": null,
            "uplink_high": null,
            "uplink_drift": null,
            "uplink_drifted": null,
            "downlink_low": 401500000,
            "downlink_high": 401500000,
            "downlink_drift": null,
            "downlink_drifted": 401500000,
            "mode": "SIDLOC",
            "mode_id": 99,
            "uplink_mode": null,
            "invert": false,
            "baud": null,
            "sat_id": "UNLT-7458-6697-2171-0383",
            "norad_cat_id": 999999,
            "status": "active",
            "updated": "2026-10-04T07:25:29.995578Z",
            "citation": "Satellite Team",
            "service": "Unknown",
            "iaru_coordination": "N/A",
            "iaru_coordination_url": "",
            "frequency_violation": false,
            "unconfirmed": false
        }
    ])
}

fn happy_responses() -> HashMap<String, MockResponse> {
    HashMap::from([
        ("satellites".to_string(), ok_json(&satellites_payload())),
        ("transmitters".to_string(), ok_json(&transmitters_payload())),
    ])
}

fn generated_transmitters(count: usize) -> Value {
    let mut transmitters = Vec::with_capacity(count);
    for index in 0..count {
        transmitters.push(json!({
            "uuid": format!("generated-{index:04}"),
            "description": format!("Generated mode {index}"),
            "type": "Transmitter",
            "uplink_low": null,
            "uplink_high": null,
            "uplink_drift": null,
            "uplink_drifted": null,
            "downlink_low": 145_000_000 + index,
            "downlink_high": null,
            "downlink_drift": null,
            "downlink_drifted": null,
            "mode": "FM",
            "mode_id": 1,
            "uplink_mode": null,
            "invert": false,
            "baud": null,
            "sat_id": "XSKZ-5603-1870-9019-3066",
            "norad_cat_id": 25544,
            "status": "active",
            "updated": "2026-10-04T07:25:29.995578Z",
            "citation": "test",
            "service": "Unknown",
            "iaru_coordination": "N/A",
            "iaru_coordination_url": "",
            "frequency_violation": false,
            "unconfirmed": false
        }));
    }
    Value::Array(transmitters)
}

async fn set_source(pool: &PgPool, base_url: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = 10
         WHERE key = 'SATNOGS'",
    )
    .bind(format!("{base_url}/api/satellites/?format=json"))
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_orbital_row(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO satellites
             (norad_cat_id, name, status, categories, tle_line1, tle_line2,
              tle_epoch, tle_source, tle_license, tle_attribution, omm)
         VALUES (25544, 'ISS (ZARYA)', 'IN_ORBIT', ARRAY['active'],
                 $1, $2, '2026-12-03T14:29:06Z', 'CELESTRAK',
                 'USSF GP public data; CelesTrak usage policy',
                 'CelesTrak / Dr. T.S. Kelso', '{}'::jsonb)",
    )
    .bind(ISS_TLE1)
    .bind(ISS_TLE2)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satnogs_run_imports_satellites_and_transmitters_without_clobbering_tle(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    seed_orbital_row(&pool).await;
    let store = ManualImportStore::in_memory();

    let stats = run_once(&pool, &store, WorkerSource::Satnogs)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        stats.seen, 6,
        "three NORAD satellites plus three transmitters"
    );
    assert_eq!(stats.changed, 6);

    let satellites: i64 = sqlx::query_scalar("SELECT count(*) FROM satellites")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(satellites, 3, "the null-NORAD row is skipped");

    #[allow(clippy::type_complexity)]
    let iss: (
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Vec<String>,
    ) = sqlx::query_as(
        "SELECT name, status, operator, countries, website, tle_line1,
                    metadata_license, categories
         FROM satellites WHERE norad_cat_id = 25544",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(iss.0, "ISS");
    assert_eq!(iss.1, "IN_ORBIT");
    assert_eq!(iss.2, None, "the literal None operator is stored as NULL");
    assert_eq!(iss.3.as_deref(), Some("RU,US"));
    assert!(
        iss.4
            .as_deref()
            .is_some_and(|url| url.starts_with("https://"))
    );
    assert_eq!(
        iss.5.as_deref(),
        Some(ISS_TLE1),
        "SatNOGS never clobbers a CelesTrak TLE"
    );
    assert_eq!(iss.6.as_deref(), Some("CC BY-SA 4.0"));
    assert_eq!(
        iss.7,
        vec!["active"],
        "SatNOGS never clobbers CelesTrak categories"
    );

    let iss_raw: serde_json::Value =
        sqlx::query_scalar("SELECT raw FROM satellites WHERE norad_cat_id = 25544")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        iss_raw["sat_id"], "XSKZ-5603-1870-9019-3066",
        "the full SatNOGS satellite payload is stored for provenance"
    );
    assert_eq!(iss_raw["updated"], "2025-08-01T05:17:04.759872Z");

    let sidloc: (String, Option<i64>, Option<String>) = sqlx::query_as(
        "SELECT status, norad_follow_id, metadata_attribution
         FROM satellites WHERE norad_cat_id = 101096",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(sidloc.0, "FUTURE");
    assert_eq!(sidloc.1, Some(48956));
    assert_eq!(
        sidloc.2.as_deref(),
        Some("SatNOGS DB contributors / Libre Space Foundation")
    );
    let aprs: (
        String,
        String,
        String,
        Option<i64>,
        Option<i64>,
        Option<f64>,
        String,
    ) = sqlx::query_as(
        "SELECT t.description, t.mode, t.license, t.uplink_high_hz,
                t.downlink_high_hz, t.baud, s.name
         FROM satellite_transponders t
         JOIN satellites s ON s.id = t.satellite_id
         WHERE t.source_uuid = 'ZJxCeQmih9zDfYNVrB4wRN'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(aprs.0, "Mode V APRS");
    assert_eq!(aprs.1, "AFSK");
    assert_eq!(aprs.2, "CC BY-SA 4.0");
    assert_eq!(aprs.3, None, "a null high bound stays a point");
    assert_eq!(aprs.4, None);
    assert_eq!(aprs.5, Some(1200.0));
    assert_eq!(aprs.6, "ISS");

    let beacon_satellite: String = sqlx::query_scalar(
        "SELECT s.name
         FROM satellite_transponders t
         JOIN satellites s ON s.id = t.satellite_id
         WHERE t.source_uuid = 'NpCtq9LBp2YY9Sy5sCVm65'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        beacon_satellite, "SIDLOC PQ-06",
        "a wrong NORAD falls back to the SatNOGS sat_id"
    );

    let range_matches: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM satellite_transponders
         WHERE source = 'SATNOGS' AND downlink_range @> 145825000::bigint",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        range_matches, 1,
        "the generated range supports frequency search"
    );

    // Same bodies immediately: both snapshots are deduplicated by SHA-256.
    let second = run_once(&pool, &store, WorkerSource::Satnogs)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.seen, 0);
    let transponders: i64 = sqlx::query_scalar("SELECT count(*) FROM satellite_transponders")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(transponders, 3, "repeat runs are idempotent");
    let cache: Vec<String> = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'SATNOGS' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cache, vec!["NOT_MODIFIED", "NOT_MODIFIED"]);
    assert_eq!(server.requests().await.len(), 4, "two runs x two endpoints");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satnogs_sat_id_move_to_a_new_norad_does_not_wedge_the_worker(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();

    run_once(&pool, &store, WorkerSource::Satnogs)
        .await
        .unwrap()
        .unwrap();
    let original: String =
        sqlx::query_scalar("SELECT satnogs_sat_id FROM satellites WHERE norad_cat_id = 25544")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(original, "XSKZ-5603-1870-9019-3066");

    // Move the existing sat_id to NORAD 25545 and omit 25544 from the snapshot.
    // Without clearing the old holder first, the partial unique index rejects
    // the new row and every daily run repeats the failure.
    let mut moved = satellites_payload();
    moved.as_array_mut().unwrap()[0]["norad_cat_id"] = json!(25545);
    moved.as_array_mut().unwrap()[0]["name"] = json!("ISS MOVED");
    server.set("satellites", ok_json(&moved)).await;

    let stats = run_once(&pool, &store, WorkerSource::Satnogs)
        .await
        .expect("a sat_id move must not wedge the daily worker")
        .unwrap();
    assert_eq!(stats.seen, 3, "three satellite rows are fresh");

    let old_holder: Option<String> =
        sqlx::query_scalar("SELECT satnogs_sat_id FROM satellites WHERE norad_cat_id = 25544")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        old_holder, None,
        "the previous NORAD no longer holds the moved sat_id"
    );

    let new_holder: Option<String> =
        sqlx::query_scalar("SELECT satnogs_sat_id FROM satellites WHERE norad_cat_id = 25545")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(new_holder.as_deref(), Some("XSKZ-5603-1870-9019-3066"));
    let holders: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM satellites
         WHERE satnogs_sat_id = 'XSKZ-5603-1870-9019-3066'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(holders, 1, "the partial unique index still has one holder");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satnogs_partial_snapshot_does_not_withdraw_rows(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    seed_orbital_row(&pool).await;
    let store = ManualImportStore::in_memory();

    sqlx::query(
        "INSERT INTO satellite_transponders
             (satellite_id, source, source_uuid, description, transmitter_type,
              status, raw, fetched_at, last_seen_at)
         SELECT id, 'SATNOGS', 'OLD-TRANSMITTER', 'Old mode', 'Transmitter',
                'active', '{}'::jsonb, '2020-01-01T00:00:00Z',
                '2020-01-01T00:00:00Z'
         FROM satellites WHERE norad_cat_id = 25544",
    )
    .execute(&pool)
    .await
    .unwrap();

    run_once(&pool, &store, WorkerSource::Satnogs)
        .await
        .unwrap()
        .unwrap();

    let withdrawn: Option<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar(
        "SELECT withdrawn_at FROM satellite_transponders
         WHERE source_uuid = 'OLD-TRANSMITTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        withdrawn, None,
        "3 rows is below the 4,000-row floor, so nothing is pruned"
    );
    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM satellite_transponders WHERE withdrawn_at IS NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(open, 4);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satnogs_complete_snapshot_soft_prunes_missing_transmitters(pool: PgPool) {
    let server = mock_server(HashMap::from([
        ("satellites".to_string(), ok_json(&satellites_payload())),
        (
            "transmitters".to_string(),
            ok_json(&generated_transmitters(4_000)),
        ),
    ]))
    .await;
    set_source(&pool, &server.base_url).await;
    seed_orbital_row(&pool).await;
    let store = ManualImportStore::in_memory();

    sqlx::query(
        "INSERT INTO satellite_transponders
             (satellite_id, source, source_uuid, description, transmitter_type,
              status, raw, fetched_at, last_seen_at)
         SELECT id, 'SATNOGS', 'OLD-TRANSMITTER', 'Old mode', 'Transmitter',
                'active', '{}'::jsonb, '2020-01-01T00:00:00Z',
                '2020-01-01T00:00:00Z'
         FROM satellites WHERE norad_cat_id = 25544",
    )
    .execute(&pool)
    .await
    .unwrap();

    let stats = run_once(&pool, &store, WorkerSource::Satnogs)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.changed, 4_003, "3 satellites + 4,000 transmitters");

    let withdrawn: Option<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar(
        "SELECT withdrawn_at FROM satellite_transponders
         WHERE source_uuid = 'OLD-TRANSMITTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        withdrawn.is_some(),
        "a complete snapshot above the floor soft-prunes the stale row"
    );

    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM satellite_transponders WHERE withdrawn_at IS NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(open, 4_000, "the withdrawn row is retained for history");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satnogs_snapshot_below_half_the_current_rows_does_not_withdraw(pool: PgPool) {
    let server = mock_server(HashMap::from([
        ("satellites".to_string(), ok_json(&satellites_payload())),
        (
            "transmitters".to_string(),
            ok_json(&generated_transmitters(4_000)),
        ),
    ]))
    .await;
    set_source(&pool, &server.base_url).await;
    seed_orbital_row(&pool).await;
    let store = ManualImportStore::in_memory();

    // 9,001 current rows make the 4,000-row snapshot less than half the
    // catalog. It clears the floor but must still skip the prune.
    sqlx::query(
        "INSERT INTO satellite_transponders
             (satellite_id, source, source_uuid, description, transmitter_type,
              status, raw, fetched_at, last_seen_at)
         SELECT id, 'SATNOGS', 'existing-' || g, 'Existing mode', 'Transmitter',
                'active', '{}'::jsonb, '2020-01-01T00:00:00Z',
                '2020-01-01T00:00:00Z'
         FROM satellites, generate_series(1, 9001) AS g
         WHERE norad_cat_id = 25544",
    )
    .execute(&pool)
    .await
    .unwrap();

    let stats = run_once(&pool, &store, WorkerSource::Satnogs)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.changed, 4_003);

    let withdrawn: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM satellite_transponders WHERE withdrawn_at IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        withdrawn, 0,
        "a snapshot below half the current rows must not withdraw anything"
    );
    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM satellite_transponders WHERE withdrawn_at IS NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(open, 13_001, "9,001 existing plus 4,000 incoming rows");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satnogs_429_keeps_the_previous_snapshot(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    seed_orbital_row(&pool).await;
    let store = ManualImportStore::in_memory();

    run_once(&pool, &store, WorkerSource::Satnogs)
        .await
        .unwrap()
        .unwrap();
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM satellite_transponders")
        .fetch_one(&pool)
        .await
        .unwrap();

    server.set("satellites", rate_limited()).await;
    let error = run_once(&pool, &store, WorkerSource::Satnogs)
        .await
        .expect_err("429 must fail the run");
    assert!(error.to_string().contains("429"), "{error}");

    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM satellite_transponders")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after, before, "a failed run writes nothing");
    let status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache
         WHERE source_key = 'SATNOGS' AND request_key = 'satnogs:satellites'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "RATE_LIMITED");
}
