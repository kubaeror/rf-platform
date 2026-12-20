//! Shared fixtures and HTTP helpers for the Wave 7 network route, landing
//! point and backbone analytics API tests.
//!
//! Every row is inserted with SQL; no worker or upstream network is used. The
//! seed includes active OSM/EMODNET_HA/WIKIDATA rows, pending-source rows
//! (`OPEN_FIBRE_DATA` and `TEST_PENDING`), inactive rows, Europe and external
//! landing points, exact and approximate segments, owner lists and gated
//! relation rows.

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::Value;
use sqlx::PgPool;

use super::{CookieJar, body_json, login_as_admin, request, send, state};

pub const ROUTES: &str = "/api/infra/v1/network/routes";
pub const LANDINGS: &str = "/api/infra/v1/network/landings";
pub const BACKBONE: &str = "/api/v1/analytics/network/backbone";
pub const SOURCES: &str = "/api/infra/v1/network/sources";

pub async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

pub async fn get_json(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Value {
    let response = get(app, uri, jar, ip).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    body_json(response).await
}

pub async fn get_error(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> (StatusCode, Value) {
    let response = get(app, uri, jar, ip).await;
    let status = response.status();
    let body = body_json(response).await;
    (status, body)
}

pub async fn set_source_gate(pool: &PgPool, key: &str, enabled: bool, license_status: &str) {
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

pub fn assert_no_forbidden_keys(body: &Value) {
    let serialized = serde_json::to_string(body).expect("serialize body");
    for key in [
        "email",
        "phone",
        "notes",
        "raw",
        "contact",
        "contact_email",
        "contact_phone",
        "address",
        "ipaddr4",
        "ipaddr6",
        "uuid",
        "quadkey",
        "tile_x",
        "tile_y",
        "peer_ip",
        "next_hop",
        "as_path",
        "consent_reference",
        "consent_date",
        "privacy_review",
    ] {
        let needle = format!("\"{key}\"");
        assert!(
            !serialized.contains(&needle),
            "forbidden key {key} leaked: {serialized}"
        );
    }
}

pub fn approx(value: &Value, expected: f64) -> bool {
    value
        .as_f64()
        .is_some_and(|value| (value - expected).abs() < 1e-4)
}

pub fn ids(body: &Value) -> Vec<i64> {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_i64().expect("id"))
        .collect()
}

pub fn names(body: &Value) -> Vec<String> {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["name"].as_str().expect("name").to_string())
        .collect()
}

pub fn item_named<'a>(body: &'a Value, name: &str) -> &'a Value {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["name"] == name)
        .unwrap_or_else(|| panic!("missing item {name}: {body}"))
}

pub struct Fixture {
    pub pl_city: i64,
    pub de_city: i64,
    pub inactive_city: i64,
    pub pending_city: i64,
    pub pl_landing: i64,
    pub de_landing: i64,
    pub no_location_landing: i64,
    pub external_landing: i64,
    pub pending_landing: i64,
    pub inactive_landing: i64,
    pub route_a: i64,
    pub route_b: i64,
    pub route_c: i64,
    pub route_d: i64,
    pub route_e: i64,
    pub seg_exact: i64,
    pub seg_approx: i64,
    pub seg_pending: i64,
    pub seg_inactive: i64,
}

async fn insert_pending_source(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO source_catalog (
             key, name, category, license, attribution, terms_url, privacy_review,
             enabled, auth_mode, key_free, license_status, consent_required,
             data_freshness, refresh_interval_secs, daily_budget, stale_after_secs,
             confidence
         ) VALUES (
             'TEST_PENDING', 'Test Pending Source', 'NETWORK_INFRA',
             'Test licence', 'Test attribution', 'https://example.test/terms',
             'Brak danych osobowych; test', true, 'FREE_NO_KEY', true, 'pending',
             false, 'WEEKLY', 3600, 4, 1209600, 'LOW'
         ) ON CONFLICT (key) DO NOTHING",
    )
    .execute(pool)
    .await
    .expect("insert TEST_PENDING source");
}

