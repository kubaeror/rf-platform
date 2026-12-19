//! Shared fixtures and HTTP helpers for the Wave 6 network API tests.
//!
//! The seed inserts two GeoNames cities (PL/DE), an inactive city, a pending
//! TEST_PENDING source/city, OSM and GISCO boundaries, OSM and PeeringDB
//! facilities/IXPs/operators, facility/IXP relations, declared capacity
//! members, and source freshness. Every fixture row is inserted with SQL; no
//! worker or upstream network is used.

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::Value;
use sqlx::PgPool;

use api_server::app;

use super::{CookieJar, body_json, login_as_admin, request, send, state};

pub const SOURCES: &str = "/api/infra/v1/network/sources";
pub const CITIES: &str = "/api/infra/v1/network/cities";
pub const FACILITIES: &str = "/api/infra/v1/network/facilities";
pub const IXPS: &str = "/api/infra/v1/network/ixps";
pub const OPERATORS: &str = "/api/infra/v1/network/operators";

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

pub fn assert_no_forbidden_keys(body: &Value) {
    let serialized = serde_json::to_string(body).expect("serialize body");
    for key in [
        "email",
        "phone",
        "notes",
        "raw",
        "ipaddr4",
        "ipaddr6",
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

#[allow(dead_code)]
pub struct Fixture {
    pub pl_city: i64,
    pub de_city: i64,
    pub inactive_city: i64,
    pub pending_city: i64,
}

async fn insert_source_pending(pool: &PgPool) {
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
         )",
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
    population: i32,
    timezone: &str,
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
             $7, 2021, $8, $9, $10, $11
         ) RETURNING id",
    )
    .bind(country)
    .bind(city_key)
    .bind(name)
    .bind(normalized)
    .bind(lon)
    .bind(lat)
    .bind(population)
    .bind(timezone)
    .bind(source_key)
    .bind(external_id)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert city")
}

#[allow(clippy::too_many_arguments)]
async fn insert_boundary(
    pool: &PgPool,
    city_id: i64,
    source_key: &str,
    external_id: &str,
    boundary_type: &str,
    name: &str,
    country: &str,
    admin_code: Option<&str>,
    nuts_code: Option<&str>,
    lau_code: Option<&str>,
    teryt_code: Option<&str>,
    population: i32,
    area_km2: f64,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_city_boundaries (
             city_id, source_key, external_id, boundary_type, name, country_code,
             admin_code, nuts_code, lau_code, teryt_code, population, area_km2,
             geom, active
         ) VALUES (
             $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12,
             ST_GeomFromText(
                 'MULTIPOLYGON(((20.8 52.0, 21.3 52.0, 21.3 52.4, 20.8 52.4, 20.8 52.0)))',
                 4326
             ),
             true
         ) RETURNING id",
    )
    .bind(city_id)
    .bind(source_key)
    .bind(external_id)
    .bind(boundary_type)
    .bind(name)
    .bind(country)
    .bind(admin_code)
    .bind(nuts_code)
    .bind(lau_code)
    .bind(teryt_code)
    .bind(population)
    .bind(area_km2)
    .fetch_one(pool)
    .await
    .expect("insert boundary")
}

#[allow(clippy::too_many_arguments)]
async fn insert_operator(
    pool: &PgPool,
    source_key: &str,
    external_id: &str,
    name: &str,
    normalized: &str,
    asn: Option<i64>,
    operator_type: &str,
    country: &str,
    info_traffic: Option<&str>,
    info_scope: Option<&str>,
    info_types: Vec<&str>,
    info_prefixes4: Option<i32>,
    info_prefixes6: Option<i32>,
    active: bool,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_operators (
             source_key, external_id, name, normalized_name, asn, operator_type,
             country_code, info_traffic, info_scope, info_types,
             info_prefixes4, info_prefixes6, active
         ) VALUES (
             $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13
         ) RETURNING id",
    )
    .bind(source_key)
    .bind(external_id)
    .bind(name)
    .bind(normalized)
    .bind(asn)
    .bind(operator_type)
    .bind(country)
    .bind(info_traffic)
    .bind(info_scope)
    .bind(
        info_types
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>(),
    )
    .bind(info_prefixes4)
    .bind(info_prefixes6)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert operator")
}

