//! Cache-hardening tests for Wave 6 Task 14 (remaining multi-request and
//! single-request sources). Integration tests are ignored and require the
//! local PostGIS database.

use std::sync::{Arc, Mutex};

use blob_store::ManualImportStore;
use chrono::Utc;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use worker_runtime::{WorkerSource, run_once};

const DAB_ZIP: &[u8] = include_bytes!("fixtures/phase_c11/dab.zip");
const DAB_TITLE: &str =
    "Wykazy pozwoleń radiowych dla stacji radiofonicznych pracujących w służbie radiodyfuzyjnej";

#[derive(Clone)]
struct MockReply {
    status: &'static str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl MockReply {
    fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: "200 OK",
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: body.into(),
        }
    }

    fn status(status: &'static str) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    fn not_modified() -> Self {
        Self {
            status: "304 Not Modified",
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    fn with_etag(mut self, etag: &str) -> Self {
        self.headers.push(("ETag".into(), etag.into()));
        self
    }
}

struct MockHttp {
    base_url: String,
    requests: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for MockHttp {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl MockHttp {
    async fn start(handler: impl Fn(&str) -> MockReply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = requests.clone();
        let handler = Arc::new(handler);
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let captured = captured.clone();
                let handler = handler.clone();
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 32 * 1024];
                    let read = stream.read(&mut buffer).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                    captured.lock().unwrap().push(request.clone());
                    let reply = handler(&request);
                    let mut head = format!(
                        "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                        reply.status,
                        reply.body.len()
                    );
                    for (name, value) in &reply.headers {
                        head.push_str(&format!("{name}: {value}\r\n"));
                    }
                    head.push_str("\r\n");
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(&reply.body).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self {
            base_url: format!("http://{address}"),
            requests,
            task,
        }
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

fn request_target(request: &str) -> String {
    request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or_default()
        .to_string()
}

fn request_header(request: &str, header: &str) -> Option<String> {
    request.lines().skip(1).find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case(header)
            .then(|| value.trim().to_string())
    })
}

fn query_param(request: &str, key: &str) -> Option<String> {
    let query = request_target(request).split_once('?')?.1.to_string();
    query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name == key).then(|| value.to_string())
    })
}

async fn configure_source(pool: &PgPool, source_key: &str, url: &str, daily_budget: i32) {
    let updated = sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved', bulk_source_url = $1,
             refresh_interval_secs = 0, daily_budget = $3
         WHERE key = $2",
    )
    .bind(url)
    .bind(source_key)
    .bind(daily_budget)
    .execute(pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(updated, 1, "source {source_key} must exist");
}

async fn run_source(
    pool: &PgPool,
    source: WorkerSource,
) -> anyhow::Result<Option<worker_runtime::RunStats>> {
    let store = ManualImportStore::in_memory();
    run_once(pool, &store, source).await
}

