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
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH, VARY};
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
const IP_WEAK: &str = "203.0.113.94";
const IP_MULTI: &str = "203.0.113.95";
const IP_VARY: &str = "203.0.113.96";
const IP_STALE: &str = "203.0.113.97";
const IP_STAR: &str = "203.0.113.98";
const IP_WEAK_STALE: &str = "203.0.113.99";
const IP_QUOTED: &str = "203.0.113.100";
const IP_MULTI_LINES: &str = "203.0.113.101";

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
async fn weak_etag_returns_304(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = common::login_as_admin(
        &state.db,
        &state,
        &app,
        IP_WEAK,
        "cache-weak-admin",
        "cache weak password",
    )
    .await;

    let first = get(&app, TILE_URI, &jar, IP_WEAK, HeaderMap::new()).await;
    assert_eq!(first.status(), StatusCode::OK);
    let etag = header(&first, ETAG)
        .expect("first tile response must carry an ETag")
        .to_string();

    let mut headers = HeaderMap::new();
    headers.insert(
        IF_NONE_MATCH,
        format!("W/{etag}")
            .parse()
            .expect("valid weak If-None-Match header"),
    );
    let second = get(&app, TILE_URI, &jar, IP_WEAK, headers).await;

    assert_eq!(
        second.status(),
        StatusCode::NOT_MODIFIED,
        "a weak validator matching the current ETag must return 304"
    );
    assert_eq!(header(&second, ETAG), Some(etag.as_str()));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn weak_stale_etag_returns_200(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = common::login_as_admin(
        &state.db,
        &state,
        &app,
        IP_WEAK_STALE,
        "cache-weak-stale-admin",
        "cache weak stale password",
    )
    .await;

    let mut headers = HeaderMap::new();
    headers.insert(
        IF_NONE_MATCH,
        "W/\"definitely-not-the-current-etag\""
            .parse()
            .expect("valid weak stale If-None-Match header"),
    );
    let response = get(&app, TILE_URI, &jar, IP_WEAK_STALE, headers).await;

    assert_eq!(
        response.status(),
        StatusCode::OK,
        "a weak validator that does not match the current ETag must return 200"
    );
    assert!(header(&response, ETAG).is_some());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn multiple_if_none_match_header_lines_return_304(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = common::login_as_admin(
        &state.db,
        &state,
        &app,
        IP_MULTI_LINES,
        "cache-multi-lines-admin",
        "cache multi lines password",
    )
    .await;

    let first = get(&app, TILE_URI, &jar, IP_MULTI_LINES, HeaderMap::new()).await;
    assert_eq!(first.status(), StatusCode::OK);
    let etag = header(&first, ETAG)
        .expect("first tile response must carry an ETag")
        .to_string();

    let mut request = request(Method::GET, TILE_URI, IP_MULTI_LINES, &jar, false, None);
    request
        .headers_mut()
        .append(IF_NONE_MATCH, "\"stale-one\"".parse().unwrap());
    request
        .headers_mut()
        .append(IF_NONE_MATCH, "\"stale-two\"".parse().unwrap());
    request
        .headers_mut()
        .append(IF_NONE_MATCH, etag.parse().unwrap());
    let second = send(&app, request).await;

    assert_eq!(
        second.status(),
        StatusCode::NOT_MODIFIED,
        "every If-None-Match header line must be considered"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn quoted_candidate_containing_a_comma_is_not_split_into_a_match(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = common::login_as_admin(
        &state.db,
        &state,
        &app,
        IP_QUOTED,
        "cache-quoted-admin",
        "cache quoted password",
    )
    .await;

    let first = get(&app, TILE_URI, &jar, IP_QUOTED, HeaderMap::new()).await;
    assert_eq!(first.status(), StatusCode::OK);
    let etag = header(&first, ETAG)
        .expect("first tile response must carry an ETag")
        .to_string();

    // The comma belongs to a single quoted candidate. A naive comma split
    // would manufacture a matching `"..."` fragment and wrongly return 304.
    let mut headers = HeaderMap::new();
    headers.insert(
        IF_NONE_MATCH,
        format!("\"a, {etag}")
            .parse()
            .expect("valid quoted If-None-Match header"),
    );
    let second = get(&app, TILE_URI, &jar, IP_QUOTED, headers).await;

    assert_eq!(
        second.status(),
        StatusCode::OK,
        "a comma inside a quoted candidate must not split into a false match"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn multi_value_if_none_match_returns_304(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = common::login_as_admin(
        &state.db,
        &state,
        &app,
        IP_MULTI,
        "cache-multi-admin",
        "cache multi password",
    )
    .await;

    let first = get(&app, TILE_URI, &jar, IP_MULTI, HeaderMap::new()).await;
    assert_eq!(first.status(), StatusCode::OK);
    let etag = header(&first, ETAG)
        .expect("first tile response must carry an ETag")
        .to_string();

    let mut headers = HeaderMap::new();
    headers.insert(
        IF_NONE_MATCH,
        format!("\"stale\", {etag}")
            .parse()
            .expect("valid multi-value If-None-Match header"),
    );
    let second = get(&app, TILE_URI, &jar, IP_MULTI, headers).await;
    assert_eq!(
        second.status(),
        StatusCode::NOT_MODIFIED,
        "a matching value in a comma-separated list must return 304"
    );

    let mut headers = HeaderMap::new();
    headers.insert(
        IF_NONE_MATCH,
        format!("W/\"stale-weak\", W/{etag}")
            .parse()
            .expect("valid multi-value weak If-None-Match header"),
    );
    let third = get(&app, TILE_URI, &jar, IP_MULTI, headers).await;
    assert_eq!(
        third.status(),
        StatusCode::NOT_MODIFIED,
        "a weak matching value in a comma-separated list must return 304"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn vary_header_is_present_on_200_and_304(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = common::login_as_admin(
        &state.db,
        &state,
        &app,
        IP_VARY,
        "cache-vary-admin",
        "cache vary password",
    )
    .await;

    let first = get(&app, TILE_URI, &jar, IP_VARY, HeaderMap::new()).await;
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(
        header(&first, VARY),
        Some("Cookie"),
        "200 responses must carry Vary: Cookie"
    );
    let etag = header(&first, ETAG)
        .expect("first tile response must carry an ETag")
        .to_string();

    let mut headers = HeaderMap::new();
    headers.insert(
        IF_NONE_MATCH,
        etag.parse().expect("valid If-None-Match header"),
    );
    let second = get(&app, TILE_URI, &jar, IP_VARY, headers).await;
    assert_eq!(second.status(), StatusCode::NOT_MODIFIED);
    assert_eq!(
        header(&second, VARY),
        Some("Cookie"),
        "304 responses must carry Vary: Cookie"
    );
    assert_eq!(
        header(&second, CACHE_CONTROL),
        Some("private, max-age=60"),
        "304 responses must keep the cache policy"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn stale_etag_returns_200(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = common::login_as_admin(
        &state.db,
        &state,
        &app,
        IP_STALE,
        "cache-stale-admin",
        "cache stale password",
    )
    .await;

    let baseline = get(&app, TILE_URI, &jar, IP_STALE, HeaderMap::new()).await;
    assert_eq!(baseline.status(), StatusCode::OK);
    let baseline_content_type = header(&baseline, CONTENT_TYPE).map(str::to_string);
    let baseline_body = body_bytes(baseline).await;

    let mut headers = HeaderMap::new();
    headers.insert(
        IF_NONE_MATCH,
        "\"definitely-not-the-current-etag\""
            .parse()
            .expect("valid stale If-None-Match header"),
    );
    let response = get(&app, TILE_URI, &jar, IP_STALE, headers).await;

    assert_eq!(
        response.status(),
        StatusCode::OK,
        "a non-matching ETag must return 200"
    );
    assert!(
        header(&response, ETAG).is_some(),
        "full responses must still carry an ETag"
    );
    assert_eq!(
        header(&response, CACHE_CONTROL),
        Some("private, max-age=60")
    );
    assert_eq!(
        header(&response, CONTENT_TYPE).map(str::to_string),
        baseline_content_type,
        "a stale ETag must return the full tile response"
    );
    assert_eq!(
        body_bytes(response).await,
        baseline_body,
        "a stale ETag must return the tile body"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn star_if_none_match_returns_304(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = common::login_as_admin(
        &state.db,
        &state,
        &app,
        IP_STAR,
        "cache-star-admin",
        "cache star password",
    )
    .await;

    let mut headers = HeaderMap::new();
    headers.insert(
        IF_NONE_MATCH,
        "*".parse().expect("valid wildcard If-None-Match header"),
    );
    let response = get(&app, TILE_URI, &jar, IP_STAR, headers).await;

    assert_eq!(
        response.status(),
        StatusCode::NOT_MODIFIED,
        "* must match any current representation"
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
