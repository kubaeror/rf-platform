//! End-to-end RIPE Atlas worker tests against a loopback mock and PostGIS.
//! The live `atlas.ripe.net` host is never contacted.
//!
//! Run with:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p worker-runtime --test atlas_run -- --ignored`

use std::sync::Arc;

use blob_store::ManualImportStore;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::sources::atlas;
use worker_runtime::{WorkerSource, run_once};

const SNAPSHOT: usize = 830;
const PAGE_SIZE: usize = 500;

#[derive(Clone)]
struct MockReply {
    status: &'static str,
    body: Vec<u8>,
    retry_after: Option<&'static str>,
}

impl MockReply {
    fn ok(body: Vec<u8>) -> Self {
        Self {
            status: "200 OK",
            body,
            retry_after: None,
        }
    }

    fn status(status: &'static str) -> Self {
        Self {
            status,
            body: Vec::new(),
            retry_after: None,
        }
    }

    fn status_with_retry_after(status: &'static str, retry_after: &'static str) -> Self {
        Self {
            status,
            body: Vec::new(),
            retry_after: Some(retry_after),
        }
    }
}

struct MockAtlas {
    base_url: String,
    page1: Arc<Mutex<MockReply>>,
    page2: Arc<Mutex<MockReply>>,
    requests: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for MockAtlas {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl MockAtlas {
    async fn start(page1: MockReply, page2: MockReply) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let page1 = Arc::new(Mutex::new(page1));
        let page2 = Arc::new(Mutex::new(page2));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let shared_page1 = page1.clone();
        let shared_page2 = page2.clone();
        let captured = requests.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let shared_page1 = shared_page1.clone();
                let shared_page2 = shared_page2.clone();
                let captured = captured.clone();
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 32 * 1024];
                    let read = stream.read(&mut buffer).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                    captured.lock().await.push(request.clone());

                    let page = query_param(&request, "page")
                        .and_then(|value| value.parse::<u8>().ok())
                        .unwrap_or(1);
                    let reply = if page == 2 {
                        shared_page2.lock().await.clone()
                    } else {
                        shared_page1.lock().await.clone()
                    };
                    let retry_after = reply
                        .retry_after
                        .map(|value| format!("Retry-After: {value}\r\n"))
                        .unwrap_or_default();
                    let head = format!(
                        "HTTP/1.1 {}\r\nContent-Type: application/json\r\n{retry_after}Content-Length: {}\r\nConnection: close\r\n\r\n",
                        reply.status,
                        reply.body.len()
                    );
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(&reply.body).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self {
            base_url: format!(
                "http://{address}/api/v2/probes/?country_code=PL&page_size={PAGE_SIZE}"
            ),
            page1,
            page2,
            requests,
            task,
        }
    }

    async fn set_page1(&self, reply: MockReply) {
        *self.page1.lock().await = reply;
    }

    async fn set_page2(&self, reply: MockReply) {
        *self.page2.lock().await = reply;
    }

    async fn requests(&self) -> Vec<String> {
        self.requests.lock().await.clone()
    }
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = (bytes[index + 1] as char).to_digit(16);
            let low = (bytes[index + 2] as char).to_digit(16);
            if let (Some(high), Some(low)) = (high, low) {
                decoded.push((high * 16 + low) as u8);
                index += 3;
                continue;
            }
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn query_param(request: &str, key: &str) -> Option<String> {
    let target = request.lines().next()?.split_whitespace().nth(1)?;
    let query = target.split_once('?')?.1;
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(name) == key {
            return Some(percent_decode(value));
        }
    }
    None
}

fn header_value(request: &str, name: &str) -> Option<String> {
    request.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().to_string())
    })
}

fn status_for(id: i64) -> (i16, &'static str) {
    match id {
        1..=285 => (1, "Connected"),
        286..=330 => (2, "Disconnected"),
        331..=728 => (3, "Abandoned"),
        729..=808 => (4, "Written Off"),
        _ => (0, "Never Connected"),
    }
}

