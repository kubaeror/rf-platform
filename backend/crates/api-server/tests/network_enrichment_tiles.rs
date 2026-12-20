//! Wave 7 network enrichment MVT tile tests (performance, coverage, ASN
//! presence, and outage events).
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_enrichment_tiles -- --ignored`
//!
//! All four layers are authenticated, current-only, zoom-gated, source-gated
//! on enabled + approved catalog entries, and expose only allowlisted public
//! properties. No live network is used.

mod common;

use axum::Router;
use axum::http::StatusCode;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use chrono::NaiveDate;
use sqlx::PgPool;

use common::mvt::{MvtLayer, MvtValue, mvt_layers};
use common::network::{get, get_error, logged_in};
use common::{CookieJar, body_bytes};

const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";
const ADMIN_PASSWORD: &str = "network enrichment tiles password";

const PERFORMANCE_LAYER: &str = "network_performance";
const COVERAGE_LAYER: &str = "network_coverage";
const ASN_PRESENCE_LAYER: &str = "network_asn_presence";
const OUTAGE_EVENTS_LAYER: &str = "network_outage_events";

const PERFORMANCE_PROPERTIES: [&str; 11] = [
    "city_id",
    "name",
    "country_code",
    "declared_ixp_speed_mbps",
    "declared_ixp_port_count",
    "measured_median_download_mbps",
    "measured_median_upload_mbps",
    "measured_median_latency_ms",
    "measured_sample_count",
    "measured_period_end",
    "source_keys",
];
const COVERAGE_PROPERTIES: [&str; 8] = [
    "unit_id",
    "unit_code",
    "country_code",
    "period_date",
    "gigabit_pct",
    "ftth_pct",
    "5g_pct",
    "fwa_pct",
];
const ASN_PRESENCE_PROPERTIES: [&str; 9] = [
    "asn",
    "name",
    "country_code",
    "city_id",
    "city_name",
    "ixp_count",
    "prefix_count",
    "prefix_count_kind",
    "location_precision",
];
const OUTAGE_PROPERTIES: [&str; 8] = [
    "event_id",
    "title",
    "scope",
    "country_code",
    "asn",
    "severity",
    "detected_at",
    "source_key",
];

const WARSAW: (f64, f64) = (21.01, 52.23);
const KRAKOW: (f64, f64) = (19.94, 50.06);
const GDANSK: (f64, f64) = (18.65, 54.35);
const POZNAN: (f64, f64) = (16.93, 52.41);
const BERLIN: (f64, f64) = (13.4, 52.5);
const PARIS: (f64, f64) = (2.35, 48.86);
const MADRID: (f64, f64) = (-3.7, 40.4);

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
    assert_eq!(
        response
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("private, max-age=60"),
        "{layer} z{z} uses the current-layer cache header"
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
        MvtValue::String(value) => value.parse().ok(),
        _ => None,
    }
}

fn as_i64(value: &MvtValue) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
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

fn feature_by_id<'a>(layer: &'a MvtLayer, key: &str, expected: i64) -> Option<FeatureProps<'a>> {
    layer.features.iter().find_map(|tags| {
        let props = properties(layer, tags);
        (value(&props, key).and_then(as_i64) == Some(expected)).then_some((tags.as_slice(), props))
    })
}

fn feature_count_by_id(layer: &MvtLayer, key: &str, expected: i64) -> usize {
    layer
        .features
        .iter()
        .filter(|tags| {
            let props = properties(layer, tags);
            value(&props, key).and_then(as_i64) == Some(expected)
        })
        .count()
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
        "ip",
        "peer_ip",
        "next_hop",
        "as_path",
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

async fn set_source_gate(pool: &PgPool, key: &str, enabled: bool, license_status: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = $2, license_status = $3
         WHERE key = $1",
    )
    .bind(key)
    .bind(enabled)
    .bind(license_status)
    .execute(pool)
    .await
    .expect("set source gate");
}

#[allow(clippy::too_many_arguments)]
async fn insert_city(
    pool: &PgPool,
    country: &str,
    city_key: &str,
    name: &str,
    (lon, lat): (f64, f64),
    source_key: &str,
    external_id: &str,
    active: bool,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_cities (
             country_code, city_key, name, normalized_name, location,
             population, population_year, source_key, external_id, active
         ) VALUES (
             $1, $2, $3, lower($3),
             ST_SetSRID(ST_MakePoint($4, $5), 4326)::geography,
             100000, 2021, $6, $7, $8
         ) RETURNING id",
    )
    .bind(country)
    .bind(city_key)
    .bind(name)
    .bind(lon)
    .bind(lat)
    .bind(source_key)
    .bind(external_id)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert city")
}

#[allow(clippy::too_many_arguments)]
async fn insert_ixp(
    pool: &PgPool,
    source_key: &str,
    external_id: &str,
    name: &str,
    city_id: Option<i64>,
    location: Option<(f64, f64)>,
    location_precision: &str,
    active: bool,
) -> i64 {
    let (lon, lat) = match location {
        Some((lon, lat)) => (Some(lon), Some(lat)),
        None => (None, None),
    };
    sqlx::query_scalar(
        "INSERT INTO network_ixps (
             source_key, external_id, name, city_id, country_code, location,
             location_precision, status, active
         ) VALUES (
             $1, $2, $3, $4, 'PL',
             ST_SetSRID(ST_MakePoint($5, $6), 4326)::geography,
             $7, 'ACTIVE', $8
         ) RETURNING id",
    )
    .bind(source_key)
    .bind(external_id)
    .bind(name)
    .bind(city_id)
    .bind(lon)
    .bind(lat)
    .bind(location_precision)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert ixp")
}

#[allow(clippy::too_many_arguments)]
async fn insert_operator(
    pool: &PgPool,
    source_key: &str,
    external_id: &str,
    name: &str,
    asn: Option<i64>,
    info_prefixes4: Option<i32>,
    info_prefixes6: Option<i32>,
    active: bool,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_operators (
             source_key, external_id, name, normalized_name, asn, operator_type,
             info_prefixes4, info_prefixes6, active
         ) VALUES ($1, $2, $3, lower($3), $4, 'NETWORK', $5, $6, $7)
         RETURNING id",
    )
    .bind(source_key)
    .bind(external_id)
    .bind(name)
    .bind(asn)
    .bind(info_prefixes4)
    .bind(info_prefixes6)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert operator")
}

#[allow(clippy::too_many_arguments)]
async fn insert_member(
    pool: &PgPool,
    ixp_id: i64,
    operator_id: i64,
    source_key: &str,
    port_count: i32,
    declared_speed_mbps: i64,
    active: bool,
) {
    sqlx::query(
        "INSERT INTO network_ixp_members (
             ixp_id, operator_id, source_key, port_count, operational_port_count,
             declared_speed_mbps, operational_speed_mbps, active
         ) VALUES ($1, $2, $3, $4, $4, $5, $5, $6)",
    )
    .bind(ixp_id)
    .bind(operator_id)
    .bind(source_key)
    .bind(port_count)
    .bind(declared_speed_mbps)
    .bind(active)
    .execute(pool)
    .await
    .expect("insert ixp member");
}

#[allow(clippy::too_many_arguments)]
async fn insert_performance_sample(
    pool: &PgPool,
    source_key: &str,
    country: &str,
    city_id: Option<i64>,
    city_name: &str,
    operator_key: &str,
    network_kind: &str,
    period_start: &str,
    period_end: &str,
    sample_count: i64,
    download: Option<f64>,
    upload: Option<f64>,
    latency: Option<f64>,
    active: bool,
) {
    sqlx::query(
        "INSERT INTO network_performance_samples (
             source_key, country_code, city_id, city_name, operator_key,
             network_kind, period_start, period_end, sample_count,
             median_download_mbps, median_upload_mbps, median_latency_ms, active
         ) VALUES (
             $1, $2, $3, $4, $5, $6, $7::date, $8::date, $9, $10, $11, $12, $13
         )",
    )
    .bind(source_key)
    .bind(country)
    .bind(city_id)
    .bind(city_name)
    .bind(operator_key)
    .bind(network_kind)
    .bind(period_start)
    .bind(period_end)
    .bind(sample_count)
    .bind(download)
    .bind(upload)
    .bind(latency)
    .bind(active)
    .execute(pool)
    .await
    .expect("insert performance sample");
}

#[allow(clippy::too_many_arguments)]
async fn insert_coverage_unit(
    pool: &PgPool,
    source_key: &str,
    country: &str,
    unit_code: &str,
    unit_name: &str,
    level: &str,
    geom_wkt: Option<&str>,
    active: bool,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_coverage_units (
             source_key, country_code, unit_code, unit_name, level, geom, active
         ) VALUES (
             $1, $2, $3, $4, $5,
             CASE WHEN $6::text IS NULL THEN NULL
                  ELSE ST_GeomFromText($6::text, 4326) END,
             $7
         ) RETURNING id",
    )
    .bind(source_key)
    .bind(country)
    .bind(unit_code)
    .bind(unit_name)
    .bind(level)
    .bind(geom_wkt)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert coverage unit")
}

#[allow(clippy::too_many_arguments)]
async fn insert_coverage_stat(
    pool: &PgPool,
    unit_id: i64,
    source_key: &str,
    technology: &str,
    metric: &str,
    value: f64,
    unit: &str,
    period_date: &str,
    geography_type: &str,
    active: bool,
) {
    sqlx::query(
        "INSERT INTO network_coverage_stats (
             unit_id, source_key, technology, metric, value, unit,
             period_date, geography_type, active
         ) VALUES ($1, $2, $3, $4, $5, $6, $7::date, $8, $9)",
    )
    .bind(unit_id)
    .bind(source_key)
    .bind(technology)
    .bind(metric)
    .bind(value)
    .bind(unit)
    .bind(period_date)
    .bind(geography_type)
    .bind(active)
    .execute(pool)
    .await
    .expect("insert coverage stat");
}

async fn insert_asn(
    pool: &PgPool,
    source_key: &str,
    asn: i64,
    name: &str,
    country: Option<&str>,
    operator_id: Option<i64>,
    active: bool,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_asns (
             source_key, asn, name, normalized_name, country_code, operator_id, active
         ) VALUES ($1, $2, $3, lower($3), $4, $5, $6)
         RETURNING id",
    )
    .bind(source_key)
    .bind(asn)
    .bind(name)
    .bind(country)
    .bind(operator_id)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert asn")
}

#[allow(clippy::too_many_arguments)]
async fn insert_prefix(
    pool: &PgPool,
    source_key: &str,
    prefix: &str,
    af: i16,
    origin_asn: Option<i64>,
    origin_asn_id: Option<i64>,
    observed_at: NaiveDate,
    active: bool,
) {
    sqlx::query(
        "INSERT INTO network_prefixes (
             source_key, prefix, af, origin_asn, origin_asn_id, observed_at, active
         ) VALUES ($1, $2::cidr, $3, $4, $5, $6, $7)",
    )
    .bind(source_key)
    .bind(prefix)
    .bind(af)
    .bind(origin_asn)
    .bind(origin_asn_id)
    .bind(observed_at)
    .bind(active)
    .execute(pool)
    .await
    .expect("insert prefix");
}

#[allow(clippy::too_many_arguments)]
async fn insert_outage(
    pool: &PgPool,
    source_key: &str,
    external_id: &str,
    title: &str,
    scope: &str,
    country_code: Option<&str>,
    asn: Option<i64>,
    city_id: Option<i64>,
    ixp_id: Option<i64>,
    severity: Option<&str>,
    detected_at: &str,
    active: bool,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, country_code, asn,
             city_id, ixp_id, severity, detected_at, active
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10::timestamptz, $11)
         RETURNING id",
    )
    .bind(source_key)
    .bind(external_id)
    .bind(title)
    .bind(scope)
    .bind(country_code)
    .bind(asn)
    .bind(city_id)
    .bind(ixp_id)
    .bind(severity)
    .bind(detected_at)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert outage event")
}

fn polygon_wkt(center: (f64, f64), half: f64) -> String {
    let (lon, lat) = center;
    format!(
        "MULTIPOLYGON((({} {}, {} {}, {} {}, {} {}, {} {})))",
        lon - half,
        lat - half,
        lon + half,
        lat - half,
        lon + half,
        lat + half,
        lon - half,
        lat + half,
        lon - half,
        lat - half
    )
}

#[test]
fn tile_layer_contract_exposes_enrichment_names_and_min_zooms() {
    use api_server::db::tiles::{
        NETWORK_ASN_PRESENCE_MIN_ZOOM, NETWORK_COVERAGE_MIN_ZOOM, NETWORK_OUTAGE_EVENTS_MIN_ZOOM,
        NETWORK_PERFORMANCE_MIN_ZOOM, TileLayer,
    };

    let cases = [
        (
            TileLayer::NetworkPerformance,
            "network_performance",
            NETWORK_PERFORMANCE_MIN_ZOOM,
        ),
        (
            TileLayer::NetworkCoverage,
            "network_coverage",
            NETWORK_COVERAGE_MIN_ZOOM,
        ),
        (
            TileLayer::NetworkAsnPresence,
            "network_asn_presence",
            NETWORK_ASN_PRESENCE_MIN_ZOOM,
        ),
        (
            TileLayer::NetworkOutageEvents,
            "network_outage_events",
            NETWORK_OUTAGE_EVENTS_MIN_ZOOM,
        ),
    ];
    for (layer, name, _) in cases {
        assert_eq!(layer.as_str(), name);
        assert_eq!(TileLayer::from_str(name), Some(layer));
        assert!(layer.is_current_only(), "{name} is current-only");
        assert!(!layer.is_live(), "{name} is not a live feed");
    }
    assert_eq!(NETWORK_PERFORMANCE_MIN_ZOOM, 4);
    assert_eq!(NETWORK_COVERAGE_MIN_ZOOM, 5);
    assert_eq!(NETWORK_ASN_PRESENCE_MIN_ZOOM, 4);
    assert_eq!(NETWORK_OUTAGE_EVENTS_MIN_ZOOM, 3);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_enrichment_tiles_require_authentication(pool: PgPool) {
    let state = common::state(pool);
    let app = api_server::app(state);
    let anonymous = CookieJar::default();
    let ip = "198.51.100.230";

    for (layer, z) in [
        (PERFORMANCE_LAYER, 4_u32),
        (COVERAGE_LAYER, 5_u32),
        (ASN_PRESENCE_LAYER, 4_u32),
        (OUTAGE_EVENTS_LAYER, 3_u32),
    ] {
        let (x, y) = tile_for(WARSAW.0, WARSAW.1, z);
        let response = get(&app, &tile_uri(layer, z, x, y), &anonymous, ip).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{layer}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_enrichment_tiles_validate_query_parameters(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        "198.51.100.231",
        "network-enrichment-validation-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let ip = "198.51.100.231";
    let (x, y) = tile_for(WARSAW.0, WARSAW.1, 5);

    for layer_name in [
        PERFORMANCE_LAYER,
        COVERAGE_LAYER,
        ASN_PRESENCE_LAYER,
        OUTAGE_EVENTS_LAYER,
    ] {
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

    // coverageMetric is validated case-sensitively and accepts only the four
    // technology keys; the default (absent) is valid.
    let coverage_base = tile_uri(COVERAGE_LAYER, 5, x, y);
    let (status, error) = get_error(
        &app,
        &format!("{coverage_base}?coverageMetric=GIGABIT"),
        &jar,
        ip,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        error["error"]["message"],
        "coverageMetric must be one of gigabit, ftth, 5g, fwa"
    );
    for metric in ["gigabit", "ftth", "5g", "fwa"] {
        let response = get(
            &app,
            &format!("{coverage_base}?coverageMetric={metric}"),
            &jar,
            ip,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{metric}");
    }
    let default_response = get(&app, &coverage_base, &jar, ip).await;
    assert_eq!(default_response.status(), StatusCode::OK, "default metric");

    // Blank coverageMetric is treated as absent, and the snake_case alias is
    // accepted for compatibility.
    let blank_response = get(&app, &format!("{coverage_base}?coverageMetric="), &jar, ip).await;
    assert_eq!(blank_response.status(), StatusCode::OK, "blank metric");
    let alias_response = get(
        &app,
        &format!("{coverage_base}?coverage_metric=ftth"),
        &jar,
        ip,
    )
    .await;
    assert_eq!(alias_response.status(), StatusCode::OK, "snake_case alias");
    let alias_error = get_error(
        &app,
        &format!("{coverage_base}?coverage_metric=bogus"),
        &jar,
        ip,
    )
    .await;
    assert_eq!(alias_error.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        alias_error.1["error"]["message"],
        "coverageMetric must be one of gigabit, ftth, 5g, fwa"
    );

    let malformed = get_error(
        &app,
        &tile_uri("network_performance_unknown", 5, x, y),
        &jar,
        ip,
    )
    .await;
    assert_eq!(malformed.0, StatusCode::BAD_REQUEST);
    assert_eq!(malformed.1["error"]["message"], "unknown tile layer");

    // Existing Wave 6/7 layers remain available.
    for (layer_name, z) in [
        ("network_cities", 4_u32),
        ("network_routes", 2_u32),
        ("network_landing_points", 4_u32),
    ] {
        let (x, y) = tile_for(WARSAW.0, WARSAW.1, z);
        let response = get(&app, &tile_uri(layer_name, z, x, y), &jar, ip).await;
        assert_eq!(response.status(), StatusCode::OK, "{layer_name}");
    }
}

async fn seed_performance(pool: &PgPool) -> (i64, i64, i64, i64) {
    let warsaw = insert_city(
        pool,
        "PL",
        "test-warsaw",
        "Warszawa",
        WARSAW,
        "GEONAMES",
        "test:perf:warsaw",
        true,
    )
    .await;
    let krakow = insert_city(
        pool,
        "PL",
        "test-krakow",
        "Krakow",
        KRAKOW,
        "GEONAMES",
        "test:perf:krakow",
        true,
    )
    .await;
    let gdansk = insert_city(
        pool,
        "PL",
        "test-gdansk",
        "Gdansk",
        GDANSK,
        "GEONAMES",
        "test:perf:gdansk",
        true,
    )
    .await;
    let poznan = insert_city(
        pool,
        "PL",
        "test-poznan",
        "Poznan",
        POZNAN,
        "GEONAMES",
        "test:perf:poznan",
        true,
    )
    .await;
    let pending_city = insert_city(
        pool,
        "PL",
        "test-pending-city",
        "Pendingowo",
        (21.02, 52.24),
        "OPEN_FIBRE_DATA",
        "test:perf:pending-city",
        true,
    )
    .await;

    // Declared capacity at Warsaw: 100000 + 40000 Mbps and 3 + 2 ports from
    // active gated PeeringDB members; inactive and pending rows are excluded.
    let warsaw_ixp = insert_ixp(
        pool,
        "PEERINGDB",
        "test:perf:ixp:warsaw",
        "Test Warsaw IXP",
        Some(warsaw),
        None,
        "CITY",
        true,
    )
    .await;
    let op1 = insert_operator(
        pool,
        "PEERINGDB",
        "test:perf:op1",
        "Test Operator One",
        Some(64501),
        None,
        None,
        true,
    )
    .await;
    let op2 = insert_operator(
        pool,
        "PEERINGDB",
        "test:perf:op2",
        "Test Operator Two",
        Some(64502),
        None,
        None,
        true,
    )
    .await;
    let op3 = insert_operator(
        pool,
        "PEERINGDB",
        "test:perf:op3",
        "Test Operator Three",
        Some(64503),
        None,
        None,
        true,
    )
    .await;
    insert_member(pool, warsaw_ixp, op1, "PEERINGDB", 3, 100_000, true).await;
    insert_member(pool, warsaw_ixp, op2, "PEERINGDB", 2, 40_000, true).await;
    insert_member(pool, warsaw_ixp, op3, "PEERINGDB", 9, 999_999, false).await;
    insert_member(pool, warsaw_ixp, op3, "OPEN_FIBRE_DATA", 8, 888_888, true).await;

    // Declared-only city (Gdansk): IXP directory provenance is distinct from
    // the member capacity source and both are reported in source_keys.
    let gdansk_ixp = insert_ixp(
        pool,
        "PCH_IXP_DIRECTORY",
        "test:perf:ixp:gdansk",
        "Test Gdansk IXP",
        Some(gdansk),
        None,
        "CITY",
        true,
    )
    .await;
    insert_member(pool, gdansk_ixp, op1, "PEERINGDB", 2, 40_000, true).await;

    // Measured-only city (Krakow): single MLAB_NDT sample.
    insert_performance_sample(
        pool,
        "MLAB_NDT",
        "PL",
        Some(krakow),
        "Krakow",
        "mlab-krakow",
        "ALL",
        "2026-02-01",
        "2026-02-28",
        150,
        Some(80.5),
        Some(30.25),
        Some(12.5),
        true,
    )
    .await;

    // Warsaw measured: latest period has both MLAB_NDT and OOKLA_OPEN rows;
    // older, inactive and pending-source rows must be ignored.
    insert_performance_sample(
        pool,
        "MLAB_NDT",
        "PL",
        Some(warsaw),
        "Warszawa",
        "mlab-warsaw",
        "ALL",
        "2026-02-01",
        "2026-02-28",
        200,
        Some(100.0),
        Some(50.0),
        Some(10.0),
        true,
    )
    .await;
    insert_performance_sample(
        pool,
        "OOKLA_OPEN",
        "PL",
        Some(warsaw),
        "Warszawa",
        "ookla-warsaw",
        "FIXED",
        "2026-02-01",
        "2026-02-28",
        300,
        Some(200.0),
        Some(100.0),
        Some(20.0),
        true,
    )
    .await;
    insert_performance_sample(
        pool,
        "MLAB_NDT",
        "PL",
        Some(warsaw),
        "Warszawa",
        "mlab-warsaw-old",
        "ALL",
        "2026-01-01",
        "2026-01-31",
        1000,
        Some(9999.0),
        Some(9999.0),
        Some(9999.0),
        true,
    )
    .await;
    insert_performance_sample(
        pool,
        "OOKLA_OPEN",
        "PL",
        Some(warsaw),
        "Warszawa",
        "ookla-warsaw-inactive",
        "FIXED",
        "2026-03-01",
        "2026-03-31",
        100,
        Some(1.0),
        Some(1.0),
        Some(1.0),
        false,
    )
    .await;
    insert_performance_sample(
        pool,
        "OPEN_FIBRE_DATA",
        "PL",
        Some(warsaw),
        "Warszawa",
        "pending-perf",
        "FIXED",
        "2026-03-01",
        "2026-03-31",
        100,
        Some(2.0),
        Some(2.0),
        Some(2.0),
        true,
    )
    .await;
    insert_performance_sample(
        pool,
        "MLAB_NDT",
        "PL",
        Some(pending_city),
        "Pendingowo",
        "pending-city-perf",
        "ALL",
        "2026-02-01",
        "2026-02-28",
        100,
        Some(3.0),
        Some(3.0),
        Some(3.0),
        true,
    )
    .await;

    (warsaw, krakow, gdansk, poznan)
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_performance_tiles_render_declared_measured_and_gates(pool: PgPool) {
    let (state, app, jar) = logged_in(
        &pool,
        "198.51.100.232",
        "network-enrichment-performance-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let ip = "198.51.100.232";
    let (warsaw, krakow, gdansk, poznan) = seed_performance(&pool).await;

    assert_empty_tile(&app, PERFORMANCE_LAYER, WARSAW.0, WARSAW.1, 3, &jar, ip).await;
    let z4_layers = tile_layers(&app, PERFORMANCE_LAYER, WARSAW.0, WARSAW.1, 4, &jar, ip).await;
    assert!(
        feature_by_id(layer(&z4_layers, PERFORMANCE_LAYER), "city_id", warsaw).is_some(),
        "network_performance must render at z=4"
    );

    let layers = tile_layers(&app, PERFORMANCE_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    let performance = layer(&layers, PERFORMANCE_LAYER);
    assert_layer_keys_safe(performance);
    assert_geometry_within_tile_buffer(performance);
    assert_eq!(
        performance.features.len(),
        1,
        "Warsaw tile contains only the Warsaw performance point"
    );

    let (warsaw_tags, warsaw_props) =
        feature_by_id(performance, "city_id", warsaw).expect("Warsaw performance feature");
    assert_eq!(
        value(&warsaw_props, "name").and_then(MvtValue::as_str),
        Some("Warszawa")
    );
    assert_eq!(
        value(&warsaw_props, "country_code").and_then(MvtValue::as_str),
        Some("PL")
    );
    assert_eq!(
        value(&warsaw_props, "declared_ixp_speed_mbps").and_then(as_i64),
        Some(140_000)
    );
    assert_eq!(
        value(&warsaw_props, "declared_ixp_port_count").and_then(as_i64),
        Some(5)
    );
    assert!(
        value(&warsaw_props, "measured_median_download_mbps")
            .and_then(as_number)
            .is_some_and(|value| (value - 160.0).abs() < 1e-6)
    );
    assert!(
        value(&warsaw_props, "measured_median_upload_mbps")
            .and_then(as_number)
            .is_some_and(|value| (value - 80.0).abs() < 1e-6)
    );
    assert!(
        value(&warsaw_props, "measured_median_latency_ms")
            .and_then(as_number)
            .is_some_and(|value| (value - 16.0).abs() < 1e-6)
    );
    assert_eq!(
        value(&warsaw_props, "measured_sample_count").and_then(as_i64),
        Some(500)
    );
    assert_eq!(
        value(&warsaw_props, "measured_period_end").and_then(MvtValue::as_str),
        Some("2026-02-28")
    );
    assert_eq!(
        value(&warsaw_props, "source_keys").and_then(MvtValue::as_str),
        Some("MLAB_NDT,OOKLA_OPEN,PEERINGDB")
    );
    assert_property_keys(performance, warsaw_tags, &PERFORMANCE_PROPERTIES);

    // Measured-only city: declared fields are omitted (no fabricated zero).
    let krakow_layers = tile_layers(&app, PERFORMANCE_LAYER, KRAKOW.0, KRAKOW.1, 8, &jar, ip).await;
    let krakow_perf = layer(&krakow_layers, PERFORMANCE_LAYER);
    let (krakow_tags, krakow_props) =
        feature_by_id(krakow_perf, "city_id", krakow).expect("Krakow feature");
    assert!(value(&krakow_props, "declared_ixp_speed_mbps").is_none());
    assert!(value(&krakow_props, "declared_ixp_port_count").is_none());
    assert!(
        value(&krakow_props, "measured_median_download_mbps")
            .and_then(as_number)
            .is_some_and(|value| (value - 80.5).abs() < 1e-6)
    );
    assert!(
        value(&krakow_props, "measured_median_upload_mbps")
            .and_then(as_number)
            .is_some_and(|value| (value - 30.25).abs() < 1e-6)
    );
    assert!(
        value(&krakow_props, "measured_median_latency_ms")
            .and_then(as_number)
            .is_some_and(|value| (value - 12.5).abs() < 1e-6)
    );
    assert_eq!(
        value(&krakow_props, "measured_sample_count").and_then(as_i64),
        Some(150)
    );
    assert_eq!(
        value(&krakow_props, "measured_period_end").and_then(MvtValue::as_str),
        Some("2026-02-28")
    );
    assert_eq!(
        value(&krakow_props, "source_keys").and_then(MvtValue::as_str),
        Some("MLAB_NDT")
    );
    let krakow_expected: Vec<&str> = PERFORMANCE_PROPERTIES
        .into_iter()
        .filter(|key| !key.starts_with("declared_"))
        .collect();
    assert_property_keys(krakow_perf, krakow_tags, &krakow_expected);

    // Declared-only city: measured fields are omitted.
    let gdansk_layers = tile_layers(&app, PERFORMANCE_LAYER, GDANSK.0, GDANSK.1, 8, &jar, ip).await;
    let gdansk_perf = layer(&gdansk_layers, PERFORMANCE_LAYER);
    let (gdansk_tags, gdansk_props) =
        feature_by_id(gdansk_perf, "city_id", gdansk).expect("Gdansk feature");
    assert_eq!(
        value(&gdansk_props, "declared_ixp_speed_mbps").and_then(as_i64),
        Some(40_000)
    );
    assert_eq!(
        value(&gdansk_props, "declared_ixp_port_count").and_then(as_i64),
        Some(2)
    );
    assert!(value(&gdansk_props, "measured_median_download_mbps").is_none());
    assert!(value(&gdansk_props, "measured_sample_count").is_none());
    assert_eq!(
        value(&gdansk_props, "source_keys").and_then(MvtValue::as_str),
        Some("PCH_IXP_DIRECTORY,PEERINGDB")
    );
    let gdansk_expected: Vec<&str> = PERFORMANCE_PROPERTIES
        .into_iter()
        .filter(|key| !key.starts_with("measured_"))
        .collect();
    assert_property_keys(gdansk_perf, gdansk_tags, &gdansk_expected);

    // A city with no performance data and the pending-source city are hidden.
    assert_empty_tile(&app, PERFORMANCE_LAYER, POZNAN.0, POZNAN.1, 8, &jar, ip).await;
    let warsaw_layers_again =
        tile_layers(&app, PERFORMANCE_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    let warsaw_perf = layer(&warsaw_layers_again, PERFORMANCE_LAYER);
    assert_eq!(
        warsaw_perf.features.len(),
        1,
        "pending-source city must not appear in Warsaw tile"
    );

    // Disabling PEERINGDB removes declared capacity and declared-only cities
    // while measured-only/city data remain.
    set_source_gate(&state.db, "PEERINGDB", false, "approved").await;
    let no_peering_layers =
        tile_layers(&app, PERFORMANCE_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    let no_peering = layer(&no_peering_layers, PERFORMANCE_LAYER);
    let (_, no_peering_props) =
        feature_by_id(no_peering, "city_id", warsaw).expect("Warsaw measured remains");
    assert!(value(&no_peering_props, "declared_ixp_speed_mbps").is_none());
    assert_eq!(
        value(&no_peering_props, "source_keys").and_then(MvtValue::as_str),
        Some("MLAB_NDT,OOKLA_OPEN")
    );
    assert_empty_tile(&app, PERFORMANCE_LAYER, GDANSK.0, GDANSK.1, 8, &jar, ip).await;
    set_source_gate(&state.db, "PEERINGDB", true, "approved").await;

    // Pending MLAB_NDT removes its measured contribution and measured-only city.
    set_source_gate(&state.db, "MLAB_NDT", true, "pending").await;
    let no_mlab_layers =
        tile_layers(&app, PERFORMANCE_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    let no_mlab = layer(&no_mlab_layers, PERFORMANCE_LAYER);
    let (_, no_mlab_props) =
        feature_by_id(no_mlab, "city_id", warsaw).expect("Warsaw OOKLA remains");
    assert!(
        value(&no_mlab_props, "measured_median_download_mbps")
            .and_then(as_number)
            .is_some_and(|value| (value - 200.0).abs() < 1e-6)
    );
    assert_eq!(
        value(&no_mlab_props, "measured_sample_count").and_then(as_i64),
        Some(300)
    );
    assert_eq!(
        value(&no_mlab_props, "source_keys").and_then(MvtValue::as_str),
        Some("OOKLA_OPEN,PEERINGDB")
    );
    assert_empty_tile(&app, PERFORMANCE_LAYER, KRAKOW.0, KRAKOW.1, 8, &jar, ip).await;
    set_source_gate(&state.db, "MLAB_NDT", true, "approved").await;

    // IXP directory source gating hides declared capacity even when member
    // rows remain approved.
    set_source_gate(&state.db, "PCH_IXP_DIRECTORY", true, "pending").await;
    assert_empty_tile(&app, PERFORMANCE_LAYER, GDANSK.0, GDANSK.1, 8, &jar, ip).await;
    set_source_gate(&state.db, "PCH_IXP_DIRECTORY", true, "approved").await;

    // Disabling a city source removes every city in the tile.
    set_source_gate(&state.db, "GEONAMES", false, "approved").await;
    assert_empty_tile(&app, PERFORMANCE_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    set_source_gate(&state.db, "GEONAMES", true, "approved").await;

    // Sanity: the no-data city id was seeded but omitted everywhere.
    assert!(poznan > 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_performance_tiles_enforce_limit_cap(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        "198.51.100.233",
        "network-enrichment-performance-cap-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let ip = "198.51.100.233";

    sqlx::query(
        "INSERT INTO network_cities (
             country_code, city_key, name, normalized_name, location, source_key,
             external_id, active
         )
         SELECT 'PL', 'cap-perf-city-' || g, 'Cap Perf City ' || g,
                'cap perf city ' || g,
                ST_SetSRID(ST_MakePoint(21.01, 52.23), 4326)::geography,
                'GEONAMES', 'cap-perf-city-' || g, true
         FROM generate_series(1, 2005) AS g",
    )
    .execute(&pool)
    .await
    .expect("insert cap performance cities");
    sqlx::query(
        "INSERT INTO network_performance_samples (
             source_key, country_code, city_id, city_name, operator_key,
             network_kind, period_start, period_end, sample_count,
             median_download_mbps, median_upload_mbps, median_latency_ms, active
         )
         SELECT 'MLAB_NDT', 'PL', c.id, c.name, 'cap-op', 'ALL',
                '2026-01-01'::date, '2026-01-31'::date, 100, 50, 20, 10, true
         FROM network_cities c
         WHERE c.external_id LIKE 'cap-perf-city-%'",
    )
    .execute(&pool)
    .await
    .expect("insert cap performance samples");

    let layers = tile_layers(&app, PERFORMANCE_LAYER, WARSAW.0, WARSAW.1, 4, &jar, ip).await;
    assert_eq!(layer(&layers, PERFORMANCE_LAYER).features.len(), 2000);
}

async fn seed_coverage(pool: &PgPool) -> (i64, i64, i64, i64, i64) {
    let paris_unit = insert_coverage_unit(
        pool,
        "ARCEP_COVERAGE",
        "FR",
        "FR-TEST-1",
        "Test Paris Unit",
        "LAU",
        Some(&polygon_wkt(PARIS, 0.15)),
        true,
    )
    .await;
    // Older period.
    for (tech, value) in [
        ("GIGABIT", 10.0),
        ("FTTH", 20.0),
        ("5G", 30.0),
        ("FWA", 40.0),
    ] {
        insert_coverage_stat(
            pool,
            paris_unit,
            "ARCEP_COVERAGE",
            tech,
            "COVERAGE_PCT",
            value,
            "percent",
            "2025-12-31",
            "PREMISES",
            true,
        )
        .await;
    }
    // Latest active gated period.
    for (tech, value) in [
        ("GIGABIT", 75.5),
        ("FTTH", 60.25),
        ("5G", 90.0),
        ("FWA", 45.125),
    ] {
        insert_coverage_stat(
            pool,
            paris_unit,
            "ARCEP_COVERAGE",
            tech,
            "COVERAGE_PCT",
            value,
            "percent",
            "2026-03-31",
            "PREMISES",
            true,
        )
        .await;
    }
    // Non-target metrics/technologies must not leak into the pivot.
    insert_coverage_stat(
        pool,
        paris_unit,
        "ARCEP_COVERAGE",
        "FIXED",
        "COVERAGE_PCT",
        99.0,
        "percent",
        "2026-03-31",
        "PREMISES",
        true,
    )
    .await;
    insert_coverage_stat(
        pool,
        paris_unit,
        "ARCEP_COVERAGE",
        "GIGABIT",
        "TAKEUP_PCT",
        55.0,
        "percent",
        "2026-03-31",
        "PREMISES",
        true,
    )
    .await;
    // Inactive and pending-source newer periods must be ignored.
    insert_coverage_stat(
        pool,
        paris_unit,
        "ARCEP_COVERAGE",
        "GIGABIT",
        "COVERAGE_PCT",
        1.0,
        "percent",
        "2026-06-30",
        "PREMISES",
        false,
    )
    .await;
    insert_coverage_stat(
        pool,
        paris_unit,
        "OPEN_FIBRE_DATA",
        "GIGABIT",
        "COVERAGE_PCT",
        2.0,
        "percent",
        "2026-06-30",
        "PREMISES",
        true,
    )
    .await;

    // Unit without geometry is never rendered, even with stats.
    let null_geom_unit = insert_coverage_unit(
        pool,
        "ARCEP_COVERAGE",
        "FR",
        "FR-TEST-NULL-GEOM",
        "Test Null Geometry Unit",
        "LAU",
        None,
        true,
    )
    .await;
    insert_coverage_stat(
        pool,
        null_geom_unit,
        "ARCEP_COVERAGE",
        "GIGABIT",
        "COVERAGE_PCT",
        80.0,
        "percent",
        "2026-03-31",
        "PREMISES",
        true,
    )
    .await;

    // Unit whose only stats come from a pending source is hidden.
    let pending_stat_unit = insert_coverage_unit(
        pool,
        "ARCEP_COVERAGE",
        "FR",
        "FR-TEST-PENDING-STAT",
        "Test Pending Stat Unit",
        "LAU",
        Some(&polygon_wkt(PARIS, 0.12)),
        true,
    )
    .await;
    insert_coverage_stat(
        pool,
        pending_stat_unit,
        "OPEN_FIBRE_DATA",
        "GIGABIT",
        "COVERAGE_PCT",
        33.0,
        "percent",
        "2026-03-31",
        "PREMISES",
        true,
    )
    .await;

    // Unit from a pending source is hidden even with approved stats.
    let pending_unit = insert_coverage_unit(
        pool,
        "OPEN_FIBRE_DATA",
        "FR",
        "FR-TEST-PENDING-UNIT",
        "Test Pending Unit",
        "LAU",
        Some(&polygon_wkt(PARIS, 0.11)),
        true,
    )
    .await;
    insert_coverage_stat(
        pool,
        pending_unit,
        "ARCEP_COVERAGE",
        "GIGABIT",
        "COVERAGE_PCT",
        44.0,
        "percent",
        "2026-03-31",
        "PREMISES",
        true,
    )
    .await;

    // Second visible Paris unit whose stat source can be disabled separately.
    let stat_source_unit = insert_coverage_unit(
        pool,
        "ARCEP_COVERAGE",
        "FR",
        "FR-TEST-STAT-SOURCE",
        "Test Stat Source Unit",
        "LAU",
        Some(&polygon_wkt(PARIS, 0.13)),
        true,
    )
    .await;
    insert_coverage_stat(
        pool,
        stat_source_unit,
        "RTR_BROADBAND_ATLAS",
        "FTTH",
        "COVERAGE_PCT",
        70.0,
        "percent",
        "2026-03-31",
        "PREMISES",
        true,
    )
    .await;

    // Unit outside the Paris tile.
    let madrid_unit = insert_coverage_unit(
        pool,
        "ARCEP_COVERAGE",
        "ES",
        "ES-TEST-1",
        "Test Madrid Unit",
        "LAU",
        Some(&polygon_wkt(MADRID, 0.15)),
        true,
    )
    .await;
    insert_coverage_stat(
        pool,
        madrid_unit,
        "ARCEP_COVERAGE",
        "GIGABIT",
        "COVERAGE_PCT",
        50.0,
        "percent",
        "2026-03-31",
        "PREMISES",
        true,
    )
    .await;

    (
        paris_unit,
        null_geom_unit,
        pending_stat_unit,
        pending_unit,
        madrid_unit,
    )
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_coverage_tiles_render_latest_pivot_and_gates(pool: PgPool) {
    let (state, app, jar) = logged_in(
        &pool,
        "198.51.100.234",
        "network-enrichment-coverage-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let ip = "198.51.100.234";
    let (paris_unit, null_geom_unit, pending_stat_unit, pending_unit, madrid_unit) =
        seed_coverage(&pool).await;

    assert_empty_tile(&app, COVERAGE_LAYER, PARIS.0, PARIS.1, 4, &jar, ip).await;
    let z5_layers = tile_layers(&app, COVERAGE_LAYER, PARIS.0, PARIS.1, 5, &jar, ip).await;
    let z5 = layer(&z5_layers, COVERAGE_LAYER);
    assert_layer_keys_safe(z5);
    assert_geometry_within_tile_buffer(z5);
    assert!(
        feature_by_id(z5, "unit_id", paris_unit).is_some(),
        "network_coverage must render at z=5"
    );

    let layers = tile_layers(&app, COVERAGE_LAYER, PARIS.0, PARIS.1, 8, &jar, ip).await;
    let coverage = layer(&layers, COVERAGE_LAYER);
    assert_geometry_within_tile_buffer(coverage);

    let (paris_tags, paris_props) =
        feature_by_id(coverage, "unit_id", paris_unit).expect("Paris coverage unit");
    assert_eq!(
        value(&paris_props, "unit_code").and_then(MvtValue::as_str),
        Some("FR-TEST-1")
    );
    assert_eq!(
        value(&paris_props, "country_code").and_then(MvtValue::as_str),
        Some("FR")
    );
    assert_eq!(
        value(&paris_props, "period_date").and_then(MvtValue::as_str),
        Some("2026-03-31")
    );
    for (key, expected) in [
        ("gigabit_pct", 75.5),
        ("ftth_pct", 60.25),
        ("5g_pct", 90.0),
        ("fwa_pct", 45.125),
    ] {
        assert!(
            value(&paris_props, key)
                .and_then(as_number)
                .is_some_and(|value| (value - expected).abs() < 1e-6),
            "{key} expected {expected}"
        );
    }
    assert_property_keys(coverage, paris_tags, &COVERAGE_PROPERTIES);

    for hidden in [null_geom_unit, pending_stat_unit, pending_unit] {
        assert!(
            feature_by_id(coverage, "unit_id", hidden).is_none(),
            "coverage unit {hidden} must be hidden"
        );
    }
    // The second Paris unit (separate stat source) is visible initially.
    let stat_source_unit = coverage
        .features
        .iter()
        .find_map(|tags| {
            let props = properties(coverage, tags);
            (value(&props, "unit_code").and_then(MvtValue::as_str) == Some("FR-TEST-STAT-SOURCE"))
                .then(|| props.clone())
        })
        .expect("stat-source unit renders");
    assert!(
        value(&stat_source_unit, "ftth_pct")
            .and_then(as_number)
            .is_some_and(|value| (value - 70.0).abs() < 1e-6)
    );

    // Higher zooms with simplify thresholds still render.
    let z7 = tile_layers(&app, COVERAGE_LAYER, PARIS.0, PARIS.1, 7, &jar, ip).await;
    assert!(feature_by_id(layer(&z7, COVERAGE_LAYER), "unit_id", paris_unit).is_some());
    let z11 = tile_layers(&app, COVERAGE_LAYER, PARIS.0, PARIS.1, 11, &jar, ip).await;
    assert!(feature_by_id(layer(&z11, COVERAGE_LAYER), "unit_id", paris_unit).is_some());

    // Outside bbox: Madrid renders on its own tile, not in Paris.
    let madrid_layers = tile_layers(&app, COVERAGE_LAYER, MADRID.0, MADRID.1, 8, &jar, ip).await;
    let madrid_coverage = layer(&madrid_layers, COVERAGE_LAYER);
    assert!(feature_by_id(madrid_coverage, "unit_id", madrid_unit).is_some());
    assert!(feature_by_id(madrid_coverage, "unit_id", paris_unit).is_none());

    // Disabling the unit source hides all its units and stats.
    set_source_gate(&state.db, "ARCEP_COVERAGE", false, "approved").await;
    assert_empty_tile(&app, COVERAGE_LAYER, PARIS.0, PARIS.1, 5, &jar, ip).await;
    set_source_gate(&state.db, "ARCEP_COVERAGE", true, "approved").await;

    // Disabling a stat source hides only units whose stats come from it.
    set_source_gate(&state.db, "RTR_BROADBAND_ATLAS", true, "pending").await;
    let after_stat_gate = tile_layers(&app, COVERAGE_LAYER, PARIS.0, PARIS.1, 8, &jar, ip).await;
    let after_stat_gate = layer(&after_stat_gate, COVERAGE_LAYER);
    assert!(feature_by_id(after_stat_gate, "unit_id", paris_unit).is_some());
    let stat_source_hidden = after_stat_gate.features.iter().all(|tags| {
        let props = properties(after_stat_gate, tags);
        value(&props, "unit_code").and_then(MvtValue::as_str) != Some("FR-TEST-STAT-SOURCE")
    });
    assert!(stat_source_hidden, "pending stat source must hide its unit");
    set_source_gate(&state.db, "RTR_BROADBAND_ATLAS", true, "approved").await;

    // Restored pending city/source again visible.
    let restored = tile_layers(&app, COVERAGE_LAYER, PARIS.0, PARIS.1, 8, &jar, ip).await;
    assert!(
        layer(&restored, COVERAGE_LAYER)
            .features
            .iter()
            .any(|tags| {
                let props = properties(layer(&restored, COVERAGE_LAYER), tags);
                value(&props, "unit_code").and_then(MvtValue::as_str) == Some("FR-TEST-STAT-SOURCE")
            })
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_coverage_tiles_enforce_limit_cap(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        "198.51.100.235",
        "network-enrichment-coverage-cap-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let ip = "198.51.100.235";

    sqlx::query(
        "WITH inserted AS (
             INSERT INTO network_coverage_units (
                 source_key, country_code, unit_code, unit_name, level, geom, active
             )
             SELECT 'ARCEP_COVERAGE', 'FR', 'cap-coverage-' || g,
                    'Cap Coverage ' || g, 'LAU',
                    ST_GeomFromText(
                        'MULTIPOLYGON(((2.2 48.8, 2.5 48.8, 2.5 49.0, 2.2 49.0, 2.2 48.8)))',
                        4326
                    ),
                    true
             FROM generate_series(1, 2005) AS g
             RETURNING id
         )
         INSERT INTO network_coverage_stats (
             unit_id, source_key, technology, metric, value, unit,
             period_date, geography_type, active
         )
         SELECT id, 'ARCEP_COVERAGE', 'GIGABIT', 'COVERAGE_PCT', 50, 'percent',
                '2026-03-31'::date, 'PREMISES', true
         FROM inserted",
    )
    .execute(&pool)
    .await
    .expect("insert cap coverage units and stats");

    let layers = tile_layers(&app, COVERAGE_LAYER, PARIS.0, PARIS.1, 5, &jar, ip).await;
    assert_eq!(layer(&layers, COVERAGE_LAYER).features.len(), 2000);
}

async fn seed_asn_presence(pool: &PgPool) -> (i64, i64, i64) {
    let warsaw = insert_city(
        pool,
        "PL",
        "test-asn-warsaw",
        "Warszawa",
        WARSAW,
        "GEONAMES",
        "test:asn:warsaw",
        true,
    )
    .await;
    let berlin = insert_city(
        pool,
        "DE",
        "test-asn-berlin",
        "Berlin",
        BERLIN,
        "GEONAMES",
        "test:asn:berlin",
        true,
    )
    .await;

    let op1 = insert_operator(
        pool,
        "PEERINGDB",
        "test:asn:op1",
        "Test Warsaw Operator",
        Some(64500),
        Some(120),
        Some(30),
        true,
    )
    .await;
    let op2 = insert_operator(
        pool,
        "PEERINGDB",
        "test:asn:op2",
        "Test Berlin Operator",
        Some(64501),
        Some(12),
        Some(5),
        true,
    )
    .await;

    let asn1 = insert_asn(
        pool,
        "ROUTEVIEWS",
        64500,
        "TEST-AS64500",
        Some("PL"),
        Some(op1),
        true,
    )
    .await;
    let asn2 = insert_asn(
        pool,
        "ROUTEVIEWS",
        64501,
        "TEST-AS64501",
        Some("DE"),
        Some(op2),
        true,
    )
    .await;
    // Pending ASN must not render even though it points to the active operator.
    insert_asn(
        pool,
        "OPEN_FIBRE_DATA",
        64599,
        "TEST-AS64599",
        Some("PL"),
        Some(op1),
        true,
    )
    .await;

    // Three active gated observed prefixes for AS1.
    let observed = NaiveDate::from_ymd_opt(2026, 2, 1).expect("valid date");
    for prefix in ["203.0.113.0/24", "198.51.100.0/24", "192.0.2.0/24"] {
        insert_prefix(
            pool,
            "ROUTEVIEWS",
            prefix,
            4,
            Some(64500),
            Some(asn1),
            observed,
            true,
        )
        .await;
    }
    insert_prefix(
        pool,
        "ROUTEVIEWS",
        "198.18.0.0/16",
        4,
        Some(64500),
        Some(asn1),
        observed,
        false,
    )
    .await;
    insert_prefix(
        pool,
        "OPEN_FIBRE_DATA",
        "10.0.0.0/8",
        4,
        Some(64500),
        Some(asn1),
        observed,
        true,
    )
    .await;

    // Warsaw: two active gated IXP memberships at two different active IXPs.
    let ixp1 = insert_ixp(
        pool,
        "PEERINGDB",
        "test:asn:ixp:w1",
        "Test Warsaw IXP 1",
        Some(warsaw),
        None,
        "CITY",
        true,
    )
    .await;
    let ixp2 = insert_ixp(
        pool,
        "PEERINGDB",
        "test:asn:ixp:w2",
        "Test Warsaw IXP 2",
        Some(warsaw),
        None,
        "CITY",
        true,
    )
    .await;
    let ixp3 = insert_ixp(
        pool,
        "PEERINGDB",
        "test:asn:ixp:w3",
        "Test Warsaw IXP 3",
        Some(warsaw),
        None,
        "CITY",
        true,
    )
    .await;
    insert_member(pool, ixp1, op1, "PEERINGDB", 1, 10_000, true).await;
    insert_member(pool, ixp2, op1, "PEERINGDB", 1, 10_000, true).await;
    insert_member(pool, ixp3, op1, "PEERINGDB", 1, 10_000, false).await;
    // Pending-source membership on otherwise active IXPs is excluded: one at
    // an already counted IXP and one at a distinct IXP that must not raise
    // ixp_count from 2 to 3.
    insert_member(pool, ixp1, op1, "OPEN_FIBRE_DATA", 1, 10_000, true).await;
    let ixp_pending = insert_ixp(
        pool,
        "PEERINGDB",
        "test:asn:ixp:w4-pending-member",
        "Test Warsaw IXP 4",
        Some(warsaw),
        None,
        "CITY",
        true,
    )
    .await;
    insert_member(pool, ixp_pending, op1, "OPEN_FIBRE_DATA", 1, 10_000, true).await;

    // Berlin: one active gated membership for AS2.
    let ixp_berlin = insert_ixp(
        pool,
        "PEERINGDB",
        "test:asn:ixp:berlin",
        "Test Berlin IXP",
        Some(berlin),
        None,
        "CITY",
        true,
    )
    .await;
    insert_member(pool, ixp_berlin, op2, "PEERINGDB", 1, 20_000, true).await;

    (asn1, asn2, warsaw)
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_asn_presence_tiles_render_logical_presence_and_gates(pool: PgPool) {
    let (state, app, jar) = logged_in(
        &pool,
        "198.51.100.236",
        "network-enrichment-asn-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let ip = "198.51.100.236";
    let (_, _, warsaw_city) = seed_asn_presence(&pool).await;

    assert_empty_tile(&app, ASN_PRESENCE_LAYER, WARSAW.0, WARSAW.1, 3, &jar, ip).await;
    let z4_layers = tile_layers(&app, ASN_PRESENCE_LAYER, WARSAW.0, WARSAW.1, 4, &jar, ip).await;
    assert!(
        !layer(&z4_layers, ASN_PRESENCE_LAYER).features.is_empty(),
        "network_asn_presence must render at z=4"
    );

    let layers = tile_layers(&app, ASN_PRESENCE_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    let presence = layer(&layers, ASN_PRESENCE_LAYER);
    assert_layer_keys_safe(presence);
    assert_geometry_within_tile_buffer(presence);
    assert_eq!(
        presence.features.len(),
        1,
        "one feature per ASN+city, no duplicate memberships"
    );
    assert_eq!(feature_count_by_id(presence, "asn", 64500), 1);
    assert!(feature_by_id(presence, "asn", 64599).is_none());

    let (warsaw_tags, warsaw_props) =
        feature_by_id(presence, "asn", 64500).expect("AS64500 Warsaw feature");
    assert_eq!(
        value(&warsaw_props, "name").and_then(MvtValue::as_str),
        Some("TEST-AS64500")
    );
    assert_eq!(
        value(&warsaw_props, "country_code").and_then(MvtValue::as_str),
        Some("PL")
    );
    assert_eq!(
        value(&warsaw_props, "city_id").and_then(as_i64),
        Some(warsaw_city)
    );
    assert_eq!(
        value(&warsaw_props, "city_name").and_then(MvtValue::as_str),
        Some("Warszawa")
    );
    assert_eq!(value(&warsaw_props, "ixp_count").and_then(as_i64), Some(2));
    assert_eq!(
        value(&warsaw_props, "prefix_count").and_then(as_i64),
        Some(3)
    );
    assert_eq!(
        value(&warsaw_props, "prefix_count_kind").and_then(MvtValue::as_str),
        Some("OBSERVED")
    );
    assert_eq!(
        value(&warsaw_props, "location_precision").and_then(MvtValue::as_str),
        Some("CITY")
    );
    assert_property_keys(presence, warsaw_tags, &ASN_PRESENCE_PROPERTIES);

    // Berlin tile: AS2 uses the operator declared prefix counts (12 + 5) when
    // no observed gated prefixes exist, and one IXP membership.
    let berlin_layers =
        tile_layers(&app, ASN_PRESENCE_LAYER, BERLIN.0, BERLIN.1, 8, &jar, ip).await;
    let berlin_presence = layer(&berlin_layers, ASN_PRESENCE_LAYER);
    let (berlin_tags, berlin_props) =
        feature_by_id(berlin_presence, "asn", 64501).expect("AS64501 Berlin feature");
    assert_eq!(
        value(&berlin_props, "name").and_then(MvtValue::as_str),
        Some("TEST-AS64501")
    );
    assert_eq!(
        value(&berlin_props, "country_code").and_then(MvtValue::as_str),
        Some("DE")
    );
    assert_eq!(
        value(&berlin_props, "city_name").and_then(MvtValue::as_str),
        Some("Berlin")
    );
    assert_eq!(value(&berlin_props, "ixp_count").and_then(as_i64), Some(1));
    assert_eq!(
        value(&berlin_props, "prefix_count").and_then(as_i64),
        Some(17)
    );
    assert_eq!(
        value(&berlin_props, "prefix_count_kind").and_then(MvtValue::as_str),
        Some("DECLARED")
    );
    assert_eq!(
        value(&berlin_props, "location_precision").and_then(MvtValue::as_str),
        Some("CITY")
    );
    assert_property_keys(berlin_presence, berlin_tags, &ASN_PRESENCE_PROPERTIES);

    // Disabling the ASN source hides every ASN and prefix count.
    set_source_gate(&state.db, "ROUTEVIEWS", false, "approved").await;
    assert_empty_tile(&app, ASN_PRESENCE_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    set_source_gate(&state.db, "ROUTEVIEWS", true, "approved").await;

    // Pending ASN source is equally hidden.
    set_source_gate(&state.db, "ROUTEVIEWS", true, "pending").await;
    assert_empty_tile(&app, ASN_PRESENCE_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    set_source_gate(&state.db, "ROUTEVIEWS", true, "approved").await;

    // Disabling PEERINGDB hides operators, memberships and IXPs.
    set_source_gate(&state.db, "PEERINGDB", false, "approved").await;
    assert_empty_tile(&app, ASN_PRESENCE_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    assert_empty_tile(&app, ASN_PRESENCE_LAYER, BERLIN.0, BERLIN.1, 8, &jar, ip).await;
    set_source_gate(&state.db, "PEERINGDB", true, "approved").await;

    // Disabling the city source hides locations.
    set_source_gate(&state.db, "GEONAMES", false, "approved").await;
    assert_empty_tile(&app, ASN_PRESENCE_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    set_source_gate(&state.db, "GEONAMES", true, "approved").await;

    // Sanity: ids were populated.
    let layers_after = tile_layers(&app, ASN_PRESENCE_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    let after = layer(&layers_after, ASN_PRESENCE_LAYER);
    let (_, after_props) = feature_by_id(after, "asn", 64500).expect("restored AS64500");
    assert!(value(&after_props, "city_id").and_then(as_i64).is_some());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_asn_presence_tiles_prefix_counts_are_nullable_and_explicit(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        "198.51.100.241",
        "network-enrichment-asn-prefix-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let ip = "198.51.100.241";

    let city_obs = insert_city(
        &pool,
        "PL",
        "test-prefix-obs",
        "Obserwowo",
        (21.0, 52.2),
        "GEONAMES",
        "test:prefix:obs",
        true,
    )
    .await;
    let city_decl = insert_city(
        &pool,
        "PL",
        "test-prefix-decl",
        "Deklarowo",
        (21.1, 52.3),
        "GEONAMES",
        "test:prefix:decl",
        true,
    )
    .await;
    let city_one = insert_city(
        &pool,
        "PL",
        "test-prefix-one",
        "Jednostronowo",
        (21.2, 52.4),
        "GEONAMES",
        "test:prefix:one",
        true,
    )
    .await;
    let city_missing = insert_city(
        &pool,
        "PL",
        "test-prefix-missing",
        "Brakowo",
        (21.3, 52.5),
        "GEONAMES",
        "test:prefix:missing",
        true,
    )
    .await;
    let city_fallback = insert_city(
        &pool,
        "PL",
        "test-prefix-fallback",
        "Fallbackowo",
        (21.4, 52.6),
        "GEONAMES",
        "test:prefix:fallback",
        true,
    )
    .await;

    let op_obs = insert_operator(
        &pool,
        "PEERINGDB",
        "test-prefix-op-obs",
        "Observed Prefix Operator",
        Some(64600),
        None,
        None,
        true,
    )
    .await;
    let op_decl = insert_operator(
        &pool,
        "PEERINGDB",
        "test-prefix-op-decl",
        "Declared Prefix Operator",
        Some(64601),
        Some(12),
        Some(5),
        true,
    )
    .await;
    let op_one = insert_operator(
        &pool,
        "PEERINGDB",
        "test-prefix-op-one",
        "One-sided Prefix Operator",
        Some(64602),
        Some(7),
        None,
        true,
    )
    .await;
    let op_missing = insert_operator(
        &pool,
        "PEERINGDB",
        "test-prefix-op-missing",
        "Missing Prefix Operator",
        Some(64603),
        None,
        None,
        true,
    )
    .await;
    let op_fallback = insert_operator(
        &pool,
        "PEERINGDB",
        "test-prefix-op-fallback",
        "Fallback Prefix Operator",
        Some(64604),
        Some(9),
        None,
        true,
    )
    .await;

    let asn_obs = insert_asn(
        &pool,
        "ROUTEVIEWS",
        64600,
        "TEST-AS64600",
        Some("PL"),
        Some(op_obs),
        true,
    )
    .await;
    insert_asn(
        &pool,
        "ROUTEVIEWS",
        64601,
        "TEST-AS64601",
        Some("PL"),
        Some(op_decl),
        true,
    )
    .await;
    insert_asn(
        &pool,
        "ROUTEVIEWS",
        64602,
        "TEST-AS64602",
        Some("PL"),
        Some(op_one),
        true,
    )
    .await;
    insert_asn(
        &pool,
        "ROUTEVIEWS",
        64603,
        "TEST-AS64603",
        Some("PL"),
        Some(op_missing),
        true,
    )
    .await;
    // operator_id is NULL: the operator must still be found by matching ASN.
    insert_asn(
        &pool,
        "ROUTEVIEWS",
        64604,
        "TEST-AS64604",
        Some("PL"),
        None,
        true,
    )
    .await;

    // Observed gated prefixes: two distinct prefixes, with the first present
    // at two observation dates (must count once), plus inactive/pending rows.
    let day1 = NaiveDate::from_ymd_opt(2026, 1, 1).expect("valid date");
    let day2 = NaiveDate::from_ymd_opt(2026, 2, 1).expect("valid date");
    insert_prefix(
        &pool,
        "ROUTEVIEWS",
        "203.0.113.0/24",
        4,
        Some(64600),
        Some(asn_obs),
        day1,
        true,
    )
    .await;
    insert_prefix(
        &pool,
        "ROUTEVIEWS",
        "203.0.113.0/24",
        4,
        Some(64600),
        Some(asn_obs),
        day2,
        true,
    )
    .await;
    insert_prefix(
        &pool,
        "ROUTEVIEWS",
        "198.51.100.0/24",
        4,
        Some(64600),
        Some(asn_obs),
        day2,
        true,
    )
    .await;
    insert_prefix(
        &pool,
        "ROUTEVIEWS",
        "192.0.2.0/24",
        4,
        Some(64600),
        Some(asn_obs),
        day2,
        false,
    )
    .await;
    insert_prefix(
        &pool,
        "OPEN_FIBRE_DATA",
        "10.0.0.0/8",
        4,
        Some(64600),
        Some(asn_obs),
        day2,
        true,
    )
    .await;

    for (index, (city, operator)) in [
        (city_obs, op_obs),
        (city_decl, op_decl),
        (city_one, op_one),
        (city_missing, op_missing),
        (city_fallback, op_fallback),
    ]
    .into_iter()
    .enumerate()
    {
        let ixp = insert_ixp(
            &pool,
            "PEERINGDB",
            &format!("test-prefix-ixp-{index}"),
            &format!("Test Prefix IXP {index}"),
            Some(city),
            None,
            "CITY",
            true,
        )
        .await;
        insert_member(&pool, ixp, operator, "PEERINGDB", 1, 10_000, true).await;
    }

    let layers = tile_layers(&app, ASN_PRESENCE_LAYER, WARSAW.0, WARSAW.1, 4, &jar, ip).await;
    let presence = layer(&layers, ASN_PRESENCE_LAYER);
    assert_eq!(presence.features.len(), 5);

    let (obs_tags, obs) = feature_by_id(presence, "asn", 64600).expect("observed feature");
    assert_eq!(value(&obs, "prefix_count").and_then(as_i64), Some(2));
    assert_eq!(
        value(&obs, "prefix_count_kind").and_then(MvtValue::as_str),
        Some("OBSERVED")
    );
    assert_property_keys(presence, obs_tags, &ASN_PRESENCE_PROPERTIES);

    let (decl_tags, decl) = feature_by_id(presence, "asn", 64601).expect("declared feature");
    assert_eq!(value(&decl, "prefix_count").and_then(as_i64), Some(17));
    assert_eq!(
        value(&decl, "prefix_count_kind").and_then(MvtValue::as_str),
        Some("DECLARED")
    );
    assert_property_keys(presence, decl_tags, &ASN_PRESENCE_PROPERTIES);

    let (one_tags, one) = feature_by_id(presence, "asn", 64602).expect("one-sided feature");
    assert_eq!(value(&one, "prefix_count").and_then(as_i64), Some(7));
    assert_eq!(
        value(&one, "prefix_count_kind").and_then(MvtValue::as_str),
        Some("DECLARED")
    );
    assert_property_keys(presence, one_tags, &ASN_PRESENCE_PROPERTIES);

    // Missing operator metadata and no observed prefixes: both properties are
    // omitted (NULL), never fabricated as 0.
    let (missing_tags, missing) =
        feature_by_id(presence, "asn", 64603).expect("missing metadata feature");
    assert!(value(&missing, "prefix_count").is_none());
    assert!(value(&missing, "prefix_count_kind").is_none());
    let missing_expected: Vec<&str> = ASN_PRESENCE_PROPERTIES
        .into_iter()
        .filter(|key| *key != "prefix_count" && *key != "prefix_count_kind")
        .collect();
    assert_property_keys(presence, missing_tags, &missing_expected);

    let (fallback_tags, fallback) =
        feature_by_id(presence, "asn", 64604).expect("operator ASN fallback feature");
    assert_eq!(
        value(&fallback, "name").and_then(MvtValue::as_str),
        Some("TEST-AS64604")
    );
    assert_eq!(value(&fallback, "prefix_count").and_then(as_i64), Some(9));
    assert_eq!(
        value(&fallback, "prefix_count_kind").and_then(MvtValue::as_str),
        Some("DECLARED")
    );
    assert_property_keys(presence, fallback_tags, &ASN_PRESENCE_PROPERTIES);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_asn_presence_tiles_enforce_limit_cap(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        "198.51.100.237",
        "network-enrichment-asn-cap-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let ip = "198.51.100.237";

    let city = insert_city(
        &pool,
        "PL",
        "cap-asn-warsaw",
        "Warszawa",
        WARSAW,
        "GEONAMES",
        "cap-asn:warsaw",
        true,
    )
    .await;
    let op = insert_operator(
        &pool,
        "PEERINGDB",
        "cap-asn-op",
        "Cap ASN Operator",
        Some(66000),
        Some(10),
        None,
        true,
    )
    .await;
    let ixp = insert_ixp(
        &pool,
        "PEERINGDB",
        "cap-asn-ixp",
        "Cap ASN IXP",
        Some(city),
        None,
        "CITY",
        true,
    )
    .await;
    insert_member(&pool, ixp, op, "PEERINGDB", 1, 10_000, true).await;
    sqlx::query(
        "INSERT INTO network_asns (
             source_key, asn, name, normalized_name, country_code, operator_id, active
         )
         SELECT 'ROUTEVIEWS', 650000 + g, 'CAP-AS' || (650000 + g),
                'cap-as' || (650000 + g), 'PL', $1, true
         FROM generate_series(1, 2005) AS g",
    )
    .bind(op)
    .execute(&pool)
    .await
    .expect("insert cap ASNs");

    let layers = tile_layers(&app, ASN_PRESENCE_LAYER, WARSAW.0, WARSAW.1, 4, &jar, ip).await;
    assert_eq!(layer(&layers, ASN_PRESENCE_LAYER).features.len(), 2000);
}

async fn seed_outages(pool: &PgPool) -> (i64, i64, i64, i64, i64, i64, i64, i64) {
    let warsaw = insert_city(
        pool,
        "PL",
        "test-outage-warsaw",
        "Warszawa",
        WARSAW,
        "GEONAMES",
        "test:outage:warsaw",
        true,
    )
    .await;
    let berlin = insert_city(
        pool,
        "DE",
        "test-outage-berlin",
        "Berlin",
        BERLIN,
        "GEONAMES",
        "test:outage:berlin",
        true,
    )
    .await;
    let ixp_geo = insert_ixp(
        pool,
        "PEERINGDB",
        "test:outage:ixp:geo",
        "Test Geo IXP",
        None,
        Some((21.05, 52.25)),
        "EXACT_PUBLIC",
        true,
    )
    .await;
    let ixp_city = insert_ixp(
        pool,
        "PEERINGDB",
        "test:outage:ixp:city",
        "Test City IXP",
        Some(warsaw),
        None,
        "CITY",
        true,
    )
    .await;
    let ixp_no_loc = insert_ixp(
        pool,
        "PEERINGDB",
        "test:outage:ixp:noloc",
        "Test No Location IXP",
        None,
        None,
        "UNKNOWN",
        true,
    )
    .await;

    let city_event = insert_outage(
        pool,
        "CLOUDFLARE_RADAR",
        "test:outage:city",
        "<b>Awaria</b> miasta",
        "COUNTRY",
        Some("PL"),
        None,
        Some(warsaw),
        None,
        Some("MAJOR"),
        "2026-02-01T10:00:00Z",
        true,
    )
    .await;
    let ixp_geo_event = insert_outage(
        pool,
        "CLOUDFLARE_RADAR",
        "test:outage:ixp-geo",
        "IXP Geo outage",
        "ASN",
        None,
        Some(64500),
        None,
        Some(ixp_geo),
        Some("MINOR"),
        "2026-02-02T11:30:00Z",
        true,
    )
    .await;
    let ixp_city_event = insert_outage(
        pool,
        "CLOUDFLARE_RADAR",
        "test:outage:ixp-city",
        "IXP City outage",
        "COUNTRY",
        Some("PL"),
        None,
        None,
        Some(ixp_city),
        None,
        "2026-02-03T12:00:00Z",
        true,
    )
    .await;
    let no_location_event = insert_outage(
        pool,
        "CLOUDFLARE_RADAR",
        "test:outage:no-location",
        "No location event",
        "COUNTRY",
        Some("PL"),
        None,
        None,
        None,
        None,
        "2026-02-04T12:00:00Z",
        true,
    )
    .await;
    let ixp_no_loc_event = insert_outage(
        pool,
        "CLOUDFLARE_RADAR",
        "test:outage:ixp-noloc",
        "IXP without location",
        "COUNTRY",
        Some("PL"),
        None,
        None,
        Some(ixp_no_loc),
        None,
        "2026-02-05T12:00:00Z",
        true,
    )
    .await;
    let inactive_event = insert_outage(
        pool,
        "CLOUDFLARE_RADAR",
        "test:outage:inactive",
        "Inactive outage",
        "COUNTRY",
        Some("PL"),
        None,
        Some(warsaw),
        None,
        None,
        "2026-02-06T12:00:00Z",
        false,
    )
    .await;
    let pending_event = insert_outage(
        pool,
        "OPEN_FIBRE_DATA",
        "test:outage:pending",
        "Pending outage",
        "COUNTRY",
        Some("PL"),
        None,
        Some(warsaw),
        None,
        None,
        "2026-02-07T12:00:00Z",
        true,
    )
    .await;
    let berlin_event = insert_outage(
        pool,
        "CLOUDFLARE_RADAR",
        "test:outage:berlin",
        "Berlin outage",
        "COUNTRY",
        Some("DE"),
        None,
        Some(berlin),
        None,
        None,
        "2026-02-08T12:00:00Z",
        true,
    )
    .await;

    (
        city_event,
        ixp_geo_event,
        ixp_city_event,
        no_location_event,
        ixp_no_loc_event,
        inactive_event,
        pending_event,
        berlin_event,
    )
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_outage_event_tiles_render_recognized_city_and_ixp_points(pool: PgPool) {
    let (state, app, jar) = logged_in(
        &pool,
        "198.51.100.238",
        "network-enrichment-outage-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let ip = "198.51.100.238";
    let (
        city_event,
        ixp_geo_event,
        ixp_city_event,
        no_location_event,
        ixp_no_loc_event,
        inactive_event,
        pending_event,
        berlin_event,
    ) = seed_outages(&pool).await;

    assert_empty_tile(&app, OUTAGE_EVENTS_LAYER, WARSAW.0, WARSAW.1, 2, &jar, ip).await;
    let z3_layers = tile_layers(&app, OUTAGE_EVENTS_LAYER, WARSAW.0, WARSAW.1, 3, &jar, ip).await;
    assert!(
        !layer(&z3_layers, OUTAGE_EVENTS_LAYER).features.is_empty(),
        "network_outage_events must render at z=3"
    );

    let layers = tile_layers(&app, OUTAGE_EVENTS_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    let outages = layer(&layers, OUTAGE_EVENTS_LAYER);
    assert_layer_keys_safe(outages);
    assert_geometry_within_tile_buffer(outages);
    assert_eq!(outages.features.len(), 3);
    for hidden in [
        no_location_event,
        ixp_no_loc_event,
        inactive_event,
        pending_event,
        berlin_event,
    ] {
        assert!(
            feature_by_id(outages, "event_id", hidden).is_none(),
            "outage {hidden} must be hidden"
        );
    }

    let (city_tags, city_props) =
        feature_by_id(outages, "event_id", city_event).expect("city outage feature");
    assert_eq!(
        value(&city_props, "title").and_then(MvtValue::as_str),
        Some("Awaria miasta")
    );
    assert_eq!(
        value(&city_props, "scope").and_then(MvtValue::as_str),
        Some("COUNTRY")
    );
    assert_eq!(
        value(&city_props, "country_code").and_then(MvtValue::as_str),
        Some("PL")
    );
    assert!(value(&city_props, "asn").is_none());
    assert_eq!(
        value(&city_props, "severity").and_then(MvtValue::as_str),
        Some("MAJOR")
    );
    assert_eq!(
        value(&city_props, "detected_at").and_then(MvtValue::as_str),
        Some("2026-02-01T10:00:00Z")
    );
    assert_eq!(
        value(&city_props, "source_key").and_then(MvtValue::as_str),
        Some("CLOUDFLARE_RADAR")
    );
    let mut city_expected = OUTAGE_PROPERTIES.to_vec();
    city_expected.retain(|key| *key != "asn");
    assert_property_keys(outages, city_tags, &city_expected);

    let (ixp_geo_tags, ixp_geo_props) =
        feature_by_id(outages, "event_id", ixp_geo_event).expect("IXP geo outage feature");
    assert_eq!(
        value(&ixp_geo_props, "title").and_then(MvtValue::as_str),
        Some("IXP Geo outage")
    );
    assert_eq!(
        value(&ixp_geo_props, "scope").and_then(MvtValue::as_str),
        Some("ASN")
    );
    assert!(value(&ixp_geo_props, "country_code").is_none());
    assert_eq!(value(&ixp_geo_props, "asn").and_then(as_i64), Some(64500));
    assert_eq!(
        value(&ixp_geo_props, "severity").and_then(MvtValue::as_str),
        Some("MINOR")
    );
    let mut ixp_geo_expected = OUTAGE_PROPERTIES.to_vec();
    ixp_geo_expected.retain(|key| *key != "country_code");
    assert_property_keys(outages, ixp_geo_tags, &ixp_geo_expected);

    let (ixp_city_tags, ixp_city_props) =
        feature_by_id(outages, "event_id", ixp_city_event).expect("IXP city outage feature");
    assert_eq!(
        value(&ixp_city_props, "title").and_then(MvtValue::as_str),
        Some("IXP City outage")
    );
    assert_eq!(
        value(&ixp_city_props, "country_code").and_then(MvtValue::as_str),
        Some("PL")
    );
    assert!(value(&ixp_city_props, "severity").is_none());
    let mut ixp_city_expected = OUTAGE_PROPERTIES.to_vec();
    ixp_city_expected.retain(|key| *key != "asn" && *key != "severity");
    assert_property_keys(outages, ixp_city_tags, &ixp_city_expected);

    // Berlin outage is only present in its own tile.
    let berlin_layers =
        tile_layers(&app, OUTAGE_EVENTS_LAYER, BERLIN.0, BERLIN.1, 8, &jar, ip).await;
    let berlin_outages = layer(&berlin_layers, OUTAGE_EVENTS_LAYER);
    assert!(feature_by_id(berlin_outages, "event_id", berlin_event).is_some());
    assert!(feature_by_id(berlin_outages, "event_id", city_event).is_none());

    // Disabling/pending the event source hides all outage events.
    set_source_gate(&state.db, "CLOUDFLARE_RADAR", false, "approved").await;
    assert_empty_tile(&app, OUTAGE_EVENTS_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    assert_empty_tile(&app, OUTAGE_EVENTS_LAYER, BERLIN.0, BERLIN.1, 8, &jar, ip).await;
    set_source_gate(&state.db, "CLOUDFLARE_RADAR", true, "approved").await;

    set_source_gate(&state.db, "CLOUDFLARE_RADAR", true, "pending").await;
    assert_empty_tile(&app, OUTAGE_EVENTS_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    set_source_gate(&state.db, "CLOUDFLARE_RADAR", true, "approved").await;

    // Disabling the city source removes city-derived points but keeps the
    // IXP point that has its own public location.
    set_source_gate(&state.db, "GEONAMES", false, "approved").await;
    let no_city_layers =
        tile_layers(&app, OUTAGE_EVENTS_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    let no_city = layer(&no_city_layers, OUTAGE_EVENTS_LAYER);
    assert_eq!(no_city.features.len(), 1);
    assert!(feature_by_id(no_city, "event_id", ixp_geo_event).is_some());
    assert!(feature_by_id(no_city, "event_id", city_event).is_none());
    assert!(feature_by_id(no_city, "event_id", ixp_city_event).is_none());
    set_source_gate(&state.db, "GEONAMES", true, "approved").await;

    // Disabling the IXP source removes both IXP-derived points but keeps the
    // direct city event.
    set_source_gate(&state.db, "PEERINGDB", false, "approved").await;
    let no_ixp_layers =
        tile_layers(&app, OUTAGE_EVENTS_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    let no_ixp = layer(&no_ixp_layers, OUTAGE_EVENTS_LAYER);
    assert_eq!(no_ixp.features.len(), 1);
    assert!(feature_by_id(no_ixp, "event_id", city_event).is_some());
    assert!(feature_by_id(no_ixp, "event_id", ixp_geo_event).is_none());
    assert!(feature_by_id(no_ixp, "event_id", ixp_city_event).is_none());
    set_source_gate(&state.db, "PEERINGDB", true, "approved").await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_outage_event_tiles_enforce_limit_cap(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        "198.51.100.239",
        "network-enrichment-outage-cap-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let ip = "198.51.100.239";

    let city = insert_city(
        &pool,
        "PL",
        "cap-outage-warsaw",
        "Warszawa",
        WARSAW,
        "GEONAMES",
        "cap-outage:warsaw",
        true,
    )
    .await;
    sqlx::query(
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, country_code, city_id,
             severity, detected_at, active
         )
         SELECT 'CLOUDFLARE_RADAR', 'cap-outage-' || g, 'Cap outage ' || g,
                'COUNTRY', 'PL', $1, 'MINOR',
                '2026-02-01T10:00:00Z'::timestamptz, true
         FROM generate_series(1, 1005) AS g",
    )
    .bind(city)
    .execute(&pool)
    .await
    .expect("insert cap outage events");

    let layers = tile_layers(&app, OUTAGE_EVENTS_LAYER, WARSAW.0, WARSAW.1, 3, &jar, ip).await;
    assert_eq!(layer(&layers, OUTAGE_EVENTS_LAYER).features.len(), 1000);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn existing_external_landing_properties_are_preserved(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        "198.51.100.240",
        "network-enrichment-landing-regression-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let ip = "198.51.100.240";

    let landing_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_landing_points (
             source_key, external_id, name, city_name, country_code, scope,
             external_country_code, external_country_name, location,
             location_precision, status, active
         ) VALUES (
             'EMODNET_HA', 'test:landing:external:enrichment', 'External Landing',
             'Alexandria', NULL, 'EXTERNAL', 'EG', 'Egypt',
             ST_SetSRID(ST_MakePoint(29.9, 31.2), 4326)::geography,
             'APPROXIMATE', 'ACTIVE', true
         ) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert external landing");

    let layers = tile_layers(&app, "network_landing_points", 29.9, 31.2, 5, &jar, ip).await;
    let landings = layer(&layers, "network_landing_points");
    let (_, props) =
        feature_by_id(landings, "landing_id", landing_id).expect("external landing feature");
    assert_eq!(
        value(&props, "scope").and_then(MvtValue::as_str),
        Some("EXTERNAL")
    );
    assert_eq!(
        value(&props, "external_country_code").and_then(MvtValue::as_str),
        Some("EG")
    );
    assert!(value(&props, "country_code").is_none());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_performance_tiles_require_written_consent_evidence(pool: PgPool) {
    use common::network_consent::{
        drop_consent_constraint, set_complete_consent_keys, set_incomplete_consent_variant,
    };

    let (state, app, jar) = logged_in(
        &pool,
        "203.0.113.202",
        "network-enrichment-performance-consent-admin",
        "network enrichment performance consent password",
    )
    .await;
    let ip = "203.0.113.202";
    let (warsaw, krakow, _gdansk, _poznan) = seed_performance(&pool).await;
    let keys = [
        "GEONAMES",
        "PEERINGDB",
        "PCH_IXP_DIRECTORY",
        "MLAB_NDT",
        "OOKLA_OPEN",
    ];
    set_complete_consent_keys(&state.db, &keys).await;

    let layers = tile_layers(&app, PERFORMANCE_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    let performance = layer(&layers, PERFORMANCE_LAYER);
    let (_, props) =
        feature_by_id(performance, "city_id", warsaw).expect("Warsaw performance feature");
    assert_eq!(
        value(&props, "source_keys").and_then(MvtValue::as_str),
        Some("MLAB_NDT,OOKLA_OPEN,PEERINGDB")
    );
    let krakow_layers = tile_layers(&app, PERFORMANCE_LAYER, KRAKOW.0, KRAKOW.1, 8, &jar, ip).await;
    assert!(feature_by_id(layer(&krakow_layers, PERFORMANCE_LAYER), "city_id", krakow).is_some());

    drop_consent_constraint(&state.db).await;
    set_incomplete_consent_variant(&state.db, "MLAB_NDT", 0).await;
    assert_empty_tile(&app, PERFORMANCE_LAYER, KRAKOW.0, KRAKOW.1, 8, &jar, ip).await;
    let layers = tile_layers(&app, PERFORMANCE_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    let (_, props) = feature_by_id(layer(&layers, PERFORMANCE_LAYER), "city_id", warsaw)
        .expect("Warsaw measured feature remains");
    assert_eq!(
        value(&props, "source_keys").and_then(MvtValue::as_str),
        Some("OOKLA_OPEN,PEERINGDB")
    );

    for variant in 0..3 {
        for key in keys {
            set_incomplete_consent_variant(&state.db, key, variant).await;
        }
        assert_empty_tile(&app, PERFORMANCE_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
        assert_empty_tile(&app, PERFORMANCE_LAYER, GDANSK.0, GDANSK.1, 8, &jar, ip).await;
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_coverage_tiles_require_written_consent_evidence(pool: PgPool) {
    use common::network_consent::{
        drop_consent_constraint, set_complete_consent_keys, set_incomplete_consent_variant,
    };

    let (state, app, jar) = logged_in(
        &pool,
        "203.0.113.203",
        "network-enrichment-coverage-consent-admin",
        "network enrichment coverage consent password",
    )
    .await;
    let ip = "203.0.113.203";
    let (paris_unit, _, _, _, _madrid_unit) = seed_coverage(&pool).await;
    let keys = ["ARCEP_COVERAGE", "RTR_BROADBAND_ATLAS"];
    set_complete_consent_keys(&state.db, &keys).await;

    let layers = tile_layers(&app, COVERAGE_LAYER, PARIS.0, PARIS.1, 8, &jar, ip).await;
    let coverage = layer(&layers, COVERAGE_LAYER);
    assert!(feature_by_id(coverage, "unit_id", paris_unit).is_some());
    assert!(coverage.features.iter().any(|tags| {
        let props = properties(coverage, tags);
        value(&props, "unit_code").and_then(MvtValue::as_str) == Some("FR-TEST-STAT-SOURCE")
    }));

    drop_consent_constraint(&state.db).await;
    set_incomplete_consent_variant(&state.db, "RTR_BROADBAND_ATLAS", 0).await;
    let layers = tile_layers(&app, COVERAGE_LAYER, PARIS.0, PARIS.1, 8, &jar, ip).await;
    let coverage = layer(&layers, COVERAGE_LAYER);
    assert!(feature_by_id(coverage, "unit_id", paris_unit).is_some());
    assert!(coverage.features.iter().all(|tags| {
        let props = properties(coverage, tags);
        value(&props, "unit_code").and_then(MvtValue::as_str) != Some("FR-TEST-STAT-SOURCE")
    }));

    for variant in 0..3 {
        for key in keys {
            set_incomplete_consent_variant(&state.db, key, variant).await;
        }
        assert_empty_tile(&app, COVERAGE_LAYER, PARIS.0, PARIS.1, 8, &jar, ip).await;
        assert_empty_tile(&app, COVERAGE_LAYER, MADRID.0, MADRID.1, 8, &jar, ip).await;
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_asn_presence_tiles_require_written_consent_evidence(pool: PgPool) {
    use common::network_consent::{
        drop_consent_constraint, set_complete_consent_keys, set_incomplete_consent_variant,
    };

    let (state, app, jar) = logged_in(
        &pool,
        "203.0.113.204",
        "network-enrichment-asn-consent-admin",
        "network enrichment asn consent password",
    )
    .await;
    let ip = "203.0.113.204";
    let _fixtures = seed_asn_presence(&pool).await;
    let keys = ["GEONAMES", "PEERINGDB", "ROUTEVIEWS"];
    set_complete_consent_keys(&state.db, &keys).await;

    let layers = tile_layers(&app, ASN_PRESENCE_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    let presence = layer(&layers, ASN_PRESENCE_LAYER);
    let (_, props) = feature_by_id(presence, "asn", 64500).expect("AS64500 Warsaw feature");
    assert_eq!(value(&props, "ixp_count").and_then(as_i64), Some(2));
    assert_eq!(value(&props, "prefix_count").and_then(as_i64), Some(3));
    let berlin_layers =
        tile_layers(&app, ASN_PRESENCE_LAYER, BERLIN.0, BERLIN.1, 8, &jar, ip).await;
    assert!(feature_by_id(layer(&berlin_layers, ASN_PRESENCE_LAYER), "asn", 64501).is_some());

    drop_consent_constraint(&state.db).await;
    for variant in 0..3 {
        for key in keys {
            set_incomplete_consent_variant(&state.db, key, variant).await;
        }
        assert_empty_tile(&app, ASN_PRESENCE_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
        assert_empty_tile(&app, ASN_PRESENCE_LAYER, BERLIN.0, BERLIN.1, 8, &jar, ip).await;
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_outage_event_tiles_require_written_consent_evidence(pool: PgPool) {
    use common::network_consent::{
        drop_consent_constraint, set_complete_consent, set_complete_consent_keys,
        set_incomplete_consent_variant,
    };

    let (state, app, jar) = logged_in(
        &pool,
        "203.0.113.205",
        "network-enrichment-outage-consent-admin",
        "network enrichment outage consent password",
    )
    .await;
    let ip = "203.0.113.205";
    let (
        _city_event,
        ixp_geo_event,
        _ixp_city_event,
        _no_location_event,
        _ixp_no_loc_event,
        _inactive_event,
        _pending_event,
        berlin_event,
    ) = seed_outages(&pool).await;
    let keys = ["GEONAMES", "PEERINGDB", "CLOUDFLARE_RADAR"];
    set_complete_consent_keys(&state.db, &keys).await;

    let layers = tile_layers(&app, OUTAGE_EVENTS_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
    assert_eq!(layer(&layers, OUTAGE_EVENTS_LAYER).features.len(), 3);
    let berlin_layers =
        tile_layers(&app, OUTAGE_EVENTS_LAYER, BERLIN.0, BERLIN.1, 8, &jar, ip).await;
    assert!(
        feature_by_id(
            layer(&berlin_layers, OUTAGE_EVENTS_LAYER),
            "event_id",
            berlin_event
        )
        .is_some()
    );

    drop_consent_constraint(&state.db).await;
    for variant in 0..3 {
        set_incomplete_consent_variant(&state.db, "CLOUDFLARE_RADAR", variant).await;
        assert_empty_tile(&app, OUTAGE_EVENTS_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
        assert_empty_tile(&app, OUTAGE_EVENTS_LAYER, BERLIN.0, BERLIN.1, 8, &jar, ip).await;
    }

    set_complete_consent(&state.db, "CLOUDFLARE_RADAR").await;
    for variant in 0..3 {
        set_incomplete_consent_variant(&state.db, "GEONAMES", variant).await;
        let layers = tile_layers(&app, OUTAGE_EVENTS_LAYER, WARSAW.0, WARSAW.1, 8, &jar, ip).await;
        let no_city = layer(&layers, OUTAGE_EVENTS_LAYER);
        assert_eq!(no_city.features.len(), 1);
        assert!(feature_by_id(no_city, "event_id", ixp_geo_event).is_some());
    }
}