fn dab_resources(base_url: &str, id: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "data": [{
            "id": id,
            "type": "resource",
            "attributes": {
                "created": "2026-11-26T09:00:00Z",
                "title": DAB_TITLE,
                "format": "zip",
                "file_url": format!("{base_url}/a.zip"),
                "file_size": DAB_ZIP.len(),
            }
        }]
    }))
    .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn uke_broadcast_listing_validators_304_processing_error_hash_skip_and_resource_cleanup(
    pool: PgPool,
) {
    // Modes: 0 first run (res-1), 1 listing 304, 2 listing invalid JSON,
    // 3 resource id change (res-2 with same ZIP body), 4 unchanged repeat.
    let mode = Arc::new(Mutex::new(0_u8));
    let base = Arc::new(Mutex::new(String::new()));
    let mock = MockHttp::start({
        let mode = mode.clone();
        let base = base.clone();
        move |request| {
            let target = request_target(request);
            let current = *mode.lock().unwrap();
            let base = base.lock().unwrap().clone();
            if target.starts_with("/resources") {
                if current == 1 {
                    return MockReply::not_modified();
                }
                if current == 2 {
                    return MockReply::ok(b"{not json").with_etag("\"list-bad\"");
                }
                let id = if current <= 1 { "res-1" } else { "res-2" };
                let etag = if current == 3 {
                    "\"list-e2\""
                } else {
                    "\"list-e1\""
                };
                return MockReply::ok(dab_resources(&base, id)).with_etag(etag);
            }
            if target.ends_with("/a.zip") {
                return MockReply::ok(DAB_ZIP.to_vec()).with_etag("\"zip-e1\"");
            }
            MockReply::ok(Vec::new())
        }
    })
    .await;
    *base.lock().unwrap() = mock.base_url.trim_end_matches('/').to_string();
    configure_source(
        &pool,
        "UKE_DAB",
        &format!("{}/resources", mock.base_url),
        20,
    )
    .await;

    let first = run_source(&pool, WorkerSource::UkeDab)
        .await
        .unwrap()
        .unwrap();
    assert!(first.changed > 0);
    let cache: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT request_key, status, etag FROM fetch_cache
         WHERE source_key = 'UKE_DAB' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        cache,
        vec![
            (
                "uke_broadcast:UKE_DAB:resource:res-1".to_string(),
                "OK".to_string(),
                Some("\"zip-e1\"".to_string())
            ),
            (
                "uke_broadcast:UKE_DAB:resources".to_string(),
                "OK".to_string(),
                Some("\"list-e1\"".to_string())
            ),
        ]
    );
    let hashes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE source_key = 'UKE_DAB' AND length(content_sha256) = 64",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(hashes, 2, "listing and ZIP store content hashes");
    let transmitters: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM broadcast_transmitters WHERE source_key = 'UKE_DAB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(transmitters > 0);

    // 304 listing skips the ZIP and keeps data.
    *mode.lock().unwrap() = 1;
    let before = mock.requests().len();
    let skipped = run_source(&pool, WorkerSource::UkeDab)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(skipped.changed, 0);
    let requests = mock.requests();
    assert_eq!(
        requests.len() - before,
        1,
        "304 listing does not fetch the ZIP"
    );
    let listing_status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache
         WHERE source_key = 'UKE_DAB' AND request_key = 'uke_broadcast:UKE_DAB:resources'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(listing_status, "NOT_MODIFIED");
    let listing_hash: Option<String> = sqlx::query_scalar(
        "SELECT content_sha256 FROM fetch_cache
         WHERE source_key = 'UKE_DAB' AND request_key = 'uke_broadcast:UKE_DAB:resources'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(listing_hash.is_some(), "304 preserves the listing hash");

    // Listing processing error is recorded as ERROR with next_allowed_at.
    *mode.lock().unwrap() = 2;
    let error = run_source(&pool, WorkerSource::UkeDab)
        .await
        .expect_err("invalid listing JSON fails the run");
    assert!(
        error.to_string().contains("JSON") || error.to_string().contains("valid"),
        "unexpected error: {error}"
    );
    let (status, next): (String, Option<chrono::DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'UKE_DAB' AND request_key = 'uke_broadcast:UKE_DAB:resources'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "ERROR");
    assert!(next.is_some());
    sqlx::query(
        "UPDATE fetch_budget
         SET next_allowed_at = now() - interval '1 second',
             last_request_at = now() - interval '1 hour'
         WHERE source_key = 'UKE_DAB'",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE fetch_cache
         SET next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'UKE_DAB'
           AND request_key = 'uke_broadcast:UKE_DAB:resources'",
    )
    .execute(&pool)
    .await
    .unwrap();

    // New resource id replaces the old ZIP key.
    *mode.lock().unwrap() = 3;
    run_source(&pool, WorkerSource::UkeDab)
        .await
        .unwrap()
        .unwrap();
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT request_key FROM fetch_cache WHERE source_key = 'UKE_DAB' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        keys,
        vec![
            "uke_broadcast:UKE_DAB:resource:res-2".to_string(),
            "uke_broadcast:UKE_DAB:resources".to_string(),
        ],
        "old resource-id key is cleaned up"
    );
    let listing_etag: Option<String> = sqlx::query_scalar(
        "SELECT etag FROM fetch_cache
         WHERE source_key = 'UKE_DAB' AND request_key = 'uke_broadcast:UKE_DAB:resources'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(listing_etag.as_deref(), Some("\"list-e2\""));

    // Identical ZIP bytes for the same resource id skip parse/upsert.
    *mode.lock().unwrap() = 4;
    let history_before: i64 =
        sqlx::query_scalar("SELECT count(*) FROM broadcast_transmitter_history")
            .fetch_one(&pool)
            .await
            .unwrap();
    let unchanged = run_source(&pool, WorkerSource::UkeDab)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(unchanged.changed, 0);
    let history_after: i64 =
        sqlx::query_scalar("SELECT count(*) FROM broadcast_transmitter_history")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(history_after, history_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn transport_and_processing_errors_record_redacted_keys_with_backoff(pool: PgPool) {
    // Transport failure with a tokened URL: no URL/token in cache key or logs.
    configure_source(
        &pool,
        "RADIOID",
        "http://127.0.0.1:1/user.csv?token=super-secret-token",
        20,
    )
    .await;
    let error = run_source(&pool, WorkerSource::RadioId)
        .await
        .expect_err("closed port is a transport error");
    assert!(!error.to_string().contains("super-secret-token"));
    let (key, status, next): (String, String, Option<chrono::DateTime<Utc>>) = sqlx::query_as(
        "SELECT request_key, status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'RADIOID'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(key, "radioid:user.csv");
    assert_eq!(status, "ERROR");
    assert!(next.is_some());
    let last_error: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM source_freshness WHERE source_key = 'RADIOID'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let last_error = last_error.unwrap_or_default();
    assert!(!last_error.contains("127.0.0.1"), "{last_error}");
    assert!(!last_error.contains("super-secret-token"), "{last_error}");

    // Bad 200 bodies on every single-request UKE/RadioID adapter.
    let mock = MockHttp::start(|_| MockReply::ok(b"not a valid payload".to_vec())).await;
    let cases = [
        (
            WorkerSource::UkeHotspots,
            "UKE_HOTSPOTS",
            "uke_hotspots:resource",
            "/hotspots",
        ),
        (
            WorkerSource::UkeTelecomOperators,
            "UKE_TELECOM_OPERATORS",
            "uke_telecom_operators:resource",
            "/operators",
        ),
        (
            WorkerSource::UkeSiibBroadband,
            "UKE_SIIB_BROADBAND",
            "uke_siib_broadband:resource",
            "/broadband.zip",
        ),
        (
            WorkerSource::UkeUnlicensedEquipment,
            "UKE_UNLICENSED_EQUIPMENT",
            "uke_unlicensed_equipment:resource",
            "/equipment.zip",
        ),
    ];
    for (source, source_key, expected_key, path) in cases {
        configure_source(&pool, source_key, &format!("{}{path}", mock.base_url), 20).await;
        let error = run_source(&pool, source)
            .await
            .expect_err("bad body is a processing error");
        assert!(!format!("{error:#}").contains("http://"), "{error:#}");
        let (key, status, next): (String, String, Option<chrono::DateTime<Utc>>) = sqlx::query_as(
            "SELECT request_key, status, next_allowed_at FROM fetch_cache
                 WHERE source_key = $1",
        )
        .bind(source_key)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(key, expected_key, "{source_key}");
        assert_eq!(status, "ERROR", "{source_key}");
        assert!(next.is_some(), "{source_key} records next_allowed_at");
    }
}

const CSV_HEADER: &str = "OBJECT_NAME,OBJECT_ID,EPOCH,MEAN_MOTION,ECCENTRICITY,INCLINATION,RA_OF_ASC_NODE,ARG_OF_PERICENTER,MEAN_ANOMALY,EPHEMERIS_TYPE,CLASSIFICATION_TYPE,NORAD_CAT_ID,ELEMENT_SET_NO,REV_AT_EPOCH,BSTAR,MEAN_MOTION_DOT,MEAN_MOTION_DDOT\n";
const CSV_ISS: &str = "ISS (ZARYA),1998-067A,2026-12-03T14:29:06.088416,15.49700788,.0007407,51.6308,181.7467,91.4631,268.7206,0,U,25544,999,59801,.00012531,.00006631,0\n";

fn celestrak_csv() -> Vec<u8> {
    format!("{CSV_HEADER}{CSV_ISS}").into_bytes()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn celestrak_conditional_validators_per_group_keys_and_per_group_budget(pool: PgPool) {
    let mock = MockHttp::start(|request| {
        let group = query_param(request, "GROUP").unwrap_or_default();
        let etag = format!("\"celestrak-{group}\"");
        if request_header(request, "If-None-Match").as_deref() == Some(etag.as_str()) {
            return MockReply::not_modified();
        }
        MockReply::ok(celestrak_csv()).with_etag(&etag)
    })
    .await;
    configure_source(
        &pool,
        "CELESTRAK",
        &format!(
            "{}/NORAD/elements/gp.php?GROUP=active&FORMAT=csv",
            mock.base_url
        ),
        20,
    )
    .await;

    run_source(&pool, WorkerSource::Celestrak)
        .await
        .unwrap()
        .unwrap();
    let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT request_key, status, etag FROM fetch_cache
         WHERE source_key = 'CELESTRAK' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 4);
    for group in ["active", "amateur", "weather", "stations"] {
        let key = format!("celestrak:{group}");
        let (_, status, etag) = rows
            .iter()
            .find(|(candidate, _, _)| candidate == &key)
            .unwrap_or_else(|| panic!("missing {key}"));
        assert_eq!(status, "OK");
        assert_eq!(
            etag.as_deref(),
            Some(format!("\"celestrak-{group}\"").as_str())
        );
    }
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'CELESTRAK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one run-level reservation covers all groups");

    let before = mock.requests().len();
    let second = run_source(&pool, WorkerSource::Celestrak)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.seen, 0);
    let requests = mock.requests();
    assert_eq!(requests.len() - before, 4);
    for request in &requests[before..] {
        assert!(request_header(request, "If-None-Match").is_some());
    }
    let not_modified: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE source_key = 'CELESTRAK' AND status = 'NOT_MODIFIED'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(not_modified, 4);
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'CELESTRAK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 2, "each run reserves one unit");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn celestrak_run_budget_exhaustion_skips_without_http_or_writes(pool: PgPool) {
    let mock = MockHttp::start(|_| MockReply::ok(celestrak_csv())).await;
    configure_source(
        &pool,
        "CELESTRAK",
        &format!(
            "{}/NORAD/elements/gp.php?GROUP=active&FORMAT=csv",
            mock.base_url
        ),
        0,
    )
    .await;
    let stats = run_source(&pool, WorkerSource::Celestrak)
        .await
        .unwrap()
        .unwrap();
    assert!(stats.skipped, "daily budget 0 skips the run");
    assert!(
        mock.requests().is_empty(),
        "no HTTP when the run budget is closed"
    );
    let satellites: i64 = sqlx::query_scalar("SELECT count(*) FROM satellites")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(satellites, 0);
    let cache_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fetch_cache WHERE source_key = 'CELESTRAK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache_rows, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn celestrak_production_interval_runs_four_groups_with_one_reservation_and_daily_limit(
    pool: PgPool,
) {
    let mock = MockHttp::start(|_| MockReply::ok(celestrak_csv())).await;
    configure_source(
        &pool,
        "CELESTRAK",
        &format!(
            "{}/NORAD/elements/gp.php?GROUP=active&FORMAT=csv",
            mock.base_url
        ),
        1,
    )
    .await;
    sqlx::query(
        "UPDATE source_catalog
         SET refresh_interval_secs = 3600, daily_budget = 1
         WHERE key = 'CELESTRAK'",
    )
    .execute(&pool)
    .await
    .unwrap();

    run_source(&pool, WorkerSource::Celestrak)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(mock.requests().len(), 4, "all four groups are fetched");
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'CELESTRAK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one run-level reservation");

    let skipped = run_source(&pool, WorkerSource::Celestrak)
        .await
        .unwrap()
        .unwrap();
    assert!(skipped.skipped, "production interval blocks the second run");
    assert_eq!(mock.requests().len(), 4, "no HTTP inside the interval");

    // Simulate the interval elapsing; the daily run limit still blocks it.
    sqlx::query(
        "UPDATE fetch_budget
         SET last_request_at = now() - interval '2 hours',
             next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'CELESTRAK'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let skipped = run_source(&pool, WorkerSource::Celestrak)
        .await
        .unwrap()
        .unwrap();
    assert!(
        skipped.skipped,
        "daily budget 1 blocks the second run of the day"
    );
    assert_eq!(
        mock.requests().len(),
        4,
        "no HTTP when daily limit is reached"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satnogs_conditional_304_hash_skip_and_per_request_budget(pool: PgPool) {
    let satellites = serde_json::to_vec(&json!([{
        "sat_id": "XSKZ-5603-1870-9019-3066",
        "norad_cat_id": 25544,
        "name": "ISS (ZARYA)",
        "status": "In Orbit",
    }]))
    .unwrap();
    let transmitters = serde_json::to_vec(&json!([{
        "uuid": "00000000-0000-4000-8000-000000000001",
        "type": "Transmitter",
        "status": "active",
        "norad_cat_id": 25544,
        "description": "FM",
        "mode": "FM",
        "downlink_low": 145800000,
    }]))
    .unwrap();
    let conditional_mode = Arc::new(Mutex::new(true));
    let mock = MockHttp::start({
        let conditional_mode = conditional_mode.clone();
        move |request| {
            let target = request_target(request);
            let (etag, body) = if target.contains("/satellites/") {
                ("\"satnogs-sat\"", satellites.clone())
            } else {
                ("\"satnogs-tx\"", transmitters.clone())
            };
            if *conditional_mode.lock().unwrap()
                && request_header(request, "If-None-Match").as_deref() == Some(etag)
            {
                return MockReply::not_modified();
            }
            MockReply::ok(body).with_etag(etag)
        }
    })
    .await;
    configure_source(
        &pool,
        "SATNOGS",
        &format!("{}/api/satellites/", mock.base_url),
        20,
    )
    .await;

    let first = run_source(&pool, WorkerSource::Satnogs)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.seen, 2);
    let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT request_key, status, etag FROM fetch_cache
         WHERE source_key = 'SATNOGS' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            (
                "satnogs:satellites".to_string(),
                "OK".to_string(),
                Some("\"satnogs-sat\"".to_string())
            ),
            (
                "satnogs:transmitters".to_string(),
                "OK".to_string(),
                Some("\"satnogs-tx\"".to_string())
            ),
        ]
    );
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'SATNOGS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one run-level reservation covers both requests");

    let before = mock.requests().len();
    let second = run_source(&pool, WorkerSource::Satnogs)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.seen, 0);
    let requests = mock.requests();
    assert_eq!(requests.len() - before, 2);
    for request in &requests[before..] {
        assert!(request_header(request, "If-None-Match").is_some());
    }
    let not_modified: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE source_key = 'SATNOGS' AND status = 'NOT_MODIFIED'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(not_modified, 2);

    // 200 with identical bytes also skips parsing/upsert (hash skip).
    *conditional_mode.lock().unwrap() = false;
    let third = run_source(&pool, WorkerSource::Satnogs)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(third.seen, 0);
    let transponders: i64 =
        sqlx::query_scalar("SELECT count(*) FROM satellite_transponders WHERE source = 'SATNOGS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(transponders, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satnogs_run_budget_exhaustion_skips_without_http_or_writes(pool: PgPool) {
    let mock = MockHttp::start(|_| MockReply::ok(b"[]".to_vec())).await;
    configure_source(
        &pool,
        "SATNOGS",
        &format!("{}/api/satellites/", mock.base_url),
        0,
    )
    .await;
    let stats = run_source(&pool, WorkerSource::Satnogs)
        .await
        .unwrap()
        .unwrap();
    assert!(stats.skipped);
    assert!(mock.requests().is_empty());
    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM satellites),
                (SELECT count(*) FROM satellite_transponders)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (0, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satnogs_production_interval_runs_both_endpoints_with_one_reservation(pool: PgPool) {
    let satellites = serde_json::to_vec(&json!([{
        "sat_id": "XSKZ-5603-1870-9019-3066",
        "norad_cat_id": 25544,
        "name": "ISS (ZARYA)",
        "status": "In Orbit",
    }]))
    .unwrap();
    let transmitters = serde_json::to_vec(&json!([{
        "uuid": "00000000-0000-4000-8000-000000000001",
        "type": "Transmitter",
        "status": "active",
        "norad_cat_id": 25544,
        "description": "FM",
    }]))
    .unwrap();
    let mock = MockHttp::start(move |request| {
        if request_target(request).contains("/satellites/") {
            MockReply::ok(satellites.clone())
        } else {
            MockReply::ok(transmitters.clone())
        }
    })
    .await;
    configure_source(
        &pool,
        "SATNOGS",
        &format!("{}/api/satellites/", mock.base_url),
        1,
    )
    .await;
    sqlx::query(
        "UPDATE source_catalog
         SET refresh_interval_secs = 3600, daily_budget = 1
         WHERE key = 'SATNOGS'",
    )
    .execute(&pool)
    .await
    .unwrap();

    let first = run_source(&pool, WorkerSource::Satnogs)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.seen, 2);
    assert_eq!(mock.requests().len(), 2);
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'SATNOGS'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one run-level reservation");

    let skipped = run_source(&pool, WorkerSource::Satnogs)
        .await
        .unwrap()
        .unwrap();
    assert!(skipped.skipped);
    assert_eq!(mock.requests().len(), 2, "interval blocks the next run");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn uke_numbering_run_budget_exhaustion_skips_without_http_or_writes(pool: PgPool) {
    let mock = MockHttp::start(|_| MockReply::ok(b"{}".to_vec())).await;
    configure_source(&pool, "UKE_NUMBERING", &mock.base_url, 0).await;
    let stats = run_source(&pool, WorkerSource::UkeNumbering)
        .await
        .unwrap()
        .unwrap();
    assert!(stats.skipped);
    assert!(mock.requests().is_empty());
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM numbering_plans WHERE source = 'UKE_NUMBERING'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(rows, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn uke_numbering_production_interval_runs_all_categories_with_one_reservation(pool: PgPool) {
    let table = serde_json::to_vec(&json!({
        "recordsTotal": 1,
        "recordsFiltered": 1,
        "data": [{
            "id": "1",
            "scope": "12(5,7)",
            "number": "19007",
            "routing_number": "19007",
            "phone_number": "19007",
            "provider_id": "99991",
            "provider_name": "Rezerwa regulacyjna",
            "zone_ab": "12",
            "zone_name": "KRAKÓW",
            "zone_symbol": "SN-KR",
            "numbering_area": "CAŁA SN",
            "modification": "2015-07-20"
        }]
    }))
    .unwrap();
    let mock = MockHttp::start(move |_| MockReply::ok(table.clone())).await;
    configure_source(&pool, "UKE_NUMBERING", &mock.base_url, 1).await;
    sqlx::query(
        "UPDATE source_catalog
         SET refresh_interval_secs = 3600, daily_budget = 1
         WHERE key = 'UKE_NUMBERING'",
    )
    .execute(&pool)
    .await
    .unwrap();

    run_source(&pool, WorkerSource::UkeNumbering)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        mock.requests().len(),
        14,
        "all fourteen categories are fetched"
    );
    let used: i64 = sqlx::query_scalar(
        "SELECT used_today FROM fetch_budget WHERE source_key = 'UKE_NUMBERING'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(used, 1, "one run-level reservation");

    let skipped = run_source(&pool, WorkerSource::UkeNumbering)
        .await
        .unwrap()
        .unwrap();
    assert!(skipped.skipped);
    assert_eq!(mock.requests().len(), 14);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn celestrak_ordinary_error_backoff_blocks_retry_http(pool: PgPool) {
    let mock = MockHttp::start(|request| {
        if query_param(request, "GROUP").as_deref() == Some("active") {
            MockReply::status("500 Internal Server Error")
        } else {
            MockReply::ok(celestrak_csv())
        }
    })
    .await;
    configure_source(
        &pool,
        "CELESTRAK",
        &format!(
            "{}/NORAD/elements/gp.php?GROUP=active&FORMAT=csv",
            mock.base_url
        ),
        20,
    )
    .await;
    let _ = run_source(&pool, WorkerSource::Celestrak)
        .await
        .expect_err("active group 500 fails the run");
    assert_eq!(mock.requests().len(), 1);
    let (status, next): (String, Option<chrono::DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'CELESTRAK' AND request_key = 'celestrak:active'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "ERROR");
    assert!(next.is_some());
    let stats = run_source(&pool, WorkerSource::Celestrak)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 0);
    assert_eq!(
        mock.requests().len(),
        1,
        "an active per-request backoff blocks HTTP on the next run"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satnogs_ordinary_error_backoff_blocks_retry_http(pool: PgPool) {
    let mock = MockHttp::start(|request| {
        if request_target(request).contains("/satellites/") {
            MockReply::status("500 Internal Server Error")
        } else {
            MockReply::ok(b"[]".to_vec())
        }
    })
    .await;
    configure_source(
        &pool,
        "SATNOGS",
        &format!("{}/api/satellites/", mock.base_url),
        20,
    )
    .await;
    let _ = run_source(&pool, WorkerSource::Satnogs)
        .await
        .expect_err("satellites 500 fails the run");
    assert_eq!(mock.requests().len(), 1);
    let (status, next): (String, Option<chrono::DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, next_allowed_at FROM fetch_cache
         WHERE source_key = 'SATNOGS' AND request_key = 'satnogs:satellites'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "ERROR");
    assert!(next.is_some());
    let stats = run_source(&pool, WorkerSource::Satnogs)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 0);
    assert_eq!(
        mock.requests().len(),
        1,
        "an active per-request backoff blocks HTTP on the next run"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn uke_broadcast_failed_zip_is_retried_on_the_next_run(pool: PgPool) {
    let fail_zip = Arc::new(Mutex::new(true));
    let base = Arc::new(Mutex::new(String::new()));
    let mock = MockHttp::start({
        let fail_zip = fail_zip.clone();
        let base = base.clone();
        move |request| {
            let target = request_target(request);
            let base = base.lock().unwrap().clone();
            if target.starts_with("/resources") {
                if request_header(request, "If-None-Match").as_deref() == Some("\"list-e1\"") {
                    return MockReply::not_modified();
                }
                return MockReply::ok(dab_resources(&base, "res-1")).with_etag("\"list-e1\"");
            }
            if target.ends_with("/a.zip") {
                if *fail_zip.lock().unwrap() {
                    return MockReply::status("500 Internal Server Error");
                }
                return MockReply::ok(DAB_ZIP.to_vec()).with_etag("\"zip-e1\"");
            }
            MockReply::status("404 Not Found")
        }
    })
    .await;
    *base.lock().unwrap() = mock.base_url.trim_end_matches('/').to_string();
    configure_source(
        &pool,
        "UKE_DAB",
        &format!("{}/resources", mock.base_url),
        20,
    )
    .await;

    let error = run_source(&pool, WorkerSource::UkeDab)
        .await
        .expect_err("failed ZIP aborts the run");
    assert!(error.to_string().contains("500"), "{error}");
    let listing_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE source_key = 'UKE_DAB' AND request_key = 'uke_broadcast:UKE_DAB:resources'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        listing_rows, 0,
        "listing validators are invalidated when the ZIP failed"
    );
    let zip_requests = |mock: &MockHttp| {
        mock.requests()
            .iter()
            .filter(|request| request_target(request).ends_with("/a.zip"))
            .count()
    };
    assert_eq!(zip_requests(&mock), 1);

    // The ZIP ERROR backoff is still active: the next run refetches the
    // invalidated listing but must not send the ZIP request.
    *fail_zip.lock().unwrap() = false;
    let error = run_source(&pool, WorkerSource::UkeDab)
        .await
        .expect_err("active ZIP backoff fails the run closed");
    assert!(
        error.to_string().contains("cache backoff"),
        "unexpected error: {error}"
    );
    assert_eq!(zip_requests(&mock), 1, "active ZIP backoff skips HTTP");
    let listing_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE source_key = 'UKE_DAB' AND request_key = 'uke_broadcast:UKE_DAB:resources'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        listing_rows, 0,
        "listing validators stay invalidated after a backed-off ZIP"
    );

    sqlx::query(
        "UPDATE fetch_cache SET next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'UKE_DAB'
           AND request_key = 'uke_broadcast:UKE_DAB:resource:res-1'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let stats = run_source(&pool, WorkerSource::UkeDab)
        .await
        .unwrap()
        .unwrap();
    assert!(stats.changed > 0);
    assert_eq!(zip_requests(&mock), 2, "the expired ZIP gate retries HTTP");
    let transmitters: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM broadcast_transmitters WHERE source_key = 'UKE_DAB'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(transmitters > 0);
    let (status, etag): (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache
         WHERE source_key = 'UKE_DAB' AND request_key = 'uke_broadcast:UKE_DAB:resources'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "OK");
    assert_eq!(etag.as_deref(), Some("\"list-e1\""));
}

const OPENAIP_AIRPORTS: &str = r#"{"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"Point","coordinates":[20.96,52.16]},"properties":{"_id":"apt-1","name":"Warsaw Test","country":"PL"}}]}"#;
const OPENAIP_NAVAIDS: &str = r#"{"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"Point","coordinates":[20.9,52.1]},"properties":{"_id":"nav-1","name":"Warsaw VOR","identifier":"WAR","country":"PL","frequency":{"value":"112.500","unit":2}}}]}"#;
const OPENAIP_AIRSPACES: &str = r#"{"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"Polygon","coordinates":[[[19.0,52.0],[19.1,52.0],[19.1,52.1],[19.0,52.1],[19.0,52.0]]]},"properties":{"_id":"asp-1","name":"Warsaw TMA","country":"PL"}}]}"#;

fn openaip_reply(path: &str) -> MockReply {
    if path.ends_with("/pl_apt.geojson") {
        MockReply::ok(OPENAIP_AIRPORTS.as_bytes().to_vec())
    } else if path.ends_with("/pl_nav.geojson") {
        MockReply::ok(OPENAIP_NAVAIDS.as_bytes().to_vec())
    } else if path.ends_with("/pl_asp.geojson") {
        MockReply::ok(OPENAIP_AIRSPACES.as_bytes().to_vec())
    } else {
        MockReply::status("404 Not Found")
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn openaip_production_interval_runs_three_files_with_one_reservation(pool: PgPool) {
    let mock = MockHttp::start(|request| openaip_reply(&request_target(request))).await;
    configure_source(&pool, "OPENAIP", &mock.base_url, 20).await;
    sqlx::query(
        "UPDATE source_catalog
         SET refresh_interval_secs = 3600, daily_budget = 1
         WHERE key = 'OPENAIP'",
    )
    .execute(&pool)
    .await
    .unwrap();

    let stats = run_source(&pool, WorkerSource::OpenAip)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 3);
    assert_eq!(mock.requests().len(), 3, "all three exports are fetched");
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'OPENAIP'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 1, "one run-level reservation");
    let rows: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_airports WHERE source = 'OPENAIP'),
                (SELECT count(*) FROM external_navaids WHERE source = 'OPENAIP'),
                (SELECT count(*) FROM external_airspaces WHERE source = 'OPENAIP')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, (1, 1, 1));

    let skipped = run_source(&pool, WorkerSource::OpenAip)
        .await
        .unwrap()
        .unwrap();
    assert!(skipped.skipped);
    assert_eq!(mock.requests().len(), 3, "interval blocks the next run");

    sqlx::query(
        "UPDATE fetch_budget
         SET last_request_at = now() - interval '2 hours',
             next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'OPENAIP'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let skipped = run_source(&pool, WorkerSource::OpenAip)
        .await
        .unwrap()
        .unwrap();
    assert!(
        skipped.skipped,
        "daily budget 1 blocks the second run of the day"
    );
    assert_eq!(mock.requests().len(), 3);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn openaip_budget_exhaustion_and_failed_file_write_nothing(pool: PgPool) {
    let mock = MockHttp::start(|request| openaip_reply(&request_target(request))).await;
    configure_source(&pool, "OPENAIP", &mock.base_url, 0).await;
    let stats = run_source(&pool, WorkerSource::OpenAip)
        .await
        .unwrap()
        .unwrap();
    assert!(stats.skipped);
    assert!(mock.requests().is_empty());
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM external_airports WHERE source = 'OPENAIP'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(rows, 0);

    sqlx::query("DELETE FROM fetch_budget WHERE source_key = 'OPENAIP'")
        .execute(&pool)
        .await
        .unwrap();
    let bad = MockHttp::start(|request| {
        let target = request_target(request);
        if target.ends_with("/pl_nav.geojson") {
            MockReply::ok(b"not json".to_vec())
        } else {
            openaip_reply(&target)
        }
    })
    .await;
    configure_source(&pool, "OPENAIP", &bad.base_url, 20).await;
    let error = run_source(&pool, WorkerSource::OpenAip)
        .await
        .expect_err("invalid export JSON fails the run");
    assert!(!error.to_string().is_empty());
    let rows: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_airports WHERE source = 'OPENAIP'),
                (SELECT count(*) FROM external_navaids WHERE source = 'OPENAIP'),
                (SELECT count(*) FROM external_airspaces WHERE source = 'OPENAIP')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, (0, 0, 0), "no partial OpenAIP write");
    assert_eq!(bad.requests().len(), 3);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn snapshot_sources_conditional_validators_304_and_hash_skip(pool: PgPool) {
    let body = Arc::new(Mutex::new(Vec::new()));
    let conditional = Arc::new(Mutex::new(false));
    let mock = MockHttp::start({
        let body = body.clone();
        let conditional = conditional.clone();
        move |request| {
            if *conditional.lock().unwrap()
                && request_header(request, "If-None-Match").as_deref() == Some("\"snap-etag\"")
            {
                return MockReply::not_modified();
            }
            MockReply::ok(body.lock().unwrap().clone()).with_etag("\"snap-etag\"")
        }
    })
    .await;

    let mut allstar = Vec::new();
    for id in 1..=30 {
        allstar.push(format!("{id}|SP9T{id:03}|Node {id}|Site {id}"));
    }
    allstar.push(";Generated at 2026-12-05 11:58:54 UTC".to_string());
    *body.lock().unwrap() = allstar.join("\n").into_bytes();
    configure_source(
        &pool,
        "ALLSTAR",
        &format!("{}/allmondb.php", mock.base_url),
        20,
    )
    .await;
    let first = run_source(&pool, WorkerSource::Allstar)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.changed, 30);
    let last_seen: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT last_seen FROM amateur_networks WHERE network_id = 'ALLSTAR'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let unchanged = run_source(&pool, WorkerSource::Allstar)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(unchanged.seen, 0);
    assert_eq!(unchanged.changed, 0);
    let last_seen_after: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT last_seen FROM amateur_networks WHERE network_id = 'ALLSTAR'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(last_seen_after, last_seen, "identical hash skips rewrite");
    let status: (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache
         WHERE source_key = 'ALLSTAR' AND request_key = 'allstar:snapshot'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status.0, "NOT_MODIFIED");
    assert_eq!(status.1.as_deref(), Some("\"snap-etag\""));
    *conditional.lock().unwrap() = true;
    let not_modified = run_source(&pool, WorkerSource::Allstar)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(not_modified.seen, 0);
    let status: (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache
         WHERE source_key = 'ALLSTAR' AND request_key = 'allstar:snapshot'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status.0, "NOT_MODIFIED");
    assert_eq!(status.1.as_deref(), Some("\"snap-etag\""));
    *conditional.lock().unwrap() = false;

    let repeaters: Vec<Value> = (1..=500)
        .map(|id| {
            json!({
                "id": id.to_string(),
                "qra": format!("SR0T{id:04}"),
                "status": "1",
                "visible": "1",
                "deleted": "0",
                "qrg_tx": 438.5,
                "qrg_rx": 430.9,
                "mode": "1024",
                "qth": format!("Site {id}"),
                "country": "pl",
                "latitude": "52.0",
                "longitude": "21.0",
                "lat": "52.0",
                "lng": "21.0",
                "updated_at": "2026-12-01 10:00:00",
                "notes": "",
            })
        })
        .collect();
    *body.lock().unwrap() = serde_json::to_vec(&json!({
        "generated": "2026-12-05 00:49:01",
        "masks": {
            "mode": [{"type": "mode", "mask": "1024", "description": "DMR"}],
            "status": [{"type": "status", "mask": "1", "description": "dzialajacy"}],
        },
        "repeaters": repeaters,
    }))
    .unwrap();
    configure_source(
        &pool,
        "PZK",
        &format!("{}/export/rpts.json", mock.base_url),
        20,
    )
    .await;
    let first = run_source(&pool, WorkerSource::Pzk).await.unwrap().unwrap();
    assert_eq!(first.changed, 500);
    let unchanged = run_source(&pool, WorkerSource::Pzk).await.unwrap().unwrap();
    assert_eq!(unchanged.seen, 0);
    assert_eq!(unchanged.changed, 0);
    let status: (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache
         WHERE source_key = 'PZK' AND request_key = 'pzk:snapshot'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status.0, "NOT_MODIFIED");
    assert_eq!(status.1.as_deref(), Some("\"snap-etag\""));
    *conditional.lock().unwrap() = true;
    let not_modified = run_source(&pool, WorkerSource::Pzk).await.unwrap().unwrap();
    assert_eq!(not_modified.seen, 0);
    let status: (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache
         WHERE source_key = 'PZK' AND request_key = 'pzk:snapshot'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status.0, "NOT_MODIFIED");
    assert_eq!(status.1.as_deref(), Some("\"snap-etag\""));
    *conditional.lock().unwrap() = false;

    let mut talkgroups = serde_json::Map::new();
    for id in 1..=1_000 {
        talkgroups.insert(id.to_string(), json!(format!("Talkgroup {id}")));
    }
    *body.lock().unwrap() = serde_json::to_vec(&Value::Object(talkgroups)).unwrap();
    configure_source(
        &pool,
        "BRANDMEISTER_TALKGROUPS",
        &format!("{}/talkgroups", mock.base_url),
        20,
    )
    .await;
    let first = run_source(&pool, WorkerSource::BrandmeisterTalkgroups)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.changed, 1_000);
    let unchanged = run_source(&pool, WorkerSource::BrandmeisterTalkgroups)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(unchanged.seen, 0);
    assert_eq!(unchanged.changed, 0);
    let status: (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache
         WHERE source_key = 'BRANDMEISTER_TALKGROUPS'
           AND request_key = 'brandmeister_talkgroups:snapshot'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status.0, "NOT_MODIFIED");
    assert_eq!(status.1.as_deref(), Some("\"snap-etag\""));
    *conditional.lock().unwrap() = true;
    let not_modified = run_source(&pool, WorkerSource::BrandmeisterTalkgroups)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(not_modified.seen, 0);
    let status: (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache
         WHERE source_key = 'BRANDMEISTER_TALKGROUPS'
           AND request_key = 'brandmeister_talkgroups:snapshot'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status.0, "NOT_MODIFIED");
    assert_eq!(status.1.as_deref(), Some("\"snap-etag\""));
    *conditional.lock().unwrap() = false;

    let reflectors: Vec<Value> = (1..=100)
        .map(|id| {
            json!({
                "designator": format!("M17-{id:03}"),
                "name": format!("Reflector {id}"),
                "slug": format!("m17-{id:03}"),
                "dns": format!("xlx{id}.example.org"),
                "ipv4": "192.0.2.10",
                "ipv6": null,
                "modules": ["A"],
                "encrypted": [],
                "port": 17000,
                "sponsor": "SP9TST",
                "country": "PL",
                "ip_source": "dns",
                "dns_cache_updated_at": "2026-12-05T07:18:38.220649Z",
                "last_verified_at": "2026-11-21T10:13:51.457424Z",
                "network_type": "hosting",
                "source": "mrefd",
            })
        })
        .collect();
    *body.lock().unwrap() = serde_json::to_vec(&json!({
        "_metadata": {
            "filename": "M17Hosts.json",
            "generated": "2026-12-05 07:38:31 UTC",
            "source_url": "https://github.com/M17-Project/hostfiles",
            "attribution": "Reflector data provided by DVRef",
            "license": "https://creativecommons.org/licenses/by/4.0/",
            "modified": "test fixture",
        },
        "reflectors": reflectors,
    }))
    .unwrap();
    configure_source(
        &pool,
        "M17",
        &format!("{}/M17Hosts.json", mock.base_url),
        20,
    )
    .await;
    let first = run_source(&pool, WorkerSource::M17).await.unwrap().unwrap();
    assert_eq!(first.changed, 100);
    let unchanged = run_source(&pool, WorkerSource::M17).await.unwrap().unwrap();
    assert_eq!(unchanged.seen, 0);
    assert_eq!(unchanged.changed, 0);
    let status: (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache
         WHERE source_key = 'M17' AND request_key = 'm17:snapshot'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status.0, "NOT_MODIFIED");
    assert_eq!(status.1.as_deref(), Some("\"snap-etag\""));
    *conditional.lock().unwrap() = true;
    let not_modified = run_source(&pool, WorkerSource::M17).await.unwrap().unwrap();
    assert_eq!(not_modified.seen, 0);
    let status: (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache
         WHERE source_key = 'M17' AND request_key = 'm17:snapshot'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status.0, "NOT_MODIFIED");
    assert_eq!(status.1.as_deref(), Some("\"snap-etag\""));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn openaip_304_then_import_failure_restores_last_success(pool: PgPool) {
    let mock = MockHttp::start(|request| openaip_reply(&request_target(request))).await;
    configure_source(&pool, "OPENAIP", &mock.base_url, 20).await;
    run_source(&pool, WorkerSource::OpenAip)
        .await
        .unwrap()
        .unwrap();
    let last_success: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'OPENAIP'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(last_success.is_some());

    let partial = MockHttp::start(|request| {
        let target = request_target(request);
        if target.ends_with("/pl_apt.geojson") {
            MockReply::not_modified()
        } else if target.ends_with("/pl_nav.geojson") {
            MockReply::ok(b"not json".to_vec())
        } else {
            openaip_reply(&target)
        }
    })
    .await;
    configure_source(&pool, "OPENAIP", &partial.base_url, 20).await;
    let error = run_source(&pool, WorkerSource::OpenAip)
        .await
        .expect_err("malformed navaids fails the run");
    assert!(!error.to_string().is_empty());
    let after: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'OPENAIP'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        after, last_success,
        "a post-304 import failure restores last_success"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn celestrak_partial_failure_defers_success_and_retry_imports_changed_group(pool: PgPool) {
    let initial = celestrak_csv();
    let changed = format!(
        "{CSV_HEADER}{CSV_ISS}NEW OBJECT,2026-999A,2026-12-03T16:00:00.000000,14.0,.001,98.0,10.0,20.0,30.0,0,U,101500,999,10,.0001,.0000001,0\n"
    )
    .into_bytes();
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        let initial = initial.clone();
        let changed = changed.clone();
        move |request| {
            let group = query_param(request, "GROUP").unwrap_or_default();
            let current = *mode.lock().unwrap();
            if group == "active" {
                if current == 0 {
                    return MockReply::ok(initial.clone()).with_etag("\"active-v1\"");
                }
                if current == 1 {
                    return MockReply::ok(changed.clone()).with_etag("\"active-v2\"");
                }
                // Retry: only a request carrying the *new* ETag may 304; the
                // failed run must not have persisted v2.
                if request_header(request, "If-None-Match").as_deref() == Some("\"active-v2\"") {
                    return MockReply::not_modified();
                }
                return MockReply::ok(changed.clone()).with_etag("\"active-v2\"");
            }
            if group == "weather" && current == 1 {
                return MockReply::status("500 Internal Server Error");
            }
            if request_header(request, "If-None-Match").as_deref()
                == Some(format!("\"{group}-v1\"").as_str())
            {
                return MockReply::not_modified();
            }
            MockReply::ok(initial.clone()).with_etag(&format!("\"{group}-v1\""))
        }
    })
    .await;
    configure_source(
        &pool,
        "CELESTRAK",
        &format!(
            "{}/NORAD/elements/gp.php?GROUP=active&FORMAT=csv",
            mock.base_url
        ),
        20,
    )
    .await;

    run_source(&pool, WorkerSource::Celestrak)
        .await
        .unwrap()
        .unwrap();
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM satellites")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(before, 1);

    *mode.lock().unwrap() = 1;
    let error = run_source(&pool, WorkerSource::Celestrak)
        .await
        .expect_err("weather 500 fails the partial run");
    assert!(error.to_string().contains("500"), "{error}");
    let active_status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache
         WHERE source_key = 'CELESTRAK' AND request_key = 'celestrak:active'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        active_status, "ERROR",
        "the fresh active group must not be marked OK before the snapshot commits"
    );
    let active_etag: Option<String> = sqlx::query_scalar(
        "SELECT etag FROM fetch_cache
         WHERE source_key = 'CELESTRAK' AND request_key = 'celestrak:active'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        active_etag.as_deref(),
        Some("\"active-v1\""),
        "the failed fresh group keeps the previous validators"
    );

    *mode.lock().unwrap() = 2;
    sqlx::query(
        "UPDATE fetch_cache SET next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'CELESTRAK'",
    )
    .execute(&pool)
    .await
    .unwrap();
    run_source(&pool, WorkerSource::Celestrak)
        .await
        .unwrap()
        .unwrap();
    let new_object: i64 =
        sqlx::query_scalar("SELECT count(*) FROM satellites WHERE norad_cat_id = 101500")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        new_object, 1,
        "retry imports the changed active group that failed to commit before"
    );
    let active_status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache
         WHERE source_key = 'CELESTRAK' AND request_key = 'celestrak:active'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(active_status, "OK");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn osm_overpass_request_cap_stops_after_documented_limit(pool: PgPool) {
    let failing = [
        MockHttp::start(|_| MockReply::status("502 Bad Gateway")).await,
        MockHttp::start(|_| MockReply::status("502 Bad Gateway")).await,
        MockHttp::start(|_| MockReply::status("502 Bad Gateway")).await,
        MockHttp::start(|_| MockReply::status("502 Bad Gateway")).await,
    ];
    let healthy_body = serde_json::to_vec(&json!({
        "version": 0.6,
        "elements": [{
            "type": "node",
            "id": 42,
            "lat": 52.0,
            "lon": 21.0,
            "tags": {"man_made": "tower", "tower:type": "communication"},
        }],
    }))
    .unwrap();
    let healthy = MockHttp::start(move |_| MockReply::ok(healthy_body.clone())).await;
    configure_source(
        &pool,
        "OSM",
        &format!("{}/api/interpreter", healthy.base_url),
        20,
    )
    .await;
    let mut endpoints: Vec<String> = failing
        .iter()
        .map(|mock| format!("{}/api/interpreter", mock.base_url))
        .collect();
    endpoints.push(format!("{}/api/interpreter", healthy.base_url));
    let error = worker_runtime::sources::osm_overpass::run_with_endpoints(&pool, &endpoints)
        .await
        .expect_err("the per-run POST cap stops the query loop");
    assert!(
        error.to_string().contains("request cap"),
        "unexpected error: {error}"
    );
    let total_requests: usize = failing
        .iter()
        .map(|mock| mock.requests().len())
        .sum::<usize>()
        + healthy.requests().len();
    assert_eq!(
        total_requests,
        worker_runtime::sources::osm_overpass::MAX_REQUESTS_PER_RUN,
        "exactly the documented number of POST attempts is sent"
    );
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM external_sites WHERE source = 'OSM'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0, "cap exhaustion writes no partial OSM snapshot");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn celestrak_304_earlier_group_then_later_backoff_keeps_freshness_and_recovers(pool: PgPool) {
    let initial = celestrak_csv();
    let changed = format!(
        "{CSV_HEADER}{CSV_ISS}NEW OBJECT,2026-999A,2026-12-03T16:00:00.000000,14.0,.001,98.0,10.0,20.0,30.0,0,U,101502,999,10,.0001,.0000001,0\n"
    )
    .into_bytes();
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        let initial = initial.clone();
        let changed = changed.clone();
        move |request| {
            let group = query_param(request, "GROUP").unwrap_or_default();
            let current = *mode.lock().unwrap();
            if current == 2 && group == "weather" {
                return MockReply::ok(changed.clone()).with_etag("\"weather-v2\"");
            }
            let etag = format!("\"{group}-v1\"");
            if request_header(request, "If-None-Match").as_deref() == Some(etag.as_str()) {
                return MockReply::not_modified();
            }
            MockReply::ok(initial.clone()).with_etag(&etag)
        }
    })
    .await;
    configure_source(
        &pool,
        "CELESTRAK",
        &format!(
            "{}/NORAD/elements/gp.php?GROUP=active&FORMAT=csv",
            mock.base_url
        ),
        20,
    )
    .await;
    run_source(&pool, WorkerSource::Celestrak)
        .await
        .unwrap()
        .unwrap();
    let previous: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'CELESTRAK'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(previous.is_some());

    sqlx::query(
        "UPDATE fetch_cache SET status = 'ERROR', next_allowed_at = now() + interval '5 minutes'
         WHERE source_key = 'CELESTRAK' AND request_key = 'celestrak:weather'",
    )
    .execute(&pool)
    .await
    .unwrap();
    *mode.lock().unwrap() = 1;
    let before = mock.requests().len();
    let error = run_source(&pool, WorkerSource::Celestrak)
        .await
        .expect_err("later group backoff fails the run");
    assert!(error.to_string().contains("cache backoff"), "{error}");
    let requests = mock.requests();
    assert_eq!(
        requests.len() - before,
        2,
        "active and amateur send HTTP; backed-off weather is skipped"
    );
    let (active_status, active_etag): (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache
         WHERE source_key = 'CELESTRAK' AND request_key = 'celestrak:active'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        active_status, "OK",
        "an earlier 304 is not persisted as NOT_MODIFIED before the run commits"
    );
    assert_eq!(active_etag.as_deref(), Some("\"active-v1\""));
    let after_failure: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'CELESTRAK'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after_failure, previous);
    let last_error: Option<String> = sqlx::query_scalar(
        "SELECT last_error FROM source_freshness WHERE source_key = 'CELESTRAK'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(last_error.is_some());

    sqlx::query(
        "UPDATE fetch_cache SET next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'CELESTRAK' AND request_key = 'celestrak:weather'",
    )
    .execute(&pool)
    .await
    .unwrap();
    *mode.lock().unwrap() = 2;
    run_source(&pool, WorkerSource::Celestrak)
        .await
        .unwrap()
        .unwrap();
    let new_object: i64 =
        sqlx::query_scalar("SELECT count(*) FROM satellites WHERE norad_cat_id = 101502")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(new_object, 1, "retry imports the recovered weather group");
    let (status, last_error, after_success): (
        String,
        Option<String>,
        Option<chrono::DateTime<Utc>>,
    ) = sqlx::query_as(
        "SELECT (SELECT status FROM fetch_cache
                     WHERE source_key = 'CELESTRAK' AND request_key = 'celestrak:active'),
                    last_error, last_success_at
             FROM source_freshness WHERE source_key = 'CELESTRAK'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "NOT_MODIFIED");
    assert!(last_error.is_none(), "a successful retry clears the error");
    assert!(after_success.is_some_and(|time| time >= previous.unwrap()));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satnogs_304_earlier_endpoint_then_later_backoff_keeps_freshness_and_recovers(
    pool: PgPool,
) {
    let satellites = serde_json::to_vec(&json!([{
        "sat_id": "XSKZ-5603-1870-9019-3066",
        "norad_cat_id": 25544,
        "name": "ISS (ZARYA)",
        "status": "In Orbit",
    }]))
    .unwrap();
    let transmitters_v1 = serde_json::to_vec(&json!([{
        "uuid": "00000000-0000-4000-8000-000000000001",
        "type": "Transmitter",
        "status": "active",
        "norad_cat_id": 25544,
        "description": "FM",
        "mode": "FM",
        "downlink_low": 145800000,
    }]))
    .unwrap();
    let transmitters_v2 = serde_json::to_vec(&json!([{
        "uuid": "00000000-0000-4000-8000-000000000001",
        "type": "Transmitter",
        "status": "active",
        "norad_cat_id": 25544,
        "description": "FM-CHANGED",
        "mode": "FM",
        "downlink_low": 145800000,
    }]))
    .unwrap();
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        let satellites = satellites.clone();
        let transmitters_v1 = transmitters_v1.clone();
        let transmitters_v2 = transmitters_v2.clone();
        move |request| {
            let target = request_target(request);
            let current = *mode.lock().unwrap();
            if target.contains("/satellites/") {
                if request_header(request, "If-None-Match").as_deref() == Some("\"satnogs-sat\"") {
                    return MockReply::not_modified();
                }
                return MockReply::ok(satellites.clone()).with_etag("\"satnogs-sat\"");
            }
            if current == 2 {
                return MockReply::ok(transmitters_v2.clone()).with_etag("\"satnogs-tx-v2\"");
            }
            if request_header(request, "If-None-Match").as_deref() == Some("\"satnogs-tx\"") {
                return MockReply::not_modified();
            }
            MockReply::ok(transmitters_v1.clone()).with_etag("\"satnogs-tx\"")
        }
    })
    .await;
    configure_source(
        &pool,
        "SATNOGS",
        &format!("{}/api/satellites/", mock.base_url),
        20,
    )
    .await;
    run_source(&pool, WorkerSource::Satnogs)
        .await
        .unwrap()
        .unwrap();
    let previous: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'SATNOGS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(previous.is_some());

    sqlx::query(
        "UPDATE fetch_cache SET status = 'ERROR', next_allowed_at = now() + interval '5 minutes'
         WHERE source_key = 'SATNOGS' AND request_key = 'satnogs:transmitters'",
    )
    .execute(&pool)
    .await
    .unwrap();
    *mode.lock().unwrap() = 1;
    let before = mock.requests().len();
    let error = run_source(&pool, WorkerSource::Satnogs)
        .await
        .expect_err("later endpoint backoff fails the run");
    assert!(error.to_string().contains("cache backoff"), "{error}");
    assert_eq!(
        mock.requests().len() - before,
        1,
        "satellites sends HTTP; backed-off transmitters is skipped"
    );
    let satellites_status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache
         WHERE source_key = 'SATNOGS' AND request_key = 'satnogs:satellites'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        satellites_status, "OK",
        "earlier 304 is not persisted before the run commits"
    );
    let (after_failure, last_error): (Option<chrono::DateTime<Utc>>, Option<String>) =
        sqlx::query_as(
            "SELECT last_success_at, last_error FROM source_freshness WHERE source_key = 'SATNOGS'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after_failure, previous);
    assert!(last_error.is_some());

    sqlx::query(
        "UPDATE fetch_cache SET next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'SATNOGS' AND request_key = 'satnogs:transmitters'",
    )
    .execute(&pool)
    .await
    .unwrap();
    *mode.lock().unwrap() = 2;
    run_source(&pool, WorkerSource::Satnogs)
        .await
        .unwrap()
        .unwrap();
    let description: String = sqlx::query_scalar(
        "SELECT description FROM satellite_transponders WHERE source = 'SATNOGS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(description, "FM-CHANGED");
    let (status, last_error): (String, Option<String>) = sqlx::query_as(
        "SELECT (SELECT status FROM fetch_cache
                 WHERE source_key = 'SATNOGS' AND request_key = 'satnogs:satellites'),
                last_error
         FROM source_freshness WHERE source_key = 'SATNOGS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "NOT_MODIFIED");
    assert!(last_error.is_none());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn openaip_304_earlier_file_then_later_backoff_keeps_freshness_and_recovers(pool: PgPool) {
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        move |request| {
            let target = request_target(request);
            let current = *mode.lock().unwrap();
            let conditional = request_header(request, "If-None-Match");
            if target.ends_with("/pl_apt.geojson") {
                if current >= 1 && conditional.as_deref() == Some("\"apt-v1\"") {
                    return MockReply::not_modified();
                }
                return openaip_reply(&target).with_etag("\"apt-v1\"");
            }
            if target.ends_with("/pl_nav.geojson") {
                if current >= 1 {
                    return openaip_reply(&target).with_etag("\"nav-v2\"");
                }
                return openaip_reply(&target).with_etag("\"nav-v1\"");
            }
            if target.ends_with("/pl_asp.geojson") {
                if current >= 2 {
                    return openaip_reply(&target).with_etag("\"asp-v2\"");
                }
                return openaip_reply(&target).with_etag("\"asp-v1\"");
            }
            MockReply::status("404 Not Found")
        }
    })
    .await;
    configure_source(&pool, "OPENAIP", &mock.base_url, 20).await;
    run_source(&pool, WorkerSource::OpenAip)
        .await
        .unwrap()
        .unwrap();
    let previous: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'OPENAIP'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(previous.is_some());

    sqlx::query(
        "UPDATE fetch_cache SET status = 'ERROR', next_allowed_at = now() + interval '5 minutes'
         WHERE source_key = 'OPENAIP' AND request_key = 'openaip:pl_nav.geojson'",
    )
    .execute(&pool)
    .await
    .unwrap();
    *mode.lock().unwrap() = 1;
    let before = mock.requests().len();
    let error = run_source(&pool, WorkerSource::OpenAip)
        .await
        .expect_err("later export backoff fails the run");
    assert!(error.to_string().contains("cache backoff"), "{error}");
    let requests = mock.requests();
    let apt_requests = requests[before..]
        .iter()
        .filter(|request| request_target(request).ends_with("/pl_apt.geojson"))
        .count();
    let nav_requests = requests[before..]
        .iter()
        .filter(|request| request_target(request).ends_with("/pl_nav.geojson"))
        .count();
    assert_eq!(apt_requests, 1);
    assert_eq!(nav_requests, 0, "backed-off export sends no HTTP");
    let (status, etag): (String, Option<String>) = sqlx::query_as(
        "SELECT status, etag FROM fetch_cache
         WHERE source_key = 'OPENAIP' AND request_key = 'openaip:pl_apt.geojson'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "OK", "earlier 304 is not persisted before commit");
    assert_eq!(etag.as_deref(), Some("\"apt-v1\""));
    let (after_failure, last_error): (Option<chrono::DateTime<Utc>>, Option<String>) =
        sqlx::query_as(
            "SELECT last_success_at, last_error FROM source_freshness WHERE source_key = 'OPENAIP'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after_failure, previous);
    assert!(last_error.is_some());

    sqlx::query(
        "UPDATE fetch_cache SET next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'OPENAIP' AND request_key = 'openaip:pl_nav.geojson'",
    )
    .execute(&pool)
    .await
    .unwrap();
    *mode.lock().unwrap() = 2;
    run_source(&pool, WorkerSource::OpenAip)
        .await
        .unwrap()
        .unwrap();
    let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT request_key, status, etag FROM fetch_cache
         WHERE source_key = 'OPENAIP' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            (
                "openaip:pl_apt.geojson".to_string(),
                "NOT_MODIFIED".to_string(),
                Some("\"apt-v1\"".to_string())
            ),
            (
                "openaip:pl_asp.geojson".to_string(),
                "NOT_MODIFIED".to_string(),
                Some("\"asp-v1\"".to_string())
            ),
            (
                "openaip:pl_nav.geojson".to_string(),
                "NOT_MODIFIED".to_string(),
                Some("\"nav-v1\"".to_string())
            ),
        ],
        "recovered 200 bodies with unchanged hashes are NOT_MODIFIED and retain validators"
    );
    let last_error: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM source_freshness WHERE source_key = 'OPENAIP'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(last_error.is_none());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn uke_numbering_304_earlier_category_then_later_backoff_keeps_freshness_and_recovers(
    pool: PgPool,
) {
    let table = serde_json::to_vec(&json!({
        "recordsTotal": 1,
        "recordsFiltered": 1,
        "data": [{
            "id": "1",
            "scope": "12(5,7)",
            "number": "19007",
            "routing_number": "19007",
            "phone_number": "19007",
            "provider_id": "99991",
            "provider_name": "Rezerwa regulacyjna",
            "zone_ab": "12",
            "zone_name": "KRAKÓW",
            "zone_symbol": "SN-KR",
            "numbering_area": "CAŁA SN",
            "modification": "2015-07-20"
        }]
    }))
    .unwrap();
    let mode = Arc::new(Mutex::new(0_u8));
    let mock = MockHttp::start({
        let mode = mode.clone();
        let table = table.clone();
        move |request| {
            let target = request_target(request);
            let category = target
                .split('?')
                .next()
                .unwrap_or_default()
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .trim_end_matches("_tables.json")
                .to_string();
            let current = *mode.lock().unwrap();
            let etag = if current == 2 && category == "aus" {
                "\"aus-v2\"".to_string()
            } else {
                format!("\"{category}-v1\"")
            };
            if request_header(request, "If-None-Match").as_deref() == Some(etag.as_str()) {
                return MockReply::not_modified();
            }
            MockReply::ok(table.clone()).with_etag(&etag)
        }
    })
    .await;
    configure_source(&pool, "UKE_NUMBERING", &mock.base_url, 20).await;
    run_source(&pool, WorkerSource::UkeNumbering)
        .await
        .unwrap()
        .unwrap();
    let previous: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'UKE_NUMBERING'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(previous.is_some());

    sqlx::query(
        "UPDATE fetch_cache SET status = 'ERROR', next_allowed_at = now() + interval '5 minutes'
         WHERE source_key = 'UKE_NUMBERING' AND request_key = 'uke_numbering:plmn'",
    )
    .execute(&pool)
    .await
    .unwrap();
    *mode.lock().unwrap() = 1;
    let before = mock.requests().len();
    let error = run_source(&pool, WorkerSource::UkeNumbering)
        .await
        .expect_err("later category backoff fails the run");
    assert!(error.to_string().contains("cache backoff"), "{error}");
    assert_eq!(
        mock.requests().len() - before,
        1,
        "pstn sends HTTP; backed-off plmn is skipped"
    );
    let pstn_status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache
         WHERE source_key = 'UKE_NUMBERING' AND request_key = 'uke_numbering:pstn'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        pstn_status, "OK",
        "earlier 304 is not persisted before the run commits"
    );
    let (after_failure, last_error): (Option<chrono::DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT last_success_at, last_error FROM source_freshness WHERE source_key = 'UKE_NUMBERING'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after_failure, previous);
    assert!(last_error.is_some());

    sqlx::query(
        "UPDATE fetch_cache SET next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'UKE_NUMBERING' AND request_key = 'uke_numbering:plmn'",
    )
    .execute(&pool)
    .await
    .unwrap();
    *mode.lock().unwrap() = 2;
    run_source(&pool, WorkerSource::UkeNumbering)
        .await
        .unwrap()
        .unwrap();
    let statuses: Vec<(String, String)> = sqlx::query_as(
        "SELECT request_key, status FROM fetch_cache
         WHERE source_key = 'UKE_NUMBERING'
           AND request_key IN ('uke_numbering:pstn', 'uke_numbering:plmn', 'uke_numbering:aus')
         ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        statuses,
        vec![
            ("uke_numbering:aus".to_string(), "NOT_MODIFIED".to_string()),
            ("uke_numbering:plmn".to_string(), "NOT_MODIFIED".to_string()),
            ("uke_numbering:pstn".to_string(), "NOT_MODIFIED".to_string()),
        ],
        "recovered identical 200 categories are NOT_MODIFIED"
    );
    let last_error: Option<String> = sqlx::query_scalar(
        "SELECT last_error FROM source_freshness WHERE source_key = 'UKE_NUMBERING'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(last_error.is_none());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn openaip_identical_200_hash_skips_rewrite_and_changed_200_writes(pool: PgPool) {
    let mode = Arc::new(Mutex::new(0_u8));
    let changed_airports = OPENAIP_AIRPORTS.replace("Warsaw Test", "Warsaw Test v2");
    let mock = MockHttp::start({
        let mode = mode.clone();
        move |request| {
            let target = request_target(request);
            let current = *mode.lock().unwrap();
            let (body, etag) = if target.ends_with("/pl_apt.geojson") {
                if current == 2 {
                    (changed_airports.clone().into_bytes(), "\"apt-v3\"")
                } else {
                    (
                        OPENAIP_AIRPORTS.as_bytes().to_vec(),
                        if current == 0 {
                            "\"apt-v1\""
                        } else {
                            "\"apt-v2\""
                        },
                    )
                }
            } else if target.ends_with("/pl_nav.geojson") {
                (
                    OPENAIP_NAVAIDS.as_bytes().to_vec(),
                    if current == 0 {
                        "\"nav-v1\""
                    } else {
                        "\"nav-v2\""
                    },
                )
            } else if target.ends_with("/pl_asp.geojson") {
                (
                    OPENAIP_AIRSPACES.as_bytes().to_vec(),
                    if current == 0 {
                        "\"asp-v1\""
                    } else {
                        "\"asp-v2\""
                    },
                )
            } else {
                return MockReply::status("404 Not Found");
            };
            MockReply::ok(body).with_etag(etag)
        }
    })
    .await;
    configure_source(&pool, "OPENAIP", &mock.base_url, 20).await;
    let first = run_source(&pool, WorkerSource::OpenAip)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.seen, 3);
    let before: (
        chrono::DateTime<Utc>,
        chrono::DateTime<Utc>,
        chrono::DateTime<Utc>,
    ) = sqlx::query_as(
        "SELECT (SELECT max(fetched_at) FROM external_airports WHERE source = 'OPENAIP'),
                    (SELECT max(fetched_at) FROM external_navaids WHERE source = 'OPENAIP'),
                    (SELECT max(fetched_at) FROM external_airspaces WHERE source = 'OPENAIP')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    *mode.lock().unwrap() = 1;
    let second = run_source(&pool, WorkerSource::OpenAip)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.seen, 0, "identical 200 bodies skip parse/upsert");
    assert_eq!(second.changed, 0);
    let after: (
        chrono::DateTime<Utc>,
        chrono::DateTime<Utc>,
        chrono::DateTime<Utc>,
    ) = sqlx::query_as(
        "SELECT (SELECT max(fetched_at) FROM external_airports WHERE source = 'OPENAIP'),
                    (SELECT max(fetched_at) FROM external_navaids WHERE source = 'OPENAIP'),
                    (SELECT max(fetched_at) FROM external_airspaces WHERE source = 'OPENAIP')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after, before, "identical bodies do not rewrite domain rows");
    let cache: Vec<(String, String, Option<String>, Option<i32>)> = sqlx::query_as(
        "SELECT request_key, status, etag, length(content_sha256)::int
         FROM fetch_cache WHERE source_key = 'OPENAIP' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cache.len(), 3);
    for (key, status, etag, hash_len) in &cache {
        assert_eq!(status, "NOT_MODIFIED", "{key}");
        assert!(
            etag.as_deref()
                .is_some_and(|value| value.ends_with("-v1\"")),
            "{key}: {etag:?}"
        );
        assert_eq!(*hash_len, Some(64), "{key}");
    }

    *mode.lock().unwrap() = 2;
    let third = run_source(&pool, WorkerSource::OpenAip)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(third.seen, 1, "only the changed airport export is parsed");
    assert_eq!(third.changed, 1);
    let name: String =
        sqlx::query_scalar("SELECT name FROM external_airports WHERE source = 'OPENAIP'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(name, "Warsaw Test v2");
    let cache: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT request_key, status, etag FROM fetch_cache
         WHERE source_key = 'OPENAIP' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        cache,
        vec![
            (
                "openaip:pl_apt.geojson".to_string(),
                "OK".to_string(),
                Some("\"apt-v3\"".to_string())
            ),
            (
                "openaip:pl_asp.geojson".to_string(),
                "NOT_MODIFIED".to_string(),
                Some("\"asp-v1\"".to_string())
            ),
            (
                "openaip:pl_nav.geojson".to_string(),
                "NOT_MODIFIED".to_string(),
                Some("\"nav-v1\"".to_string())
            ),
        ]
    );
}
