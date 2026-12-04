//! Mesh live JSON API and admin opt-out tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test live_mesh -- --ignored`

mod common;

use axum::Router;
use axum::http::header::CACHE_CONTROL;
use axum::http::{HeaderMap, Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use api_server::{Role, app};

use common::{CookieJar, body_json, login_as_admin, login_ok, request, seed_user, send, state};

const IP_UNAUTH: &str = "198.51.100.160";
const IP_LIST: &str = "198.51.100.161";
const IP_FILTER: &str = "198.51.100.162";
const IP_DETAIL: &str = "198.51.100.163";
const IP_ADMIN: &str = "198.51.100.164";
const IP_USER: &str = "198.51.100.165";

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> axum::response::Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    jar: &CookieJar,
    ip: &str,
    body: Value,
) -> axum::response::Response {
    send(app, request(method, uri, ip, jar, true, Some(body))).await
}

async fn seed_mesh(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO live_mesh_nodes
             (source, node_id, node_id_native, long_name, short_name, role, hardware,
              firmware, region, modem_preset, location, altitude_m, precision_m,
              battery_level, voltage, last_seen_at, first_seen_at, raw, license,
              attribution, confidence, row_hash)
         VALUES
             ('MESHTASTIC', '!010b5c24', '17521700', 'W7FED SANDIA', 'SAND',
              'ROUTER', 'PORTDUINO', '2.7.26', 'US', 'LONG_FAST',
              ST_SetSRID(ST_MakePoint(-106.4566784, 35.2059392), 4326)::geography,
              3252, 13, NULL, NULL, now() - interval '1 minute',
              now() - interval '2 hours',
              jsonb_build_object('raw secret', 'must not leak'), 'test licence',
              'Meshtastic MQTT via MeshMap.net', 0.9, repeat('a', 64)),
             ('MESHTASTIC', '!02e741a8', '48710056', 'Sputnik 868', '41a8',
              'CLIENT', 'HELTEC_V3', '2.7.26', 'RU', 'LONG_FAST',
              ST_SetSRID(ST_MakePoint(36.1037824, 55.5155456), 4326)::geography,
              200, 15, 101, 4.347, now() - interval '1 minute',
              now() - interval '2 hours',
              jsonb_build_object('raw secret', 'must not leak'), 'test licence',
              'Meshtastic MQTT via MeshMap.net', 0.9, repeat('b', 64)),
             ('MESHCORE', repeat('c', 64), repeat('c', 64), 'Brett', NULL,
              'CLIENT', NULL, NULL, NULL, NULL,
              ST_SetSRID(ST_MakePoint(-81.2023, 34.1043), 4326)::geography,
              NULL, NULL, NULL, NULL, now() - interval '1 minute',
              now() - interval '2 hours',
              jsonb_build_object('public_key', repeat('c', 64), 'inserted_by',
                                 'uploader key must not leak'),
              'test licence', 'MeshCore Map', 0.95, repeat('d', 64))",
    )
    .execute(pool)
    .await
    .expect("mesh rows");

    // Meshtastic rows older than 8 h and MeshCore rows older than 30 d are not
    // current state even before the maintenance prune runs.
    sqlx::query(
        "INSERT INTO live_mesh_nodes
             (source, node_id, long_name, last_seen_at, raw, license, attribution,
              row_hash)
         VALUES
             ('MESHTASTIC', '!00000001', 'Old mesh', now() - interval '9 hours',
              '{}'::jsonb, 'test', 'test', repeat('e', 64)),
             ('MESHCORE', repeat('f', 64), 'Old core', now() - interval '31 days',
              '{}'::jsonb, 'test', 'test', repeat('f', 64))",
    )
    .execute(pool)
    .await
    .expect("stale mesh rows");
}

fn items(body: &Value) -> &Vec<Value> {
    body["items"].as_array().expect("items array")
}