fn probe_row(id: i64) -> Value {
    let (status_id, status_name) = status_for(id);
    let geometry = if id % 10 == 0 {
        Value::Null
    } else {
        json!({
            "type": "Point",
            "coordinates": [
                15.0 + (id % 200) as f64 * 0.03,
                49.5 + (id % 100) as f64 * 0.04
            ],
        })
    };
    let asn_v6 = if id % 2 == 0 {
        Value::Null
    } else {
        json!(200_000 + id)
    };
    let prefix_v6 = if id % 2 == 0 {
        Value::Null
    } else {
        json!(format!("2001:db8:{}::/48", id % 65_535))
    };
    json!({
        "id": id,
        "type": "Probe",
        "status": {
            "id": status_id,
            "name": status_name,
            "since": "2026-12-06T00:00:00Z",
        },
        "status_since": 1_796_000_000_i64,
        "country_code": "PL",
        "asn_v4": 1_000 + id,
        "asn_v6": asn_v6,
        "geometry": geometry,
        "is_anchor": id % 50 == 0,
        "is_public": id % 3 != 0,
        "description": format!("Probe {id}"),
        "tags": [
            {"name": "Fibre", "slug": "fibre"},
            {"name": format!("id-{id}"), "slug": format!("id-{id}"), "extra": "ignored"},
        ],
        "address_v4": "192.0.2.1",
        "address_v6": null,
        "prefix_v4": format!("192.0.{}.0/24", id % 250),
        "prefix_v6": prefix_v6,
        "first_connected": 1_309_182_356_i64 + id,
        "last_connected": 1_796_556_444_i64,
        "total_uptime": 100_000 + id,
        "firmware_version": 4_790,
    })
}

fn page_body(count: usize, rows: &[Value], page: u8) -> Vec<u8> {
    let next = if page == 1 {
        json!("https://atlas.ripe.net/api/v2/probes/?country_code=PL&page=2&page_size=500")
    } else {
        Value::Null
    };
    let previous = if page == 1 {
        Value::Null
    } else {
        json!("https://atlas.ripe.net/api/v2/probes/?country_code=PL&page=1&page_size=500")
    };
    serde_json::to_vec(&json!({
        "count": count,
        "next": next,
        "previous": previous,
        "results": rows,
    }))
    .unwrap()
}

/// Builds the two-page 500 + N snapshot; `excluded` simulates probes that
/// disappeared from the API.
fn snapshot(total: usize, excluded: &[i64]) -> (Vec<u8>, Vec<u8>) {
    let rows: Vec<Value> = (1..=total as i64)
        .filter(|id| !excluded.contains(id))
        .map(probe_row)
        .collect();
    let count = rows.len();
    let first: Vec<Value> = rows.iter().take(PAGE_SIZE).cloned().collect();
    let second: Vec<Value> = rows.iter().skip(PAGE_SIZE).cloned().collect();
    (page_body(count, &first, 1), page_body(count, &second, 2))
}

async fn configure_source(pool: &PgPool, base_url: &str) {
    let updated = sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = 20
         WHERE key = 'RIPE_ATLAS'",
    )
    .bind(base_url)
    .execute(pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(updated, 1, "the RIPE_ATLAS source row must exist");
}

async fn run_atlas(pool: &PgPool) -> anyhow::Result<Option<worker_runtime::RunStats>> {
    let store = ManualImportStore::in_memory();
    run_once(pool, &store, WorkerSource::Atlas).await
}

