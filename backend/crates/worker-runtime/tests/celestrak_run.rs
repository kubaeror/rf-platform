//! Database and mock-HTTP tests for the CelesTrak worker.
//!
//! Every test uses a local mock server; celestrak.org is never contacted. The
//! mock routes by the `GROUP` query parameter and can return a 403
//! "has not updated" body, 429, or 5xx between runs.

use std::collections::HashMap;
use std::sync::Arc;

use blob_store::ManualImportStore;
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::{WorkerSource, run_once};

const HEADER: &str = "OBJECT_NAME,OBJECT_ID,EPOCH,MEAN_MOTION,ECCENTRICITY,INCLINATION,RA_OF_ASC_NODE,ARG_OF_PERICENTER,MEAN_ANOMALY,EPHEMERIS_TYPE,CLASSIFICATION_TYPE,NORAD_CAT_ID,ELEMENT_SET_NO,REV_AT_EPOCH,BSTAR,MEAN_MOTION_DOT,MEAN_MOTION_DDOT\n";

const ISS: &str = "ISS (ZARYA),1998-067A,2026-12-03T14:29:06.088416,15.49700788,.0007407,51.6308,181.7467,91.4631,268.7206,0,U,25544,999,59801,.00012531,.00006631,0\n";
const AO7: &str = "OSCAR 7 (AO-7),1974-089B,2026-12-03T14:29:06.088416,12.53700825,.0012302,101.9858,352.4774,167.3652,351.4024,0,U,7530,999,38173,.000091417,-.00000032,0\n";
const SIX_DIGIT: &str = "SIDLOC PQ-06,2026-063A,2026-12-03T10:00:00.000000,15.1,.001,97.5,10.0,20.0,30.0,0,U,101400,999,100,.0001,.0000001,0\n";
const NOAA: &str = "NOAA 19,2009-005A,2026-12-03T14:29:06.088416,14.125,0.0001,99.1,10.0,20.0,30.0,0,U,33591,999,60000,.0001,.0000001,0\n";

#[derive(Clone)]
struct MockResponse {
    status: &'static str,
    body: Vec<u8>,
}

fn csv(rows: &[&str]) -> MockResponse {
    MockResponse {
        status: "200 OK",
        body: format!("{HEADER}{}", rows.join("")).into_bytes(),
    }
}

fn not_updated() -> MockResponse {
    MockResponse {
        status: "403 Forbidden",
        body: b"GP data has not updated since your last successful\ndownload of GROUP=active at 2026-12-04 02:11:13 UTC.\nData is updated once every 2 hours.\n".to_vec(),
    }
}

fn forbidden() -> MockResponse {
    MockResponse {
        status: "403 Forbidden",
        body: b"Forbidden".to_vec(),
    }
}

fn rate_limited() -> MockResponse {
    MockResponse {
        status: "429 Too Many Requests",
        body: Vec::new(),
    }
}

