//! Feature flag, public config, admin flags API, and ops-mode middleware tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@127.0.0.1:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test feature_flags -- --ignored`

mod common;

use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use api_server::feature_flags::FlagStore;
use api_server::models::Role;
use api_server::{AppState, EXPECTED_SCHEMA_VERSION, app};

use common::{
    CookieJar, body_json, body_text, login_as_admin, login_ok, request, seed_user, send, state,
};

const CONFIG: &str = "/api/v1/config";
const FLAGS: &str = "/api/v1/admin/flags";
const PREFERENCES: &str = "/api/v1/me/preferences";

#[derive(sqlx::FromRow)]
struct FlagSeedRow {
    key: String,
    enabled: bool,
    description: String,
    updated_by: Option<Uuid>,
    updated_at: DateTime<Utc>,
}

async fn expect_json(response: Response, expected: StatusCode, context: &str) -> Value {
    let status = response.status();
    let headers = response.headers().clone();
    let body = body_json(response).await;
    assert_eq!(status, expected, "{context}: body={body}");
    assert_eq!(
        headers
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("application/json"),
        "{context}: content type"
    );
    assert_eq!(
        headers
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store"),
        "{context}: JSON must be no-store"
    );
    body
}

fn sorted_keys(value: &Value) -> Vec<String> {
    let mut keys: Vec<String> = value
        .as_object()
        .expect("JSON object")
        .keys()
        .cloned()
        .collect();
    keys.sort();
    keys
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

async fn set_flag(pool: &PgPool, key: &str, enabled: bool) {
    let updated = sqlx::query("UPDATE feature_flags SET enabled = $2 WHERE key = $1")
        .bind(key)
        .bind(enabled)
        .execute(pool)
        .await
        .expect("update feature flag");
    assert_eq!(updated.rows_affected(), 1, "flag {key} must exist");
}

async fn get_config(app: &Router, ip: &str) -> Value {
    expect_json(
        send(
            app,
            request(Method::GET, CONFIG, ip, &CookieJar::default(), false, None),
        )
        .await,
        StatusCode::OK,
        "GET /api/v1/config",
    )
    .await
}

async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    jar: &CookieJar,
    ip: &str,
    with_csrf: bool,
    body: Option<Value>,
) -> Response {
    send(app, request(method, uri, ip, jar, with_csrf, body)).await
}

