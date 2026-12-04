//! Mesh MVT tile tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test live_mesh_tiles -- --ignored`

mod common;

use axum::Router;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, IF_NONE_MATCH};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt;
use sha2::Digest;
use sqlx::PgPool;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_TILE: &str = "198.51.100.170";
const IP_AS_OF: &str = "198.51.100.171";

const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";
const LIVE_CACHE_CONTROL: &str = "private, max-age=30";

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str, headers: HeaderMap) -> Response {
    let mut request = request(Method::GET, uri, ip, jar, false, None);
    request.headers_mut().extend(headers);
    send(app, request).await
}

async fn body_bytes(response: Response) -> Vec<u8> {
    response
        .into_body()
        .collect()
        .await
        .expect("collect body")
        .to_bytes()
        .to_vec()
}

fn header(response: &Response, name: axum::http::header::HeaderName) -> Option<&str> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
}

async fn seed_visible(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO live_mesh_nodes
             (source, node_id, long_name, role, battery_level, confidence,
              location, last_seen_at, raw, license, attribution, row_hash)
         VALUES
             ('MESHTASTIC', '!010b5c24', 'W7FED SANDIA', 'ROUTER', 55, 0.9,
              ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
              now() - interval '1 minute', '{}'::jsonb,
              'test', 'Meshtastic MQTT via MeshMap.net', repeat('a', 64)),
             ('MESHCORE', repeat('c', 64), 'Brett', 'CLIENT', NULL, 0.95,
              ST_SetSRID(ST_MakePoint(21.1, 52.1), 4326)::geography,
              now() - interval '1 minute', '{}'::jsonb,
              'test', 'MeshCore Map', repeat('b', 64))",
    )
    .execute(pool)
    .await
    .expect("visible mesh rows");
}

async fn seed_optout_only(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO live_mesh_nodes
             (source, node_id, long_name, role, location, last_seen_at, raw,
              license, attribution, row_hash)
         VALUES
             ('MESHTASTIC', '!010b5c24', 'W7FED SANDIA', 'ROUTER',
              ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
              now() - interval '1 minute', '{}'::jsonb,
              'test', 'test', repeat('a', 64))",
    )
    .execute(pool)
    .await
    .expect("mesh row");
    sqlx::query(
        "INSERT INTO mesh_node_optouts (source, node_id, reason)
         VALUES ('MESHTASTIC', '!010b5c24', 'owner request')",
    )
    .execute(pool)
    .await
    .expect("opt-out");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn mesh_tile_is_non_empty_current_and_cacheable(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_TILE,
        "mesh-tile-admin",
        "mesh tile password",
    )
    .await;

    // An opt-out row is invisible even when it is otherwise current.
    seed_optout_only(&state.db).await;
    let uri = "/api/v1/map/tiles/mesh_nodes/0/0/0.mvt";
    let response = get(&app, uri, &jar, IP_TILE, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    let bytes = body_bytes(response).await;
    assert!(
        bytes.is_empty(),
        "an opt-out must not render in the mesh tile"
    );

    sqlx::query("DELETE FROM mesh_node_optouts")
        .execute(&state.db)
        .await
        .expect("clear optout");
    sqlx::query("DELETE FROM live_mesh_nodes")
        .execute(&state.db)
        .await
        .expect("clear optout-only row");
    seed_visible(&state.db).await;

    let response = get(&app, uri, &jar, IP_TILE, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    assert_eq!(header(&response, CONTENT_TYPE), Some(MVT_CONTENT_TYPE));
    assert_eq!(header(&response, CACHE_CONTROL), Some(LIVE_CACHE_CONTROL));

    let bytes = body_bytes(response).await;
    assert!(!bytes.is_empty(), "{uri} must return a non-empty tile");
    assert!(
        String::from_utf8_lossy(&bytes).contains("mesh_nodes"),
        "{uri} must contain the ASCII layer name"
    );

    let etag = format!("\"{}\"", hex::encode(sha2::Sha256::digest(&bytes)));
    let mut request_headers = HeaderMap::new();
    request_headers.insert(IF_NONE_MATCH, etag.parse().expect("etag header"));
    let response = get(&app, uri, &jar, IP_TILE, request_headers).await;
    assert_eq!(response.status(), StatusCode::NOT_MODIFIED);

    let response = get(&app, uri, &CookieJar::default(), IP_TILE, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn mesh_tile_hides_stale_rows_and_rejects_as_of(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_AS_OF,
        "mesh-tile-as-of-admin",
        "mesh tile as of password",
    )
    .await;

    sqlx::query(
        "INSERT INTO live_mesh_nodes
             (source, node_id, long_name, role, location, last_seen_at, raw,
              license, attribution, row_hash)
         VALUES
             ('MESHTASTIC', '!00000001', 'Old mesh', 'ROUTER',
              ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
              now() - interval '9 hours', '{}'::jsonb,
              'test', 'test', repeat('e', 64)),
             ('MESHCORE', repeat('f', 64), 'Old core', 'CLIENT',
              ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
              now() - interval '31 days', '{}'::jsonb,
              'test', 'test', repeat('f', 64))",
    )
    .execute(&state.db)
    .await
    .expect("stale rows");

    let response = get(
        &app,
        "/api/v1/map/tiles/mesh_nodes/0/0/0.mvt?as_of=2026-09-30",
        &jar,
        IP_AS_OF,
        HeaderMap::new(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = body_json(response).await;
    assert_eq!(
        body["error"]["message"],
        "as_of is not supported for live data"
    );

    // The stale rows alone must render an empty tile.
    let response = get(
        &app,
        "/api/v1/map/tiles/mesh_nodes/0/0/0.mvt",
        &jar,
        IP_AS_OF,
        HeaderMap::new(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        body_bytes(response).await.is_empty(),
        "stale Meshtastic and MeshCore rows must not render"
    );

    seed_visible(&state.db).await;
    let response = get(
        &app,
        "/api/v1/map/tiles/mesh_nodes/0/0/0.mvt",
        &jar,
        IP_AS_OF,
        HeaderMap::new(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = body_bytes(response).await;
    assert!(!bytes.is_empty(), "fresh rows render after the stale check");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn mesh_tile_hides_meshcore_until_the_source_is_approved(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_AS_OF,
        "mesh-tile-gate-admin",
        "mesh tile gate password",
    )
    .await;

    sqlx::query(
        "INSERT INTO live_mesh_nodes
             (source, node_id, long_name, role, location, last_seen_at, raw,
              license, attribution, row_hash)
         VALUES
             ('MESHCORE', repeat('c', 64), 'Gated MeshCore', 'CLIENT',
              ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
              now() - interval '1 minute', '{}'::jsonb,
              'test', 'test', repeat('c', 64))",
    )
    .execute(&state.db)
    .await
    .expect("MeshCore row");

    let uri = "/api/v1/map/tiles/mesh_nodes/0/0/0.mvt";
    let response = get(&app, uri, &jar, IP_AS_OF, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        body_bytes(response).await.is_empty(),
        "disabled MeshCore must not render"
    );

    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved'
         WHERE key = 'MESHCORE'",
    )
    .execute(&state.db)
    .await
    .expect("approve MeshCore");

    let response = get(&app, uri, &jar, IP_AS_OF, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        !body_bytes(response).await.is_empty(),
        "approved MeshCore renders"
    );
}