fn server_error() -> MockResponse {
    MockResponse {
        status: "500 Internal Server Error",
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
    async fn set(&self, group: &str, response: MockResponse) {
        self.responses
            .lock()
            .await
            .insert(group.to_string(), response);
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
                let group = request_group(&request);
                captured.lock().await.push(request);

                let response =
                    responses
                        .lock()
                        .await
                        .get(&group)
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

/// Extracts `active` from `GET /NORAD/elements/gp.php?GROUP=active&FORMAT=csv`.
fn request_group(request: &str) -> String {
    let path = request
        .lines()
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .nth(1)
        .unwrap_or_default();
    path.split('?')
        .nth(1)
        .unwrap_or_default()
        .split('&')
        .find_map(|pair| pair.strip_prefix("GROUP="))
        .unwrap_or_default()
        .to_string()
}

fn happy_responses() -> HashMap<String, MockResponse> {
    HashMap::from([
        ("active".to_string(), csv(&[ISS, AO7, SIX_DIGIT])),
        ("amateur".to_string(), csv(&[ISS, AO7])),
        ("weather".to_string(), csv(&[NOAA])),
        ("stations".to_string(), csv(&[ISS])),
    ])
}

async fn set_source(pool: &PgPool, base_url: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = 10
         WHERE key = 'CELESTRAK'",
    )
    .bind(format!(
        "{base_url}/NORAD/elements/gp.php?GROUP=active&FORMAT=csv"
    ))
    .execute(pool)
    .await
    .unwrap();
}

async fn satellite_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM satellites")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn celestrak_run_imports_omm_categories_and_six_digit_norad(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();

    let stats = run_once(&pool, &store, WorkerSource::Celestrak)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 4, "active union adds NOAA from weather");
    assert_eq!(stats.changed, 4);
    assert!(!stats.skipped);
    assert_eq!(satellite_count(&pool).await, 4);

    let iss: (
        String,
        Vec<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT name, categories, tle_line1, tle_source, tle_attribution
             FROM satellites WHERE norad_cat_id = 25544",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(iss.0, "ISS (ZARYA)");
    assert_eq!(
        iss.1,
        vec!["active", "amateur", "stations"],
        "group membership is unioned and sorted"
    );
    assert_eq!(iss.2, None, "CSV-only ingestion never invents TLE lines");
    assert_eq!(iss.3.as_deref(), Some("CELESTRAK"));
    assert_eq!(iss.4.as_deref(), Some("CelesTrak / Dr. T.S. Kelso"));

    let six: (Option<String>, Option<String>, serde_json::Value) = sqlx::query_as(
        "SELECT tle_line1, tle_line2, omm FROM satellites WHERE norad_cat_id = 101400",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(six.0, None);
    assert_eq!(six.1, None);
    assert_eq!(six.2["NORAD_CAT_ID"], 101_400);
    assert_eq!(six.2["OBJECT_ID"], "2026-063A");
    assert_eq!(six.2["MEAN_MOTION"], 15.1);

    let epoch: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT tle_epoch FROM satellites WHERE norad_cat_id = 25544")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(epoch.to_rfc3339(), "2026-12-03T14:29:06.088416+00:00");

    let budget: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'CELESTRAK'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        budget, 1,
        "one run-level reservation covers all four groups"
    );

    // Same bodies immediately: the SHA-256 + two-hour window marks every
    // group as not modified and does not rewrite rows.
    let second = run_once(&pool, &store, WorkerSource::Celestrak)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.seen, 0);
    assert_eq!(satellite_count(&pool).await, 4);
    let cache: Vec<String> = sqlx::query_scalar(
        "SELECT status FROM fetch_cache WHERE source_key = 'CELESTRAK' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cache, vec!["NOT_MODIFIED"; 4]);
    assert_eq!(server.requests().await.len(), 8, "two runs x four groups");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn celestrak_403_not_updated_is_a_skip_not_a_failure(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();

    run_once(&pool, &store, WorkerSource::Celestrak)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(satellite_count(&pool).await, 4);

    // A partially fresh snapshot: only active changed, the other groups report
    // the exact CelesTrak "has not updated" body. Existing categories must be
    // merged, not cleared.
    server
        .set(
            "active",
            csv(&[
                "ISS (ZARYA),1998-067A,2026-12-03T16:00:00.000000,15.49700788,.0007407,51.6308,181.7467,91.4631,268.7206,0,U,25544,999,59802,.00012531,.00006631,0\n",
                "NEW OBJECT,2026-999A,2026-12-03T16:00:00.000000,14.0,.001,98.0,10.0,20.0,30.0,0,U,101500,999,10,.0001,.0000001,0\n",
            ]),
        )
        .await;
    for group in ["amateur", "weather", "stations"] {
        server.set(group, not_updated()).await;
    }

    let stats = run_once(&pool, &store, WorkerSource::Celestrak)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 2, "the fresh active group is imported");
    assert_eq!(
        satellite_count(&pool).await,
        5,
        "one new object plus the four previous rows"
    );

    let categories: Vec<String> =
        sqlx::query_scalar("SELECT categories FROM satellites WHERE norad_cat_id = 25544")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        categories,
        vec!["active", "amateur", "stations"],
        "a partial refresh merges categories and keeps not-modified groups"
    );

    let status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache
         WHERE source_key = 'CELESTRAK' AND request_key = 'celestrak:amateur'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "NOT_MODIFIED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn celestrak_429_and_5xx_fail_without_writing_partial_snapshots(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();

    server.set("active", rate_limited()).await;
    let error = run_once(&pool, &store, WorkerSource::Celestrak)
        .await
        .expect_err("429 must fail the run");
    assert!(error.to_string().contains("429"), "{error}");
    assert_eq!(satellite_count(&pool).await, 0);
    let status: String = sqlx::query_scalar(
        "SELECT status FROM fetch_cache
         WHERE source_key = 'CELESTRAK' AND request_key = 'celestrak:active'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "RATE_LIMITED");

    // A server error must pause all requests for at least 15 minutes.
    sqlx::query("DELETE FROM fetch_cache WHERE source_key = 'CELESTRAK'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE fetch_budget SET next_allowed_at = NULL, last_request_at = NULL WHERE source_key = 'CELESTRAK'")
        .execute(&pool)
        .await
        .unwrap();
    server.set("active", server_error()).await;
    let error = run_once(&pool, &store, WorkerSource::Celestrak)
        .await
        .expect_err("5xx must fail the run");
    assert!(error.to_string().contains("500"), "{error}");
    assert_eq!(satellite_count(&pool).await, 0);
    let next: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_cache
         WHERE source_key = 'CELESTRAK' AND request_key = 'celestrak:active'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        next >= chrono::Utc::now() + chrono::Duration::minutes(14),
        "5xx pauses for at least 15 minutes, found {next}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn celestrak_non_not_updated_403_fails(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();

    server.set("active", forbidden()).await;
    let error = run_once(&pool, &store, WorkerSource::Celestrak)
        .await
        .expect_err("a generic 403 must fail");
    assert!(error.to_string().contains("403"), "{error}");
    assert_eq!(satellite_count(&pool).await, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn celestrak_complete_refresh_rebuilds_categories_exactly(pool: PgPool) {
    let server = mock_server(happy_responses()).await;
    set_source(&pool, &server.base_url).await;
    let store = ManualImportStore::in_memory();

    run_once(&pool, &store, WorkerSource::Celestrak)
        .await
        .unwrap()
        .unwrap();
    let before: Vec<String> =
        sqlx::query_scalar("SELECT categories FROM satellites WHERE norad_cat_id = 25544")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(before, vec!["active", "amateur", "stations"]);

    // Change every group body so all four are fresh, and drop ISS from amateur
    // and stations. A complete refresh must rebuild categories exactly.
    server.set("active", csv(&[ISS, AO7, NOAA])).await;
    server.set("amateur", csv(&[AO7])).await;
    server
        .set(
            "weather",
            csv(&["NOAA 19,2009-005A,2026-12-03T16:00:00.000000,14.125,0.0001,99.1,10.0,20.0,30.0,0,U,33591,999,60001,.0001,.0000001,0\n"]),
        )
        .await;
    server.set("stations", csv(&[AO7])).await;

    let stats = run_once(&pool, &store, WorkerSource::Celestrak)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 3);
    let after: Vec<String> =
        sqlx::query_scalar("SELECT categories FROM satellites WHERE norad_cat_id = 25544")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(after, vec!["active"]);
    let removed: Vec<String> =
        sqlx::query_scalar("SELECT categories FROM satellites WHERE norad_cat_id = 101400")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        removed,
        Vec::<String>::new(),
        "a row absent from the complete active snapshot loses stale categories"
    );
}
