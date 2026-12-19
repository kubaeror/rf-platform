//! Watchdog API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test watchdogs -- --ignored`

mod common;

use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use api_server::{AppState, Role, app};

use common::{CookieJar, body_json, login_as_admin, login_ok, request, seed_user, send, state};

const IP_AUTH: &str = "203.0.113.90";
const IP_CRUD: &str = "203.0.113.91";
const IP_FILTERS: &str = "203.0.113.92";
const IP_CHANNEL: &str = "203.0.113.93";
const IP_TARGETS: &str = "203.0.113.94";
const IP_ISOLATION: &str = "203.0.113.95";
const IP_MASKING: &str = "203.0.113.96";
const IP_EVENTS: &str = "203.0.113.97";
const IP_TEST_ALERT: &str = "203.0.113.98";
const IP_RATE_LIMIT: &str = "203.0.113.99";
const IP_LIMIT: &str = "203.0.113.100";
const IP_SCALARS: &str = "203.0.113.101";
const IP_ADMIN_ALERTS: &str = "203.0.113.102";
const IP_ADMIN_ALERTS_USER: &str = "203.0.113.103";
const IP_CREATE_LIMIT: &str = "203.0.113.104";
const IP_CREATE_LIMIT_TTL: &str = "203.0.113.105";
const IP_CSRF: &str = "203.0.113.106";
const IP_ADMIN_TEST: &str = "203.0.113.107";
const IP_LEGACY: &str = "203.0.113.108";
const IP_REDIS: &str = "203.0.113.109";
const IP_CONCURRENT: &str = "203.0.113.110";
const IP_BTS_EVENTS: &str = "203.0.113.121";
const IP_TARGET_TESTS: &str = "203.0.113.122";
const IP_SCHEDULE: &str = "203.0.113.123";

const DISCORD_WEBHOOK: &str =
    "https://discord.com/api/webhooks/123456789012345678/abcdefghijklmnopqrstuvwxyz_123456";
const TELEGRAM_CHAT: &str = "-1001234567890";

fn watchdog_body(name: &str) -> Value {
    json!({
        "name": name,
        "channel_type": "DISCORD_WEBHOOK",
        "target_endpoint": DISCORD_WEBHOOK,
        "center": {"lat": 52.2297, "lon": 21.0122},
        "radius_meters": 50_000,
        "teryt_code": null,
        "freq_min_hz": null,
        "freq_max_hz": null,
        "event_types": ["STATION_NEW", "REPEATER_STATUS"],
        "is_active": true
    })
}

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
        common::body_text(response).await
    );

    (jar, id)
}

/// Remove the per-user create limiter so a test can exercise the separate
/// 20-watchdog total limit without waiting an hour.
async fn clear_watchdog_create_rate_limit(state: &AppState, user_id: Uuid) {
    let mut connection = state.redis.get().await.expect("redis connection");
    let key = format!("watchdog:create:{user_id}");
    deadpool_redis::redis::cmd("DEL")
        .arg(key)
        .query_async::<i64>(&mut connection)
        .await
        .expect("delete watchdog create rate-limit key");
}

fn with_unreachable_redis(pool: PgPool) -> AppState {
    let mut state = state(pool);
    let mut redis_config = deadpool_redis::Config::from_url("redis://127.0.0.1:1");
    let mut pool_config = deadpool_redis::PoolConfig::new(1);
    pool_config.timeouts.wait = Some(Duration::from_millis(500));
    pool_config.timeouts.create = Some(Duration::from_millis(500));
    pool_config.timeouts.recycle = Some(Duration::from_millis(500));
    redis_config.pool = Some(pool_config);
    state.redis = redis_config
        .create_pool(Some(deadpool_redis::Runtime::Tokio1))
        .expect("unreachable redis pool");
    state
}

async fn test_alert_slot_exists(state: &AppState, watchdog_id: Uuid) -> bool {
    let mut connection = state.redis.get().await.expect("redis connection");
    deadpool_redis::redis::cmd("EXISTS")
        .arg(format!("watchdog:test:{watchdog_id}"))
        .query_async::<i64>(&mut connection)
        .await
        .expect("check test alert slot")
        == 1
}

async fn create_watchdog(app: &Router, jar: &CookieJar, ip: &str, body: Value) -> Response {
    send(
        app,
        request(Method::POST, "/api/v1/watchdogs", ip, jar, true, Some(body)),
    )
    .await
}

async fn create_ok(app: &Router, jar: &CookieJar, ip: &str, body: Value) -> Value {
    let response = create_watchdog(app, jar, ip, body).await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::CREATED, "create failed: {body}");

    body
}

async fn get_json(app: &Router, jar: &CookieJar, ip: &str, uri: &str) -> Value {
    let response = send(app, request(Method::GET, uri, ip, jar, false, None)).await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::OK, "GET {uri} failed: {body}");

    body
}

async fn patch_json(app: &Router, jar: &CookieJar, ip: &str, uri: &str, body: Value) -> Response {
    send(app, request(Method::PATCH, uri, ip, jar, true, Some(body))).await
}

fn items(body: &Value) -> &[Value] {
    body["items"].as_array().expect("items array")
}

