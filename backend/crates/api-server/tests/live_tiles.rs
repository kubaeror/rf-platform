//! Live-feed MVT tile tests.
//!
//! These tests need a live PostGIS database and Redis. Run them with:
//!
//! ```text
//! DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
//! REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test live_tiles -- --ignored
//! ```

mod common;

use axum::Router;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt;
use sqlx::PgPool;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_REPEATER: &str = "203.0.113.100";
const IP_SONDE_SDR: &str = "203.0.113.101";
const IP_CACHE: &str = "203.0.113.102";
const IP_AS_OF: &str = "203.0.113.103";

const ROW_HASH: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const SERIAL: &str = "S1234567";

const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";
const LIVE_CACHE_CONTROL: &str = "private, max-age=30";

const LIVE_LAYERS: [&str; 3] = ["live_repeaters", "live_sondes", "web_sdrs"];

/// Seeds one online repeater, one active sonde, and one active WebSDR, all in
/// Warsaw so a z=0 tile contains them.
async fn seed_fixtures(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO live_repeaters (\
             source_type, source_id, callsign, name, repeater_kind, location, \
             location_name, freq_tx_hz, freq_rx_hz, color_code, ctcss_tenths_hz, \
             mode, status, row_hash\
         ) VALUES (\
             'BRANDMEISTER', 'BM-1', 'SP5ABC', 'Warsaw DMR', 'REPEATER', \
             ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography, \
             'Warszawa', 439000000, 431000000, 1, 885, 'DMR', 'ONLINE', $1\
         )",
    )
    .bind(ROW_HASH)
    .execute(pool)
    .await
    .expect("live repeater is inserted");

    sqlx::query(
        "INSERT INTO live_sondes (\
             serial, sonde_type, manufacturer, frequency_hz, status, last_seen_at, \
             latest_position, latest_alt_m\
         ) VALUES (\
             $1, 'RS41', 'Vaisala', 404500000, 'ACTIVE', now() - interval '10 minutes', \
             ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography, 12000.0\
         )",
    )
    .bind(SERIAL)
    .execute(pool)
    .await
    .expect("live sonde is inserted");

    sqlx::query(
        "INSERT INTO web_sdr_receivers (\
             name, url, location, location_name, bands, status, users, \
             last_checked_at, last_online_at, source, is_active\
         ) VALUES (\
             'Warsaw WebSDR', 'https://sdr.example.test/', \
             ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography, \
             'Warszawa', '80m,40m', 'ONLINE', 5, \
             now() - interval '1 minute', now() - interval '1 hour', 'MANUAL', true\
         )",
    )
    .execute(pool)
    .await
    .expect("web sdr receiver is inserted");

    sqlx::query(
        "INSERT INTO web_sdr_receivers (\
             name, url, location, location_name, bands, status, users, \
             last_checked_at, last_online_at, source, is_active\
         ) VALUES (\
             'Hidden WebSDR', 'https://hidden.example.test/', \
             ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography, \
             'Warszawa', '20m', 'ONLINE', 1, \
             now() - interval '1 minute', now() - interval '1 hour', 'MANUAL', false\
         )",
    )
    .execute(pool)
    .await
    .expect("inactive web sdr receiver is inserted");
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

fn header(response: &Response, name: axum::http::header::HeaderName) -> Option<&str> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
}

fn assert_content_type(response: &Response, context: &str) {
    assert_eq!(
        header(response, CONTENT_TYPE),
        Some(MVT_CONTENT_TYPE),
        "{context} must return the MVT content type"
    );
}

fn body_contains(bytes: &[u8], needle: &str) -> bool {
    String::from_utf8_lossy(bytes).contains(needle)
}