async fn counts(pool: &PgPool) -> (i64, i64) {
    sqlx::query_as("SELECT count(*), count(*) FILTER (WHERE active) FROM infra_atlas_probe")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[derive(sqlx::FromRow)]
struct ProbeTimes {
    first_connected: Option<DateTime<Utc>>,
    last_connected: Option<DateTime<Utc>>,
    total_uptime: Option<i64>,
    fetched_at: Option<DateTime<Utc>>,
    last_seen_at: Option<DateTime<Utc>>,
}

async fn state(pool: &PgPool) -> (i64, i64, Option<DateTime<Utc>>, Option<DateTime<Utc>>) {
    sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE active), max(fetched_at), max(last_seen_at)
         FROM infra_atlas_probe",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn atlas_source_and_worker_are_seeded_enabled_and_approved(pool: PgPool) {
    let source: (
        bool,
        String,
        String,
        i32,
        i32,
        i32,
        String,
        String,
        String,
        String,
    ) = sqlx::query_as(
        "SELECT enabled, license_status, auth_mode, refresh_interval_secs,
                    daily_budget, stale_after_secs, category, license, attribution,
                    data_freshness
             FROM source_catalog WHERE key = 'RIPE_ATLAS'",
    )
    .fetch_one(&pool)
    .await
    .expect("RIPE_ATLAS source row");
    assert!(source.0, "RIPE_ATLAS is enabled");
    assert_eq!(source.1, "approved");
    assert_eq!(source.2, "FREE_NO_KEY");
    assert_eq!(
        source.3, 3_600,
        "the shared fetch-budget min interval allows an hourly retry"
    );
    assert_eq!(source.4, 4, "daily fetch budget");
    assert_eq!(source.5, 259_200, "3-day stale window");
    assert_eq!(source.6, "GEOSPATIAL");
    assert_eq!(source.7, atlas::LICENSE);
    assert_eq!(source.8, atlas::ATTRIBUTION);
    assert_eq!(source.9, "DAILY");

    let worker: (bool, String, String, String, bool, bool, Option<i32>) = sqlx::query_as(
        "SELECT enabled, fetch_mode, schedule, endpoint, needs_network, needs_secrets,
                retention_days
         FROM worker_catalog WHERE worker = 'c13-atlas'",
    )
    .fetch_one(&pool)
    .await
    .expect("c13-atlas worker row");
    assert!(worker.0);
    assert_eq!(worker.1, "HTTP_JSON");
    assert_eq!(worker.2, "86400s");
    assert_eq!(worker.3, atlas::DEFAULT_ENDPOINT);
    assert!(worker.4, "the worker needs network access");
    assert!(!worker.5, "RIPE Atlas needs no secrets");
    assert_eq!(worker.6, Some(3_650));

    let freshness: String = sqlx::query_scalar(
        "SELECT data_freshness FROM source_freshness WHERE source_key = 'RIPE_ATLAS'",
    )
    .fetch_one(&pool)
    .await
    .expect("RIPE_ATLAS freshness row");
    assert_eq!(freshness, "DAILY");

    assert_eq!(WorkerSource::Atlas.worker_name(), "c13-atlas");
    assert_eq!(WorkerSource::Atlas.source_key(), "RIPE_ATLAS");
    assert_eq!(WorkerSource::Atlas.interval().as_secs(), 86_400);
    assert_eq!(WorkerSource::Atlas.retry_interval().as_secs(), 3_600);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn full_two_page_run_upserts_every_probe_with_status_geometry_and_tags(pool: PgPool) {
    let (page1, page2) = snapshot(SNAPSHOT, &[]);
    let mock = MockAtlas::start(MockReply::ok(page1), MockReply::ok(page2)).await;
    configure_source(&pool, &mock.base_url).await;

    let stats = run_atlas(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, SNAPSHOT as i64);
    assert_eq!(stats.changed, SNAPSHOT as i64);
    assert!(!stats.skipped);

    assert_eq!(counts(&pool).await, (SNAPSHOT as i64, SNAPSHOT as i64));
    let distinct: i64 =
        sqlx::query_scalar("SELECT count(DISTINCT probe_id) FROM infra_atlas_probe")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(distinct, SNAPSHOT as i64);

    let statuses: Vec<(i16, String, i64)> = sqlx::query_as(
        "SELECT status_id, status_name, count(*)
         FROM infra_atlas_probe
         GROUP BY status_id, status_name
         ORDER BY status_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        statuses,
        vec![
            (0, "Never Connected".to_string(), 22),
            (1, "Connected".to_string(), 285),
            (2, "Disconnected".to_string(), 45),
            (3, "Abandoned".to_string(), 398),
            (4, "Written Off".to_string(), 80),
        ]
    );

    let (null_geometry, points, obfuscated): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE geom IS NULL),
                count(*) FILTER (
                    WHERE geom IS NOT NULL
                      AND GeometryType(geom) = 'POINT'
                      AND ST_SRID(geom) = 4326
                ),
                count(*) FILTER (WHERE precision = 'obfuscated' AND active)
         FROM infra_atlas_probe",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(null_geometry, 83, "ids divisible by 10 keep a NULL point");
    assert_eq!(points, SNAPSHOT as i64 - 83);
    assert_eq!(obfuscated, SNAPSHOT as i64);

    let core: (
        i16,
        String,
        String,
        i64,
        Option<i64>,
        bool,
        bool,
        String,
        String,
    ) = sqlx::query_as(
        "SELECT status_id, status_name, country_code, asn_v4, asn_v6,
                    is_anchor, is_public, prefix_v4, prefix_v6
             FROM infra_atlas_probe WHERE probe_id = 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(core.0, 1);
    assert_eq!(core.1, "Connected");
    assert_eq!(core.2, "PL");
    assert_eq!(core.3, 1_001);
    assert_eq!(core.4, Some(200_001));
    assert!(!core.5);
    assert!(core.6);
    assert_eq!(core.7, "192.0.1.0/24");
    assert_eq!(core.8, "2001:db8:1::/48");

    let described: i64 =
        sqlx::query_scalar("SELECT count(*) FROM infra_atlas_probe WHERE description IS NOT NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        described, 0,
        "owner-supplied description free text is never stored"
    );

    let tags: Value =
        sqlx::query_scalar("SELECT tags_json FROM infra_atlas_probe WHERE probe_id = 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        tags,
        json!([
            {"name": "Fibre", "slug": "fibre"},
            {"name": "id-1", "slug": "id-1"},
        ])
    );
    assert!(
        !tags.to_string().contains("extra"),
        "unknown tag members are not stored"
    );

    let times: ProbeTimes = sqlx::query_as(
        "SELECT first_connected, last_connected, total_uptime, fetched_at, last_seen_at
         FROM infra_atlas_probe WHERE probe_id = 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        times.first_connected,
        DateTime::from_timestamp(1_309_182_357, 0),
        "epoch seconds are converted to timestamptz"
    );
    assert_eq!(
        times.last_connected,
        DateTime::from_timestamp(1_796_556_444, 0)
    );
    assert_eq!(times.total_uptime, Some(100_001));
    assert!(times.fetched_at.is_some());
    assert_eq!(
        times.fetched_at, times.last_seen_at,
        "fetched_at and last_seen_at share the run clock"
    );

    let null_point: Option<String> =
        sqlx::query_scalar("SELECT ST_AsText(geom) FROM infra_atlas_probe WHERE probe_id = 10")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(null_point, None, "a NULL geometry stays NULL");
    let fabricated: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM infra_atlas_probe
         WHERE geom IS NOT NULL AND ST_X(geom) = 0 AND ST_Y(geom) = 0",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(fabricated, 0, "no coordinate is ever synthesized");

    let requests = mock.requests().await;
    assert_eq!(requests.len(), 2, "page 1 and page 2 are fetched once");
    let mut pages = Vec::new();
    for request in &requests {
        assert_eq!(
            header_value(request, "User-Agent").as_deref(),
            Some(atlas::USER_AGENT_VALUE)
        );
        assert_eq!(query_param(request, "country_code").as_deref(), Some("PL"));
        assert_eq!(query_param(request, "page_size").as_deref(), Some("500"));
        pages.push(query_param(request, "page").expect("page parameter"));
    }
    pages.sort();
    assert_eq!(pages, vec!["1".to_string(), "2".to_string()]);

    let cache: (String, i32) = sqlx::query_as(
        "SELECT status, length(content_sha256)::int
         FROM fetch_cache WHERE source_key = 'RIPE_ATLAS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache, ("OK".to_string(), 64));

    let (last_success, last_error): (Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT last_success_at, last_error FROM source_freshness
         WHERE source_key = 'RIPE_ATLAS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(last_success.is_some());
    assert!(last_error.is_none());

    let heartbeat: String =
        sqlx::query_scalar("SELECT status FROM worker_heartbeats WHERE worker = 'c13-atlas'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(heartbeat, "OK");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn odd_831_snapshot_paginates_as_500_plus_331(pool: PgPool) {
    let (page1, page2) = snapshot(831, &[]);
    let second: Value = serde_json::from_slice(&page2).unwrap();
    assert_eq!(
        second["results"].as_array().unwrap().len(),
        331,
        "the second page holds the odd remainder"
    );
    let mock = MockAtlas::start(MockReply::ok(page1), MockReply::ok(page2)).await;
    configure_source(&pool, &mock.base_url).await;

    let stats = run_atlas(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 831);
    assert_eq!(stats.changed, 831);
    assert_eq!(counts(&pool).await, (831, 831));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn more_than_two_pages_is_rejected_before_page_two(pool: PgPool) {
    let rows: Vec<Value> = (1..=500).map(probe_row).collect();
    let page1 = page_body(1_001, &rows, 1);
    let page2 = page_body(1_001, &rows, 2);
    let mock = MockAtlas::start(MockReply::ok(page1), MockReply::ok(page2)).await;
    configure_source(&pool, &mock.base_url).await;

    let error = run_atlas(&pool)
        .await
        .expect_err("a third page is unsupported");
    let message = format!("{error:#}");
    assert!(
        message.contains("capacity") && message.contains("1000"),
        "unexpected error: {message}"
    );
    assert_eq!(counts(&pool).await, (0, 0));
    assert_eq!(
        mock.requests().await.len(),
        1,
        "the guard fires before requesting page 2"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn page_count_change_between_pages_aborts_without_writes(pool: PgPool) {
    let rows1: Vec<Value> = (1..=500).map(probe_row).collect();
    let rows2: Vec<Value> = (501..=830).map(probe_row).collect();
    let page1 = page_body(831, &rows1, 1);
    let page2 = page_body(830, &rows2, 2);
    let mock = MockAtlas::start(MockReply::ok(page1), MockReply::ok(page2)).await;
    configure_source(&pool, &mock.base_url).await;

    let error = run_atlas(&pool)
        .await
        .expect_err("831 -> 830 is a changing snapshot");
    assert!(
        format!("{error:#}").contains("count changed"),
        "unexpected error: {error:#}"
    );
    assert_eq!(counts(&pool).await, (0, 0));
    assert_eq!(mock.requests().await.len(), 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn declared_count_not_matched_by_results_aborts_without_writes(pool: PgPool) {
    let rows1: Vec<Value> = (1..=500).map(probe_row).collect();
    let rows2: Vec<Value> = (501..=831).map(probe_row).collect();
    let page1 = page_body(832, &rows1, 1);
    let page2 = page_body(832, &rows2, 2);
    let mock = MockAtlas::start(MockReply::ok(page1), MockReply::ok(page2)).await;
    configure_source(&pool, &mock.base_url).await;

    let error = run_atlas(&pool)
        .await
        .expect_err("831 rows cannot satisfy count 832");
    assert!(
        format!("{error:#}").contains("incomplete"),
        "unexpected error: {error:#}"
    );
    assert_eq!(counts(&pool).await, (0, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn duplicate_ids_across_pages_abort_without_writes(pool: PgPool) {
    let (page1, page2) = snapshot(SNAPSHOT, &[]);
    let mut second: Value = serde_json::from_slice(&page2).unwrap();
    let results = second["results"].as_array_mut().unwrap();
    let last = results.len() - 1;
    results[last] = probe_row(1);
    let page2 = serde_json::to_vec(&second).unwrap();

    let mock = MockAtlas::start(MockReply::ok(page1), MockReply::ok(page2)).await;
    configure_source(&pool, &mock.base_url).await;

    let error = run_atlas(&pool)
        .await
        .expect_err("duplicate ids across pages are drift");
    let message = format!("{error:#}");
    assert!(
        message.contains("duplicate") && message.contains('1'),
        "unexpected error: {message}"
    );
    assert_eq!(counts(&pool).await, (0, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disappearing_probe_is_marked_inactive_and_reactivated_without_deletion(pool: PgPool) {
    let (page1, page2) = snapshot(SNAPSHOT, &[]);
    let mock = MockAtlas::start(MockReply::ok(page1), MockReply::ok(page2)).await;
    configure_source(&pool, &mock.base_url).await;
    run_atlas(&pool).await.unwrap().unwrap();

    let before: (bool, Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT active, last_seen_at, ST_AsText(geom)
         FROM infra_atlas_probe WHERE probe_id = 42",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(before.0);

    let (page1, page2) = snapshot(SNAPSHOT, &[42]);
    mock.set_page1(MockReply::ok(page1)).await;
    mock.set_page2(MockReply::ok(page2)).await;
    let stats = run_atlas(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, (SNAPSHOT - 1) as i64);

    let after: (bool, Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT active, last_seen_at, ST_AsText(geom)
         FROM infra_atlas_probe WHERE probe_id = 42",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!after.0, "an absent probe is inactive, not deleted");
    assert_eq!(after.1, before.1, "last_seen_at keeps the last sighting");
    assert_eq!(
        after.2, before.2,
        "the previous approximate point is retained"
    );
    assert_eq!(
        counts(&pool).await,
        (SNAPSHOT as i64, (SNAPSHOT - 1) as i64)
    );

    let (page1, page2) = snapshot(SNAPSHOT, &[]);
    mock.set_page1(MockReply::ok(page1)).await;
    mock.set_page2(MockReply::ok(page2)).await;
    run_atlas(&pool).await.unwrap().unwrap();
    let reactivated: (bool, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT active, last_seen_at FROM infra_atlas_probe WHERE probe_id = 42")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(reactivated.0, "a returning probe is active again");
    assert!(reactivated.1 >= before.1);
    assert_eq!(counts(&pool).await, (SNAPSHOT as i64, SNAPSHOT as i64));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn rerunning_the_same_snapshot_is_idempotent(pool: PgPool) {
    let (page1, page2) = snapshot(SNAPSHOT, &[]);
    let mock = MockAtlas::start(MockReply::ok(page1), MockReply::ok(page2)).await;
    configure_source(&pool, &mock.base_url).await;

    let first = run_atlas(&pool).await.unwrap().unwrap();
    let first_state = state(&pool).await;
    assert_eq!(first.seen, SNAPSHOT as i64);

    let second = run_atlas(&pool).await.unwrap().unwrap();
    assert_eq!(second.seen, SNAPSHOT as i64);
    assert_eq!(second.changed, SNAPSHOT as i64);

    assert_eq!(counts(&pool).await, (SNAPSHOT as i64, SNAPSHOT as i64));
    let distinct: i64 =
        sqlx::query_scalar("SELECT count(DISTINCT probe_id) FROM infra_atlas_probe")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(distinct, SNAPSHOT as i64, "no duplicate rows");
    assert!(state(&pool).await.2 >= first_state.2);

    let cache_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fetch_cache WHERE source_key = 'RIPE_ATLAS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        cache_rows, 2,
        "one cache row per page is upserted, not duplicated"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn rate_limit_on_page_two_retries_three_times_without_partial_writes(pool: PgPool) {
    let (page1, page2) = snapshot(SNAPSHOT, &[]);
    let mock = MockAtlas::start(MockReply::ok(page1), MockReply::ok(page2)).await;
    configure_source(&pool, &mock.base_url).await;
    run_atlas(&pool).await.unwrap().unwrap();
    let before = state(&pool).await;
    let request_start = mock.requests().await.len();
    assert_eq!(request_start, 2);

    mock.set_page2(MockReply {
        body: include_bytes!("fixtures/c13/atlas/probes-429.json").to_vec(),
        ..MockReply::status("429 Too Many Requests")
    })
    .await;
    let error = run_atlas(&pool)
        .await
        .expect_err("429 exhausts the retries");
    let message = format!("{error:#}");
    assert!(message.contains("429"), "unexpected error: {message}");
    assert!(
        message.contains("attempts"),
        "the retry budget is reported: {message}"
    );

    assert_eq!(
        state(&pool).await,
        before,
        "no partial write reaches the table"
    );
    let requests = mock.requests().await;
    let retried = &requests[request_start..];
    assert_eq!(retried.len(), 5, "page 1 once, page 2 with three retries");
    assert_eq!(
        retried
            .iter()
            .filter(|request| query_param(request, "page").as_deref() == Some("1"))
            .count(),
        1
    );
    assert_eq!(
        retried
            .iter()
            .filter(|request| query_param(request, "page").as_deref() == Some("2"))
            .count(),
        4
    );

    let (heartbeat, run_status, last_error): (String, String, Option<String>) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'c13-atlas'),
                (SELECT status FROM worker_runs
                 WHERE worker = 'c13-atlas' ORDER BY id DESC LIMIT 1),
                (SELECT last_error FROM source_freshness WHERE source_key = 'RIPE_ATLAS')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "FAILED");
    assert_eq!(run_status, "FAILED");
    assert!(
        last_error
            .as_deref()
            .is_some_and(|error| error.contains("429"))
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn long_retry_after_defers_to_the_hourly_worker_retry(pool: PgPool) {
    let (page1, page2) = snapshot(SNAPSHOT, &[]);
    let mock = MockAtlas::start(MockReply::ok(page1), MockReply::ok(page2)).await;
    configure_source(&pool, &mock.base_url).await;
    run_atlas(&pool).await.unwrap().unwrap();
    let before = state(&pool).await;
    let request_start = mock.requests().await.len();

    mock.set_page2(MockReply::status_with_retry_after(
        "429 Too Many Requests",
        "120",
    ))
    .await;
    let error = run_atlas(&pool)
        .await
        .expect_err("a long Retry-After is not slept in-process");
    let message = format!("{error:#}");
    assert!(
        message.contains("Retry-After") && message.contains("hourly"),
        "unexpected error: {message}"
    );
    assert_eq!(
        state(&pool).await,
        before,
        "no partial write reaches the table"
    );
    let requests = mock.requests().await;
    assert_eq!(
        requests[request_start..]
            .iter()
            .filter(|request| query_param(request, "page").as_deref() == Some("2"))
            .count(),
        1,
        "a long Retry-After makes one page-2 attempt, then defers to the hourly retry"
    );

    // `source_freshness`/heartbeats are authoritative on failure; the last
    // successful snapshot stays marked OK in `fetch_cache`.
    let (last_error, page1_status, page2_status): (Option<String>, String, String) =
        sqlx::query_as(
            "SELECT (SELECT last_error FROM source_freshness WHERE source_key = 'RIPE_ATLAS'),
                    (SELECT status FROM fetch_cache WHERE source_key = 'RIPE_ATLAS'
                     AND request_key = 'atlas:page:1'),
                    (SELECT status FROM fetch_cache WHERE source_key = 'RIPE_ATLAS'
                     AND request_key = 'atlas:page:2')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(
        last_error
            .as_deref()
            .is_some_and(|error| error.contains("Retry-After"))
    );
    assert_eq!(page1_status, "OK", "the healthy page keeps its status");
    assert_eq!(
        page2_status, "RATE_LIMITED",
        "the rate-limited page records its status"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn server_error_on_page_two_retries_three_times_without_partial_writes(pool: PgPool) {
    let (page1, page2) = snapshot(SNAPSHOT, &[]);
    let mock = MockAtlas::start(MockReply::ok(page1), MockReply::ok(page2)).await;
    configure_source(&pool, &mock.base_url).await;
    run_atlas(&pool).await.unwrap().unwrap();
    let before = state(&pool).await;
    let request_start = mock.requests().await.len();

    mock.set_page2(MockReply::status("503 Service Unavailable"))
        .await;
    let error = run_atlas(&pool)
        .await
        .expect_err("5xx exhausts the retries");
    assert!(
        format!("{error:#}").contains("503"),
        "unexpected error: {error:#}"
    );
    assert_eq!(
        state(&pool).await,
        before,
        "no partial write reaches the table"
    );

    let requests = mock.requests().await;
    assert_eq!(
        requests[request_start..]
            .iter()
            .filter(|request| query_param(request, "page").as_deref() == Some("2"))
            .count(),
        4,
        "one initial request plus three retries"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn short_snapshot_below_five_hundred_is_rejected_without_writes(pool: PgPool) {
    let (page1, page2) = snapshot(499, &[]);
    let mock = MockAtlas::start(MockReply::ok(page1), MockReply::ok(page2)).await;
    configure_source(&pool, &mock.base_url).await;

    let error = run_atlas(&pool).await.expect_err("499 probes is truncated");
    let message = format!("{error:#}");
    assert!(message.contains("500"), "unexpected error: {message}");
    assert_eq!(counts(&pool).await, (0, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn snapshot_below_half_of_the_current_catalog_is_rejected_without_writes(pool: PgPool) {
    sqlx::query(
        "INSERT INTO infra_atlas_probe (probe_id, fetched_at, last_seen_at, active)
         SELECT series.value, '2026-01-01T00:00:00Z'::timestamptz,
                '2026-01-01T00:00:00Z'::timestamptz, true
         FROM generate_series(1, 1100) AS series(value)",
    )
    .execute(&pool)
    .await
    .unwrap();

    let (page1, page2) = snapshot(500, &[]);
    let mock = MockAtlas::start(MockReply::ok(page1), MockReply::ok(page2)).await;
    configure_source(&pool, &mock.base_url).await;

    let error = run_atlas(&pool)
        .await
        .expect_err("500 is below half of 1100");
    assert!(
        format!("{error:#}").contains("half"),
        "unexpected error: {error:#}"
    );
    let (count, newest): (i64, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT count(*), max(fetched_at) FROM infra_atlas_probe")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 1100);
    assert_eq!(newest, DateTime::from_timestamp(1_767_225_600, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn schema_drift_fixture_aborts_before_any_write(pool: PgPool) {
    let mock = MockAtlas::start(
        MockReply::ok(include_bytes!("fixtures/c13/atlas/probes-schema-drift.json").to_vec()),
        MockReply::ok(Vec::new()),
    )
    .await;
    configure_source(&pool, &mock.base_url).await;

    let error = run_atlas(&pool)
        .await
        .expect_err("a row without id is schema drift");
    assert!(format!("{error:#}").contains("id"));
    assert_eq!(counts(&pool).await, (0, 0));
    assert_eq!(
        mock.requests().await.len(),
        1,
        "schema drift is fatal, not retried"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn never_writes_uke_c11_c8_or_c12_tables(pool: PgPool) {
    sqlx::raw_sql(
        "CREATE FUNCTION reject_atlas_write() RETURNS trigger
         LANGUAGE plpgsql AS $$
         BEGIN
             RAISE EXCEPTION 'Atlas worker wrote to %', TG_TABLE_NAME;
         END
         $$;
         CREATE TRIGGER reject_stations_write BEFORE INSERT OR UPDATE OR DELETE
             ON stations FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_network_sites_write BEFORE INSERT OR UPDATE OR DELETE
             ON network_sites FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_broadcast_networks_write BEFORE INSERT OR UPDATE OR DELETE
             ON broadcast_networks FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_broadcast_sites_write BEFORE INSERT OR UPDATE OR DELETE
             ON broadcast_sites FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_broadcast_transmitters_write BEFORE INSERT OR UPDATE OR DELETE
             ON broadcast_transmitters FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_broadcast_multiplexes_write BEFORE INSERT OR UPDATE OR DELETE
             ON broadcast_multiplexes FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_broadcast_transmitter_history_write BEFORE INSERT OR UPDATE OR DELETE
             ON broadcast_transmitter_history FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_amateur_nodes_write BEFORE INSERT OR UPDATE OR DELETE
             ON amateur_nodes FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_amateur_talkgroups_write BEFORE INSERT OR UPDATE OR DELETE
             ON amateur_talkgroups FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_amateur_reflectors_write BEFORE INSERT OR UPDATE OR DELETE
             ON amateur_reflectors FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_amateur_networks_write BEFORE INSERT OR UPDATE OR DELETE
             ON amateur_networks FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_amateur_optouts_write BEFORE INSERT OR UPDATE OR DELETE
             ON amateur_optouts FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_external_sites_write BEFORE INSERT OR UPDATE OR DELETE
             ON external_sites FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_external_site_channels_write BEFORE INSERT OR UPDATE OR DELETE
             ON external_site_channels FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_external_airports_write BEFORE INSERT OR UPDATE OR DELETE
             ON external_airports FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_external_airport_frequencies_write BEFORE INSERT OR UPDATE OR DELETE
             ON external_airport_frequencies FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_external_airspaces_write BEFORE INSERT OR UPDATE OR DELETE
             ON external_airspaces FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_external_equipment_write BEFORE INSERT OR UPDATE OR DELETE
             ON external_equipment FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_external_equipment_stations_write BEFORE INSERT OR UPDATE OR DELETE
             ON external_equipment_stations FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_external_navaids_write BEFORE INSERT OR UPDATE OR DELETE
             ON external_navaids FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_external_operators_write BEFORE INSERT OR UPDATE OR DELETE
             ON external_operators FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_external_runways_write BEFORE INSERT OR UPDATE OR DELETE
             ON external_runways FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();
         CREATE TRIGGER reject_external_maritime_write BEFORE INSERT OR UPDATE OR DELETE
             ON external_maritime_features FOR EACH ROW EXECUTE FUNCTION reject_atlas_write();",
    )
    .execute(&pool)
    .await
    .unwrap();

    let tables = [
        ("stations", "SELECT count(*) FROM stations"),
        ("network_sites", "SELECT count(*) FROM network_sites"),
        (
            "broadcast_networks",
            "SELECT count(*) FROM broadcast_networks",
        ),
        ("broadcast_sites", "SELECT count(*) FROM broadcast_sites"),
        (
            "broadcast_transmitters",
            "SELECT count(*) FROM broadcast_transmitters",
        ),
        (
            "broadcast_multiplexes",
            "SELECT count(*) FROM broadcast_multiplexes",
        ),
        (
            "broadcast_transmitter_history",
            "SELECT count(*) FROM broadcast_transmitter_history",
        ),
        ("amateur_nodes", "SELECT count(*) FROM amateur_nodes"),
        (
            "amateur_talkgroups",
            "SELECT count(*) FROM amateur_talkgroups",
        ),
        (
            "amateur_reflectors",
            "SELECT count(*) FROM amateur_reflectors",
        ),
        ("amateur_networks", "SELECT count(*) FROM amateur_networks"),
        ("amateur_optouts", "SELECT count(*) FROM amateur_optouts"),
        ("external_sites", "SELECT count(*) FROM external_sites"),
        (
            "external_site_channels",
            "SELECT count(*) FROM external_site_channels",
        ),
        (
            "external_airports",
            "SELECT count(*) FROM external_airports",
        ),
        (
            "external_airport_frequencies",
            "SELECT count(*) FROM external_airport_frequencies",
        ),
        (
            "external_airspaces",
            "SELECT count(*) FROM external_airspaces",
        ),
        (
            "external_equipment",
            "SELECT count(*) FROM external_equipment",
        ),
        (
            "external_equipment_stations",
            "SELECT count(*) FROM external_equipment_stations",
        ),
        ("external_navaids", "SELECT count(*) FROM external_navaids"),
        (
            "external_operators",
            "SELECT count(*) FROM external_operators",
        ),
        ("external_runways", "SELECT count(*) FROM external_runways"),
        (
            "external_maritime_features",
            "SELECT count(*) FROM external_maritime_features",
        ),
    ];
    let mut before = Vec::with_capacity(tables.len());
    for (_, sql) in tables {
        before.push(
            sqlx::query_scalar::<_, i64>(sql)
                .fetch_one(&pool)
                .await
                .unwrap(),
        );
    }

    let (page1, page2) = snapshot(SNAPSHOT, &[]);
    let mock = MockAtlas::start(MockReply::ok(page1), MockReply::ok(page2)).await;
    configure_source(&pool, &mock.base_url).await;
    run_atlas(&pool)
        .await
        .expect("the Atlas worker must not touch UKE, C11, C8a, or C12a tables")
        .expect("a run returns stats");

    for ((table, sql), expected) in tables.into_iter().zip(before) {
        let actual: i64 = sqlx::query_scalar(sql).fetch_one(&pool).await.unwrap();
        assert_eq!(actual, expected, "{table} remains untouched");
    }
    assert_eq!(counts(&pool).await, (SNAPSHOT as i64, SNAPSHOT as i64));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn production_interval_runs_two_pages_with_one_reservation(pool: PgPool) {
    let (page1, page2) = snapshot(SNAPSHOT, &[]);
    let mock = MockAtlas::start(MockReply::ok(page1), MockReply::ok(page2)).await;
    configure_source(&pool, &mock.base_url).await;
    sqlx::query(
        "UPDATE source_catalog
         SET refresh_interval_secs = 3600, daily_budget = 1
         WHERE key = 'RIPE_ATLAS'",
    )
    .execute(&pool)
    .await
    .unwrap();

    let stats = run_atlas(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, SNAPSHOT as i64);
    assert_eq!(mock.requests().await.len(), 2);
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'RIPE_ATLAS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one run-level reservation");

    let skipped = run_atlas(&pool).await.unwrap().unwrap();
    assert!(skipped.skipped, "production interval blocks the next run");
    assert_eq!(
        mock.requests().await.len(),
        2,
        "no HTTP inside the interval"
    );

    sqlx::query(
        "UPDATE fetch_budget
         SET last_request_at = now() - interval '2 hours',
             next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'RIPE_ATLAS'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let skipped = run_atlas(&pool).await.unwrap().unwrap();
    assert!(skipped.skipped, "daily budget 1 blocks the second run");
    assert_eq!(mock.requests().await.len(), 2);
}