fn item_named<'a>(body: &'a Value, name: &str) -> &'a Value {
    items(body)
        .iter()
        .find(|item| item["name"] == name)
        .unwrap_or_else(|| panic!("watchdog {name} not found in {body}"))
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn watchdog_routes_require_auth(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = CookieJar::default();
    let id = Uuid::new_v4();

    let requests = [
        (Method::GET, "/api/v1/watchdogs".to_string(), None),
        (
            Method::POST,
            "/api/v1/watchdogs".to_string(),
            Some(watchdog_body("unauth")),
        ),
        (
            Method::PATCH,
            format!("/api/v1/watchdogs/{id}"),
            Some(json!({"name": "unauth"})),
        ),
        (Method::DELETE, format!("/api/v1/watchdogs/{id}"), None),
        (Method::POST, format!("/api/v1/watchdogs/{id}/test"), None),
        (Method::GET, format!("/api/v1/watchdogs/{id}/events"), None),
        (Method::GET, "/api/v1/watchdogs/events".to_string(), None),
    ];

    for (method, uri, body) in requests {
        let response = send(&app, request(method, &uri, IP_AUTH, &jar, false, body)).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }

    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_AUTH,
        "watchdog-auth",
        "watchdog auth password",
    )
    .await;

    let response = send(
        &app,
        request(
            Method::POST,
            "/api/v1/watchdogs",
            IP_AUTH,
            &jar,
            false,
            Some(watchdog_body("no csrf")),
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::FORBIDDEN,
        "state-changing watchdog requests must require CSRF"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn create_list_update_delete_watchdog(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_CRUD,
        "watchdog-crud",
        "watchdog crud password",
    )
    .await;

    let empty = get_json(&app, &jar, IP_CRUD, "/api/v1/watchdogs").await;
    assert_eq!(empty["total"], 0);
    assert_eq!(empty["limit"], 50);
    assert_eq!(empty["offset"], 0);
    assert!(items(&empty).is_empty());

    let created = create_ok(&app, &jar, IP_CRUD, watchdog_body("Warszawa")).await;
    let id = created["id"].as_str().expect("id").to_string();
    assert_eq!(created["name"], "Warszawa");
    assert_eq!(created["channel_type"], "DISCORD_WEBHOOK");
    assert_eq!(created["target_endpoint"], DISCORD_WEBHOOK);
    assert_eq!(created["target_masked"], false);
    assert!((created["center"]["lat"].as_f64().expect("lat") - 52.2297).abs() < 1e-9);
    assert!((created["center"]["lon"].as_f64().expect("lon") - 21.0122).abs() < 1e-9);
    assert_eq!(created["radius_meters"], 50_000);
    assert_eq!(
        created["event_types"],
        json!(["STATION_NEW", "REPEATER_STATUS"])
    );
    assert_eq!(created["is_active"], true);
    assert!(created["station_id"].is_null());
    assert!(created["station_name"].is_null());
    assert!(created["bts_site_key"].is_null());
    assert!(created["bts_operator_key"].is_null());
    assert!(created["quiet_hours_start_min"].is_null());
    assert!(created["quiet_hours_end_min"].is_null());
    assert_eq!(created["quiet_hours_timezone"], "Europe/Warsaw");
    assert_eq!(created["digest_enabled"], false);
    assert_eq!(created["digest_hour"], 8);
    assert!(created["last_digest_at"].is_null());
    assert!(created["last_fired_at"].is_null());
    assert!(created["created_at"].is_string());
    assert!(created["updated_at"].is_string());

    let listed = get_json(&app, &jar, IP_CRUD, "/api/v1/watchdogs").await;
    assert_eq!(listed["total"], 1);
    assert_eq!(items(&listed)[0]["id"], id);
    assert_eq!(items(&listed)[0]["target_endpoint"], DISCORD_WEBHOOK);

    let response = patch_json(
        &app,
        &jar,
        IP_CRUD,
        &format!("/api/v1/watchdogs/{id}"),
        json!({
            "name": "  Nowa nazwa  ",
            "is_active": false,
            "center": null,
            "radius_meters": null,
            "teryt_code": "1465"
        }),
    )
    .await;
    let status = response.status();
    let updated = body_json(response).await;
    assert_eq!(status, StatusCode::OK, "patch failed: {updated}");
    assert_eq!(updated["name"], "Nowa nazwa");
    assert_eq!(updated["is_active"], false);
    assert!(updated["center"].is_null());
    assert!(updated["radius_meters"].is_null());
    assert_eq!(updated["teryt_code"], "1465");
    assert_eq!(updated["target_endpoint"], DISCORD_WEBHOOK);
    assert_eq!(
        updated["event_types"],
        json!(["STATION_NEW", "REPEATER_STATUS"])
    );

    let response = patch_json(
        &app,
        &jar,
        IP_CRUD,
        &format!("/api/v1/watchdogs/{id}"),
        json!({
            "teryt_code": null,
            "freq_min_hz": 145_000_000,
            "freq_max_hz": 146_000_000
        }),
    )
    .await;
    let status = response.status();
    let updated = body_json(response).await;
    assert_eq!(status, StatusCode::OK, "patch failed: {updated}");
    assert!(updated["teryt_code"].is_null());
    assert_eq!(updated["freq_min_hz"], 145_000_000);
    assert_eq!(updated["freq_max_hz"], 146_000_000);

    let response = patch_json(
        &app,
        &jar,
        IP_CRUD,
        &format!("/api/v1/watchdogs/{id}"),
        json!({
            "center": {"lat": 50.0614, "lon": 19.9366},
            "radius_meters": 1000
        }),
    )
    .await;
    let status = response.status();
    let updated = body_json(response).await;
    assert_eq!(status, StatusCode::OK, "patch failed: {updated}");
    assert!((updated["center"]["lat"].as_f64().expect("lat") - 50.0614).abs() < 1e-9);
    assert!((updated["center"]["lon"].as_f64().expect("lon") - 19.9366).abs() < 1e-9);
    assert_eq!(updated["radius_meters"], 1000);

    let response = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/v1/watchdogs/{id}"),
            IP_CRUD,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let listed = get_json(&app, &jar, IP_CRUD, "/api/v1/watchdogs").await;
    assert_eq!(listed["total"], 0);

    let response = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/v1/watchdogs/{id}"),
            IP_CRUD,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn watchdog_requires_at_least_one_target_filter(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_FILTERS,
        "watchdog-filters",
        "watchdog filters password",
    )
    .await;

    let mut no_filter = watchdog_body("no filter");
    no_filter["center"] = Value::Null;
    no_filter["radius_meters"] = Value::Null;
    no_filter["teryt_code"] = Value::Null;
    no_filter["freq_min_hz"] = Value::Null;
    no_filter["freq_max_hz"] = Value::Null;

    let response = create_watchdog(&app, &jar, IP_FILTERS, no_filter).await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "bad_request");

    let mut radius_only = watchdog_body("radius only");
    radius_only["center"] = Value::Null;
    radius_only["teryt_code"] = Value::Null;
    radius_only["freq_min_hz"] = Value::Null;
    radius_only["freq_max_hz"] = Value::Null;

    let response = create_watchdog(&app, &jar, IP_FILTERS, radius_only).await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "bad_request");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn watchdog_accepts_webpush_and_hides_endpoint(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_CHANNEL,
        "watchdog-webpush",
        "watchdog webpush password",
    )
    .await;

    // A supplied target endpoint is ignored and normalized to an empty string.
    let mut body = watchdog_body("webpush");
    body["channel_type"] = json!("WEBPUSH");
    body["target_endpoint"] = json!("https://push.example.test/subscription");

    let created = create_ok(&app, &jar, IP_CHANNEL, body).await;
    let id = created["id"].as_str().expect("id").to_string();
    assert_eq!(created["channel_type"], "WEBPUSH");
    assert!(created["target_endpoint"].is_null());
    assert_eq!(created["target_masked"], false);

    let stored: String = sqlx::query_scalar("SELECT target_endpoint FROM watchdogs WHERE id = $1")
        .bind(Uuid::parse_str(&id).expect("uuid"))
        .fetch_one(&state.db)
        .await
        .expect("stored watchdog");
    assert_eq!(
        stored, "",
        "WEBPUSH target_endpoint must be normalized to empty"
    );

    // Omitting target_endpoint is also valid for WEBPUSH.
    let mut omitted = watchdog_body("webpush omitted");
    omitted["channel_type"] = json!("WEBPUSH");
    omitted
        .as_object_mut()
        .expect("object")
        .remove("target_endpoint");
    let created_omitted = create_ok(&app, &jar, IP_CHANNEL, omitted).await;
    assert!(created_omitted["target_endpoint"].is_null());

    let response = patch_json(
        &app,
        &jar,
        IP_CHANNEL,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"name": "webpush renamed", "target_endpoint": "ignored"}),
    )
    .await;
    let status = response.status();
    let updated = body_json(response).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["name"], "webpush renamed");
    assert!(updated["target_endpoint"].is_null());

    let listed = get_json(&app, &jar, IP_CHANNEL, "/api/v1/watchdogs").await;
    let webpush_row = item_named(&listed, "webpush renamed");
    assert!(webpush_row["target_endpoint"].is_null());
    assert!(!listed.to_string().contains("push.example.test"));

    let mut unknown = watchdog_body("unknown channel");
    unknown["channel_type"] = json!("EMAIL");

    let response = create_watchdog(&app, &jar, IP_CHANNEL, unknown).await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "unprocessable");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn watchdog_rejects_invalid_discord_and_telegram_targets(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_TARGETS,
        "watchdog-targets",
        "watchdog targets password",
    )
    .await;

    for target in [
        "https://example.com/api/webhooks/123/token",
        "http://discord.com/api/webhooks/123/token",
        "https://discord.com/channels/123/456",
        "https://discord.com/api/webhooks/not-a-number/token",
        "https://discord.com/api/webhooks/123/",
        "https://discordapp.com/api/webhooks/123/token/extra",
        "",
    ] {
        let mut body = watchdog_body("bad discord");
        body["target_endpoint"] = json!(target);

        let response = create_watchdog(&app, &jar, IP_TARGETS, body).await;
        let status = response.status();
        let body = body_json(response).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{target:?}: {body}");
        assert_eq!(body["error"]["code"], "bad_request", "{target:?}");
    }

    for target in [
        "channel",
        "@bad-name",
        "@",
        "-",
        "12a",
        "https://t.me/channel",
    ] {
        let mut body = watchdog_body("bad telegram");
        body["channel_type"] = json!("TELEGRAM");
        body["target_endpoint"] = json!(target);

        let response = create_watchdog(&app, &jar, IP_TARGETS, body).await;
        let status = response.status();
        let body = body_json(response).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{target:?}: {body}");
        assert_eq!(body["error"]["code"], "bad_request", "{target:?}");
    }

    for target in [TELEGRAM_CHAT, "@channel_name"] {
        let mut body = watchdog_body(&format!("telegram {target}"));
        body["channel_type"] = json!("TELEGRAM");
        body["target_endpoint"] = json!(target);

        let created = create_ok(&app, &jar, IP_TARGETS, body).await;
        assert_eq!(created["channel_type"], "TELEGRAM");
        assert_eq!(created["target_endpoint"], target);
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn watchdog_validates_scalar_fields(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_SCALARS,
        "watchdog-scalars",
        "watchdog scalars password",
    )
    .await;

    let mut cases: Vec<(&str, Value)> = Vec::new();

    let mut body = watchdog_body("");
    cases.push(("empty name", body.clone()));
    body["name"] = json!("x".repeat(101));
    cases.push(("long name", body.clone()));

    let mut body = watchdog_body("bad radius");
    body["radius_meters"] = json!(99);
    cases.push(("radius too small", body.clone()));
    body["radius_meters"] = json!(500_001);
    cases.push(("radius too large", body.clone()));

    for teryt in ["1", "12345678", "12a4", "-12"] {
        let mut body = watchdog_body("bad teryt");
        body["teryt_code"] = json!(teryt);
        cases.push(("bad teryt", body));
    }

    for (min, max) in [
        (Some(0), None),
        (None, Some(0)),
        (Some(146_000_000), Some(145_000_000)),
    ] {
        let mut body = watchdog_body("bad frequencies");
        body["freq_min_hz"] = json!(min);
        body["freq_max_hz"] = json!(max);
        cases.push(("bad frequencies", body));
    }

    let mut body = watchdog_body("bad event type");
    body["event_types"] = json!(["STATION_NEW", "NOT_AN_EVENT"]);
    cases.push(("unknown event type", body));

    let mut body = watchdog_body("empty event types");
    body["event_types"] = json!([]);
    cases.push(("empty event types", body));

    for (lat, lon) in [(91.0, 21.0), (52.0, 181.0)] {
        let mut body = watchdog_body("bad center");
        body["center"] = json!({"lat": lat, "lon": lon});
        cases.push(("bad center", body));
    }

    for (label, body) in cases {
        let response = create_watchdog(&app, &jar, IP_SCALARS, body).await;
        let status = response.status();
        let body = body_json(response).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{label}: {body}");
        assert_eq!(body["error"]["code"], "bad_request", "{label}");
    }

    let created = create_ok(&app, &jar, IP_SCALARS, watchdog_body("patch empty events")).await;
    let id = created["id"].as_str().expect("id");
    let response = patch_json(
        &app,
        &jar,
        IP_SCALARS,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"event_types": []}),
    )
    .await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "bad_request");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn watchdog_accepts_bts_event_types(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_BTS_EVENTS,
        "watchdog-bts-events",
        "watchdog bts events password",
    )
    .await;

    // Area filter only: the default body has center + radius and no teryt or
    // frequency bounds.
    let mut body = watchdog_body("bts all");
    body["event_types"] = json!(["BTS_NEW", "BTS_CHANGED", "BTS_MATCH_CHANGED", "BTS_EXPIRED"]);

    let created = create_ok(&app, &jar, IP_BTS_EVENTS, body).await;
    assert_eq!(
        created["event_types"],
        json!(["BTS_NEW", "BTS_CHANGED", "BTS_MATCH_CHANGED", "BTS_EXPIRED"])
    );
    let id = created["id"].as_str().expect("id").to_string();

    let response = patch_json(
        &app,
        &jar,
        IP_BTS_EVENTS,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"event_types": ["BTS_MATCH_CHANGED", "BTS_EXPIRED"]}),
    )
    .await;
    let status = response.status();
    let updated = body_json(response).await;
    assert_eq!(status, StatusCode::OK, "patch failed: {updated}");
    assert_eq!(
        updated["event_types"],
        json!(["BTS_MATCH_CHANGED", "BTS_EXPIRED"])
    );

    let mut duplicate = watchdog_body("bts duplicates");
    duplicate["event_types"] = json!([
        "BTS_NEW",
        "BTS_CHANGED",
        "BTS_MATCH_CHANGED",
        "BTS_EXPIRED",
        "BTS_NEW"
    ]);
    let created = create_ok(&app, &jar, IP_BTS_EVENTS, duplicate).await;
    assert_eq!(
        created["event_types"],
        json!(["BTS_NEW", "BTS_CHANGED", "BTS_MATCH_CHANGED", "BTS_EXPIRED"]),
        "duplicate BTS event types must collapse while keeping the first order"
    );

    let mut unknown = watchdog_body("bts unknown");
    unknown["event_types"] = json!(["BTS_NEW", "NOT_AN_EVENT"]);
    let response = create_watchdog(&app, &jar, IP_BTS_EVENTS, unknown).await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "bad_request");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn user_cannot_read_or_modify_another_users_watchdog(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (owner_jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_ISOLATION,
        "watchdog-owner",
        "watchdog owner password",
    )
    .await;
    let (other_jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_ISOLATION,
        "watchdog-other",
        "watchdog other password",
    )
    .await;

    let created = create_ok(&app, &owner_jar, IP_ISOLATION, watchdog_body("owner")).await;
    let id = created["id"].as_str().expect("id").to_string();

    let other_list = get_json(&app, &other_jar, IP_ISOLATION, "/api/v1/watchdogs").await;
    assert_eq!(other_list["total"], 0);

    for response in [
        patch_json(
            &app,
            &other_jar,
            IP_ISOLATION,
            &format!("/api/v1/watchdogs/{id}"),
            json!({"name": "stolen"}),
        )
        .await,
        send(
            &app,
            request(
                Method::DELETE,
                &format!("/api/v1/watchdogs/{id}"),
                IP_ISOLATION,
                &other_jar,
                true,
                None,
            ),
        )
        .await,
        send(
            &app,
            request(
                Method::POST,
                &format!("/api/v1/watchdogs/{id}/test"),
                IP_ISOLATION,
                &other_jar,
                true,
                None,
            ),
        )
        .await,
        send(
            &app,
            request(
                Method::GET,
                &format!("/api/v1/watchdogs/{id}/events"),
                IP_ISOLATION,
                &other_jar,
                false,
                None,
            ),
        )
        .await,
    ] {
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    let owner_list = get_json(&app, &owner_jar, IP_ISOLATION, "/api/v1/watchdogs").await;
    assert_eq!(owner_list["total"], 1);
    assert_eq!(items(&owner_list)[0]["id"], id);
    assert_eq!(items(&owner_list)[0]["name"], "owner");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_watchdog_list_masks_other_users_endpoints(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (user_jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_MASKING,
        "watchdog-mask-user",
        "watchdog mask user password",
    )
    .await;
    let (admin_jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_MASKING,
        "watchdog-mask-admin",
        "watchdog mask admin password",
    )
    .await;

    let user_watchdog =
        create_ok(&app, &user_jar, IP_MASKING, watchdog_body("user watchdog")).await;
    let user_id = user_watchdog["id"].as_str().expect("id").to_string();

    let admin_list = get_json(&app, &admin_jar, IP_MASKING, "/api/v1/watchdogs?all=true").await;
    assert_eq!(admin_list["total"], 1);
    let masked = item_named(&admin_list, "user watchdog");
    assert_eq!(masked["id"], user_id);
    assert!(masked["target_endpoint"].is_null());
    assert_eq!(masked["target_masked"], true);
    assert!(
        !admin_list.to_string().contains(DISCORD_WEBHOOK),
        "admin list must not expose another user's endpoint"
    );

    let mut admin_body = watchdog_body("admin watchdog");
    admin_body["channel_type"] = json!("TELEGRAM");
    admin_body["target_endpoint"] = json!(TELEGRAM_CHAT);
    let admin_watchdog = create_ok(&app, &admin_jar, IP_MASKING, admin_body).await;

    let admin_list = get_json(&app, &admin_jar, IP_MASKING, "/api/v1/watchdogs?all=true").await;
    assert_eq!(admin_list["total"], 2);
    let own = item_named(&admin_list, "admin watchdog");
    assert_eq!(own["id"], admin_watchdog["id"]);
    assert_eq!(own["target_endpoint"], TELEGRAM_CHAT);
    assert_eq!(own["target_masked"], false);
    let masked = item_named(&admin_list, "user watchdog");
    assert!(masked["target_endpoint"].is_null());
    assert_eq!(masked["target_masked"], true);

    let response = patch_json(
        &app,
        &admin_jar,
        IP_MASKING,
        &format!("/api/v1/watchdogs/{user_id}"),
        json!({"name": "renamed by admin"}),
    )
    .await;
    let status = response.status();
    let patched = body_json(response).await;
    assert_eq!(status, StatusCode::OK, "{patched}");
    assert_eq!(patched["name"], "renamed by admin");
    assert!(patched["target_endpoint"].is_null());
    assert_eq!(patched["target_masked"], true);
    assert!(!patched.to_string().contains(DISCORD_WEBHOOK));

    let admin_own = get_json(&app, &admin_jar, IP_MASKING, "/api/v1/watchdogs").await;
    assert_eq!(admin_own["total"], 1);
    assert_eq!(items(&admin_own)[0]["name"], "admin watchdog");
    assert_eq!(items(&admin_own)[0]["target_endpoint"], TELEGRAM_CHAT);

    let user_all = get_json(&app, &user_jar, IP_MASKING, "/api/v1/watchdogs?all=true").await;
    assert_eq!(user_all["total"], 1, "?all=true is admin-only");
    assert_eq!(items(&user_all)[0]["id"], user_id);
    assert_eq!(items(&user_all)[0]["target_endpoint"], DISCORD_WEBHOOK);

    let response = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/v1/watchdogs/{user_id}"),
            IP_MASKING,
            &admin_jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::NO_CONTENT,
        "admins may delete another user's watchdog"
    );

    let user_list = get_json(&app, &user_jar, IP_MASKING, "/api/v1/watchdogs").await;
    assert_eq!(user_list["total"], 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn watchdog_events_are_owner_scoped(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (owner_jar, owner_id) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_EVENTS,
        "watchdog-events-owner",
        "watchdog events owner password",
    )
    .await;
    let (other_jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_EVENTS,
        "watchdog-events-other",
        "watchdog events other password",
    )
    .await;
    let (admin_jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_EVENTS,
        "watchdog-events-admin",
        "watchdog events admin password",
    )
    .await;

    let created = create_ok(&app, &owner_jar, IP_EVENTS, watchdog_body("events")).await;
    let id = created["id"].as_str().expect("id").to_string();

    let response = send(
        &app,
        request(
            Method::POST,
            &format!("/api/v1/watchdogs/{id}/test"),
            IP_EVENTS,
            &owner_jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);

    let events = get_json(
        &app,
        &owner_jar,
        IP_EVENTS,
        &format!("/api/v1/watchdogs/{id}/events"),
    )
    .await;
    assert_eq!(events["total"], 1);
    let event = &items(&events)[0];
    assert_eq!(event["watchdog_id"], id);
    assert_eq!(event["event_type"], "TEST");
    assert_eq!(event["entity_type"], "TEST");
    assert_eq!(event["entity_id"], id);
    assert_eq!(event["status"], "PENDING");
    assert_eq!(event["attempts"], 0);
    assert!(event["sent_at"].is_null());
    assert!(event["error"].is_null());
    assert!(
        event["title"]
            .as_str()
            .is_some_and(|title| !title.is_empty())
    );
    assert!(event["body"].as_str().is_some_and(|body| !body.is_empty()));
    assert!(event["created_at"].is_string());
    assert!(event.get("payload").is_none(), "payload must stay internal");
    assert!(
        event.get("dedupe_key").is_none(),
        "dedupe key must stay internal"
    );
    assert_eq!(event["user_id"], owner_id.to_string());

    let own_events = get_json(&app, &owner_jar, IP_EVENTS, "/api/v1/watchdogs/events").await;
    assert_eq!(own_events["total"], 1);
    assert_eq!(items(&own_events)[0]["id"], event["id"]);

    let paged = get_json(
        &app,
        &owner_jar,
        IP_EVENTS,
        "/api/v1/watchdogs/events?limit=1&offset=1",
    )
    .await;
    assert_eq!(paged["total"], 1);
    assert_eq!(paged["limit"], 1);
    assert_eq!(paged["offset"], 1);
    assert!(items(&paged).is_empty());

    let response = send(
        &app,
        request(
            Method::GET,
            &format!("/api/v1/watchdogs/{id}/events"),
            IP_EVENTS,
            &other_jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let other_events = get_json(&app, &other_jar, IP_EVENTS, "/api/v1/watchdogs/events").await;
    assert_eq!(other_events["total"], 0);

    let admin_events = get_json(
        &app,
        &admin_jar,
        IP_EVENTS,
        &format!("/api/v1/watchdogs/{id}/events"),
    )
    .await;
    assert_eq!(admin_events["total"], 1);

    let admin_own = get_json(&app, &admin_jar, IP_EVENTS, "/api/v1/watchdogs/events").await;
    assert_eq!(
        admin_own["total"], 0,
        "own events never include other users"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn test_alert_queues_one_pending_event(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, user_id) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_TEST_ALERT,
        "watchdog-test-alert",
        "watchdog test alert password",
    )
    .await;

    let created = create_ok(&app, &jar, IP_TEST_ALERT, watchdog_body("test alert")).await;
    let id = created["id"].as_str().expect("id").to_string();
    let watchdog_id = Uuid::parse_str(&id).expect("uuid");

    let response = send(
        &app,
        request(
            Method::POST,
            &format!("/api/v1/watchdogs/{id}/test"),
            IP_TEST_ALERT,
            &jar,
            true,
            None,
        ),
    )
    .await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    assert_eq!(body, json!({"queued": true}));

    let row: (
        String,
        String,
        String,
        String,
        String,
        i32,
        bool,
        Uuid,
        String,
        String,
    ) = sqlx::query_as(
        "SELECT event_type, entity_type, entity_id, status, dedupe_key, attempts, \
                    sent_at IS NULL, user_id, title, body \
             FROM alert_events WHERE watchdog_id = $1",
    )
    .bind(watchdog_id)
    .fetch_one(&state.db)
    .await
    .expect("queued alert event");

    assert_eq!(row.0, "TEST");
    assert_eq!(row.1, "TEST");
    assert_eq!(row.2, id);
    assert_eq!(row.3, "PENDING");
    assert_eq!(row.4.len(), 64);
    assert!(
        row.4.chars().all(|character| character.is_ascii_hexdigit()),
        "dedupe key must be sha256 hex"
    );
    assert_eq!(row.5, 0);
    assert!(row.6, "test alerts start unsent");
    assert_eq!(row.7, user_id);
    assert!(row.8.contains("Test"));
    assert!(row.9.contains("testowa"));

    let listed = get_json(&app, &jar, IP_TEST_ALERT, "/api/v1/watchdogs").await;
    assert!(
        items(&listed)[0]["last_fired_at"].is_null(),
        "queuing a test alert must not update last_fired_at"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn test_alert_is_rate_limited(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_RATE_LIMIT,
        "watchdog-rate-limit",
        "watchdog rate limit password",
    )
    .await;

    let first = create_ok(&app, &jar, IP_RATE_LIMIT, watchdog_body("rate one")).await;
    let first_id = first["id"].as_str().expect("id").to_string();
    let second = create_ok(&app, &jar, IP_RATE_LIMIT, watchdog_body("rate two")).await;
    let second_id = second["id"].as_str().expect("id").to_string();

    let response = send(
        &app,
        request(
            Method::POST,
            &format!("/api/v1/watchdogs/{first_id}/test"),
            IP_RATE_LIMIT,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);

    let response = send(
        &app,
        request(
            Method::POST,
            &format!("/api/v1/watchdogs/{first_id}/test"),
            IP_RATE_LIMIT,
            &jar,
            true,
            None,
        ),
    )
    .await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert_eq!(body["error"]["code"], "too_many_requests");

    let response = send(
        &app,
        request(
            Method::POST,
            &format!("/api/v1/watchdogs/{second_id}/test"),
            IP_RATE_LIMIT,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::ACCEPTED,
        "the rate limit is per watchdog"
    );

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM alert_events WHERE watchdog_id = $1")
        .bind(Uuid::parse_str(&first_id).expect("uuid"))
        .fetch_one(&state.db)
        .await
        .expect("event count");
    assert_eq!(count, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn watchdog_limit_is_twenty(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, user_id) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_LIMIT,
        "watchdog-limit",
        "watchdog limit password",
    )
    .await;
    let (other_jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_LIMIT,
        "watchdog-limit-other",
        "watchdog limit other password",
    )
    .await;

    for index in 0..10 {
        create_ok(
            &app,
            &jar,
            IP_LIMIT,
            watchdog_body(&format!("watchdog {index}")),
        )
        .await;
    }

    // The per-user create limiter is 10/hour; clear it to reach the separate
    // 20-watchdog total limit.
    clear_watchdog_create_rate_limit(&state, user_id).await;
    for index in 10..20 {
        create_ok(
            &app,
            &jar,
            IP_LIMIT,
            watchdog_body(&format!("watchdog {index}")),
        )
        .await;
    }

    clear_watchdog_create_rate_limit(&state, user_id).await;
    let response = create_watchdog(&app, &jar, IP_LIMIT, watchdog_body("too many")).await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "conflict");

    let listed = get_json(&app, &jar, IP_LIMIT, "/api/v1/watchdogs").await;
    assert_eq!(listed["total"], 20);

    create_ok(&app, &other_jar, IP_LIMIT, watchdog_body("other user")).await;

    let first_id = items(&listed)[0]["id"].as_str().expect("id").to_string();
    let response = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/v1/watchdogs/{first_id}"),
            IP_LIMIT,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    clear_watchdog_create_rate_limit(&state, user_id).await;
    create_ok(&app, &jar, IP_LIMIT, watchdog_body("after delete")).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn watchdog_create_is_rate_limited(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, user_id) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_CREATE_LIMIT,
        "watchdog-create-limit",
        "watchdog create limit password",
    )
    .await;
    clear_watchdog_create_rate_limit(&state, user_id).await;

    for index in 0..10 {
        create_ok(
            &app,
            &jar,
            IP_CREATE_LIMIT,
            watchdog_body(&format!("create limit {index}")),
        )
        .await;
    }

    let response = create_watchdog(
        &app,
        &jar,
        IP_CREATE_LIMIT,
        watchdog_body("create limit eleven"),
    )
    .await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert_eq!(body["error"]["code"], "too_many_requests");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("10"),
        "the rate-limit message should name the limit: {body}"
    );

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM watchdogs WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&state.db)
        .await
        .expect("watchdog count");
    assert_eq!(count, 10, "the rejected create must not insert a watchdog");

    // The limit is per user, not global.
    let (other_jar, other_id) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_CREATE_LIMIT,
        "watchdog-create-limit-other",
        "watchdog create limit other password",
    )
    .await;
    clear_watchdog_create_rate_limit(&state, other_id).await;
    create_ok(
        &app,
        &other_jar,
        IP_CREATE_LIMIT,
        watchdog_body("other user create"),
    )
    .await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn watchdog_create_rate_limit_repairs_a_key_without_ttl(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, user_id) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_CREATE_LIMIT_TTL,
        "watchdog-create-limit-ttl",
        "watchdog create limit ttl password",
    )
    .await;
    clear_watchdog_create_rate_limit(&state, user_id).await;

    let key = format!("watchdog:create:{user_id}");
    let mut connection = state.redis.get().await.expect("redis connection");
    deadpool_redis::redis::cmd("SET")
        .arg(&key)
        .arg(10)
        .query_async::<String>(&mut connection)
        .await
        .expect("seed a rate-limit key without a TTL");

    let ttl: i64 = deadpool_redis::redis::cmd("TTL")
        .arg(&key)
        .query_async(&mut connection)
        .await
        .expect("read the seeded TTL");
    assert_eq!(ttl, -1, "the seeded key must start without a TTL");

    let response = create_watchdog(
        &app,
        &jar,
        IP_CREATE_LIMIT_TTL,
        watchdog_body("create limit ttl"),
    )
    .await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert_eq!(body["error"]["code"], "too_many_requests");

    let ttl: i64 = deadpool_redis::redis::cmd("TTL")
        .arg(&key)
        .query_async(&mut connection)
        .await
        .expect("read the repaired TTL");
    assert!(
        ttl > 0 && ttl <= 60 * 60,
        "a rate-limited key without a TTL must be repaired, got {ttl}"
    );

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM watchdogs WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&state.db)
        .await
        .expect("watchdog count");
    assert_eq!(
        count, 0,
        "the rate-limited create must not insert a watchdog"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn watchdog_mutations_require_csrf(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_CSRF,
        "watchdog-csrf",
        "watchdog csrf password",
    )
    .await;

    let created = create_ok(&app, &jar, IP_CSRF, watchdog_body("csrf watchdog")).await;
    let id = created["id"].as_str().expect("id").to_string();
    let watchdog_id = Uuid::parse_str(&id).expect("uuid");

    let patch = send(
        &app,
        request(
            Method::PATCH,
            &format!("/api/v1/watchdogs/{id}"),
            IP_CSRF,
            &jar,
            false,
            Some(json!({"name": "without csrf"})),
        ),
    )
    .await;
    assert_eq!(patch.status(), StatusCode::FORBIDDEN);

    let delete = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/v1/watchdogs/{id}"),
            IP_CSRF,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(delete.status(), StatusCode::FORBIDDEN);

    let test = send(
        &app,
        request(
            Method::POST,
            &format!("/api/v1/watchdogs/{id}/test"),
            IP_CSRF,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(test.status(), StatusCode::FORBIDDEN);
    assert!(
        !test_alert_slot_exists(&state, watchdog_id).await,
        "a CSRF rejection must not consume the test-alert slot"
    );

    let listed = get_json(&app, &jar, IP_CSRF, "/api/v1/watchdogs").await;
    assert_eq!(listed["total"], 1);
    assert_eq!(items(&listed)[0]["name"], "csrf watchdog");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_can_queue_test_alert_for_another_users_watchdog(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (user_jar, owner_id) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_ADMIN_TEST,
        "watchdog-admin-test-owner",
        "watchdog admin test owner password",
    )
    .await;
    let (admin_jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN_TEST,
        "watchdog-admin-test-admin",
        "watchdog admin test admin password",
    )
    .await;

    let created = create_ok(
        &app,
        &user_jar,
        IP_ADMIN_TEST,
        watchdog_body("admin test alert"),
    )
    .await;
    let id = created["id"].as_str().expect("id").to_string();
    let watchdog_id = Uuid::parse_str(&id).expect("uuid");

    let response = send(
        &app,
        request(
            Method::POST,
            &format!("/api/v1/watchdogs/{id}/test"),
            IP_ADMIN_TEST,
            &admin_jar,
            true,
            None,
        ),
    )
    .await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    assert_eq!(body, json!({"queued": true}));

    let row: (Uuid, Uuid, String) =
        sqlx::query_as("SELECT user_id, watchdog_id, event_type FROM alert_events")
            .fetch_one(&state.db)
            .await
            .expect("admin test alert row");
    assert_eq!(row.0, owner_id);
    assert_eq!(row.1, watchdog_id);
    assert_eq!(row.2, "TEST");

    let admin_own = get_json(&app, &admin_jar, IP_ADMIN_TEST, "/api/v1/watchdogs/events").await;
    assert_eq!(admin_own["total"], 0, "the event belongs to the owner");

    let response = send(
        &app,
        request(
            Method::POST,
            &format!("/api/v1/watchdogs/{id}/test"),
            IP_ADMIN_TEST,
            &admin_jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::TOO_MANY_REQUESTS,
        "the test-alert limiter is per watchdog, even for admins"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn legacy_watchdog_without_owner_is_safe(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (user_jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_LEGACY,
        "watchdog-legacy-user",
        "watchdog legacy user password",
    )
    .await;
    let (admin_jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LEGACY,
        "watchdog-legacy-admin",
        "watchdog legacy admin password",
    )
    .await;

    let legacy_id: Uuid = sqlx::query_scalar(
        "INSERT INTO watchdogs
             (name, channel_type, target_endpoint, teryt_code, event_types, is_active)
         VALUES ('legacy watchdog', 'DISCORD_WEBHOOK', $1, '1465',
                 ARRAY['STATION_NEW'], true)
         RETURNING id",
    )
    .bind(DISCORD_WEBHOOK)
    .fetch_one(&state.db)
    .await
    .expect("legacy watchdog");
    let id = legacy_id.to_string();

    let user_list = get_json(&app, &user_jar, IP_LEGACY, "/api/v1/watchdogs").await;
    assert_eq!(user_list["total"], 0, "legacy rows have no owner");

    let response = send(
        &app,
        request(
            Method::GET,
            &format!("/api/v1/watchdogs/{id}/events"),
            IP_LEGACY,
            &user_jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let admin_list = get_json(&app, &admin_jar, IP_LEGACY, "/api/v1/watchdogs?all=true").await;
    assert_eq!(admin_list["total"], 1);
    let legacy = item_named(&admin_list, "legacy watchdog");
    assert_eq!(legacy["id"], id);
    assert!(legacy["target_endpoint"].is_null());
    assert_eq!(legacy["target_masked"], true);

    let events = get_json(
        &app,
        &admin_jar,
        IP_LEGACY,
        &format!("/api/v1/watchdogs/{id}/events"),
    )
    .await;
    assert_eq!(events["total"], 0);
    assert!(items(&events).is_empty());

    let response = send(
        &app,
        request(
            Method::POST,
            &format!("/api/v1/watchdogs/{id}/test"),
            IP_LEGACY,
            &admin_jar,
            true,
            None,
        ),
    )
    .await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "conflict");
    assert!(
        !test_alert_slot_exists(&state, legacy_id).await,
        "an ownerless watchdog must not consume the test-alert slot"
    );

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM alert_events")
        .fetch_one(&state.db)
        .await
        .expect("alert event count");
    assert_eq!(count, 0);

    let response = patch_json(
        &app,
        &admin_jar,
        IP_LEGACY,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"name": "legacy renamed"}),
    )
    .await;
    let status = response.status();
    let patched = body_json(response).await;
    assert_eq!(status, StatusCode::OK, "{patched}");
    assert_eq!(patched["name"], "legacy renamed");
    assert!(patched["target_endpoint"].is_null());
    assert_eq!(patched["target_masked"], true);

    let owner: Option<Uuid> = sqlx::query_scalar("SELECT user_id FROM watchdogs WHERE id = $1")
        .bind(legacy_id)
        .fetch_one(&state.db)
        .await
        .expect("legacy owner");
    assert!(
        owner.is_none(),
        "an admin edit must not claim the legacy row"
    );

    let response = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/v1/watchdogs/{id}"),
            IP_LEGACY,
            &admin_jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn test_alert_slot_is_released_when_insert_fails(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_TEST_ALERT,
        "watchdog-test-slot-release",
        "watchdog test slot release password",
    )
    .await;

    let created = create_ok(&app, &jar, IP_TEST_ALERT, watchdog_body("slot release")).await;
    let id = created["id"].as_str().expect("id").to_string();
    let watchdog_id = Uuid::parse_str(&id).expect("uuid");

    sqlx::query("DROP TABLE alert_events")
        .execute(&state.db)
        .await
        .expect("drop alert_events to force the insert failure");

    let response = send(
        &app,
        request(
            Method::POST,
            &format!("/api/v1/watchdogs/{id}/test"),
            IP_TEST_ALERT,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(
        !test_alert_slot_exists(&state, watchdog_id).await,
        "a failed insert must release the test-alert slot"
    );

    let response = send(
        &app,
        request(
            Method::POST,
            &format!("/api/v1/watchdogs/{id}/test"),
            IP_TEST_ALERT,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::INTERNAL_SERVER_ERROR,
        "the second attempt must reach the insert again instead of returning 429"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn watchdog_rate_limit_failure_returns_internal_error(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, user_id) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_REDIS,
        "watchdog-redis-down",
        "watchdog redis down password",
    )
    .await;

    let created = create_ok(&app, &jar, IP_REDIS, watchdog_body("redis down watchdog")).await;
    let id = created["id"].as_str().expect("id").to_string();
    let watchdog_id = Uuid::parse_str(&id).expect("uuid");

    let broken_state = with_unreachable_redis(state.db.clone());
    let broken_app = api_server::app(broken_state);

    let response = send(
        &broken_app,
        request(
            Method::POST,
            "/api/v1/watchdogs",
            IP_REDIS,
            &jar,
            true,
            Some(watchdog_body("must not be created")),
        ),
    )
    .await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(body["error"]["code"], "internal");

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM watchdogs WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&state.db)
        .await
        .expect("watchdog count");
    assert_eq!(count, 1, "the rejected create must not insert a watchdog");

    let response = send(
        &broken_app,
        request(
            Method::POST,
            &format!("/api/v1/watchdogs/{id}/test"),
            IP_REDIS,
            &jar,
            true,
            None,
        ),
    )
    .await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(body["error"]["code"], "internal");

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM alert_events WHERE watchdog_id = $1")
        .bind(watchdog_id)
        .fetch_one(&state.db)
        .await
        .expect("alert event count");
    assert_eq!(count, 0, "the rejected test alert must not be queued");
    assert!(!test_alert_slot_exists(&state, watchdog_id).await);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn concurrent_creates_cannot_exceed_the_watchdog_limit(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, user_id) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_CONCURRENT,
        "watchdog-concurrent",
        "watchdog concurrent password",
    )
    .await;

    for index in 0..10 {
        create_ok(
            &app,
            &jar,
            IP_CONCURRENT,
            watchdog_body(&format!("concurrent {index}")),
        )
        .await;
    }
    clear_watchdog_create_rate_limit(&state, user_id).await;
    for index in 10..19 {
        create_ok(
            &app,
            &jar,
            IP_CONCURRENT,
            watchdog_body(&format!("concurrent {index}")),
        )
        .await;
    }
    clear_watchdog_create_rate_limit(&state, user_id).await;

    let (first, second) = tokio::join!(
        create_watchdog(
            &app,
            &jar,
            IP_CONCURRENT,
            watchdog_body("concurrent final a")
        ),
        create_watchdog(
            &app,
            &jar,
            IP_CONCURRENT,
            watchdog_body("concurrent final b")
        )
    );
    let mut statuses = vec![first.status(), second.status()];
    statuses.sort_by_key(|status| status.as_u16());
    assert_eq!(
        statuses,
        vec![StatusCode::CREATED, StatusCode::CONFLICT],
        "the advisory lock must let exactly one of the two creates through"
    );

    let listed = get_json(&app, &jar, IP_CONCURRENT, "/api/v1/watchdogs").await;
    assert_eq!(listed["total"], 20);

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM watchdogs WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&state.db)
        .await
        .expect("watchdog count");
    assert_eq!(count, 20);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn watchdog_schedule_fields_persist_clear_and_validate(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_SCHEDULE,
        "watchdog-schedule",
        "watchdog schedule password",
    )
    .await;

    // Legacy payloads keep the documented schedule defaults.
    let legacy = create_ok(&app, &jar, IP_SCHEDULE, watchdog_body("legacy schedule")).await;
    assert!(legacy["quiet_hours_start_min"].is_null());
    assert!(legacy["quiet_hours_end_min"].is_null());
    assert_eq!(legacy["quiet_hours_timezone"], "Europe/Warsaw");
    assert_eq!(legacy["digest_enabled"], false);
    assert_eq!(legacy["digest_hour"], 8);
    assert!(legacy["last_digest_at"].is_null());

    let mut body = watchdog_body("scheduled watchdog");
    body["quiet_hours_start_min"] = json!(22 * 60);
    body["quiet_hours_end_min"] = json!(7 * 60);
    body["quiet_hours_timezone"] = json!("Europe/Warsaw");
    body["digest_enabled"] = json!(true);
    body["digest_hour"] = json!(6);
    let created = create_ok(&app, &jar, IP_SCHEDULE, body).await;
    assert_eq!(created["quiet_hours_start_min"], 1320);
    assert_eq!(created["quiet_hours_end_min"], 420);
    assert_eq!(created["quiet_hours_timezone"], "Europe/Warsaw");
    assert_eq!(created["digest_enabled"], true);
    assert_eq!(created["digest_hour"], 6);
    assert!(created["last_digest_at"].is_null());
    let id = created["id"].as_str().expect("id").to_string();

    let listed = get_json(&app, &jar, IP_SCHEDULE, "/api/v1/watchdogs").await;
    let row = item_named(&listed, "scheduled watchdog");
    assert_eq!(row["quiet_hours_start_min"], 1320);
    assert_eq!(row["quiet_hours_end_min"], 420);
    assert_eq!(row["digest_enabled"], true);
    assert_eq!(row["digest_hour"], 6);
    assert!(row["last_digest_at"].is_null());

    // Clearing both quiet bounds and changing the digest settings persists.
    let response = patch_json(
        &app,
        &jar,
        IP_SCHEDULE,
        &format!("/api/v1/watchdogs/{id}"),
        json!({
            "quiet_hours_start_min": null,
            "quiet_hours_end_min": null,
            "digest_enabled": false,
            "digest_hour": 9
        }),
    )
    .await;
    let status = response.status();
    let updated = body_json(response).await;
    assert_eq!(status, StatusCode::OK, "patch failed: {updated}");
    assert!(updated["quiet_hours_start_min"].is_null());
    assert!(updated["quiet_hours_end_min"].is_null());
    assert_eq!(updated["quiet_hours_timezone"], "Europe/Warsaw");
    assert_eq!(updated["digest_enabled"], false);
    assert_eq!(updated["digest_hour"], 9);
    assert!(updated["last_digest_at"].is_null());

    // Restore a quiet window, then verify clearing only one half is rejected.
    let response = patch_json(
        &app,
        &jar,
        IP_SCHEDULE,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"quiet_hours_start_min": 1320, "quiet_hours_end_min": 420}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = patch_json(
        &app,
        &jar,
        IP_SCHEDULE,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"quiet_hours_start_min": null}),
    )
    .await;
    let status = response.status();
    let error = body_json(response).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(error["error"]["code"], "bad_request");

    let mut invalid_cases: Vec<(&str, Value)> = Vec::new();
    let extra = |mutations: Value| {
        let mut body = watchdog_body("invalid schedule");
        for (key, value) in mutations.as_object().expect("mutations object") {
            body[key] = value.clone();
        }
        body
    };
    invalid_cases.push(("start only", extra(json!({"quiet_hours_start_min": 1320}))));
    invalid_cases.push(("end only", extra(json!({"quiet_hours_end_min": 420}))));
    invalid_cases.push((
        "same bounds",
        extra(json!({"quiet_hours_start_min": 420, "quiet_hours_end_min": 420})),
    ));
    invalid_cases.push((
        "start out of range",
        extra(json!({"quiet_hours_start_min": 1440, "quiet_hours_end_min": 420})),
    ));
    invalid_cases.push((
        "negative end",
        extra(json!({"quiet_hours_start_min": 1320, "quiet_hours_end_min": -1})),
    ));
    invalid_cases.push((
        "unsupported timezone",
        extra(json!({
            "quiet_hours_start_min": 1320,
            "quiet_hours_end_min": 420,
            "quiet_hours_timezone": "UTC"
        })),
    ));
    invalid_cases.push(("digest hour too low", extra(json!({"digest_hour": -1}))));
    invalid_cases.push(("digest hour too high", extra(json!({"digest_hour": 24}))));

    for (label, body) in invalid_cases {
        let response = create_watchdog(&app, &jar, IP_SCHEDULE, body).await;
        let status = response.status();
        let error = body_json(response).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{label}: {error}");
        assert_eq!(error["error"]["code"], "bad_request", "{label}");
    }

    let response = patch_json(
        &app,
        &jar,
        IP_SCHEDULE,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"quiet_hours_timezone": "UTC"}),
    )
    .await;
    let status = response.status();
    let error = body_json(response).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(error["error"]["code"], "bad_request");

    let response = patch_json(
        &app,
        &jar,
        IP_SCHEDULE,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"digest_hour": 24}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn watchdog_schedule_constraints_reject_invalid_rows(pool: PgPool) {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO watchdogs \
             (name, channel_type, target_endpoint, freq_min_hz, event_types) \
         VALUES ('Legacy schedule', 'DISCORD_WEBHOOK', \
                 'https://discord.com/api/webhooks/1/token', 145000000, \
                 ARRAY['STATION_NEW']) \
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("legacy watchdog row is inserted with schedule defaults");

    #[derive(sqlx::FromRow)]
    struct ScheduleDefaults {
        quiet_hours_start_min: Option<i16>,
        quiet_hours_end_min: Option<i16>,
        quiet_hours_timezone: String,
        digest_enabled: bool,
        digest_hour: i16,
        last_digest_at: Option<chrono::DateTime<chrono::Utc>>,
    }

    let defaults: ScheduleDefaults = sqlx::query_as(
        "SELECT quiet_hours_start_min, quiet_hours_end_min, quiet_hours_timezone, \
                digest_enabled, digest_hour, last_digest_at \
         FROM watchdogs WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .expect("schedule defaults are loaded");
    assert_eq!(defaults.quiet_hours_start_min, None);
    assert_eq!(defaults.quiet_hours_end_min, None);
    assert_eq!(defaults.quiet_hours_timezone, "Europe/Warsaw");
    assert!(!defaults.digest_enabled);
    assert_eq!(defaults.digest_hour, 8);
    assert!(defaults.last_digest_at.is_none());

    let invalid_updates = [
        (
            "UPDATE watchdogs SET quiet_hours_start_min = 1320 WHERE id = $1",
            "watchdogs_quiet_pair_chk",
        ),
        (
            "UPDATE watchdogs SET quiet_hours_start_min = 1440, quiet_hours_end_min = 420 \
             WHERE id = $1",
            "watchdogs_quiet_range_chk",
        ),
        (
            "UPDATE watchdogs SET quiet_hours_start_min = 420, quiet_hours_end_min = 420 \
             WHERE id = $1",
            "watchdogs_quiet_diff_chk",
        ),
        (
            "UPDATE watchdogs SET quiet_hours_timezone = 'UTC' WHERE id = $1",
            "watchdogs_quiet_tz_chk",
        ),
        (
            "UPDATE watchdogs SET digest_hour = 24 WHERE id = $1",
            "watchdogs_digest_hour_chk",
        ),
    ];

    for (sql, constraint) in invalid_updates {
        let error = sqlx::query(sql)
            .bind(id)
            .execute(&pool)
            .await
            .expect_err("invalid schedule row must violate a check constraint");
        let message = error.to_string();
        assert!(
            message.contains(constraint),
            "expected {constraint} violation, got: {message}"
        );
    }

    // A valid wrap-around window and timezone still update normally.
    sqlx::query(
        "UPDATE watchdogs \
         SET quiet_hours_start_min = 1320, quiet_hours_end_min = 420, \
             quiet_hours_timezone = 'Europe/Warsaw', digest_enabled = true, digest_hour = 23 \
         WHERE id = $1",
    )
    .bind(id)
    .execute(&pool)
    .await
    .expect("valid schedule update succeeds");
}

async fn seed_watchdog_station(
    pool: &PgPool,
    station_name: Option<&str>,
    callsign: Option<&str>,
) -> Uuid {
    let key = Uuid::new_v4().simple().to_string().repeat(2);
    sqlx::query_scalar(
        "INSERT INTO stations
             (business_key, source_type, station_name, station_kind, callsign,
              location_precision, row_hash)
         VALUES ($1, 'TEST', $2, 'FB', $3, 'UNKNOWN', $1)
         RETURNING id",
    )
    .bind(&key)
    .bind(station_name)
    .bind(callsign)
    .fetch_one(pool)
    .await
    .expect("station fixture is inserted")
}

async fn seed_watchdog_bts_site(pool: &PgPool, site_key: &str, operator_key: &str) {
    sqlx::query(
        "INSERT INTO bts_sites
             (site_key, operator_key, location_precision, match_state, confidence,
              refreshed_at)
         VALUES ($1, $2, 'UKE_PERMIT', 'UKE_ONLY', 100, now())",
    )
    .bind(site_key)
    .bind(operator_key)
    .execute(pool)
    .await
    .expect("bts site fixture is inserted");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn watchdog_station_and_bts_targets_return_labels(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_TARGET_TESTS,
        "watchdog-target-labels",
        "watchdog target labels password",
    )
    .await;

    let station = seed_watchdog_station(&state.db, Some("Stacja Testowa"), None).await;
    let callsign_station = seed_watchdog_station(&state.db, None, Some("SP5ABC")).await;
    let site_key = "uke:0123456789abcdef";
    seed_watchdog_bts_site(&state.db, site_key, "orange").await;

    let mut body = watchdog_body("station target");
    body["center"] = Value::Null;
    body["radius_meters"] = Value::Null;
    body["teryt_code"] = Value::Null;
    body["freq_min_hz"] = Value::Null;
    body["freq_max_hz"] = Value::Null;
    body["station_id"] = json!(station);

    let created = create_ok(&app, &jar, IP_TARGET_TESTS, body).await;
    let id = created["id"].as_str().expect("id").to_string();
    assert_eq!(created["station_id"], station.to_string());
    assert_eq!(created["station_name"], "Stacja Testowa");
    assert!(created["bts_site_key"].is_null());
    assert!(created["bts_operator_key"].is_null());

    let response = patch_json(
        &app,
        &jar,
        IP_TARGET_TESTS,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"station_id": callsign_station}),
    )
    .await;
    let status = response.status();
    let patched = body_json(response).await;
    assert_eq!(status, StatusCode::OK, "patch failed: {patched}");
    assert_eq!(patched["station_id"], callsign_station.to_string());
    assert_eq!(
        patched["station_name"], "SP5ABC",
        "station_name must fall back to callsign"
    );

    let response = patch_json(
        &app,
        &jar,
        IP_TARGET_TESTS,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"station_id": null, "bts_site_key": format!("  {site_key}  ")}),
    )
    .await;
    let status = response.status();
    let patched = body_json(response).await;
    assert_eq!(status, StatusCode::OK, "patch failed: {patched}");
    assert!(patched["station_id"].is_null());
    assert!(patched["station_name"].is_null());
    assert_eq!(patched["bts_site_key"], site_key);
    assert_eq!(patched["bts_operator_key"], "orange");

    let listed = get_json(&app, &jar, IP_TARGET_TESTS, "/api/v1/watchdogs").await;
    assert_eq!(listed["total"], 1);
    let row = &items(&listed)[0];
    assert_eq!(row["bts_site_key"], site_key);
    assert_eq!(row["bts_operator_key"], "orange");

    let mut combined = watchdog_body("station and bts");
    combined["station_id"] = json!(station);
    combined["bts_site_key"] = json!(site_key);
    let combined = create_ok(&app, &jar, IP_TARGET_TESTS, combined).await;
    assert_eq!(combined["station_id"], station.to_string());
    assert_eq!(combined["station_name"], "Stacja Testowa");
    assert_eq!(combined["bts_site_key"], site_key);
    assert_eq!(combined["bts_operator_key"], "orange");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn watchdog_target_validation_rejects_unknown_and_malformed_targets(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_TARGET_TESTS,
        "watchdog-target-validation",
        "watchdog target validation password",
    )
    .await;

    let mut unknown_station = watchdog_body("unknown station");
    unknown_station["station_id"] = json!(Uuid::new_v4());
    let response = create_watchdog(&app, &jar, IP_TARGET_TESTS, unknown_station).await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "station_not_found");

    let mut unknown_bts = watchdog_body("unknown bts");
    unknown_bts["bts_site_key"] = json!("uke:0123456789abcdef");
    let response = create_watchdog(&app, &jar, IP_TARGET_TESTS, unknown_bts).await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "bts_site_not_found");

    for site_key in [
        "",
        "   ",
        "uke:0123456789abcde",
        "uke:0123456789abcdef0",
        "uke:0123456789ABCDEF",
        "uke:zzzzzzzzzzzzzzzz",
        "cell:",
        "cell:-1",
        "cell:12a",
        "site:123",
    ] {
        let mut malformed = watchdog_body("malformed bts");
        malformed["bts_site_key"] = json!(site_key);
        let response = create_watchdog(&app, &jar, IP_TARGET_TESTS, malformed).await;
        let status = response.status();
        let body = body_json(response).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{site_key:?}: {body}"
        );
        assert_eq!(
            body["error"]["code"], "invalid_bts_site_key",
            "{site_key:?}: {body}"
        );
    }

    let site_key = "cell:4103";
    seed_watchdog_bts_site(&state.db, site_key, "plus").await;
    let mut only_bts = watchdog_body("bts only");
    only_bts["center"] = Value::Null;
    only_bts["radius_meters"] = Value::Null;
    only_bts["teryt_code"] = Value::Null;
    only_bts["freq_min_hz"] = Value::Null;
    only_bts["freq_max_hz"] = Value::Null;
    only_bts["bts_site_key"] = json!(site_key);
    let created = create_ok(&app, &jar, IP_TARGET_TESTS, only_bts.clone()).await;
    let id = created["id"].as_str().expect("id");

    let response = patch_json(
        &app,
        &jar,
        IP_TARGET_TESTS,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"station_id": Uuid::new_v4()}),
    )
    .await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "station_not_found");

    let response = patch_json(
        &app,
        &jar,
        IP_TARGET_TESTS,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"bts_site_key": "uke:ffffffffffffffff"}),
    )
    .await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "bts_site_not_found");

    let response = patch_json(
        &app,
        &jar,
        IP_TARGET_TESTS,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"bts_site_key": "cell:not-a-number"}),
    )
    .await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "invalid_bts_site_key");

    let response = patch_json(
        &app,
        &jar,
        IP_TARGET_TESTS,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"bts_site_key": null}),
    )
    .await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "bad_request");

    let listed = get_json(&app, &jar, IP_TARGET_TESTS, "/api/v1/watchdogs").await;
    assert_eq!(items(&listed)[0]["bts_site_key"], site_key);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn watchdog_station_target_is_owner_scoped(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (owner_jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_TARGET_TESTS,
        "watchdog-target-owner",
        "watchdog target owner password",
    )
    .await;
    let (other_jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_TARGET_TESTS,
        "watchdog-target-other",
        "watchdog target other password",
    )
    .await;
    let station = seed_watchdog_station(&state.db, Some("Owned station"), None).await;

    let mut body = watchdog_body("owned station watchdog");
    body["center"] = Value::Null;
    body["radius_meters"] = Value::Null;
    body["teryt_code"] = Value::Null;
    body["freq_min_hz"] = Value::Null;
    body["freq_max_hz"] = Value::Null;
    body["station_id"] = json!(station);
    let created = create_ok(&app, &owner_jar, IP_TARGET_TESTS, body).await;
    let id = created["id"].as_str().expect("id");

    let other_list = get_json(&app, &other_jar, IP_TARGET_TESTS, "/api/v1/watchdogs").await;
    assert_eq!(other_list["total"], 0);

    let response = patch_json(
        &app,
        &other_jar,
        IP_TARGET_TESTS,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"name": "stolen"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

const ALERT_ENDPOINT: &str =
    "https://discord.com/api/webhooks/987654321098765432/admin-alert-secret-token";
const ALERT_PAYLOAD_SECRET: &str = "payload-must-never-leak";

async fn seed_watchdog_for_alert_events(pool: &PgPool, user_id: Uuid) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO watchdogs
             (user_id, name, channel_type, target_endpoint, center_point, radius_meters,
              event_types, is_active)
         VALUES ($1, 'alert admin watchdog', 'DISCORD_WEBHOOK', $2,
                 ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
                 50000, ARRAY['STATION_NEW'], true)
         RETURNING id",
    )
    .bind(user_id)
    .bind(ALERT_ENDPOINT)
    .fetch_one(pool)
    .await
    .expect("insert watchdog")
}