async fn login(state: &api_server::AppState, app: &Router, ip: &str, username: &str) -> CookieJar {
    let (jar, _) = login_as_admin(&state.db, state, app, ip, username, "live tiles password").await;
    jar
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_repeater_tile_is_non_empty(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = login(&state, &app, IP_REPEATER, "live-tile-repeater-admin").await;
    seed_fixtures(&state.db).await;

    let uri = "/api/v1/map/tiles/live_repeaters/0/0/0.mvt";
    let response = get(&app, uri, &jar, IP_REPEATER, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    assert_content_type(&response, uri);

    let bytes = body_bytes(response).await;
    assert!(!bytes.is_empty(), "{uri} must return a non-empty tile");
    assert!(
        body_contains(&bytes, "live_repeaters"),
        "{uri} must contain the ASCII layer name"
    );
    assert!(
        body_contains(&bytes, "Warsaw DMR"),
        "{uri} must contain the seeded repeater name"
    );
    assert!(
        body_contains(&bytes, "SP5ABC"),
        "{uri} must contain the seeded repeater callsign"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_sonde_and_web_sdr_tiles_are_non_empty(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = login(&state, &app, IP_SONDE_SDR, "live-tile-sonde-admin").await;
    seed_fixtures(&state.db).await;

    let sonde_uri = "/api/v1/map/tiles/live_sondes/0/0/0.mvt";
    let sonde = get(&app, sonde_uri, &jar, IP_SONDE_SDR, HeaderMap::new()).await;
    assert_eq!(sonde.status(), StatusCode::OK, "{sonde_uri}");
    assert_content_type(&sonde, sonde_uri);
    let sonde = body_bytes(sonde).await;
    assert!(
        !sonde.is_empty(),
        "{sonde_uri} must return a non-empty tile"
    );
    assert!(
        body_contains(&sonde, "live_sondes"),
        "{sonde_uri} must contain the ASCII layer name"
    );
    assert!(
        body_contains(&sonde, SERIAL),
        "{sonde_uri} must contain the seeded sonde serial"
    );
    assert!(
        body_contains(&sonde, "RS41"),
        "{sonde_uri} must contain the seeded sonde type"
    );

    let sdr_uri = "/api/v1/map/tiles/web_sdrs/0/0/0.mvt";
    let sdr = get(&app, sdr_uri, &jar, IP_SONDE_SDR, HeaderMap::new()).await;
    assert_eq!(sdr.status(), StatusCode::OK, "{sdr_uri}");
    assert_content_type(&sdr, sdr_uri);
    let sdr = body_bytes(sdr).await;
    assert!(!sdr.is_empty(), "{sdr_uri} must return a non-empty tile");
    assert!(
        body_contains(&sdr, "web_sdrs"),
        "{sdr_uri} must contain the ASCII layer name"
    );
    assert!(
        body_contains(&sdr, "Warsaw WebSDR"),
        "{sdr_uri} must contain the seeded receiver name"
    );
    assert!(
        body_contains(&sdr, "80m,40m"),
        "{sdr_uri} must contain the seeded receiver bands"
    );
    assert!(
        !body_contains(&sdr, "Hidden WebSDR"),
        "{sdr_uri} must not contain an inactive receiver"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_tile_routes_require_auth(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = CookieJar::default();

    for layer in LIVE_LAYERS {
        let uri = format!("/api/v1/map/tiles/{layer}/0/0/0.mvt");
        let response = get(&app, &uri, &jar, "203.0.113.110", HeaderMap::new()).await;
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "{uri} must require authentication"
        );
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "unauthorized", "{uri}: {body}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_repeater_tile_renders_at_zoom_12(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = login(&state, &app, "203.0.113.111", "live-tile-z12-admin").await;
    seed_fixtures(&state.db).await;

    // Warsaw (21.0122, 52.2297) at z=12.
    let uri = "/api/v1/map/tiles/live_repeaters/12/2287/1348.mvt";
    let response = get(&app, uri, &jar, "203.0.113.111", HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    assert_content_type(&response, uri);
    let bytes = body_bytes(response).await;
    assert!(!bytes.is_empty(), "{uri} must return a non-empty tile");
    assert!(
        body_contains(&bytes, "Warsaw DMR"),
        "{uri} must contain the seeded repeater"
    );
    assert!(
        !body_contains(&bytes, "Hidden WebSDR"),
        "{uri} must not contain unrelated inactive receivers"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_tiles_have_etag_and_thirty_second_cache(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = login(&state, &app, IP_CACHE, "live-tile-cache-admin").await;
    seed_fixtures(&state.db).await;

    for layer in LIVE_LAYERS {
        let uri = format!("/api/v1/map/tiles/{layer}/0/0/0.mvt");
        let first = get(&app, &uri, &jar, IP_CACHE, HeaderMap::new()).await;
        assert_eq!(first.status(), StatusCode::OK, "{uri}");
        let etag = header(&first, ETAG)
            .unwrap_or_else(|| panic!("{uri} must carry an ETag"))
            .to_string();
        assert_eq!(
            header(&first, CACHE_CONTROL),
            Some(LIVE_CACHE_CONTROL),
            "{uri} must use the 30-second live cache policy"
        );

        let mut headers = HeaderMap::new();
        headers.insert(
            IF_NONE_MATCH,
            etag.parse().expect("valid If-None-Match header"),
        );
        let second = get(&app, &uri, &jar, IP_CACHE, headers).await;
        assert_eq!(second.status(), StatusCode::NOT_MODIFIED, "{uri}");
        assert_eq!(
            header(&second, ETAG),
            Some(etag.as_str()),
            "{uri} 304 must repeat the ETag"
        );
        assert_eq!(
            header(&second, CACHE_CONTROL),
            Some(LIVE_CACHE_CONTROL),
            "{uri} 304 must repeat the cache policy"
        );
        assert!(
            body_bytes(second).await.is_empty(),
            "{uri} 304 must have an empty body"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn live_tiles_reject_as_of(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = login(&state, &app, IP_AS_OF, "live-tile-as-of-admin").await;
    seed_fixtures(&state.db).await;

    for layer in LIVE_LAYERS {
        let uri = format!("/api/v1/map/tiles/{layer}/0/0/0.mvt?as_of=2026-09-30");
        let response = get(&app, &uri, &jar, IP_AS_OF, HeaderMap::new()).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "bad_request", "{uri}: {body}");
        assert_eq!(
            body["error"]["message"], "as_of is not supported for live data",
            "{uri}"
        );

        // An explicitly empty as_of is still a live-layer rejection.
        let uri = format!("/api/v1/map/tiles/{layer}/0/0/0.mvt?as_of=");
        let response = get(&app, &uri, &jar, IP_AS_OF, HeaderMap::new()).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }
}
