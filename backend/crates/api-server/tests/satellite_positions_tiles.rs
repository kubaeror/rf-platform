//! Phase C4b satellite-position MVT tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test satellite_positions_tiles -- --ignored`
//!
//! No test contacts CelesTrak. TLEs are fixtures and the propagation is local.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::{Duration, Utc};
use sqlx::PgPool;

use api_server::app;
use api_server::db::satellite_positions::{self, SatellitePosition};
use api_server::db::tiles::TileCoords;

use common::{CookieJar, body_bytes, login_as_admin, request, send, state};

const TILE_URI: &str = "/api/v1/map/tiles/satellite_positions/4/8/5.mvt";
const ZOOM_LOW_URI: &str = "/api/v1/map/tiles/satellite_positions/3/4/2.mvt";
const IP_AUTH: &str = "198.51.100.241";
const IP_FILTERS: &str = "198.51.100.242";

const ISS_LINE1: &str = "1 25544U 98067A   26340.50000000  .00016717  00000-0  10270-3 0  9007";
const ISS_LINE2: &str = "2 25544  51.6416 247.4627 0006703 130.5360 325.0288 15.72125391563537";

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satellite_tiles_require_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();

    let response = get(&app, TILE_URI, &jar, IP_AUTH).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satellite_tiles_are_empty_below_zoom_four_and_reject_filters(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_FILTERS,
        "satellite-tile-admin",
        "satellite tile password",
    )
    .await;

    let low = get(&app, ZOOM_LOW_URI, &jar, IP_FILTERS).await;
    assert_eq!(low.status(), StatusCode::OK);
    assert!(body_bytes(low).await.is_empty());

    for uri in [
        format!("{TILE_URI}?as_of=2026-12-01"),
        format!("{TILE_URI}?category=HOTSPOT"),
        format!("{TILE_URI}?source=OSM"),
    ] {
        let response = get(&app, &uri, &jar, IP_FILTERS).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn satellite_mvt_carries_expected_properties_and_no_tle(pool: PgPool) {
    let coords = TileCoords::new(4, 8, 5).expect("valid tile");
    let position = SatellitePosition {
        norad_cat_id: 25_544,
        name: "ISS (ZARYA)".to_string(),
        lat: 52.0,
        lon: 21.0,
        altitude_km: 420.0,
        velocity_km_s: 7.66,
        tle_age_hours: 1.5,
    };

    let tile = satellite_positions::mvt_from_positions(&pool, coords, &[position])
        .await
        .expect("MVT renders");
    assert!(!tile.is_empty());

    let text = String::from_utf8_lossy(&tile);
    for property in [
        "norad_cat_id",
        "name",
        "altitude_km",
        "velocity_km_s",
        "tle_age_hours",
    ] {
        assert!(text.contains(property), "missing property {property}");
    }
    assert!(text.contains("ISS (ZARYA)"));
    assert!(!text.contains("25544U"), "TLE line must never reach a tile");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn current_positions_are_source_gated_and_skip_stale_tles(pool: PgPool) {
    satellite_positions::clear_cache().await;

    // A current TLE is propagated, a TLE older than 30 days is not.
    sqlx::query(
        "INSERT INTO satellites
             (norad_cat_id, name, status, tle_line1, tle_line2, tle_epoch, tle_source)
         VALUES
             ($1, 'ISS (ZARYA)', 'IN_ORBIT', $2, $3, $4, 'CELESTRAK'),
             ($5, 'STALE SAT', 'IN_ORBIT', $2, $3, $6, 'CELESTRAK')",
    )
    .bind(25_544_i64)
    .bind(ISS_LINE1)
    .bind(ISS_LINE2)
    .bind(Utc::now())
    .bind(99_901_i64)
    .bind(Utc::now() - Duration::days(31))
    .execute(&pool)
    .await
    .unwrap();

    let positions = satellite_positions::current_positions(&pool)
        .await
        .expect("positions load");
    assert_eq!(positions.len(), 1, "stale TLE is excluded");
    assert_eq!(positions[0].norad_cat_id, 25_544);
    assert!(positions[0].lat.is_finite() && positions[0].lon.is_finite());

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'CELESTRAK'")
        .execute(&pool)
        .await
        .unwrap();
    satellite_positions::clear_cache().await;

    let gated = satellite_positions::current_positions(&pool)
        .await
        .expect("gated positions load");
    assert!(gated.is_empty(), "disabled source must not serve positions");
}