#[allow(clippy::too_many_arguments)]
async fn insert_city(
    pool: &PgPool,
    country: &str,
    city_key: &str,
    name: &str,
    normalized: &str,
    lon: f64,
    lat: f64,
    source_key: &str,
    external_id: &str,
    active: bool,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_cities (
             country_code, city_key, name, normalized_name, location,
             population, population_year, timezone, source_key, external_id, active
         ) VALUES (
             $1, $2, $3, $4,
             ST_SetSRID(ST_MakePoint($5, $6), 4326)::geography,
             100000, 2021, 'Europe/Warsaw', $7, $8, $9
         ) RETURNING id",
    )
    .bind(country)
    .bind(city_key)
    .bind(name)
    .bind(normalized)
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
async fn insert_landing(
    pool: &PgPool,
    source_key: &str,
    external_id: &str,
    name: &str,
    city_id: Option<i64>,
    city_name: Option<&str>,
    country_code: Option<&str>,
    scope: &str,
    external_country_code: Option<&str>,
    external_country_name: Option<&str>,
    location: Option<(f64, f64)>,
    location_precision: &str,
    status: &str,
    active: bool,
) -> i64 {
    let (lon, lat) = match location {
        Some((lon, lat)) => (Some(lon), Some(lat)),
        None => (None, None),
    };
    sqlx::query_scalar(
        "INSERT INTO network_landing_points (
             source_key, external_id, name, city_id, city_name, country_code,
             scope, external_country_code, external_country_name, location,
             location_precision, status, active
         ) VALUES (
             $1, $2, $3, $4, $5, $6, $7, $8, $9,
             ST_SetSRID(ST_MakePoint($10, $11), 4326)::geography,
             $12, $13, $14
         ) RETURNING id",
    )
    .bind(source_key)
    .bind(external_id)
    .bind(name)
    .bind(city_id)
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
    normalized_name: &str,
    route_type: &str,
    status: &str,
    cross_border: bool,
    owners: &[&str],
    length_km: Option<f64>,
    capacity_gbps: Option<f64>,
    fiber_pairs: Option<i16>,
    rfs_year: Option<i16>,
    confidence: &str,
    active: bool,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             cross_border, owners, length_km, capacity_gbps, fiber_pairs,
             rfs_year, confidence, active
         ) VALUES (
             $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14
         ) RETURNING id",
    )
    .bind(source_key)
    .bind(external_id)
    .bind(name)
    .bind(normalized_name)
    .bind(route_type)
    .bind(status)
    .bind(cross_border)
    .bind(
        owners
            .iter()
            .map(|owner| (*owner).to_string())
            .collect::<Vec<_>>(),
    )
    .bind(length_km)
    .bind(capacity_gbps)
    .bind(fiber_pairs)
    .bind(rfs_year)
    .bind(confidence)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert route")
}

#[allow(clippy::too_many_arguments)]
async fn insert_segment(
    pool: &PgPool,
    route_id: i64,
    source_key: &str,
    external_id: Option<&str>,
    from_city_id: Option<i64>,
    to_city_id: Option<i64>,
    from_landing_id: Option<i64>,
    to_landing_id: Option<i64>,
    from_country_code: &str,
    to_country_code: &str,
    geometry_kind: &str,
    is_approximate: bool,
    geom_wkt: &str,
    confidence: &str,
    active: bool,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_route_segments (
             route_id, source_key, external_id, from_city_id, to_city_id,
             from_landing_id, to_landing_id, from_country_code, to_country_code,
             geometry_kind, is_approximate, geom, confidence, active
         ) VALUES (
             $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11,
             ST_GeomFromText($12, 4326), $13, $14
         ) RETURNING id",
    )
    .bind(route_id)
    .bind(source_key)
    .bind(external_id)
    .bind(from_city_id)
    .bind(to_city_id)
    .bind(from_landing_id)
    .bind(to_landing_id)
    .bind(from_country_code)
    .bind(to_country_code)
    .bind(geometry_kind)
    .bind(is_approximate)
    .bind(geom_wkt)
    .bind(confidence)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert segment")
}

