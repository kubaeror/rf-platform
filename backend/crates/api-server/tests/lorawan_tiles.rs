//! Phase C7 LoRaWAN gateway MVT tile tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test lorawan_tiles -- --ignored`

mod common;

use axum::Router;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, IF_NONE_MATCH};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt;
use serde_json::json;
use sha2::Digest;
use sqlx::PgPool;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_RENDER: &str = "198.51.100.93";
const IP_AS_OF: &str = "198.51.100.94";

const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";
const CURRENT_CACHE_CONTROL: &str = "private, max-age=60";
const ATTRIBUTION: &str = "Packet Broker Mapper API — The Things Network / The Things Industries and contributing network operators. Data shown as published by the operators.";

struct GatewaySeed<'a> {
    external_id: &'a str,
    gateway_id: &'a str,
    lat: f64,
    lon: f64,
    hidden_at: Option<&'a str>,
    retired_at: Option<&'a str>,
}

async fn insert_gateway(pool: &PgPool, seed: GatewaySeed<'_>) {
    let raw = json!({
        "id": seed.gateway_id,
        "administrativeContact": {"email": "secret-contact@example.invalid"},
        "technicalContact": {"email": "secret-contact@example.invalid"}
    });

    sqlx::query(
        "INSERT INTO lorawan_gateways
             (external_id, net_id, tenant_id, gateway_id, eui, latitude, longitude,
              geom, altitude_m, accuracy_m, online, antenna_placement, antenna_count,
              frequency_plan, frequency_plan_source, source_updated_at, first_seen_at,
              last_synced_at, hidden_at, retired_at, raw, raw_hash, attribution)
         VALUES
             ($1, '000013', 'ttn', $2, '0000000000000001', $3, $4,
              ST_SetSRID(ST_MakePoint($4, $3), 4326)::geography,
              120.0, 5.0, true, 'OUTDOOR', 1, 'EU_863_870', 'inferred_pl',
              '2026-12-04T09:18:32Z', '2026-11-01T00:00:00Z',
              '2026-12-04T10:00:00Z', $5::timestamptz, $6::timestamptz,
              $7, 'test-hash', $8)",
    )
    .bind(seed.external_id)
    .bind(seed.gateway_id)
    .bind(seed.lat)
    .bind(seed.lon)
    .bind(seed.hidden_at)
    .bind(seed.retired_at)
    .bind(raw)
    .bind(ATTRIBUTION)
    .execute(pool)
    .await
    .expect("insert LoRaWAN gateway");
}

async fn seed_gateways(pool: &PgPool) {
    insert_gateway(
        pool,
        GatewaySeed {
            external_id: "pb:000013:ttn:test-gw-01",
            gateway_id: "test-gw-01",
            lat: 52.0,
            lon: 21.0,
            hidden_at: None,
            retired_at: None,
        },
    )
    .await;
    insert_gateway(
        pool,
        GatewaySeed {
            external_id: "pb:000013:ttn:test-gw-hidden",
            gateway_id: "test-gw-hidden",
            lat: 52.1,
            lon: 21.1,
            hidden_at: Some("2026-12-03T00:00:00Z"),
            retired_at: None,
        },
    )
    .await;
    insert_gateway(
        pool,
        GatewaySeed {
            external_id: "pb:000013:ttn:test-gw-retired",
            gateway_id: "test-gw-retired",
            lat: 52.2,
            lon: 21.2,
            hidden_at: Some("2026-12-02T00:00:00Z"),
            retired_at: Some("2026-12-03T00:00:00Z"),
        },
    )
    .await;
    // `retired_at` alone must hide a row even when `hidden_at` is null.
    insert_gateway(
        pool,
        GatewaySeed {
            external_id: "pb:000013:ttn:test-gw-retired-only",
            gateway_id: "test-gw-retired-only",
            lat: 52.3,
            lon: 21.3,
            hidden_at: None,
            retired_at: Some("2026-12-03T00:00:00Z"),
        },
    )
    .await;
}

async fn set_lorawan_gate(pool: &PgPool, enabled: bool, license_status: &str) {
    sqlx::query(
        "UPDATE source_catalog SET enabled = $1, license_status = $2
         WHERE key = 'LORAWAN'",
    )
    .bind(enabled)
    .bind(license_status)
    .execute(pool)
    .await
    .expect("set the LORAWAN gate for the test");
}

async fn approve_lorawan(pool: &PgPool) {
    set_lorawan_gate(pool, true, "approved").await;
}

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

