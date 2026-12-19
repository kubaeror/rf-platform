//! Database and mock-HTTP tests for the NOAA SWPC worker.
//!
//! Run with a local Postgres database:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/postgres \
//!     cargo test -p worker-runtime --test noaa_swpc_run -- --ignored`
//!
//! Every response comes from a local mock server. No test resolves or contacts
//! `services.swpc.noaa.gov`.

use std::collections::HashMap;
use std::sync::Arc;

use blob_store::ManualImportStore;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::sources::noaa_swpc::{PRODUCTS, ProductKind, ProductSpec};
use worker_runtime::{HeartbeatStatus, WorkerSource, run_once};

const KP_3H: &[u8] = include_bytes!("fixtures/phase_c9/noaa/kp_3h.json");
const KP_1M: &[u8] = include_bytes!("fixtures/phase_c9/noaa/kp_1m.json");
const KP_FORECAST: &[u8] = include_bytes!("fixtures/phase_c9/noaa/kp_forecast.json");
const SCALES: &[u8] = include_bytes!("fixtures/phase_c9/noaa/scales.json");
const ALERTS: &[u8] = include_bytes!("fixtures/phase_c9/noaa/alerts.json");
const WIND_SUMMARY: &[u8] = include_bytes!("fixtures/phase_c9/noaa/solar_wind_summary.json");
const MAG_SUMMARY: &[u8] = include_bytes!("fixtures/phase_c9/noaa/solar_wind_mag_summary.json");
const F107_SUMMARY: &[u8] = include_bytes!("fixtures/phase_c9/noaa/f107_summary.json");
const WIND_1M: &[u8] = include_bytes!("fixtures/phase_c9/noaa/solar_wind_1m.json");
const MAG_1M: &[u8] = include_bytes!("fixtures/phase_c9/noaa/solar_wind_mag_1m.json");
const XRAY_1D: &[u8] = include_bytes!("fixtures/phase_c9/noaa/xray_1d.json");
const XRAY_LATEST: &[u8] = include_bytes!("fixtures/phase_c9/noaa/xray_flares_latest.json");
const PROTON_1D: &[u8] = include_bytes!("fixtures/phase_c9/noaa/proton_1d.json");
const F107_30D: &[u8] = include_bytes!("fixtures/phase_c9/noaa/f107_30d.json");
const SOLAR_CYCLE: &[u8] = include_bytes!("fixtures/phase_c9/noaa/solar_cycle.json");
const DST: &[u8] = include_bytes!("fixtures/phase_c9/noaa/dst.json");
const DRAP: &[u8] = include_bytes!("fixtures/phase_c9/noaa/drap_global_frequencies.txt");
const ERROR_404: &[u8] = include_bytes!("fixtures/phase_c9/noaa/error_404.html");

#[derive(Clone)]
struct MockResponse {
    status: &'static str,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

fn ok(body: &[u8]) -> MockResponse {
    MockResponse {
        status: "200 OK",
        headers: vec![("Content-Type", "application/json".to_string())],
        body: body.to_vec(),
    }
}

fn failure(status: &'static str, body: &[u8]) -> MockResponse {
    MockResponse {
        status,
        headers: Vec::new(),
        body: body.to_vec(),
    }
}

fn not_modified() -> MockResponse {
    MockResponse {
        status: "304 Not Modified",
        headers: vec![("ETag", "\"kp-1m-v1\"".to_string())],
        body: Vec::new(),
    }
}

fn rate_limited() -> MockResponse {
    MockResponse {
        status: "429 Too Many Requests",
        headers: vec![("Retry-After", "120".to_string())],
        body: b"slow down".to_vec(),
    }
}

fn fixture(kind: ProductKind) -> &'static [u8] {
    match kind {
        ProductKind::Kp3h => KP_3H,
        ProductKind::Kp1m => KP_1M,
        ProductKind::KpForecast => KP_FORECAST,
        ProductKind::Scales => SCALES,
        ProductKind::Alerts => ALERTS,
        ProductKind::WindSummary => WIND_SUMMARY,
        ProductKind::MagSummary => MAG_SUMMARY,
        ProductKind::F107Summary => F107_SUMMARY,
        ProductKind::XrayLatest => XRAY_LATEST,
        ProductKind::DrapHaf => DRAP,
        ProductKind::Xray1d => XRAY_1D,
        ProductKind::Proton1d => PROTON_1D,
        ProductKind::Wind1m => WIND_1M,
        ProductKind::Mag1m => MAG_1M,
        ProductKind::F107Daily => F107_30D,
        ProductKind::SolarCycle => SOLAR_CYCLE,
        ProductKind::Dst => DST,
    }
}

fn happy_responses() -> HashMap<String, MockResponse> {
    PRODUCTS
        .iter()
        .map(|spec| {
            let mut response = ok(fixture(spec.kind));
            response
                .headers
                .push(("ETag", format!("\"{}-v1\"", spec.name)));
            (spec.path.to_string(), response)
        })
        .collect()
}

struct MockServer {
    base_url: String,
    requests: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl MockServer {
    async fn new(initial: HashMap<String, MockResponse>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let responses = Arc::new(Mutex::new(initial));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let shared_responses = responses.clone();
        let captured = requests.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let responses = shared_responses.clone();
                let captured = captured.clone();
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 32 * 1024];
                    let read = stream.read(&mut buffer).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                    let path = request_path(&request);
                    captured.lock().await.push(request);

                    let response = responses
                        .lock()
                        .await
                        .get(&path)
                        .cloned()
                        .unwrap_or_else(|| failure("404 Not Found", ERROR_404));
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
        Self {
            base_url: format!("http://{address}/"),
            requests,
            task,
        }
    }

