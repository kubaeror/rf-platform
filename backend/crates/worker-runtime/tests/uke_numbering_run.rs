//! Database and mock-HTTP tests for the UKE numbering-plan worker.
//!
//! Every test uses a local multi-request mock server; the live registry is
//! never contacted. The mock routes by the `{category}_tables.json` path suffix
//! and answers 304 by default, so each test lists only the categories it wants
//! to change.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use blob_store::ManualImportStore;
use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::{WorkerSource, run_once};

#[derive(Clone)]
struct MockResponse {
    status: &'static str,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

fn ok(etag: &str, body: Vec<u8>) -> MockResponse {
    MockResponse {
        status: "200 OK",
        headers: vec![("ETag", etag.to_string())],
        body,
    }
}

fn not_modified() -> MockResponse {
    MockResponse {
        status: "304 Not Modified",
        headers: Vec::new(),
        body: Vec::new(),
    }
}

fn server_error() -> MockResponse {
    MockResponse {
        status: "500 Internal Server Error",
        headers: Vec::new(),
        body: Vec::new(),
    }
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

async fn mock_server(responses: HashMap<String, MockResponse>) -> MockServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let responses = Arc::new(responses);
    let captured = requests.clone();
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let captured = captured.clone();
            let responses = responses.clone();
            tokio::spawn(async move {
                let mut buffer = vec![0u8; 16 * 1024];
                let read = stream.read(&mut buffer).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                let category = category_of(&request);
                captured.lock().await.push(request);

                let response = responses
                    .get(&category)
                    .cloned()
                    .unwrap_or_else(not_modified);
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
        base_url: format!("http://{address}/pl"),
        requests,
        task,
    }
}

/// Extracts `pstn` from `GET /pl/pstn_tables.json?start=0&length=50000`.
fn category_of(request: &str) -> String {
    let path = request
        .lines()
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .nth(1)
        .unwrap_or_default();
    let file = path.split('?').next().unwrap_or(path);
    let name = file.rsplit('/').next().unwrap_or(file);
    name.strip_suffix("_tables.json")
        .unwrap_or(name)
        .to_string()
}

fn table(rows: Vec<Value>) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "recordsTotal": rows.len(),
        "recordsFiltered": rows.len(),
        "data": rows,
    }))
    .unwrap()
}

fn pstn_rows() -> Vec<Value> {
    vec![
        json!({
            "id": "1",
            "scope": "12(5,7)",
            "provider_id": "99991",
            "provider_name": "Rezerwa regulacyjna",
            "zone_ab": "12",
            "zone_name": "KRAKÓW",
            "zone_symbol": "SN-KR",
            "numbering_area": "CAŁA SN",
            "modification": "2015-07-20"
        }),
        json!({
            "id": "2",
            "scope": "121(0,1-8)",
            "provider_id": "99991",
            "provider_name": "Rezerwa regulacyjna",
            "zone_ab": "12",
            "zone_name": "KRAKÓW",
            "zone_symbol": "SN-KR",
            "numbering_area": "CAŁA SN",
            "modification": "2015-07-20"
        }),
    ]
}

fn aus_rows() -> Vec<Value> {
    vec![
        json!({
            "id": "1",
            "number": "19007",
            "provider_id": "748",
            "provider_name": "Intelligent Technologies S.A.",
            "service_description": "informacja usługowo-handlowa",
            "zone_ab": "12",
            "zone_name": "KRAKÓW",
            "zone_symbol": "SN-KR",
            "modification": "2023-12-06"
        }),
        json!({
            "id": "2",
            "number": "19009",
            "provider_id": "1",
            "provider_name": "Orange Polska S.A.",
            "service_description": "informacja usługowo-handlowa",
            "zone_ab": "12",
            "zone_name": "KRAKÓW",
            "zone_symbol": "SN-KR",
            "modification": "2015-08-25"
        }),
    ]
}

fn default_responses() -> HashMap<String, MockResponse> {
    HashMap::new()
}

