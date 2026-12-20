//! Shared fixtures and HTTP helpers for the network admin curation, export,
//! curation-application, and network favorites tests.
//!
//! All rows are seeded with SQL against the migrated PostGIS schema. No worker
//! or upstream network is used, and every fixture row uses only public,
//! allowlisted fields.

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use api_server::app;

use super::{CookieJar, body_json, login_as_admin, login_ok, request, seed_user, send, state};

pub const APPROX_CITY_IDS: &str = "approximate city";
pub const FORBIDDEN_EXPORT_KEYS: [&str; 12] = [
    "raw",
    "email",
    "phone",
    "contact",
    "contact_email",
    "contact_phone",
    "address",
    "postcode",
    "postal_code",
    "ipaddr4",
    "ipaddr6",
    "uuid",
];

pub fn assert_no_forbidden_keys(body: &Value) {
    let serialized = serde_json::to_string(body).expect("serialize body");
    for key in FORBIDDEN_EXPORT_KEYS {
        let needle = format!("\"{key}\"");
        assert!(
            !serialized.contains(&needle),
            "forbidden key {key} leaked: {serialized}"
        );
    }
    for key in [
        "consent_reference",
        "consent_date",
        "privacy_review",
        "api_key_env",
        "secret",
        "password",
        "token",
    ] {
        let needle = format!("\"{key}\"");
        assert!(
            !serialized.contains(&needle),
            "forbidden key {key} leaked: {serialized}"
        );
    }
}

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

pub async fn logged_in(
    pool: &PgPool,
    ip: &str,
    username: &str,
    password: &str,
) -> (api_server::AppState, Router, CookieJar) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (jar, _) = login_as_admin(pool, &state, &app, ip, username, password).await;
    (state, app, jar)
}

pub async fn logged_in_user(
    pool: &PgPool,
    ip: &str,
    username: &str,
    password: &str,
) -> (api_server::AppState, Router, CookieJar, Uuid) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let id = seed_user(pool, username, password, api_server::Role::User, true).await;
    let mut jar = CookieJar::default();
    let response = login_ok(&state, &app, &mut jar, ip, username, password).await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "user login failed: {}",
        super::body_text(response).await
    );
    (state, app, jar, id)
}

pub struct Fixture {
    pub pl_city: i64,
    pub de_city: i64,
    pub dup_city: i64,
    pub facility_a: i64,
    pub facility_b: i64,
    pub facility_target: i64,
    pub route_a: i64,
    pub route_b: i64,
    pub route_target: i64,
    pub landing_a: i64,
    pub landing_target: i64,
    pub ixp_a: i64,
    pub ixp_target: i64,
    pub operator_a: i64,
    pub operator_target: i64,
    pub asn_a: i64,
    pub asn_target: i64,
    pub seg_a: i64,
    pub seg_b: i64,
    pub seg_target: i64,
    pub coverage_unit: i64,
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
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_cities (
             country_code, city_key, name, normalized_name, location,
             population, population_year, timezone, source_key, external_id, active
         ) VALUES (
             $1, $2, $3, $4,
             ST_SetSRID(ST_MakePoint($5, $6), 4326)::geography,
             500000, 2021, 'Europe/Warsaw', $7, $8, true
         ) RETURNING id",
    )
    .bind(country)
    .bind(city_key)
    .bind(name)
    .bind(normalized)
    .bind(lon)
    .bind(lat)
    .bind(source_key)
    .bind(city_key)
    .fetch_one(pool)
    .await
    .expect("insert city")
}

#[allow(clippy::too_many_arguments)]
async fn insert_facility(
    pool: &PgPool,
    external_id: &str,
    name: &str,
    city_id: Option<i64>,
    city_name: Option<&str>,
    country: &str,
    lon: f64,
    lat: f64,
    source_key: &str,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_facilities (
             source_key, external_id, name, city_id, city_name, country_code,
             facility_type, location, location_precision, status, net_count,
             ix_count, carrier_count, active
         ) VALUES (
             $1, $2, $3, $4, $5, $6, 'DATACENTER',
             ST_SetSRID(ST_MakePoint($7, $8), 4326)::geography,
             'EXACT_PUBLIC', 'ACTIVE', 2, 1, 3, true
         ) RETURNING id",
    )
    .bind(source_key)
    .bind(external_id)
    .bind(name)
    .bind(city_id)
    .bind(city_name)
    .bind(country)
    .bind(lon)
    .bind(lat)
    .fetch_one(pool)
    .await
    .expect("insert facility")
}

