//! API request log middleware, writer, pruner, and configuration tests.
//!
//! Run the DB-backed tests with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test request_log -- --ignored`

mod common;

use std::time::Duration;

use api_server::models::{RequestLogEntry, Role};
use api_server::request_log::{
    ApiRequestLogEntry, RequestLogHandle, normalize_query, normalize_route, prune_request_log_once,
    request_log_middleware, run_request_log_writer, shutdown_request_log_writer,
};
use api_server::{AppState, app};
use axum::Router;
use axum::body::Body;
use axum::http::header::{CONTENT_LENGTH, USER_AGENT};
use axum::http::{HeaderValue, Method, Request, StatusCode};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use chrono::{DateTime, Duration as ChronoDuration, TimeZone, Utc};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tokio::sync::mpsc;
use tower::ServiceExt;
use uuid::Uuid;

const IP_GET: &str = "203.0.113.211";
const IP_POST: &str = "203.0.113.212";
const IP_UNAUTH: &str = "203.0.113.213";
const IP_USER: &str = "203.0.113.214";
const IP_LOGIN: &str = "203.0.113.215";
const IP_FEED: &str = "203.0.113.216";

#[derive(Debug, sqlx::FromRow)]
struct LogRow {
    id: i64,
    created_at: DateTime<Utc>,
    user_id: Option<Uuid>,
    username: Option<String>,
    method: String,
    route: String,
    query: Option<String>,
    query_keys: Vec<String>,
    status: i16,
    duration_ms: i32,
    response_bytes: Option<i64>,
    source_ip: Option<String>,
    user_agent: Option<String>,
}

fn state_with_log(pool: PgPool, capacity: usize) -> (AppState, mpsc::Receiver<ApiRequestLogEntry>) {
    let mut state = common::state(pool);
    let (handle, rx) = RequestLogHandle::channel(capacity);
    state.request_log = handle;
    (state, rx)
}

fn spawn_writer(
    state: &AppState,
    rx: mpsc::Receiver<ApiRequestLogEntry>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(run_request_log_writer(
        state.db.clone(),
        rx,
        100,
        Duration::from_millis(20),
    ))
}

async fn fetch_rows(pool: &PgPool, route: &str) -> Vec<LogRow> {
    sqlx::query_as::<_, LogRow>(
        "SELECT id, created_at, user_id, username, method, route, query, query_keys,
                status, duration_ms, response_bytes, host(source_ip) AS source_ip,
                user_agent
         FROM api_request_log
         WHERE route = $1
         ORDER BY id ASC",
    )
    .bind(route)
    .fetch_all(pool)
    .await
    .expect("query request log rows")
}