async fn set_source(pool: &PgPool, base_url: &str, daily_budget: i64) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = $2
         WHERE key = 'UKE_NUMBERING'",
    )
    .bind(base_url)
    .bind(daily_budget)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_plan(pool: &PgPool, category: &str, external_id: &str, number_raw: &str) {
    sqlx::query(
        "INSERT INTO numbering_plans
             (source, external_id, category, number_raw, raw, fetched_at, updated_at)
         VALUES ('UKE_NUMBERING', $1, $2, $3, '{}'::jsonb,
                 now() - interval '2 days', now() - interval '2 days')",
    )
    .bind(external_id)
    .bind(category)
    .bind(number_raw)
    .execute(pool)
    .await
    .unwrap();
}

#[derive(Debug, sqlx::FromRow)]
struct PlanRow {
    external_id: String,
    category: String,
    number_raw: String,
    number_prefix: Option<String>,
    number_pattern: Option<String>,
    provider_id: Option<String>,
    provider_name: Option<String>,
    zone_ab: Option<String>,
    zone_name: Option<String>,
    zone_symbol: Option<String>,
    numbering_area: Option<String>,
    modified_at: Option<NaiveDate>,
    raw: Value,
    license: String,
    attribution: String,
    confidence: String,
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn numbering_run_writes_two_fresh_categories_and_is_idempotent(pool: PgPool) {
    let mut responses = default_responses();
    responses.insert("pstn".to_string(), ok("\"pstn-v1\"", table(pstn_rows())));
    responses.insert("aus".to_string(), ok("\"aus-v1\"", table(aus_rows())));
    let server = mock_server(responses).await;
    set_source(&pool, &server.base_url, 100).await;
    let store = ManualImportStore::in_memory();

    let stats = run_once(&pool, &store, WorkerSource::UkeNumbering)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 4);
    assert_eq!(stats.changed, 4);
    assert!(!stats.skipped);