#[allow(clippy::too_many_arguments)]
async fn insert_facility(
    pool: &PgPool,
    source_key: &str,
    external_id: &str,
    name: &str,
    operator_id: Option<i64>,
    city_id: i64,
    city_name: &str,
    country: &str,
    facility_type: &str,
    point: Option<(f64, f64)>,
    location_precision: &str,
    status: &str,
    net_count: Option<i32>,
    ix_count: Option<i32>,
    carrier_count: Option<i32>,
) -> i64 {
    let (lon, lat) = match point {
        Some((lon, lat)) => (Some(lon), Some(lat)),
        None => (None, None),
    };
    sqlx::query_scalar(
        "INSERT INTO network_facilities (
             source_key, external_id, name, operator_id, city_id, city_name,
             country_code, facility_type, location, location_precision, status,
             net_count, ix_count, carrier_count, active
         ) VALUES (
             $1, $2, $3, $4, $5, $6, $7, $8,
             ST_SetSRID(ST_MakePoint($9, $10), 4326)::geography,
             $11, $12, $13, $14, $15, true
         ) RETURNING id",
    )
    .bind(source_key)
    .bind(external_id)
    .bind(name)
    .bind(operator_id)
    .bind(city_id)
    .bind(city_name)
    .bind(country)
    .bind(facility_type)
    .bind(lon)
    .bind(lat)
    .bind(location_precision)
    .bind(status)
    .bind(net_count)
    .bind(ix_count)
    .bind(carrier_count)
    .fetch_one(pool)
    .await
    .expect("insert facility")
}

#[allow(clippy::too_many_arguments)]
async fn insert_ixp(
    pool: &PgPool,
    source_key: &str,
    external_id: &str,
    name: &str,
    operator_id: Option<i64>,
    city_id: i64,
    city_name: &str,
    country: &str,
    status: &str,
    net_count: i32,
    fac_count: i32,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_ixps (
             source_key, external_id, name, operator_id, city_id, city_name,
             country_code, location, location_precision, status,
             net_count, fac_count, active
         ) VALUES (
             $1, $2, $3, $4, $5, $6, $7, NULL, 'UNKNOWN', $8, $9, $10, true
         ) RETURNING id",
    )
    .bind(source_key)
    .bind(external_id)
    .bind(name)
    .bind(operator_id)
    .bind(city_id)
    .bind(city_name)
    .bind(country)
    .bind(status)
    .bind(net_count)
    .bind(fac_count)
    .fetch_one(pool)
    .await
    .expect("insert IXP")
}

