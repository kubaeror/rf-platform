//! Saved map views and user favorites API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test me -- --ignored`
//!
//! Every view/favorite route is mounted under the protected router, so it
//! requires a session and mutations require the CSRF header. Rows are owned by
//! the current user: another user's view id is a 404 and favorites are keyed
//! by `(user_id, entity_type, entity_key)`. Favorites resolve labels and
//! availability at read time and never select `raw` payloads.

mod common;

use axum::Router;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use api_server::{Role, app};

use common::{CookieJar, body_json, login_ok, request, seed_user, send, state};

const MAP_VIEWS: &str = "/api/v1/me/map-views";
const FAVORITES: &str = "/api/v1/me/favorites";
const RAW_SENTINEL: &str = "RAW_SECRET_ME_FAVORITE";

const IP_UNAUTH: &str = "203.0.113.10";
const IP_CSRF: &str = "203.0.113.11";
const IP_OWNER: &str = "203.0.113.12";
const IP_OTHER: &str = "203.0.113.13";
const IP_VALIDATION: &str = "203.0.113.14";
const IP_LIMIT: &str = "203.0.113.15";
const IP_FAVORITES: &str = "203.0.113.16";
const IP_FAVORITE_VALIDATION: &str = "203.0.113.17";
const IP_FAVORITE_LIMIT: &str = "203.0.113.18";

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

async fn put_favorite(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send_json(app, Method::PUT, uri, jar, ip, true, None).await
}

async fn expect(
    response: Response,
    expected: StatusCode,
    context: &str,
) -> (Value, axum::http::HeaderMap) {
    let status = response.status();
    let headers = response.headers().clone();
    let body = body_json(response).await;
    assert_eq!(status, expected, "{context}: body={body}");
    (body, headers)
}

async fn expect_json(response: Response, expected: StatusCode, context: &str) -> Value {
    let (body, headers) = expect(response, expected, context).await;
    if expected != StatusCode::NO_CONTENT {
        assert_eq!(
            headers
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("application/json"),
            "{context}: content type"
        );
        if expected != StatusCode::UNAUTHORIZED && expected != StatusCode::FORBIDDEN {
            assert_eq!(
                headers
                    .get(CACHE_CONTROL)
                    .and_then(|value| value.to_str().ok()),
                Some("no-store"),
                "{context}: JSON must be no-store"
            );
        }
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

fn items(body: &Value) -> &Vec<Value> {
    body["items"].as_array().expect("items array")
}

fn favorite<'a>(body: &'a Value, entity_type: &str, entity_key: &str) -> Option<&'a Value> {
    items(body)
        .iter()
        .find(|item| item["entity_type"] == entity_type && item["entity_key"] == entity_key)
}

async fn login_user(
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
        "login failed for {username}: {}",
        common::body_text(response).await
    );
    (jar, id)
}