async fn insert_route(
    pool: &PgPool,
    external_id: &str,
    name: &str,
    normalized: &str,
    route_type: &str,
    owners: &[&str],
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             cross_border, owners, length_km, capacity_gbps, fiber_pairs,
             rfs_year, confidence, active
         ) VALUES (
             'OSM', $1, $2, $3, $4, 'ACTIVE', true, $5, 120.50, 400.00, 24,
             2021, 'HIGH', true
         ) RETURNING id",
    )
    .bind(external_id)
    .bind(name)
    .bind(normalized)
    .bind(route_type)
    .bind(
        owners
            .iter()
            .map(|owner| (*owner).to_string())
            .collect::<Vec<_>>(),
    )
    .fetch_one(pool)
    .await
    .expect("insert route")
}

async fn insert_segment(
    pool: &PgPool,
    route_id: i64,
    external_id: &str,
    from_city: i64,
    to_city: i64,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_route_segments (
             route_id, source_key, external_id, from_city_id, to_city_id,
             from_country_code, to_country_code, geometry_kind, is_approximate,
             geom, confidence, active
         ) VALUES (
             $1, 'OSM', $2, $3, $4, 'PL', 'DE', 'SOURCE_GEOMETRY', false,
             ST_SetSRID(
                 ST_MakeLine(ST_MakePoint(21.0122, 52.2297), ST_MakePoint(13.4050, 52.5200)),
                 4326
             ), 'HIGH', true
         ) RETURNING id",
    )
    .bind(route_id)
    .bind(external_id)
    .bind(from_city)
    .bind(to_city)
    .fetch_one(pool)
    .await
    .expect("insert segment")
}

async fn insert_landing(
    pool: &PgPool,
    external_id: &str,
    name: &str,
    city_id: i64,
    city_name: &str,
    lon: f64,
    lat: f64,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_landing_points (
             source_key, external_id, name, city_id, city_name, country_code,
             scope, location, location_precision, status, active
         ) VALUES (
             'OSM', $1, $2, $3, $4, 'PL', 'EUROPE',
             ST_SetSRID(ST_MakePoint($5, $6), 4326)::geography,
             'EXACT_PUBLIC', 'ACTIVE', true
         ) RETURNING id",
    )
    .bind(external_id)
    .bind(name)
    .bind(city_id)
    .bind(city_name)
    .bind(lon)
    .bind(lat)
    .fetch_one(pool)
    .await
    .expect("insert landing")
}

async fn insert_ixp(
    pool: &PgPool,
    external_id: &str,
    name: &str,
    city_id: i64,
    city_name: &str,
    lon: f64,
    lat: f64,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_ixps (
             source_key, external_id, name, city_id, city_name, country_code,
             location, location_precision, status, net_count, fac_count, active
         ) VALUES (
             'PEERINGDB', $1, $2, $3, $4, 'PL',
             ST_SetSRID(ST_MakePoint($5, $6), 4326)::geography,
             'EXACT_PUBLIC', 'ACTIVE', 5, 2, true
         ) RETURNING id",
    )
    .bind(external_id)
    .bind(name)
    .bind(city_id)
    .bind(city_name)
    .bind(lon)
    .bind(lat)
    .fetch_one(pool)
    .await
    .expect("insert IXP")
}

async fn insert_operator(
    pool: &PgPool,
    external_id: &str,
    name: &str,
    normalized: &str,
    asn: Option<i64>,
    country: &str,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_operators (
             source_key, external_id, name, normalized_name, asn, operator_type,
             country_code, info_traffic, info_scope, info_types,
             info_prefixes4, active
         ) VALUES (
             'GEONAMES', $1, $2, $3, $4, 'NETWORK', $5, '100-1000Mbps',
             'Europe', ARRAY['NSP'], 10, true
         ) RETURNING id",
    )
    .bind(external_id)
    .bind(name)
    .bind(normalized)
    .bind(asn)
    .bind(country)
    .fetch_one(pool)
    .await
    .expect("insert operator")
}

