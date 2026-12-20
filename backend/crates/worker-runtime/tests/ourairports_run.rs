//! Database and mock-HTTP tests for the OurAirports worker.
//!
//! Every test uses a local mock server; the public GitHub Pages CSVs are never
//! contacted. The mock routes by the CSV filename and can switch a response to
//! 304, 429, or an empty snapshot between runs.

use std::collections::HashMap;
use std::sync::Arc;

use blob_store::ManualImportStore;
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::{WorkerSource, run_once};

const ATTRIBUTION: &str = "OurAirports";
const LICENSE: &str = "Public Domain";

const AIRPORTS_HEADER: &str = "id,ident,type,name,latitude_deg,longitude_deg,elevation_ft,continent,iso_country,iso_region,municipality,scheduled_service,icao_code,iata_code,gps_code,local_code,home_link,wikipedia_link,keywords\n";
const RUNWAYS_HEADER: &str = "id,airport_ref,airport_ident,length_ft,width_ft,surface,lighted,closed,le_ident,le_latitude_deg,le_longitude_deg,le_elevation_ft,le_heading_degT,le_displaced_threshold_ft,he_ident,he_latitude_deg,he_longitude_deg,he_elevation_ft,he_heading_degT,he_displaced_threshold_ft\n";
const NAVAIDS_HEADER: &str = "id,filename,ident,name,type,frequency_khz,latitude_deg,longitude_deg,elevation_ft,iso_country,dme_frequency_khz,dme_channel,dme_latitude_deg,dme_longitude_deg,dme_elevation_ft,slaved_variation_deg,magnetic_variation_deg,usageType,power,associated_airport\n";
const FREQUENCIES_HEADER: &str = "id,airport_ref,airport_ident,type,description,frequency_mhz\n";

const AIRPORTS: &str = "1001,EPWA,large_airport,Warsaw Chopin,52.1657,20.9671,362,EU,PL,PL-MZ,Warszawa,yes,EPWA,WAW,EPWA,,,,\n\
1002,EPKK,medium_airport,Kraków John Paul II,50.0777,19.7848,791,EU,PL,PL-MA,Kraków,no,EPKK,KRK,EPKK,,,,\n\
1003,EPBA,small_airport,Bielsko-Biała Aleksandrowice Airfield,49.805,19.0019,1319,EU,PL,PL-SL,Bielsko-Biała,no,,,EPBA,,,,\n\
1004,XCLS,closed,Closed Field,52.0,21.0,300,EU,PL,PL-MZ,,no,,,XCLS,,,,\n\
9001,EGLL,large_airport,London Heathrow,51.47,-0.45,83,EU,GB,GB-ENG,London,yes,EGLL,LHR,EGLL,,,,\n";

const RUNWAYS: &str = "249997,1001,EPWA,9843,197,ASP,1,0,11,52.17,20.96,362,169,,29,52.16,20.97,362,349,\n\
249998,1002,EPKK,8360,148,Grass,0,1,07,,,791,74,,25,,,791,254,\n\
249999,9001,EGLL,12799,164,ASP,1,0,09L,,,,90,,27R,,,,270,\n";

const NAVAIDS: &str = "85729,Warszawa_NDB_PL,AY,Warszawa,NDB,375,52.17539978027344,20.9325008392334,,PL,,,,,,,4.177,TERMINAL,LOW,\n\
85847,Babimost_NDB_PL,BBM,Babimost,NDB,390,52.14039993286133,15.796199798583984,,PL,,,,,,,2.526,TERMINAL,LOW,EPZG\n\
85848,Heathrow_VOR_EG,OCK,Heathrow,VOR-DME,115100,51.3,-0.4,80,GB,,,,,,,0,HI,HIGH,\n";

const FREQUENCIES: &str = "4001,1001,EPWA,TWR,Warsaw Tower,118.3\n\
4002,1001,EPWA,CTAF 10L/28R,Warsaw Radio,126.555\n\
4003,1001,EPWA,ATIS,Warsaw ATIS,118.025\n\
4004,1002,EPKK,ATIS,Krakow ATIS,126.125\n\
4005,9001,EGLL,TWR,Heathrow Tower,118.5\n";