pub async fn seed(pool: &PgPool) -> Fixture {
    insert_source_pending(pool).await;

    let pl_city = insert_city(
        pool,
        "PL",
        "pl:warszawa",
        "Warszawa",
        "warszawa",
        21.0122,
        52.2297,
        1_790_651,
        "Europe/Warsaw",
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
        3_645_000,
        "Europe/Berlin",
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
        800_000,
        "Europe/Warsaw",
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
        100_000,
        "Europe/Warsaw",
        "TEST_PENDING",
        "pending-1",
        true,
    )
    .await;

    insert_boundary(
        pool,
        pl_city,
        "OSM",
        "osm-boundary-1",
        "ADMIN",
        "Warszawa OSM",
        "PL",
        Some("PL-MZ"),
        Some("PL91"),
        Some("PL911"),
        Some("1465011"),
        3_200_000,
        517.20,
    )
    .await;
    insert_boundary(
        pool,
        pl_city,
        "EUROSTAT_GISCO",
        "gisco-boundary-1",
        "URBAN_AREA",
        "Warszawa GISCO",
        "PL",
        None,
        Some("PL91"),
        Some("PL911"),
        Some("1465011"),
        1_790_651,
        517.03,
    )
    .await;
    insert_boundary(
        pool,
        pl_city,
        "TEST_PENDING",
        "pending-boundary-1",
        "METRO",
        "Pending Boundary",
        "PL",
        None,
        None,
        None,
        None,
        90_000,
        100.0,
    )
    .await;

    let osm_operator = insert_operator(
        pool,
        "OSM",
        "osm:op:1",
        "OSM Operator",
        "osm operator",
        Some(65001),
        "ISP",
        "PL",
        None,
        None,
        vec![],
        None,
        None,
        true,
    )
    .await;
    let net_operator = insert_operator(
        pool,
        "PEERINGDB",
        "net:64500",
        "Test Network",
        "test network",
        Some(64_500),
        "NETWORK",
        "PL",
        Some("1-5Gbps"),
        Some("Europe"),
        vec!["NSP", "Content"],
        Some(100),
        Some(20),
        true,
    )
    .await;
    let org_operator = insert_operator(
        pool,
        "PEERINGDB",
        "org:10",
        "Test Org",
        "test org",
        None,
        "OTHER",
        "PL",
        None,
        None,
        vec![],
        None,
        None,
        true,
    )
    .await;
    let pending_operator = insert_operator(
        pool,
        "TEST_PENDING",
        "pending:op",
        "Pending Operator",
        "pending operator",
        None,
        "NETWORK",
        "PL",
        Some("20-50Gbps"),
        Some("Global"),
        vec!["NSP"],
        Some(10),
        Some(5),
        true,
    )
    .await;

    let osm_facility = insert_facility(
        pool,
        "OSM",
        "osm:fac:1",
        "OSM Facility Alpha",
        Some(osm_operator),
        pl_city,
        "Warszawa",
        "PL",
        "DATACENTER",
        Some((21.02, 52.23)),
        "EXACT_PUBLIC",
        "ACTIVE",
        Some(3),
        Some(1),
        Some(2),
    )
    .await;
    let peeringdb_facility = insert_facility(
        pool,
        "PEERINGDB",
        "fac:1",
        "PeeringDB Facility Beta",
        Some(org_operator),
        pl_city,
        "Warszawa",
        "PL",
        "COLOCATION",
        Some((21.05, 52.24)),
        "EXACT_PUBLIC",
        "ACTIVE",
        Some(5),
        Some(2),
        Some(1),
    )
    .await;
    insert_facility(
        pool,
        "OSM",
        "osm:fac:2",
        "No Location Facility",
        None,
        de_city,
        "Berlin",
        "DE",
        "OTHER",
        None,
        "UNKNOWN",
        "PLANNED",
        None,
        None,
        None,
    )
    .await;
    insert_facility(
        pool,
        "TEST_PENDING",
        "pending:fac",
        "Pending Facility",
        Some(pending_operator),
        pl_city,
        "Warszawa",
        "PL",
        "OTHER",
        None,
        "UNKNOWN",
        "ACTIVE",
        None,
        None,
        None,
    )
    .await;

    insert_ixp(
        pool,
        "OSM",
        "osm:ix:1",
        "OSM IXP Alpha",
        Some(osm_operator),
        pl_city,
        "Warszawa",
        "PL",
        "ACTIVE",
        4,
        2,
    )
    .await;
    let peeringdb_ixp = insert_ixp(
        pool,
        "PEERINGDB",
        "ix:1",
        "PeeringDB IXP Beta",
        Some(org_operator),
        pl_city,
        "Warszawa",
        "PL",
        "ACTIVE",
        12,
        3,
    )
    .await;
    insert_ixp(
        pool,
        "TEST_PENDING",
        "pending:ix",
        "Pending IXP",
        Some(pending_operator),
        pl_city,
        "Warszawa",
        "PL",
        "ACTIVE",
        1,
        1,
    )
    .await;

    sqlx::query(
        "INSERT INTO network_facility_operators (
             facility_id, operator_id, role, source_key, active
         ) VALUES
             ($1, $2, 'NETWORK', 'PEERINGDB', true),
             ($3, $4, 'CARRIER', 'TEST_PENDING', true)",
    )
    .bind(peeringdb_facility)
    .bind(net_operator)
    .bind(osm_facility)
    .bind(pending_operator)
    .execute(pool)
    .await
    .expect("insert facility operators");

    sqlx::query(
        "INSERT INTO network_ixp_facilities (ixp_id, facility_id, source_key, active)
         VALUES ($1, $2, 'PEERINGDB', true)",
    )
    .bind(peeringdb_ixp)
    .bind(peeringdb_facility)
    .execute(pool)
    .await
    .expect("insert IXP facility");

    sqlx::query(
        "INSERT INTO network_ixp_members (
             ixp_id, operator_id, source_key, port_count, operational_port_count,
             rs_peer_port_count, declared_speed_mbps, operational_speed_mbps, active
         ) VALUES
             ($1, $2, 'PEERINGDB', 2, 1, 1, 140000, 100000, true),
             ($1, $3, 'PEERINGDB', 99, 9, 9, 999999, 111111, false),
             ($1, $4, 'TEST_PENDING', 30, 3, 3, 500000, 400000, true)",
    )
    .bind(peeringdb_ixp)
    .bind(net_operator)
    .bind(org_operator)
    .bind(pending_operator)
    .execute(pool)
    .await
    .expect("insert IXP members");

    // GEONAMES and OSM are fresh; PeeringDB is past its 2-day stale window.
    sqlx::query(
        "UPDATE source_freshness
         SET last_success_at = now() - interval '1 hour',
             last_attempt_at = now() - interval '1 hour',
             stale = false
         WHERE source_key IN ('GEONAMES', 'OSM')",
    )
    .execute(pool)
    .await
    .expect("freshness fresh");
    sqlx::query(
        "UPDATE source_freshness
         SET last_success_at = now() - interval '4 days',
             last_attempt_at = now() - interval '4 days',
             stale = false
         WHERE source_key = 'PEERINGDB'",
    )
    .execute(pool)
    .await
    .expect("freshness stale");

    Fixture {
        pl_city,
        de_city,
        inactive_city,
        pending_city,
    }
}

pub async fn logged_in(
    pool: &PgPool,
    ip: &str,
    username: &str,
    password: &str,
) -> (api_server::AppState, Router, CookieJar) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (jar, _) = login_as_admin(&state.db, &state, &app, ip, username, password).await;
    (state, app, jar)
}
