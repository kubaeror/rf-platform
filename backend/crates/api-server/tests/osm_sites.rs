//! Source-isolated external-site MVT tests for the OSM layer.
//!
//! These tests need a live PostGIS database and Redis. Run them with:
//!
//! ```text
//! DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//! REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test osm_sites -- --ignored
//! ```

mod common;

use axum::Router;
use axum::http::StatusCode;
use axum::response::Response;
use http_body_util::BodyExt;
use sqlx::PgPool;

use api_server::app;

use common::{CookieJar, login_as_admin, request, send, state};

const IP: &str = "198.51.100.60";
const ATTRIBUTION: &str = "© OpenStreetMap contributors (https://www.openstreetmap.org/copyright)";

async fn seed_fixtures(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO external_sites
             (source, external_id, category, name, operator, location, tags,
              license, attribution, confidence, fetched_at)
         VALUES
             ('OSM', 'node/1', 'TOWER', 'OSM Tower', 'OSM Operator',
              ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
              '{}'::jsonb, 'ODbL-1.0', $1, 'MEDIUM', '2026-12-04T00:00:00Z'),
             ('OSM', 'node/2', 'REPEATER', 'OSM Repeater', 'OSM Operator',
              ST_SetSRID(ST_MakePoint(21.0200, 52.2300), 4326)::geography,
              '{}'::jsonb, 'ODbL-1.0', $1, 'MEDIUM', '2026-12-04T00:00:00Z'),
             ('UKE_HOTSPOTS', 'UKE-R', 'REPEATER', 'UKE Repeater', 'Miasto Warszawa',
              ST_SetSRID(ST_MakePoint(21.0300, 52.2310), 4326)::geography,
              '{}'::jsonb, 'CC0 1.0', 'Urząd Komunikacji Elektronicznej', 'HIGH',
              '2026-11-01T12:00:00Z'),
             ('UKE_HOTSPOTS', 'UKE-T', 'TOWER', 'UKE Tower', 'Miasto Warszawa',
              ST_SetSRID(ST_MakePoint(21.0400, 52.2320), 4326)::geography,
              '{}'::jsonb, 'CC0 1.0', 'Urząd Komunikacji Elektronicznej', 'HIGH',
              '2026-11-01T12:00:00Z'),
             ('UKE_HOTSPOTS', 'UKE-H', 'HOTSPOT', 'UKE Hotspot', 'Miasto Warszawa',
              ST_SetSRID(ST_MakePoint(21.0500, 52.2330), 4326)::geography,
              '{}'::jsonb, 'CC0 1.0', 'Urząd Komunikacji Elektronicznej', 'HIGH',
              '2026-11-01T12:00:00Z')",
    )
    .bind(ATTRIBUTION)
    .execute(pool)
    .await
    .expect("external sites are inserted");
}

