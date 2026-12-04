//! External-data MVT tile tests.
//!
//! These tests need a live PostGIS database and Redis. Run them with:
//!
//! ```text
//! DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//! REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test external_tiles -- --ignored
//! ```

mod common;

use axum::Router;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt;
use sqlx::PgPool;

use api_server::app;

use common::{CookieJar, login_as_admin, request, send, state};

const IP_RENDER: &str = "198.51.100.30";
const IP_ETAG: &str = "198.51.100.31";
const IP_AS_OF: &str = "198.51.100.32";
const IP_CATEGORY: &str = "198.51.100.33";

const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";
/// Current-data tiles are briefly cacheable; they are not historical snapshots.
const CURRENT_CACHE_CONTROL: &str = "private, max-age=60";

const HOTSPOT_NAME: &str = "Tile Hotspot";
const REPEATER_NAME: &str = "Tile Repeater";
const NULL_HOTSPOT_NAME: &str = "Tile Null Hotspot";
const BROADBAND_NAME: &str = "Tile Broadband Node";
const NULL_BROADBAND_NAME: &str = "Tile Null Broadband Node";

/// Seeds one HOTSPOT, one REPEATER, and one broadband node in Warsaw so the
/// z=0 world tile contains them, plus location-less rows that must be skipped.
async fn seed_fixtures(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO external_sites
             (source, external_id, category, name, operator, location, tags,
              license, attribution, confidence, fetched_at)
         VALUES
             ('UKE_HOTSPOTS', 'HOTSPOT-1', 'HOTSPOT', $1, 'Miasto Warszawa',
              ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
              '{\"city_name\":\"Warszawa\",\"commune_name\":\"Warszawa\",\"street\":\"Rynek\"}'::jsonb,
              'CC0 1.0', 'Urząd Komunikacji Elektronicznej', 'HIGH',
              '2026-11-01T12:00:00Z'),
             ('UKE_REPEATERS', 'REPEATER-1', 'REPEATER', $2, 'Operator Repeater',
              ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
              '{\"city_name\":\"Warszawa\",\"commune_name\":\"Warszawa\",\"street\":\"Rynek\"}'::jsonb,
              'CC0 1.0', 'Urząd Komunikacji Elektronicznej', 'HIGH',
              '2026-11-01T12:00:00Z'),
             ('UKE_HOTSPOTS', 'HOTSPOT-NULL', 'HOTSPOT', $3, 'Miasto Warszawa',
              NULL, '{}'::jsonb, 'CC0 1.0', 'Urząd Komunikacji Elektronicznej',
              'HIGH', '2026-11-01T12:00:00Z')",
    )
    .bind(HOTSPOT_NAME)
    .bind(REPEATER_NAME)
    .bind(NULL_HOTSPOT_NAME)
    .execute(pool)
    .await
    .expect("external sites are inserted");

    sqlx::query(
        "INSERT INTO broadband_sites
             (source, external_id, operator_id, operator_name, name, node_type,
              voivodeship, county, municipality, city, street, house_no,
              postal_code, location, snapshot_date, license, attribution,
              confidence)
         VALUES
             ('UKE_SIIB_BROADBAND', 'BB-1', 'OP-1', 'Orange Polska S.A.', $1,
              'WĘZEŁ', 'mazowieckie', 'Warszawa', 'Warszawa', 'Warszawa',
              'Marszałkowska', '1', '00-001',
              ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
              '2020-12-31', 'CC0 1.0', 'Urząd Komunikacji Elektronicznej',
              'MEDIUM'),
             ('UKE_SIIB_BROADBAND', 'BB-NULL', 'OP-1', 'Orange Polska S.A.', $2,
              'WĘZEŁ', 'mazowieckie', 'Warszawa', 'Warszawa', 'Warszawa',
              NULL, NULL, NULL, NULL, '2020-12-31', 'CC0 1.0',
              'Urząd Komunikacji Elektronicznej', 'MEDIUM')",
    )
    .bind(BROADBAND_NAME)
    .bind(NULL_BROADBAND_NAME)
    .execute(pool)
    .await
    .expect("broadband sites are inserted");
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