async fn insert_asn(pool: &PgPool, asn: i64, name: &str, operator_id: Option<i64>) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_asns (
             asn, name, normalized_name, country_code, operator_id, source_key, active
         ) VALUES ($1, $2, lower($2), 'PL', $3, 'ROUTEVIEWS', true)
         RETURNING id",
    )
    .bind(asn)
    .bind(name)
    .bind(operator_id)
    .fetch_one(pool)
    .await
    .expect("insert ASN")
}

pub async fn seed(pool: &PgPool) -> Fixture {
    // Explicitly gate the seeded Wave 6/7 sources so tests do not depend on
    // defaults beyond the committed migration seeds.
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved', consent_required = false
         WHERE key IN ('GEONAMES', 'OSM', 'PEERINGDB', 'ROUTEVIEWS', 'ARCEP_COVERAGE')",
    )
    .execute(pool)
    .await
    .expect("enable fixture sources");

    let pl_city = insert_city(
        pool,
        "PL",
        "test:city:warsaw",
        "Warszawa",
        "warszawa",
        21.0122,
        52.2297,
        "GEONAMES",
    )
    .await;
    let de_city = insert_city(
        pool,
        "DE",
        "test:city:berlin",
        "Berlin",
        "berlin",
        13.4050,
        52.5200,
        "GEONAMES",
    )
    .await;
    let dup_city = insert_city(
        pool,
        "PL",
        "test:city:warszawa-dup",
        "Warszawa",
        "warszawa",
        21.0300,
        52.2350,
        "GEONAMES",
    )
    .await;

    let facility_a = insert_facility(
        pool,
        "test:fac:a",
        "Data Center One",
        Some(pl_city),
        Some("Warszawa"),
        "PL",
        21.0200,
        52.2300,
        "OSM",
    )
    .await;
    let facility_b = insert_facility(
        pool,
        "test:fac:b",
        "data center one",
        Some(pl_city),
        Some("Warszawa"),
        "PL",
        21.0205,
        52.2301,
        "OSM",
    )
    .await;
    let facility_target = insert_facility(
        pool,
        "test:fac:target",
        "Target Data Center",
        Some(pl_city),
        Some("Warszawa"),
        "PL",
        21.1000,
        52.2600,
        "OSM",
    )
    .await;

    let route_a = insert_route(
        pool,
        "test:route:a",
        "North Fiber, \"A\"",
        "north fiber a",
        "TERRESTRIAL_FIBER",
        &["Operator Alpha"],
    )
    .await;
    let route_b = insert_route(
        pool,
        "test:route:b",
        "North Fiber A",
        "north fiber a",
        "TERRESTRIAL_FIBER",
        &["Operator Beta"],
    )
    .await;
    let route_target = insert_route(
        pool,
        "test:route:target",
        "Target Fiber",
        "target fiber",
        "SUBMARINE_CABLE",
        &["Target Owner"],
    )
    .await;
    let seg_a = insert_segment(pool, route_a, "test:seg:a", pl_city, de_city).await;
    let seg_b = insert_segment(pool, route_b, "test:seg:b", pl_city, de_city).await;
    let seg_target = insert_segment(pool, route_target, "test:seg:target", pl_city, de_city).await;

    let landing_a = insert_landing(
        pool,
        "test:landing:a",
        "Landing Alpha",
        pl_city,
        "Warszawa",
        21.0250,
        52.2310,
    )
    .await;
    let landing_target = insert_landing(
        pool,
        "test:landing:target",
        "Landing Target",
        pl_city,
        "Warszawa",
        21.1500,
        52.2700,
    )
    .await;

    let ixp_a = insert_ixp(
        pool,
        "test:ixp:a",
        "IXP Alpha",
        pl_city,
        "Warszawa",
        21.0300,
        52.2300,
    )
    .await;
    let ixp_target = insert_ixp(
        pool,
        "test:ixp:target",
        "IXP Target",
        pl_city,
        "Warszawa",
        21.1600,
        52.2800,
    )
    .await;

    let operator_a = insert_operator(
        pool,
        "test:op:a",
        "Operator Alpha",
        "operator alpha",
        Some(64500),
        "PL",
    )
    .await;
    let operator_target = insert_operator(
        pool,
        "test:op:target",
        "Operator Target",
        "operator target",
        Some(64501),
        "PL",
    )
    .await;

    let asn_a = insert_asn(pool, 64500, "Operator Alpha ASN", Some(operator_a)).await;
    let asn_target = insert_asn(pool, 64501, "Operator Target ASN", Some(operator_target)).await;

    // ASN presence tile fixture: operator_a is a member of ixp_a.
    sqlx::query(
        "INSERT INTO network_ixp_members (
             ixp_id, operator_id, source_key, port_count,
             operational_port_count, declared_speed_mbps,
             operational_speed_mbps, active
         ) VALUES ($1, $2, 'PEERINGDB', 2, 2, 100000, 100000, true)",
    )
    .bind(ixp_a)
    .bind(operator_a)
    .execute(pool)
    .await
    .expect("insert IXP member");

    let coverage_unit: i64 = sqlx::query_scalar(
        "INSERT INTO network_coverage_units (
             source_key, country_code, unit_code, unit_name, level, geom, active
         ) VALUES (
             'ARCEP_COVERAGE', 'FR', 'test-unit-1', 'Test Unit One', 'LAU',
             ST_SetSRID(
                 ST_GeomFromText('MULTIPOLYGON(((2.0 48.0, 2.1 48.0, 2.1 48.1, 2.0 48.0)))'),
                 4326
             ),
             true
         ) RETURNING id",
    )
    .fetch_one(pool)
    .await
    .expect("insert coverage unit");

    sqlx::query(
        "INSERT INTO network_coverage_stats (
             unit_id, source_key, technology, metric, value, unit, period_date,
             geography_type, active
         ) VALUES
             ($1, 'ARCEP_COVERAGE', 'GIGABIT', 'COVERAGE_PCT', 75.5, 'percent', '2026-09-30', 'PREMISES', true),
             ($1, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 70.0, 'percent', '2026-09-30', 'PREMISES', true)",
    )
    .bind(coverage_unit)
    .execute(pool)
    .await
    .expect("insert coverage stats");

    Fixture {
        pl_city,
        de_city,
        dup_city,
        facility_a,
        facility_b,
        facility_target,
        route_a,
        route_b,
        route_target,
        landing_a,
        landing_target,
        ixp_a,
        ixp_target,
        operator_a,
        operator_target,
        asn_a,
        asn_target,
        seg_a,
        seg_b,
        seg_target,
        coverage_unit,
    }
}

pub async fn insert_rule(
    pool: &PgPool,
    action: &str,
    entity_type: &str,
    entity_id: Option<i64>,
    target_id: Option<i64>,
    conflict_key: Option<&str>,
    reason: &str,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_curation_rules (
             action, entity_type, entity_id, target_id, conflict_key, reason, active
         ) VALUES ($1, $2, $3, $4, $5, $6, true)
         RETURNING id",
    )
    .bind(action)
    .bind(entity_type)
    .bind(entity_id)
    .bind(target_id)
    .bind(conflict_key)
    .bind(reason)
    .fetch_one(pool)
    .await
    .expect("insert curation rule")
}

pub fn json_get<'a>(body: &'a Value, pointer: &str) -> &'a Value {
    body.pointer(pointer)
        .unwrap_or_else(|| panic!("missing JSON pointer {pointer}: {body}"))
}

pub fn json_body(value: Value) -> Value {
    value
}

pub fn payload(action: &str, entity_type: &str) -> Value {
    json!({
        "action": action,
        "entity_type": entity_type,
        "entity_id": 1,
        "reason": "test reason",
    })
}