async fn get_tile(app: &Router, uri: &str, jar: &CookieJar) -> Vec<u8> {
    let response: Response = send(
        app,
        request(axum::http::Method::GET, uri, IP, jar, false, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    response
        .into_body()
        .collect()
        .await
        .expect("collect tile body")
        .to_bytes()
        .to_vec()
}

fn contains(bytes: &[u8], needle: &str) -> bool {
    String::from_utf8_lossy(bytes).contains(needle)
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn external_site_tiles_can_be_filtered_by_source(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP,
        "osm-sites-admin",
        "osm sites password",
    )
    .await;
    seed_fixtures(&state.db).await;

    // The OSM TOWER layer is isolated from a same-category UKE row.
    let tile = get_tile(
        &app,
        "/api/v1/map/tiles/external_sites/0/0/0.mvt?category=TOWER&source=OSM",
        &jar,
    )
    .await;
    assert!(contains(&tile, "OSM Tower"), "missing OSM tower");
    assert!(contains(&tile, "OSM Operator"), "missing operator");
    assert!(contains(&tile, "ODbL-1.0"), "missing ODbL licence");
    assert!(contains(&tile, ATTRIBUTION), "missing OSM attribution");
    assert!(
        !contains(&tile, "UKE Tower"),
        "category alone does not isolate"
    );

    // The actual frontend OSM layer sends source alone and renders every OSM
    // category in one circle layer.
    let tile = get_tile(
        &app,
        "/api/v1/map/tiles/external_sites/0/0/0.mvt?source=OSM",
        &jar,
    )
    .await;
    assert!(contains(&tile, "OSM Tower"));
    assert!(contains(&tile, "OSM Repeater"));
    assert!(!contains(&tile, "UKE Tower"));
    assert!(!contains(&tile, "UKE Repeater"));
    assert!(!contains(&tile, "UKE Hotspot"));

    // REPEATER exists in both sources; the OSM layer must only show OSM.
    let tile = get_tile(
        &app,
        "/api/v1/map/tiles/external_sites/0/0/0.mvt?category=REPEATER&source=OSM",
        &jar,
    )
    .await;
    assert!(contains(&tile, "OSM Repeater"));
    assert!(
        !contains(&tile, "UKE Repeater"),
        "source=OSM must exclude the UKE repeater"
    );

    // Without a source filter the route keeps its old behaviour and returns
    // every source for that category.
    let tile = get_tile(
        &app,
        "/api/v1/map/tiles/external_sites/0/0/0.mvt?category=REPEATER",
        &jar,
    )
    .await;
    assert!(contains(&tile, "OSM Repeater"));
    assert!(contains(&tile, "UKE Repeater"));

    let tile = get_tile(
        &app,
        "/api/v1/map/tiles/external_sites/0/0/0.mvt?category=TOWER&source=UKE_HOTSPOTS",
        &jar,
    )
    .await;
    assert!(contains(&tile, "UKE Tower"));
    assert!(!contains(&tile, "OSM Tower"));

    // An empty source value is treated as absent, matching other query params.
    let tile = get_tile(
        &app,
        "/api/v1/map/tiles/external_sites/0/0/0.mvt?category=REPEATER&source=",
        &jar,
    )
    .await;
    assert!(contains(&tile, "OSM Repeater"));
    assert!(contains(&tile, "UKE Repeater"));

    // The hotspot layer continues to use category=HOTSPOT only.
    let tile = get_tile(
        &app,
        "/api/v1/map/tiles/external_sites/0/0/0.mvt?category=HOTSPOT",
        &jar,
    )
    .await;
    assert!(contains(&tile, "UKE Hotspot"));
    assert!(!contains(&tile, "OSM Repeater"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn external_site_category_allowlist_includes_osm_categories(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP,
        "osm-category-admin",
        "osm category password",
    )
    .await;
    seed_fixtures(&state.db).await;

    for category in ["TOWER", "ANTENNA", "BTS", "REPEATER", "OTHER", "HOTSPOT"] {
        let uri =
            format!("/api/v1/map/tiles/external_sites/0/0/0.mvt?category={category}&source=OSM");
        let response = send(
            &app,
            request(axum::http::Method::GET, &uri, IP, &jar, false, None),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
    }

    // `source` alone is a valid filter and is what the OSM map layer requests.
    let response = send(
        &app,
        request(
            axum::http::Method::GET,
            "/api/v1/map/tiles/external_sites/0/0/0.mvt?source=OSM",
            IP,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    for uri in [
        "/api/v1/map/tiles/external_sites/0/0/0.mvt",
        "/api/v1/map/tiles/external_sites/0/0/0.mvt?category=",
        "/api/v1/map/tiles/external_sites/0/0/0.mvt?source=",
        "/api/v1/map/tiles/external_sites/0/0/0.mvt?category=CHURCH",
        "/api/v1/map/tiles/external_sites/0/0/0.mvt?category=TOWER&as_of=2026-09-30",
    ] {
        let response = send(
            &app,
            request(axum::http::Method::GET, uri, IP, &jar, false, None),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn unauthenticated_osm_tiles_are_rejected(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let response = send(
        &app,
        request(
            axum::http::Method::GET,
            "/api/v1/map/tiles/external_sites/0/0/0.mvt?category=TOWER&source=OSM",
            IP,
            &CookieJar::default(),
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}
