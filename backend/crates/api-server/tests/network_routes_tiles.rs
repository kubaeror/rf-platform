//! Wave 7 network backbone MVT tile tests (routes and landing points).
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_routes_tiles -- --ignored`
//!
//! Both layers are authenticated, current-only, zoom-gated, source-gated on
//! enabled + approved catalog entries, and expose only allowlisted public
//! properties. No live network is used.

mod common;

use axum::Router;
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use sqlx::PgPool;

use common::mvt::{MvtLayer, MvtValue, mvt_layers};
use common::network::{get, get_error, logged_in};
use common::network_routes::set_source_gate;
use common::{CookieJar, body_bytes};

const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";
const ADMIN_PASSWORD: &str = "network routes tiles password";
const ROUTES_LAYER: &str = "network_routes";
const LANDING_POINTS_LAYER: &str = "network_landing_points";

const ROUTE_PROPERTIES: [&str; 12] = [
    "route_id",
    "segment_id",
    "name",
    "route_type",
    "status",
    "cross_border",
    "is_approximate",
    "geometry_kind",
    "confidence",
    "owners",
    "capacity_gbps",
    "fiber_pairs",
];
const LANDING_POINT_PROPERTIES: [&str; 8] = [
    "landing_id",
    "name",
    "scope",
    "country_code",
    "external_country_code",
    "city_name",
    "location_precision",
    "status",
];

fn tile_uri(layer: &str, z: u32, x: u32, y: u32) -> String {
    format!("/api/v1/map/tiles/{layer}/{z}/{x}/{y}.mvt")
}

/// Standard slippy-map tile containing a lon/lat at zoom `z`.
fn tile_for(lon: f64, lat: f64, z: u32) -> (u32, u32) {
    let n = (1_u32 << z) as f64;
    let x = (((lon + 180.0) / 360.0) * n).floor() as u32;
    let lat_rad = lat.to_radians();
    let y = ((1.0 - ((lat_rad.tan() + 1.0 / lat_rad.cos()).ln() / std::f64::consts::PI)) / 2.0 * n)
        .floor() as u32;
    (x, y)
}

async fn get_tile(
    app: &Router,
    layer: &str,
    lon: f64,
    lat: f64,
    z: u32,
    jar: &CookieJar,
    ip: &str,
) -> axum::response::Response {
    let (x, y) = tile_for(lon, lat, z);
    get(app, &tile_uri(layer, z, x, y), jar, ip).await
}

async fn tile_layers(
    app: &Router,
    layer: &str,
    lon: f64,
    lat: f64,
    z: u32,
    jar: &CookieJar,
    ip: &str,
) -> Vec<MvtLayer> {
    let response = get_tile(app, layer, lon, lat, z, jar, ip).await;
    assert_eq!(response.status(), StatusCode::OK, "{layer} z{z}");
    assert_eq!(
        response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some(MVT_CONTENT_TYPE),
        "{layer} z{z}"
    );
    let bytes = body_bytes(response).await;
    mvt_layers(&bytes)
}

async fn assert_empty_tile(
    app: &Router,
    layer: &str,
    lon: f64,
    lat: f64,
    z: u32,
    jar: &CookieJar,
    ip: &str,
) {
    let response = get_tile(app, layer, lon, lat, z, jar, ip).await;
    assert_eq!(response.status(), StatusCode::OK, "{layer} z{z}");
    assert_eq!(
        response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some(MVT_CONTENT_TYPE),
        "{layer} z{z}"
    );
    let bytes = body_bytes(response).await;
    assert!(
        bytes.is_empty(),
        "{layer} z{z} must return an empty tile, got {} bytes",
        bytes.len()
    );
}

fn layer<'a>(layers: &'a [MvtLayer], name: &str) -> &'a MvtLayer {
    layers
        .iter()
        .find(|layer| layer.name == name)
        .unwrap_or_else(|| panic!("missing {name} layer"))
}

fn properties<'a>(layer: &'a MvtLayer, tags: &[u32]) -> Vec<(&'a str, &'a MvtValue)> {
    layer.properties(tags)
}

fn value<'a>(properties: &'a [(&'a str, &'a MvtValue)], key: &str) -> Option<&'a MvtValue> {
    properties
        .iter()
        .find(|(candidate, _)| *candidate == key)
        .map(|(_, value)| *value)
}

fn as_number(value: &MvtValue) -> Option<f64> {
    match value {
        MvtValue::Float(value) => Some(f64::from(*value)),
        MvtValue::Double(value) => Some(*value),
        MvtValue::Int(value) | MvtValue::SInt(value) => Some(*value as f64),
        MvtValue::UInt(value) => Some(*value as f64),
        // PostGIS encodes arbitrary-precision `numeric` columns (such as
        // `capacity_gbps`) as textual MVT values; the UI parses them back.
        MvtValue::String(value) => value.parse().ok(),
        _ => None,
    }
}

fn assert_property_keys(layer: &MvtLayer, tags: &[u32], expected: &[&str]) {
    let mut keys: Vec<&str> = properties(layer, tags)
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    keys.sort_unstable();
    let mut expected = expected.to_vec();
    expected.sort_unstable();
    assert_eq!(keys, expected, "exact MVT property set");
}

type FeatureProps<'a> = (&'a [u32], Vec<(&'a str, &'a MvtValue)>);

fn feature_with<'a>(layer: &'a MvtLayer, key: &str, expected: &str) -> Option<FeatureProps<'a>> {
    layer.features.iter().find_map(|tags| {
        let properties = properties(layer, tags);
        (value(&properties, key).and_then(MvtValue::as_str) == Some(expected))
            .then_some((tags.as_slice(), properties))
    })
}

fn feature_by_id<'a>(layer: &'a MvtLayer, key: &str, expected: i64) -> Option<FeatureProps<'a>> {
    layer.features.iter().find_map(|tags| {
        let properties = properties(layer, tags);
        (value(&properties, key).and_then(MvtValue::as_i64) == Some(expected))
            .then_some((tags.as_slice(), properties))
    })
}

fn assert_layer_keys_safe(layer: &MvtLayer) {
    for forbidden in [
        "raw",
        "email",
        "phone",
        "notes",
        "contact",
        "contact_email",
        "contact_phone",
        "address",
        "ipaddr4",
        "ipaddr6",
        "consent_reference",
        "consent_date",
        "privacy_review",
    ] {
        assert!(
            !layer.keys.iter().any(|key| key == forbidden),
            "forbidden MVT key {forbidden} in {}",
            layer.name
        );
    }
}

/// Clipped MVT geometry coordinates must stay within the 4096 tile plus the
/// 64-unit buffer (the same clamp applied by `ST_AsMVTGeom`).
fn assert_geometry_within_tile_buffer(layer: &MvtLayer) {
    for geometry in &layer.geometries {
        assert!(!geometry.is_empty(), "feature geometry in {}", layer.name);
        for &(x, y) in geometry {
            assert!(
                (-64..=4096 + 64).contains(&x) && (-64..=4096 + 64).contains(&y),
                "geometry point ({x},{y}) escaped tile buffer in {}",
                layer.name
            );
        }
    }
}

struct Fixtures {
    osm_route_id: i64,
    osm_segment_id: i64,
    emodnet_route_id: i64,
    emodnet_segment_id: i64,
    pending_route_id: i64,
    pending_segment_id: i64,
    inactive_route_id: i64,
    inactive_segment_route_id: i64,
    pending_segment_route_id: i64,
    eu_landing_id: i64,
    external_landing_id: i64,
    no_location_landing_id: i64,
    inactive_landing_id: i64,
    pending_landing_id: i64,
}

#[allow(clippy::too_many_arguments)]
async fn insert_landing(
    pool: &PgPool,
    source_key: &str,
    external_id: &str,
    name: &str,
    city_name: &str,
    country_code: Option<&str>,
    scope: &str,
    external_country_code: Option<&str>,
    external_country_name: Option<&str>,
    lon_lat: Option<(f64, f64)>,
    location_precision: &str,
    status: &str,
    active: bool,
) -> i64 {
    let (lon, lat) = match lon_lat {
        Some((lon, lat)) => (Some(lon), Some(lat)),
        None => (None, None),
    };
    sqlx::query_scalar(
        "INSERT INTO network_landing_points (
             source_key, external_id, name, city_name, country_code, scope,
             external_country_code, external_country_name, location,
             location_precision, status, active
         ) VALUES (
             $1, $2, $3, $4, $5, $6, $7, $8,
             ST_SetSRID(ST_MakePoint($9, $10), 4326)::geography,
             $11, $12, $13
         ) RETURNING id",
    )
    .bind(source_key)
    .bind(external_id)
    .bind(name)
    .bind(city_name)
    .bind(country_code)
    .bind(scope)
    .bind(external_country_code)
    .bind(external_country_name)
    .bind(lon)
    .bind(lat)
    .bind(location_precision)
    .bind(status)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert landing point")
}

#[allow(clippy::too_many_arguments)]
async fn insert_route(
    pool: &PgPool,
    source_key: &str,
    external_id: &str,
    name: &str,
    route_type: &str,
    status: &str,
    cross_border: bool,
    owners: &[&str],
    capacity_gbps: Option<f64>,
    fiber_pairs: Option<i16>,
    confidence: &str,
    active: bool,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             cross_border, owners, capacity_gbps, fiber_pairs, confidence, active
         ) VALUES (
             $1, $2, $3, lower($3), $4, $5, $6, $7, $8, $9, $10, $11
         ) RETURNING id",
    )
    .bind(source_key)
    .bind(external_id)
    .bind(name)
    .bind(route_type)
    .bind(status)
    .bind(cross_border)
    .bind(
        owners
            .iter()
            .map(|owner| (*owner).to_owned())
            .collect::<Vec<_>>(),
    )
    .bind(capacity_gbps)
    .bind(fiber_pairs)
    .bind(confidence)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert network route")
}

#[allow(clippy::too_many_arguments)]
async fn insert_segment(
    pool: &PgPool,
    route_id: i64,
    source_key: &str,
    external_id: &str,
    from_landing_id: i64,
    to_landing_id: Option<i64>,
    geometry_kind: &str,
    is_approximate: bool,
    wkt: &str,
    confidence: &str,
    active: bool,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_route_segments (
             route_id, source_key, external_id, from_landing_id, to_landing_id,
             from_country_code, to_country_code, geometry_kind, is_approximate,
             geom, confidence, active
         ) VALUES (
             $1, $2, $3, $4, $5, 'PL', 'PL', $6, $7,
             ST_SetSRID(ST_GeomFromText($8), 4326), $9, $10
         ) RETURNING id",
    )
    .bind(route_id)
    .bind(source_key)
    .bind(external_id)
    .bind(from_landing_id)
    .bind(to_landing_id)
    .bind(geometry_kind)
    .bind(is_approximate)
    .bind(wkt)
    .bind(confidence)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert network route segment")
}

async fn seed(pool: &PgPool) -> Fixtures {
    let eu_landing_id = insert_landing(
        pool,
        "OSM",
        "test:landing:eu",
        "Warszawa Landing",
        "Warszawa",
        Some("PL"),
        "EUROPE",
        None,
        None,
        Some((21.03, 52.235)),
        "EXACT_PUBLIC",
        "ACTIVE",
        true,
    )
    .await;
    let external_landing_id = insert_landing(
        pool,
        "EMODNET_HA",
        "test:landing:external",
        "Alexandria External Landing",
        "Alexandria",
        None,
        "EXTERNAL",
        Some("EG"),
        Some("Egypt"),
        Some((29.9, 31.2)),
        "APPROXIMATE",
        "ACTIVE",
        true,
    )
    .await;
    let no_location_landing_id = insert_landing(
        pool,
        "OSM",
        "test:landing:nolocation",
        "No Location Landing",
        "Krakow",
        Some("PL"),
        "EUROPE",
        None,
        None,
        None,
        "CITY",
        "ACTIVE",
        true,
    )
    .await;
    let inactive_landing_id = insert_landing(
        pool,
        "OSM",
        "test:landing:inactive",
        "Inactive Landing",
        "Warszawa",
        Some("PL"),
        "EUROPE",
        None,
        None,
        Some((21.05, 52.24)),
        "EXACT_PUBLIC",
        "ACTIVE",
        false,
    )
    .await;
    let pending_landing_id = insert_landing(
        pool,
        "OPEN_FIBRE_DATA",
        "test:landing:pending",
        "Pending Landing",
        "Pendingowo",
        Some("PL"),
        "EUROPE",
        None,
        None,
        Some((10.0, 50.0)),
        "EXACT_PUBLIC",
        "ACTIVE",
        true,
    )
    .await;

    let osm_route_id = insert_route(
        pool,
        "OSM",
        "test:route:osm",
        "Warszawa Fiber Exact",
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        false,
        &["Test Fiber Owner", "Second Owner"],
        Some(400.0),
        Some(96),
        "HIGH",
        true,
    )
    .await;
    let osm_segment_id = insert_segment(
        pool,
        osm_route_id,
        "OSM",
        "test:segment:osm",
        eu_landing_id,
        Some(eu_landing_id),
        "SOURCE_GEOMETRY",
        false,
        "LINESTRING(21.02 52.23, 21.045 52.24)",
        "HIGH",
        true,
    )
    .await;

    let emodnet_route_id = insert_route(
        pool,
        "EMODNET_HA",
        "test:route:emodnet",
        "Baltic Submarine Approx",
        "SUBMARINE_CABLE",
        "PLANNED",
        true,
        &[],
        None,
        None,
        "MEDIUM",
        true,
    )
    .await;
    let emodnet_segment_id = insert_segment(
        pool,
        emodnet_route_id,
        "EMODNET_HA",
        "test:segment:emodnet",
        eu_landing_id,
        None,
        "CURVED_APPROX",
        true,
        "LINESTRING(21.6 52.7, 21.8 52.9)",
        "LOW",
        true,
    )
    .await;

    // A route entirely outside the Warsaw tile at zoom 8 (Berlin).
    let outside_route_id = insert_route(
        pool,
        "OSM",
        "test:route:outside",
        "Berlin Outside Route",
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        false,
        &[],
        None,
        None,
        "MEDIUM",
        true,
    )
    .await;
    insert_segment(
        pool,
        outside_route_id,
        "OSM",
        "test:segment:outside",
        eu_landing_id,
        None,
        "SOURCE_GEOMETRY",
        false,
        "LINESTRING(13.35 52.48, 13.45 52.52)",
        "MEDIUM",
        true,
    )
    .await;

    // Pending source rows are not gated in, even when active and located.
    let pending_route_id = insert_route(
        pool,
        "OPEN_FIBRE_DATA",
        "test:route:pending",
        "Pending Source Route",
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        false,
        &[],
        Some(100.0),
        Some(12),
        "HIGH",
        true,
    )
    .await;
    let pending_segment_id = insert_segment(
        pool,
        pending_route_id,
        "OPEN_FIBRE_DATA",
        "test:segment:pending",
        eu_landing_id,
        None,
        "SOURCE_GEOMETRY",
        false,
        "LINESTRING(10.0 50.0, 10.05 50.05)",
        "HIGH",
        true,
    )
    .await;

    // Inactive route and inactive segment must both be hidden.
    let inactive_route_id = insert_route(
        pool,
        "OSM",
        "test:route:inactive",
        "Inactive Route",
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        false,
        &[],
        None,
        None,
        "HIGH",
        false,
    )
    .await;
    insert_segment(
        pool,
        inactive_route_id,
        "OSM",
        "test:segment:inactive-route",
        eu_landing_id,
        None,
        "SOURCE_GEOMETRY",
        false,
        "LINESTRING(21.01 52.22, 21.02 52.23)",
        "HIGH",
        true,
    )
    .await;
    let inactive_segment_route_id = insert_route(
        pool,
        "OSM",
        "test:route:inactive-segment",
        "Inactive Segment Route",
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        false,
        &[],
        None,
        None,
        "HIGH",
        true,
    )
    .await;
    insert_segment(
        pool,
        inactive_segment_route_id,
        "OSM",
        "test:segment:inactive-segment",
        eu_landing_id,
        None,
        "SOURCE_GEOMETRY",
        false,
        "LINESTRING(21.01 52.22, 21.02 52.23)",
        "HIGH",
        false,
    )
    .await;

    // Route source is approved, but its segment source is pending: both the
    // parent and segment catalog gates must pass before the feature renders.
    let pending_segment_route_id = insert_route(
        pool,
        "OSM",
        "test:route:pending-segment",
        "Pending Segment Route",
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        false,
        &[],
        None,
        None,
        "HIGH",
        true,
    )
    .await;
    insert_segment(
        pool,
        pending_segment_route_id,
        "OPEN_FIBRE_DATA",
        "test:segment:pending-source",
        eu_landing_id,
        None,
        "SOURCE_GEOMETRY",
        false,
        "LINESTRING(21.01 52.22, 21.02 52.23)",
        "HIGH",
        true,
    )
    .await;

    Fixtures {
        osm_route_id,
        osm_segment_id,
        emodnet_route_id,
        emodnet_segment_id,
        pending_route_id,
        pending_segment_id,
        inactive_route_id,
        inactive_segment_route_id,
        pending_segment_route_id,
        eu_landing_id,
        external_landing_id,
        no_location_landing_id,
        inactive_landing_id,
        pending_landing_id,
    }
}

#[test]
fn tile_layer_contract_exposes_exact_names_and_min_zooms() {
    use api_server::db::tiles::{
        NETWORK_LANDING_POINTS_MIN_ZOOM, NETWORK_ROUTES_MIN_ZOOM, TileLayer,
    };

    assert_eq!(TileLayer::NetworkRoutes.as_str(), "network_routes");
    assert_eq!(
        TileLayer::from_str("network_routes"),
        Some(TileLayer::NetworkRoutes)
    );
    assert_eq!(
        TileLayer::NetworkLandingPoints.as_str(),
        "network_landing_points"
    );
    assert_eq!(
        TileLayer::from_str("network_landing_points"),
        Some(TileLayer::NetworkLandingPoints)
    );
    assert!(TileLayer::NetworkRoutes.is_current_only());
    assert!(TileLayer::NetworkLandingPoints.is_current_only());
    assert!(!TileLayer::NetworkRoutes.is_live());
    assert!(!TileLayer::NetworkLandingPoints.is_live());
    assert_eq!(NETWORK_ROUTES_MIN_ZOOM, 2);
    assert_eq!(NETWORK_LANDING_POINTS_MIN_ZOOM, 4);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_routes_tiles_require_authentication(pool: PgPool) {
    let state = common::state(pool);
    let app = api_server::app(state);
    let anonymous = CookieJar::default();
    let ip = "198.51.100.220";

    for (layer, z) in [(ROUTES_LAYER, 2_u32), (LANDING_POINTS_LAYER, 4_u32)] {
        let response = get(&app, &tile_uri(layer, z, 0, 0), &anonymous, ip).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{layer}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_routes_tiles_enforce_zoom_gates_and_validation(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        "198.51.100.221",
        "network-routes-tiles-validation-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let _fixtures = seed(&pool).await;
    let ip = "198.51.100.221";

    // Routes start at z=2, landing points at z=4; below that a 200 empty tile.
    assert_empty_tile(&app, ROUTES_LAYER, 21.03, 52.235, 1, &jar, ip).await;
    let z2_layers = tile_layers(&app, ROUTES_LAYER, 21.03, 52.235, 2, &jar, ip).await;
    assert!(
        !layer(&z2_layers, ROUTES_LAYER).features.is_empty(),
        "network_routes must render at z=2"
    );
    assert_empty_tile(&app, LANDING_POINTS_LAYER, 21.03, 52.235, 3, &jar, ip).await;
    let z4_layers = tile_layers(&app, LANDING_POINTS_LAYER, 21.03, 52.235, 4, &jar, ip).await;
    assert!(
        !layer(&z4_layers, LANDING_POINTS_LAYER).features.is_empty(),
        "network_landing_points must render at z=4"
    );

    let (x, y) = tile_for(21.03, 52.235, 5);
    for layer_name in [ROUTES_LAYER, LANDING_POINTS_LAYER] {
        let base = tile_uri(layer_name, 5, x, y);

        let (status, error) = get_error(&app, &format!("{base}?as_of=2026-01-01"), &jar, ip).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{layer_name} as_of");
        assert_eq!(
            error["error"]["message"], "as_of is not supported for current data",
            "{layer_name}"
        );

        let (status, error) = get_error(&app, &format!("{base}?category=HOTSPOT"), &jar, ip).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{layer_name} category");
        assert_eq!(
            error["error"]["message"],
            format!("category is not supported for {layer_name} tiles")
        );

        let (status, error) = get_error(&app, &format!("{base}?source=OSM"), &jar, ip).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{layer_name} source");
        assert_eq!(
            error["error"]["message"],
            format!("source is not supported for {layer_name} tiles")
        );
    }

    let malformed = get_error(&app, &tile_uri("network_routes_unknown", 5, x, y), &jar, ip).await;
    assert_eq!(malformed.0, StatusCode::BAD_REQUEST);
    assert_eq!(malformed.1["error"]["message"], "unknown tile layer");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_route_tiles_render_exact_and_approx_with_allowlisted_properties(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        "198.51.100.222",
        "network-routes-tiles-properties-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;
    let ip = "198.51.100.222";

    let layers = tile_layers(&app, ROUTES_LAYER, 21.03, 52.235, 5, &jar, ip).await;
    let routes = layer(&layers, ROUTES_LAYER);
    assert_layer_keys_safe(routes);
    assert_geometry_within_tile_buffer(routes);

    let (exact_tags, exact) = feature_by_id(routes, "route_id", fixtures.osm_route_id)
        .expect("exact OSM route must render");
    assert_eq!(
        value(&exact, "segment_id").and_then(MvtValue::as_i64),
        Some(fixtures.osm_segment_id)
    );
    assert_eq!(
        value(&exact, "name").and_then(MvtValue::as_str),
        Some("Warszawa Fiber Exact")
    );
    assert_eq!(
        value(&exact, "route_type").and_then(MvtValue::as_str),
        Some("TERRESTRIAL_FIBER")
    );
    assert_eq!(
        value(&exact, "status").and_then(MvtValue::as_str),
        Some("ACTIVE")
    );
    assert_eq!(
        value(&exact, "cross_border").and_then(MvtValue::as_bool),
        Some(false)
    );
    assert_eq!(
        value(&exact, "is_approximate").and_then(MvtValue::as_bool),
        Some(false)
    );
    assert_eq!(
        value(&exact, "geometry_kind").and_then(MvtValue::as_str),
        Some("SOURCE_GEOMETRY")
    );
    assert_eq!(
        value(&exact, "confidence").and_then(MvtValue::as_str),
        Some("HIGH")
    );
    assert_eq!(
        value(&exact, "owners").and_then(MvtValue::as_str),
        Some("Test Fiber Owner; Second Owner")
    );
    assert!(
        value(&exact, "capacity_gbps")
            .and_then(as_number)
            .is_some_and(|value| (value - 400.0).abs() < 1e-6)
    );
    assert_eq!(
        value(&exact, "fiber_pairs").and_then(MvtValue::as_i64),
        Some(96)
    );
    assert_property_keys(routes, exact_tags, &ROUTE_PROPERTIES);

    let (approx_tags, approx) = feature_by_id(routes, "route_id", fixtures.emodnet_route_id)
        .expect("approximate EMODNET_HA route must render");
    assert_eq!(
        value(&approx, "segment_id").and_then(MvtValue::as_i64),
        Some(fixtures.emodnet_segment_id)
    );
    assert_eq!(
        value(&approx, "name").and_then(MvtValue::as_str),
        Some("Baltic Submarine Approx")
    );
    assert_eq!(
        value(&approx, "route_type").and_then(MvtValue::as_str),
        Some("SUBMARINE_CABLE")
    );
    assert_eq!(
        value(&approx, "status").and_then(MvtValue::as_str),
        Some("PLANNED")
    );
    assert_eq!(
        value(&approx, "cross_border").and_then(MvtValue::as_bool),
        Some(true)
    );
    assert_eq!(
        value(&approx, "is_approximate").and_then(MvtValue::as_bool),
        Some(true)
    );
    assert_eq!(
        value(&approx, "geometry_kind").and_then(MvtValue::as_str),
        Some("CURVED_APPROX")
    );
    assert_eq!(
        value(&approx, "confidence").and_then(MvtValue::as_str),
        Some("LOW")
    );
    assert_eq!(
        value(&approx, "owners").and_then(MvtValue::as_str),
        Some("")
    );
    // Missing numeric values are NULL in SQL and therefore omitted by MVT.
    assert!(value(&approx, "capacity_gbps").is_none());
    assert!(value(&approx, "fiber_pairs").is_none());
    let mut approx_expected = ROUTE_PROPERTIES.to_vec();
    approx_expected.retain(|key| *key != "capacity_gbps" && *key != "fiber_pairs");
    assert_property_keys(routes, approx_tags, &approx_expected);

    // Every feature uses only the allowlisted property names.
    for tags in &routes.features {
        for (key, _) in properties(routes, tags) {
            assert!(
                ROUTE_PROPERTIES.contains(&key),
                "unexpected route property {key}"
            );
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_landing_point_tiles_render_scope_and_precision_properties(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        "198.51.100.223",
        "network-landing-tiles-properties-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;
    let ip = "198.51.100.223";

    let layers = tile_layers(&app, LANDING_POINTS_LAYER, 21.03, 52.235, 5, &jar, ip).await;
    let landings = layer(&layers, LANDING_POINTS_LAYER);
    assert_layer_keys_safe(landings);
    assert_geometry_within_tile_buffer(landings);

    let (eu_tags, eu) = feature_by_id(landings, "landing_id", fixtures.eu_landing_id)
        .expect("Europe landing point must render");
    assert_eq!(
        value(&eu, "name").and_then(MvtValue::as_str),
        Some("Warszawa Landing")
    );
    assert_eq!(
        value(&eu, "scope").and_then(MvtValue::as_str),
        Some("EUROPE")
    );
    assert_eq!(
        value(&eu, "country_code").and_then(MvtValue::as_str),
        Some("PL")
    );
    assert!(value(&eu, "external_country_code").is_none());
    assert_eq!(
        value(&eu, "city_name").and_then(MvtValue::as_str),
        Some("Warszawa")
    );
    assert_eq!(
        value(&eu, "location_precision").and_then(MvtValue::as_str),
        Some("EXACT_PUBLIC")
    );
    assert_eq!(
        value(&eu, "status").and_then(MvtValue::as_str),
        Some("ACTIVE")
    );
    let mut eu_expected = LANDING_POINT_PROPERTIES.to_vec();
    eu_expected.retain(|key| *key != "external_country_code");
    assert_property_keys(landings, eu_tags, &eu_expected);

    // External landing (outside Europe) renders with its external fields and
    // without a fabricated country_code.
    let external_layers = tile_layers(&app, LANDING_POINTS_LAYER, 29.9, 31.2, 5, &jar, ip).await;
    let external_landings = layer(&external_layers, LANDING_POINTS_LAYER);
    assert_geometry_within_tile_buffer(external_landings);
    assert_eq!(external_landings.features.len(), 1);
    let (external_tags, external) = feature_by_id(
        external_landings,
        "landing_id",
        fixtures.external_landing_id,
    )
    .expect("external landing point must render");
    assert_eq!(
        value(&external, "name").and_then(MvtValue::as_str),
        Some("Alexandria External Landing")
    );
    assert_eq!(
        value(&external, "scope").and_then(MvtValue::as_str),
        Some("EXTERNAL")
    );
    assert!(value(&external, "country_code").is_none());
    assert_eq!(
        value(&external, "external_country_code").and_then(MvtValue::as_str),
        Some("EG")
    );
    assert_eq!(
        value(&external, "city_name").and_then(MvtValue::as_str),
        Some("Alexandria")
    );
    assert_eq!(
        value(&external, "location_precision").and_then(MvtValue::as_str),
        Some("APPROXIMATE")
    );
    assert_eq!(
        value(&external, "status").and_then(MvtValue::as_str),
        Some("ACTIVE")
    );
    let mut external_expected = LANDING_POINT_PROPERTIES.to_vec();
    external_expected.retain(|key| *key != "country_code");
    assert_property_keys(external_landings, external_tags, &external_expected);

    for tags in &landings.features {
        for (key, _) in properties(landings, tags) {
            assert!(
                LANDING_POINT_PROPERTIES.contains(&key),
                "unexpected landing property {key}"
            );
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_tiles_apply_geometry_filters_active_and_source_gates(pool: PgPool) {
    let (state, app, jar) = logged_in(
        &pool,
        "198.51.100.224",
        "network-routes-tiles-gates-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;
    let ip = "198.51.100.224";

    // z8 around Warsaw contains the exact OSM route only: the EMODNET route,
    // Berlin route, pending rows, inactive rows and pending-segment route must
    // all be excluded.
    let warsaw_layers = tile_layers(&app, ROUTES_LAYER, 21.03, 52.235, 8, &jar, ip).await;
    let warsaw_routes = layer(&warsaw_layers, ROUTES_LAYER);
    let ids: Vec<i64> = warsaw_routes
        .features
        .iter()
        .filter_map(|tags| {
            value(&properties(warsaw_routes, tags), "route_id").and_then(MvtValue::as_i64)
        })
        .collect();
    assert_eq!(ids, vec![fixtures.osm_route_id]);

    // The outside route renders in its own Berlin tile, proving the tile filter
    // excludes it from Warsaw only because the geometry does not intersect.
    let berlin_layers = tile_layers(&app, ROUTES_LAYER, 13.4, 52.5, 8, &jar, ip).await;
    let berlin_routes = layer(&berlin_layers, ROUTES_LAYER);
    assert!(
        feature_with(berlin_routes, "name", "Berlin Outside Route").is_some(),
        "out-of-Warsaw route must render in the tile it intersects"
    );

    // Pending-source route tile is empty even though active rows exist there.
    assert_empty_tile(&app, ROUTES_LAYER, 10.0, 50.0, 8, &jar, ip).await;

    // Landing tile hides CITY/UNKNOWN rows without a location, inactive rows,
    // and pending-source rows.
    let landing_layers = tile_layers(&app, LANDING_POINTS_LAYER, 21.03, 52.235, 5, &jar, ip).await;
    let landings = layer(&landing_layers, LANDING_POINTS_LAYER);
    assert!(feature_by_id(landings, "landing_id", fixtures.eu_landing_id).is_some());
    for hidden in [
        fixtures.no_location_landing_id,
        fixtures.inactive_landing_id,
        fixtures.pending_landing_id,
    ] {
        assert!(
            feature_by_id(landings, "landing_id", hidden).is_none(),
            "landing {hidden} must be hidden"
        );
    }
    assert_empty_tile(&app, LANDING_POINTS_LAYER, 10.0, 50.0, 5, &jar, ip).await;

    // Disabling OSM removes its routes and landings.
    set_source_gate(&state.db, "OSM", false, "approved").await;
    assert_empty_tile(&app, ROUTES_LAYER, 21.03, 52.235, 8, &jar, ip).await;
    assert_empty_tile(&app, LANDING_POINTS_LAYER, 21.03, 52.235, 5, &jar, ip).await;
    // EMODNET_HA remains approved and renders its route and external landing.
    let emodnet_layers = tile_layers(&app, ROUTES_LAYER, 21.7, 52.8, 8, &jar, ip).await;
    assert!(
        feature_by_id(
            layer(&emodnet_layers, ROUTES_LAYER),
            "route_id",
            fixtures.emodnet_route_id
        )
        .is_some()
    );
    let external_layers = tile_layers(&app, LANDING_POINTS_LAYER, 29.9, 31.2, 5, &jar, ip).await;
    assert!(
        feature_by_id(
            layer(&external_layers, LANDING_POINTS_LAYER),
            "landing_id",
            fixtures.external_landing_id
        )
        .is_some()
    );

    // Pending licence status is equivalent to disabling: EMODNET_HA disappears.
    set_source_gate(&state.db, "EMODNET_HA", true, "pending").await;
    assert_empty_tile(&app, ROUTES_LAYER, 21.7, 52.8, 8, &jar, ip).await;
    assert_empty_tile(&app, LANDING_POINTS_LAYER, 29.9, 31.2, 5, &jar, ip).await;

    // The baseline Warsaw tile rendered the approved OSM route/segment while
    // excluding pending, inactive and pending-segment fixtures.
    assert!(feature_by_id(warsaw_routes, "route_id", fixtures.osm_route_id).is_some());
    assert!(feature_by_id(warsaw_routes, "segment_id", fixtures.osm_segment_id).is_some());
    for hidden_route in [
        fixtures.pending_route_id,
        fixtures.inactive_route_id,
        fixtures.inactive_segment_route_id,
        fixtures.pending_segment_route_id,
    ] {
        assert!(
            feature_by_id(warsaw_routes, "route_id", hidden_route).is_none(),
            "hidden route {hidden_route} must not render"
        );
    }
    assert!(
        feature_by_id(warsaw_routes, "segment_id", fixtures.pending_segment_id).is_none(),
        "pending-source segment must not render"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_tiles_enforce_route_and_landing_limit_caps(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        "198.51.100.225",
        "network-routes-tiles-caps-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;
    let ip = "198.51.100.225";

    sqlx::query(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             confidence, active
         )
         SELECT 'OSM', 'cap-route-' || g, 'Cap Route ' || g, 'cap route ' || g,
                'TERRESTRIAL_FIBER', 'ACTIVE', 'HIGH', true
         FROM generate_series(1, 5005) AS g",
    )
    .execute(&pool)
    .await
    .expect("insert cap routes");
    sqlx::query(
        "INSERT INTO network_route_segments (
             route_id, source_key, external_id, from_landing_id,
             geometry_kind, is_approximate, geom, confidence, active
         )
         SELECT r.id, 'OSM', 'cap-segment-' || r.id, $1,
                'SOURCE_GEOMETRY', false,
                ST_SetSRID(
                    ST_MakeLine(ST_MakePoint(21.02, 52.23), ST_MakePoint(21.04, 52.24)),
                    4326
                ),
                'HIGH', true
         FROM network_routes r
         WHERE r.external_id LIKE 'cap-route-%'",
    )
    .bind(fixtures.eu_landing_id)
    .execute(&pool)
    .await
    .expect("insert cap segments");
    sqlx::query(
        "INSERT INTO network_landing_points (
             source_key, external_id, name, city_name, country_code, scope,
             location, location_precision, status, active
         )
         SELECT 'OSM', 'cap-landing-' || g, 'Cap Landing ' || g, 'Warszawa', 'PL',
                'EUROPE',
                ST_SetSRID(ST_MakePoint(21.03, 52.235), 4326)::geography,
                'EXACT_PUBLIC', 'ACTIVE', true
         FROM generate_series(1, 2005) AS g",
    )
    .execute(&pool)
    .await
    .expect("insert cap landing points");

    let route_layers = tile_layers(&app, ROUTES_LAYER, 21.03, 52.235, 5, &jar, ip).await;
    assert_eq!(layer(&route_layers, ROUTES_LAYER).features.len(), 5000);

    let landing_layers = tile_layers(&app, LANDING_POINTS_LAYER, 21.03, 52.235, 5, &jar, ip).await;
    assert_eq!(
        layer(&landing_layers, LANDING_POINTS_LAYER).features.len(),
        2000
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_route_and_landing_tables_have_no_raw_or_contact_columns_and_reject_owners_email(
    pool: PgPool,
) {
    let columns: Vec<(String, String)> = sqlx::query_as(
        "SELECT table_name::text, column_name::text
         FROM information_schema.columns
         WHERE table_schema = 'public'
           AND table_name IN (
               'network_routes', 'network_landing_points', 'network_route_segments'
           )",
    )
    .fetch_all(&pool)
    .await
    .expect("read network route/landing table columns");

    let tables: std::collections::BTreeSet<&str> =
        columns.iter().map(|(table, _)| table.as_str()).collect();
    assert_eq!(
        tables.into_iter().collect::<Vec<_>>(),
        vec![
            "network_landing_points",
            "network_route_segments",
            "network_routes"
        ]
    );

    for (table, column) in &columns {
        for forbidden in [
            "raw", "email", "phone", "notes", "contact", "address", "ipaddr",
        ] {
            assert!(
                !column.to_ascii_lowercase().contains(forbidden),
                "forbidden column {table}.{column}"
            );
        }
    }

    let fixtures = seed(&pool).await;
    let error = sqlx::query("UPDATE network_routes SET owners = $2 WHERE id = $1")
        .bind(fixtures.osm_route_id)
        .bind(vec!["contact@example.test".to_owned()])
        .execute(&pool)
        .await
        .expect_err("owners containing @ must violate the check constraint");
    assert_eq!(
        error.as_database_error().and_then(|db| db.constraint()),
        Some("network_routes_owners_chk")
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_route_and_landing_tiles_require_written_consent_evidence(pool: PgPool) {
    use common::network_consent::{
        drop_consent_constraint, set_complete_consent_keys, set_incomplete_consent_variant,
    };

    let (state, app, jar) = logged_in(
        &pool,
        "203.0.113.201",
        "network-routes-tiles-consent-admin",
        "network routes tiles consent password",
    )
    .await;
    let ip = "203.0.113.201";
    let fixtures = seed(&pool).await;
    set_complete_consent_keys(&state.db, &["OSM", "EMODNET_HA", "OPEN_FIBRE_DATA"]).await;

    let layers = tile_layers(&app, ROUTES_LAYER, 21.03, 52.235, 8, &jar, ip).await;
    let routes = layer(&layers, ROUTES_LAYER);
    assert!(feature_by_id(routes, "route_id", fixtures.osm_route_id).is_some());
    assert!(
        feature_by_id(routes, "route_id", fixtures.pending_segment_route_id).is_some(),
        "complete consent segment source renders its parent route"
    );
    let landing_layers = tile_layers(&app, LANDING_POINTS_LAYER, 21.03, 52.235, 5, &jar, ip).await;
    assert!(
        feature_by_id(
            layer(&landing_layers, LANDING_POINTS_LAYER),
            "landing_id",
            fixtures.eu_landing_id
        )
        .is_some()
    );
    let external_layers = tile_layers(&app, LANDING_POINTS_LAYER, 29.9, 31.2, 5, &jar, ip).await;
    assert!(
        feature_by_id(
            layer(&external_layers, LANDING_POINTS_LAYER),
            "landing_id",
            fixtures.external_landing_id
        )
        .is_some()
    );

    drop_consent_constraint(&state.db).await;
    // The route parent stays consented, but the segment source is approved
    // without complete written consent: the feature must disappear.
    set_incomplete_consent_variant(&state.db, "OPEN_FIBRE_DATA", 0).await;
    let layers = tile_layers(&app, ROUTES_LAYER, 21.03, 52.235, 8, &jar, ip).await;
    let routes = layer(&layers, ROUTES_LAYER);
    assert!(feature_by_id(routes, "route_id", fixtures.osm_route_id).is_some());
    assert!(feature_by_id(routes, "route_id", fixtures.pending_segment_route_id).is_none());

    for variant in 0..3 {
        for key in ["OSM", "EMODNET_HA"] {
            set_incomplete_consent_variant(&state.db, key, variant).await;
        }
        assert_empty_tile(&app, ROUTES_LAYER, 21.03, 52.235, 8, &jar, ip).await;
        assert_empty_tile(&app, LANDING_POINTS_LAYER, 21.03, 52.235, 5, &jar, ip).await;
        assert_empty_tile(&app, LANDING_POINTS_LAYER, 29.9, 31.2, 5, &jar, ip).await;
    }
}
