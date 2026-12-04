//! Phase C3 aviation MVT tile tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test aviation_tiles -- --ignored`

mod common;

use axum::Router;
use axum::http::header::{CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt;
use sqlx::PgPool;

use api_server::app;

use common::{CookieJar, login_as_admin, request, send, state};

const IP_RENDER: &str = "198.51.100.70";
const IP_ETAG: &str = "198.51.100.71";
const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";

async fn seed_fixtures(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO external_airports
             (source, external_id, ident, icao, iata, name, airport_type,
              municipality, iso_region, country, elevation_m, latitude, longitude,
              location, license, attribution, confidence, raw, fetched_at)
         VALUES
             ('OURAIRPORTS', '1001', 'EPWA', 'EPWA', 'WAW', 'Warsaw Chopin',
              'large_airport', 'Warszawa', 'PL-MZ', 'PL', 110.3, 52.1657, 20.9671,
              ST_SetSRID(ST_MakePoint(20.9671, 52.1657), 4326)::geography,
              'Public Domain', 'OurAirports', 'HIGH', '{}'::jsonb,
              '2026-11-01T12:00:00Z'),
             ('OPENAIP', 'pending-airport', 'EPLL', 'EPLL', NULL,
              'PENDING OPENAIP AIRPORT', 'Airfield Civil', NULL, NULL, 'PL',
              185.0, 51.7217, 19.3981,
              ST_SetSRID(ST_MakePoint(19.3981, 51.7217), 4326)::geography,
              'CC BY-NC 4.0', 'OpenAIP', 'MEDIUM', '{}'::jsonb,
              '2026-11-01T12:00:00Z')",
    )
    .execute(pool)
    .await
    .expect("airports");

    sqlx::query(
        "INSERT INTO external_navaids
             (source, external_id, ident, name, navaid_type, frequency_hz,
              latitude, longitude, location, elevation_m, iso_country,
              associated_airport, usage_type, power, license, attribution,
              confidence, raw, fetched_at)
         VALUES
             ('OURAIRPORTS', '3001', 'WAW', 'Warszawa', 'VOR-DME', 114900000,
              52.16, 20.96,
              ST_SetSRID(ST_MakePoint(20.96, 52.16), 4326)::geography,
              110.0, 'PL', 'EPWA', 'HI', 'HIGH', 'Public Domain', 'OurAirports',
              'HIGH', '{}'::jsonb, '2026-11-01T12:00:00Z')",
    )
    .execute(pool)
    .await
    .expect("navaids");

    sqlx::query(
        "INSERT INTO external_airspaces
             (source, external_id, name, airspace_class, airspace_type, country,
              lower_limit_m, upper_limit_m, lower_raw, upper_raw, geometry,
              license, attribution, confidence, raw, fetched_at)
         VALUES
             ('OPENAIP', 'airspace-1', 'MTMA DĘBLIN', 'D', 'TMA', 'PL',
              609.6, 2895.6, '{\"value\":2000,\"unit\":1}'::jsonb,
              '{\"value\":95,\"unit\":6}'::jsonb,
              ST_Multi(ST_GeomFromText(
                  'POLYGON((21.6 51.4, 22.4 51.4, 22.4 51.9, 21.6 51.9, 21.6 51.4))',
                  4326)),
              'CC BY-NC 4.0', 'OpenAIP', 'MEDIUM', '{}'::jsonb,
              '2026-11-01T12:00:00Z')",
    )
    .execute(pool)
    .await
    .expect("airspaces");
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
async fn airport_and_navaid_tiles_render_only_approved_sources(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RENDER,
        "aviation-tile-admin",
        "aviation tile password",
    )
    .await;
    seed_fixtures(&state.db).await;

    for (layer, expected, hidden) in [
        ("airports", "Warsaw Chopin", "PENDING OPENAIP AIRPORT"),
        ("navaids", "WAW", "BYZ"),
    ] {
        let uri = format!("/api/v1/map/tiles/{layer}/0/0/0.mvt");
        let response = get(&app, &uri, &jar, IP_RENDER, HeaderMap::new()).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        assert_eq!(header(&response, CONTENT_TYPE), Some(MVT_CONTENT_TYPE));
        let bytes = body_bytes(response).await;
        assert!(body_contains(&bytes, layer), "{uri} layer name");
        assert!(body_contains(&bytes, expected), "{uri} approved row");
        assert!(
            !body_contains(&bytes, hidden),
            "{uri} must hide pending sources"
        );
    }

    let airport_uri = "/api/v1/map/tiles/airports/0/0/0.mvt";
    let airport_bytes =
        body_bytes(get(&app, airport_uri, &jar, IP_RENDER, HeaderMap::new()).await).await;
    for property in [
        "id",
        "ident",
        "icao",
        "iata",
        "name",
        "airport_type",
        "municipality",
        "elevation_m",
        "scheduled_service",
        "source",
        "license",
        "attribution",
    ] {
        assert!(
            body_contains(&airport_bytes, property),
            "airports tile must expose {property}"
        );
    }
    assert!(body_contains(&airport_bytes, "Public Domain"));
    assert!(body_contains(&airport_bytes, "OurAirports"));

    let navaid_bytes = body_bytes(
        get(
            &app,
            "/api/v1/map/tiles/navaids/0/0/0.mvt",
            &jar,
            IP_RENDER,
            HeaderMap::new(),
        )
        .await,
    )
    .await;
    for property in [
        "id",
        "ident",
        "name",
        "navaid_type",
        "frequency_hz",
        "elevation_m",
        "associated_airport",
        "source",
        "license",
        "attribution",
    ] {
        assert!(
            body_contains(&navaid_bytes, property),
            "navaids tile must expose {property}"
        );
    }
    assert!(body_contains(&navaid_bytes, "VOR-DME"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn airspace_tile_is_empty_until_openaip_is_approved(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RENDER,
        "aviation-airspace-tile-admin",
        "aviation airspace tile password",
    )
    .await;
    seed_fixtures(&state.db).await;

    let uri = "/api/v1/map/tiles/airspaces/0/0/0.mvt";
    let response = get(&app, uri, &jar, IP_RENDER, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let empty = body_bytes(response).await;
    assert!(
        empty.is_empty(),
        "a pending source renders an empty airspace tile"
    );

    sqlx::query(
        "UPDATE source_catalog SET enabled = true, license_status = 'approved'
         WHERE key = 'OPENAIP'",
    )
    .execute(&state.db)
    .await
    .expect("approve OpenAIP for the test");

    let response = get(&app, uri, &jar, IP_RENDER, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = body_bytes(response).await;
    assert!(body_contains(&bytes, "airspaces"));
    assert!(body_contains(&bytes, "MTMA"));
    assert!(body_contains(&bytes, "TMA"));
    assert!(body_contains(&bytes, "CC BY-NC 4.0"));
    assert!(body_contains(&bytes, "OpenAIP"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn current_only_aviation_tiles_reject_as_of_and_support_etags(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ETAG,
        "aviation-etag-admin",
        "aviation etag password",
    )
    .await;
    seed_fixtures(&state.db).await;

    for layer in ["airports", "navaids", "airspaces"] {
        let uri = format!("/api/v1/map/tiles/{layer}/0/0/0.mvt?as_of=2026-01-01");
        let response = get(&app, &uri, &jar, IP_ETAG, HeaderMap::new()).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{layer}");
    }

    let uri = "/api/v1/map/tiles/airports/0/0/0.mvt";
    let first = get(&app, uri, &jar, IP_ETAG, HeaderMap::new()).await;
    assert_eq!(first.status(), StatusCode::OK);
    let etag = header(&first, ETAG).expect("tile ETag").to_string();
    assert!(!body_bytes(first).await.is_empty());

    let mut headers = HeaderMap::new();
    headers.insert(IF_NONE_MATCH, etag.parse().expect("valid ETag"));
    let second = get(&app, uri, &jar, IP_ETAG, headers).await;
    assert_eq!(second.status(), StatusCode::NOT_MODIFIED);
}
