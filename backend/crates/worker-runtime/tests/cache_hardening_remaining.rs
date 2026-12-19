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
    assert_eq!(used, 4, "one reservation per group");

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
    assert_eq!(used, 8, "304 responses still reserve one unit per request");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn celestrak_budget_exhaustion_stops_after_two_groups_without_writes(pool: PgPool) {
    let mock = MockHttp::start(|_| MockReply::ok(celestrak_csv())).await;
    configure_source(
        &pool,
        "CELESTRAK",
        &format!(
            "{}/NORAD/elements/gp.php?GROUP=active&FORMAT=csv",
            mock.base_url
        ),
        2,
    )
    .await;
    let error = run_source(&pool, WorkerSource::Celestrak)
        .await
        .expect_err("third group has no budget");
    assert!(error.to_string().contains("budget"), "{error}");
    assert_eq!(mock.requests().len(), 2, "no HTTP after budget exhaustion");
    let satellites: i64 = sqlx::query_scalar("SELECT count(*) FROM satellites")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        satellites, 0,
        "budget exhaustion writes no partial snapshot"
    );
    let status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache
         WHERE source_key = 'CELESTRAK' AND request_key = 'celestrak:weather'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "ERROR");
    let used: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'CELESTRAK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used, 2);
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
    assert_eq!(used, 2, "one reservation per request");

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
async fn satnogs_budget_exhaustion_on_second_request_writes_nothing(pool: PgPool) {
    let mock = MockHttp::start(|request| {
        if request_target(request).contains("/satellites/") {
            MockReply::ok(
                serde_json::to_vec(&json!([{
                    "sat_id": "XSKZ-5603-1870-9019-3066",
                    "norad_cat_id": 25544,
                    "name": "ISS (ZARYA)",
                    "status": "In Orbit",
                }]))
                .unwrap(),
            )
        } else {
            MockReply::ok(
                serde_json::to_vec(&json!([{
                    "uuid": "00000000-0000-4000-8000-000000000001",
                    "type": "Transmitter",
                    "status": "active",
                    "norad_cat_id": 25544,
                    "description": "FM",
                }]))
                .unwrap(),
            )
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
    let error = run_source(&pool, WorkerSource::Satnogs)
        .await
        .expect_err("the transmitters request has no budget");
    assert!(error.to_string().contains("budget"), "{error}");
    assert_eq!(mock.requests().len(), 1);
    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM satellites),
                (SELECT count(*) FROM satellite_transponders)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (0, 0), "no partial snapshot is written");
    let status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache
         WHERE source_key = 'SATNOGS' AND request_key = 'satnogs:transmitters'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "ERROR");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn uke_numbering_budget_exhaustion_on_second_category_writes_nothing(pool: PgPool) {
    let table = serde_json::to_vec(&json!({
        "recordsTotal": 1,
        "recordsFiltered": 1,
        "data": [{
            "id": "1",
            "scope": "12(5,7)",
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
    let error = run_source(&pool, WorkerSource::UkeNumbering)
        .await
        .expect_err("the second category has no budget");
    assert!(error.to_string().contains("budget"), "{error}");
    assert_eq!(mock.requests().len(), 1);
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM numbering_plans WHERE source = 'UKE_NUMBERING'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(rows, 0, "no partial snapshot is written");
    let status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache
         WHERE source_key = 'UKE_NUMBERING' AND request_key = 'uke_numbering:plmn'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "ERROR");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn snapshot_sources_skip_rewrite_when_content_hash_is_unchanged(pool: PgPool) {
    let body = Arc::new(Mutex::new(Vec::new()));
    let mock = MockHttp::start({
        let body = body.clone();
        move |_request| MockReply::ok(body.lock().unwrap().clone())
    })
    .await;

    // AllStar: 30 Polish nodes meets the minimum; same body on the second run.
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

    // PZK: 500 rows meets PRUNE_MIN_ROWS.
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
    let last_seen: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT last_seen FROM amateur_networks WHERE network_id = 'PZK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let unchanged = run_source(&pool, WorkerSource::Pzk).await.unwrap().unwrap();
    assert_eq!(unchanged.seen, 0);
    assert_eq!(unchanged.changed, 0);
    let last_seen_after: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT last_seen FROM amateur_networks WHERE network_id = 'PZK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(last_seen_after, last_seen, "identical hash skips rewrite");

    // BrandMeister: 1,000 talkgroups meets MIN_TALKGROUPS.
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
    let last_seen: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_seen FROM amateur_networks WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let unchanged = run_source(&pool, WorkerSource::BrandmeisterTalkgroups)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(unchanged.seen, 0);
    assert_eq!(unchanged.changed, 0);
    let last_seen_after: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_seen FROM amateur_networks WHERE network_id = 'BRANDMEISTER'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(last_seen_after, last_seen, "identical hash skips rewrite");

    // M17: 100 Polish reflectors meets MIN_REFLECTORS.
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
    let last_seen: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT last_seen FROM amateur_networks WHERE network_id = 'M17'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let unchanged = run_source(&pool, WorkerSource::M17).await.unwrap().unwrap();
    assert_eq!(unchanged.seen, 0);
    assert_eq!(unchanged.changed, 0);
    let last_seen_after: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT last_seen FROM amateur_networks WHERE network_id = 'M17'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(last_seen_after, last_seen, "identical hash skips rewrite");
}
