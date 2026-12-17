//! WebPush configuration and subscription API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@127.0.0.1:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test push -- --ignored`

mod common;

use std::sync::Arc;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use api_server::{AppState, Role, app as build_app};

use common::{CookieJar, body_json, body_text, login_ok, request, seed_user, send, state};

const IP_AUTH: &str = "203.0.113.180";
const IP_CONFIG: &str = "203.0.113.181";
const IP_CRUD: &str = "203.0.113.182";
const IP_VALIDATION: &str = "203.0.113.183";
const IP_LIMIT: &str = "203.0.113.184";
const IP_ISOLATION: &str = "203.0.113.185";

const FCM_ENDPOINT: &str = "https://fcm.googleapis.com/fcm/send/secret-endpoint-token-123";
const MOZILLA_ENDPOINT: &str = "https://updates.push.services.mozilla.com/wpush/v2/secret-token";
const APPLE_ENDPOINT: &str = "https://web.push.apple.com/secret-token-abc";
const WINDOWS_ENDPOINT: &str = "https://wns2-par02p.notify.windows.com/w/?token=secret-token";
const P256DH: &str =
    "BLMbF9ffKBiWQLCKvTHb6LO8Nb6dcUh6TItC455vu2kElga6PQvUmaFyCdykxY2nOSSL3yKgfbmFLRTUaGv4yV8";
const AUTH: &str = "xS03Fi5ErfTNH_l9WHE9Ig";

fn valid_public_key() -> String {
    "B".repeat(87)
}

fn valid_private_key() -> String {
    "P".repeat(43)
}

fn state_with_webpush(
    pool: PgPool,
    public_key: Option<&str>,
    private_key: Option<&str>,
) -> AppState {
    let mut state = state(pool);
    let config = Arc::get_mut(&mut state.config).expect("unique test config");
    config.webpush_public_key = public_key.map(str::to_string);
    config.webpush_private_key = private_key.map(str::to_string);
    state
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
        body_text(response).await
    );

    (jar, id)
}

fn subscription_body(endpoint: &str) -> Value {
    json!({
        "endpoint": endpoint,
        "keys": {
            "p256dh": P256DH,
            "auth": AUTH,
        },
        "user_agent": "TestBrowser/1.0",
    })
}

async fn create_subscription(app: &Router, jar: &CookieJar, ip: &str, body: Value) -> Response {
    send(
        app,
        request(
            Method::POST,
            "/api/v1/push/subscriptions",
            ip,
            jar,
            true,
            Some(body),
        ),
    )
    .await
}