async fn approve_meshcore(pool: &PgPool) {
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved'
         WHERE key = 'MESHCORE'",
    )
    .execute(pool)
    .await
    .expect("approve MeshCore test source");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_mesh_requires_auth(pool: PgPool) {
    let state = state(pool);
    let app = app(state);

    for uri in ["/api/v1/live/mesh-nodes", "/api/v1/live/mesh-nodes/1"] {
        let response = get(&app, uri, &CookieJar::default(), IP_UNAUTH).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_mesh_meshcore_is_hidden_until_the_source_is_approved(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "mesh-gate-admin",
        "mesh gate password",
    )
    .await;
    seed_mesh(&state.db).await;

    // The migration seeds MESHCORE as disabled/pending, so its rows must not
    // leak through the public list even before the worker runs.
    let response = get(&app, "/api/v1/live/mesh-nodes", &jar, IP_LIST).await;
    let body = body_json(response).await;
    assert_eq!(body["total"], 2);
    assert!(
        items(&body).iter().all(|row| row["source"] != "MESHCORE"),
        "disabled MeshCore rows must be hidden"
    );

    approve_meshcore(&state.db).await;
    let response = get(&app, "/api/v1/live/mesh-nodes", &jar, IP_LIST).await;
    let body = body_json(response).await;
    assert_eq!(body["total"], 3);
    assert!(
        items(&body).iter().any(|row| row["source"] == "MESHCORE"),
        "approved MeshCore rows become visible"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_mesh_list_is_visible_current_and_never_exposes_raw(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "mesh-list-admin",
        "mesh list password",
    )
    .await;
    seed_mesh(&state.db).await;
    approve_meshcore(&state.db).await;

    let response = get(&app, "/api/v1/live/mesh-nodes", &jar, IP_LIST).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("private, max-age=30")
    );
    let body = body_json(response).await;
    assert_eq!(body["total"], 3, "the 8 h / 30 d stale rows are hidden");
    assert_eq!(body["limit"], 500);

    let rows = items(&body);
    let sandia = rows
        .iter()
        .find(|row| row["node_id"] == "!010b5c24")
        .expect("Meshtastic row");
    assert_eq!(sandia["source"], "MESHTASTIC");
    assert_eq!(sandia["node_id_native"], "17521700");
    assert_eq!(sandia["long_name"], "W7FED SANDIA");
    assert_eq!(sandia["role"], "ROUTER");
    assert_eq!(sandia["lat"], 35.2059392);
    assert_eq!(sandia["lon"], -106.4566784);
    assert_eq!(sandia["precision_bits"], 13);
    assert!(sandia["snr"].is_null());
    assert!(sandia["rssi"].is_null());
    assert!(sandia["hops"].is_null());
    for internal in ["raw", "inserted_by", "updated_by", "row_hash"] {
        assert!(
            sandia.get(internal).is_none(),
            "public list must not expose {internal}: {sandia:?}"
        );
    }

    let meshcore = rows
        .iter()
        .find(|row| row["source"] == "MESHCORE")
        .expect("MeshCore row");
    assert_eq!(meshcore["node_id"], "c".repeat(64));
    assert_eq!(meshcore["role"], "CLIENT");
    assert_eq!(
        meshcore["radio_params"],
        Value::Null,
        "raw radio params are typed in the detail response"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_mesh_filters_are_validated_and_applied(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_FILTER,
        "mesh-filter-admin",
        "mesh filter password",
    )
    .await;
    seed_mesh(&state.db).await;
    approve_meshcore(&state.db).await;

    for (query, expected) in [
        ("source=MESHTASTIC", 2),
        ("source=meshcore", 1),
        ("role=ROUTER", 1),
        ("role=CLIENT", 2),
        ("q=SANDIA", 1),
        ("q=17521700", 1),
        ("bbox=-107,35,-106,36", 1),
        ("limit=1", 3),
    ] {
        let response = get(
            &app,
            &format!("/api/v1/live/mesh-nodes?{query}"),
            &jar,
            IP_FILTER,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{query}");
        let body = body_json(response).await;
        assert_eq!(body["total"], expected, "{query}");
        if query == "limit=1" {
            assert_eq!(items(&body).len(), 1);
        }
    }

    for query in [
        "source=NOPE",
        "role=NOT_A_ROLE",
        "bbox=1,2,3",
        "bbox=1,2,3,200",
        "limit=0",
        "limit=5000",
    ] {
        let response = get(
            &app,
            &format!("/api/v1/live/mesh-nodes?{query}"),
            &jar,
            IP_FILTER,
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_mesh_detail_rejects_as_of_and_hides_raw(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DETAIL,
        "mesh-detail-admin",
        "mesh detail password",
    )
    .await;
    seed_mesh(&state.db).await;

    let id: i64 = sqlx::query_scalar(
        "SELECT id FROM live_mesh_nodes WHERE source = 'MESHTASTIC' \
         AND node_id = '!02e741a8'",
    )
    .fetch_one(&state.db)
    .await
    .expect("detail id");

    let response = get(
        &app,
        &format!("/api/v1/live/mesh-nodes/{id}"),
        &jar,
        IP_DETAIL,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["node_id"], "!02e741a8");
    assert_eq!(body["battery_pct"], 101);
    assert_eq!(body["voltage_v"], 4.347);
    assert_eq!(body["precision_bits"], 15);
    assert!(body["first_seen_at"].is_string());
    assert!(body.get("raw").is_none());
    assert!(body.get("inserted_by").is_none());

    let stale_id: i64 = sqlx::query_scalar(
        "SELECT id FROM live_mesh_nodes WHERE source = 'MESHTASTIC' \
         AND node_id = '!00000001'",
    )
    .fetch_one(&state.db)
    .await
    .expect("stale id");
    let response = get(
        &app,
        &format!("/api/v1/live/mesh-nodes/{stale_id}"),
        &jar,
        IP_DETAIL,
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::NOT_FOUND,
        "a stale row is not current state"
    );

    for uri in [
        "/api/v1/live/mesh-nodes?as_of=2026-09-30".to_string(),
        format!("/api/v1/live/mesh-nodes/{id}?as_of=2026-09-30"),
    ] {
        let response = get(&app, &uri, &jar, IP_DETAIL).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(
            body_json(response).await["error"]["message"],
            "as_of is not supported for live data"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_mesh_summary_counts_visible_sources(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "mesh-summary-admin",
        "mesh summary password",
    )
    .await;
    seed_mesh(&state.db).await;
    approve_meshcore(&state.db).await;

    let response = get(&app, "/api/v1/live/summary", &jar, IP_LIST).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["mesh_nodes"]["total"], 3);
    assert_eq!(body["mesh_nodes"]["meshtastic"], 2);
    assert_eq!(body["mesh_nodes"]["meshcore"], 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_optouts_are_admin_only_and_delete_live_and_history(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (admin_jar, admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN,
        "mesh-optout-admin",
        "mesh optout password",
    )
    .await;

    seed_user(
        &state.db,
        "mesh-optout-user",
        "mesh optout user password",
        Role::User,
        true,
    )
    .await;
    let mut user_jar = CookieJar::default();
    login_ok(
        &state,
        &app,
        &mut user_jar,
        IP_USER,
        "mesh-optout-user",
        "mesh optout user password",
    )
    .await;
    clear_csrf_cookie(&mut user_jar);

    seed_mesh(&state.db).await;

    let list = get(&app, "/api/v1/admin/mesh-optouts", &user_jar, IP_USER).await;
    assert_eq!(list.status(), StatusCode::FORBIDDEN);

    let payload = json!({
        "source": "MESHTASTIC",
        "node_id": "!010b5c24",
        "reason": "owner request",
        "evidence_url": "https://support.example/ticket/1"
    });
    let response = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/mesh-optouts",
        &user_jar,
        IP_USER,
        payload.clone(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // Add history before the admin opts the node out; it must disappear too.
    sqlx::query(
        "INSERT INTO mesh_node_positions (source, node_id, observed_at, location)
         VALUES ('MESHTASTIC', '!010b5c24', now(),
                 ST_SetSRID(ST_MakePoint(-106.4566784, 35.2059392), 4326)::geography)",
    )
    .execute(&state.db)
    .await
    .expect("history");

    let response = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/mesh-optouts",
        &admin_jar,
        IP_ADMIN,
        payload,
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = body_json(response).await;
    assert_eq!(body["source"], "MESHTASTIC");
    assert_eq!(body["node_id"], "!010b5c24");
    assert_eq!(body["status"], "ACTIVE");
    assert_eq!(body["created_by"], admin_id.to_string());
    let optout_id = body["id"].as_i64().expect("optout id");

    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM live_mesh_nodes WHERE node_id = '!010b5c24'"
        )
        .fetch_one(&state.db)
        .await
        .expect("live count"),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM mesh_node_positions WHERE node_id = '!010b5c24'"
        )
        .fetch_one(&state.db)
        .await
        .expect("history count"),
        0
    );

    let response = get(&app, "/api/v1/live/mesh-nodes", &admin_jar, IP_ADMIN).await;
    let body = body_json(response).await;
    assert!(
        items(&body).iter().all(|row| row["node_id"] != "!010b5c24"),
        "the opt-out filters the public API too"
    );

    let response = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/v1/admin/mesh-optouts/{optout_id}"),
            IP_ADMIN,
            &admin_jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let (status, revoked_by, revoked_at): (
        String,
        Option<uuid::Uuid>,
        Option<chrono::DateTime<chrono::Utc>>,
    ) = sqlx::query_as(
        "SELECT status, revoked_by, revoked_at FROM mesh_node_optouts WHERE id = $1",
    )
    .bind(optout_id)
    .fetch_one(&state.db)
    .await
    .expect("optout status");
    assert_eq!(status, "REVOKED");
    assert_eq!(revoked_by, Some(admin_id));
    assert!(revoked_at.is_some(), "revocation must persist a timestamp");

    let list = get(&app, "/api/v1/admin/mesh-optouts", &admin_jar, IP_ADMIN).await;
    let body = body_json(list).await;
    let revoked = body["optouts"]
        .as_array()
        .expect("optouts")
        .iter()
        .find(|row| row["id"] == optout_id)
        .expect("revoked row");
    assert_eq!(revoked["revoked_by"], admin_id.to_string());
    assert_eq!(revoked["revoked_by_username"], "mesh-optout-admin");

    // Re-activating the same public key clears the revocation lifecycle fields.
    let response = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/mesh-optouts",
        &admin_jar,
        IP_ADMIN,
        json!({
            "source": "MESHTASTIC",
            "node_id": "!010b5c24",
            "reason": "owner request repeated",
        }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = body_json(response).await;
    assert_eq!(body["id"].as_i64(), Some(optout_id));
    assert_eq!(body["status"], "ACTIVE");
    assert!(body["revoked_at"].is_null());
    assert!(body["revoked_by"].is_null());
    assert!(body["revoked_by_username"].is_null());

    // Validation: unknown sources, bad ids, and unknown rows are rejected.
    for payload in [
        json!({"source": "NOPE", "node_id": "!010b5c24"}),
        json!({"source": "MESHTASTIC", "node_id": "not-a-node"}),
        json!({"source": "MESHCORE", "node_id": "abc"}),
    ] {
        let response = send_json(
            &app,
            Method::POST,
            "/api/v1/admin/mesh-optouts",
            &admin_jar,
            IP_ADMIN,
            payload,
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    let response = send(
        &app,
        request(
            Method::DELETE,
            "/api/v1/admin/mesh-optouts/999999",
            IP_ADMIN,
            &admin_jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
}

fn clear_csrf_cookie(jar: &mut CookieJar) {
    // The user jar is only used to prove the admin router rejects non-admins;
    // the request helper adds the CSRF header when the cookie exists.
    let _ = jar;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_mesh_etag_returns_304_for_an_unchanged_body(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "mesh-etag-admin",
        "mesh etag password",
    )
    .await;
    seed_mesh(&state.db).await;
    approve_meshcore(&state.db).await;

    let response = get(&app, "/api/v1/live/mesh-nodes", &jar, IP_LIST).await;
    let etag = response
        .headers()
        .get("etag")
        .and_then(|value| value.to_str().ok())
        .expect("etag")
        .to_string();
    body_json(response).await;

    let mut headers = HeaderMap::new();
    headers.insert("if-none-match", etag.parse().expect("etag header"));
    let mut request = request(
        Method::GET,
        "/api/v1/live/mesh-nodes",
        IP_LIST,
        &jar,
        false,
        None,
    );
    request.headers_mut().extend(headers);
    let response = send(&app, request).await;
    assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
}