#[derive(Clone)]
struct MockResponse {
    status: &'static str,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

fn ok(etag: &str, body: &str) -> MockResponse {
    MockResponse {
        status: "200 OK",
        headers: vec![("ETag", etag.to_string())],
        body: body.as_bytes().to_vec(),
    }
}

fn empty_csv(header: &str) -> MockResponse {
    MockResponse {
        status: "200 OK",
        headers: vec![("ETag", "\"empty-v1\"".to_string())],
        body: header.as_bytes().to_vec(),
    }
}

fn not_modified() -> MockResponse {
    MockResponse {
        status: "304 Not Modified",
        headers: Vec::new(),
        body: Vec::new(),
    }
}

fn rate_limited() -> MockResponse {
    MockResponse {
        status: "429 Too Many Requests",
        headers: vec![("Retry-After", "120".to_string())],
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
    async fn set(&self, file: &str, response: MockResponse) {
        self.responses
            .lock()
            .await
            .insert(file.to_string(), response);
    }

    async fn set_all(&self, response: MockResponse) {
        let mut responses = self.responses.lock().await;
        for file in [
            "airports.csv",
            "runways.csv",
            "navaids.csv",
            "airport-frequencies.csv",
        ] {
            responses.insert(file.to_string(), response.clone());
        }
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
                let file = request_file(&request);
                captured.lock().await.push(request);

                let response = responses
                    .lock()
                    .await
                    .get(&file)
                    .cloned()
                    .unwrap_or(MockResponse {
                        status: "404 Not Found",
                        headers: Vec::new(),
                        body: Vec::new(),
                    });
                let mut head = format!("HTTP/1.1 {}\r\n", response.status);
                for (name, value) in &response.headers {
                    head.push_str(&format!("{name}: {value}\r\n"));
                }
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

/// Extracts `airports.csv` from `GET /airports.csv HTTP/1.1`.
fn request_file(request: &str) -> String {
    let path = request
        .lines()
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .nth(1)
        .unwrap_or_default();
    let file = path.split('?').next().unwrap_or(path);
    file.rsplit('/').next().unwrap_or(file).to_string()
}

fn happy_responses() -> HashMap<String, MockResponse> {
    HashMap::from([
        (
            "airports.csv".to_string(),
            ok("\"airports-v1\"", &format!("{AIRPORTS_HEADER}{AIRPORTS}")),
        ),
        (
            "runways.csv".to_string(),
            ok("\"runways-v1\"", &format!("{RUNWAYS_HEADER}{RUNWAYS}")),
        ),
        (
            "navaids.csv".to_string(),
            ok("\"navaids-v1\"", &format!("{NAVAIDS_HEADER}{NAVAIDS}")),
        ),
        (
            "airport-frequencies.csv".to_string(),
            ok(
                "\"frequencies-v1\"",
                &format!("{FREQUENCIES_HEADER}{FREQUENCIES}"),
            ),
        ),
    ])
}

async fn set_source(pool: &PgPool, base_url: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = 100
         WHERE key = 'OURAIRPORTS'",
    )
    .bind(format!("{base_url}/airports.csv"))
    .execute(pool)
    .await
    .unwrap();
}

async fn counts(pool: &PgPool) -> (i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_airports WHERE source = 'OURAIRPORTS'),
                (SELECT count(*) FROM external_runways WHERE source = 'OURAIRPORTS'),
                (SELECT count(*) FROM external_navaids WHERE source = 'OURAIRPORTS'),
                (SELECT count(*) FROM external_airport_frequencies WHERE source = 'OURAIRPORTS')",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn seed_old_row(pool: &PgPool, external_id: &str) {
    sqlx::query(
        "INSERT INTO external_airports
             (source, external_id, name, airport_type, country, latitude, longitude,
              location, license, attribution, confidence, raw, fetched_at, updated_at)
         VALUES ('OURAIRPORTS', $1, 'Stale airport', 'small_airport', 'PL',
                 52.0, 21.0, ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
                 'Public Domain', 'OurAirports', 'HIGH', '{}'::jsonb,
                 '2020-01-01T00:00:00Z', '2020-01-01T00:00:00Z')",
    )
    .bind(external_id)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ourairports_run_imports_all_files_and_is_idempotent(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();

    let stats = run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        stats.seen, 12,
        "4 airports + 2 runways + 2 navaids + 4 frequencies"
    );
    assert_eq!(stats.changed, 12);
    assert!(!stats.skipped);

    assert_eq!(counts(&pool).await, (4, 2, 2, 4));

    let airport: (Option<String>, Option<String>, Option<f64>, String, String) = sqlx::query_as(
        "SELECT icao, airport_type, elevation_m, license, attribution
             FROM external_airports WHERE source = 'OURAIRPORTS' AND external_id = '1001'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(airport.0.as_deref(), Some("EPWA"));
    assert_eq!(airport.1.as_deref(), Some("large_airport"));
    assert!((airport.2.unwrap() - 110.3376).abs() < 0.001);
    assert_eq!(airport.3, LICENSE);
    assert_eq!(airport.4, ATTRIBUTION);

    let runway: (Option<f64>, Option<f64>, Option<bool>, Option<bool>) = sqlx::query_as(
        "SELECT length_m, width_m, lighted, closed
         FROM external_runways WHERE source = 'OURAIRPORTS' AND external_id = '249997'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!((runway.0.unwrap() - 3000.1464).abs() < 0.001);
    assert!((runway.1.unwrap() - 60.0456).abs() < 0.001);
    assert_eq!(runway.2, Some(true));
    assert_eq!(runway.3, Some(false));

    let navaid: (i64, Option<String>) = sqlx::query_as(
        "SELECT frequency_hz, associated_airport FROM external_navaids
         WHERE source = 'OURAIRPORTS' AND external_id = '85729'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(navaid.0, 375_000);
    assert_eq!(navaid.1, None);

    let frequency: i64 = sqlx::query_scalar(
        "SELECT frequency_hz FROM external_airport_frequencies
         WHERE source = 'OURAIRPORTS' AND external_id = '4003'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(frequency, 118_025_000, "8.33 kHz channel is preserved");

    let stations: i64 = sqlx::query_scalar("SELECT count(*) FROM stations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stations, 0, "external airport data never writes stations");

    let budget: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'OURAIRPORTS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(budget, 1, "one run-level reservation covers four requests");

    let cache: Vec<String> = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'OURAIRPORTS' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cache, vec!["OK", "OK", "OK", "OK"]);

    let fetched_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT greatest(
             (SELECT max(fetched_at) FROM external_airports),
             (SELECT max(fetched_at) FROM external_runways),
             (SELECT max(fetched_at) FROM external_navaids),
             (SELECT max(fetched_at) FROM external_airport_frequencies))",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let second = run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.seen, 0, "identical 200 bodies skip parse/upsert");
    assert_eq!(second.changed, 0);
    assert_eq!(counts(&pool).await, (4, 2, 2, 4), "no duplicate rows");
    let fetched_after: DateTime<Utc> = sqlx::query_scalar(
        "SELECT greatest(
             (SELECT max(fetched_at) FROM external_airports),
             (SELECT max(fetched_at) FROM external_runways),
             (SELECT max(fetched_at) FROM external_navaids),
             (SELECT max(fetched_at) FROM external_airport_frequencies))",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        fetched_after, fetched_before,
        "identical 200 bodies do not rewrite domain rows"
    );
    let cache: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT request_key, status, etag FROM fetch_cache
         WHERE source_key = 'OURAIRPORTS' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(cache.iter().all(|(_, status, _)| status == "NOT_MODIFIED"));
    assert!(cache.iter().all(|(_, _, etag)| etag.is_some()), "{cache:?}");

    let captured = server.requests().await;
    assert_eq!(captured.len(), 8, "two runs x four files");
    let second_run = &captured[4..];
    assert!(
        second_run
            .iter()
            .all(|request| request.to_ascii_lowercase().contains("if-none-match:")),
        "the second run sends conditional headers"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ourairports_304_and_empty_snapshots_do_not_prune(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();

    run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(counts(&pool).await, (4, 2, 2, 4));

    server.set_all(not_modified()).await;
    let stats = run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 0);
    assert_eq!(stats.changed, 0);
    assert_eq!(
        counts(&pool).await,
        (4, 2, 2, 4),
        "304 responses never prune"
    );
    let cache: Vec<String> = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'OURAIRPORTS' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(cache.iter().all(|status| status == "NOT_MODIFIED"));

    for (file, header) in [
        ("airports.csv", AIRPORTS_HEADER),
        ("runways.csv", RUNWAYS_HEADER),
        ("navaids.csv", NAVAIDS_HEADER),
        ("airport-frequencies.csv", FREQUENCIES_HEADER),
    ] {
        server.set(file, empty_csv(header)).await;
    }
    let error = run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .expect_err("header-only airport snapshot is incomplete");
    assert!(
        error.to_string().contains("no PL airports"),
        "unexpected error: {error}"
    );
    assert_eq!(
        counts(&pool).await,
        (4, 2, 2, 4),
        "empty snapshots never prune"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ourairports_429_keeps_the_previous_snapshot(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();

    run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(counts(&pool).await, (4, 2, 2, 4));

    server.set("navaids.csv", rate_limited()).await;
    let error = run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .expect_err("429 must fail the run");
    assert!(
        error.to_string().contains("429"),
        "unexpected error: {error}"
    );

    assert_eq!(
        counts(&pool).await,
        (4, 2, 2, 4),
        "a later file failure must not write the earlier fresh files"
    );

    let status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache
         WHERE source_key = 'OURAIRPORTS' AND request_key = 'ourairports:navaids.csv'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "RATE_LIMITED");

    let last_error: Option<String> = sqlx::query_scalar(
        "SELECT last_error FROM source_freshness WHERE source_key = 'OURAIRPORTS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(last_error.is_some(), "failure is recorded on freshness");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ourairports_complete_snapshot_prunes_stale_rows_and_children(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();

    run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(counts(&pool).await, (4, 2, 2, 4));

    seed_old_row(&pool, "OLD-1").await;
    sqlx::query(
        "INSERT INTO external_runways
             (source, external_id, airport_external_id, airport_ident, length_m,
              width_m, surface, lighted, closed, raw, fetched_at, updated_at)
         VALUES ('OURAIRPORTS', 'OLD-RW', 'OLD-1', 'OLD', 500, 20, 'Grass',
                 false, false, '{}'::jsonb, '2020-01-01T00:00:00Z',
                 '2020-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .expect("stale runway");

    sqlx::query(
        "INSERT INTO external_airport_frequencies
             (source, external_id, airport_external_id, airport_ident,
              frequency_type, description, frequency_hz, raw, fetched_at,
              updated_at)
         VALUES ('OURAIRPORTS', 'OLD-FREQ', 'OLD-1', 'OLD', 'TWR', 'Old tower',
                 120000000, '{}'::jsonb, '2020-01-01T00:00:00Z',
                 '2020-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .expect("stale frequency");

    server
        .set(
            "airports.csv",
            ok(
                "\"airports-v2\"",
                &format!(
                    "{AIRPORTS_HEADER}{}",
                    AIRPORTS.replace("Warsaw Chopin", "Warsaw Chopin v2")
                ),
            ),
        )
        .await;
    let stats = run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 4, "only the changed airports file is parsed");
    assert_eq!(
        counts(&pool).await,
        (4, 2, 2, 4),
        "the complete snapshot prunes the stale airport and its children"
    );

    let removed: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM external_airports WHERE external_id = 'OLD-1')
              + (SELECT count(*) FROM external_runways WHERE external_id = 'OLD-RW')
              + (SELECT count(*) FROM external_airport_frequencies
                 WHERE external_id = 'OLD-FREQ')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(removed, 0, "the composite FK cascades child deletes");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ourairports_partial_snapshot_skips_the_prune(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();

    run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(counts(&pool).await, (4, 2, 2, 4));
    seed_old_row(&pool, "OLD-1").await;

    server
        .set(
            "airports.csv",
            ok(
                "\"airports-partial\"",
                &format!(
                    "{AIRPORTS_HEADER}1001,EPWA,large_airport,Warsaw Chopin,52.1657,20.9671,362,EU,PL,PL-MZ,Warszawa,yes,EPWA,WAW,EPWA,,,,\n"
                ),
            ),
        )
        .await;
    for file in ["runways.csv", "navaids.csv", "airport-frequencies.csv"] {
        server.set(file, not_modified()).await;
    }

    let stats = run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 1, "only the changed airport file is parsed");

    let airport_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM external_airports WHERE source = 'OURAIRPORTS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        airport_count, 5,
        "one new plus four previous rows; the prune is skipped below 50%"
    );
    let stale: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM external_airports
         WHERE source = 'OURAIRPORTS' AND external_id IN ('1002','1003','1004','OLD-1'))",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(stale, "partial snapshots never delete the previous rows");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ourairports_run_budget_exhaustion_skips_without_http_or_writes(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    sqlx::query("UPDATE source_catalog SET daily_budget = 0 WHERE key = 'OURAIRPORTS'")
        .execute(&pool)
        .await
        .unwrap();
    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    assert!(stats.skipped);
    assert!(server.requests().await.is_empty());
    assert_eq!(counts(&pool).await, (0, 0, 0, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ourairports_production_interval_runs_four_files_with_one_reservation(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    sqlx::query(
        "UPDATE source_catalog
         SET refresh_interval_secs = 3600, daily_budget = 1
         WHERE key = 'OURAIRPORTS'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let store = ManualImportStore::in_memory();

    run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(counts(&pool).await, (4, 2, 2, 4));
    assert_eq!(server.requests().await.len(), 4);
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'OURAIRPORTS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one run-level reservation");

    let skipped = run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    assert!(skipped.skipped);
    assert_eq!(server.requests().await.len(), 4, "interval blocks next run");

    sqlx::query(
        "UPDATE fetch_budget
         SET last_request_at = now() - interval '2 hours',
             next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'OURAIRPORTS'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let skipped = run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    assert!(skipped.skipped, "daily budget 1 blocks the second run");
    assert_eq!(server.requests().await.len(), 4);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ourairports_304_then_import_failure_restores_last_success(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();
    run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    let last_success: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'OURAIRPORTS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(last_success.is_some());

    server.set("airports.csv", not_modified()).await;
    server
        .set(
            "navaids.csv",
            ok("\"navaids-bad\"", "not,the,expected,header\n1,2\n"),
        )
        .await;
    let error = run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .expect_err("bad CSV after a 304 fails the run");
    assert!(!error.to_string().is_empty());
    let after: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'OURAIRPORTS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        after, last_success,
        "a post-304 import failure restores last_success"
    );
    assert_eq!(counts(&pool).await, (4, 2, 2, 4));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ourairports_304_earlier_file_then_later_backoff_keeps_freshness_and_recovers(
    pool: PgPool,
) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();
    run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    let previous: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'OURAIRPORTS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(previous.is_some());

    server.set("airports.csv", not_modified()).await;
    sqlx::query(
        "UPDATE fetch_cache SET status = 'ERROR', next_allowed_at = now() + interval '5 minutes'
         WHERE source_key = 'OURAIRPORTS' AND request_key = 'ourairports:runways.csv'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let before = server.requests().await.len();
    let error = run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .expect_err("later file backoff fails the run");
    assert!(error.to_string().contains("cache backoff"), "{error}");
    let requests = server.requests().await;
    let airport_requests = requests[before..]
        .iter()
        .filter(|request| request_file(request) == "airports.csv")
        .count();
    let runway_requests = requests[before..]
        .iter()
        .filter(|request| request_file(request) == "runways.csv")
        .count();
    assert_eq!(airport_requests, 1);
    assert_eq!(runway_requests, 0, "backed-off file sends no HTTP");
    let airports_status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache
         WHERE source_key = 'OURAIRPORTS' AND request_key = 'ourairports:airports.csv'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        airports_status, "OK",
        "earlier 304 is not persisted before commit"
    );
    let (after_failure, last_error): (Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT last_success_at, last_error FROM source_freshness WHERE source_key = 'OURAIRPORTS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after_failure, previous);
    assert!(last_error.is_some());

    sqlx::query(
        "UPDATE fetch_cache SET next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'OURAIRPORTS' AND request_key = 'ourairports:runways.csv'",
    )
    .execute(&pool)
    .await
    .unwrap();
    run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    let statuses: Vec<(String, String)> = sqlx::query_as(
        "SELECT request_key, status FROM fetch_cache
         WHERE source_key = 'OURAIRPORTS' AND request_key IN
               ('ourairports:airports.csv', 'ourairports:runways.csv')
         ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        statuses,
        vec![
            (
                "ourairports:airports.csv".to_string(),
                "NOT_MODIFIED".to_string()
            ),
            (
                "ourairports:runways.csv".to_string(),
                "NOT_MODIFIED".to_string()
            ),
        ],
        "the recovered unchanged 200 body is recorded NOT_MODIFIED"
    );
    let last_error: Option<String> = sqlx::query_scalar(
        "SELECT last_error FROM source_freshness WHERE source_key = 'OURAIRPORTS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(last_error.is_none());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ourairports_identical_200_hash_skips_rewrite_and_changed_200_writes(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();
    let first = run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.seen, 12);
    assert_eq!(counts(&pool).await, (4, 2, 2, 4));
    let before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT greatest(
             (SELECT max(fetched_at) FROM external_airports),
             (SELECT max(fetched_at) FROM external_runways),
             (SELECT max(fetched_at) FROM external_navaids),
             (SELECT max(fetched_at) FROM external_airport_frequencies))",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let second = run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.seen, 0, "identical 200 bodies skip parse/upsert");
    assert_eq!(second.changed, 0);
    let after: DateTime<Utc> = sqlx::query_scalar(
        "SELECT greatest(
             (SELECT max(fetched_at) FROM external_airports),
             (SELECT max(fetched_at) FROM external_runways),
             (SELECT max(fetched_at) FROM external_navaids),
             (SELECT max(fetched_at) FROM external_airport_frequencies))",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after, before, "identical bodies do not rewrite domain rows");
    let cache: Vec<(String, String, Option<String>, Option<i32>)> = sqlx::query_as(
        "SELECT request_key, status, etag, length(content_sha256)::int
         FROM fetch_cache WHERE source_key = 'OURAIRPORTS' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cache.len(), 4);
    for (key, status, etag, hash_len) in &cache {
        assert_eq!(status, "NOT_MODIFIED", "{key}");
        assert!(
            etag.as_deref()
                .is_some_and(|value| value.ends_with("-v1\"")),
            "{key}: {etag:?}"
        );
        assert_eq!(*hash_len, Some(64), "{key}");
    }

    server
        .set(
            "airports.csv",
            ok(
                "\"airports-v2\"",
                &format!(
                    "{AIRPORTS_HEADER}{}",
                    AIRPORTS.replace("Warsaw Chopin", "Warsaw Chopin v2")
                ),
            ),
        )
        .await;
    let third = run_once(&pool, &store, WorkerSource::OurAirports)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(third.seen, 4, "only changed airports.csv is parsed");
    assert!(third.changed > 0);
    let name: String = sqlx::query_scalar(
        "SELECT name FROM external_airports
         WHERE source = 'OURAIRPORTS' AND external_id = '1001'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(name, "Warsaw Chopin v2");
    let cache: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT request_key, status, etag FROM fetch_cache
         WHERE source_key = 'OURAIRPORTS' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let airports = cache
        .iter()
        .find(|row| row.0 == "ourairports:airports.csv")
        .unwrap();
    assert_eq!(airports.1, "OK");
    assert_eq!(airports.2.as_deref(), Some("\"airports-v2\""));
    let runways = cache
        .iter()
        .find(|row| row.0 == "ourairports:runways.csv")
        .unwrap();
    assert_eq!(runways.1, "NOT_MODIFIED");
    assert_eq!(runways.2.as_deref(), Some("\"runways-v1\""));
}