async fn get_json(app: &Router, jar: &CookieJar, ip: &str, uri: &str) -> Value {
    let response = send(app, request(Method::GET, uri, ip, jar, false, None)).await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::OK, "GET {uri} failed: {body}");
    body
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn push_routes_require_auth_and_csrf(pool: PgPool) {
    let state = state_with_webpush(pool, Some(&valid_public_key()), Some(&valid_private_key()));
    let app = build_app(state.clone());
    let anonymous = CookieJar::default();
    let id = Uuid::new_v4();

    for (method, uri, body) in [
        (Method::GET, "/api/v1/push/config".to_string(), None),
        (Method::GET, "/api/v1/push/subscriptions".to_string(), None),
        (
            Method::POST,
            "/api/v1/push/subscriptions".to_string(),
            Some(subscription_body(FCM_ENDPOINT)),
        ),
        (
            Method::DELETE,
            format!("/api/v1/push/subscriptions/{id}"),
            None,
        ),
        (
            Method::POST,
            "/api/v1/push/unsubscribe".to_string(),
            Some(json!({"endpoint": FCM_ENDPOINT})),
        ),
    ] {
        let response = send(
            &app,
            request(method, &uri, IP_AUTH, &anonymous, false, body),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "unauthorized");
    }

    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_AUTH,
        "push-auth",
        "push auth password",
    )
    .await;

    for (method, uri, body) in [
        (
            Method::POST,
            "/api/v1/push/subscriptions".to_string(),
            Some(subscription_body(FCM_ENDPOINT)),
        ),
        (
            Method::DELETE,
            format!("/api/v1/push/subscriptions/{id}"),
            None,
        ),
        (
            Method::POST,
            "/api/v1/push/unsubscribe".to_string(),
            Some(json!({"endpoint": FCM_ENDPOINT})),
        ),
    ] {
        let response = send(&app, request(method, &uri, IP_AUTH, &jar, false, body)).await;
        assert_eq!(
            response.status(),
            StatusCode::FORBIDDEN,
            "{uri} must require CSRF"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn push_config_reflects_valid_and_incomplete_vapid_keys(pool: PgPool) {
    let state = state_with_webpush(pool.clone(), None, None);
    let app = build_app(state.clone());
    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_CONFIG,
        "push-config",
        "push config password",
    )
    .await;

    let disabled = get_json(&app, &jar, IP_CONFIG, "/api/v1/push/config").await;
    assert_eq!(
        disabled,
        json!({"enabled": false, "vapid_public_key": null})
    );

    let response =
        create_subscription(&app, &jar, IP_CONFIG, subscription_body(FCM_ENDPOINT)).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "webpush_not_configured");

    for (index, (public, private)) in [
        (Some(valid_public_key()), None),
        (None, Some(valid_private_key())),
        (Some("short".to_string()), Some(valid_private_key())),
        (
            Some(format!("{}=", "B".repeat(86))),
            Some(valid_private_key()),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let state = state_with_webpush(pool.clone(), public.as_deref(), private.as_deref());
        let app = build_app(state.clone());
        let (jar, _) = login_as_user(
            &state.db,
            &state,
            &app,
            IP_CONFIG,
            &format!("push-config-incomplete-{index}"),
            "push config incomplete password",
        )
        .await;
        let config = get_json(&app, &jar, IP_CONFIG, "/api/v1/push/config").await;
        assert_eq!(config, json!({"enabled": false, "vapid_public_key": null}));
        let response =
            create_subscription(&app, &jar, IP_CONFIG, subscription_body(FCM_ENDPOINT)).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "webpush_not_configured");
    }

    let public = valid_public_key();
    let state = state_with_webpush(pool, Some(&public), Some(&valid_private_key()));
    let app = build_app(state.clone());
    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_CONFIG,
        "push-config-enabled",
        "push config enabled password",
    )
    .await;
    let config = get_json(&app, &jar, IP_CONFIG, "/api/v1/push/config").await;
    assert_eq!(config, json!({"enabled": true, "vapid_public_key": public}));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn push_subscriptions_create_upsert_list_and_hide_secrets(pool: PgPool) {
    let state = state_with_webpush(
        pool.clone(),
        Some(&valid_public_key()),
        Some(&valid_private_key()),
    );
    let app = build_app(state.clone());
    let (jar, user_id) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_CRUD,
        "push-crud",
        "push crud password",
    )
    .await;

    let empty = get_json(&app, &jar, IP_CRUD, "/api/v1/push/subscriptions").await;
    assert_eq!(empty, json!({"items": []}));

    let response = create_subscription(&app, &jar, IP_CRUD, subscription_body(FCM_ENDPOINT)).await;
    let status = response.status();
    let created = body_json(response).await;
    assert_eq!(status, StatusCode::CREATED, "create failed: {created}");
    let id = created["id"].as_str().expect("id").to_string();
    assert_eq!(created["endpoint_host"], "fcm.googleapis.com");
    assert_eq!(created["failure_count"], 0);
    assert!(created["created_at"].is_string());
    assert!(created["last_success_at"].is_null());
    assert!(created["last_failure_at"].is_null());
    let raw = created.to_string();
    for needle in [
        "secret-endpoint-token-123",
        FCM_ENDPOINT,
        P256DH,
        AUTH,
        "p256dh",
        "auth",
        "user_agent",
    ] {
        assert!(!raw.contains(needle), "summary leaked {needle}: {raw}");
    }

    let created_at = created["created_at"]
        .as_str()
        .expect("created_at")
        .to_string();

    // Simulate delivery stats written by the watchdog bot.
    sqlx::query(
        "UPDATE push_subscriptions SET last_success_at = $2, \
             last_failure_at = $3, failure_count = 2 WHERE id = $1",
    )
    .bind(Uuid::parse_str(&id).expect("uuid"))
    .bind(
        chrono::DateTime::parse_from_rfc3339("2026-12-17T10:00:00Z")
            .expect("timestamp")
            .with_timezone(&chrono::Utc),
    )
    .bind(
        chrono::DateTime::parse_from_rfc3339("2026-12-17T09:00:00Z")
            .expect("timestamp")
            .with_timezone(&chrono::Utc),
    )
    .execute(&state.db)
    .await
    .expect("update push stats");

    // Upserting the same endpoint refreshes keys/user_agent but preserves id,
    // created_at, and delivery statistics.
    let replacement_p256dh = "C".repeat(87);
    let replacement_auth = "D".repeat(22);
    let response = create_subscription(
        &app,
        &jar,
        IP_CRUD,
        json!({
            "endpoint": FCM_ENDPOINT,
            "keys": {"p256dh": replacement_p256dh, "auth": replacement_auth},
            "user_agent": "UpdatedBrowser/2.0",
        }),
    )
    .await;
    let status = response.status();
    let updated = body_json(response).await;
    assert_eq!(status, StatusCode::CREATED, "upsert failed: {updated}");
    assert_eq!(updated["id"], id);
    assert_eq!(updated["endpoint_host"], "fcm.googleapis.com");
    assert_eq!(updated["created_at"], created_at);
    assert_eq!(updated["failure_count"], 2);
    assert_eq!(updated["last_success_at"], "2026-12-17T10:00:00Z");
    assert_eq!(updated["last_failure_at"], "2026-12-17T09:00:00Z");

    let (stored_p256dh, stored_auth, stored_ua): (String, String, Option<String>) = sqlx::query_as(
        "SELECT p256dh, auth, user_agent FROM push_subscriptions WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_one(&state.db)
    .await
    .expect("stored subscription");
    assert_eq!(stored_p256dh, replacement_p256dh);
    assert_eq!(stored_auth, replacement_auth);
    assert_eq!(stored_ua.as_deref(), Some("UpdatedBrowser/2.0"));

    let listed = get_json(&app, &jar, IP_CRUD, "/api/v1/push/subscriptions").await;
    let items = listed["items"].as_array().expect("items");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], id);
    assert_eq!(items[0]["endpoint_host"], "fcm.googleapis.com");
    assert_eq!(items[0]["failure_count"], 2);
    let raw = listed.to_string();
    for needle in [
        "secret-endpoint-token-123",
        FCM_ENDPOINT,
        replacement_p256dh.as_str(),
        replacement_auth.as_str(),
    ] {
        assert!(!raw.contains(needle), "list leaked {needle}: {raw}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn push_subscriptions_validate_endpoint_allowlist_and_keys(pool: PgPool) {
    let state = state_with_webpush(
        pool.clone(),
        Some(&valid_public_key()),
        Some(&valid_private_key()),
    );
    let app = build_app(state.clone());
    let (jar, user_id) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_VALIDATION,
        "push-validation",
        "push validation password",
    )
    .await;

    for endpoint in [
        "http://fcm.googleapis.com/fcm/send/token",
        "HTTPS://fcm.googleapis.com/fcm/send/token",
        "https://evil.example/fcm/send/token",
        "https://evilfcm.googleapis.com/fcm/send/token",
        "https://fcm.googleapis.com.evil.test/fcm/send/token",
        "https://user:pass@fcm.googleapis.com/fcm/send/token",
        "https://user@fcm.googleapis.com/fcm/send/token",
        "https://fcm.googleapis.com:8443/fcm/send/token",
        "https://127.0.0.1/fcm/send/token",
        "https://10.0.0.5/fcm/send/token",
        "https://[::1]/fcm/send/token",
        "https://notify.windows.com/",
        "https://evilnotify.windows.com/path",
        "https://example.test/fcm/send/token",
        &format!("https://fcm.googleapis.com/{}", "a".repeat(2100)),
        "",
    ] {
        let response =
            create_subscription(&app, &jar, IP_VALIDATION, subscription_body(endpoint)).await;
        let status = response.status();
        let body = body_json(response).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{endpoint:?} must be rejected with 422: {body}"
        );
        assert_eq!(body["error"]["code"], "invalid_push_subscription");
    }

    for keys in [
        json!({"p256dh": "short", "auth": AUTH}),
        json!({"p256dh": P256DH, "auth": "short"}),
        json!({"p256dh": format!("{}=", &P256DH[..86]), "auth": AUTH}),
        json!({"p256dh": P256DH, "auth": "bad+auth/characters"}),
        json!({"p256dh": "x".repeat(300), "auth": AUTH}),
    ] {
        let response = create_subscription(
            &app,
            &jar,
            IP_VALIDATION,
            json!({"endpoint": FCM_ENDPOINT, "keys": keys}),
        )
        .await;
        let status = response.status();
        let body = body_json(response).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "bad keys {keys} must be rejected with 422: {body}"
        );
        assert_eq!(body["error"]["code"], "invalid_push_subscription");
    }

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM push_subscriptions WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&state.db)
            .await
            .expect("count subscriptions");
    assert_eq!(count, 0, "invalid requests must not persist rows");

    // Every allowlisted provider accepts a valid subscription.
    for (index, endpoint) in [
        FCM_ENDPOINT,
        MOZILLA_ENDPOINT,
        APPLE_ENDPOINT,
        WINDOWS_ENDPOINT,
    ]
    .into_iter()
    .enumerate()
    {
        let mut body = subscription_body(endpoint);
        if index == 0 {
            body.as_object_mut().expect("object").remove("user_agent");
        }
        let response = create_subscription(&app, &jar, IP_VALIDATION, body).await;
        let status = response.status();
        let created = body_json(response).await;
        assert_eq!(status, StatusCode::CREATED, "{endpoint}: {created}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn push_subscriptions_enforce_per_user_limit_but_allow_refresh(pool: PgPool) {
    let state = state_with_webpush(
        pool.clone(),
        Some(&valid_public_key()),
        Some(&valid_private_key()),
    );
    let app = build_app(state.clone());
    let (jar, user_id) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_LIMIT,
        "push-limit",
        "push limit password",
    )
    .await;

    let mut endpoints = Vec::new();
    for index in 0..10 {
        let endpoint = format!("https://fcm.googleapis.com/fcm/send/limit-{index}");
        let response =
            create_subscription(&app, &jar, IP_LIMIT, subscription_body(&endpoint)).await;
        let status = response.status();
        let body = body_json(response).await;
        assert_eq!(status, StatusCode::CREATED, "create {index}: {body}");
        endpoints.push(endpoint);
    }

    let eleventh = "https://fcm.googleapis.com/fcm/send/limit-10";
    let response = create_subscription(&app, &jar, IP_LIMIT, subscription_body(eleventh)).await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "push_subscription_limit_reached");

    // Refreshing an existing endpoint at the cap is still allowed.
    let response =
        create_subscription(&app, &jar, IP_LIMIT, subscription_body(&endpoints[0])).await;
    let status = response.status();
    let body = body_json(response).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM push_subscriptions WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&state.db)
            .await
            .expect("count subscriptions");
    assert_eq!(count, 10);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn push_subscriptions_enforce_owner_isolation_and_unsubscribe(pool: PgPool) {
    let state = state_with_webpush(
        pool.clone(),
        Some(&valid_public_key()),
        Some(&valid_private_key()),
    );
    let app = build_app(state.clone());
    let (jar_a, user_a) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_ISOLATION,
        "push-owner-a",
        "push owner a password",
    )
    .await;
    let (jar_b, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_ISOLATION,
        "push-owner-b",
        "push owner b password",
    )
    .await;

    let response =
        create_subscription(&app, &jar_a, IP_ISOLATION, subscription_body(FCM_ENDPOINT)).await;
    let status = response.status();
    let created = body_json(response).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let id = created["id"].as_str().expect("id").to_string();

    let response = create_subscription(
        &app,
        &jar_a,
        IP_ISOLATION,
        subscription_body(MOZILLA_ENDPOINT),
    )
    .await;
    let status = response.status();
    let second = body_json(response).await;
    assert_eq!(status, StatusCode::CREATED, "{second}");

    let b_list = get_json(&app, &jar_b, IP_ISOLATION, "/api/v1/push/subscriptions").await;
    assert_eq!(b_list, json!({"items": []}));

    let response = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/v1/push/subscriptions/{id}"),
            IP_ISOLATION,
            &jar_b,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::NOT_FOUND,
        "another user's subscription id must be a 404"
    );

    let response = send(
        &app,
        request(
            Method::POST,
            "/api/v1/push/unsubscribe",
            IP_ISOLATION,
            &jar_b,
            true,
            Some(json!({"endpoint": FCM_ENDPOINT})),
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::NO_CONTENT,
        "unsubscribe is idempotent for a non-owned endpoint"
    );

    let a_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM push_subscriptions WHERE user_id = $1")
            .bind(user_a)
            .fetch_one(&state.db)
            .await
            .expect("count owner rows");
    assert_eq!(a_count, 2, "another user cannot delete the owner's rows");

    let response = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/v1/push/subscriptions/{id}"),
            IP_ISOLATION,
            &jar_a,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let response = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/v1/push/subscriptions/{id}"),
            IP_ISOLATION,
            &jar_a,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    for _ in 0..2 {
        let response = send(
            &app,
            request(
                Method::POST,
                "/api/v1/push/unsubscribe",
                IP_ISOLATION,
                &jar_a,
                true,
                Some(json!({"endpoint": MOZILLA_ENDPOINT})),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
    }

    let remaining: i64 =
        sqlx::query_scalar("SELECT count(*) FROM push_subscriptions WHERE user_id = $1")
            .bind(user_a)
            .fetch_one(&state.db)
            .await
            .expect("count remaining rows");
    assert_eq!(remaining, 0);
}