    let counts: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM numbering_plans WHERE source = 'UKE_NUMBERING'),
                (SELECT count(*) FROM numbering_plans
                  WHERE source = 'UKE_NUMBERING' AND category = 'PSTN'),
                (SELECT count(*) FROM numbering_plans
                  WHERE source = 'UKE_NUMBERING' AND category = 'AUS')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (4, 2, 2));

    let plan = sqlx::query_as::<_, PlanRow>(
        "SELECT external_id, category, number_raw, number_prefix, number_pattern,
                provider_id, provider_name, zone_ab, zone_name, zone_symbol,
                numbering_area, modified_at, raw, license, attribution, confidence
         FROM numbering_plans
         WHERE source = 'UKE_NUMBERING' AND category = 'PSTN' AND number_raw = '12(5,7)'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(plan.category, "PSTN");
    assert_eq!(plan.number_raw, "12(5,7)");
    assert_eq!(plan.number_prefix.as_deref(), Some("12"));
    assert_eq!(plan.number_pattern.as_deref(), Some("5,7"));
    assert_eq!(plan.provider_id.as_deref(), Some("99991"));
    assert_eq!(plan.provider_name.as_deref(), Some("Rezerwa regulacyjna"));
    assert_eq!(plan.zone_ab.as_deref(), Some("12"));
    assert_eq!(plan.zone_name.as_deref(), Some("KRAKÓW"));
    assert_eq!(plan.zone_symbol.as_deref(), Some("SN-KR"));
    assert_eq!(plan.numbering_area.as_deref(), Some("CAŁA SN"));
    assert_eq!(plan.modified_at, NaiveDate::from_ymd_opt(2015, 7, 20));
    assert_eq!(plan.raw["provider_name"], json!("Rezerwa regulacyjna"));
    assert_eq!(plan.raw.as_object().unwrap().len(), 9);
    assert_eq!(plan.license, "CC0 1.0");
    assert_eq!(plan.attribution, "Urząd Komunikacji Elektronicznej");
    assert_eq!(plan.confidence, "HIGH");
    assert_eq!(plan.external_id.len(), 64);

    let (heartbeat, run, cache_ok, cache_not_modified): (String, String, i64, i64) =
        sqlx::query_as(
            "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'uke-numbering-worker'),
                (SELECT status FROM worker_runs
                  WHERE worker = 'uke-numbering-worker' ORDER BY id DESC LIMIT 1),
                (SELECT count(*) FROM fetch_cache
                  WHERE source_key = 'UKE_NUMBERING' AND status = 'OK'),
                (SELECT count(*) FROM fetch_cache
                  WHERE source_key = 'UKE_NUMBERING' AND status = 'NOT_MODIFIED')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(heartbeat, "OK");
    assert_eq!(run, "OK");
    assert_eq!(cache_ok, 2);
    assert_eq!(cache_not_modified, 12);

    let requests = server.requests.lock().await.clone();
    assert_eq!(requests.len(), 14);
    for category in [
        "pstn", "plmn", "mnc", "ndsi", "aus", "hesc", "ndin", "nds", "ispc", "nspc", "voip",
        "nrnp", "m2m", "orvc",
    ] {
        assert!(
            requests.iter().any(|request| request
                .contains(&format!("/{category}_tables.json?start=0&length=50000"))),
            "missing request for {category}"
        );
    }

    let ids_before: Vec<(String, String)> = sqlx::query_as(
        "SELECT category, external_id FROM numbering_plans
         WHERE source = 'UKE_NUMBERING' ORDER BY category, external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    let second = run_once(&pool, &store, WorkerSource::UkeNumbering)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.seen, 0, "identical 200 categories skip parse/upsert");
    assert_eq!(second.changed, 0);

    let ids_after: Vec<(String, String)> = sqlx::query_as(
        "SELECT category, external_id FROM numbering_plans
         WHERE source = 'UKE_NUMBERING' ORDER BY category, external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        ids_after, ids_before,
        "a repeated snapshot must be idempotent"
    );

    let requests = server.requests.lock().await.clone();
    assert_eq!(requests.len(), 28);
    let second_pstn = requests
        .iter()
        .skip(14)
        .find(|request| request.contains("/pstn_tables.json"))
        .expect("second run must request pstn");
    assert!(
        second_pstn
            .to_ascii_lowercase()
            .contains("if-none-match: \"pstn-v1\""),
        "conditional ETag missing: {second_pstn}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn numbering_failure_in_a_later_category_writes_nothing(pool: PgPool) {
    seed_plan(&pool, "PSTN", "seed-pstn", "12(5,7)").await;
    seed_plan(&pool, "AUS", "seed-aus", "19007").await;

    let mut responses = default_responses();
    responses.insert("pstn".to_string(), ok("\"pstn-v1\"", table(pstn_rows())));
    responses.insert("aus".to_string(), server_error());
    let server = mock_server(responses).await;
    set_source(&pool, &server.base_url, 100).await;
    let store = ManualImportStore::in_memory();

    let error = run_once(&pool, &store, WorkerSource::UkeNumbering)
        .await
        .expect_err("a 500 in any category must fail the run");
    assert!(error.to_string().contains("500"), "{error}");

    let rows: Vec<(String, String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT external_id, number_raw, fetched_at FROM numbering_plans
         WHERE source = 'UKE_NUMBERING' ORDER BY category",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2, "all-or-nothing must keep the previous rows");
    assert_eq!(rows[0].0, "seed-aus");
    assert_eq!(rows[0].1, "19007");
    assert_eq!(rows[1].0, "seed-pstn");
    assert_eq!(rows[1].1, "12(5,7)");

    let pstn_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM numbering_plans
         WHERE source = 'UKE_NUMBERING' AND category = 'PSTN'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(pstn_rows, 1, "the 200 body must not be written");

    let (cache, pstn_cache, heartbeat, run): (String, i64, String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM fetch_cache
                  WHERE source_key = 'UKE_NUMBERING'
                    AND request_key = 'uke_numbering:aus'),
                (SELECT count(*) FROM fetch_cache
                  WHERE source_key = 'UKE_NUMBERING'
                    AND request_key = 'uke_numbering:pstn'),
                (SELECT status FROM worker_heartbeats WHERE worker = 'uke-numbering-worker'),
                (SELECT status FROM worker_runs
                  WHERE worker = 'uke-numbering-worker' ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, "ERROR");
    assert_eq!(pstn_cache, 0, "unwritten 200 bodies must not be cached");
    assert_eq!(heartbeat, "FAILED");
    assert_eq!(run, "FAILED");

    let freshness: Option<String> = sqlx::query_scalar(
        "SELECT last_error FROM source_freshness WHERE source_key = 'UKE_NUMBERING'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(freshness.unwrap_or_default().contains("500"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn numbering_prunes_only_fresh_categories(pool: PgPool) {
    let mut first = default_responses();
    first.insert("pstn".to_string(), ok("\"pstn-v1\"", table(pstn_rows())));
    first.insert("aus".to_string(), ok("\"aus-v1\"", table(aus_rows())));
    let first_server = mock_server(first).await;
    set_source(&pool, &first_server.base_url, 100).await;
    let store = ManualImportStore::in_memory();

    run_once(&pool, &store, WorkerSource::UkeNumbering)
        .await
        .unwrap()
        .unwrap();
    let seeded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM numbering_plans WHERE source = 'UKE_NUMBERING'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(seeded, 4);

    // Age every written row, then add a stale row to both categories.
    sqlx::query(
        "UPDATE numbering_plans SET fetched_at = now() - interval '1 day'
         WHERE source = 'UKE_NUMBERING'",
    )
    .execute(&pool)
    .await
    .unwrap();
    seed_plan(&pool, "PSTN", "stale-pstn", "999").await;
    seed_plan(&pool, "AUS", "stale-aus", "999").await;

    // The second server returns a changed PSTN snapshot and 304 for AUS.
    let mut second = default_responses();
    let mut changed_rows = pstn_rows();
    changed_rows[0]["modification"] = json!("2015-07-21");
    second.insert("pstn".to_string(), ok("\"pstn-v2\"", table(changed_rows)));
    let second_server = mock_server(second).await;
    set_source(&pool, &second_server.base_url, 100).await;
    let before_second_run = Utc::now();

    let stats = run_once(&pool, &store, WorkerSource::UkeNumbering)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 2);
    assert_eq!(stats.changed, 2);

    let (pstn, aus, stale_pstn, stale_aus): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM numbering_plans
                  WHERE source = 'UKE_NUMBERING' AND category = 'PSTN'),
                (SELECT count(*) FROM numbering_plans
                  WHERE source = 'UKE_NUMBERING' AND category = 'AUS'),
                (SELECT count(*) FROM numbering_plans
                  WHERE source = 'UKE_NUMBERING' AND external_id = 'stale-pstn'),
                (SELECT count(*) FROM numbering_plans
                  WHERE source = 'UKE_NUMBERING' AND external_id = 'stale-aus')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(pstn, 2, "the fresh PSTN category prunes stale rows");
    assert_eq!(stale_pstn, 0);
    assert_eq!(aus, 3, "the 304 AUS category is untouched");
    assert_eq!(stale_aus, 1);

    let fresh_pstn: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM numbering_plans
         WHERE source = 'UKE_NUMBERING' AND category = 'PSTN' AND fetched_at >= $1",
    )
    .bind(before_second_run)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(fresh_pstn, 2);

    let second_requests = second_server.requests.lock().await.clone();
    assert_eq!(second_requests.len(), 14);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn numbering_prune_guard_keeps_a_small_snapshot(pool: PgPool) {
    for index in 0..5 {
        seed_plan(
            &pool,
            "PSTN",
            &format!("seed-{index}"),
            &format!("10{index}"),
        )
        .await;
    }

    let mut responses = default_responses();
    responses.insert(
        "pstn".to_string(),
        ok(
            "\"pstn-v1\"",
            table(vec![json!({
                "id": "1",
                "scope": "12(5,7)",
                "provider_id": "99991",
                "provider_name": "Rezerwa regulacyjna",
                "zone_ab": "12",
                "zone_name": "KRAKÓW",
                "zone_symbol": "SN-KR",
                "numbering_area": "CAŁA SN",
                "modification": "2015-07-20"
            })]),
        ),
    );
    let server = mock_server(responses).await;
    set_source(&pool, &server.base_url, 100).await;
    let store = ManualImportStore::in_memory();

    let stats = run_once(&pool, &store, WorkerSource::UkeNumbering)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 1);

    let (total, seeded): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM numbering_plans
                  WHERE source = 'UKE_NUMBERING' AND category = 'PSTN'),
                (SELECT count(*) FROM numbering_plans
                  WHERE source = 'UKE_NUMBERING' AND external_id LIKE 'seed-%')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(total, 6);
    assert_eq!(seeded, 5, "a snapshot below 50% must not prune");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn numbering_all_not_modified_is_a_no_op(pool: PgPool) {
    seed_plan(&pool, "PSTN", "seed-pstn", "12(5,7)").await;
    let server = mock_server(default_responses()).await;
    set_source(&pool, &server.base_url, 100).await;
    let store = ManualImportStore::in_memory();

    let stats = run_once(&pool, &store, WorkerSource::UkeNumbering)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats, worker_runtime::RunStats::default());
    assert!(!stats.skipped);

    let (rows, cache): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM numbering_plans WHERE source = 'UKE_NUMBERING'),
                (SELECT count(*) FROM fetch_cache
                  WHERE source_key = 'UKE_NUMBERING' AND status = 'NOT_MODIFIED')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 1);
    assert_eq!(cache, 14);
    assert_eq!(server.requests.lock().await.len(), 14);

    let heartbeat: String = sqlx::query_scalar(
        "SELECT status FROM worker_heartbeats WHERE worker = 'uke-numbering-worker'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "OK");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn exhausted_budget_skips_all_http_and_records_skipped(pool: PgPool) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    set_source(&pool, &format!("http://{address}/pl"), 0).await;
    let store = ManualImportStore::in_memory();

    let stats = run_once(&pool, &store, WorkerSource::UkeNumbering)
        .await
        .unwrap()
        .unwrap();
    assert!(stats.skipped);
    assert_eq!(stats.seen, 0);

    assert!(
        tokio::time::timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err(),
        "budget exhaustion must not contact the server"
    );

    let (heartbeat, run, rows): (String, String, i64) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'uke-numbering-worker'),
                (SELECT status FROM worker_runs
                  WHERE worker = 'uke-numbering-worker' ORDER BY id DESC LIMIT 1),
                (SELECT count(*) FROM numbering_plans WHERE source = 'UKE_NUMBERING')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "SKIPPED");
    assert_eq!(run, "SKIPPED");
    assert_eq!(rows, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn numbering_304_then_import_failure_restores_last_success(pool: PgPool) {
    let mut first = default_responses();
    first.insert("pstn".to_string(), ok("\"pstn-v1\"", table(pstn_rows())));
    first.insert("aus".to_string(), ok("\"aus-v1\"", table(aus_rows())));
    let first_server = mock_server(first).await;
    set_source(&pool, &first_server.base_url, 100).await;
    let store = ManualImportStore::in_memory();
    run_once(&pool, &store, WorkerSource::UkeNumbering)
        .await
        .unwrap()
        .unwrap();
    let last_success: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'UKE_NUMBERING'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(last_success.is_some());

    // Every unspecified category returns 304 (marking freshness); aus carries
    // a malformed 200 body and fails the import after those 304s.
    let mut second = default_responses();
    second.insert("aus".to_string(), ok("\"aus-bad\"", b"not json".to_vec()));
    let second_server = mock_server(second).await;
    set_source(&pool, &second_server.base_url, 100).await;
    let error = run_once(&pool, &store, WorkerSource::UkeNumbering)
        .await
        .expect_err("malformed category fails the run");
    assert!(!error.to_string().is_empty());
    let after: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'UKE_NUMBERING'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        after, last_success,
        "an import failure after 304s must not mark the source fresh"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn numbering_identical_200_hash_skips_rewrite_and_changed_200_writes(pool: PgPool) {
    let mut first = default_responses();
    first.insert("pstn".to_string(), ok("\"pstn-v1\"", table(pstn_rows())));
    first.insert("aus".to_string(), ok("\"aus-v1\"", table(aus_rows())));
    let first_server = mock_server(first).await;
    set_source(&pool, &first_server.base_url, 100).await;
    let store = ManualImportStore::in_memory();
    let initial = run_once(&pool, &store, WorkerSource::UkeNumbering)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(initial.seen, 4);
    let before: Vec<(String, String, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT category, external_id, fetched_at, updated_at
         FROM numbering_plans WHERE source = 'UKE_NUMBERING'
         ORDER BY category, external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    let mut second = default_responses();
    second.insert("pstn".to_string(), ok("\"pstn-v2\"", table(pstn_rows())));
    second.insert("aus".to_string(), ok("\"aus-v2\"", table(aus_rows())));
    let second_server = mock_server(second).await;
    set_source(&pool, &second_server.base_url, 100).await;
    let repeated = run_once(&pool, &store, WorkerSource::UkeNumbering)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        repeated.seen, 0,
        "identical 200 categories skip parse/upsert"
    );
    assert_eq!(repeated.changed, 0);
    let after: Vec<(String, String, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT category, external_id, fetched_at, updated_at
         FROM numbering_plans WHERE source = 'UKE_NUMBERING'
         ORDER BY category, external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(after, before, "identical bodies do not rewrite domain rows");
    let cache: Vec<(String, String, Option<String>, Option<i32>)> = sqlx::query_as(
        "SELECT request_key, status, etag, length(content_sha256)::int
         FROM fetch_cache WHERE source_key = 'UKE_NUMBERING'
           AND request_key IN ('uke_numbering:pstn', 'uke_numbering:aus')
         ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        cache
            .iter()
            .map(|row| (&row.0, &row.1, row.2.as_deref(), row.3))
            .collect::<Vec<_>>(),
        vec![
            (
                &"uke_numbering:aus".to_string(),
                &"NOT_MODIFIED".to_string(),
                Some("\"aus-v1\""),
                Some(64)
            ),
            (
                &"uke_numbering:pstn".to_string(),
                &"NOT_MODIFIED".to_string(),
                Some("\"pstn-v1\""),
                Some(64)
            ),
        ]
    );

    let mut third = default_responses();
    let mut changed_rows = pstn_rows();
    changed_rows[0]["modification"] = json!("2015-07-21");
    third.insert("pstn".to_string(), ok("\"pstn-v3\"", table(changed_rows)));
    third.insert("aus".to_string(), ok("\"aus-v2\"", table(aus_rows())));
    let third_server = mock_server(third).await;
    set_source(&pool, &third_server.base_url, 100).await;
    let changed = run_once(&pool, &store, WorkerSource::UkeNumbering)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(changed.seen, 2, "only the changed PSTN category is parsed");
    assert_eq!(changed.changed, 2);
    let modified: NaiveDate = sqlx::query_scalar(
        "SELECT modified_at FROM numbering_plans
         WHERE source = 'UKE_NUMBERING' AND category = 'PSTN'
           AND number_raw = '12(5,7)'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(modified, NaiveDate::from_ymd_opt(2015, 7, 21).unwrap());
    let cache: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT request_key, status, etag FROM fetch_cache
         WHERE source_key = 'UKE_NUMBERING'
           AND request_key IN ('uke_numbering:pstn', 'uke_numbering:aus')
         ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        cache,
        vec![
            (
                "uke_numbering:aus".to_string(),
                "NOT_MODIFIED".to_string(),
                Some("\"aus-v1\"".to_string())
            ),
            (
                "uke_numbering:pstn".to_string(),
                "OK".to_string(),
                Some("\"pstn-v3\"".to_string())
            ),
        ]
    );
}
