use std::sync::Arc;

use blob_store::ManualImportStore;
use chrono::Utc;
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::{WorkerSource, run_once};

#[allow(clippy::type_complexity)]
type MockResponse = (
    &'static str,
    Vec<(&'static str, &'static str)>,
    &'static [u8],
);

async fn mock_http(
    status: &'static str,
    headers: Vec<(&'static str, &'static str)>,
    body: &'static [u8],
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
        stream.write_all(body).await.unwrap();
    });
    format!("http://{address}/user.csv")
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
            stream.write_all(body).await.unwrap();
        }
    });
    format!("http://{address}/user.csv")
}

async fn set_source_url(pool: &PgPool, url: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = 0, daily_budget = 10
         WHERE key = 'RADIOID'",
    )
    .bind(url)
    .execute(pool)
    .await
    .unwrap();
}

const USERS: &[u8] = b"RADIO_ID,CALLSIGN,FIRST_NAME,LAST_NAME,CITY,STATE,COUNTRY\n\
1023007,VA3BOC,Hans,,Cornwall,Ontario,Canada\n\
1023008,VE3JMR,Mark,,Niagara Falls,Ontario,Canada\n";

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn radioid_run_downloads_and_upserts(pool: PgPool) {
    let captured = Arc::new(Mutex::new(None));
    let url = mock_http(
        "200 OK",
        vec![("Content-Type", "text/csv"), ("ETag", "\"v1\"")],
        USERS,
        captured,
    )
    .await;
    set_source_url(&pool, &url).await;

    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::RadioId)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 2);
    assert_eq!(stats.changed, 2);

    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM callsign_directory WHERE source = 'RADIOID'),
                (SELECT count(*) FROM worker_runs WHERE worker = 'radioid' AND status = 'OK')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (2, 1));
    let cache: String =
        sqlx::query_scalar("SELECT status FROM fetch_cache WHERE source_key = 'RADIOID'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache, "OK");
    let (heartbeat, last_success): (String, Option<chrono::DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, last_success_at FROM worker_heartbeats WHERE worker = 'radioid'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "OK");
    assert!(last_success.is_some());
    let run: String = sqlx::query_scalar(
        "SELECT status FROM worker_runs WHERE worker = 'radioid' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, "OK");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn radioid_304_does_not_rewrite_rows(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let url = mock_sequence(
        vec![
            (
                "200 OK",
                vec![
                    ("ETag", "\"v1\""),
                    ("Last-Modified", "Wed, 03 Dec 2026 10:00:00 GMT"),
                ],
                USERS,
            ),
            ("304 Not Modified", vec![], b""),
        ],
        captured.clone(),
    )
    .await;
    set_source_url(&pool, &url).await;
    let store = ManualImportStore::in_memory();
    run_once(&pool, &store, WorkerSource::RadioId)
        .await
        .unwrap()
        .unwrap();
    let first_success: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM worker_heartbeats WHERE worker = 'radioid'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(first_success.is_some());
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM callsign_directory")
        .fetch_one(&pool)
        .await
        .unwrap();

    let stats = run_once(&pool, &store, WorkerSource::RadioId)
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
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM callsign_directory")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after, before);
    let cache: String =
        sqlx::query_scalar("SELECT status FROM fetch_cache WHERE source_key = 'RADIOID'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache, "NOT_MODIFIED");
    let (status, second_success): (String, Option<chrono::DateTime<Utc>>) = sqlx::query_as(
        "SELECT status, last_success_at FROM worker_heartbeats WHERE worker = 'radioid'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "OK");
    assert!(second_success > first_success);
    let freshness: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'RADIOID'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(freshness > first_success);
    let run: String = sqlx::query_scalar(
        "SELECT status FROM worker_runs WHERE worker = 'radioid' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, "OK");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn radioid_429_sets_next_allowed_and_returns_error(pool: PgPool) {
    let captured = Arc::new(Mutex::new(None));
    let url = mock_http(
        "429 Too Many Requests",
        vec![("Retry-After", "60")],
        b"",
        captured,
    )
    .await;
    set_source_url(&pool, &url).await;
    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::RadioId)
        .await
        .expect_err("429 must fail the run");
    assert!(error.to_string().contains("rate"));

    let next_allowed: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT next_allowed_at FROM fetch_budget WHERE source_key = 'RADIOID'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(next_allowed.is_some_and(|value| value > Utc::now()));
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM callsign_directory")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
    let heartbeat: String =
        sqlx::query_scalar("SELECT status FROM worker_heartbeats WHERE worker = 'radioid'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(heartbeat, "FAILED");
    let run: String = sqlx::query_scalar(
        "SELECT status FROM worker_runs WHERE worker = 'radioid' ORDER BY id DESC LIMIT 1",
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
         WHERE key = 'RADIOID'",
    )
    .bind(format!("http://{address}/user.csv"))
    .execute(&pool)
    .await
    .unwrap();

    let store = ManualImportStore::in_memory();
    let stats = run_once(&pool, &store, WorkerSource::RadioId)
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
        "SELECT status, last_success_at FROM worker_heartbeats WHERE worker = 'radioid'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "SKIPPED");
    assert!(success.is_none());
    let last_error: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM worker_heartbeats WHERE worker = 'radioid'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(last_error.is_none(), "a budget skip is not an error");
    let (run, run_error): (String, Option<String>) = sqlx::query_as(
        "SELECT status, error FROM worker_runs WHERE worker = 'radioid' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, "SKIPPED");
    assert!(run_error.is_none(), "a budget skip records no run error");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn radioid_5xx_records_cache_error_and_fails(pool: PgPool) {
    let captured = Arc::new(Mutex::new(None));
    let url = mock_http("503 Service Unavailable", vec![], b"down", captured).await;
    set_source_url(&pool, &url).await;
    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::RadioId)
        .await
        .expect_err("5xx must fail the run");
    assert!(error.to_string().contains("HTTP 503"));
    let cache: String =
        sqlx::query_scalar("SELECT status FROM fetch_cache WHERE source_key = 'RADIOID'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache, "ERROR");
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM callsign_directory")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_error_does_not_persist_the_source_url(pool: PgPool) {
    sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = 'http://127.0.0.1:9/secret-token.csv',
             refresh_interval_secs = 0, daily_budget = 10
         WHERE key = 'RADIOID'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::RadioId)
        .await
        .expect_err("connection refused must fail");
    assert!(!error.to_string().contains("127.0.0.1"));
    assert!(!error.to_string().contains("secret-token"));

    let (heartbeat_error, freshness_error): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT (SELECT last_error FROM worker_heartbeats WHERE worker = 'radioid'),
                (SELECT last_error FROM source_freshness WHERE source_key = 'RADIOID')",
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
async fn invalid_200_records_cache_error_and_keeps_validators(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let url = mock_sequence(
        vec![
            ("200 OK", vec![("ETag", "\"v1\"")], USERS),
            ("200 OK", vec![("ETag", "\"v2\"")], b"RADIO_ID,CALLSIGN\n"),
        ],
        captured,
    )
    .await;
    set_source_url(&pool, &url).await;
    let store = ManualImportStore::in_memory();
    run_once(&pool, &store, WorkerSource::RadioId)
        .await
        .unwrap()
        .unwrap();
    let (first_etag, first_hash): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT etag, content_sha256 FROM fetch_cache WHERE source_key = 'RADIOID'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(first_etag.as_deref(), Some("\"v1\""));
    assert!(first_hash.is_some());

    let error = run_once(&pool, &store, WorkerSource::RadioId)
        .await
        .expect_err("a header-only 200 body must fail");
    assert!(error.to_string().contains("no valid callsign rows"));

    let cache: String =
        sqlx::query_scalar("SELECT status FROM fetch_cache WHERE source_key = 'RADIOID'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache, "ERROR");
    let (etag, hash): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT etag, content_sha256 FROM fetch_cache WHERE source_key = 'RADIOID'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(etag, first_etag, "failed 200 must keep the last good ETag");
    assert_eq!(hash, first_hash, "failed 200 must keep the last good hash");

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM callsign_directory")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 2, "the last good snapshot must survive");
    let (heartbeat, heartbeat_error): (String, Option<String>) =
        sqlx::query_as("SELECT status, last_error FROM worker_heartbeats WHERE worker = 'radioid'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(heartbeat, "FAILED");
    assert!(heartbeat_error.unwrap().contains("no valid callsign rows"));
    let (run, run_error): (String, Option<String>) = sqlx::query_as(
        "SELECT status, error FROM worker_runs WHERE worker = 'radioid' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, "FAILED");
    assert!(run_error.unwrap().contains("no valid callsign rows"));
}

const USERS_V2: &[u8] = b"RADIO_ID,CALLSIGN,FIRST_NAME,LAST_NAME,CITY,STATE,COUNTRY\n\
1023007,VA3BOC,Hans,Changed,Cornwall,Ontario,Canada\n\
1023008,VE3JMR,Mark,,Niagara Falls,Ontario,Canada\n";

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn radioid_identical_200_hash_skips_rewrite_and_changed_200_writes(pool: PgPool) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let url = mock_sequence(
        vec![
            (
                "200 OK",
                vec![
                    ("ETag", "\"v1\""),
                    ("Last-Modified", "Wed, 03 Dec 2026 10:00:00 GMT"),
                ],
                USERS,
            ),
            (
                "200 OK",
                vec![
                    ("ETag", "\"v2\""),
                    ("Last-Modified", "Thu, 04 Dec 2026 10:00:00 GMT"),
                ],
                USERS,
            ),
            (
                "200 OK",
                vec![
                    ("ETag", "\"v3\""),
                    ("Last-Modified", "Fri, 05 Dec 2026 10:00:00 GMT"),
                ],
                USERS_V2,
            ),
        ],
        captured.clone(),
    )
    .await;
    set_source_url(&pool, &url).await;
    let store = ManualImportStore::in_memory();
    let first = run_once(&pool, &store, WorkerSource::RadioId)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.seen, 2);
    let before: Vec<(i64, String, Option<String>, chrono::DateTime<Utc>)> = sqlx::query_as(
        "SELECT dmr_id, callsign, name, updated_at FROM callsign_directory
         WHERE source = 'RADIOID' ORDER BY dmr_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    let second = run_once(&pool, &store, WorkerSource::RadioId)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.seen, 0, "identical 200 body skips parse/upsert");
    assert_eq!(second.changed, 0);
    let after: Vec<(i64, String, Option<String>, chrono::DateTime<Utc>)> = sqlx::query_as(
        "SELECT dmr_id, callsign, name, updated_at FROM callsign_directory
         WHERE source = 'RADIOID' ORDER BY dmr_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(after, before, "identical 200 body does not rewrite rows");
    let cache: (String, Option<String>, Option<String>, Option<i32>) = sqlx::query_as(
        "SELECT status, etag, last_modified, length(content_sha256)::int
         FROM fetch_cache WHERE source_key = 'RADIOID'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cache.0, "NOT_MODIFIED");
    assert_eq!(cache.1.as_deref(), Some("\"v1\""));
    assert_eq!(cache.2.as_deref(), Some("Wed, 03 Dec 2026 10:00:00 GMT"));
    assert_eq!(cache.3, Some(64));

    let third = run_once(&pool, &store, WorkerSource::RadioId)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(third.seen, 2);
    assert_eq!(third.changed, 2);
    let name: Option<String> = sqlx::query_scalar(
        "SELECT name FROM callsign_directory WHERE source = 'RADIOID' AND dmr_id = 1023007",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(name.as_deref(), Some("Hans Changed"));
    let cache: (String, Option<String>) =
        sqlx::query_as("SELECT status, etag FROM fetch_cache WHERE source_key = 'RADIOID'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cache.0, "OK");
    assert_eq!(cache.1.as_deref(), Some("\"v3\""));
}