struct SeedAlertEvent<'a> {
    status: &'a str,
    title: &'a str,
    dedupe_key: &'a str,
    sent_at: Option<&'a str>,
    created_at: &'a str,
}

async fn seed_alert_event(
    pool: &PgPool,
    watchdog_id: Uuid,
    user_id: Uuid,
    event: SeedAlertEvent<'_>,
) -> Uuid {
    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO alert_events
             (watchdog_id, user_id, event_type, entity_type, entity_id, title, body,
              payload, dedupe_key, status, attempts, sent_at, error, created_at)
         VALUES ($1, $2, 'STATION_NEW', 'STATION', 'station-1', $3,
                 'Treść alertu', $4::jsonb, $5, $6, 2, $7::timestamptz, NULL,
                 $8::timestamptz)
         RETURNING id",
    )
    .bind(watchdog_id)
    .bind(user_id)
    .bind(event.title)
    .bind(format!(r#"{{"secret":"{ALERT_PAYLOAD_SECRET}"}}"#))
    .bind(event.dedupe_key)
    .bind(event.status)
    .bind(event.sent_at)
    .bind(event.created_at)
    .fetch_one(pool)
    .await
    .expect("insert alert event")
}

fn assert_no_alert_secrets(body: &Value) {
    let raw = body.to_string();
    for needle in [
        "target_endpoint",
        "payload",
        "dedupe_key",
        "next_attempt_at",
        ALERT_ENDPOINT,
        "admin-alert-secret-token",
        ALERT_PAYLOAD_SECRET,
    ] {
        assert!(
            !raw.contains(needle),
            "response must not expose {needle}: {raw}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_alert_events_requires_admin(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());

    let (admin_jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN_ALERTS,
        "alert-admin",
        "alert admin password",
    )
    .await;
    let (user_jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_ADMIN_ALERTS_USER,
        "alert-user",
        "alert user password",
    )
    .await;

    let empty = get_json(
        &app,
        &admin_jar,
        IP_ADMIN_ALERTS,
        "/api/v1/admin/alert-events",
    )
    .await;
    assert_eq!(empty["total"], 0);
    assert_eq!(empty["limit"], 50);
    assert_eq!(empty["offset"], 0);
    assert!(items(&empty).is_empty());

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/alert-events",
            IP_ADMIN_ALERTS_USER,
            &user_jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::FORBIDDEN,
        "normal users must not read the alert outbox"
    );

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/alert-events",
            IP_ADMIN_ALERTS_USER,
            &CookieJar::default(),
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_alert_events_filters_status_and_omits_endpoints(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN_ALERTS,
        "alert-admin-filters",
        "alert admin filters password",
    )
    .await;

    let owner_id = seed_user(
        &state.db,
        "alert-owner",
        "alert owner password",
        Role::User,
        true,
    )
    .await;
    let watchdog_id = seed_watchdog_for_alert_events(&state.db, owner_id).await;

    let pending_id = seed_alert_event(
        &state.db,
        watchdog_id,
        owner_id,
        SeedAlertEvent {
            status: "PENDING",
            title: "Oczekujący alert",
            dedupe_key: &"a".repeat(64),
            sent_at: None,
            created_at: "2026-11-02T12:00:00Z",
        },
    )
    .await;
    let sent_id = seed_alert_event(
        &state.db,
        watchdog_id,
        owner_id,
        SeedAlertEvent {
            status: "SENT",
            title: "Wysłany alert",
            dedupe_key: &"b".repeat(64),
            sent_at: Some("2026-11-02T11:01:00Z"),
            created_at: "2026-11-02T11:00:00Z",
        },
    )
    .await;

    let all = get_json(&app, &jar, IP_ADMIN_ALERTS, "/api/v1/admin/alert-events").await;
    assert_eq!(all["total"], 2);
    assert_no_alert_secrets(&all);

    let rows = items(&all);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["id"], pending_id.to_string());
    assert_eq!(rows[0]["status"], "PENDING");
    assert_eq!(rows[0]["attempts"], 2);
    assert!(rows[0]["sent_at"].is_null());
    assert_eq!(rows[1]["id"], sent_id.to_string());
    assert_eq!(rows[1]["status"], "SENT");
    assert_eq!(rows[1]["sent_at"], "2026-11-02T11:01:00Z");

    for row in rows {
        assert_eq!(row["watchdog_id"], watchdog_id.to_string());
        assert_eq!(row["user_id"], owner_id.to_string());
        assert_eq!(row["event_type"], "STATION_NEW");
        assert_eq!(row["entity_type"], "STATION");
        assert_eq!(row["entity_id"], "station-1");
        assert_eq!(row["body"], "Treść alertu");
        assert!(row["error"].is_null());
        assert!(row["created_at"].is_string());
    }

    let sent = get_json(
        &app,
        &jar,
        IP_ADMIN_ALERTS,
        "/api/v1/admin/alert-events?status=SENT",
    )
    .await;
    assert_eq!(sent["total"], 1);
    assert_eq!(items(&sent).len(), 1);
    assert_eq!(items(&sent)[0]["id"], sent_id.to_string());
    assert_no_alert_secrets(&sent);

    let pending = get_json(
        &app,
        &jar,
        IP_ADMIN_ALERTS,
        "/api/v1/admin/alert-events?status=PENDING",
    )
    .await;
    assert_eq!(pending["total"], 1);
    assert_eq!(items(&pending)[0]["id"], pending_id.to_string());

    let page = get_json(
        &app,
        &jar,
        IP_ADMIN_ALERTS,
        "/api/v1/admin/alert-events?limit=1&offset=1",
    )
    .await;
    assert_eq!(page["total"], 2);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(items(&page).len(), 1);
    assert_eq!(items(&page)[0]["id"], sent_id.to_string());

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/alert-events?status=BOGUS",
            IP_ADMIN_ALERTS,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

const IP_SATELLITE: &str = "203.0.113.124";

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satellite_watchdog_crud_validation_and_summary(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_SATELLITE,
        "watchdog-satellite",
        "watchdog satellite password",
    )
    .await;

    sqlx::query(
        "INSERT INTO satellites
             (norad_cat_id, name, status, tle_line1, tle_line2, tle_epoch, tle_source)
         VALUES
             (25544, 'ISS', 'IN_ORBIT',
              '1 25544U 98067A   08264.51782528 -.00002182  00000-0 -11606-4 0  2927',
              '2 25544  51.6416 247.4627 0006703 130.5360 325.0288 15.72125391563537',
              '2008-09-20T12:25:40Z', 'CELESTRAK'),
             (7530, 'OSCAR 7', 'IN_ORBIT', NULL, NULL, NULL, NULL)",
    )
    .execute(&state.db)
    .await
    .expect("seed satellites");

    let created = create_ok(
        &app,
        &jar,
        IP_SATELLITE,
        json!({
            "name": "Przeloty ISS",
            "channel_type": "DISCORD_WEBHOOK",
            "target_endpoint": DISCORD_WEBHOOK,
            "center": {"lat": 52.2297, "lon": 21.0122},
            "satellite_norad_id": 25544,
            "satellite_min_elevation_deg": 12,
            "satellite_notify_before_min": 20,
            "event_types": ["SATELLITE_PASS"],
            "is_active": true
        }),
    )
    .await;
    let id = created["id"].as_str().expect("id").to_string();
    assert_eq!(created["satellite_norad_id"], 25544);
    assert_eq!(created["satellite_name"], "ISS");
    assert_eq!(created["satellite_min_elevation_deg"], 12);
    assert_eq!(created["satellite_notify_before_min"], 20);
    assert_eq!(created["event_types"], json!(["SATELLITE_PASS"]));
    assert!(!created.to_string().contains("25544U"));

    let listed = get_json(&app, &jar, IP_SATELLITE, "/api/v1/watchdogs").await;
    assert_eq!(listed["items"][0]["satellite_norad_id"], 25544);
    assert_eq!(listed["items"][0]["satellite_name"], "ISS");

    let defaults = create_ok(
        &app,
        &jar,
        IP_SATELLITE,
        json!({
            "name": "Przeloty domyślne",
            "channel_type": "WEBPUSH",
            "target_endpoint": "",
            "center": {"lat": 50.0647, "lon": 19.945},
            "satellite_norad_id": 25544,
            "event_types": ["SATELLITE_PASS"]
        }),
    )
    .await;
    assert_eq!(defaults["satellite_min_elevation_deg"], 10);
    assert_eq!(defaults["satellite_notify_before_min"], 15);

    let auto_added = create_ok(
        &app,
        &jar,
        IP_SATELLITE,
        json!({
            "name": "Przeloty auto",
            "channel_type": "WEBPUSH",
            "target_endpoint": "",
            "center": {"lat": 50.0647, "lon": 19.945},
            "satellite_norad_id": 25544,
            "event_types": []
        }),
    )
    .await;
    assert_eq!(auto_added["event_types"], json!(["SATELLITE_PASS"]));

    let omitted_auto_added = create_ok(
        &app,
        &jar,
        IP_SATELLITE,
        json!({
            "name": "Przeloty pominięte",
            "channel_type": "WEBPUSH",
            "target_endpoint": "",
            "center": {"lat": 50.0647, "lon": 19.945},
            "satellite_norad_id": 25544
        }),
    )
    .await;
    assert_eq!(omitted_auto_added["event_types"], json!(["SATELLITE_PASS"]));

    let rejected_event_types = patch_json(
        &app,
        &jar,
        IP_SATELLITE,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"event_types": ["STATION_NEW"]}),
    )
    .await;
    assert_eq!(
        rejected_event_types.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let rejected_body = body_json(rejected_event_types).await;
    assert_eq!(rejected_body["error"]["code"], "satellite_target_conflict");

    let updated = patch_json(
        &app,
        &jar,
        IP_SATELLITE,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"satellite_min_elevation_deg": 25}),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let updated = body_json(updated).await;
    assert_eq!(updated["satellite_norad_id"], 25544);
    assert_eq!(updated["satellite_min_elevation_deg"], 25);
    assert_eq!(updated["satellite_notify_before_min"], 20);

    let cleared = patch_json(
        &app,
        &jar,
        IP_SATELLITE,
        &format!("/api/v1/watchdogs/{id}"),
        json!({"satellite_norad_id": null}),
    )
    .await;
    assert_eq!(cleared.status(), StatusCode::OK);
    let cleared = body_json(cleared).await;
    assert!(cleared["satellite_norad_id"].is_null());
    assert!(cleared["satellite_name"].is_null());
    assert_eq!(cleared["satellite_min_elevation_deg"], 10);
    assert_eq!(cleared["satellite_notify_before_min"], 15);
    assert_eq!(cleared["radius_meters"], Value::Null);

    for (body, status, code) in [
        (
            json!({
                "name": "Brak satelity",
                "channel_type": "DISCORD_WEBHOOK",
                "target_endpoint": DISCORD_WEBHOOK,
                "center": {"lat": 52.2297, "lon": 21.0122},
                "satellite_norad_id": 99999,
                "event_types": ["SATELLITE_PASS"]
            }),
            StatusCode::BAD_REQUEST,
            Some("satellite_not_found"),
        ),
        (
            json!({
                "name": "Zły id",
                "channel_type": "DISCORD_WEBHOOK",
                "target_endpoint": DISCORD_WEBHOOK,
                "center": {"lat": 52.2297, "lon": 21.0122},
                "satellite_norad_id": 0,
                "event_types": ["SATELLITE_PASS"]
            }),
            StatusCode::BAD_REQUEST,
            None,
        ),
        (
            json!({
                "name": "Brak obserwatora",
                "channel_type": "DISCORD_WEBHOOK",
                "target_endpoint": DISCORD_WEBHOOK,
                "satellite_norad_id": 25544,
                "event_types": ["SATELLITE_PASS"]
            }),
            StatusCode::BAD_REQUEST,
            None,
        ),
        (
            json!({
                "name": "Zły zakres elewacji",
                "channel_type": "DISCORD_WEBHOOK",
                "target_endpoint": DISCORD_WEBHOOK,
                "center": {"lat": 52.2297, "lon": 21.0122},
                "satellite_norad_id": 25544,
                "satellite_min_elevation_deg": 91,
                "event_types": ["SATELLITE_PASS"]
            }),
            StatusCode::BAD_REQUEST,
            None,
        ),
        (
            json!({
                "name": "Zły czas powiadomienia",
                "channel_type": "DISCORD_WEBHOOK",
                "target_endpoint": DISCORD_WEBHOOK,
                "center": {"lat": 52.2297, "lon": 21.0122},
                "satellite_norad_id": 25544,
                "satellite_notify_before_min": 181,
                "event_types": ["SATELLITE_PASS"]
            }),
            StatusCode::BAD_REQUEST,
            None,
        ),
        (
            json!({
                "name": "Mieszanie TERYT",
                "channel_type": "DISCORD_WEBHOOK",
                "target_endpoint": DISCORD_WEBHOOK,
                "center": {"lat": 52.2297, "lon": 21.0122},
                "teryt_code": "1465",
                "satellite_norad_id": 25544,
                "event_types": ["SATELLITE_PASS"]
            }),
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("satellite_target_conflict"),
        ),
        (
            json!({
                "name": "Mieszanie częstotliwości",
                "channel_type": "DISCORD_WEBHOOK",
                "target_endpoint": DISCORD_WEBHOOK,
                "center": {"lat": 52.2297, "lon": 21.0122},
                "freq_min_hz": 145000000,
                "satellite_norad_id": 25544,
                "event_types": ["SATELLITE_PASS"]
            }),
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("satellite_target_conflict"),
        ),
        (
            json!({
                "name": "Mieszanie BTS",
                "channel_type": "DISCORD_WEBHOOK",
                "target_endpoint": DISCORD_WEBHOOK,
                "center": {"lat": 52.2297, "lon": 21.0122},
                "bts_site_key": "uke:0123456789abcdef",
                "satellite_norad_id": 25544,
                "event_types": ["SATELLITE_PASS"]
            }),
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("satellite_target_conflict"),
        ),
        (
            json!({
                "name": "Mieszanie zdarzeń",
                "channel_type": "DISCORD_WEBHOOK",
                "target_endpoint": DISCORD_WEBHOOK,
                "center": {"lat": 52.2297, "lon": 21.0122},
                "satellite_norad_id": 25544,
                "event_types": ["STATION_NEW"]
            }),
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("satellite_target_conflict"),
        ),
        (
            json!({
                "name": "Mieszanie zdarzeń z pass",
                "channel_type": "DISCORD_WEBHOOK",
                "target_endpoint": DISCORD_WEBHOOK,
                "center": {"lat": 52.2297, "lon": 21.0122},
                "satellite_norad_id": 25544,
                "event_types": ["SATELLITE_PASS", "BTS_NEW"]
            }),
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("satellite_target_conflict"),
        ),
    ] {
        let response = create_watchdog(&app, &jar, IP_SATELLITE, body).await;
        assert_eq!(response.status(), status);
        let error = body_json(response).await;
        if let Some(code) = code {
            assert_eq!(error["error"]["code"], code);
        }
    }

    // A normal watchdog may still store SATELLITE_PASS in its allowlisted
    // event types (KNOWN_EVENT_TYPES has 14 entries) without a satellite target.
    let allowed = create_ok(
        &app,
        &jar,
        IP_SATELLITE,
        json!({
            "name": "Allowlista",
            "channel_type": "DISCORD_WEBHOOK",
            "target_endpoint": DISCORD_WEBHOOK,
            "center": {"lat": 52.2297, "lon": 21.0122},
            "event_types": ["SATELLITE_PASS"]
        }),
    )
    .await;
    assert_eq!(allowed["event_types"], json!(["SATELLITE_PASS"]));
    assert!(allowed["satellite_norad_id"].is_null());
}