fn body_contains(bytes: &[u8], needle: &str) -> bool {
    String::from_utf8_lossy(bytes).contains(needle)
}

fn header(response: &Response, name: axum::http::header::HeaderName) -> Option<&str> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn lorawan_tile_is_empty_while_the_source_is_pending(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RENDER,
        "lorawan-tile-pending-admin",
        "lorawan tile pending password",
    )
    .await;
    seed_gateways(&state.db).await;

    let uri = "/api/v1/map/tiles/lorawan_gateways/0/0/0.mvt";

    for (enabled, license_status, context) in [
        (false, "pending", "disabled/pending"),
        (true, "pending", "enabled but licence pending"),
        (false, "approved", "approved but source disabled"),
    ] {
        set_lorawan_gate(&state.db, enabled, license_status).await;
        let response = get(&app, uri, &jar, IP_RENDER, HeaderMap::new()).await;
        assert_eq!(response.status(), StatusCode::OK, "{context}");
        assert_eq!(
            header(&response, CONTENT_TYPE),
            Some(MVT_CONTENT_TYPE),
            "{context}"
        );
        assert!(
            body_bytes(response).await.is_empty(),
            "{context}: the tile must stay empty even with rows present"
        );
    }

    // Both halves of the gate together render the layer.
    set_lorawan_gate(&state.db, true, "approved").await;
    let response = get(&app, uri, &jar, IP_RENDER, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = body_bytes(response).await;
    assert!(
        !bytes.is_empty(),
        "enabled and approved must render a non-empty tile"
    );
    assert!(body_contains(&bytes, "lorawan_gateways"));
    assert!(body_contains(&bytes, "test-gw-01"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn approved_lorawan_tile_renders_current_gateways_and_properties(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RENDER,
        "lorawan-tile-admin",
        "lorawan tile password",
    )
    .await;
    seed_gateways(&state.db).await;
    approve_lorawan(&state.db).await;

    let uri = "/api/v1/map/tiles/lorawan_gateways/0/0/0.mvt";
    let response = get(&app, uri, &jar, IP_RENDER, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    assert_eq!(header(&response, CONTENT_TYPE), Some(MVT_CONTENT_TYPE));
    assert_eq!(
        header(&response, CACHE_CONTROL),
        Some(CURRENT_CACHE_CONTROL)
    );

    let bytes = body_bytes(response).await;
    assert!(!bytes.is_empty(), "{uri} must return a non-empty tile");
    assert!(
        body_contains(&bytes, "lorawan_gateways"),
        "the tile must contain the ASCII layer name"
    );
    assert!(
        body_contains(&bytes, "test-gw-01"),
        "the approved visible gateway must render"
    );

    for property in [
        "external_id",
        "gateway_id",
        "net_id",
        "tenant_id",
        "eui",
        "online",
        "antenna_placement",
        "antenna_count",
        "altitude_m",
        "frequency_plan",
        "frequency_plan_source",
        "source_updated_at",
    ] {
        assert!(
            body_contains(&bytes, property),
            "the tile must expose {property}"
        );
    }
    assert!(body_contains(&bytes, "EU_863_870"));
    assert!(body_contains(&bytes, "inferred_pl"));

    for marker in [
        "test-gw-hidden",
        "test-gw-retired",
        "test-gw-retired-only",
        "secret-contact",
    ] {
        assert!(
            !body_contains(&bytes, marker),
            "{marker} must never reach the tile"
        );
    }

    let etag = format!("\"{}\"", hex::encode(sha2::Sha256::digest(&bytes)));
    let mut headers = HeaderMap::new();
    headers.insert(IF_NONE_MATCH, etag.parse().expect("ETag header"));
    let response = get(&app, uri, &jar, IP_RENDER, headers).await;
    assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn lorawan_tile_is_current_only_and_requires_auth(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_AS_OF,
        "lorawan-tile-as-of-admin",
        "lorawan tile as of password",
    )
    .await;
    approve_lorawan(&state.db).await;

    let uri = "/api/v1/map/tiles/lorawan_gateways/0/0/0.mvt?as_of=2026-01-01";
    let response = get(&app, uri, &jar, IP_AS_OF, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = body_json(response).await;
    assert_eq!(
        body["error"]["message"],
        "as_of is not supported for current data"
    );

    let unauthenticated = get(
        &app,
        "/api/v1/map/tiles/lorawan_gateways/0/0/0.mvt",
        &CookieJar::default(),
        IP_AS_OF,
        HeaderMap::new(),
    )
    .await;
    assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);
}