async fn insert_route_landing(
    pool: &PgPool,
    route_id: i64,
    landing_id: i64,
    source_key: &str,
    sequence: i16,
    active: bool,
) {
    sqlx::query(
        "INSERT INTO network_route_landings (
             route_id, landing_id, source_key, sequence, active
         ) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(route_id)
    .bind(landing_id)
    .bind(source_key)
    .bind(sequence)
    .bind(active)
    .execute(pool)
    .await
    .expect("insert route landing");
}

pub async fn seed(pool: &PgPool) -> Fixture {
    insert_pending_source(pool).await;

    let pl_city = insert_city(
        pool,
        "PL",
        "pl:warszawa",
        "Warszawa",
        "warszawa",
        21.0122,
        52.2297,
        "GEONAMES",
        "pl-1",
        true,
    )
    .await;
    let de_city = insert_city(
        pool,
        "DE",
        "de:berlin",
        "Berlin",
        "berlin",
        13.4050,
        52.5200,
        "GEONAMES",
        "de-1",
        true,
    )
    .await;
    let inactive_city = insert_city(
        pool,
        "PL",
        "pl:krakow",
        "Kraków",
        "krakow",
        19.9445,
        50.0647,
        "GEONAMES",
        "pl-inactive",
        false,
    )
    .await;
    let pending_city = insert_city(
        pool,
        "PL",
        "pl:pending",
        "Pendingowo",
        "pendingowo",
        20.0,
        51.0,
        "OPEN_FIBRE_DATA",
        "pl-ofds",
        true,
    )
    .await;

    let pl_landing = insert_landing(
        pool,
        "OSM",
        "osm:landing:pl",
        "Warszawa Landing",
        Some(pl_city),
        Some("Warszawa"),
        Some("PL"),
        "EUROPE",
        None,
        None,
        Some((21.02, 52.23)),
        "EXACT_PUBLIC",
        "ACTIVE",
        true,
    )
    .await;
    let de_landing = insert_landing(
        pool,
        "EMODNET_HA",
        "emodnet:landing:de",
        "Berlin Landing",
        Some(de_city),
        Some("Berlin"),
        Some("DE"),
        "EUROPE",
        None,
        None,
        Some((13.4, 52.5)),
        "APPROXIMATE",
        "PLANNED",
        true,
    )
    .await;
    let no_location_landing = insert_landing(
        pool,
        "EMODNET_HA",
        "emodnet:landing:gdynia",
        "Gdynia Unknown Landing",
        None,
        None,
        Some("PL"),
        "EUROPE",
        None,
        None,
        None,
        "UNKNOWN",
        "ACTIVE",
        true,
    )
    .await;
    let external_landing = insert_landing(
        pool,
        "EMODNET_HA",
        "emodnet:landing:us",
        "External Landing US",
        None,
        None,
        None,
        "EXTERNAL",
        Some("US"),
        Some("United States"),
        Some((-70.0, 40.0)),
        "APPROXIMATE",
        "ACTIVE",
        true,
    )
    .await;
    let pending_landing = insert_landing(
        pool,
        "TEST_PENDING",
        "pending:landing:1",
        "Pending Landing",
        Some(pl_city),
        Some("Warszawa"),
        Some("PL"),
        "EUROPE",
        None,
        None,
        Some((21.05, 52.25)),
        "EXACT_PUBLIC",
        "ACTIVE",
        true,
    )
    .await;
    let inactive_landing = insert_landing(
        pool,
        "OSM",
        "osm:landing:inactive",
        "Inactive Landing",
        None,
        None,
        Some("PL"),
        "EUROPE",
        None,
        None,
        Some((21.1, 52.3)),
        "APPROXIMATE",
        "ACTIVE",
        false,
    )
    .await;

    let route_a = insert_route(
        pool,
        "OSM",
        "osm:route:1",
        "Alpha Fiber",
        "alpha fiber",
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        true,
        &["Operator A", "Operator B"],
        Some(120.5),
        Some(400.0),
        Some(12),
        Some(2020),
        "HIGH",
        true,
    )
    .await;
    let route_b = insert_route(
        pool,
        "EMODNET_HA",
        "emodnet:route:2",
        "Beta Cable",
        "beta cable",
        "SUBMARINE_CABLE",
        "PLANNED",
        true,
        &["Operator B"],
        None,
        None,
        None,
        Some(2024),
        "MEDIUM",
        true,
    )
    .await;
    let route_c = insert_route(
        pool,
        "OPEN_FIBRE_DATA",
        "ofds:route:3",
        "Pending Route",
        "pending route",
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        false,
        &["Pending Operator"],
        Some(999.0),
        None,
        None,
        Some(2025),
        "LOW",
        true,
    )
    .await;
    let route_d = insert_route(
        pool,
        "OSM",
        "osm:route:4",
        "Inactive Route",
        "inactive route",
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        false,
        &[],
        Some(10.0),
        None,
        None,
        Some(2021),
        "LOW",
        false,
    )
    .await;
    let route_e = insert_route(
        pool,
        "WIKIDATA",
        "wikidata:route:5",
        "Delta Metadata Route",
        "delta metadata route",
        "TERRESTRIAL_FIBER",
        "UNKNOWN",
        false,
        &[],
        None,
        None,
        None,
        None,
        "UNKNOWN",
        true,
    )
    .await;

    let seg_exact = insert_segment(
        pool,
        route_a,
        "OSM",
        Some("osm:seg:1"),
        Some(pl_city),
        Some(de_city),
        None,
        None,
        "PL",
        "DE",
        "SOURCE_GEOMETRY",
        false,
        "LINESTRING(21.0122 52.2297, 13.405 52.52)",
        "HIGH",
        true,
    )
    .await;
    let seg_approx = insert_segment(
        pool,
        route_b,
        "EMODNET_HA",
        Some("emodnet:seg:2"),
        None,
        Some(de_city),
        Some(pl_landing),
        None,
        "PL",
        "DE",
        "CURVED_APPROX",
        true,
        "LINESTRING(21.02 52.23, 13.405 52.52)",
        "MEDIUM",
        true,
    )
    .await;
    let seg_pending = insert_segment(
        pool,
        route_c,
        "OPEN_FIBRE_DATA",
        Some("ofds:seg:3"),
        Some(pl_city),
        Some(de_city),
        None,
        None,
        "PL",
        "DE",
        "STRAIGHT_APPROX",
        true,
        "LINESTRING(21.0122 52.2297, 13.405 52.52)",
        "LOW",
        true,
    )
    .await;
    let seg_inactive = insert_segment(
        pool,
        route_a,
        "OSM",
        Some("osm:seg:4"),
        Some(de_city),
        Some(pl_city),
        None,
        None,
        "DE",
        "PL",
        "STRAIGHT_APPROX",
        true,
        "LINESTRING(13.405 52.52, 21.0122 52.2297)",
        "LOW",
        false,
    )
    .await;

    insert_route_landing(pool, route_a, pl_landing, "OSM", 1, true).await;
    insert_route_landing(pool, route_a, de_landing, "OSM", 2, true).await;
    insert_route_landing(pool, route_a, pending_landing, "OSM", 3, true).await;
    insert_route_landing(pool, route_a, inactive_landing, "OSM", 4, true).await;
    insert_route_landing(pool, route_b, pl_landing, "EMODNET_HA", 1, true).await;
    insert_route_landing(pool, route_b, no_location_landing, "EMODNET_HA", 2, true).await;
    insert_route_landing(pool, route_e, pl_landing, "WIKIDATA", 1, true).await;

    Fixture {
        pl_city,
        de_city,
        inactive_city,
        pending_city,
        pl_landing,
        de_landing,
        no_location_landing,
        external_landing,
        pending_landing,
        inactive_landing,
        route_a,
        route_b,
        route_c,
        route_d,
        route_e,
        seg_exact,
        seg_approx,
        seg_pending,
        seg_inactive,
    }
}

pub async fn logged_in(
    pool: &PgPool,
    ip: &str,
    username: &str,
    password: &str,
) -> (api_server::AppState, Router, CookieJar) {
    let state = state(pool.clone());
    let app = api_server::app(state.clone());
    let (jar, _) = login_as_admin(&state.db, &state, &app, ip, username, password).await;
    (state, app, jar)
}