async fn audit_rows(pool: &PgPool) -> Vec<(String, String, String, Option<String>, String, Value)> {
    sqlx::query_as(
        "SELECT actor_username, action, target_type, target_id, outcome, detail
         FROM admin_audit_log
         ORDER BY id ASC",
    )
    .fetch_all(pool)
    .await
    .expect("admin audit rows")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn migration_0058_seeds_exact_flags_enforces_key_check_and_updates_timestamp(pool: PgPool) {
    assert_eq!(EXPECTED_SCHEMA_VERSION, 63);
    let applied: Option<i64> =
        sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations WHERE success")
            .fetch_one(&pool)
            .await
            .expect("applied schema version");
    assert!(applied.is_some_and(|version| version >= 63));

    let rows: Vec<FlagSeedRow> = sqlx::query_as(
        "SELECT key, enabled, description, updated_by, updated_at
         FROM feature_flags
         ORDER BY key ASC",
    )
    .fetch_all(&pool)
    .await
    .expect("seeded feature flags");

    let keys: Vec<&str> = rows.iter().map(|row| row.key.as_str()).collect();
    assert_eq!(
        keys,
        vec![
            "experimental_map_layers",
            "maintenance_mode",
            "read_only_mode"
        ]
    );
    let descriptions: Vec<&str> = rows.iter().map(|row| row.description.as_str()).collect();
    assert_eq!(
        descriptions,
        vec![
            "Pokazuj eksperymentalne warstwy mapy (BTS klastry/heatmapa, siatka Maidenhead, offline pack).",
            "Tryb konserwacji: zwykli użytkownicy widzą komunikat, API zwraca 503 (admini mają dostęp).",
            "Tryb tylko do odczytu: mutacje zwykłych użytkowników zwracają 503 (admini mogą zapisywać)."
        ]
    );
    for row in &rows {
        assert!(!row.enabled, "{} must start disabled", row.key);
        assert_eq!(
            row.updated_by, None,
            "{} must start without an actor",
            row.key
        );
    }

    // The shared set_updated_at() trigger advances updated_at on UPDATE.
    let initial: DateTime<Utc> = rows
        .iter()
        .find(|row| row.key == "maintenance_mode")
        .expect("maintenance flag")
        .updated_at;
    tokio::time::sleep(Duration::from_millis(10)).await;
    sqlx::query("UPDATE feature_flags SET enabled = true WHERE key = 'maintenance_mode'")
        .execute(&pool)
        .await
        .expect("update maintenance flag");
    let updated: DateTime<Utc> =
        sqlx::query_scalar("SELECT updated_at FROM feature_flags WHERE key = 'maintenance_mode'")
            .fetch_one(&pool)
            .await
            .expect("updated timestamp");
    assert!(updated > initial, "trigger must advance updated_at");

    // The key regex constraint rejects malformed keys.
    let long_key = format!("a{}", "b".repeat(64));
    for invalid in ["Maintenance", "1flag", "a", "has-dash", long_key.as_str()] {
        let result = sqlx::query(
            "INSERT INTO feature_flags (key, enabled, description) VALUES ($1, false, '')",
        )
        .bind(invalid)
        .execute(&pool)
        .await;
        assert!(result.is_err(), "invalid key {invalid:?} must be rejected");
    }
}

#[tokio::test]
async fn public_config_fails_open_when_database_is_unreachable() {
    let response = app(AppState::for_test_unreachable())
        .oneshot(
            Request::builder()
                .uri(CONFIG)
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("oneshot");
    let body = expect_json(response, StatusCode::OK, "unreachable config").await;
    assert_eq!(
        body,
        json!({
            "maintenance_mode": false,
            "read_only_mode": false,
            "features": {"experimental_map_layers": false},
            "version": env!("CARGO_PKG_VERSION"),
        })
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn public_config_is_public_cached_for_five_seconds_and_patch_invalidates_locally(
    pool: PgPool,
) {
    let state = state(pool.clone());
    let app = app(state.clone());

    let body = get_config(&app, "198.51.100.40").await;
    assert_eq!(
        sorted_keys(&body),
        vec!["features", "maintenance_mode", "read_only_mode", "version"]
    );
    assert_eq!(
        sorted_keys(&body["features"]),
        vec!["experimental_map_layers"]
    );
    assert_eq!(
        body,
        json!({
            "maintenance_mode": false,
            "read_only_mode": false,
            "features": {"experimental_map_layers": false},
            "version": env!("CARGO_PKG_VERSION"),
        })
    );
    let raw = body.to_string();
    for forbidden in [
        "password", "database", "redis", "secret", "token", "cookie", "dsn",
    ] {
        assert!(
            !raw.to_lowercase().contains(forbidden),
            "public config must not contain {forbidden}: {raw}"
        );
    }

    // Direct database changes remain invisible inside the 5 s cache window.
    set_flag(&pool, "maintenance_mode", true).await;
    let stale = get_config(&app, "198.51.100.40").await;
    assert_eq!(stale["maintenance_mode"], false);

    // An admin PATCH invalidates the local cache immediately and returns the row.
    let (admin_jar, admin_id) = login_as_admin(
        &pool,
        &state,
        &app,
        "198.51.100.41",
        "flags-admin",
        "flags admin password",
    )
    .await;
    let response = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/flags/read_only_mode",
        &admin_jar,
        "198.51.100.41",
        true,
        Some(json!({"enabled": true})),
    )
    .await;
    let row = expect_json(response, StatusCode::OK, "PATCH read_only_mode").await;
    assert_eq!(row["key"], "read_only_mode");
    assert_eq!(row["enabled"], true);
    assert_eq!(row["updated_by_username"], "flags-admin");

    let fresh = get_config(&app, "198.51.100.40").await;
    assert_eq!(fresh["maintenance_mode"], true);
    assert_eq!(fresh["read_only_mode"], true);
    assert_eq!(fresh["features"]["experimental_map_layers"], false);

    // PATCH experimental_map_layers changes the nested feature flag.
    let response = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/flags/experimental_map_layers",
        &admin_jar,
        "198.51.100.41",
        true,
        Some(json!({"enabled": true})),
    )
    .await;
    expect_json(response, StatusCode::OK, "PATCH experimental_map_layers").await;
    let fresh = get_config(&app, "198.51.100.40").await;
    assert_eq!(fresh["features"]["experimental_map_layers"], true);

    let stored_by: Option<Uuid> = sqlx::query_scalar(
        "SELECT updated_by FROM feature_flags WHERE key = 'experimental_map_layers'",
    )
    .fetch_one(&pool)
    .await
    .expect("updated_by");
    assert_eq!(stored_by, Some(admin_id));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn flag_cache_zero_ttl_expires_immediately(pool: PgPool) {
    let mut state = state(pool.clone());
    state.flags = FlagStore::with_ttl(Duration::ZERO);
    let app = app(state.clone());

    assert_eq!(
        get_config(&app, "198.51.100.42").await["maintenance_mode"],
        false
    );
    set_flag(&pool, "maintenance_mode", true).await;
    assert_eq!(
        get_config(&app, "198.51.100.42").await["maintenance_mode"],
        true
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn config_and_middleware_fail_open_when_flag_table_is_unavailable(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (user_jar, _) = login_as_user(
        &pool,
        &state,
        &app,
        "198.51.100.43",
        "failopen-user",
        "failopen password",
    )
    .await;
    let (admin_jar, _) = login_as_admin(
        &pool,
        &state,
        &app,
        "198.51.100.44",
        "failopen-admin",
        "failopen admin password",
    )
    .await;

    // Make every feature_flags query fail while the rest of the schema works.
    sqlx::query("ALTER TABLE feature_flags RENAME TO feature_flags_unavailable")
        .execute(&pool)
        .await
        .expect("hide feature_flags table");
    state.flags.invalidate();

    let config = get_config(&app, "198.51.100.43").await;
    assert_eq!(config["maintenance_mode"], false);
    assert_eq!(config["read_only_mode"], false);
    assert_eq!(config["features"]["experimental_map_layers"], false);

    // Middleware fails open: reads and writes are not blocked on flag DB errors.
    let response = send_json(
        &app,
        Method::GET,
        PREFERENCES,
        &user_jar,
        "198.51.100.43",
        false,
        None,
    )
    .await;
    expect_json(response, StatusCode::OK, "fail-open read").await;

    let response = send_json(
        &app,
        Method::PATCH,
        PREFERENCES,
        &user_jar,
        "198.51.100.43",
        true,
        Some(json!({"toast_enabled": false})),
    )
    .await;
    let prefs = expect_json(response, StatusCode::OK, "fail-open mutation").await;
    assert_eq!(prefs["toast_enabled"], false);

    // Admin flags endpoint reports the database error instead of inventing rows.
    let response = send_json(
        &app,
        Method::GET,
        FLAGS,
        &admin_jar,
        "198.51.100.44",
        false,
        None,
    )
    .await;
    let body = expect_json(
        response,
        StatusCode::INTERNAL_SERVER_ERROR,
        "flags list DB error",
    )
    .await;
    assert_eq!(body["error"]["code"], "internal");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_flags_require_auth_admin_and_csrf_and_reject_unknown_or_invalid(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let anonymous = CookieJar::default();

    let response = send_json(
        &app,
        Method::GET,
        FLAGS,
        &anonymous,
        "198.51.100.45",
        false,
        None,
    )
    .await;
    expect_json(response, StatusCode::UNAUTHORIZED, "anonymous flags list").await;

    let response = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/flags/read_only_mode",
        &anonymous,
        "198.51.100.45",
        false,
        Some(json!({"enabled": true})),
    )
    .await;
    expect_json(response, StatusCode::UNAUTHORIZED, "anonymous flag patch").await;

    let (user_jar, _) = login_as_user(
        &pool,
        &state,
        &app,
        "198.51.100.46",
        "plain-user",
        "plain user password",
    )
    .await;
    let response = send_json(
        &app,
        Method::GET,
        FLAGS,
        &user_jar,
        "198.51.100.46",
        false,
        None,
    )
    .await;
    let body = expect_json(response, StatusCode::FORBIDDEN, "user flags list").await;
    assert_eq!(body["error"]["code"], "forbidden");

    let response = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/flags/read_only_mode",
        &user_jar,
        "198.51.100.46",
        true,
        Some(json!({"enabled": true})),
    )
    .await;
    let body = expect_json(response, StatusCode::FORBIDDEN, "user flag patch").await;
    assert_eq!(body["error"]["code"], "forbidden");

    // The admin audit middleware records even the 403 denial with the actor.
    let audit = audit_rows(&pool).await;
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].0, "plain-user");
    assert_eq!(audit[0].1, "PATCH /api/v1/admin/flags/read_only_mode");
    assert_eq!(audit[0].2, "flags");
    assert_eq!(audit[0].4, "DENIED");

    let (admin_jar, _) = login_as_admin(
        &pool,
        &state,
        &app,
        "198.51.100.47",
        "strict-admin",
        "strict admin password",
    )
    .await;
    let response = send_json(
        &app,
        Method::GET,
        FLAGS,
        &admin_jar,
        "198.51.100.47",
        false,
        None,
    )
    .await;
    expect_json(response, StatusCode::OK, "admin flags list").await;

    // Missing CSRF is rejected before the handler and before read_only logic.
    let response = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/flags/read_only_mode",
        &admin_jar,
        "198.51.100.47",
        false,
        Some(json!({"enabled": true})),
    )
    .await;
    let body = expect_json(response, StatusCode::FORBIDDEN, "flag patch without CSRF").await;
    assert_eq!(body["error"]["code"], "forbidden");

    // Unknown key: documented 404 with the domain code.
    let response = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/flags/unknown_flag",
        &admin_jar,
        "198.51.100.47",
        true,
        Some(json!({"enabled": true})),
    )
    .await;
    let body = expect_json(response, StatusCode::NOT_FOUND, "unknown flag key").await;
    assert_eq!(body["error"]["code"], "feature_flag_not_found");

    // Unknown fields, wrong types, and missing required fields are rejected by serde.
    for invalid in [
        json!({"enabled": true, "extra": 1}),
        json!({"enabled": "true"}),
        json!({}),
        json!({"enabled": null}),
    ] {
        let response = send_json(
            &app,
            Method::PATCH,
            "/api/v1/admin/flags/read_only_mode",
            &admin_jar,
            "198.51.100.47",
            true,
            Some(invalid.clone()),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid body {invalid} must be 422"
        );
    }

    // Failed validation never changed the seeded flag or its actor.
    let enabled: bool =
        sqlx::query_scalar("SELECT enabled FROM feature_flags WHERE key = 'read_only_mode'")
            .fetch_one(&pool)
            .await
            .expect("flag state");
    assert!(!enabled);
    let updated_by: Option<Uuid> =
        sqlx::query_scalar("SELECT updated_by FROM feature_flags WHERE key = 'read_only_mode'")
            .fetch_one(&pool)
            .await
            .expect("updated_by");
    assert_eq!(updated_by, None);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_flags_list_patch_shape_actor_timestamp_and_audit(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (admin_jar, admin_id) = login_as_admin(
        &pool,
        &state,
        &app,
        "198.51.100.48",
        "flags-owner",
        "flags owner password",
    )
    .await;

    let response = send_json(
        &app,
        Method::GET,
        FLAGS,
        &admin_jar,
        "198.51.100.48",
        false,
        None,
    )
    .await;
    let body = expect_json(response, StatusCode::OK, "admin flags list").await;
    assert_eq!(sorted_keys(&body), vec!["flags"]);
    let flags = body["flags"].as_array().expect("flags array");
    assert_eq!(flags.len(), 3);
    let keys: Vec<&str> = flags
        .iter()
        .map(|flag| flag["key"].as_str().expect("flag key"))
        .collect();
    assert_eq!(
        keys,
        vec![
            "experimental_map_layers",
            "maintenance_mode",
            "read_only_mode"
        ]
    );
    for flag in flags {
        assert_eq!(
            sorted_keys(flag),
            vec![
                "description",
                "enabled",
                "key",
                "updated_at",
                "updated_by_username"
            ]
        );
        assert_eq!(flag["enabled"], false);
        assert!(flag["updated_by_username"].is_null());
        assert!(
            DateTime::parse_from_rfc3339(flag["updated_at"].as_str().expect("updated_at")).is_ok()
        );
    }

    // A manually inserted non-allowlisted row must stay hidden from the admin
    // flags API (and cannot be toggled through it).
    sqlx::query(
        "INSERT INTO feature_flags (key, enabled, description)
         VALUES ('manual_hidden_flag', true, 'manual row')",
    )
    .execute(&pool)
    .await
    .expect("insert manual unknown flag");
    let response = send_json(
        &app,
        Method::GET,
        FLAGS,
        &admin_jar,
        "198.51.100.48",
        false,
        None,
    )
    .await;
    let hidden_list = expect_json(response, StatusCode::OK, "flags list with unknown row").await;
    let hidden_flags = hidden_list["flags"].as_array().expect("flags array");
    assert_eq!(hidden_flags.len(), 3, "unknown manual row must be hidden");
    assert!(
        hidden_flags
            .iter()
            .all(|flag| flag["key"] != "manual_hidden_flag"),
        "unknown manual row leaked: {hidden_list}"
    );
    sqlx::query("DELETE FROM feature_flags WHERE key = 'manual_hidden_flag'")
        .execute(&pool)
        .await
        .expect("remove manual unknown flag");

    let initial_updated_at: DateTime<Utc> = flags[2]["updated_at"]
        .as_str()
        .map(|value| value.parse().expect("timestamp"))
        .expect("maintenance timestamp exists");
    tokio::time::sleep(Duration::from_millis(10)).await;

    let response = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/flags/maintenance_mode",
        &admin_jar,
        "198.51.100.48",
        true,
        Some(json!({"enabled": true})),
    )
    .await;
    let row = expect_json(response, StatusCode::OK, "admin flag patch").await;
    assert_eq!(
        sorted_keys(&row),
        vec![
            "description",
            "enabled",
            "key",
            "updated_at",
            "updated_by_username"
        ]
    );
    assert_eq!(row["key"], "maintenance_mode");
    assert_eq!(row["enabled"], true);
    assert_eq!(row["updated_by_username"], "flags-owner");
    let updated_at: DateTime<Utc> = row["updated_at"]
        .as_str()
        .expect("updated_at")
        .parse()
        .expect("timestamp");
    assert!(updated_at > initial_updated_at);

    let (stored_enabled, stored_by): (bool, Option<Uuid>) = sqlx::query_as(
        "SELECT enabled, updated_by FROM feature_flags WHERE key = 'maintenance_mode'",
    )
    .fetch_one(&pool)
    .await
    .expect("stored flag");
    assert!(stored_enabled);
    assert_eq!(stored_by, Some(admin_id));

    let response = send_json(
        &app,
        Method::GET,
        FLAGS,
        &admin_jar,
        "198.51.100.48",
        false,
        None,
    )
    .await;
    let list = expect_json(response, StatusCode::OK, "admin flags list after patch").await;
    let maintenance = list["flags"]
        .as_array()
        .expect("flags")
        .iter()
        .find(|flag| flag["key"] == "maintenance_mode")
        .expect("maintenance row");
    assert_eq!(maintenance["enabled"], true);
    assert_eq!(maintenance["updated_by_username"], "flags-owner");

    // GET is not audited; the single PATCH is recorded automatically.
    let audit = audit_rows(&pool).await;
    assert_eq!(audit.len(), 1, "one mutation must produce one audit row");
    assert_eq!(audit[0].0, "flags-owner");
    assert_eq!(audit[0].1, "PATCH /api/v1/admin/flags/maintenance_mode");
    assert_eq!(audit[0].2, "flags");
    assert_eq!(audit[0].3, None);
    assert_eq!(audit[0].4, "SUCCESS");
    assert_eq!(
        audit[0].5,
        json!({"method": "PATCH", "path": "/api/v1/admin/flags/maintenance_mode"})
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn maintenance_mode_blocks_users_except_auth_allows_admin_and_public_routes(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (user_jar, _) = login_as_user(
        &pool,
        &state,
        &app,
        "198.51.100.50",
        "maint-user",
        "maint user password",
    )
    .await;
    let (admin_jar, _) = login_as_admin(
        &pool,
        &state,
        &app,
        "198.51.100.51",
        "maint-admin",
        "maint admin password",
    )
    .await;

    set_flag(&pool, "maintenance_mode", true).await;
    set_flag(&pool, "read_only_mode", true).await;
    state.flags.invalidate();

    // Public routes stay reachable.
    let config = get_config(&app, "198.51.100.52").await;
    assert_eq!(config["maintenance_mode"], true);
    assert_eq!(config["read_only_mode"], true);
    let response = send(
        &app,
        request(
            Method::GET,
            "/health",
            "198.51.100.52",
            &CookieJar::default(),
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut fresh_jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut fresh_jar,
        "198.51.100.52",
        "maint-user",
        "maint user password",
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "login remains public during maintenance"
    );

    // Unauthenticated protected requests still get 401 from require_auth first.
    let response = send_json(
        &app,
        Method::GET,
        PREFERENCES,
        &CookieJar::default(),
        "198.51.100.52",
        false,
        None,
    )
    .await;
    expect_json(response, StatusCode::UNAUTHORIZED, "anonymous protected").await;

    // Regular user GET and unsafe requests are blocked with maintenance_mode
    // (maintenance takes precedence over read_only_mode).
    for (method, uri, with_csrf, body) in [
        (Method::GET, PREFERENCES.to_string(), false, None),
        (
            Method::PATCH,
            PREFERENCES.to_string(),
            true,
            Some(json!({"toast_enabled": false})),
        ),
        (Method::GET, "/api/v1/stations".to_string(), false, None),
        (
            Method::GET,
            "/api/v1/events/stream".to_string(),
            false,
            None,
        ),
    ] {
        let response = send_json(
            &app,
            method,
            &uri,
            &user_jar,
            "198.51.100.50",
            with_csrf,
            body,
        )
        .await;
        let body = expect_json(response, StatusCode::SERVICE_UNAVAILABLE, &uri).await;
        assert_eq!(body["error"]["code"], "maintenance_mode");
        assert_eq!(body["error"]["message"], "service is under maintenance");
    }

    // Auth exceptions remain usable for the regular user: me, change-password, logout.
    let response = send_json(
        &app,
        Method::GET,
        "/api/v1/auth/me",
        &user_jar,
        "198.51.100.50",
        false,
        None,
    )
    .await;
    let me = expect_json(response, StatusCode::OK, "auth/me during maintenance").await;
    assert_eq!(me["user"]["username"], "maint-user");

    let response = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/change-password",
        &user_jar,
        "198.51.100.50",
        true,
        Some(json!({
            "current_password": "not the password",
            "new_password": "a brand new password 123",
        })),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "change-password must reach the handler during maintenance"
    );

    let response = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/logout",
        &user_jar,
        "198.51.100.50",
        true,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    // Admin bypasses both modes for reads, mutations, and admin endpoints.
    let response = send_json(
        &app,
        Method::GET,
        PREFERENCES,
        &admin_jar,
        "198.51.100.51",
        false,
        None,
    )
    .await;
    expect_json(response, StatusCode::OK, "admin read during maintenance").await;
    let response = send_json(
        &app,
        Method::PATCH,
        PREFERENCES,
        &admin_jar,
        "198.51.100.51",
        true,
        Some(json!({"toast_enabled": false})),
    )
    .await;
    expect_json(response, StatusCode::OK, "admin write during maintenance").await;
    let response = send_json(
        &app,
        Method::GET,
        FLAGS,
        &admin_jar,
        "198.51.100.51",
        false,
        None,
    )
    .await;
    expect_json(response, StatusCode::OK, "admin flags during maintenance").await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn read_only_mode_blocks_unsafe_user_mutations_but_allows_reads_auth_and_admin(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (user_jar, _) = login_as_user(
        &pool,
        &state,
        &app,
        "198.51.100.60",
        "readonly-user",
        "readonly user password",
    )
    .await;
    let (admin_jar, _) = login_as_admin(
        &pool,
        &state,
        &app,
        "198.51.100.61",
        "readonly-admin",
        "readonly admin password",
    )
    .await;

    set_flag(&pool, "read_only_mode", true).await;
    state.flags.invalidate();
    let config = get_config(&app, "198.51.100.62").await;
    assert_eq!(config["maintenance_mode"], false);
    assert_eq!(config["read_only_mode"], true);

    // Reads still work for regular users.
    let response = send_json(
        &app,
        Method::GET,
        PREFERENCES,
        &user_jar,
        "198.51.100.60",
        false,
        None,
    )
    .await;
    expect_json(response, StatusCode::OK, "read-only GET preferences").await;
    let response = send_json(
        &app,
        Method::GET,
        "/api/v1/stations",
        &user_jar,
        "198.51.100.60",
        false,
        None,
    )
    .await;
    expect_json(response, StatusCode::OK, "read-only GET stations").await;

    // Unsafe methods are blocked for regular users.
    for (method, uri, with_csrf, body) in [
        (
            Method::PATCH,
            PREFERENCES.to_string(),
            true,
            Some(json!({"toast_enabled": false})),
        ),
        (
            Method::DELETE,
            format!("/api/v1/me/map-views/{}", Uuid::nil()),
            true,
            None,
        ),
        (
            Method::PUT,
            "/api/v1/me/favorites/STATION/station-1".to_string(),
            true,
            None,
        ),
    ] {
        let response = send_json(
            &app,
            method,
            &uri,
            &user_jar,
            "198.51.100.60",
            with_csrf,
            body,
        )
        .await;
        let body = expect_json(response, StatusCode::SERVICE_UNAVAILABLE, &uri).await;
        assert_eq!(body["error"]["code"], "read_only_mode");
        assert_eq!(body["error"]["message"], "service is in read-only mode");
    }

    // CSRF runs before the feature-flag middleware: a mutation without CSRF is 403.
    let response = send_json(
        &app,
        Method::PATCH,
        PREFERENCES,
        &user_jar,
        "198.51.100.60",
        false,
        Some(json!({"toast_enabled": false})),
    )
    .await;
    let body = expect_json(response, StatusCode::FORBIDDEN, "read-only missing CSRF").await;
    assert_eq!(body["error"]["code"], "forbidden");

    // Auth routes stay available during read-only mode.
    let response = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/change-password",
        &user_jar,
        "198.51.100.60",
        true,
        Some(json!({
            "current_password": "not the password",
            "new_password": "another brand new password 123",
        })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let response = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/logout",
        &user_jar,
        "198.51.100.60",
        true,
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    // Admin bypasses read-only mode for normal mutations and flags.
    let response = send_json(
        &app,
        Method::PATCH,
        PREFERENCES,
        &admin_jar,
        "198.51.100.61",
        true,
        Some(json!({"toast_enabled": false})),
    )
    .await;
    expect_json(response, StatusCode::OK, "admin write during read-only").await;
    let response = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/flags/read_only_mode",
        &admin_jar,
        "198.51.100.61",
        true,
        Some(json!({"enabled": false})),
    )
    .await;
    expect_json(response, StatusCode::OK, "admin disables read-only").await;
    let config = get_config(&app, "198.51.100.62").await;
    assert_eq!(config["read_only_mode"], false);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn middleware_cache_ttl_expires_and_patch_invalidates_other_local_state(pool: PgPool) {
    // Zero-TTL store observes direct DB changes on the next request.
    let mut fresh_state = state(pool.clone());
    fresh_state.flags = FlagStore::with_ttl(Duration::ZERO);
    let fresh_app = app(fresh_state.clone());
    let (user_jar, _) = login_as_user(
        &pool,
        &fresh_state,
        &fresh_app,
        "198.51.100.70",
        "cache-user",
        "cache user password",
    )
    .await;

    let response = send_json(
        &fresh_app,
        Method::GET,
        PREFERENCES,
        &user_jar,
        "198.51.100.70",
        false,
        None,
    )
    .await;
    expect_json(response, StatusCode::OK, "initial allowed read").await;
    set_flag(&pool, "maintenance_mode", true).await;
    let response = send_json(
        &fresh_app,
        Method::GET,
        PREFERENCES,
        &user_jar,
        "198.51.100.70",
        false,
        None,
    )
    .await;
    expect_json(
        response,
        StatusCode::SERVICE_UNAVAILABLE,
        "zero-TTL sees new flag",
    )
    .await;

    // Default 5 s cache hides direct DB updates until invalidated by an admin PATCH.
    set_flag(&pool, "maintenance_mode", false).await;
    let mut cached_state = state(pool.clone());
    cached_state.flags = FlagStore::new();
    let cached_app = app(cached_state.clone());
    let response = send_json(
        &cached_app,
        Method::GET,
        PREFERENCES,
        &user_jar,
        "198.51.100.70",
        false,
        None,
    )
    .await;
    expect_json(response, StatusCode::OK, "cached allowed read").await;

    set_flag(&pool, "maintenance_mode", true).await;
    let response = send_json(
        &cached_app,
        Method::GET,
        PREFERENCES,
        &user_jar,
        "198.51.100.70",
        false,
        None,
    )
    .await;
    expect_json(response, StatusCode::OK, "stale cache still allows").await;

    // An admin PATCH on this replica invalidates the cached snapshot immediately.
    let (admin_jar, _) = login_as_admin(
        &pool,
        &cached_state,
        &cached_app,
        "198.51.100.71",
        "cache-admin",
        "cache admin password",
    )
    .await;
    let response = send_json(
        &cached_app,
        Method::PATCH,
        "/api/v1/admin/flags/read_only_mode",
        &admin_jar,
        "198.51.100.71",
        true,
        Some(json!({"enabled": true})),
    )
    .await;
    expect_json(response, StatusCode::OK, "admin invalidates cache").await;
    let response = send_json(
        &cached_app,
        Method::GET,
        PREFERENCES,
        &user_jar,
        "198.51.100.70",
        false,
        None,
    )
    .await;
    let body = expect_json(
        response,
        StatusCode::SERVICE_UNAVAILABLE,
        "fresh cache blocks",
    )
    .await;
    assert_eq!(body["error"]["code"], "maintenance_mode");
}
