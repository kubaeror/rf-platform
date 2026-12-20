//! User preferences API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@127.0.0.1:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test preferences -- --ignored`
//!
//! `GET /api/v1/me/preferences` returns synthetic defaults without writing a
//! row. `PATCH` validates every supplied field (shared map-query syntax,
//! enums, no unknown fields), upserts and returns the full preferences.

mod common;

use axum::Router;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use api_server::app;
use api_server::models::Role;

use common::{CookieJar, body_json, body_text, login_ok, request, seed_user, send, state};

const PREFERENCES: &str = "/api/v1/me/preferences";
const IP_AUTH: &str = "203.0.113.260";
const IP_DEFAULTS: &str = "203.0.113.261";
const IP_PATCH: &str = "203.0.113.262";
const IP_VALIDATION: &str = "203.0.113.263";

async fn login_as_user(
    pool: &PgPool,
    state: &api_server::AppState,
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

async fn expect_json(response: Response, expected: StatusCode, context: &str) -> Value {
    let status = response.status();
    let headers = response.headers().clone();
    let body = body_json(response).await;
    assert_eq!(status, expected, "{context}: body={body}");
    if expected != StatusCode::UNAUTHORIZED && expected != StatusCode::FORBIDDEN {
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
    }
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

fn preference_keys() -> Vec<&'static str> {
    vec![
        "default_map_query",
        "distance_unit",
        "frequency_unit",
        "sound_enabled",
        "toast_enabled",
        "updated_at",
    ]
}

async fn get_preferences(app: &Router, jar: &CookieJar, ip: &str) -> Value {
    expect_json(
        send_json(app, Method::GET, PREFERENCES, jar, ip, false, None).await,
        StatusCode::OK,
        "GET preferences",
    )
    .await
}

async fn patch_preferences(app: &Router, jar: &CookieJar, ip: &str, body: Value) -> Response {
    send_json(app, Method::PATCH, PREFERENCES, jar, ip, true, Some(body)).await
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn preferences_require_auth_and_csrf(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let anonymous = CookieJar::default();

    let response = send_json(
        &app,
        Method::GET,
        PREFERENCES,
        &anonymous,
        IP_AUTH,
        false,
        None,
    )
    .await;
    let body = expect_json(response, StatusCode::UNAUTHORIZED, "anonymous GET").await;
    assert_eq!(body["error"]["code"], "unauthorized");

    let response = send_json(
        &app,
        Method::PATCH,
        PREFERENCES,
        &anonymous,
        IP_AUTH,
        false,
        Some(json!({"toast_enabled": false})),
    )
    .await;
    let body = expect_json(response, StatusCode::UNAUTHORIZED, "anonymous PATCH").await;
    assert_eq!(body["error"]["code"], "unauthorized");

    let (jar, _) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_AUTH,
        "preferences-csrf",
        "preferences csrf password",
    )
    .await;

    let response = send_json(
        &app,
        Method::PATCH,
        PREFERENCES,
        &jar,
        IP_AUTH,
        false,
        Some(json!({"toast_enabled": false})),
    )
    .await;
    let body = expect_json(response, StatusCode::FORBIDDEN, "PATCH without CSRF").await;
    assert_eq!(body["error"]["code"], "forbidden");

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM user_preferences")
        .fetch_one(&state.db)
        .await
        .expect("preferences count");
    assert_eq!(count, 0, "rejected PATCH must not write a row");

    let defaults = get_preferences(&app, &jar, IP_AUTH).await;
    assert_eq!(defaults["toast_enabled"], true);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn preferences_get_returns_defaults_without_writing(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, user_id) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_DEFAULTS,
        "preferences-defaults",
        "preferences defaults password",
    )
    .await;

    let first = get_preferences(&app, &jar, IP_DEFAULTS).await;
    assert_eq!(
        sorted_keys(&first),
        preference_keys(),
        "UserPreferences must expose exactly the documented fields"
    );
    assert_eq!(first["toast_enabled"], true);
    assert_eq!(first["sound_enabled"], false);
    assert!(first["default_map_query"].is_null());
    assert_eq!(first["frequency_unit"], "auto");
    assert_eq!(first["distance_unit"], "km");
    let first_updated = first["updated_at"].as_str().expect("updated_at string");
    let first_parsed = DateTime::parse_from_rfc3339(first_updated)
        .expect("updated_at must be RFC3339")
        .with_timezone(&Utc);
    assert!(first_parsed.timestamp() > 0);

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM user_preferences")
        .fetch_one(&state.db)
        .await
        .expect("preferences count");
    assert_eq!(count, 0, "GET defaults must not write a row");

    let second = get_preferences(&app, &jar, IP_DEFAULTS).await;
    assert_eq!(second["toast_enabled"], true);
    assert_eq!(second["sound_enabled"], false);
    let second_updated = second["updated_at"].as_str().expect("updated_at string");
    assert!(
        DateTime::parse_from_rfc3339(second_updated).expect("timestamp")
            >= DateTime::parse_from_rfc3339(first_updated).expect("timestamp"),
        "synthetic default updated_at is the response time"
    );

    let count_after: i64 =
        sqlx::query_scalar("SELECT count(*) FROM user_preferences WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&state.db)
            .await
            .expect("preferences count by user");
    assert_eq!(count_after, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn preferences_patch_partial_upsert_trigger_and_isolation(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar_a, user_a) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_PATCH,
        "preferences-owner",
        "preferences owner password",
    )
    .await;
    let (jar_b, user_b) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_PATCH,
        "preferences-other",
        "preferences other password",
    )
    .await;

    // Empty object returns defaults and does not create a row.
    let empty = expect_json(
        patch_preferences(&app, &jar_a, IP_PATCH, json!({})).await,
        StatusCode::OK,
        "empty PATCH",
    )
    .await;
    assert_eq!(empty["toast_enabled"], true);
    assert_eq!(empty["sound_enabled"], false);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM user_preferences")
        .fetch_one(&state.db)
        .await
        .expect("preferences count after empty patch");
    assert_eq!(count, 0);

    // First partial PATCH creates the row with defaults for omitted fields.
    let created = expect_json(
        patch_preferences(&app, &jar_a, IP_PATCH, json!({"sound_enabled": true})).await,
        StatusCode::OK,
        "partial PATCH",
    )
    .await;
    assert_eq!(
        sorted_keys(&created),
        preference_keys(),
        "PATCH returns the full preferences shape"
    );
    assert_eq!(created["toast_enabled"], true);
    assert_eq!(created["sound_enabled"], true);
    assert!(created["default_map_query"].is_null());
    assert_eq!(created["frequency_unit"], "auto");
    assert_eq!(created["distance_unit"], "km");

    let stored: (bool, bool, Option<String>, String, String) = sqlx::query_as(
        "SELECT toast_enabled, sound_enabled, default_map_query, frequency_unit, distance_unit \
         FROM user_preferences WHERE user_id = $1",
    )
    .bind(user_a)
    .fetch_one(&state.db)
    .await
    .expect("stored preferences");
    assert_eq!(
        stored,
        (true, true, None, "auto".to_string(), "km".to_string())
    );

    // Backdate updated_at without firing the trigger, so the PATCH below
    // genuinely proves `user_preferences_set_updated_at` advances the value.
    let mut backdate = state.db.begin().await.expect("begin backdate transaction");
    sqlx::query("ALTER TABLE user_preferences DISABLE TRIGGER user_preferences_set_updated_at")
        .execute(&mut *backdate)
        .await
        .expect("disable updated_at trigger");
    sqlx::query(
        "UPDATE user_preferences SET updated_at = now() - interval '1 day' WHERE user_id = $1",
    )
    .bind(user_a)
    .execute(&mut *backdate)
    .await
    .expect("backdate updated_at");
    sqlx::query("ALTER TABLE user_preferences ENABLE TRIGGER user_preferences_set_updated_at")
        .execute(&mut *backdate)
        .await
        .expect("re-enable updated_at trigger");
    backdate
        .commit()
        .await
        .expect("commit backdate transaction");
    let old_updated: DateTime<Utc> =
        sqlx::query_scalar("SELECT updated_at FROM user_preferences WHERE user_id = $1")
            .bind(user_a)
            .fetch_one(&state.db)
            .await
            .expect("old updated_at");
    assert!(
        old_updated < Utc::now() - chrono::Duration::hours(12),
        "backdate must persist an old timestamp without firing the trigger: {old_updated}"
    );

    let all_keys_query = "as_of=2026-01-01&panel=stations&panel_closed=1&station=abc&live=1&bts=uke:0123456789abcdef&lat=52.2&lon=21.0&z=12&layers=stations,links,network-coverage,path-highlight&coverageMetric=ftth&pathFrom=1&pathTo=2&pathMaxHops=4&pathMinHops=1&pathIndex=0";
    let updated = expect_json(
        patch_preferences(
            &app,
            &jar_a,
            IP_PATCH,
            json!({
                "toast_enabled": false,
                "default_map_query": all_keys_query,
                "frequency_unit": "ghz",
                "distance_unit": "mi"
            }),
        )
        .await,
        StatusCode::OK,
        "full partial update",
    )
    .await;
    assert_eq!(updated["toast_enabled"], false);
    assert_eq!(
        updated["sound_enabled"], true,
        "omitted boolean is preserved"
    );
    assert_eq!(updated["default_map_query"], all_keys_query);
    assert_eq!(updated["frequency_unit"], "ghz");
    assert_eq!(updated["distance_unit"], "mi");
    let new_updated =
        DateTime::parse_from_rfc3339(updated["updated_at"].as_str().expect("updated_at"))
            .expect("timestamp")
            .with_timezone(&Utc);
    assert!(
        new_updated > old_updated,
        "user_preferences_set_updated_at must advance updated_at: old={old_updated} new={new_updated}"
    );

    // Null clears only default_map_query; other values remain.
    let cleared = expect_json(
        patch_preferences(&app, &jar_a, IP_PATCH, json!({"default_map_query": null})).await,
        StatusCode::OK,
        "clear map query",
    )
    .await;
    assert!(cleared["default_map_query"].is_null());
    assert_eq!(cleared["toast_enabled"], false);
    assert_eq!(cleared["sound_enabled"], true);
    assert_eq!(cleared["frequency_unit"], "ghz");
    assert_eq!(cleared["distance_unit"], "mi");

    // Exact 2000-char multibyte query and all enums are accepted.
    let exact_chars = format!("layers={}", "ą".repeat(1993));
    assert_eq!(exact_chars.chars().count(), 2000);
    let exact = expect_json(
        patch_preferences(
            &app,
            &jar_a,
            IP_PATCH,
            json!({
                "default_map_query": exact_chars,
                "frequency_unit": "mhz",
                "distance_unit": "km"
            }),
        )
        .await,
        StatusCode::OK,
        "2000-char query",
    )
    .await;
    assert_eq!(exact["default_map_query"], exact_chars);
    assert_eq!(exact["frequency_unit"], "mhz");
    assert_eq!(exact["distance_unit"], "km");

    // Empty object returns the current stored preferences unchanged.
    let noop = expect_json(
        patch_preferences(&app, &jar_a, IP_PATCH, json!({})).await,
        StatusCode::OK,
        "no-op patch",
    )
    .await;
    assert_eq!(noop["toast_enabled"], false);
    assert_eq!(noop["sound_enabled"], true);
    assert_eq!(noop["default_map_query"], exact_chars);
    assert_eq!(noop["frequency_unit"], "mhz");
    assert_eq!(noop["distance_unit"], "km");

    // User B has defaults and PATCHing B never changes A.
    let b_defaults = get_preferences(&app, &jar_b, IP_PATCH).await;
    assert_eq!(b_defaults["toast_enabled"], true);
    assert_eq!(b_defaults["sound_enabled"], false);
    assert!(b_defaults["default_map_query"].is_null());

    let b_updated = expect_json(
        patch_preferences(&app, &jar_b, IP_PATCH, json!({"toast_enabled": false})).await,
        StatusCode::OK,
        "B patch",
    )
    .await;
    assert_eq!(b_updated["toast_enabled"], false);
    assert_eq!(b_updated["sound_enabled"], false);
    assert!(b_updated["default_map_query"].is_null());

    let a_still = get_preferences(&app, &jar_a, IP_PATCH).await;
    assert_eq!(a_still["toast_enabled"], false);
    assert_eq!(a_still["sound_enabled"], true);
    assert_eq!(a_still["default_map_query"], exact_chars);

    let rows: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT user_id FROM user_preferences WHERE user_id IN ($1, $2) ORDER BY user_id",
    )
    .bind(user_a)
    .bind(user_b)
    .fetch_all(&state.db)
    .await
    .expect("both user rows");
    assert_eq!(rows.len(), 2);
    let mut expected = vec![(user_a,), (user_b,)];
    expected.sort_by_key(|(id,)| *id);
    assert_eq!(rows, expected);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn preferences_patch_validates_map_query_enums_and_unknown_fields(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, user_id) = login_as_user(
        &state.db,
        &state,
        &app,
        IP_VALIDATION,
        "preferences-validation",
        "preferences validation password",
    )
    .await;

    let too_long = format!("lat={}", "1".repeat(1997));
    assert_eq!(too_long.chars().count(), 2001);
    for (query, expected_message) in [
        (
            "",
            "default_map_query must be null or a non-empty map query string",
        ),
        (
            "   ",
            "default_map_query must be null or a non-empty map query string",
        ),
        ("?lat=1", "query must not start with a leading '?'"),
        (
            "site=uke:0123456789abcdef",
            "query parameter is not allowed",
        ),
        ("unknown=1", "query parameter is not allowed"),
        (
            "coverageMetric=bogus",
            "coverageMetric must be one of gigabit, ftth, 5g, fwa",
        ),
        ("lat=1&lat=2", "query parameters must not repeat"),
        ("=1", "query parameter is not allowed"),
        (too_long.as_str(), "query must be at most 2000 characters"),
    ] {
        let response = patch_preferences(
            &app,
            &jar,
            IP_VALIDATION,
            json!({"default_map_query": query}),
        )
        .await;
        let body = expect_json(response, StatusCode::UNPROCESSABLE_ENTITY, query).await;
        assert_eq!(
            body["error"]["code"], "invalid_default_map_query",
            "{query}"
        );
        assert_eq!(body["error"]["message"], expected_message, "{query}");
    }

    for invalid in ["hz", "AUTO", "", "mhz ", "MHz"] {
        let response = patch_preferences(
            &app,
            &jar,
            IP_VALIDATION,
            json!({"frequency_unit": invalid}),
        )
        .await;
        let body = expect_json(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid frequency_unit",
        )
        .await;
        assert_eq!(body["error"]["code"], "invalid_frequency_unit");
    }

    for invalid in ["m", "KM", "", "mi ", "km"] {
        if invalid == "km" {
            continue;
        }
        let response =
            patch_preferences(&app, &jar, IP_VALIDATION, json!({"distance_unit": invalid})).await;
        let body = expect_json(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid distance_unit",
        )
        .await;
        assert_eq!(body["error"]["code"], "invalid_distance_unit");
    }

    // Explicit JSON null is rejected for every non-nullable field with a
    // fixed safe message (no raw input echo); only default_map_query is
    // nullable and clears on null (covered above).
    for (field, code, message) in [
        (
            "toast_enabled",
            "invalid_toast_enabled",
            "toast_enabled must be a boolean",
        ),
        (
            "sound_enabled",
            "invalid_sound_enabled",
            "sound_enabled must be a boolean",
        ),
        (
            "frequency_unit",
            "invalid_frequency_unit",
            "frequency_unit must be one of auto, mhz, ghz",
        ),
        (
            "distance_unit",
            "invalid_distance_unit",
            "distance_unit must be one of km, mi",
        ),
    ] {
        let response = patch_preferences(&app, &jar, IP_VALIDATION, json!({ field: null })).await;
        let body = expect_json(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("null {field}"),
        )
        .await;
        assert_eq!(body["error"]["code"], code, "{field}");
        assert_eq!(body["error"]["message"], message, "{field}");
        assert!(!body.to_string().contains("null"), "{field}: {body}");
    }

    // Unknown fields and wrong JSON types are rejected before validation.
    let response = patch_preferences(&app, &jar, IP_VALIDATION, json!({"theme": "dark"})).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let response =
        patch_preferences(&app, &jar, IP_VALIDATION, json!({"toast_enabled": "yes"})).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM user_preferences WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&state.db)
        .await
        .expect("validation must not write");
    assert_eq!(count, 0);

    // Idempotent row count after a valid patch followed by an invalid one.
    let ok = patch_preferences(
        &app,
        &jar,
        IP_VALIDATION,
        json!({"default_map_query": "lat=52.2&lon=21.0&layers=stations"}),
    )
    .await;
    expect_json(ok, StatusCode::OK, "valid query after validation failures").await;
    let response = patch_preferences(
        &app,
        &jar,
        IP_VALIDATION,
        json!({"default_map_query": "?invalid"}),
    )
    .await;
    expect_json(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid after valid",
    )
    .await;
    let stored: Option<String> =
        sqlx::query_scalar("SELECT default_map_query FROM user_preferences WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&state.db)
            .await
            .expect("stored query unchanged");
    assert_eq!(stored.as_deref(), Some("lat=52.2&lon=21.0&layers=stations"));
}