fn assert_bad_request(response: Response, context: &str) {
    assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{context}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn external_site_tile_renders_only_the_requested_category(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RENDER,
        "external-tile-render-admin",
        "external tile render password",
    )
    .await;
    seed_fixtures(&state.db).await;

    let uri = "/api/v1/map/tiles/external_sites/0/0/0.mvt?category=HOTSPOT";
    let response = get(&app, uri, &jar, IP_RENDER, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    assert_content_type(&response, uri);

    let bytes = body_bytes(response).await;
    assert!(!bytes.is_empty(), "{uri} must return a non-empty tile");
    assert!(
        body_contains(&bytes, "external_sites"),
        "{uri} must contain the ASCII layer name"
    );
    assert!(
        body_contains(&bytes, HOTSPOT_NAME),
        "{uri} must contain the seeded hotspot"
    );
    for property in [
        "id",
        "name",
        "category",
        "city",
        "commune",
        "street",
        "source",
        "license",
        "attribution",
    ] {
        assert!(
            body_contains(&bytes, property),
            "{uri} must expose the {property} property"
        );
    }
    assert!(
        body_contains(&bytes, "CC0 1.0"),
        "{uri} must expose the source licence"
    );
    assert!(
        body_contains(&bytes, "Urząd Komunikacji Elektronicznej"),
        "{uri} must expose the source attribution"
    );
    assert!(
        body_contains(&bytes, "Warszawa"),
        "{uri} must expose the city from tags"
    );
    assert!(
        body_contains(&bytes, "Rynek"),
        "{uri} must expose the street from tags"
    );
    assert!(
        body_contains(&bytes, "UKE_HOTSPOTS"),
        "{uri} must expose the source"
    );
    assert!(
        !body_contains(&bytes, REPEATER_NAME),
        "{uri} must isolate the requested category"
    );
    assert!(
        !body_contains(&bytes, NULL_HOTSPOT_NAME),
        "{uri} must skip rows without a location"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn broadband_site_tile_renders_nodes(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_RENDER,
        "external-tile-broadband-admin",
        "external tile broadband password",
    )
    .await;
    seed_fixtures(&state.db).await;

    let uri = "/api/v1/map/tiles/broadband_sites/0/0/0.mvt";
    let response = get(&app, uri, &jar, IP_RENDER, HeaderMap::new()).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    assert_content_type(&response, uri);

    let bytes = body_bytes(response).await;
    assert!(!bytes.is_empty(), "{uri} must return a non-empty tile");
    assert!(
        body_contains(&bytes, "broadband_sites"),
        "{uri} must contain the ASCII layer name"
    );
    assert!(
        body_contains(&bytes, BROADBAND_NAME),
        "{uri} must contain the seeded broadband node"
    );
    for property in [
        "id",
        "name",
        "operator_name",
        "snapshot_date",
        "source",
        "license",
        "attribution",
    ] {
        assert!(
            body_contains(&bytes, property),
            "{uri} must expose the {property} property"
        );
    }
    assert!(
        body_contains(&bytes, "CC0 1.0"),
        "{uri} must expose the source licence"
    );
    assert!(
        body_contains(&bytes, "Urząd Komunikacji Elektronicznej"),
        "{uri} must expose the source attribution"
    );
    assert!(
        body_contains(&bytes, "Orange Polska S.A."),
        "{uri} must expose the operator name"
    );
    assert!(
        body_contains(&bytes, "2020-12-31"),
        "{uri} must expose the archival snapshot date"
    );
    assert!(
        body_contains(&bytes, "UKE_SIIB_BROADBAND"),
        "{uri} must expose the source"
    );
    assert!(
        !body_contains(&bytes, NULL_BROADBAND_NAME),
        "{uri} must skip rows without a location"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn external_tiles_have_deterministic_etag_and_current_cache(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ETAG,
        "external-tile-etag-admin",
        "external tile etag password",
    )
    .await;
    seed_fixtures(&state.db).await;

    for uri in [
        "/api/v1/map/tiles/external_sites/0/0/0.mvt?category=HOTSPOT",
        "/api/v1/map/tiles/broadband_sites/0/0/0.mvt",
    ] {
        let first = get(&app, uri, &jar, IP_ETAG, HeaderMap::new()).await;
        assert_eq!(first.status(), StatusCode::OK, "{uri}");
        let etag = header(&first, ETAG)
            .unwrap_or_else(|| panic!("{uri} must carry an ETag"))
            .to_string();
        assert_eq!(
            header(&first, CACHE_CONTROL),
            Some(CURRENT_CACHE_CONTROL),
            "{uri} must use the short current-data cache policy"
        );
        assert!(!body_bytes(first).await.is_empty(), "{uri} body");

        let second = get(&app, uri, &jar, IP_ETAG, HeaderMap::new()).await;
        assert_eq!(
            header(&second, ETAG),
            Some(etag.as_str()),
            "{uri} must produce a deterministic ETag"
        );

        let mut headers = HeaderMap::new();
        headers.insert(
            IF_NONE_MATCH,
            etag.parse().expect("valid If-None-Match header"),
        );
        let conditional = get(&app, uri, &jar, IP_ETAG, headers).await;
        assert_eq!(conditional.status(), StatusCode::NOT_MODIFIED, "{uri}");
        assert_eq!(
            header(&conditional, ETAG),
            Some(etag.as_str()),
            "{uri} 304 must repeat the ETag"
        );
        assert!(
            body_bytes(conditional).await.is_empty(),
            "{uri} 304 must have an empty body"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn external_tiles_reject_as_of(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_AS_OF,
        "external-tile-as-of-admin",
        "external tile as-of password",
    )
    .await;
    seed_fixtures(&state.db).await;

    for uri in [
        "/api/v1/map/tiles/external_sites/0/0/0.mvt?category=HOTSPOT&as_of=2026-09-30",
        "/api/v1/map/tiles/broadband_sites/0/0/0.mvt?as_of=2026-09-30",
    ] {
        let response = get(&app, uri, &jar, IP_AS_OF, HeaderMap::new()).await;
        assert_bad_request(response, uri);
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn external_site_tile_requires_category_or_source(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_CATEGORY,
        "external-tile-category-admin",
        "external tile category password",
    )
    .await;
    seed_fixtures(&state.db).await;

    for uri in [
        // Missing, empty, and unsupported filters are all rejected; a valid
        // category or source is required.
        "/api/v1/map/tiles/external_sites/0/0/0.mvt",
        "/api/v1/map/tiles/external_sites/0/0/0.mvt?category=",
        "/api/v1/map/tiles/external_sites/0/0/0.mvt?category=CHURCH",
        // Broadband tiles take no category at all.
        "/api/v1/map/tiles/broadband_sites/0/0/0.mvt?category=HOTSPOT",
    ] {
        let response = get(&app, uri, &jar, IP_CATEGORY, HeaderMap::new()).await;
        assert_bad_request(response, uri);
    }

    let unknown_layer = "/api/v1/map/tiles/broadband/0/0/0.mvt";
    let response = get(&app, unknown_layer, &jar, IP_CATEGORY, HeaderMap::new()).await;
    assert_bad_request(response, unknown_layer);
}