async fn wait_for_route(pool: &PgPool, route: &str, count: usize) -> Vec<LogRow> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let rows = fetch_rows(pool, route).await;
        if rows.len() >= count {
            return rows;
        }
        if tokio::time::Instant::now() >= deadline {
            panic!(
                "timed out waiting for {count} request log row(s) on {route}; found {}",
                rows.len()
            );
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn wait_for_total(pool: &PgPool, count: i64) -> i64 {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let total: i64 = sqlx::query_scalar("SELECT count(*) FROM api_request_log")
            .fetch_one(pool)
            .await
            .expect("count request log rows");
        if total >= count {
            return total;
        }
        if tokio::time::Instant::now() >= deadline {
            panic!("timed out waiting for {count} request log rows; found {total}");
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn middleware_logs_authenticated_get_and_post_with_actor_and_query_redaction(pool: PgPool) {
    let (state, rx) = state_with_log(pool.clone(), 64);
    let app = app(state.clone());
    let _writer = spawn_writer(&state, rx);
    let (jar, admin_id) = common::login_as_admin(
        &pool,
        &state,
        &app,
        IP_GET,
        "log-admin",
        "log admin password",
    )
    .await;

    let mut get = common::request(
        Method::GET,
        "/api/v1/auth/me?token=TOPSECRETVALUE&password=hunter2&q=Warszawa&q=Krakow&api_key=SECRETKEY&limit=10",
        IP_GET,
        &jar,
        false,
        None,
    );
    get.headers_mut().insert(
        USER_AGENT,
        HeaderValue::from_static("request-log-agent/1.0"),
    );
    let response = common::send(&app, get).await;
    assert_eq!(response.status(), StatusCode::OK);

    let rows = wait_for_route(&pool, "/api/v1/auth/me", 1).await;
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.user_id, Some(admin_id));
    assert_eq!(row.username.as_deref(), Some("log-admin"));
    assert_eq!(row.method, "GET");
    assert_eq!(row.route, "/api/v1/auth/me");
    assert_eq!(
        row.query.as_deref(),
        Some(
            "token=[redacted]&password=[redacted]&q=Warszawa&q=Krakow&api_key=[redacted]&limit=10"
        )
    );
    assert_eq!(
        row.query_keys,
        vec!["api_key", "limit", "password", "q", "token"]
    );
    let serialized = format!("{row:?}");
    for forbidden in ["TOPSECRETVALUE", "hunter2", "SECRETKEY"] {
        assert!(
            !serialized.contains(forbidden),
            "request log row must not contain {forbidden}: {serialized}"
        );
    }
    assert_eq!(row.status, 200);
    assert!(row.duration_ms >= 0);
    assert!(row.response_bytes.is_none_or(|bytes| bytes >= 0));
    assert_eq!(row.source_ip.as_deref(), Some(IP_GET));
    assert_eq!(row.user_agent.as_deref(), Some("request-log-agent/1.0"));

    // Model prepared for Task 11 decodes the stored row with host(source_ip).
    let model = sqlx::query_as::<_, RequestLogEntry>(
        "SELECT id, created_at, user_id, username, method, route, query, query_keys,
                status, duration_ms, response_bytes, host(source_ip) AS source_ip,
                user_agent
         FROM api_request_log
         WHERE id = $1",
    )
    .bind(row.id)
    .fetch_one(&pool)
    .await
    .expect("RequestLogEntry model row");
    assert_eq!(model.route, "/api/v1/auth/me");
    assert_eq!(model.status, 200);
    assert_eq!(model.query_keys, row.query_keys);

    // POST through a protected CSRF route records the actor and never logs the
    // response body's raw feed token.
    let mut post = common::request(
        Method::POST,
        "/api/v1/watchdogs/feed-token",
        IP_POST,
        &jar,
        true,
        None,
    );
    post.headers_mut().insert(
        USER_AGENT,
        HeaderValue::from_static("request-log-agent/2.0"),
    );
    let response = common::send(&app, post).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = common::body_json(response).await;
    let raw_token = body["token"]
        .as_str()
        .expect("created feed token")
        .to_string();
    assert!(raw_token.starts_with("rfwf_"));

    let rows = wait_for_route(&pool, "/api/v1/watchdogs/feed-token", 1).await;
    let row = &rows[0];
    assert_eq!(row.user_id, Some(admin_id));
    assert_eq!(row.username.as_deref(), Some("log-admin"));
    assert_eq!(row.method, "POST");
    assert_eq!(row.status, 201);
    assert_eq!(row.query, None);
    assert!(row.query_keys.is_empty());
    assert_eq!(row.source_ip.as_deref(), Some(IP_POST));
    assert_eq!(row.user_agent.as_deref(), Some("request-log-agent/2.0"));
    assert!(
        !format!("{row:?}").contains(&raw_token),
        "response body token must never enter the request log"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn unauthenticated_protected_request_logs_401_without_actor(pool: PgPool) {
    let (state, rx) = state_with_log(pool.clone(), 16);
    let app = app(state.clone());
    let _writer = spawn_writer(&state, rx);

    let response = common::send(
        &app,
        common::request(
            Method::GET,
            "/api/v1/auth/me",
            IP_UNAUTH,
            &common::CookieJar::default(),
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let rows = wait_for_route(&pool, "/api/v1/auth/me", 1).await;
    let row = &rows[0];
    assert_eq!(row.user_id, None);
    assert_eq!(row.username, None);
    assert_eq!(row.method, "GET");
    assert_eq!(row.status, 401);
    assert_eq!(row.query, None);
    assert!(row.query_keys.is_empty());
    assert_eq!(row.source_ip.as_deref(), Some(IP_UNAUTH));
    assert!(row.duration_ms >= 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn non_admin_403_records_actor_and_forbidden_status(pool: PgPool) {
    let (state, rx) = state_with_log(pool.clone(), 16);
    let app = app(state.clone());
    let _writer = spawn_writer(&state, rx);

    let user_id = common::seed_user(
        &pool,
        "log-forbidden-user",
        "normal user password",
        Role::User,
        true,
    )
    .await;
    let mut jar = common::CookieJar::default();
    let login = common::login_ok(
        &state,
        &app,
        &mut jar,
        IP_USER,
        "log-forbidden-user",
        "normal user password",
    )
    .await;
    assert_eq!(login.status(), StatusCode::OK);

    let response = common::send(
        &app,
        common::request(
            Method::GET,
            "/api/v1/admin/audit",
            IP_USER,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let rows = wait_for_route(&pool, "/api/v1/admin/audit", 1).await;
    let row = &rows[0];
    assert_eq!(row.user_id, Some(user_id));
    assert_eq!(row.username.as_deref(), Some("log-forbidden-user"));
    assert_eq!(row.method, "GET");
    assert_eq!(row.status, 403);
    assert_eq!(row.source_ip.as_deref(), Some(IP_USER));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn feed_token_route_is_masked_and_query_secrets_are_redacted(pool: PgPool) {
    let (state, rx) = state_with_log(pool.clone(), 16);
    let app = app(state.clone());
    let _writer = spawn_writer(&state, rx);
    let raw_path_token = "rfwf_SUPER_SECRET_PATH_TOKEN";
    let raw_query_secret = "SUPER_SECRET_QUERY_VALUE";
    let uris = [
        format!(
            "/api/v1/feeds/watchdogs/{raw_path_token}.atom?token={raw_query_secret}&q=Warszawa"
        ),
        format!(
            "/api/v1/feeds/watchdogs/{raw_path_token}%2Eatom?token={raw_query_secret}&q=Warszawa"
        ),
        format!(
            "/api/v1/feeds/watchdogs/{raw_path_token}.a%74om?token={raw_query_secret}&q=Warszawa"
        ),
        format!(
            "/api/v1/feeds/watchdogs/%72fwf_SUPER_SECRET_PATH_TOKEN%2E%61tom?token={raw_query_secret}&q=Warszawa"
        ),
    ];

    for uri in &uris {
        let response = common::send(
            &app,
            common::request(
                Method::GET,
                uri,
                IP_FEED,
                &common::CookieJar::default(),
                false,
                None,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
    }

    let rows = wait_for_route(&pool, "/api/v1/feeds/watchdogs/[redacted].atom", uris.len()).await;
    assert_eq!(rows.len(), uris.len());
    for row in &rows {
        assert_eq!(row.method, "GET");
        assert_eq!(row.status, 404);
        assert_eq!(row.query.as_deref(), Some("token=[redacted]&q=Warszawa"));
        assert_eq!(row.query_keys, vec!["q", "token"]);
        let serialized = format!("{row:?}");
        assert!(!serialized.contains(raw_path_token));
        assert!(!serialized.contains(raw_query_secret));
        assert_eq!(row.source_ip.as_deref(), Some(IP_FEED));
    }

    // Nothing anywhere in the table contains either raw secret.
    let leaked: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM api_request_log
         WHERE route LIKE '%SUPER_SECRET%'
            OR route LIKE '%2Eatom%'
            OR query LIKE '%SUPER_SECRET%'
            OR coalesce(user_agent, '') LIKE '%SUPER_SECRET%'",
    )
    .fetch_one(&pool)
    .await
    .expect("secret leak check");
    assert_eq!(leaked, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn login_body_password_is_never_logged(pool: PgPool) {
    let (state, rx) = state_with_log(pool.clone(), 16);
    let app = app(state.clone());
    let _writer = spawn_writer(&state, rx);
    let password = "SuperSecretLoginPassword123";
    common::clear_rate_limit(&state, "login-log-user", IP_LOGIN).await;
    common::seed_user(&pool, "login-log-user", password, Role::User, true).await;

    let response = common::login(
        &app,
        &mut common::CookieJar::default(),
        IP_LOGIN,
        "login-log-user",
        password,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let rows = wait_for_route(&pool, "/api/v1/auth/login", 1).await;
    let row = &rows[0];
    assert_eq!(row.method, "POST");
    assert_eq!(row.status, 200);
    assert_eq!(row.username, None, "login body is not parsed into the log");
    assert_eq!(row.query, None);
    assert!(row.query_keys.is_empty());
    assert_eq!(row.source_ip.as_deref(), Some(IP_LOGIN));
    let serialized = format!("{row:?}");
    assert!(!serialized.contains(password));
    assert!(!serialized.contains("login-log-user"));
    assert!(!serialized.contains("password"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disabled_request_log_does_not_write(pool: PgPool) {
    let state = common::state(pool.clone());
    assert!(!state.request_log.enabled());
    let app = app(state.clone());

    let response = common::send(
        &app,
        Request::builder()
            .uri("/health")
            .body(Body::empty())
            .expect("health request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = common::send(
        &app,
        common::request(
            Method::GET,
            "/api/v1/auth/me",
            IP_UNAUTH,
            &common::CookieJar::default(),
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM api_request_log")
        .fetch_one(&pool)
        .await
        .expect("count request log rows");
    assert_eq!(count, 0);
    assert_eq!(state.request_log.dropped(), 0);
}

async fn insert_log_row(pool: &PgPool, created_at: DateTime<Utc>, route: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO api_request_log (created_at, method, route, status, duration_ms)
         VALUES ($1, 'GET', $2, 200, 0)
         RETURNING id",
    )
    .bind(created_at)
    .bind(route)
    .fetch_one(pool)
    .await
    .expect("insert request log row")
}

async fn row_exists(pool: &PgPool, id: i64) -> bool {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM api_request_log WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .expect("row existence query");
    count == 1
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pruner_removes_only_old_entries_and_clamps_retention(pool: PgPool) {
    let now = Utc
        .with_ymd_and_hms(2026, 12, 18, 12, 0, 0)
        .single()
        .expect("fixed now");

    let old_30 = insert_log_row(&pool, now - ChronoDuration::days(40), "/old-30").await;
    let boundary_30 = insert_log_row(&pool, now - ChronoDuration::days(30), "/boundary-30").await;
    let recent_30 = insert_log_row(&pool, now - ChronoDuration::days(1), "/recent-30").await;

    assert_eq!(
        prune_request_log_once(&pool, 30, now)
            .await
            .expect("prune 30"),
        1
    );
    assert!(!row_exists(&pool, old_30).await);
    assert!(row_exists(&pool, boundary_30).await);
    assert!(row_exists(&pool, recent_30).await);

    sqlx::query("DELETE FROM api_request_log")
        .execute(&pool)
        .await
        .expect("reset rows");
    // Retention below 1 clamps to 1 day.
    let old_2 = insert_log_row(&pool, now - ChronoDuration::days(2), "/old-2").await;
    let recent_12h = insert_log_row(&pool, now - ChronoDuration::hours(12), "/recent-12h").await;
    assert_eq!(
        prune_request_log_once(&pool, 0, now)
            .await
            .expect("prune clamp low"),
        1
    );
    assert!(!row_exists(&pool, old_2).await);
    assert!(row_exists(&pool, recent_12h).await);

    sqlx::query("DELETE FROM api_request_log")
        .execute(&pool)
        .await
        .expect("reset rows");
    // Retention above 365 clamps to 365 days: 400-day-old rows go, 200-day
    // rows stay.
    let old_400 = insert_log_row(&pool, now - ChronoDuration::days(400), "/old-400").await;
    let old_200 = insert_log_row(&pool, now - ChronoDuration::days(200), "/old-200").await;
    assert_eq!(
        prune_request_log_once(&pool, 999, now)
            .await
            .expect("prune clamp high"),
        1
    );
    assert!(!row_exists(&pool, old_400).await);
    assert!(row_exists(&pool, old_200).await);
}

fn sample_entry(route: &str, status: i16) -> ApiRequestLogEntry {
    ApiRequestLogEntry {
        created_at: Utc::now(),
        user_id: None,
        username: Some("writer-admin".to_string()),
        method: "GET".to_string(),
        route: route.to_string(),
        query: Some("q=Warszawa".to_string()),
        query_keys: vec!["q".to_string()],
        status,
        duration_ms: 17,
        response_bytes: Some(1234),
        source_ip: Some("203.0.113.55".parse().expect("test ip")),
        user_agent: Some("writer-agent/1.0".to_string()),
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn writer_flushes_pending_entry_on_interval(pool: PgPool) {
    let (tx, rx) = mpsc::channel(4);
    let task = tokio::spawn(run_request_log_writer(
        pool.clone(),
        rx,
        100,
        Duration::from_millis(30),
    ));

    tx.send(sample_entry("/api/v1/timed-flush", 201))
        .await
        .expect("send entry");
    let rows = wait_for_route(&pool, "/api/v1/timed-flush", 1).await;
    let row = &rows[0];
    assert!(row.created_at <= Utc::now());
    assert_eq!(row.username.as_deref(), Some("writer-admin"));
    assert_eq!(row.method, "GET");
    assert_eq!(row.query.as_deref(), Some("q=Warszawa"));
    assert_eq!(row.query_keys, vec!["q"]);
    assert_eq!(row.status, 201);
    assert_eq!(row.duration_ms, 17);
    assert_eq!(row.response_bytes, Some(1234));
    assert_eq!(row.source_ip.as_deref(), Some("203.0.113.55"));
    assert_eq!(row.user_agent.as_deref(), Some("writer-agent/1.0"));

    drop(tx);
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("writer exits on close")
        .expect("writer join");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn shutdown_writer_waits_for_final_batch_after_sender_close(pool: PgPool) {
    let (state, rx) = state_with_log(pool.clone(), 16);
    let handle = state.request_log.clone();
    let mut task = Some(tokio::spawn(run_request_log_writer(
        state.db.clone(),
        rx,
        100,
        Duration::from_secs(60),
    )));
    handle.try_record(sample_entry("/api/v1/shutdown-final-flush", 200));
    // Drop every sender clone so only channel closure can trigger the flush;
    // the 60 s interval is far beyond the shutdown bound used below.
    drop(handle);
    drop(state);

    let flushed = tokio::time::timeout(
        Duration::from_secs(2),
        shutdown_request_log_writer(&mut task, Duration::from_secs(3)),
    )
    .await
    .expect("shutdown wait must be bounded");
    assert!(
        flushed,
        "writer must exit cleanly after flushing final batch"
    );
    let rows = wait_for_route(&pool, "/api/v1/shutdown-final-flush", 1).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].status, 200);
    assert!(
        task.is_none(),
        "shutdown takes ownership of the join handle"
    );
}

#[tokio::test]
async fn shutdown_writer_aborts_a_hung_task_within_the_bound() {
    let mut task = Some(tokio::spawn(std::future::pending::<()>()));
    let started = std::time::Instant::now();
    let flushed = shutdown_request_log_writer(&mut task, Duration::from_millis(30)).await;
    elapsed_bound(&started);
    assert!(!flushed, "timed out writer must report failure");
    assert!(task.is_none());
}

fn elapsed_bound(started: &std::time::Instant) {
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_millis(20),
        "must wait for timeout: {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "abort must be bounded: {elapsed:?}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn writer_flushes_full_batch_and_final_partial_batch_on_close(pool: PgPool) {
    let (tx, rx) = mpsc::channel(16);
    let task = tokio::spawn(run_request_log_writer(
        pool.clone(),
        rx,
        2,
        Duration::from_secs(60),
    ));

    tx.send(sample_entry("/batch-one", 200))
        .await
        .expect("send first");
    tx.send(sample_entry("/batch-two", 201))
        .await
        .expect("send second");
    assert_eq!(
        wait_for_total(&pool, 2).await,
        2,
        "two pending entries must flush immediately when batch size is reached"
    );

    tx.send(sample_entry("/batch-three", 202))
        .await
        .expect("send third");
    drop(tx);
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("writer exits on close")
        .expect("writer join");
    assert_eq!(wait_for_total(&pool, 3).await, 3);
}

#[tokio::test]
async fn writer_db_error_does_not_hang_or_retry_loop_on_close() {
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(20))
        .connect_lazy("postgres://rf:bad@127.0.0.1:1/rf_platform")
        .expect("lazy unreachable pool");
    let (tx, rx) = mpsc::channel(4);
    let task = tokio::spawn(run_request_log_writer(
        pool,
        rx,
        1,
        Duration::from_millis(10),
    ));

    tx.send(sample_entry("/fail-one", 200))
        .await
        .expect("send first");
    tx.send(sample_entry("/fail-two", 200))
        .await
        .expect("send second");
    drop(tx);
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("writer must discard failed batch and exit, not retry forever")
        .expect("writer join");
}

#[tokio::test]
async fn middleware_full_queue_does_not_block_or_fail_request() {
    let mut state = AppState::for_test();
    let (handle, mut rx) = RequestLogHandle::channel(1);
    state.request_log = handle.clone();
    let app = app(state);

    let started = std::time::Instant::now();
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("first response");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(handle.dropped(), 0);

    let response = app
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("second response");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        handle.dropped(),
        1,
        "a full queue drops the second entry without failing the request"
    );
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "full queue must not block the request path"
    );

    let first = rx.try_recv().expect("first queued entry");
    assert_eq!(first.method, "GET");
    assert_eq!(first.route, "/health");
    assert_eq!(first.status, 200);
}

#[tokio::test]
async fn middleware_disabled_handle_never_records() {
    let state = AppState::for_test();
    let handle = state.request_log.clone();
    assert!(!handle.enabled());
    assert_eq!(handle.dropped(), 0);
    let app = app(state);
    let response = app
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(handle.dropped(), 0);
}

async fn content_length_handler() -> Response {
    let mut response = StatusCode::OK.into_response();
    response
        .headers_mut()
        .insert(CONTENT_LENGTH, HeaderValue::from_static("321"));
    response
}

#[tokio::test]
async fn middleware_records_content_length_route_normalization_and_truncated_ua() {
    let mut state = AppState::for_test();
    let (handle, mut rx) = RequestLogHandle::channel(4);
    state.request_log = handle;

    let long_ua = "a".repeat(400);
    let request = Request::builder()
        .method(Method::GET)
        .uri("/custom/42?token=TOPSECRETVALUE&q=Warszawa")
        .header("x-forwarded-for", "198.51.100.1, 203.0.113.77")
        .header(USER_AGENT, long_ua)
        .body(Body::empty())
        .expect("request");
    let response = Router::new()
        .route("/custom/{id}", get(content_length_handler))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            request_log_middleware,
        ))
        .oneshot(request)
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);

    let entry = tokio::time::timeout(Duration::from_secs(1), rx.recv())
        .await
        .expect("entry arrives")
        .expect("entry present");
    assert_eq!(entry.method, "GET");
    assert_eq!(entry.route, "/custom/:id");
    assert_eq!(entry.query.as_deref(), Some("token=[redacted]&q=Warszawa"));
    assert_eq!(entry.query_keys, vec!["q", "token"]);
    assert_eq!(entry.status, 200);
    assert_eq!(entry.response_bytes, Some(321));
    assert_eq!(entry.source_ip, Some("203.0.113.77".parse().expect("ip")));
    let ua = entry.user_agent.expect("ua");
    assert_eq!(ua.chars().count(), 300);
    assert!(ua.chars().all(|character| character == 'a'));
    assert!(!entry.query.as_deref().unwrap().contains("TOPSECRETVALUE"));
}

#[test]
fn normalization_helpers_are_reusable_from_integration_tests() {
    assert_eq!(
        normalize_route("/api/v1/bts/overrides/uke:0123456789abcdef"),
        "/api/v1/bts/overrides/:id"
    );
    assert_eq!(
        normalize_route("/api/v1/feeds/watchdogs/rfwf_token.atom"),
        "/api/v1/feeds/watchdogs/[redacted].atom"
    );
    assert_eq!(
        normalize_route("/api/v1/feeds/watchdogs/rfwf_token%2Eatom"),
        "/api/v1/feeds/watchdogs/[redacted].atom"
    );
    assert_eq!(
        normalize_route("/api/v1/feeds/watchdogs/rfwf_token.a%74om"),
        "/api/v1/feeds/watchdogs/[redacted].atom"
    );
    let (query, keys) = normalize_query(Some("token=secret&q=Warszawa"));
    assert_eq!(query.as_deref(), Some("token=[redacted]&q=Warszawa"));
    assert_eq!(keys, vec!["q", "token"]);
}
