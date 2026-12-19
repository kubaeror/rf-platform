//! SSE alert stream and PostgreSQL NOTIFY listener tests.
//!
//! These tests need a live PostGIS database and Redis. Run them with:
//!
//! ```text
//! DATABASE_URL=postgres://rf:rf_dev_password@127.0.0.1:5432/rf_platform \
//! REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test events_stream -- --ignored
//! ```

mod common;

use std::time::Duration;

use axum::Extension;
use axum::Router;
use axum::http::header::{ACCEPT_ENCODING, CACHE_CONTROL, CONTENT_ENCODING, CONTENT_TYPE};
use axum::http::{HeaderName, Method, StatusCode};
use axum::response::Response;
use axum::routing::get;
use chrono::{DateTime, Utc};
use http_body_util::BodyExt;
use sqlx::postgres::PgListener;
use sqlx::{ConnectOptions, PgPool};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::oneshot;
use tokio::time::timeout;
use uuid::Uuid;

use api_server::events::{ALERT_EVENTS_CHANNEL, EventHub, spawn_alert_listener_with_ready};
use api_server::models::{AlertNotification, CurrentUser, Role};
use api_server::routes::events::{public_alert_event, stream_events};
use api_server::{AppState, app as build_app};

use common::{CookieJar, body_text, login_ok, request, seed_user, send, state};

const STREAM_URI: &str = "/api/v1/events/stream";
const IP_AUTH: &str = "203.0.113.240";
const IP_HEADERS: &str = "203.0.113.241";
const IP_STREAM: &str = "203.0.113.242";
const IP_LAGGED: &str = "203.0.113.243";

async fn login_as_user(
    pool: &PgPool,
    state: &AppState,
    app: &Router,
    ip: &str,
    username: &str,
    password: &str,
) -> (CookieJar, Uuid) {
    let id = seed_user(pool, username, password, Role::User, true).await;
    let mut jar = CookieJar::default();
    let response = login_ok(state, app, &mut jar, ip, username, password).await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "user login failed: {}",
        body_text(response).await
    );
    (jar, id)
}

fn sample_notification(user_id: Uuid) -> AlertNotification {
    AlertNotification {
        id: Uuid::new_v4(),
        user_id,
        watchdog_id: Uuid::new_v4(),
        event_type: "STATION_NEW".to_string(),
        entity_type: "STATION".to_string(),
        entity_id: "00000000-0000-0000-0000-0000000000aa".to_string(),
        status: "PENDING".to_string(),
        title: "Nowa stacja: TEST".to_string(),
        created_at: DateTime::parse_from_rfc3339("2026-12-18T01:02:03.123456+00:00")
            .expect("valid timestamp")
            .with_timezone(&Utc),
    }
}

async fn read_frame(body: &mut axum::body::Body) -> String {
    read_frame_timeout(body, Duration::from_secs(2)).await
}

async fn read_frame_timeout(body: &mut axum::body::Body, wait: Duration) -> String {
    let frame = timeout(wait, body.frame())
        .await
        .expect("SSE frame within timeout")
        .expect("stream has another frame")
        .expect("valid SSE frame");
    let data = frame.into_data().expect("SSE data frame");
    String::from_utf8(data.to_vec()).expect("UTF-8 SSE frame")
}

fn header<'a>(response: &'a Response, name: &HeaderName) -> Option<&'a str> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
}

#[test]
fn public_alert_event_filters_other_users_and_hides_private_fields() {
    let owner = Uuid::new_v4();
    let other = Uuid::new_v4();
    let notification = sample_notification(owner);

    assert!(
        public_alert_event(notification.clone(), other).is_none(),
        "another user's event must be filtered before serialization"
    );

    let public = public_alert_event(notification.clone(), owner).expect("owner event");
    assert_eq!(public.id, notification.id);
    assert_eq!(public.watchdog_id, notification.watchdog_id);
    assert_eq!(public.event_type, notification.event_type);
    assert_eq!(public.entity_type, notification.entity_type);
    assert_eq!(public.entity_id, notification.entity_id);
    assert_eq!(public.status, notification.status);
    assert_eq!(public.title, notification.title);
    assert_eq!(public.created_at, notification.created_at);

    let value = serde_json::to_value(&public).expect("serialize public alert");
    let object = value.as_object().expect("alert object");
    for forbidden in [
        "user_id",
        "endpoint",
        "target_endpoint",
        "payload",
        "body",
        "dedupe_key",
    ] {
        assert!(
            !object.contains_key(forbidden),
            "public SSE alert must not contain {forbidden}"
        );
    }
    assert_eq!(object.len(), 8);
}

