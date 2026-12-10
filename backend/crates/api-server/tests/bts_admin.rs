//! Admin BTS operator-alias endpoint tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test bts_admin -- --ignored`
//!
//! The admin MNC alias map is a curated override over the matcher's built-in
//! Polish MNC map. These tests pin validation, CSRF/admin enforcement, the
//! upsert-on-duplicate contract, and hard delete.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use api_server::{Role, app};

use common::{CookieJar, body_json, login_as_admin, login_ok, request, seed_user, send, state};

const IP_ALIAS_CRUD: &str = "198.51.100.60";
const IP_ALIAS_FORBIDDEN: &str = "198.51.100.61";

const LIST_URI: &str = "/api/v1/admin/bts/operator-aliases";

fn alias_uri(mcc: i16, mnc: i16) -> String {
    format!("{LIST_URI}/{mcc}/{mnc}")
}

fn alias_count(body: &Value) -> usize {
    body["aliases"].as_array().expect("aliases array").len()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn operator_alias_admin_crud_upserts_validates_and_requires_csrf(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ALIAS_CRUD,
        "alias-admin",
        "alias admin password",
    )
    .await;

    let response = send(
        &app,
        request(Method::GET, LIST_URI, IP_ALIAS_CRUD, &jar, false, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(alias_count(&body_json(response).await), 0);

    // Mutations require the CSRF token even for an authenticated admin.
    let response = send(
        &app,
        request(
            Method::POST,
            LIST_URI,
            IP_ALIAS_CRUD,
            &jar,
            false,
            Some(json!({"mcc": 260, "mnc": 9, "operator_key": "orange"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM bts_operator_mnc_aliases")
        .fetch_one(&state.db)
        .await
        .expect("alias count");
    assert_eq!(rows, 0, "a CSRF failure must not write an alias");

    for payload in [
        json!({"mcc": 260, "mnc": 9, "operator_key": "unknown"}),
        json!({"mcc": 260, "mnc": 9, "operator_key": "nokia"}),
        json!({"mcc": 100, "mnc": 9, "operator_key": "orange"}),
        json!({"mcc": 260, "mnc": 1000, "operator_key": "orange"}),
        json!({"mcc": 260, "mnc": -1, "operator_key": "orange"}),
    ] {
        let response = send(
            &app,
            request(
                Method::POST,
                LIST_URI,
                IP_ALIAS_CRUD,
                &jar,
                true,
                Some(payload.clone()),
            ),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "payload must be rejected: {payload}"
        );
    }

    // `mcc` is optional and defaults to 260; the operator key is normalized to
    // lower case and the optional name is trimmed.
    let response = send(
        &app,
        request(
            Method::POST,
            LIST_URI,
            IP_ALIAS_CRUD,
            &jar,
            true,
            Some(json!({
                "mnc": 9,
                "operator_key": "Orange",
                "operator_name": "  Orange Polska  ",
                "is_active": true
            })),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created = body_json(response).await;
    assert_eq!(created["mcc"], 260);
    assert_eq!(created["mnc"], 9);
    assert_eq!(created["operator_key"], "orange");
    assert_eq!(created["operator_name"], "Orange Polska");
    assert_eq!(created["source_key"], "ADMIN");
    assert_eq!(created["is_active"], true);
    assert_eq!(created["created_by"], admin_id.to_string());

    // A duplicate `(mcc, mnc)` is an upsert, not a conflict.
    let response = send(
        &app,
        request(
            Method::POST,
            LIST_URI,
            IP_ALIAS_CRUD,
            &jar,
            true,
            Some(json!({
                "mcc": 260,
                "mnc": 9,
                "operator_key": "play",
                "operator_name": null,
                "is_active": true
            })),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let upserted = body_json(response).await;
    assert_eq!(upserted["operator_key"], "play");
    assert!(upserted["operator_name"].is_null());
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM bts_operator_mnc_aliases")
        .fetch_one(&state.db)
        .await
        .expect("alias count after upsert");
    assert_eq!(rows, 1, "an upsert must keep exactly one row");

    let response = send(
        &app,
        request(Method::GET, LIST_URI, IP_ALIAS_CRUD, &jar, false, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let listed = body_json(response).await;
    assert_eq!(alias_count(&listed), 1);
    assert_eq!(listed["aliases"][0]["operator_key"], "play");

    // PATCH requires CSRF, rejects an empty body and an unknown operator, and
    // 404s for a missing key.
    let response = send(
        &app,
        request(
            Method::PATCH,
            &alias_uri(260, 9),
            IP_ALIAS_CRUD,
            &jar,
            false,
            Some(json!({"is_active": false})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send(
        &app,
        request(
            Method::PATCH,
            &alias_uri(260, 9),
            IP_ALIAS_CRUD,
            &jar,
            true,
            Some(json!({})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let response = send(
        &app,
        request(
            Method::PATCH,
            &alias_uri(260, 9),
            IP_ALIAS_CRUD,
            &jar,
            true,
            Some(json!({"operator_key": "unknown"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let response = send(
        &app,
        request(
            Method::PATCH,
            &alias_uri(260, 9),
            IP_ALIAS_CRUD,
            &jar,
            true,
            Some(json!({"operator_key": "plus", "is_active": false})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let patched = body_json(response).await;
    assert_eq!(patched["operator_key"], "plus");
    assert_eq!(patched["is_active"], false);

    let response = send(
        &app,
        request(
            Method::PATCH,
            &alias_uri(260, 404),
            IP_ALIAS_CRUD,
            &jar,
            true,
            Some(json!({"is_active": false})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    // DELETE also requires CSRF and is a hard delete.
    let response = send(
        &app,
        request(
            Method::DELETE,
            &alias_uri(260, 9),
            IP_ALIAS_CRUD,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send(
        &app,
        request(
            Method::DELETE,
            &alias_uri(260, 9),
            IP_ALIAS_CRUD,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let response = send(
        &app,
        request(Method::GET, LIST_URI, IP_ALIAS_CRUD, &jar, false, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(alias_count(&body_json(response).await), 0);

    let response = send(
        &app,
        request(
            Method::DELETE,
            &alias_uri(260, 9),
            IP_ALIAS_CRUD,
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
async fn operator_alias_admin_routes_are_admin_only(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    seed_user(
        &state.db,
        "alias-user",
        "alias user password",
        Role::User,
        true,
    )
    .await;
    let mut jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut jar,
        IP_ALIAS_FORBIDDEN,
        "alias-user",
        "alias user password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &app,
        request(Method::GET, LIST_URI, IP_ALIAS_FORBIDDEN, &jar, false, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send(
        &app,
        request(
            Method::POST,
            LIST_URI,
            IP_ALIAS_FORBIDDEN,
            &jar,
            true,
            Some(json!({"mcc": 260, "mnc": 9, "operator_key": "orange"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send(
        &app,
        request(
            Method::PATCH,
            &alias_uri(260, 9),
            IP_ALIAS_FORBIDDEN,
            &jar,
            true,
            Some(json!({"is_active": false})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send(
        &app,
        request(
            Method::DELETE,
            &alias_uri(260, 9),
            IP_ALIAS_FORBIDDEN,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM bts_operator_mnc_aliases")
        .fetch_one(&state.db)
        .await
        .expect("alias count");
    assert_eq!(rows, 0, "a non-admin must never write an alias");

    let anonymous = CookieJar::default();
    let response = send(
        &app,
        request(
            Method::GET,
            LIST_URI,
            IP_ALIAS_FORBIDDEN,
            &anonymous,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}