async fn seed_station(
    pool: &PgPool,
    id: Uuid,
    station_name: Option<&str>,
    callsign: Option<&str>,
    location_name: Option<&str>,
) {
    sqlx::query(
        "INSERT INTO stations
             (id, business_key, source_type, station_kind, station_name, callsign,
              location_name, row_hash)
         VALUES ($1, $2, 'RRL', 'FB', $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(format!("me-station-{id}"))
    .bind(station_name)
    .bind(callsign)
    .bind(location_name)
    .bind(format!("me-station-hash-{id}"))
    .execute(pool)
    .await
    .expect("insert station fixture");
}

async fn seed_bts_site(pool: &PgPool, site_key: &str, operator_key: &str) {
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
    .expect("insert bts site fixture");
}

async fn seed_repeater(
    pool: &PgPool,
    id: Uuid,
    callsign: Option<&str>,
    name: Option<&str>,
    location_name: Option<&str>,
) {
    sqlx::query(
        "INSERT INTO live_repeaters
             (id, source_type, source_id, callsign, name, location_name, raw, row_hash)
         VALUES ($1, 'BRANDMEISTER', $2, $3, $4, $5,
                 jsonb_build_object('marker', $6::text), $7)",
    )
    .bind(id)
    .bind(format!("me-repeater-{id}"))
    .bind(callsign)
    .bind(name)
    .bind(location_name)
    .bind(RAW_SENTINEL)
    .bind(format!("me-repeater-hash-{id}"))
    .execute(pool)
    .await
    .expect("insert repeater fixture");
}

fn assert_no_raw_sentinel(body: &Value) {
    let serialized = serde_json::to_string(body).expect("serialize body");
    assert!(
        !serialized.contains(RAW_SENTINEL),
        "raw payload leaked into response: {serialized}"
    );
    assert!(
        !serialized.contains("\"raw\""),
        "raw field leaked into response: {serialized}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn me_routes_require_auth_and_csrf(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let missing_id = Uuid::new_v4();
    let missing_station = Uuid::new_v4();

    let unauthenticated = [
        (Method::GET, MAP_VIEWS.to_string(), None),
        (
            Method::POST,
            MAP_VIEWS.to_string(),
            Some(json!({"name": "View", "query": "lat=1"})),
        ),
        (
            Method::PATCH,
            format!("{MAP_VIEWS}/{missing_id}"),
            Some(json!({"name": "Renamed"})),
        ),
        (Method::DELETE, format!("{MAP_VIEWS}/{missing_id}"), None),
        (Method::GET, FAVORITES.to_string(), None),
        (
            Method::PUT,
            format!("{FAVORITES}/STATION/{missing_station}"),
            None,
        ),
        (
            Method::DELETE,
            format!("{FAVORITES}/STATION/{missing_station}"),
            None,
        ),
    ];
    for (method, uri, body) in unauthenticated {
        let response = send_json(
            &app,
            method,
            &uri,
            &CookieJar::default(),
            IP_UNAUTH,
            false,
            body,
        )
        .await;
        let err = expect_json(response, StatusCode::UNAUTHORIZED, &uri).await;
        assert_eq!(err["error"]["code"], "unauthorized", "{uri}");
    }

    let (jar, user_id) = login_user(
        &state.db,
        &state,
        &app,
        IP_CSRF,
        "me-csrf-user",
        "correct horse battery",
    )
    .await;

    let view_id = {
        let body = expect_json(
            send_json(
                &app,
                Method::POST,
                MAP_VIEWS,
                &jar,
                IP_CSRF,
                true,
                Some(json!({"name": "Mój widok", "query": "panel=stations&lat=52.2"})),
            )
            .await,
            StatusCode::CREATED,
            "setup create view with csrf",
        )
        .await;
        body["id"].as_str().expect("view id").to_string()
    };
    let station_id = Uuid::new_v4();
    seed_station(
        &state.db,
        station_id,
        Some("Radio Test"),
        Some("SP1ABC"),
        Some("Warszawa"),
    )
    .await;

    let rejected = [
        (
            Method::POST,
            MAP_VIEWS.to_string(),
            Some(json!({"name": "Bez CSRF", "query": ""})),
        ),
        (
            Method::PATCH,
            format!("{MAP_VIEWS}/{view_id}"),
            Some(json!({"name": "Zmieniony"})),
        ),
        (Method::DELETE, format!("{MAP_VIEWS}/{view_id}"), None),
        (
            Method::PUT,
            format!("{FAVORITES}/STATION/{station_id}"),
            None,
        ),
        (
            Method::DELETE,
            format!("{FAVORITES}/STATION/{station_id}"),
            None,
        ),
    ];
    for (method, uri, body) in rejected {
        let response = send_json(&app, method, &uri, &jar, IP_CSRF, false, body).await;
        let err = expect_json(response, StatusCode::FORBIDDEN, &uri).await;
        assert_eq!(err["error"]["code"], "forbidden", "{uri}");
    }

    let views = expect_json(
        send_json(&app, Method::GET, MAP_VIEWS, &jar, IP_CSRF, false, None).await,
        StatusCode::OK,
        "list views after csrf failures",
    )
    .await;
    assert_eq!(items(&views).len(), 1);
    assert_eq!(views["items"][0]["name"], "Mój widok");

    let favorites = expect_json(
        send_json(&app, Method::GET, FAVORITES, &jar, IP_CSRF, false, None).await,
        StatusCode::OK,
        "list favorites after csrf failures",
    )
    .await;
    assert!(items(&favorites).is_empty());

    let db_views: i64 =
        sqlx::query_scalar("SELECT count(*) FROM saved_map_views WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&state.db)
            .await
            .expect("count views");
    assert_eq!(db_views, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn map_views_crud_ownership_isolation_and_updated_at_trigger(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar_a, user_a) = login_user(
        &state.db,
        &state,
        &app,
        IP_OWNER,
        "map-view-owner",
        "owner password phrase",
    )
    .await;
    let (jar_b, user_b) = login_user(
        &state.db,
        &state,
        &app,
        IP_OTHER,
        "map-view-other",
        "other password phrase",
    )
    .await;

    let first_query = "as_of=2026-01-01&panel=stations&z=12&layers=stations,links&panel_closed=1";
    let first = expect_json(
        send_json(
            &app,
            Method::POST,
            MAP_VIEWS,
            &jar_a,
            IP_OWNER,
            true,
            Some(json!({"name": "  Domowy  ", "query": first_query})),
        )
        .await,
        StatusCode::CREATED,
        "create first view",
    )
    .await;
    assert_eq!(
        sorted_keys(&first),
        ["created_at", "id", "name", "query", "updated_at"]
    );
    let first_id = Uuid::parse_str(first["id"].as_str().expect("uuid")).expect("valid uuid");
    assert_eq!(first["name"], "Domowy");
    assert_eq!(first["query"], first_query);
    let first_created = first["created_at"]
        .as_str()
        .expect("created_at")
        .to_string();
    let first_updated = first["updated_at"]
        .as_str()
        .expect("updated_at")
        .to_string();
    assert!(!first_created.is_empty());
    assert!(!first_updated.is_empty());

    let second = expect_json(
        send_json(
            &app,
            Method::POST,
            MAP_VIEWS,
            &jar_a,
            IP_OWNER,
            true,
            Some(json!({"name": "BTS", "query": ""})),
        )
        .await,
        StatusCode::CREATED,
        "create second view with empty query",
    )
    .await;
    assert_eq!(second["name"], "BTS");
    assert_eq!(second["query"], "");

    let list_a = expect_json(
        send_json(&app, Method::GET, MAP_VIEWS, &jar_a, IP_OWNER, false, None).await,
        StatusCode::OK,
        "owner list",
    )
    .await;
    let names: Vec<&str> = items(&list_a)
        .iter()
        .map(|item| item["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, ["BTS", "Domowy"]);

    let list_b = expect_json(
        send_json(&app, Method::GET, MAP_VIEWS, &jar_b, IP_OTHER, false, None).await,
        StatusCode::OK,
        "other list",
    )
    .await;
    assert!(items(&list_b).is_empty());

    let foreign_patch = send_json(
        &app,
        Method::PATCH,
        &format!("{MAP_VIEWS}/{first_id}"),
        &jar_b,
        IP_OTHER,
        true,
        Some(json!({"name": "Hacked"})),
    )
    .await;
    let err = expect_json(foreign_patch, StatusCode::NOT_FOUND, "foreign patch").await;
    assert_eq!(err["error"]["code"], "map_view_not_found");

    let foreign_delete = send_json(
        &app,
        Method::DELETE,
        &format!("{MAP_VIEWS}/{first_id}"),
        &jar_b,
        IP_OTHER,
        true,
        None,
    )
    .await;
    let err = expect_json(foreign_delete, StatusCode::NOT_FOUND, "foreign delete").await;
    assert_eq!(err["error"]["code"], "map_view_not_found");

    let after_foreign_attempts = expect_json(
        send_json(&app, Method::GET, MAP_VIEWS, &jar_a, IP_OWNER, false, None).await,
        StatusCode::OK,
        "owner list after foreign attempts",
    )
    .await;
    assert_eq!(items(&after_foreign_attempts).len(), 2);
    assert_eq!(after_foreign_attempts["items"][0]["name"], "BTS");

    let renamed = expect_json(
        send_json(
            &app,
            Method::PATCH,
            &format!("{MAP_VIEWS}/{first_id}"),
            &jar_a,
            IP_OWNER,
            true,
            Some(json!({"name": "  Rodzinny  "})),
        )
        .await,
        StatusCode::OK,
        "rename view",
    )
    .await;
    assert_eq!(
        sorted_keys(&renamed),
        ["created_at", "id", "name", "query", "updated_at"]
    );
    assert_eq!(renamed["id"], first_id.to_string());
    assert_eq!(renamed["name"], "Rodzinny");
    assert_eq!(renamed["query"], first_query);
    assert_eq!(renamed["created_at"], first_created);
    let renamed_updated = renamed["updated_at"].as_str().expect("updated_at");
    assert!(
        renamed_updated > first_created.as_str(),
        "updated_at trigger must advance updated_at: created={first_created} updated={renamed_updated}"
    );

    let query_changed = expect_json(
        send_json(
            &app,
            Method::PATCH,
            &format!("{MAP_VIEWS}/{first_id}"),
            &jar_a,
            IP_OWNER,
            true,
            Some(json!({"query": "panel=live&live=repeater-1"})),
        )
        .await,
        StatusCode::OK,
        "update view query",
    )
    .await;
    assert_eq!(query_changed["name"], "Rodzinny");
    assert_eq!(query_changed["query"], "panel=live&live=repeater-1");
    assert_eq!(query_changed["created_at"], first_created);

    let deleted = send_json(
        &app,
        Method::DELETE,
        &format!("{MAP_VIEWS}/{first_id}"),
        &jar_a,
        IP_OWNER,
        true,
        None,
    )
    .await;
    expect_json(deleted, StatusCode::NO_CONTENT, "delete own view").await;

    let deleted_again = send_json(
        &app,
        Method::DELETE,
        &format!("{MAP_VIEWS}/{first_id}"),
        &jar_a,
        IP_OWNER,
        true,
        None,
    )
    .await;
    let err = expect_json(deleted_again, StatusCode::NOT_FOUND, "delete missing view").await;
    assert_eq!(err["error"]["code"], "map_view_not_found");

    let remaining = expect_json(
        send_json(&app, Method::GET, MAP_VIEWS, &jar_a, IP_OWNER, false, None).await,
        StatusCode::OK,
        "owner list after delete",
    )
    .await;
    assert_eq!(items(&remaining).len(), 1);
    assert_eq!(remaining["items"][0]["name"], "BTS");

    let counts: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT user_id, count(*) FROM saved_map_views GROUP BY user_id ORDER BY user_id",
    )
    .fetch_all(&state.db)
    .await
    .expect("counts");
    assert_eq!(counts, vec![(user_a, 1)]);
    assert!(!counts.iter().any(|(id, _)| *id == user_b));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn map_views_validate_names_queries_and_duplicates(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_user(
        &state.db,
        &state,
        &app,
        IP_VALIDATION,
        "map-view-validation",
        "validation password",
    )
    .await;

    let created = expect_json(
        send_json(
            &app,
            Method::POST,
            MAP_VIEWS,
            &jar,
            IP_VALIDATION,
            true,
            Some(json!({"name": "Domowy", "query": "lat=1"})),
        )
        .await,
        StatusCode::CREATED,
        "create base view",
    )
    .await;
    let base_id = created["id"].as_str().expect("base id").to_string();

    for name in ["   ", "\t\n", &"a".repeat(81)] {
        let err = expect_json(
            send_json(
                &app,
                Method::POST,
                MAP_VIEWS,
                &jar,
                IP_VALIDATION,
                true,
                Some(json!({"name": name, "query": ""})),
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid name",
        )
        .await;
        assert_eq!(err["error"]["code"], "invalid_view_name", "name={name:?}");
    }

    let max_name = "b".repeat(80);
    let trimmed_name = format!("  {max_name}  ");
    let ok_name = expect_json(
        send_json(
            &app,
            Method::POST,
            MAP_VIEWS,
            &jar,
            IP_VALIDATION,
            true,
            Some(json!({"name": trimmed_name, "query": ""})),
        )
        .await,
        StatusCode::CREATED,
        "80-char trimmed name is accepted",
    )
    .await;
    assert_eq!(ok_name["name"], max_name);

    for query in [
        "?lat=1",
        "lat=1&lat=2",
        "lat=1&%6cat=2",
        "site=uke:0123456789abcdef",
        "unknown=1",
        "coverageMetric=bogus",
        "lat=1&panel=stations&lat=2",
    ] {
        let err = expect_json(
            send_json(
                &app,
                Method::POST,
                MAP_VIEWS,
                &jar,
                IP_VALIDATION,
                true,
                Some(json!({"name": format!("bad-{query}"), "query": query})),
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            query,
        )
        .await;
        assert_eq!(err["error"]["code"], "invalid_view_query", "query={query}");
    }

    let too_long = format!("lat={}", "1".repeat(1997));
    assert_eq!(too_long.chars().count(), 2001);
    let err = expect_json(
        send_json(
            &app,
            Method::POST,
            MAP_VIEWS,
            &jar,
            IP_VALIDATION,
            true,
            Some(json!({"name": "Too long", "query": too_long})),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "query over 2000 chars",
    )
    .await;
    assert_eq!(err["error"]["code"], "invalid_view_query");

    // `char_length` / chars().count() counts characters, not UTF-8 bytes.
    let exact_chars = format!("layers={}", "ą".repeat(1993));
    assert_eq!(exact_chars.chars().count(), 2000);
    let exact = expect_json(
        send_json(
            &app,
            Method::POST,
            MAP_VIEWS,
            &jar,
            IP_VALIDATION,
            true,
            Some(json!({"name": "Dokładnie 2000", "query": exact_chars})),
        )
        .await,
        StatusCode::CREATED,
        "2000-char multibyte query is accepted",
    )
    .await;
    let exact_id = exact["id"].as_str().expect("exact id").to_string();
    assert_eq!(exact["query"], exact_chars);

    let all_keys_query = "as_of=2026-01-01&panel=stations&panel_closed=true&station=11111111-1111-4111-8111-111111111111&live=1&bts=uke:0123456789abcdef&lat=52.2&lon=21.0&z=12&layers=stations,links,network-coverage,path-highlight&coverageMetric=ftth&pathFrom=1&pathTo=2&pathMaxHops=4&pathMinHops=1&pathIndex=0";
    let all_keys = expect_json(
        send_json(
            &app,
            Method::POST,
            MAP_VIEWS,
            &jar,
            IP_VALIDATION,
            true,
            Some(json!({"name": "Wszystkie klucze", "query": all_keys_query})),
        )
        .await,
        StatusCode::CREATED,
        "all allowed keys are accepted",
    )
    .await;
    assert_eq!(all_keys["query"], all_keys_query);

    for duplicate in ["domowy", "  DOMOWY  "] {
        let err = expect_json(
            send_json(
                &app,
                Method::POST,
                MAP_VIEWS,
                &jar,
                IP_VALIDATION,
                true,
                Some(json!({"name": duplicate, "query": ""})),
            )
            .await,
            StatusCode::CONFLICT,
            "case-insensitive duplicate",
        )
        .await;
        assert_eq!(err["error"]["code"], "map_view_name_taken");
    }

    for body in [
        json!({}),
        json!({"name": null}),
        json!({"name": null, "query": null}),
    ] {
        let err = expect_json(
            send_json(
                &app,
                Method::PATCH,
                &format!("{MAP_VIEWS}/{base_id}"),
                &jar,
                IP_VALIDATION,
                true,
                Some(body.clone()),
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "empty patch",
        )
        .await;
        assert_eq!(err["error"]["code"], "invalid_view_update", "{body}");
    }

    let err = expect_json(
        send_json(
            &app,
            Method::PATCH,
            &format!("{MAP_VIEWS}/{base_id}"),
            &jar,
            IP_VALIDATION,
            true,
            Some(json!({"name": "   "})),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid patch name",
    )
    .await;
    assert_eq!(err["error"]["code"], "invalid_view_name");

    for query in ["?lat=1", "lat=1&lat=2", "site=1"] {
        let err = expect_json(
            send_json(
                &app,
                Method::PATCH,
                &format!("{MAP_VIEWS}/{base_id}"),
                &jar,
                IP_VALIDATION,
                true,
                Some(json!({"query": query})),
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid patch query",
        )
        .await;
        assert_eq!(err["error"]["code"], "invalid_view_query", "{query}");
    }

    let err = expect_json(
        send_json(
            &app,
            Method::PATCH,
            &format!("{MAP_VIEWS}/{exact_id}"),
            &jar,
            IP_VALIDATION,
            true,
            Some(json!({"name": "DOMOWY"})),
        )
        .await,
        StatusCode::CONFLICT,
        "patch to duplicate name",
    )
    .await;
    assert_eq!(err["error"]["code"], "map_view_name_taken");

    // A case-only rename of the same row must not collide with itself.
    let recased = expect_json(
        send_json(
            &app,
            Method::PATCH,
            &format!("{MAP_VIEWS}/{exact_id}"),
            &jar,
            IP_VALIDATION,
            true,
            Some(json!({"name": "dokładnie 2000"})),
        )
        .await,
        StatusCode::OK,
        "case-only rename",
    )
    .await;
    assert_eq!(recased["name"], "dokładnie 2000");

    let err = expect_json(
        send_json(
            &app,
            Method::PATCH,
            &format!("{MAP_VIEWS}/{}", Uuid::new_v4()),
            &jar,
            IP_VALIDATION,
            true,
            Some(json!({"name": "Nowy"})),
        )
        .await,
        StatusCode::NOT_FOUND,
        "patch missing view",
    )
    .await;
    assert_eq!(err["error"]["code"], "map_view_not_found");

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM saved_map_views")
        .fetch_one(&state.db)
        .await
        .expect("count");
    assert_eq!(count, 4);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn map_views_enforce_limit_and_user_delete_cascade(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar_a, user_a) = login_user(
        &state.db,
        &state,
        &app,
        IP_LIMIT,
        "map-view-limit-a",
        "limit password a",
    )
    .await;
    let (jar_b, user_b) = login_user(
        &state.db,
        &state,
        &app,
        IP_LIMIT,
        "map-view-limit-b",
        "limit password b",
    )
    .await;

    for index in 0..50 {
        sqlx::query("INSERT INTO saved_map_views (user_id, name, query) VALUES ($1, $2, '')")
            .bind(user_a)
            .bind(format!("view-{index:02}"))
            .execute(&state.db)
            .await
            .expect("insert view fixture");
    }

    let limit_err = expect_json(
        send_json(
            &app,
            Method::POST,
            MAP_VIEWS,
            &jar_a,
            IP_LIMIT,
            true,
            Some(json!({"name": "Over limit", "query": ""})),
        )
        .await,
        StatusCode::CONFLICT,
        "51st view",
    )
    .await;
    assert_eq!(limit_err["error"]["code"], "map_view_limit_reached");

    let count_a: i64 =
        sqlx::query_scalar("SELECT count(*) FROM saved_map_views WHERE user_id = $1")
            .bind(user_a)
            .fetch_one(&state.db)
            .await
            .expect("count a");
    assert_eq!(count_a, 50);

    let other = expect_json(
        send_json(
            &app,
            Method::POST,
            MAP_VIEWS,
            &jar_b,
            IP_LIMIT,
            true,
            Some(json!({"name": "Other user view", "query": ""})),
        )
        .await,
        StatusCode::CREATED,
        "other user is not limited by user A",
    )
    .await;
    assert_eq!(other["name"], "Other user view");

    let first_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM saved_map_views WHERE user_id = $1 AND name = 'view-00'",
    )
    .bind(user_a)
    .fetch_one(&state.db)
    .await
    .expect("first view id");
    let deleted = send_json(
        &app,
        Method::DELETE,
        &format!("{MAP_VIEWS}/{first_id}"),
        &jar_a,
        IP_LIMIT,
        true,
        None,
    )
    .await;
    expect_json(deleted, StatusCode::NO_CONTENT, "delete one at limit").await;

    let after_delete = expect_json(
        send_json(
            &app,
            Method::POST,
            MAP_VIEWS,
            &jar_a,
            IP_LIMIT,
            true,
            Some(json!({"name": "Nowy po limicie", "query": "lat=1"})),
        )
        .await,
        StatusCode::CREATED,
        "create after freeing a slot",
    )
    .await;
    assert_eq!(after_delete["name"], "Nowy po limicie");

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_a)
        .execute(&state.db)
        .await
        .expect("delete user");
    let remaining_a: i64 =
        sqlx::query_scalar("SELECT count(*) FROM saved_map_views WHERE user_id = $1")
            .bind(user_a)
            .fetch_one(&state.db)
            .await
            .expect("remaining a");
    assert_eq!(remaining_a, 0);
    let remaining_b: i64 =
        sqlx::query_scalar("SELECT count(*) FROM saved_map_views WHERE user_id = $1")
            .bind(user_b)
            .fetch_one(&state.db)
            .await
            .expect("remaining b");
    assert_eq!(remaining_b, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn favorites_labels_availability_idempotency_and_isolation(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar_a, _) = login_user(
        &state.db,
        &state,
        &app,
        IP_FAVORITES,
        "favorites-owner",
        "owner favorite password",
    )
    .await;
    let (jar_b, _) = login_user(
        &state.db,
        &state,
        &app,
        IP_FAVORITES,
        "favorites-other",
        "other favorite password",
    )
    .await;

    let station_named = Uuid::new_v4();
    let station_callsign = Uuid::new_v4();
    let station_fallback = Uuid::new_v4();
    seed_station(
        &state.db,
        station_named,
        Some("Radio Kraków"),
        Some("SP5ABC"),
        Some("Kraków"),
    )
    .await;
    seed_station(
        &state.db,
        station_callsign,
        None,
        Some("SP9XYZ"),
        Some("Katowice"),
    )
    .await;
    seed_station(&state.db, station_fallback, None, None, None).await;

    let bts_key = "uke:0123456789abcdef";
    seed_bts_site(&state.db, bts_key, "orange").await;

    let repeater_callsign = Uuid::new_v4();
    let repeater_name = Uuid::new_v4();
    let repeater_fallback = Uuid::new_v4();
    seed_repeater(
        &state.db,
        repeater_callsign,
        Some("SR5ABC"),
        Some("Repeater"),
        Some("Kraków"),
    )
    .await;
    seed_repeater(
        &state.db,
        repeater_name,
        None,
        Some("Bez znaku"),
        Some("Gdańsk"),
    )
    .await;
    seed_repeater(&state.db, repeater_fallback, None, None, None).await;

    let station_uri = format!("{FAVORITES}/STATION/{station_named}");
    let first = expect_json(
        put_favorite(&app, &station_uri, &jar_a, IP_FAVORITES).await,
        StatusCode::CREATED,
        "add station favorite",
    )
    .await;
    assert_eq!(
        sorted_keys(&first),
        [
            "available",
            "created_at",
            "entity_key",
            "entity_type",
            "label",
            "subtitle"
        ]
    );
    assert_eq!(first["entity_type"], "STATION");
    assert_eq!(first["entity_key"], station_named.to_string());
    assert_eq!(first["label"], "Radio Kraków");
    assert_eq!(first["subtitle"], "Kraków");
    assert_eq!(first["available"], true);
    let first_created = first["created_at"]
        .as_str()
        .expect("created_at")
        .to_string();
    assert_no_raw_sentinel(&first);

    let again = expect_json(
        put_favorite(&app, &station_uri, &jar_a, IP_FAVORITES).await,
        StatusCode::OK,
        "idempotent station favorite",
    )
    .await;
    assert_eq!(again["created_at"], first_created);
    assert_eq!(again["label"], "Radio Kraków");

    let station_list = expect_json(
        send_json(
            &app,
            Method::GET,
            FAVORITES,
            &jar_a,
            IP_FAVORITES,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "favorites after idempotent put",
    )
    .await;
    assert_eq!(items(&station_list).len(), 1);

    let callsign_item = expect_json(
        put_favorite(
            &app,
            &format!("{FAVORITES}/STATION/{station_callsign}"),
            &jar_a,
            IP_FAVORITES,
        )
        .await,
        StatusCode::CREATED,
        "station callsign fallback",
    )
    .await;
    assert_eq!(callsign_item["label"], "SP9XYZ");
    assert_eq!(callsign_item["subtitle"], "Katowice");

    let fallback_item = expect_json(
        put_favorite(
            &app,
            &format!("{FAVORITES}/STATION/{station_fallback}"),
            &jar_a,
            IP_FAVORITES,
        )
        .await,
        StatusCode::CREATED,
        "station id fallback",
    )
    .await;
    assert_eq!(fallback_item["label"], station_fallback.to_string());
    assert!(fallback_item["subtitle"].is_null());

    let bts_item = expect_json(
        put_favorite(
            &app,
            &format!("{FAVORITES}/BTS_SITE/{bts_key}"),
            &jar_a,
            IP_FAVORITES,
        )
        .await,
        StatusCode::CREATED,
        "add BTS favorite",
    )
    .await;
    assert_eq!(bts_item["entity_type"], "BTS_SITE");
    assert_eq!(bts_item["entity_key"], bts_key);
    assert_eq!(bts_item["label"], bts_key);
    assert_eq!(bts_item["subtitle"], "orange");
    assert_eq!(bts_item["available"], true);

    let repeater_item = expect_json(
        put_favorite(
            &app,
            &format!("{FAVORITES}/REPEATER/{repeater_callsign}"),
            &jar_a,
            IP_FAVORITES,
        )
        .await,
        StatusCode::CREATED,
        "add repeater favorite",
    )
    .await;
    assert_eq!(repeater_item["label"], "SR5ABC");
    assert_eq!(repeater_item["subtitle"], "Kraków");
    assert_eq!(repeater_item["available"], true);
    assert_no_raw_sentinel(&repeater_item);

    let repeater_name_item = expect_json(
        put_favorite(
            &app,
            &format!("{FAVORITES}/REPEATER/{repeater_name}"),
            &jar_a,
            IP_FAVORITES,
        )
        .await,
        StatusCode::CREATED,
        "repeater name fallback",
    )
    .await;
    assert_eq!(repeater_name_item["label"], "Bez znaku");
    assert_eq!(repeater_name_item["subtitle"], "Gdańsk");

    let repeater_fallback_item = expect_json(
        put_favorite(
            &app,
            &format!("{FAVORITES}/REPEATER/{repeater_fallback}"),
            &jar_a,
            IP_FAVORITES,
        )
        .await,
        StatusCode::CREATED,
        "repeater id fallback",
    )
    .await;
    assert_eq!(
        repeater_fallback_item["label"],
        repeater_fallback.to_string()
    );
    assert!(repeater_fallback_item["subtitle"].is_null());

    let all = expect_json(
        send_json(
            &app,
            Method::GET,
            FAVORITES,
            &jar_a,
            IP_FAVORITES,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "list all favorites",
    )
    .await;
    assert_eq!(items(&all).len(), 7);
    assert_no_raw_sentinel(&all);

    for (entity_type, expected) in [("STATION", 3), ("BTS_SITE", 1), ("REPEATER", 3)] {
        let filtered = expect_json(
            send_json(
                &app,
                Method::GET,
                &format!("{FAVORITES}?entity_type={entity_type}"),
                &jar_a,
                IP_FAVORITES,
                false,
                None,
            )
            .await,
            StatusCode::OK,
            "filtered favorites",
        )
        .await;
        assert_eq!(items(&filtered).len(), expected, "{entity_type}");
        assert!(
            items(&filtered)
                .iter()
                .all(|item| item["entity_type"] == entity_type),
            "{entity_type}: {filtered}"
        );
    }

    let empty_filter = expect_json(
        send_json(
            &app,
            Method::GET,
            &format!("{FAVORITES}?entity_type="),
            &jar_a,
            IP_FAVORITES,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "empty entity_type filter lists all",
    )
    .await;
    assert_eq!(items(&empty_filter).len(), 7);

    for bad in ["STATIONX", "station", "CHANNEL"] {
        let err = expect_json(
            send_json(
                &app,
                Method::GET,
                &format!("{FAVORITES}?entity_type={bad}"),
                &jar_a,
                IP_FAVORITES,
                false,
                None,
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid entity_type filter",
        )
        .await;
        assert_eq!(err["error"]["code"], "invalid_entity_type", "{bad}");
    }

    let other_empty = expect_json(
        send_json(
            &app,
            Method::GET,
            FAVORITES,
            &jar_b,
            IP_FAVORITES,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "other user favorites",
    )
    .await;
    assert!(items(&other_empty).is_empty());

    let other_put = expect_json(
        put_favorite(&app, &station_uri, &jar_b, IP_FAVORITES).await,
        StatusCode::CREATED,
        "other user owns separate favorite row",
    )
    .await;
    assert_eq!(other_put["entity_key"], station_named.to_string());

    let other_delete = send_json(
        &app,
        Method::DELETE,
        &station_uri,
        &jar_b,
        IP_FAVORITES,
        true,
        None,
    )
    .await;
    expect_json(
        other_delete,
        StatusCode::NO_CONTENT,
        "other deletes own row",
    )
    .await;

    // Deleting a key only the other user favorited is idempotent 204 and
    // leaves the owner's favorite untouched.
    let other_delete_foreign_key = send_json(
        &app,
        Method::DELETE,
        &format!("{FAVORITES}/STATION/{station_callsign}"),
        &jar_b,
        IP_FAVORITES,
        true,
        None,
    )
    .await;
    expect_json(
        other_delete_foreign_key,
        StatusCode::NO_CONTENT,
        "other delete missing key",
    )
    .await;

    let owner_after_other = expect_json(
        send_json(
            &app,
            Method::GET,
            FAVORITES,
            &jar_a,
            IP_FAVORITES,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "owner favorites after other mutations",
    )
    .await;
    assert_eq!(items(&owner_after_other).len(), 7);

    // Removing the underlying live repeater keeps the favorite visible but
    // marks it unavailable and drops the resolved label/subtitle.
    sqlx::query("DELETE FROM live_repeaters WHERE id = $1")
        .bind(repeater_callsign)
        .execute(&state.db)
        .await
        .expect("delete repeater");
    let after_repeater_delete = expect_json(
        send_json(
            &app,
            Method::GET,
            FAVORITES,
            &jar_a,
            IP_FAVORITES,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "favorites after repeater removal",
    )
    .await;
    let stale_repeater = favorite(
        &after_repeater_delete,
        "REPEATER",
        &repeater_callsign.to_string(),
    )
    .expect("stale repeater favorite retained");
    assert_eq!(stale_repeater["available"], false);
    assert!(stale_repeater["label"].is_null());
    assert!(stale_repeater["subtitle"].is_null());

    let stale_put = put_favorite(
        &app,
        &format!("{FAVORITES}/REPEATER/{repeater_callsign}"),
        &jar_a,
        IP_FAVORITES,
    )
    .await;
    let err = expect_json(
        stale_put,
        StatusCode::NOT_FOUND,
        "adding a removed repeater is 404",
    )
    .await;
    assert_eq!(err["error"]["code"], "favorite_entity_not_found");

    sqlx::query("DELETE FROM bts_sites WHERE site_key = $1")
        .bind(bts_key)
        .execute(&state.db)
        .await
        .expect("delete bts site");
    let after_bts_delete = expect_json(
        send_json(
            &app,
            Method::GET,
            FAVORITES,
            &jar_a,
            IP_FAVORITES,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "favorites after BTS removal",
    )
    .await;
    let stale_bts = favorite(&after_bts_delete, "BTS_SITE", bts_key).expect("stale BTS favorite");
    assert_eq!(stale_bts["available"], false);
    assert!(stale_bts["label"].is_null());
    assert!(stale_bts["subtitle"].is_null());

    let stale_bts_put = expect_json(
        put_favorite(
            &app,
            &format!("{FAVORITES}/BTS_SITE/{bts_key}"),
            &jar_a,
            IP_FAVORITES,
        )
        .await,
        StatusCode::NOT_FOUND,
        "adding a removed BTS site is 404",
    )
    .await;
    assert_eq!(stale_bts_put["error"]["code"], "favorite_entity_not_found");

    sqlx::query("DELETE FROM stations WHERE id = $1")
        .bind(station_named)
        .execute(&state.db)
        .await
        .expect("delete station");
    let after_station_delete = expect_json(
        send_json(
            &app,
            Method::GET,
            FAVORITES,
            &jar_a,
            IP_FAVORITES,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "favorites after station removal",
    )
    .await;
    let stale_station = favorite(&after_station_delete, "STATION", &station_named.to_string())
        .expect("stale station favorite");
    assert_eq!(stale_station["available"], false);
    assert!(stale_station["label"].is_null());
    assert!(stale_station["subtitle"].is_null());

    let remove = send_json(
        &app,
        Method::DELETE,
        &station_uri,
        &jar_a,
        IP_FAVORITES,
        true,
        None,
    )
    .await;
    expect_json(remove, StatusCode::NO_CONTENT, "delete favorite").await;
    let remove_again = send_json(
        &app,
        Method::DELETE,
        &station_uri,
        &jar_a,
        IP_FAVORITES,
        true,
        None,
    )
    .await;
    expect_json(
        remove_again,
        StatusCode::NO_CONTENT,
        "delete favorite is idempotent",
    )
    .await;
    let final_list = expect_json(
        send_json(
            &app,
            Method::GET,
            FAVORITES,
            &jar_a,
            IP_FAVORITES,
            false,
            None,
        )
        .await,
        StatusCode::OK,
        "final list",
    )
    .await;
    assert_eq!(items(&final_list).len(), 6);
    assert!(
        favorite(&final_list, "STATION", &station_named.to_string()).is_none(),
        "deleted favorite must disappear"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn favorites_validate_types_keys_and_existence(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_user(
        &state.db,
        &state,
        &app,
        IP_FAVORITE_VALIDATION,
        "favorites-validation",
        "favorite validation password",
    )
    .await;
    let station_id = Uuid::new_v4();
    seed_station(&state.db, station_id, Some("Station"), None, None).await;

    for (uri, code) in [
        (
            format!("{FAVORITES}/STATION/not-a-uuid"),
            "invalid_favorite_entity_key",
        ),
        (
            format!("{FAVORITES}/REPEATER/not-a-uuid"),
            "invalid_favorite_entity_key",
        ),
        (
            format!("{FAVORITES}/STATION/{}", Uuid::new_v4()),
            "favorite_entity_not_found",
        ),
        (
            format!("{FAVORITES}/REPEATER/{}", Uuid::new_v4()),
            "favorite_entity_not_found",
        ),
    ] {
        let expected = if code == "invalid_favorite_entity_key" {
            StatusCode::UNPROCESSABLE_ENTITY
        } else {
            StatusCode::NOT_FOUND
        };
        let response = send_json(
            &app,
            Method::PUT,
            &uri,
            &jar,
            IP_FAVORITE_VALIDATION,
            true,
            None,
        )
        .await;
        let err = expect_json(response, expected, &uri).await;
        assert_eq!(err["error"]["code"], code, "{uri}");
    }

    for (bad_type, key) in [
        ("UNKNOWN", station_id.to_string()),
        ("station", station_id.to_string()),
        ("CHANNEL", station_id.to_string()),
    ] {
        let response = send_json(
            &app,
            Method::PUT,
            &format!("{FAVORITES}/{bad_type}/{key}"),
            &jar,
            IP_FAVORITE_VALIDATION,
            true,
            None,
        )
        .await;
        let err = expect_json(response, StatusCode::UNPROCESSABLE_ENTITY, bad_type).await;
        assert_eq!(err["error"]["code"], "invalid_entity_type", "{bad_type}");
    }

    for bad_key in [
        "bad",
        "uke:0123456789ABCDEF",
        "uke:0123456789abcde",
        "uke:0123456789abcdef0",
        "uke:",
        "cell:",
        "cell:abc",
        "cell:-1",
        "office:1",
    ] {
        let response = send_json(
            &app,
            Method::PUT,
            &format!("{FAVORITES}/BTS_SITE/{bad_key}"),
            &jar,
            IP_FAVORITE_VALIDATION,
            true,
            None,
        )
        .await;
        let err = expect_json(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("bad site key {bad_key}"),
        )
        .await;
        assert_eq!(
            err["error"]["code"], "invalid_favorite_entity_key",
            "{bad_key}"
        );
    }

    for missing_key in ["uke:ffffffffffffffff", "cell:999999"] {
        let response = send_json(
            &app,
            Method::PUT,
            &format!("{FAVORITES}/BTS_SITE/{missing_key}"),
            &jar,
            IP_FAVORITE_VALIDATION,
            true,
            None,
        )
        .await;
        let err = expect_json(response, StatusCode::NOT_FOUND, missing_key).await;
        assert_eq!(
            err["error"]["code"], "favorite_entity_not_found",
            "{missing_key}"
        );
    }

    // UUIDs are canonicalized so an uppercase path key stores the same row.
    let uppercase_station = station_id.to_string().to_uppercase();
    let canonical = expect_json(
        send_json(
            &app,
            Method::PUT,
            &format!("{FAVORITES}/STATION/{uppercase_station}"),
            &jar,
            IP_FAVORITE_VALIDATION,
            true,
            None,
        )
        .await,
        StatusCode::CREATED,
        "uppercase uuid canonicalized",
    )
    .await;
    assert_eq!(canonical["entity_key"], station_id.to_string());
    let repeated = expect_json(
        send_json(
            &app,
            Method::PUT,
            &format!("{FAVORITES}/STATION/{station_id}"),
            &jar,
            IP_FAVORITE_VALIDATION,
            true,
            None,
        )
        .await,
        StatusCode::OK,
        "canonical key is idempotent",
    )
    .await;
    assert_eq!(repeated["created_at"], canonical["created_at"]);

    for uri in [
        format!("{FAVORITES}/BOGUS/{station_id}"),
        format!("{FAVORITES}/STATION/not-a-uuid"),
        format!("{FAVORITES}/REPEATER/not-a-uuid"),
        format!("{FAVORITES}/BTS_SITE/bad"),
    ] {
        let response = send_json(
            &app,
            Method::DELETE,
            &uri,
            &jar,
            IP_FAVORITE_VALIDATION,
            true,
            None,
        )
        .await;
        let err = expect_json(response, StatusCode::UNPROCESSABLE_ENTITY, &uri).await;
        let expected_code = if uri.contains("/BOGUS/") {
            "invalid_entity_type"
        } else {
            "invalid_favorite_entity_key"
        };
        assert_eq!(err["error"]["code"], expected_code, "{uri}");
    }

    for uri in [
        format!("{FAVORITES}/STATION/{}", Uuid::new_v4()),
        format!("{FAVORITES}/BTS_SITE/uke:ffffffffffffffff"),
        format!("{FAVORITES}/REPEATER/{}", Uuid::new_v4()),
    ] {
        let response = send_json(
            &app,
            Method::DELETE,
            &uri,
            &jar,
            IP_FAVORITE_VALIDATION,
            true,
            None,
        )
        .await;
        expect_json(response, StatusCode::NO_CONTENT, &uri).await;
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn favorites_enforce_limit_and_user_delete_cascade(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, user_id) = login_user(
        &state.db,
        &state,
        &app,
        IP_FAVORITE_LIMIT,
        "favorite-limit",
        "favorite limit password",
    )
    .await;
    let bts_zero = "cell:0";
    let bts_new = "cell:200";
    seed_bts_site(&state.db, bts_zero, "play").await;
    seed_bts_site(&state.db, bts_new, "plus").await;

    sqlx::query(
        "INSERT INTO user_favorites (user_id, entity_type, entity_key)
         SELECT $1, 'BTS_SITE', 'cell:' || value
         FROM generate_series(0, 199) AS value",
    )
    .bind(user_id)
    .execute(&state.db)
    .await
    .expect("insert 200 favorites");

    let repeated = expect_json(
        send_json(
            &app,
            Method::PUT,
            &format!("{FAVORITES}/BTS_SITE/{bts_zero}"),
            &jar,
            IP_FAVORITE_LIMIT,
            true,
            None,
        )
        .await,
        StatusCode::OK,
        "re-put existing favorite at limit is idempotent",
    )
    .await;
    assert_eq!(repeated["entity_key"], bts_zero);

    let limit_err = expect_json(
        send_json(
            &app,
            Method::PUT,
            &format!("{FAVORITES}/BTS_SITE/{bts_new}"),
            &jar,
            IP_FAVORITE_LIMIT,
            true,
            None,
        )
        .await,
        StatusCode::CONFLICT,
        "201st favorite",
    )
    .await;
    assert_eq!(limit_err["error"]["code"], "favorite_limit_reached");

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM user_favorites WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&state.db)
        .await
        .expect("count favorites");
    assert_eq!(count, 200);

    let removed = send_json(
        &app,
        Method::DELETE,
        &format!("{FAVORITES}/BTS_SITE/cell:1"),
        &jar,
        IP_FAVORITE_LIMIT,
        true,
        None,
    )
    .await;
    expect_json(removed, StatusCode::NO_CONTENT, "free a favorite slot").await;

    let added = expect_json(
        send_json(
            &app,
            Method::PUT,
            &format!("{FAVORITES}/BTS_SITE/{bts_new}"),
            &jar,
            IP_FAVORITE_LIMIT,
            true,
            None,
        )
        .await,
        StatusCode::CREATED,
        "add favorite after freeing a slot",
    )
    .await;
    assert_eq!(added["entity_key"], bts_new);

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user_id)
        .execute(&state.db)
        .await
        .expect("delete user");
    let remaining: i64 =
        sqlx::query_scalar("SELECT count(*) FROM user_favorites WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&state.db)
            .await
            .expect("remaining favorites");
    assert_eq!(remaining, 0);
}