    async fn requests(&self) -> Vec<String> {
        self.requests.lock().await.clone()
    }
}

/// Extracts the path from `GET /json/rtsw/rtsw_wind_1m.json HTTP/1.1`.
fn request_path(request: &str) -> String {
    let path = request
        .lines()
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .nth(1)
        .unwrap_or_default();
    path.split('?').next().unwrap_or(path).to_string()
}

async fn set_source(pool: &PgPool, base_url: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = 100
         WHERE key = 'NOAA_SWPC'",
    )
    .bind(base_url)
    .execute(pool)
    .await
    .unwrap();
}

/// Makes only `due` products due by marking every other product attempted now
/// and removing the due feed-state rows.
async fn suppress_all_but(pool: &PgPool, due: &[&str]) {
    for spec in PRODUCTS {
        if due.contains(&spec.name) {
            sqlx::query(
                "DELETE FROM space_weather_feed_state
                 WHERE source_key = 'NOAA_SWPC' AND product = $1",
            )
            .bind(spec.name)
            .execute(pool)
            .await
            .unwrap();
            continue;
        }
        sqlx::query(
            "INSERT INTO space_weather_feed_state
                 (source_key, product, last_success_at, last_attempt_at,
                  last_error, expected_interval_secs, stale_after_secs)
             VALUES ('NOAA_SWPC', $1, now(), now(), NULL, $2, $3)
             ON CONFLICT (source_key, product) DO UPDATE SET
                 last_success_at = now(),
                 last_attempt_at = now(),
                 last_error = NULL,
                 expected_interval_secs = EXCLUDED.expected_interval_secs,
                 stale_after_secs = EXCLUDED.stale_after_secs",
        )
        .bind(spec.name)
        .bind(spec.group.expected_interval_secs())
        .bind(spec.group.stale_after_secs())
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn seed_observation(pool: &PgPool, product: &str, component: &str, value: f64) {
    sqlx::query(
        "INSERT INTO space_weather_observations
             (source_key, product, component, valid_at, value, unit, quality, raw)
         VALUES ('NOAA_SWPC', $1, $2, '2026-12-04T03:22:00Z', $3, 'unitless',
                 'observed', '{\"fixture\":true}'::jsonb)
         ON CONFLICT (source_key, product, component, valid_at) DO UPDATE
         SET value = EXCLUDED.value",
    )
    .bind(product)
    .bind(component)
    .bind(value)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_grid(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO space_weather_grids
             (source_key, product, valid_at, lat_min, lat_max, lon_min, lon_max,
              lat_step, lon_step, rows, cols, grid_order, values, unit, quality,
              bbox_max, bbox_mean, raw_sha256)
         VALUES ('NOAA_SWPC', 'drap_haf_1db', '2026-12-04T08:31:00Z', -89, 89,
                 -178, 178, 2, 4, 2, 2, 'lat_desc_lon_asc',
                 ARRAY[0.0, 0.0, 1.1, 1.1]::real[], 'MHz', 'predicted', 1.1,
                 0.55, repeat('a', 64))",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn observation_count(pool: &PgPool, product: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM space_weather_observations
         WHERE source_key = 'NOAA_SWPC' AND product = $1",
    )
    .bind(product)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn budget_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM fetch_budget WHERE source_key = 'NOAA_SWPC'")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Seeds the post-failure state: a successful observation an hour ago, a
/// failed attempt a minute ago, and a cache backoff. The daily cadence has not
/// elapsed, so only the failure-aware retry rule can make this product due.
async fn seed_failed_feed_state(
    pool: &PgPool,
    spec: &ProductSpec,
    _base_url: &str,
    next_allowed_at: DateTime<Utc>,
    last_error: &str,
) {
    sqlx::query(
        "INSERT INTO space_weather_feed_state
             (source_key, product, last_success_at, last_attempt_at, last_error,
              expected_interval_secs, stale_after_secs)
         VALUES ('NOAA_SWPC', $1, now() - interval '1 hour',
                 now() - interval '1 minute', $2, $3, $4)
         ON CONFLICT (source_key, product) DO UPDATE SET
             last_success_at = now() - interval '1 hour',
             last_attempt_at = now() - interval '1 minute',
             last_error = EXCLUDED.last_error,
             expected_interval_secs = EXCLUDED.expected_interval_secs,
             stale_after_secs = EXCLUDED.stale_after_secs",
    )
    .bind(spec.name)
    .bind(last_error)
    .bind(spec.group.expected_interval_secs())
    .bind(spec.group.stale_after_secs())
    .execute(pool)
    .await
    .unwrap();

    let request_key = format!("noaa_swpc:{}", spec.name);
    sqlx::query(
        "INSERT INTO fetch_cache
             (source_key, request_key, fetched_at, next_allowed_at, status)
         VALUES ('NOAA_SWPC', $1, now(), $2, 'ERROR')
         ON CONFLICT (source_key, request_key) DO UPDATE SET
             fetched_at = now(),
             next_allowed_at = EXCLUDED.next_allowed_at,
             status = 'ERROR'",
    )
    .bind(request_key)
    .bind(next_allowed_at)
    .execute(pool)
    .await
    .unwrap();
}

async fn assert_daily_product_retries_on_cache_backoff(
    pool: &PgPool,
    last_error: &str,
    backoff_secs: i64,
) {
    let spec = PRODUCTS
        .iter()
        .find(|spec| spec.name == "f107_30d")
        .expect("the daily F10.7 product");
    suppress_all_but(pool, &["f107_30d"]).await;
    let server = MockServer::new(happy_responses()).await;
    set_source(pool, &server.base_url).await;
    seed_failed_feed_state(
        pool,
        spec,
        &server.base_url,
        Utc::now() + chrono::Duration::seconds(backoff_secs),
        last_error,
    )
    .await;

    let store = ManualImportStore::in_memory();
    let stats = run_once(pool, &store, WorkerSource::NoaaSwpc)
        .await
        .expect("a backoff-only skip is not an error")
        .expect("automatic worker stats");
    assert_eq!(stats.seen, 0);
    assert!(
        server.requests().await.is_empty(),
        "the cache backoff is still active"
    );
    assert_eq!(
        budget_count(pool).await,
        0,
        "no due work means no budget reservation"
    );

    sqlx::query(
        "UPDATE fetch_cache SET next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'NOAA_SWPC' AND request_key LIKE $1",
    )
    .bind(format!("noaa_swpc:{}", spec.name))
    .execute(pool)
    .await
    .unwrap();

    let stats = run_once(pool, &store, WorkerSource::NoaaSwpc)
        .await
        .expect("the retry succeeds")
        .expect("automatic worker stats");
    assert_eq!(stats.seen, 30, "the full 30-day F10.7 file is fetched");
    assert_eq!(server.requests().await.len(), 1);
    assert_eq!(observation_count(pool, "f107").await, 30);
    let last_error: Option<String> = sqlx::query_scalar(
        "SELECT last_error FROM space_weather_feed_state
         WHERE source_key = 'NOAA_SWPC' AND product = 'f107_30d'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(last_error.is_none(), "a successful retry clears the error");
}

async fn sync(
    pool: &PgPool,
    responses: HashMap<String, MockResponse>,
) -> (anyhow::Result<worker_runtime::RunStats>, Vec<String>) {
    let server = MockServer::new(responses).await;
    set_source(pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();
    let result = run_once(pool, &store, WorkerSource::NoaaSwpc)
        .await
        .map(|stats| stats.expect("an automatic worker returns stats"));
    let requests = server.requests().await;
    (result, requests)
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn noaa_swpc_is_seeded_enabled_and_approved(pool: PgPool) {
    let source: (bool, String, String, i32, i32, i32, String) = sqlx::query_as(
        "SELECT enabled, license_status, auth_mode, refresh_interval_secs,
                daily_budget, stale_after_secs, category
         FROM source_catalog WHERE key = 'NOAA_SWPC'",
    )
    .fetch_one(&pool)
    .await
    .expect("NOAA_SWPC source row");
    assert!(source.0);
    assert_eq!(source.1, "approved");
    assert_eq!(source.2, "FREE_NO_KEY");
    assert_eq!(source.3, 300);
    assert_eq!(source.4, 350);
    assert_eq!(source.5, 1_800);
    assert_eq!(source.6, "ENVIRONMENT");

    let worker: (bool, String, String, String) = sqlx::query_as(
        "SELECT enabled, fetch_mode, schedule, endpoint FROM worker_catalog
         WHERE worker = 'noaa-swpc-worker'",
    )
    .fetch_one(&pool)
    .await
    .expect("noaa-swpc worker row");
    assert!(worker.0);
    assert_eq!(worker.1, "HTTP_JSON");
    assert_eq!(worker.2, "300s");
    assert_eq!(worker.3, "https://services.swpc.noaa.gov/");

    let freshness: String = sqlx::query_scalar(
        "SELECT data_freshness FROM source_freshness WHERE source_key = 'NOAA_SWPC'",
    )
    .fetch_one(&pool)
    .await
    .expect("freshness row");
    assert_eq!(freshness, "LIVE");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disabled_and_pending_sources_refuse_before_any_network_or_budget(pool: PgPool) {
    let server = MockServer::new(happy_responses()).await;
    set_source(&pool, &server.base_url).await;

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'NOAA_SWPC'")
        .execute(&pool)
        .await
        .unwrap();
    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::NoaaSwpc)
        .await
        .expect_err("a disabled source must fail");
    assert!(
        error.to_string().contains("disabled"),
        "unexpected: {error}"
    );
    assert!(server.requests().await.is_empty());

    sqlx::query(
        "UPDATE source_catalog SET enabled = true, license_status = 'pending'
         WHERE key = 'NOAA_SWPC'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = run_once(&pool, &store, WorkerSource::NoaaSwpc)
        .await
        .expect_err("a pending licence must fail");
    assert!(
        error.to_string().contains("not approved"),
        "unexpected: {error}"
    );
    assert!(server.requests().await.is_empty());

    let budgets: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fetch_budget WHERE source_key = 'NOAA_SWPC'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(budgets, 0, "refusals must not reserve budget");
    let cache: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fetch_cache WHERE source_key = 'NOAA_SWPC'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache, 0);
    let observations: i64 = sqlx::query_scalar("SELECT count(*) FROM space_weather_observations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(observations, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn first_run_backfills_all_products_with_one_budget_reservation(pool: PgPool) {
    let (result, requests) = sync(&pool, happy_responses()).await;
    let stats = result.expect("the complete first sync succeeds");
    assert!(!stats.skipped);
    assert!(
        stats.seen > 8_000,
        "the solar-cycle history alone is thousands of rows: {}",
        stats.seen
    );
    assert_eq!(requests.len(), PRODUCTS.len());
    for request in &requests {
        let lower = request.to_ascii_lowercase();
        assert!(
            lower.contains("user-agent: rf-platform-noaa-swpc/0.1"),
            "missing NOAA user agent: {request}"
        );
        assert!(
            lower.contains("accept-encoding: gzip"),
            "missing gzip request: {request}"
        );
    }

    let budget: (i64, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT used_today, next_allowed_at FROM fetch_budget WHERE source_key = 'NOAA_SWPC'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(budget.0, 1, "one run-level reservation covers all products");
    assert!(budget.1.is_some());

    let cache: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE source_key = 'NOAA_SWPC' AND status = 'OK'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache as usize, PRODUCTS.len());

    let state_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM space_weather_feed_state WHERE source_key = 'NOAA_SWPC'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(state_count as usize, PRODUCTS.len());
    let intervals: Vec<(String, i32, i32, Option<String>)> = sqlx::query_as(
        "SELECT product, expected_interval_secs, stale_after_secs, last_error
         FROM space_weather_feed_state WHERE source_key = 'NOAA_SWPC'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    for (product, expected, stale, error) in intervals {
        let spec = PRODUCTS.iter().find(|spec| spec.name == product).unwrap();
        assert_eq!(expected, spec.group.expected_interval_secs(), "{product}");
        assert_eq!(stale, spec.group.stale_after_secs(), "{product}");
        assert!(error.is_none(), "{product} recorded an error");
    }

    assert_eq!(observation_count(&pool, "kp_3h").await, 59);
    assert_eq!(observation_count(&pool, "kp_forecast").await, 81);
    assert_eq!(observation_count(&pool, "kp_1m").await, 359);
    assert_eq!(observation_count(&pool, "solar_wind_speed").await, 141);
    assert_eq!(observation_count(&pool, "solar_wind_density").await, 140);
    assert_eq!(observation_count(&pool, "imf_bt").await, 143);
    assert_eq!(observation_count(&pool, "imf_bz_gsm").await, 143);
    assert_eq!(observation_count(&pool, "xray_flux").await, 287);
    assert_eq!(observation_count(&pool, "proton_flux").await, 384);
    assert_eq!(observation_count(&pool, "f107").await, 30);
    assert_eq!(observation_count(&pool, "solar_cycle_ssn").await, 3_335);
    assert_eq!(
        observation_count(&pool, "solar_cycle_ssn_smoothed").await,
        3_323
    );
    assert_eq!(observation_count(&pool, "solar_cycle_f107").await, 266);
    assert_eq!(observation_count(&pool, "dst").await, 167);
    assert_eq!(observation_count(&pool, "drap_haf_max").await, 1);
    assert_eq!(observation_count(&pool, "drap_haf_mean").await, 1);

    let kp_span: (DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
        "SELECT min(valid_at), max(valid_at) FROM space_weather_observations
         WHERE source_key = 'NOAA_SWPC' AND product = 'kp_3h'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        kp_span.0,
        "2026-11-27T00:00:00Z".parse::<DateTime<Utc>>().unwrap()
    );
    assert_eq!(
        kp_span.1,
        "2026-12-04T06:00:00Z".parse::<DateTime<Utc>>().unwrap()
    );

    let f107_span: (DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
        "SELECT min(valid_at), max(valid_at) FROM space_weather_observations
         WHERE source_key = 'NOAA_SWPC' AND product = 'f107'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        f107_span.0,
        "2026-11-04T20:00:00Z".parse::<DateTime<Utc>>().unwrap()
    );
    assert_eq!(
        f107_span.1,
        "2026-12-03T20:00:00Z".parse::<DateTime<Utc>>().unwrap()
    );

    let wind_span: (DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
        "SELECT min(valid_at), max(valid_at) FROM space_weather_observations
         WHERE source_key = 'NOAA_SWPC' AND product = 'solar_wind_speed'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        (wind_span.1 - wind_span.0).num_hours() >= 23,
        "wind fixture spans a day: {wind_span:?}"
    );

    let xray_span: (i64, DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
        "SELECT count(DISTINCT component), min(valid_at), max(valid_at)
         FROM space_weather_observations
         WHERE source_key = 'NOAA_SWPC' AND product = 'xray_flux'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(xray_span.0, 2);
    assert!((xray_span.2 - xray_span.1).num_hours() >= 23);

    let proton_thresholds: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT component) FROM space_weather_observations
         WHERE source_key = 'NOAA_SWPC' AND product = 'proton_flux'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(proton_thresholds, 8);

    let latest_cycle: (f64, f64) = sqlx::query_as(
        "SELECT
             (SELECT value FROM space_weather_observations
              WHERE product = 'solar_cycle_ssn'
                AND valid_at = '2026-11-01T00:00:00Z'),
             (SELECT value FROM space_weather_observations
              WHERE product = 'solar_cycle_f107'
                AND valid_at = '2026-11-01T00:00:00Z')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(latest_cycle, (67.0, 110.13));

    let scales: Vec<(i16, Option<i16>)> = sqlx::query_as(
        "SELECT lead_day, g_scale FROM space_weather_scales
         WHERE source_key = 'NOAA_SWPC' ORDER BY lead_day",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        scales,
        vec![
            (-1, Some(0)),
            (0, Some(0)),
            (1, Some(0)),
            (2, Some(1)),
            (3, Some(0)),
        ]
    );
    let alerts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM space_weather_alerts WHERE source_key = 'NOAA_SWPC'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(alerts, 12);

    let grid: (i32, i32, i32, f64, f64, String, String, DateTime<Utc>) = sqlx::query_as(
        "SELECT rows, cols, array_length(values, 1), bbox_max, bbox_mean,
                unit, quality, valid_at
         FROM space_weather_grids
         WHERE source_key = 'NOAA_SWPC' AND product = 'drap_haf_1db'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(grid.0, 90);
    assert_eq!(grid.1, 90);
    assert_eq!(grid.2, 8_100);
    assert_eq!(grid.3, 1.1);
    assert!((grid.4 - 0.925).abs() < 1e-12);
    assert_eq!(grid.5, "MHz");
    assert_eq!(grid.6, "predicted");
    assert_eq!(
        grid.7,
        "2026-12-04T09:31:00Z".parse::<DateTime<Utc>>().unwrap()
    );
    let sha: String = sqlx::query_scalar(
        "SELECT raw_sha256 FROM space_weather_grids
         WHERE source_key = 'NOAA_SWPC' AND product = 'drap_haf_1db'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(sha.len(), 64);

    let heartbeat: String = sqlx::query_scalar(
        "SELECT status FROM worker_heartbeats WHERE worker = 'noaa-swpc-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, HeartbeatStatus::Ok.as_str());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn second_run_is_idempotent_and_due_time_gating_limits_fetches(pool: PgPool) {
    let (first, _) = sync(&pool, happy_responses()).await;
    first.expect("first sync succeeds");
    let before = observation_count(&pool, "kp_1m").await;
    let used_before: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'NOAA_SWPC'")
            .fetch_one(&pool)
            .await
            .unwrap();

    let (second, requests) = sync(&pool, happy_responses()).await;
    let stats = second.expect("a run with nothing due still succeeds");
    assert!(requests.is_empty(), "nothing is due after a successful run");
    assert_eq!(stats.seen, 0);
    assert!(!stats.skipped);
    let used_after: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'NOAA_SWPC'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        used_after, used_before,
        "a no-work run must not reserve budget"
    );

    suppress_all_but(&pool, &["kp_1m"]).await;
    let fetched_before: DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM space_weather_observations")
            .fetch_one(&pool)
            .await
            .unwrap();
    let (third, requests) = sync(&pool, happy_responses()).await;
    let stats = third.expect("one forced-due unchanged product succeeds");
    assert_eq!(requests.len(), 1);
    assert!(requests[0].starts_with("GET /json/planetary_k_index_1m.json"));
    assert_eq!(stats.seen, 0, "identical 200 body skips parsing");
    assert_eq!(observation_count(&pool, "kp_1m").await, before);
    let fetched_after: DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM space_weather_observations")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        fetched_after, fetched_before,
        "identical 200 body does not rewrite observations"
    );
    let cache: (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache
         WHERE source_key = 'NOAA_SWPC' AND request_key = 'noaa_swpc:kp_1m'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "NOT_MODIFIED");
    assert_eq!(cache.1.as_deref(), Some("\"kp_1m-v1\""));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn a_304_skips_parsing_and_marks_the_product_healthy(pool: PgPool) {
    suppress_all_but(&pool, &["kp_1m"]).await;
    seed_observation(&pool, "kp_1m", "", 0.42).await;

    let mut responses = HashMap::new();
    responses.insert(
        "/json/planetary_k_index_1m.json".to_string(),
        not_modified(),
    );
    let server = MockServer::new(responses).await;
    set_source(&pool, &server.base_url).await;

    let request_key = "noaa_swpc:kp_1m".to_string();
    sqlx::query(
        "INSERT INTO fetch_cache
             (source_key, request_key, etag, last_modified, content_sha256,
              fetched_at, status)
         VALUES ('NOAA_SWPC', $1, '\"kp-1m-v1\"',
                 'Fri, 04 Dec 2026 09:22:04 GMT', repeat('b', 64), now(), 'OK')",
    )
    .bind(&request_key)
    .execute(&pool)
    .await
    .unwrap();

    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::NoaaSwpc)
        .await
        .expect("304 is a successful skip")
        .expect("automatic worker stats");
    assert_eq!(stats.seen, 0);

    let requests = server.requests().await;
    assert_eq!(requests.len(), 1);
    let lower = requests[0].to_ascii_lowercase();
    assert!(
        lower.contains("if-none-match: \"kp-1m-v1\""),
        "{requests:?}"
    );
    assert!(lower.contains("if-modified-since: fri, 04 dec 2026 09:22:04 gmt"));

    let value: f64 = sqlx::query_scalar(
        "SELECT value FROM space_weather_observations
         WHERE source_key = 'NOAA_SWPC' AND product = 'kp_1m'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(value, 0.42, "304 never replaces the last good row");

    let cache: (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache
         WHERE source_key = 'NOAA_SWPC'
           AND request_key = 'noaa_swpc:kp_1m'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "NOT_MODIFIED");
    assert_eq!(cache.1.as_deref(), Some("\"kp-1m-v1\""));

    let state: (Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT last_success_at, last_error FROM space_weather_feed_state
         WHERE source_key = 'NOAA_SWPC' AND product = 'kp_1m'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(state.0.is_some());
    assert!(state.1.is_none());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn a_404_fails_only_its_product_and_keeps_the_last_good_rows(pool: PgPool) {
    suppress_all_but(&pool, &["kp_1m", "kp_3h"]).await;
    seed_observation(&pool, "kp_1m", "", 0.42).await;

    let mut responses = happy_responses();
    responses.insert(
        "/json/planetary_k_index_1m.json".to_string(),
        failure("404 Not Found", ERROR_404),
    );
    let (result, requests) = sync(&pool, responses).await;
    let error = result.expect_err("a moved endpoint fails the run");
    assert!(error.to_string().contains("404"), "unexpected: {error}");
    assert_eq!(requests.len(), 2, "kp_3h is still attempted");
    assert!(
        requests
            .iter()
            .any(|request| request.contains("/products/noaa-planetary-k-index.json")),
        "kp_3h is still attempted: {requests:?}"
    );

    let value: f64 = sqlx::query_scalar(
        "SELECT value FROM space_weather_observations
         WHERE source_key = 'NOAA_SWPC' AND product = 'kp_1m'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(value, 0.42, "the last good Kp 1m row is kept");
    assert_eq!(observation_count(&pool, "kp_3h").await, 59);

    let states: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT product, last_error FROM space_weather_feed_state
         WHERE source_key = 'NOAA_SWPC' ORDER BY product",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let kp_1m = states
        .iter()
        .find(|(product, _)| product == "kp_1m")
        .unwrap();
    assert!(kp_1m.1.as_deref().unwrap().contains("404"));
    let kp_3h = states
        .iter()
        .find(|(product, _)| product == "kp_3h")
        .unwrap();
    assert!(kp_3h.1.is_none());

    let cache: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'NOAA_SWPC'
           AND request_key = 'noaa_swpc:kp_1m'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "ERROR");
    assert!(
        cache.1.is_some_and(|next| next > Utc::now()),
        "a permanent error gets a slow per-product retry"
    );

    let budget_next: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_budget WHERE source_key = 'NOAA_SWPC'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        budget_next.is_none_or(|next| next <= Utc::now()),
        "a product 404 must not block the whole source"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn a_429_backs_off_and_never_blanks_the_last_good_row(pool: PgPool) {
    suppress_all_but(&pool, &["kp_1m"]).await;
    seed_observation(&pool, "kp_1m", "", 0.42).await;

    let mut responses = HashMap::new();
    responses.insert(
        "/json/planetary_k_index_1m.json".to_string(),
        rate_limited(),
    );
    let server = MockServer::new(responses).await;
    set_source(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::NoaaSwpc)
        .await
        .expect_err("429 fails the run");
    assert!(
        error.to_string().to_ascii_lowercase().contains("rate"),
        "unexpected: {error}"
    );
    assert_eq!(
        server.requests().await.len(),
        1,
        "429 is not retried inline"
    );

    let value: f64 = sqlx::query_scalar(
        "SELECT value FROM space_weather_observations
         WHERE source_key = 'NOAA_SWPC' AND product = 'kp_1m'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(value, 0.42);

    let cache: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'NOAA_SWPC'
           AND request_key = 'noaa_swpc:kp_1m'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "RATE_LIMITED");
    assert!(cache.1.is_some_and(|next| next > Utc::now()));

    let budget_next: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_budget WHERE source_key = 'NOAA_SWPC'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(budget_next.is_some_and(|next| next > Utc::now()));

    // The next immediate run has no due work (the cache backoff is active),
    // so it does not reserve budget or fetch again.
    let stats = run_once(&pool, &store, WorkerSource::NoaaSwpc)
        .await
        .expect("a backoff-only run is not an error")
        .expect("automatic worker stats");
    assert_eq!(stats.seen, 0);
    assert!(!stats.skipped);
    assert_eq!(
        server.requests().await.len(),
        1,
        "the backoff-only run never fetched again"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn a_429_stops_the_rest_of_the_run_immediately(pool: PgPool) {
    suppress_all_but(&pool, &["kp_1m", "kp_3h"]).await;

    let mut responses = happy_responses();
    responses.insert(
        "/json/planetary_k_index_1m.json".to_string(),
        rate_limited(),
    );
    let server = MockServer::new(responses).await;
    set_source(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::NoaaSwpc)
        .await
        .expect_err("429 fails the run");
    assert!(
        error.to_string().to_ascii_lowercase().contains("rate"),
        "unexpected: {error}"
    );
    assert_eq!(
        server.requests().await.len(),
        1,
        "the later kp_3h product must not be requested after a 429"
    );
    assert_eq!(
        observation_count(&pool, "kp_3h").await,
        0,
        "no later product was written"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn a_5xx_backs_off_immediately_and_keeps_the_last_good_row(pool: PgPool) {
    suppress_all_but(&pool, &["kp_1m"]).await;
    seed_observation(&pool, "kp_1m", "", 0.42).await;

    let mut responses = HashMap::new();
    responses.insert(
        "/json/planetary_k_index_1m.json".to_string(),
        failure("503 Service Unavailable", b"try later"),
    );
    let (result, requests) = sync(&pool, responses).await;
    let error = result.expect_err("5xx fails the run");
    assert!(error.to_string().contains("503"), "unexpected: {error}");
    assert_eq!(requests.len(), 1, "5xx is not retried inline");

    let value: f64 = sqlx::query_scalar(
        "SELECT value FROM space_weather_observations
         WHERE source_key = 'NOAA_SWPC' AND product = 'kp_1m'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(value, 0.42);

    let cache: (String, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'NOAA_SWPC'
           AND request_key = 'noaa_swpc:kp_1m'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "ERROR");
    assert!(cache.1.is_some_and(|next| next > Utc::now()));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn daily_product_503_retry_uses_the_cache_backoff(pool: PgPool) {
    assert_daily_product_retries_on_cache_backoff(
        &pool,
        "NOAA SWPC f107_30d unavailable: HTTP 503",
        480,
    )
    .await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn daily_product_404_retry_uses_the_permanent_backoff(pool: PgPool) {
    assert_daily_product_retries_on_cache_backoff(
        &pool,
        "NOAA SWPC f107_30d fetch failed: HTTP 404",
        1_800,
    )
    .await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn a_schema_change_fails_the_product_without_blanking(pool: PgPool) {
    suppress_all_but(&pool, &["xray_1d"]).await;
    sqlx::query(
        "INSERT INTO space_weather_observations
             (source_key, product, component, valid_at, value, unit, quality, raw)
         VALUES ('NOAA_SWPC', 'xray_flux', '0.1-0.8nm',
                 '2026-12-04T09:20:00Z', 1e-6, 'W/m^2', 'observed', '{}'::jsonb)",
    )
    .execute(&pool)
    .await
    .unwrap();

    let mut responses = HashMap::new();
    responses.insert(
        "/json/goes/primary/xrays-1-day.json".to_string(),
        ok(br#"{"unexpected": true}"#),
    );
    let (result, requests) = sync(&pool, responses).await;
    let error = result.expect_err("a changed JSON shape fails the product");
    assert!(
        error.to_string().to_ascii_lowercase().contains("schema"),
        "unexpected: {error}"
    );
    assert_eq!(requests.len(), 1);

    let value: f64 = sqlx::query_scalar(
        "SELECT value FROM space_weather_observations
         WHERE source_key = 'NOAA_SWPC' AND product = 'xray_flux'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(value, 1e-6);

    let state: (Option<String>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT last_error, last_success_at FROM space_weather_feed_state
         WHERE source_key = 'NOAA_SWPC' AND product = 'xray_1d'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        state
            .0
            .as_deref()
            .unwrap()
            .to_ascii_lowercase()
            .contains("schema")
    );
    assert!(state.1.is_none());

    let budget_next: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_budget WHERE source_key = 'NOAA_SWPC'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(budget_next.is_none_or(|next| next <= Utc::now()));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn a_drap_404_keeps_the_last_good_grid(pool: PgPool) {
    suppress_all_but(&pool, &["drap_haf"]).await;
    seed_grid(&pool).await;

    let mut responses = HashMap::new();
    responses.insert(
        "/text/drap_global_frequencies.txt".to_string(),
        failure("404 Not Found", ERROR_404),
    );
    let (result, requests) = sync(&pool, responses).await;
    result.expect_err("a moved D-RAP endpoint fails the run");
    assert_eq!(requests.len(), 1);

    let grid: (DateTime<Utc>, i32, f64) = sqlx::query_as(
        "SELECT valid_at, array_length(values, 1), bbox_max
         FROM space_weather_grids
         WHERE source_key = 'NOAA_SWPC' AND product = 'drap_haf_1db'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        grid.0,
        "2026-12-04T08:31:00Z".parse::<DateTime<Utc>>().unwrap()
    );
    assert_eq!(grid.1, 4);
    assert_eq!(grid.2, 1.1);

    let state: Option<String> = sqlx::query_scalar(
        "SELECT last_error FROM space_weather_feed_state
         WHERE source_key = 'NOAA_SWPC' AND product = 'drap_haf'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(state.unwrap().contains("404"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn duplicate_observation_keys_are_deduped_before_upsert(pool: PgPool) {
    suppress_all_but(&pool, &["kp_1m"]).await;

    let mut payload: Value = serde_json::from_slice(KP_1M).expect("Kp 1m fixture");
    let duplicate = payload
        .as_array()
        .unwrap()
        .first()
        .expect("one Kp 1m row")
        .clone();
    payload.as_array_mut().unwrap().push(duplicate);
    let body = serde_json::to_vec(&payload).unwrap();

    let mut responses = HashMap::new();
    responses.insert("/json/planetary_k_index_1m.json".to_string(), ok(&body));
    let (result, requests) = sync(&pool, responses).await;
    let stats = result.expect("duplicate keys must not abort the upsert");
    assert_eq!(requests.len(), 1);
    assert_eq!(
        stats.seen, 359,
        "the duplicate is collapsed before batching"
    );
    assert_eq!(observation_count(&pool, "kp_1m").await, 359);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn kp_forecast_rows_never_overwrite_observed_kp_3h(pool: PgPool) {
    suppress_all_but(&pool, &["kp_forecast"]).await;
    sqlx::query(
        "INSERT INTO space_weather_observations
             (source_key, product, component, valid_at, value, unit, quality, raw)
         VALUES ('NOAA_SWPC', 'kp_3h', '', '2026-12-04T06:00:00Z', 3.33,
                 'unitless', 'observed', '{}'::jsonb)",
    )
    .execute(&pool)
    .await
    .unwrap();

    let (result, requests) = sync(&pool, happy_responses()).await;
    result.expect("kp_forecast sync succeeds");
    assert_eq!(requests.len(), 1);

    let observed: f64 = sqlx::query_scalar(
        "SELECT value FROM space_weather_observations
         WHERE source_key = 'NOAA_SWPC' AND product = 'kp_3h'
           AND valid_at = '2026-12-04T06:00:00Z'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(observed, 3.33, "the official observed row is untouched");

    let counts: Vec<(String, i64)> = sqlx::query_as(
        "SELECT quality, count(*) FROM space_weather_observations
         WHERE source_key = 'NOAA_SWPC' AND product = 'kp_forecast'
         GROUP BY quality ORDER BY quality",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        counts,
        vec![
            ("estimated".to_string(), 5),
            ("observed".to_string(), 59),
            ("predicted".to_string(), 17),
        ]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn noaa_run_budget_exhaustion_skips_without_http_or_writes(pool: PgPool) {
    let server = MockServer::new(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    sqlx::query("UPDATE source_catalog SET daily_budget = 0 WHERE key = 'NOAA_SWPC'")
        .execute(&pool)
        .await
        .unwrap();
    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::NoaaSwpc)
        .await
        .unwrap()
        .expect("automatic worker stats");
    assert!(stats.skipped);
    assert!(server.requests().await.is_empty());
    let observations: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM space_weather_observations WHERE source_key = 'NOAA_SWPC'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(observations, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn noaa_production_interval_backfills_all_products_with_one_reservation(pool: PgPool) {
    let server = MockServer::new(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    sqlx::query(
        "UPDATE source_catalog
         SET refresh_interval_secs = 3600, daily_budget = 1
         WHERE key = 'NOAA_SWPC'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::NoaaSwpc)
        .await
        .unwrap()
        .unwrap();
    assert!(stats.seen > 8_000);
    assert_eq!(server.requests().await.len(), PRODUCTS.len());
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'NOAA_SWPC'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one run-level reservation");

    suppress_all_but(&pool, &["kp_1m"]).await;
    let requests_before = server.requests().await.len();
    let skipped = run_once(&pool, &store, WorkerSource::NoaaSwpc)
        .await
        .unwrap()
        .unwrap();
    assert!(skipped.skipped, "production interval blocks the next run");
    assert_eq!(server.requests().await.len(), requests_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn earlier_product_success_then_later_failure_keeps_previous_source_freshness(pool: PgPool) {
    suppress_all_but(&pool, &["kp_1m", "kp_3h"]).await;
    let previous = "2026-01-01T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
    sqlx::query(
        "UPDATE source_freshness SET last_success_at = $1, last_error = NULL
         WHERE source_key = 'NOAA_SWPC'",
    )
    .bind(previous)
    .execute(&pool)
    .await
    .unwrap();

    let mut responses = happy_responses();
    responses.insert(
        "/products/noaa-planetary-k-index.json".to_string(),
        failure("404 Not Found", ERROR_404),
    );
    let (result, requests) = sync(&pool, responses).await;
    let error = result.expect_err("the later product failure fails the run");
    assert!(error.to_string().contains("404"), "unexpected: {error}");
    assert_eq!(requests.len(), 2, "kp_1m succeeds before kp_3h fails");
    assert!(
        requests[0].starts_with("GET /json/planetary_k_index_1m.json"),
        "{requests:?}"
    );

    let (last_success, last_error): (Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT last_success_at, last_error FROM source_freshness WHERE source_key = 'NOAA_SWPC'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        last_success,
        Some(previous),
        "an earlier successful product must not mark the source fresh after a later failure"
    );
    assert!(
        last_error
            .as_deref()
            .is_some_and(|message| message.contains("404")),
        "the failed product error remains recorded: {last_error:?}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn identical_200_hash_skips_parse_and_changed_200_rewrites(pool: PgPool) {
    suppress_all_but(&pool, &["kp_1m"]).await;
    let (first, requests) = sync(&pool, happy_responses()).await;
    let first = first.expect("initial kp_1m sync succeeds");
    assert_eq!(first.seen, 359);
    assert_eq!(requests.len(), 1);
    let before_fetched: DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM space_weather_observations")
            .fetch_one(&pool)
            .await
            .unwrap();

    suppress_all_but(&pool, &["kp_1m"]).await;
    let (second, requests) = sync(&pool, happy_responses()).await;
    let second = second.expect("identical 200 body is a no-op success");
    assert_eq!(requests.len(), 1, "forced-due product sends one request");
    assert_eq!(second.seen, 0, "identical 200 body skips parsing");
    assert_eq!(second.changed, 0);
    assert_eq!(observation_count(&pool, "kp_1m").await, 359);
    let after_fetched: DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM space_weather_observations")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        after_fetched, before_fetched,
        "identical 200 body does not rewrite observations"
    );
    let cache: (String, Option<String>, Option<i32>) = sqlx::query_as(
        "SELECT status, etag, length(content_sha256)::int
         FROM fetch_cache
         WHERE source_key = 'NOAA_SWPC' AND request_key = 'noaa_swpc:kp_1m'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "NOT_MODIFIED");
    assert_eq!(cache.1.as_deref(), Some("\"kp_1m-v1\""));
    assert_eq!(cache.2, Some(64));

    suppress_all_but(&pool, &["kp_1m"]).await;
    let mut changed_responses = happy_responses();
    let mut changed: Value = serde_json::from_slice(KP_1M).unwrap();
    changed[0]["kp_index"] = serde_json::json!(9);
    let changed_body = serde_json::to_vec(&changed).unwrap();
    let mut response = ok(&changed_body);
    response.headers.push(("ETag", "\"kp_1m-v2\"".to_string()));
    changed_responses.insert("/json/planetary_k_index_1m.json".to_string(), response);
    let (third, requests) = sync(&pool, changed_responses).await;
    let third = third.expect("changed 200 body rewrites observations");
    assert_eq!(requests.len(), 1);
    assert_eq!(third.seen, 359);
    let changed_fetched: DateTime<Utc> =
        sqlx::query_scalar("SELECT max(fetched_at) FROM space_weather_observations")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(changed_fetched > before_fetched);
    let cache: (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache
         WHERE source_key = 'NOAA_SWPC' AND request_key = 'noaa_swpc:kp_1m'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "OK");
    assert_eq!(cache.1.as_deref(), Some("\"kp_1m-v2\""));
}
