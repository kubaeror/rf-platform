//! Wave 6 network MVT tile tests (cities, boundaries, facilities, IXPs).
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_tiles -- --ignored`
//!
//! All four layers are authenticated, current-only, source-gated, and carry
//! only allowlisted public properties. The shared `common::network::seed`
//! fixture provides PL/DE cities, boundaries, mapped facilities, IXPs, and
//! declared capacity relations. No live network is used.

mod common;

use axum::Router;
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use sqlx::PgPool;

use common::mvt::{MvtLayer, MvtValue, mvt_layers};
use common::network::{get, get_error, logged_in, seed};
use common::network_routes::set_source_gate;
use common::{CookieJar, body_bytes};

const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";
const NETWORK_LAYERS: [&str; 4] = [
    "network_cities",
    "network_city_boundaries",
    "network_facilities",
    "network_ixps",
];
const ADMIN_PASSWORD: &str = "network tiles password";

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

fn feature_with<'a>(layer: &'a MvtLayer, key: &str, expected: &str) -> FeatureProps<'a> {
    layer
        .features
        .iter()
        .find_map(|tags| {
            let properties = properties(layer, tags);
            (value(&properties, key).and_then(MvtValue::as_str) == Some(expected))
                .then_some((tags.as_slice(), properties))
        })
        .unwrap_or_else(|| panic!("missing feature with {key}={expected}"))
}

fn feature_by_id<'a>(layer: &'a MvtLayer, key: &str, expected: i64) -> Option<FeatureProps<'a>> {
    layer.features.iter().find_map(|tags| {
        let properties = properties(layer, tags);
        (value(&properties, key).and_then(MvtValue::as_i64) == Some(expected))
            .then_some((tags.as_slice(), properties))
    })
}

fn assert_layer_keys_safe(layer: &MvtLayer) {
    let forbidden_keys = [
        "raw",
        "info_traffic",
        "email",
        "phone",
        "notes",
        "ipaddr4",
        "ipaddr6",
        "contact_email",
        "contact_phone",
        "consent_reference",
        "consent_date",
        "privacy_review",
    ];
    for forbidden in forbidden_keys {
        assert!(
            !layer.keys.iter().any(|key| key == forbidden),
            "forbidden MVT key {forbidden} in {}",
            layer.name
        );
    }
    let serialized_values = format!("{:?}", layer.values);
    assert!(
        !serialized_values.contains("PRIVATE_CONTACT")
            && !serialized_values.contains("RAW_PAYLOAD"),
        "forbidden payload sentinel reached {} values",
        layer.name
    );
    for tags in &layer.features {
        let feature_properties = properties(layer, tags);
        let serialized = format!("{feature_properties:?}");
        assert!(
            !serialized.contains("PRIVATE_CONTACT") && !serialized.contains("RAW_PAYLOAD"),
            "forbidden payload sentinel reached {} feature properties: {serialized}",
            layer.name
        );
        for (key, value) in feature_properties {
            assert!(
                !forbidden_keys.contains(&key),
                "forbidden MVT feature property {key} in {}",
                layer.name
            );
            let serialized_value = format!("{value:?}");
            assert!(
                !serialized_value.contains("PRIVATE_CONTACT")
                    && !serialized_value.contains("RAW_PAYLOAD"),
                "forbidden payload sentinel value in {} property {key}: {serialized_value}",
                layer.name
            );
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_tiles_require_authentication(pool: PgPool) {
    let (_state, app, _jar) = logged_in(
        &pool,
        "198.51.100.185",
        "network-tiles-auth-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let anonymous = CookieJar::default();

    for layer in NETWORK_LAYERS {
        let response = get(
            &app,
            &tile_uri(layer, 4, 8, 5),
            &anonymous,
            "198.51.100.185",
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{layer}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_tiles_enforce_zoom_gates_and_reject_as_of_category_source(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        "198.51.100.186",
        "network-tiles-zoom-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let _fixtures = seed(&pool).await;
    let ip = "198.51.100.186";
    const LON: f64 = 21.0122;
    const LAT: f64 = 52.2297;

    // z3: cities and IXPs start at z4.
    assert_empty_tile(&app, "network_cities", LON, LAT, 3, &jar, ip).await;
    assert_empty_tile(&app, "network_ixps", LON, LAT, 3, &jar, ip).await;

    // z4: cities and IXPs are non-empty; boundaries and facilities start at z5.
    assert!(
        !layer(
            &tile_layers(&app, "network_cities", LON, LAT, 4, &jar, ip).await,
            "network_cities"
        )
        .features
        .is_empty()
    );
    assert!(
        !layer(
            &tile_layers(&app, "network_ixps", LON, LAT, 4, &jar, ip).await,
            "network_ixps"
        )
        .features
        .is_empty()
    );
    assert_empty_tile(&app, "network_city_boundaries", LON, LAT, 4, &jar, ip).await;
    assert_empty_tile(&app, "network_facilities", LON, LAT, 4, &jar, ip).await;

    // z5: all four layers render seeded features.
    for layer_name in NETWORK_LAYERS {
        let layers = tile_layers(&app, layer_name, LON, LAT, 5, &jar, ip).await;
        assert!(
            !layer(&layers, layer_name).features.is_empty(),
            "{layer_name} should be non-empty at z5"
        );
    }

    // Current-only and per-layer filter validation.
    for layer_name in NETWORK_LAYERS {
        let base = tile_uri(layer_name, 5, 17, 10);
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
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_cities_apply_population_threshold_by_zoom(pool: PgPool) {
    let (state, app, jar) = logged_in(
        &pool,
        "198.51.100.187",
        "network-tiles-pop-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let _fixtures = seed(&pool).await;
    let ip = "198.51.100.187";

    let small_city_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_cities (
             country_code, city_key, name, normalized_name, location,
             population, population_year, timezone, source_key, external_id, active
         ) VALUES (
             'PL', 'pl:smallowo', 'Smallowo', 'smallowo',
             ST_SetSRID(ST_MakePoint(20.0, 52.0), 4326)::geography,
             20000, 2021, 'Europe/Warsaw', 'GEONAMES', 'pl-smallowo', true
         ) RETURNING id",
    )
    .fetch_one(&state.db)
    .await
    .expect("insert small city");

    let z5 = tile_layers(&app, "network_cities", 20.0, 52.0, 5, &jar, ip).await;
    let z5_cities = layer(&z5, "network_cities");
    assert!(
        feature_by_id(z5_cities, "city_id", small_city_id).is_none(),
        "20k city is hidden at z5 (threshold 300k)"
    );

    let z9 = tile_layers(&app, "network_cities", 20.0, 52.0, 9, &jar, ip).await;
    let z9_cities = layer(&z9, "network_cities");
    let (_tags, small) = feature_by_id(z9_cities, "city_id", small_city_id)
        .expect("20k city is visible at z9 without population threshold");
    assert_eq!(
        value(&small, "population").and_then(MvtValue::as_i64),
        Some(20_000)
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_tiles_return_empty_for_disabled_or_pending_sources(pool: PgPool) {
    let (state, app, jar) = logged_in(
        &pool,
        "198.51.100.188",
        "network-tiles-gate-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let _fixtures = seed(&pool).await;
    let ip = "198.51.100.188";
    const LON: f64 = 21.0122;
    const LAT: f64 = 52.2297;

    // Cities: GEONAMES disabled, then pending.
    set_source_gate(&state.db, "GEONAMES", false, "approved").await;
    assert_empty_tile(&app, "network_cities", LON, LAT, 5, &jar, ip).await;
    set_source_gate(&state.db, "GEONAMES", true, "pending").await;
    assert_empty_tile(&app, "network_cities", LON, LAT, 5, &jar, ip).await;
    set_source_gate(&state.db, "GEONAMES", true, "approved").await;

    // Boundaries: OSM and GISCO disabled leaves only the pending source.
    set_source_gate(&state.db, "OSM", false, "approved").await;
    set_source_gate(&state.db, "EUROSTAT_GISCO", false, "approved").await;
    assert_empty_tile(&app, "network_city_boundaries", LON, LAT, 5, &jar, ip).await;
    set_source_gate(&state.db, "OSM", true, "approved").await;
    set_source_gate(&state.db, "EUROSTAT_GISCO", true, "approved").await;

    // Facilities and IXPs: OSM and PeeringDB disabled leaves only pending rows.
    set_source_gate(&state.db, "OSM", false, "approved").await;
    set_source_gate(&state.db, "PEERINGDB", false, "approved").await;
    assert_empty_tile(&app, "network_facilities", LON, LAT, 5, &jar, ip).await;
    assert_empty_tile(&app, "network_ixps", LON, LAT, 5, &jar, ip).await;

    // Pending license status is equivalent to disabled.
    set_source_gate(&state.db, "PEERINGDB", true, "pending").await;
    assert_empty_tile(&app, "network_facilities", LON, LAT, 5, &jar, ip).await;
    assert_empty_tile(&app, "network_ixps", LON, LAT, 5, &jar, ip).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_tiles_render_exact_safe_properties_and_gated_capacity_aggregates(pool: PgPool) {
    let (state, app, jar) = logged_in(
        &pool,
        "198.51.100.189",
        "network-tiles-props-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;
    let ip = "198.51.100.189";
    const LON: f64 = 21.03;
    const LAT: f64 = 52.235;

    let city_layers = tile_layers(&app, "network_cities", LON, LAT, 5, &jar, ip).await;
    let cities = layer(&city_layers, "network_cities");
    assert_layer_keys_safe(cities);
    let (city_tags, city) = feature_by_id(cities, "city_id", fixtures.pl_city)
        .unwrap_or_else(|| panic!("missing PL city feature"));
    assert_eq!(
        value(&city, "name").and_then(MvtValue::as_str),
        Some("Warszawa")
    );
    assert_eq!(
        value(&city, "country_code").and_then(MvtValue::as_str),
        Some("PL")
    );
    assert_eq!(
        value(&city, "population").and_then(MvtValue::as_i64),
        Some(1_790_651)
    );
    assert_eq!(
        value(&city, "facility_count").and_then(MvtValue::as_i64),
        Some(2)
    );
    assert_eq!(
        value(&city, "ixp_count").and_then(MvtValue::as_i64),
        Some(2)
    );
    assert_eq!(
        value(&city, "declared_ixp_speed_mbps").and_then(MvtValue::as_i64),
        Some(140_000)
    );
    assert_property_keys(
        cities,
        city_tags,
        &[
            "city_id",
            "name",
            "country_code",
            "population",
            "facility_count",
            "ixp_count",
            "declared_ixp_speed_mbps",
        ],
    );

    let boundary_layers = tile_layers(&app, "network_city_boundaries", LON, LAT, 5, &jar, ip).await;
    let boundaries = layer(&boundary_layers, "network_city_boundaries");
    assert_layer_keys_safe(boundaries);
    let (boundary_tags, boundary) = feature_with(boundaries, "name", "Warszawa OSM");
    assert!(
        value(&boundary, "boundary_id")
            .and_then(MvtValue::as_i64)
            .is_some()
    );
    assert_eq!(
        value(&boundary, "city_id").and_then(MvtValue::as_i64),
        Some(fixtures.pl_city)
    );
    assert_eq!(
        value(&boundary, "country_code").and_then(MvtValue::as_str),
        Some("PL")
    );
    assert_eq!(
        value(&boundary, "boundary_type").and_then(MvtValue::as_str),
        Some("ADMIN")
    );
    assert_eq!(
        value(&boundary, "source_key").and_then(MvtValue::as_str),
        Some("OSM")
    );
    assert_property_keys(
        boundaries,
        boundary_tags,
        &[
            "boundary_id",
            "city_id",
            "name",
            "country_code",
            "boundary_type",
            "source_key",
        ],
    );
    let (_gisco_tags, gisco) = feature_with(boundaries, "name", "Warszawa GISCO");
    assert_eq!(
        value(&gisco, "boundary_type").and_then(MvtValue::as_str),
        Some("URBAN_AREA")
    );
    assert!(feature_with_optional(boundaries, "name", "Pending Boundary").is_none());

    let facility_layers = tile_layers(&app, "network_facilities", LON, LAT, 5, &jar, ip).await;
    let facilities = layer(&facility_layers, "network_facilities");
    assert_layer_keys_safe(facilities);
    let (facility_tags, facility) = feature_with(facilities, "name", "PeeringDB Facility Beta");
    assert!(
        value(&facility, "facility_id")
            .and_then(MvtValue::as_i64)
            .is_some()
    );
    assert_eq!(
        value(&facility, "city_id").and_then(MvtValue::as_i64),
        Some(fixtures.pl_city)
    );
    assert_eq!(
        value(&facility, "city_name").and_then(MvtValue::as_str),
        Some("Warszawa")
    );
    assert_eq!(
        value(&facility, "country_code").and_then(MvtValue::as_str),
        Some("PL")
    );
    assert_eq!(
        value(&facility, "operator_name").and_then(MvtValue::as_str),
        Some("Test Org")
    );
    assert_eq!(
        value(&facility, "facility_type").and_then(MvtValue::as_str),
        Some("COLOCATION")
    );
    assert_eq!(
        value(&facility, "status").and_then(MvtValue::as_str),
        Some("ACTIVE")
    );
    assert_eq!(
        value(&facility, "location_precision").and_then(MvtValue::as_str),
        Some("EXACT_PUBLIC")
    );
    assert_eq!(
        value(&facility, "net_count").and_then(MvtValue::as_i64),
        Some(5)
    );
    assert_eq!(
        value(&facility, "ix_count").and_then(MvtValue::as_i64),
        Some(2)
    );
    assert_eq!(
        value(&facility, "carrier_count").and_then(MvtValue::as_i64),
        Some(1)
    );
    assert_eq!(
        value(&facility, "declared_ixp_speed_mbps").and_then(MvtValue::as_i64),
        Some(140_000)
    );
    assert_eq!(
        value(&facility, "declared_ixp_port_count").and_then(MvtValue::as_i64),
        Some(2)
    );
    assert_property_keys(
        facilities,
        facility_tags,
        &[
            "facility_id",
            "name",
            "city_id",
            "city_name",
            "country_code",
            "operator_name",
            "facility_type",
            "status",
            "location_precision",
            "net_count",
            "ix_count",
            "carrier_count",
            "declared_ixp_speed_mbps",
            "declared_ixp_port_count",
        ],
    );

    let ixp_layers = tile_layers(&app, "network_ixps", LON, LAT, 5, &jar, ip).await;
    let ixps = layer(&ixp_layers, "network_ixps");
    assert_layer_keys_safe(ixps);
    let (ixp_tags, ixp) = feature_with(ixps, "name", "PeeringDB IXP Beta");
    assert!(value(&ixp, "ixp_id").and_then(MvtValue::as_i64).is_some());
    assert_eq!(
        value(&ixp, "city_id").and_then(MvtValue::as_i64),
        Some(fixtures.pl_city)
    );
    assert_eq!(
        value(&ixp, "city_name").and_then(MvtValue::as_str),
        Some("Warszawa")
    );
    assert_eq!(
        value(&ixp, "country_code").and_then(MvtValue::as_str),
        Some("PL")
    );
    assert_eq!(
        value(&ixp, "operator_name").and_then(MvtValue::as_str),
        Some("Test Org")
    );
    assert_eq!(
        value(&ixp, "status").and_then(MvtValue::as_str),
        Some("ACTIVE")
    );
    assert_eq!(
        value(&ixp, "location_precision").and_then(MvtValue::as_str),
        Some("CITY")
    );
    assert_eq!(
        value(&ixp, "net_count").and_then(MvtValue::as_i64),
        Some(12)
    );
    assert_eq!(value(&ixp, "fac_count").and_then(MvtValue::as_i64), Some(3));
    assert_eq!(
        value(&ixp, "declared_speed_mbps").and_then(MvtValue::as_i64),
        Some(140_000)
    );
    assert_eq!(
        value(&ixp, "operational_speed_mbps").and_then(MvtValue::as_i64),
        Some(100_000)
    );
    assert_eq!(
        value(&ixp, "declared_port_count").and_then(MvtValue::as_i64),
        Some(2)
    );
    assert_eq!(
        value(&ixp, "operational_port_count").and_then(MvtValue::as_i64),
        Some(1)
    );
    assert_eq!(
        value(&ixp, "rs_peer_port_count").and_then(MvtValue::as_i64),
        Some(1)
    );
    assert_property_keys(
        ixps,
        ixp_tags,
        &[
            "ixp_id",
            "name",
            "city_id",
            "city_name",
            "country_code",
            "operator_name",
            "status",
            "location_precision",
            "net_count",
            "fac_count",
            "declared_speed_mbps",
            "operational_speed_mbps",
            "declared_port_count",
            "operational_port_count",
            "rs_peer_port_count",
        ],
    );

    // Disabling PEERINGDB zeroes every capacity aggregate and removes its
    // rows while keeping the aggregate properties at 0 (never leaking data).
    set_source_gate(&state.db, "PEERINGDB", false, "approved").await;

    let gated_city_layers = tile_layers(&app, "network_cities", LON, LAT, 5, &jar, ip).await;
    let gated_cities = layer(&gated_city_layers, "network_cities");
    assert_layer_keys_safe(gated_cities);
    let (gated_city_tags, gated_city) = feature_by_id(gated_cities, "city_id", fixtures.pl_city)
        .expect("PL city remains from GEONAMES");
    assert_eq!(
        value(&gated_city, "facility_count").and_then(MvtValue::as_i64),
        Some(1)
    );
    assert_eq!(
        value(&gated_city, "ixp_count").and_then(MvtValue::as_i64),
        Some(1)
    );
    assert_eq!(
        value(&gated_city, "declared_ixp_speed_mbps").and_then(MvtValue::as_i64),
        Some(0)
    );
    assert_property_keys(
        gated_cities,
        gated_city_tags,
        &[
            "city_id",
            "name",
            "country_code",
            "population",
            "facility_count",
            "ixp_count",
            "declared_ixp_speed_mbps",
        ],
    );

    let gated_facility_layers =
        tile_layers(&app, "network_facilities", LON, LAT, 5, &jar, ip).await;
    let gated_facilities = layer(&gated_facility_layers, "network_facilities");
    assert_layer_keys_safe(gated_facilities);
    assert!(feature_with_optional(gated_facilities, "name", "PeeringDB Facility Beta").is_none());
    let (gated_facility_tags, gated_facility) =
        feature_with(gated_facilities, "name", "OSM Facility Alpha");
    assert_eq!(
        value(&gated_facility, "operator_name").and_then(MvtValue::as_str),
        Some("OSM Operator")
    );
    assert_eq!(
        value(&gated_facility, "declared_ixp_speed_mbps").and_then(MvtValue::as_i64),
        Some(0)
    );
    assert_eq!(
        value(&gated_facility, "declared_ixp_port_count").and_then(MvtValue::as_i64),
        Some(0)
    );
    assert_property_keys(
        gated_facilities,
        gated_facility_tags,
        &[
            "facility_id",
            "name",
            "city_id",
            "city_name",
            "country_code",
            "operator_name",
            "facility_type",
            "status",
            "location_precision",
            "net_count",
            "ix_count",
            "carrier_count",
            "declared_ixp_speed_mbps",
            "declared_ixp_port_count",
        ],
    );

    let gated_ixp_layers = tile_layers(&app, "network_ixps", LON, LAT, 5, &jar, ip).await;
    let gated_ixps = layer(&gated_ixp_layers, "network_ixps");
    assert_layer_keys_safe(gated_ixps);
    assert!(feature_with_optional(gated_ixps, "name", "PeeringDB IXP Beta").is_none());
    let (gated_ixp_tags, gated_ixp) = feature_with(gated_ixps, "name", "OSM IXP Alpha");
    assert_eq!(
        value(&gated_ixp, "operator_name").and_then(MvtValue::as_str),
        Some("OSM Operator")
    );
    for key in [
        "declared_speed_mbps",
        "operational_speed_mbps",
        "declared_port_count",
        "operational_port_count",
        "rs_peer_port_count",
    ] {
        assert_eq!(
            value(&gated_ixp, key).and_then(MvtValue::as_i64),
            Some(0),
            "{key}"
        );
    }
    assert_property_keys(
        gated_ixps,
        gated_ixp_tags,
        &[
            "ixp_id",
            "name",
            "city_id",
            "city_name",
            "country_code",
            "operator_name",
            "status",
            "location_precision",
            "net_count",
            "fac_count",
            "declared_speed_mbps",
            "operational_speed_mbps",
            "declared_port_count",
            "operational_port_count",
            "rs_peer_port_count",
        ],
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_facility_and_ixp_tiles_hide_operator_name_when_operator_is_gated_or_inactive(
    pool: PgPool,
) {
    let (state, app, jar) = logged_in(
        &pool,
        "198.51.100.190",
        "network-tiles-operator-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let fixtures = seed(&pool).await;
    let ip = "198.51.100.190";
    const LON: f64 = 21.03;
    const LAT: f64 = 52.235;

    let gated_operator: i64 = sqlx::query_scalar(
        "INSERT INTO network_operators (
             source_key, external_id, name, normalized_name, operator_type,
             country_code, active
         ) VALUES ('GEONAMES', 'test:op:gated', 'Gated Source Operator',
                   'gated source operator', 'OTHER', 'PL', true)
         RETURNING id",
    )
    .fetch_one(&state.db)
    .await
    .expect("insert gated-source operator");
    let pending_operator: i64 = sqlx::query_scalar(
        "INSERT INTO network_operators (
             source_key, external_id, name, normalized_name, operator_type,
             country_code, active
         ) VALUES ('TEST_PENDING', 'test:op:pending', 'Pending Source Operator',
                   'pending source operator', 'OTHER', 'PL', true)
         RETURNING id",
    )
    .fetch_one(&state.db)
    .await
    .expect("insert pending-source operator");
    let inactive_operator: i64 = sqlx::query_scalar(
        "INSERT INTO network_operators (
             source_key, external_id, name, normalized_name, operator_type,
             country_code, active
         ) VALUES ('GEONAMES', 'test:op:inactive', 'Inactive Operator',
                   'inactive operator', 'OTHER', 'PL', false)
         RETURNING id",
    )
    .fetch_one(&state.db)
    .await
    .expect("insert inactive operator");

    for (external_id, name, operator_id, lon) in [
        (
            "test:fac:gated-op",
            "Gated Operator Facility",
            gated_operator,
            21.03,
        ),
        (
            "test:fac:pending-op",
            "Pending Operator Facility",
            pending_operator,
            21.04,
        ),
        (
            "test:fac:inactive-op",
            "Inactive Operator Facility",
            inactive_operator,
            21.05,
        ),
    ] {
        sqlx::query(
            "INSERT INTO network_facilities (
                 source_key, external_id, name, operator_id, city_id, city_name,
                 country_code, facility_type, location, location_precision, status, active
             ) VALUES (
                 'OSM', $1, $2, $3, $4, 'Warszawa', 'PL', 'OTHER',
                 ST_SetSRID(ST_MakePoint($5, 52.235), 4326)::geography,
                 'EXACT_PUBLIC', 'ACTIVE', true
             )",
        )
        .bind(external_id)
        .bind(name)
        .bind(operator_id)
        .bind(fixtures.pl_city)
        .bind(lon)
        .execute(&state.db)
        .await
        .expect("insert operator test facility");
    }

    for (external_id, name, operator_id, lon) in [
        (
            "test:ix:gated-op",
            "Gated Operator IXP",
            gated_operator,
            21.03,
        ),
        (
            "test:ix:pending-op",
            "Pending Operator IXP",
            pending_operator,
            21.04,
        ),
        (
            "test:ix:inactive-op",
            "Inactive Operator IXP",
            inactive_operator,
            21.05,
        ),
    ] {
        sqlx::query(
            "INSERT INTO network_ixps (
                 source_key, external_id, name, operator_id, city_id, city_name,
                 country_code, location, location_precision, status,
                 net_count, fac_count, active
             ) VALUES (
                 'OSM', $1, $2, $3, $4, 'Warszawa', 'PL',
                 ST_SetSRID(ST_MakePoint($5, 52.235), 4326)::geography,
                 'EXACT_PUBLIC', 'ACTIVE', 0, 0, true
             )",
        )
        .bind(external_id)
        .bind(name)
        .bind(operator_id)
        .bind(fixtures.pl_city)
        .bind(lon)
        .execute(&state.db)
        .await
        .expect("insert operator test IXP");
    }

    let facility_layers = tile_layers(&app, "network_facilities", LON, LAT, 5, &jar, ip).await;
    let facilities = layer(&facility_layers, "network_facilities");
    let (_, gated_facility) = feature_with(facilities, "name", "Gated Operator Facility");
    assert_eq!(
        value(&gated_facility, "operator_name").and_then(MvtValue::as_str),
        Some("Gated Source Operator")
    );
    for name in ["Pending Operator Facility", "Inactive Operator Facility"] {
        let (_, properties) = feature_with(facilities, "name", name);
        assert!(
            value(&properties, "operator_name").is_none(),
            "{name} must omit a gated/inactive operator name"
        );
    }

    let ixp_layers = tile_layers(&app, "network_ixps", LON, LAT, 5, &jar, ip).await;
    let ixps = layer(&ixp_layers, "network_ixps");
    let (_, gated_ixp) = feature_with(ixps, "name", "Gated Operator IXP");
    assert_eq!(
        value(&gated_ixp, "operator_name").and_then(MvtValue::as_str),
        Some("Gated Source Operator")
    );
    for name in ["Pending Operator IXP", "Inactive Operator IXP"] {
        let (_, properties) = feature_with(ixps, "name", name);
        assert!(
            value(&properties, "operator_name").is_none(),
            "{name} must omit a gated/inactive operator name"
        );
    }

    // Disabling the operator's source hides operator_name while the OSM
    // facility/IXP feature itself remains visible.
    set_source_gate(&state.db, "GEONAMES", false, "approved").await;
    let disabled_facility_layers =
        tile_layers(&app, "network_facilities", LON, LAT, 5, &jar, ip).await;
    let disabled_facilities = layer(&disabled_facility_layers, "network_facilities");
    let (_, disabled_facility) =
        feature_with(disabled_facilities, "name", "Gated Operator Facility");
    assert!(value(&disabled_facility, "operator_name").is_none());
    let disabled_ixp_layers = tile_layers(&app, "network_ixps", LON, LAT, 5, &jar, ip).await;
    let disabled_ixps = layer(&disabled_ixp_layers, "network_ixps");
    let (_, disabled_ixp) = feature_with(disabled_ixps, "name", "Gated Operator IXP");
    assert!(value(&disabled_ixp, "operator_name").is_none());

    // A pending licence behaves the same as a disabled source.
    set_source_gate(&state.db, "GEONAMES", true, "pending").await;
    let pending_facility_layers =
        tile_layers(&app, "network_facilities", LON, LAT, 5, &jar, ip).await;
    let pending_facilities = layer(&pending_facility_layers, "network_facilities");
    let (_, pending_facility) = feature_with(pending_facilities, "name", "Gated Operator Facility");
    assert!(value(&pending_facility, "operator_name").is_none());
    let pending_ixp_layers = tile_layers(&app, "network_ixps", LON, LAT, 5, &jar, ip).await;
    let pending_ixps = layer(&pending_ixp_layers, "network_ixps");
    let (_, pending_ixp) = feature_with(pending_ixps, "name", "Gated Operator IXP");
    assert!(value(&pending_ixp, "operator_name").is_none());
}

fn feature_with_optional<'a>(
    layer: &'a MvtLayer,
    key: &str,
    expected: &str,
) -> Option<FeatureProps<'a>> {
    layer.features.iter().find_map(|tags| {
        let properties = properties(layer, tags);
        (value(&properties, key).and_then(MvtValue::as_str) == Some(expected))
            .then_some((tags.as_slice(), properties))
    })
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_source_tables_have_no_raw_or_contact_columns(pool: PgPool) {
    let columns: Vec<(String, String)> = sqlx::query_as(
        "SELECT table_name::text, column_name::text
         FROM information_schema.columns
         WHERE table_schema = 'public'
           AND table_name IN (
               'network_cities', 'network_city_boundaries',
               'network_facilities', 'network_ixps',
               'network_operators', 'network_facility_operators',
               'network_ixp_members', 'network_ixp_facilities'
           )",
    )
    .fetch_all(&pool)
    .await
    .expect("read network table columns");

    assert!(!columns.is_empty());
    for (table, column) in columns {
        for forbidden in [
            "raw", "email", "phone", "notes", "ipaddr4", "ipaddr6", "poc", "contact", "address",
        ] {
            assert!(
                !column.to_ascii_lowercase().contains(forbidden),
                "forbidden column {table}.{column}"
            );
        }
    }
}
