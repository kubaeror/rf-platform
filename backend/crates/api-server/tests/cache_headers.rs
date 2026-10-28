//! HTTP cache policy tests.
//!
//! These tests need a live PostGIS database and Redis. Run them with:
//!
//! ```text
//! DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
//! REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test cache_headers -- --ignored
//! ```

mod common;

use axum::Router;
use axum::http::header::{CACHE_CONTROL, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt;
use sqlx::PgPool;

use api_server::app;

use common::{CookieJar, request, send, state};

const IP_TILE: &str = "203.0.113.90";
const IP_HISTORY: &str = "203.0.113.91";
const IP_CONDITIONAL: &str = "203.0.113.92";
const IP_JSON: &str = "203.0.113.93";

const TILE_URI: &str = "/api/v1/map/tiles/stations/0/0/0.mvt";
const HISTORICAL_TILE_URI: &str = "/api/v1/map/tiles/stations/0/0/0.mvt?as_of=2026-09-30";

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

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn tile_responses_have_etag_and_cache_control(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = common::login_as_admin(
        &state.db,
        &state,
        &app,
        IP_TILE,
        "cache-tile-admin",
        "cache tile password",
    )
    .await;

    let response = get(&app, TILE_URI, &jar, IP_TILE, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK);

    let etag = header(&response, ETAG);
    assert!(etag.is_some(), "tile responses must carry an ETag");
    assert_eq!(
        header(&response, CACHE_CONTROL),
        Some("private, max-age=60"),
        "live tiles are private and cacheable for a minute"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn historical_tiles_are_immutable_for_a_day(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = common::login_as_admin(
        &state.db,
        &state,
        &app,
        IP_HISTORY,
        "cache-history-admin",
        "cache history password",
    )
    .await;

    let response = get(
        &app,
        HISTORICAL_TILE_URI,
        &jar,
        IP_HISTORY,
        HeaderMap::new(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        header(&response, ETAG).is_some(),
        "historical tile responses must carry an ETag"
    );
    assert_eq!(
        header(&response, CACHE_CONTROL),
        Some("private, max-age=86400, immutable"),
        "historical tiles are immutable snapshots"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn conditional_tile_request_returns_304(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = common::login_as_admin(
        &state.db,
        &state,
        &app,
        IP_CONDITIONAL,
        "cache-conditional-admin",
        "cache conditional password",
    )
    .await;

    let first = get(&app, TILE_URI, &jar, IP_CONDITIONAL, HeaderMap::new()).await;
    assert_eq!(first.status(), StatusCode::OK);
    let etag = header(&first, ETAG)
        .expect("first tile response must carry an ETag")
        .to_string();

    let mut headers = HeaderMap::new();
    headers.insert(
        IF_NONE_MATCH,
        etag.parse().expect("valid If-None-Match header"),
    );
    let second = get(&app, TILE_URI, &jar, IP_CONDITIONAL, headers).await;

    assert_eq!(second.status(), StatusCode::NOT_MODIFIED);
    assert_eq!(
        header(&second, ETAG),
        Some(etag.as_str()),
        "304 responses must repeat the ETag"
    );
    assert_eq!(
        header(&second, CACHE_CONTROL),
        Some("private, max-age=60"),
        "304 responses must repeat the cache policy"
    );
    assert!(
        body_bytes(second).await.is_empty(),
        "304 responses must have an empty body"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn json_responses_are_no_store(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = common::login_as_admin(
        &state.db,
        &state,
        &app,
        IP_JSON,
        "cache-json-admin",
        "cache json password",
    )
    .await;

    let response = get(&app, "/api/v1/stations", &jar, IP_JSON, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header(&response, CACHE_CONTROL),
        Some("no-store"),
        "JSON responses must not be cached"
    );
}