#[tokio::test]
async fn graceful_serve_completes_with_open_sse_stream_after_hub_shutdown() {
    let state = AppState::for_test();
    let hub = state.events.clone();
    let user = CurrentUser {
        id: Uuid::new_v4(),
        username: "sse-serve-shutdown".to_string(),
        role: Role::User,
    };
    let router = Router::new()
        .route("/stream", get(stream_events))
        .layer(Extension(user))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test listener");
    let addr = listener.local_addr().expect("listener addr");
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let serve = tokio::spawn(async move {
        axum::serve(listener, router)
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx.await;
                hub.shutdown();
            })
            .await
            .expect("serve exits cleanly");
    });

    let mut client = tokio::net::TcpStream::connect(addr)
        .await
        .expect("connect SSE client");
    client
        .write_all(b"GET /stream HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .expect("write SSE request");
    let mut received = String::new();
    let mut buffer = [0u8; 4096];
    timeout(Duration::from_secs(2), async {
        while !received.contains("event: ready") {
            let read = client.read(&mut buffer).await.expect("read SSE bytes");
            assert!(read > 0, "stream closed before ready frame");
            received.push_str(&String::from_utf8_lossy(&buffer[..read]));
        }
    })
    .await
    .expect("open SSE stream must deliver ready frame");

    shutdown_tx.send(()).expect("trigger graceful shutdown");
    timeout(Duration::from_secs(2), serve)
        .await
        .expect("serve must finish once the open SSE stream is closed by hub shutdown")
        .expect("serve task join");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn stream_requires_auth(pool: PgPool) {
    let state = state(pool);
    let app = build_app(state);
    let jar = CookieJar::default();

    let response = timeout(
        Duration::from_secs(5),
        send(
            &app,
            request(Method::GET, STREAM_URI, IP_AUTH, &jar, false, None),
        ),
    )
    .await
    .expect("anonymous request must not hang");

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn stream_sets_sse_headers_and_sends_ready_without_compression(pool: PgPool) {
    let state = state(pool.clone());
    let app = build_app(state.clone());
    let (jar, _) = login_as_user(
        &pool,
        &state,
        &app,
        IP_HEADERS,
        "sse-headers-user",
        "sse headers password",
    )
    .await;

    let mut req = request(Method::GET, STREAM_URI, IP_HEADERS, &jar, false, None);
    req.headers_mut().insert(
        ACCEPT_ENCODING,
        "gzip, br".parse().expect("valid accept-encoding"),
    );

    let response = timeout(Duration::from_secs(5), send(&app, req))
        .await
        .expect("SSE handler must return headers without waiting for stream end");
    assert_eq!(response.status(), StatusCode::OK);

    let content_type = header(&response, &CONTENT_TYPE).unwrap_or_default();
    assert!(
        content_type.starts_with("text/event-stream"),
        "unexpected content-type: {content_type:?}"
    );
    assert_eq!(header(&response, &CACHE_CONTROL), Some("no-cache"));
    assert_eq!(
        header(&response, &HeaderName::from_static("x-accel-buffering")),
        Some("no")
    );
    assert!(
        header(&response, &CONTENT_ENCODING).is_none(),
        "text/event-stream must never be compressed or buffered"
    );

    let mut body = response.into_body();
    let ready = read_frame(&mut body).await;
    assert!(ready.contains("event: ready"), "ready frame: {ready:?}");
    assert!(
        ready.contains("data: {\"connected\":true}"),
        "ready frame: {ready:?}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn stream_filters_events_per_user(pool: PgPool) {
    let state = state(pool.clone());
    let app = build_app(state.clone());
    let (jar, user_id) = login_as_user(
        &pool,
        &state,
        &app,
        IP_STREAM,
        "sse-stream-user",
        "sse stream password",
    )
    .await;
    let other_id = Uuid::new_v4();

    let response = timeout(
        Duration::from_secs(5),
        send(
            &app,
            request(Method::GET, STREAM_URI, IP_STREAM, &jar, false, None),
        ),
    )
    .await
    .expect("SSE handler returns");
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body();
    let ready = read_frame(&mut body).await;
    assert!(ready.contains("event: ready"), "{ready:?}");

    let other = sample_notification(other_id);
    let mut mine = sample_notification(user_id);
    mine.id = Uuid::new_v4();
    mine.title = "Moja stacja".to_string();

    // The other user's event is skipped; the same user's event is serialized
    // without any private fields.
    state.events.publish(other);
    state.events.publish(mine.clone());
    let frame = read_frame(&mut body).await;
    assert!(frame.contains("event: alert"), "alert frame: {frame:?}");
    assert!(frame.contains("Moja stacja"), "alert frame: {frame:?}");
    let data_line = frame
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .expect("alert data line");
    let data: serde_json::Value = serde_json::from_str(data_line).expect("alert JSON");
    assert_eq!(data["id"], mine.id.to_string());
    assert_eq!(data["watchdog_id"], mine.watchdog_id.to_string());
    assert_eq!(data["event_type"], "STATION_NEW");
    assert_eq!(data["entity_type"], "STATION");
    assert_eq!(data["entity_id"], mine.entity_id);
    assert_eq!(data["status"], "PENDING");
    assert_eq!(data["title"], "Moja stacja");
    assert!(data.get("user_id").is_none());
    assert!(data.get("endpoint").is_none());
    assert!(data.get("payload").is_none());
    assert!(data.get("body").is_none());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn stream_emits_lagged_when_receiver_falls_behind(pool: PgPool) {
    let mut state = state(pool.clone());
    state.events = EventHub::new(1);
    let app = build_app(state.clone());
    let (jar, user_id) = login_as_user(
        &pool,
        &state,
        &app,
        IP_LAGGED,
        "sse-lagged-user",
        "sse lagged password",
    )
    .await;

    let response = timeout(
        Duration::from_secs(5),
        send(
            &app,
            request(Method::GET, STREAM_URI, IP_LAGGED, &jar, false, None),
        ),
    )
    .await
    .expect("SSE handler returns");
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body();
    let ready = read_frame(&mut body).await;
    assert!(ready.contains("event: ready"), "{ready:?}");

    // With a one-event buffer, two unconsumed events make the receiver lag.
    let first = sample_notification(user_id);
    let second = sample_notification(user_id);
    state.events.publish(first);
    state.events.publish(second.clone());
    let lagged = read_frame(&mut body).await;
    assert!(lagged.contains("event: lagged"), "lagged frame: {lagged:?}");
    assert!(lagged.contains("data: {}"), "lagged frame: {lagged:?}");
    let delivered = read_frame(&mut body).await;
    assert!(delivered.contains("event: alert"), "{delivered:?}");
    assert!(delivered.contains(&second.id.to_string()), "{delivered:?}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn listener_publishes_pg_notify_payloads_to_hub(pool: PgPool) {
    let hub = EventHub::new(16);
    let mut receiver = hub.subscribe();
    let database_url = pool.connect_options().to_url_lossy().to_string();
    let (ready_tx, ready_rx) = oneshot::channel();
    let task = spawn_alert_listener_with_ready(database_url, hub.clone(), Some(ready_tx));
    timeout(Duration::from_secs(5), ready_rx)
        .await
        .expect("listener readiness within 5s")
        .expect("listener ready signal");

    let expected = sample_notification(Uuid::new_v4());
    let payload = serde_json::to_string(&expected).expect("serialize notification");
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(ALERT_EVENTS_CHANNEL)
        .bind(&payload)
        .execute(&pool)
        .await
        .expect("send pg_notify");

    let received = timeout(Duration::from_secs(5), receiver.recv())
        .await
        .expect("listener must deliver notification within 5s")
        .expect("event hub open");
    assert_eq!(received, expected);
    task.abort();
    let _ = task.await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn listener_skips_malformed_payloads_and_keeps_valid_notifications(pool: PgPool) {
    let hub = EventHub::new(16);
    let mut receiver = hub.subscribe();
    let database_url = pool.connect_options().to_url_lossy().to_string();
    let (ready_tx, ready_rx) = oneshot::channel();
    let task = spawn_alert_listener_with_ready(database_url, hub.clone(), Some(ready_tx));
    timeout(Duration::from_secs(5), ready_rx)
        .await
        .expect("listener readiness within 5s")
        .expect("listener ready signal");

    // Error messages from serde may echo invalid values; the listener logs
    // only category/line/column and must not publish this malformed envelope.
    let malformed = "{\"id\":\"MALFORMED_SECRET_TITLE\",\"user_id\":7}";
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(ALERT_EVENTS_CHANNEL)
        .bind(malformed)
        .execute(&pool)
        .await
        .expect("send malformed pg_notify");

    let expected = sample_notification(Uuid::new_v4());
    let payload = serde_json::to_string(&expected).expect("serialize notification");
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(ALERT_EVENTS_CHANNEL)
        .bind(&payload)
        .execute(&pool)
        .await
        .expect("send valid pg_notify");

    let received = timeout(Duration::from_secs(5), receiver.recv())
        .await
        .expect("valid notification after malformed one")
        .expect("event hub open");
    assert_eq!(received, expected);
    task.abort();
    let _ = task.await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn alert_event_triggers_notify_safe_envelope_on_insert_and_status_update(pool: PgPool) {
    let mut listener = PgListener::connect_with(&pool)
        .await
        .expect("connect test listener");
    listener
        .listen(ALERT_EVENTS_CHANNEL)
        .await
        .expect("listen to alert channel");

    let user_id = seed_user(
        &pool,
        "sse-trigger-user",
        "sse trigger password",
        Role::User,
        true,
    )
    .await;
    let watchdog_id: Uuid = sqlx::query_scalar(
        "INSERT INTO watchdogs (
             user_id, name, channel_type, target_endpoint, teryt_code, event_types
         ) VALUES (
             $1, 'SSE trigger watchdog', 'DISCORD_WEBHOOK',
             'https://discord.com/api/webhooks/1/trigger-secret-token', '1465',
             ARRAY['STATION_NEW']
         )
         RETURNING id",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("insert watchdog");

    let created_at = DateTime::parse_from_rfc3339("2026-12-18T01:02:03.123456+00:00")
        .expect("valid timestamp")
        .with_timezone(&Utc);
    let entity_id = "00000000-0000-0000-0000-0000000000aa";
    let title = "Stacja testowa SSE";
    let alert_id: Uuid = sqlx::query_scalar(
        "INSERT INTO alert_events (
             watchdog_id, user_id, event_type, entity_type, entity_id, title,
             body, payload, dedupe_key, created_at
         ) VALUES (
             $1, $2, 'STATION_NEW', 'STATION', $3, $4,
             'BODY_SECRET_SENTINEL',
             '{\"endpoint\":\"https://discord.com/api/webhooks/secret\",\"payload\":\"PAYLOAD_SECRET_SENTINEL\"}'::jsonb,
             $5, $6
         )
         RETURNING id",
    )
    .bind(watchdog_id)
    .bind(user_id)
    .bind(entity_id)
    .bind(title)
    .bind("a".repeat(64))
    .bind(created_at)
    .fetch_one(&pool)
    .await
    .expect("insert alert event");

    let notification = timeout(Duration::from_secs(5), listener.recv())
        .await
        .expect("INSERT notification within 5s")
        .expect("notification receive");
    assert_eq!(notification.channel(), ALERT_EVENTS_CHANNEL);

    let raw: serde_json::Value =
        serde_json::from_str(notification.payload()).expect("NOTIFY payload is JSON");
    let object = raw.as_object().expect("NOTIFY payload object");
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec![
            "created_at",
            "entity_id",
            "entity_type",
            "event_type",
            "id",
            "status",
            "title",
            "user_id",
            "watchdog_id",
        ],
        "the trigger must publish only the small public alert envelope"
    );
    let payload_text = notification.payload();
    for secret in [
        "BODY_SECRET_SENTINEL",
        "PAYLOAD_SECRET_SENTINEL",
        "trigger-secret-token",
        "dedupe_key",
        "endpoint",
    ] {
        assert!(
            !payload_text.contains(secret),
            "NOTIFY payload must not contain {secret}: {payload_text}"
        );
    }
    assert!(!payload_text.contains(&"a".repeat(64)));

    let event: AlertNotification =
        serde_json::from_str(payload_text).expect("trigger payload parses as AlertNotification");
    assert_eq!(event.id, alert_id);
    assert_eq!(event.user_id, user_id);
    assert_eq!(event.watchdog_id, watchdog_id);
    assert_eq!(event.event_type, "STATION_NEW");
    assert_eq!(event.entity_type, "STATION");
    assert_eq!(event.entity_id, entity_id);
    assert_eq!(event.status, "PENDING");
    assert_eq!(event.title, title);
    assert_eq!(event.created_at, created_at);

    // Non-status updates must not fire the status-change trigger.
    sqlx::query(
        "UPDATE alert_events SET title = 'Zmieniony', attempts = attempts + 1 WHERE id = $1",
    )
    .bind(alert_id)
    .execute(&pool)
    .await
    .expect("update non-status columns");
    assert!(
        timeout(Duration::from_millis(300), listener.recv())
            .await
            .is_err(),
        "non-status UPDATE must not notify"
    );

    sqlx::query("UPDATE alert_events SET status = 'SENT' WHERE id = $1")
        .bind(alert_id)
        .execute(&pool)
        .await
        .expect("update alert status");
    let updated = timeout(Duration::from_secs(5), listener.recv())
        .await
        .expect("UPDATE OF status notification within 5s")
        .expect("notification receive");
    let event: AlertNotification = serde_json::from_str(updated.payload())
        .expect("status update payload parses as AlertNotification");
    assert_eq!(event.id, alert_id);
    assert_eq!(event.status, "SENT");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn alert_event_trigger_bounds_notify_payload(pool: PgPool) {
    let mut listener = PgListener::connect_with(&pool)
        .await
        .expect("connect test listener");
    listener
        .listen(ALERT_EVENTS_CHANNEL)
        .await
        .expect("listen to alert channel");

    let user_id = seed_user(
        &pool,
        "sse-bounds-user",
        "sse bounds password",
        Role::User,
        true,
    )
    .await;
    let watchdog_id: Uuid = sqlx::query_scalar(
        "INSERT INTO watchdogs (
             user_id, name, channel_type, target_endpoint, teryt_code, event_types
         ) VALUES (
             $1, 'SSE bounds watchdog', 'DISCORD_WEBHOOK',
             'https://discord.com/api/webhooks/1/bounds-secret-token', '1465',
             ARRAY['STATION_NEW']
         )
         RETURNING id",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("insert watchdog");

    // Control characters take the worst-case six-byte JSON escape each. The
    // untruncated title alone would exceed PostgreSQL's 8000-byte NOTIFY limit
    // and fail the insert, so this verifies the migration 0059 guard.
    let title = "\u{0001}".repeat(5000);
    let entity_id = "\u{0001}".repeat(300);
    let alert_id: Uuid = sqlx::query_scalar(
        "INSERT INTO alert_events (
             watchdog_id, user_id, event_type, entity_type, entity_id, title,
             body, dedupe_key
         ) VALUES (
             $1, $2, 'STATION_NEW', 'STATION', $3, $4,
             'bounded body', $5
         )
         RETURNING id",
    )
    .bind(watchdog_id)
    .bind(user_id)
    .bind(&entity_id)
    .bind(&title)
    .bind("b".repeat(64))
    .fetch_one(&pool)
    .await
    .expect("oversized alert event insert must succeed");

    let notification = timeout(Duration::from_secs(5), listener.recv())
        .await
        .expect("bounded INSERT notification within 5s")
        .expect("notification receive");
    assert_eq!(notification.channel(), ALERT_EVENTS_CHANNEL);
    let payload_text = notification.payload();
    assert!(
        payload_text.len() < 8000,
        "bounded NOTIFY payload must stay under 8 KB, got {} bytes",
        payload_text.len()
    );

    let raw: serde_json::Value =
        serde_json::from_str(payload_text).expect("NOTIFY payload is JSON");
    let expected_entity_id = "\u{0001}".repeat(128);
    let expected_title = "\u{0001}".repeat(512);
    assert_eq!(raw["entity_id"].as_str(), Some(expected_entity_id.as_str()));
    assert_eq!(raw["title"].as_str(), Some(expected_title.as_str()));

    let event: AlertNotification =
        serde_json::from_str(payload_text).expect("trigger payload parses as AlertNotification");
    assert_eq!(event.id, alert_id);
    assert_eq!(event.user_id, user_id);
    assert_eq!(event.watchdog_id, watchdog_id);
    assert_eq!(event.entity_id.chars().count(), 128);
    assert_eq!(event.entity_id, expected_entity_id);
    assert_eq!(event.title.chars().count(), 512);
    assert_eq!(event.title, expected_title);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn stream_sends_keepalive_comment_after_interval(pool: PgPool) {
    let state = state(pool.clone());
    let app = build_app(state.clone());
    let (jar, _) = login_as_user(
        &pool,
        &state,
        &app,
        "198.51.100.187",
        "sse-keepalive-user",
        "sse keepalive password",
    )
    .await;

    let response = timeout(
        Duration::from_secs(5),
        send(
            &app,
            request(Method::GET, STREAM_URI, "198.51.100.187", &jar, false, None),
        ),
    )
    .await
    .expect("SSE handler returns");
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body();
    let ready = read_frame(&mut body).await;
    assert!(ready.contains("event: ready"), "{ready:?}");

    let keepalive = read_frame_timeout(&mut body, Duration::from_secs(20)).await;
    assert!(
        keepalive.contains("keep-alive"),
        "expected keep-alive comment frame, got {keepalive:?}"
    );
}
