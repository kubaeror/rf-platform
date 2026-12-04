//! APRS MVT tile tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test live_aprs_tiles -- --ignored`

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

const IP_TILE: &str = "198.51.100.140";
const IP_AS_OF: &str = "198.51.100.141";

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

async fn seed_aprs(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO live_aprs
             (callsign, base_callsign, ssid, packet_type, lat, lon, location,
              altitude_m, speed_kmh, course_deg, symbol_table, symbol_code,
              weather, last_seen_at, confidence, raw)
         VALUES
             ('SQ9IAB-13', 'SQ9IAB', '13', 'WEATHER', 49.9815, 20.072167,
              ST_SetSRID(ST_MakePoint(20.072167, 49.9815), 4326)::geography,
              NULL, NULL, NULL, '/', '_',
              '{\"temp_c\":0.56}'::jsonb, now() - interval '1 minute', 'HIGH',
              '{}'::jsonb),
             ('STALE', 'STALE', NULL, 'POSITION', 52.0, 21.0,
              ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
              NULL, NULL, NULL, '/', '#',
              NULL, now() - interval '30 hours', 'HIGH', '{}'::jsonb)",
    )
    .execute(pool)
    .await
    .expect("APRS rows");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_aprs_tile_is_non_empty_current_and_cacheable(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_TILE,
        "aprs-tile-admin",
        "aprs tile password",
    )
    .await;
    seed_aprs(&state.db).await;

    let uri = "/api/v1/map/tiles/live_aprs/0/0/0.mvt";
    let response = get(&app, uri, &jar, IP_TILE, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    assert_eq!(header(&response, CONTENT_TYPE), Some(MVT_CONTENT_TYPE));
    assert_eq!(header(&response, CACHE_CONTROL), Some(LIVE_CACHE_CONTROL));

    let bytes = body_bytes(response).await;
    assert!(!bytes.is_empty(), "{uri} must return a non-empty tile");
    assert!(
        String::from_utf8_lossy(&bytes).contains("live_aprs"),
        "{uri} must contain the ASCII layer name"
    );
    assert!(
        !String::from_utf8_lossy(&bytes).contains("STALE"),
        "{uri} must exclude rows outside the 24 h current-state window"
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
async fn live_aprs_tile_rejects_as_of(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_AS_OF,
        "aprs-tile-as-of-admin",
        "aprs tile as of password",
    )
    .await;

    let response = get(
        &app,
        "/api/v1/map/tiles/live_aprs/0/0/0.mvt?as_of=2026-09-30",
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
}
