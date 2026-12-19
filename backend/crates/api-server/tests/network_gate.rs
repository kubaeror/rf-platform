//! Wave 6 network source-gate and access-control tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_gate -- --ignored`
//!
//! All fixtures are inserted directly through SQL; no upstream network is
//! contacted. The seed covers twoGeoNames cities (PL/DE), OSM/GISCO
//! boundaries, OSM and PeeringDB facilities/IXPs/operators, declared IXP port
//! capacity aggregates, and a temporary pending source whose rows must never
//! be returned.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};
use sqlx::PgPool;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_NETWORK: &str = "198.51.100.211";

const SOURCES: &str = "/api/infra/v1/network/sources";
const CITIES: &str = "/api/infra/v1/network/cities";
const FACILITIES: &str = "/api/infra/v1/network/facilities";
const IXPS: &str = "/api/infra/v1/network/ixps";
const OPERATORS: &str = "/api/infra/v1/network/operators";

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn get_json(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Value {
    let response = get(app, uri, jar, ip).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    body_json(response).await
}

async fn get_error(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> (StatusCode, Value) {
    let response = get(app, uri, jar, ip).await;
    let status = response.status();
    let body = body_json(response).await;
    (status, body)
}

fn approx(value: &Value, expected: f64) -> bool {
    value
        .as_f64()
        .is_some_and(|value| (value - expected).abs() < 1e-4)
}

fn ids(body: &Value) -> Vec<i64> {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_i64().expect("id"))
        .collect()
}

fn assert_no_forbidden_keys(body: &Value) {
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
struct Fixture {
    pl_city: i64,
    de_city: i64,
    inactive_city: i64,
    pending_city: i64,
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

async fn seed(pool: &PgPool) -> Fixture {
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

async fn logged_in(pool: &PgPool) -> (AppStateAlias, Router, CookieJar) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_NETWORK,
        "network-gate-admin",
        "network gate password",
    )
    .await;
    (state, app, jar)
}

type AppStateAlias = api_server::AppState;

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

fn item_names(body: &Value) -> Vec<String> {
    body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["name"].as_str().expect("name").to_string())
        .collect()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_endpoints_require_auth_reject_as_of_and_skip_csrf_for_get(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let anonymous = CookieJar::default();
    let unauthenticated = [
        SOURCES.to_string(),
        CITIES.to_string(),
        format!("{CITIES}/1"),
        FACILITIES.to_string(),
        IXPS.to_string(),
        OPERATORS.to_string(),
    ];
    for uri in &unauthenticated {
        let response = get(&app, uri, &anonymous, IP_NETWORK).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "unauthorized", "{uri}");
    }

    let (_state, app, jar) = logged_in(&pool).await;
    let fixtures = seed(&pool).await;

    // GET must not require a CSRF header and JSON responses are no-store.
    for uri in [
        SOURCES.to_string(),
        CITIES.to_string(),
        format!("{CITIES}/{}", fixtures.pl_city),
        FACILITIES.to_string(),
        IXPS.to_string(),
        OPERATORS.to_string(),
    ] {
        let response = get(&app, &uri, &jar, IP_NETWORK).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        assert_eq!(
            response
                .headers()
                .get("cache-control")
                .and_then(|value| value.to_str().ok()),
            Some("no-store"),
            "{uri}"
        );
        let body = body_json(response).await;
        assert_no_forbidden_keys(&body);
    }

    for uri in [
        format!("{SOURCES}?as_of=2026-01-01"),
        format!("{CITIES}?as_of=2026-01-01"),
        format!("{CITIES}/{}?as_of=2026-01-01", fixtures.pl_city),
        format!("{FACILITIES}?as_of=2026-01-01"),
        format!("{IXPS}?as_of=2026-01-01"),
        format!("{OPERATORS}?as_of=2026-01-01"),
    ] {
        let (status, error) = get_error(&app, &uri, &jar, IP_NETWORK).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
        assert_eq!(
            error["error"]["message"], "as_of is not supported for current data",
            "{uri}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_pending_source_and_rows_are_hidden_and_peeringdb_gate_zeroes_aggregates(
    pool: PgPool,
) {
    let (state, app, jar) = logged_in(&pool).await;
    let fixtures = seed(&pool).await;

    // Pending source is visible as catalog status in /sources, but all its rows
    // are source-gated out of every data endpoint and city counters.
    let sources = get_json(&app, SOURCES, &jar, IP_NETWORK).await;
    assert_no_forbidden_keys(&sources);
    let pending = sources["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .find(|source| source["key"] == "TEST_PENDING")
        .expect("TEST_PENDING catalog entry");
    assert_eq!(pending["enabled"], true);
    assert_eq!(pending["license_status"], "pending");
    assert_eq!(pending["data_available"], false);
    assert_eq!(pending["record_count"], 5);

    let cities = get_json(&app, CITIES, &jar, IP_NETWORK).await;
    assert_eq!(cities["total"], 2);
    assert!(!ids(&cities).contains(&fixtures.pending_city));
    let facilities = get_json(&app, FACILITIES, &jar, IP_NETWORK).await;
    assert_eq!(facilities["total"], 3);
    assert!(
        item_names(&facilities)
            .iter()
            .all(|name| !name.starts_with("Pending"))
    );
    let ixps = get_json(&app, IXPS, &jar, IP_NETWORK).await;
    assert_eq!(ixps["total"], 2);
    assert!(
        item_names(&ixps)
            .iter()
            .all(|name| !name.starts_with("Pending"))
    );
    let operators = get_json(&app, OPERATORS, &jar, IP_NETWORK).await;
    assert_eq!(operators["total"], 3);
    assert!(
        item_names(&operators)
            .iter()
            .all(|name| !name.starts_with("Pending"))
    );

    let pl = get_json(&app, &format!("{CITIES}?country=PL"), &jar, IP_NETWORK).await;
    let pl_item = &pl["items"][0];
    assert_eq!(pl_item["facility_count"], 2);
    assert_eq!(pl_item["ixp_count"], 2);
    assert_eq!(pl_item["operator_count"], 3);
    assert_eq!(pl_item["boundary_count"], 2);
    assert_eq!(pl_item["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(pl_item["declared_ixp_port_count"], 2);

    let pending_detail = get_error(
        &app,
        &format!("{CITIES}/{}", fixtures.pending_city),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(pending_detail.0, StatusCode::NOT_FOUND);

    // Disabling PEERINGDB removes its rows everywhere and zeroes all sums,
    // including the facility declared-capacity lateral over IXP facilities.
    set_source_gate(&state.db, "PEERINGDB", false, "approved").await;
    let gated_sources = get_json(&app, SOURCES, &jar, IP_NETWORK).await;
    let peeringdb = gated_sources["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .find(|source| source["key"] == "PEERINGDB")
        .expect("PEERINGDB source");
    assert_eq!(peeringdb["enabled"], false);
    assert_eq!(peeringdb["record_count"], 4);
    assert_eq!(peeringdb["data_available"], false);

    let gated_pl = get_json(&app, &format!("{CITIES}?country=PL"), &jar, IP_NETWORK).await;
    let gated_pl_item = &gated_pl["items"][0];
    assert_eq!(gated_pl_item["facility_count"], 1);
    assert_eq!(gated_pl_item["ixp_count"], 1);
    assert_eq!(gated_pl_item["operator_count"], 1);
    assert_eq!(gated_pl_item["boundary_count"], 2);
    assert_eq!(gated_pl_item["declared_ixp_speed_mbps"], 0);
    assert_eq!(gated_pl_item["declared_ixp_port_count"], 0);
    assert_eq!(
        gated_pl_item["sources"],
        json!(["EUROSTAT_GISCO", "GEONAMES", "OSM"])
    );

    let gated_facilities = get_json(&app, FACILITIES, &jar, IP_NETWORK).await;
    assert_eq!(gated_facilities["total"], 2);
    assert!(
        item_names(&gated_facilities)
            .iter()
            .all(|name| !name.contains("PeeringDB"))
    );
    for item in gated_facilities["items"].as_array().expect("items") {
        assert_eq!(item["declared_ixp_speed_mbps"], 0);
        assert_eq!(item["operational_ixp_speed_mbps"], 0);
        assert_eq!(item["declared_ixp_port_count"], 0);
    }
    let gated_ixps = get_json(&app, IXPS, &jar, IP_NETWORK).await;
    assert_eq!(
        ids(&gated_ixps),
        vec![ixps["items"][0]["id"].as_i64().unwrap()]
    );
    assert_eq!(gated_ixps["items"][0]["declared_speed_mbps"], 0);
    assert_eq!(gated_ixps["items"][0]["operational_speed_mbps"], 0);
    assert_eq!(gated_ixps["items"][0]["declared_port_count"], 0);
    let gated_operators = get_json(&app, OPERATORS, &jar, IP_NETWORK).await;
    assert_eq!(gated_operators["total"], 1);
    assert_eq!(item_names(&gated_operators), vec!["OSM Operator"]);
    assert_eq!(gated_operators["items"][0]["declared_ixp_speed_mbps"], 0);
    assert_eq!(gated_operators["items"][0]["ixp_count"], 1);

    let detail = get_json(
        &app,
        &format!("{CITIES}/{}", fixtures.pl_city),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(
        detail["facilities"].as_array().expect("facilities").len(),
        1
    );
    assert_eq!(detail["ixps"].as_array().expect("ixps").len(), 1);
    assert_eq!(detail["operators"].as_array().expect("operators").len(), 1);
    assert_eq!(detail["city"]["declared_ixp_speed_mbps"], 0);
    assert_eq!(detail["city"]["declared_ixp_port_count"], 0);

    // A non-approved license status hides rows exactly like disabled.
    set_source_gate(&state.db, "PEERINGDB", true, "pending").await;
    let pending_facilities = get_json(&app, FACILITIES, &jar, IP_NETWORK).await;
    assert_eq!(pending_facilities["total"], 2);
    let pending_sources = get_json(&app, SOURCES, &jar, IP_NETWORK).await;
    let peeringdb_pending = pending_sources["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .find(|source| source["key"] == "PEERINGDB")
        .expect("PEERINGDB source");
    assert_eq!(peeringdb_pending["license_status"], "pending");
    assert_eq!(peeringdb_pending["data_available"], false);

    // Restoring approval brings the rows and declared aggregates back.
    set_source_gate(&state.db, "PEERINGDB", true, "approved").await;
    let restored = get_json(&app, FACILITIES, &jar, IP_NETWORK).await;
    assert_eq!(restored["total"], 3);
    assert_eq!(restored["items"][2]["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(restored["items"][2]["operational_ixp_speed_mbps"], 100_000);
    assert_eq!(restored["items"][2]["declared_ixp_port_count"], 2);
    let restored_operators = get_json(&app, OPERATORS, &jar, IP_NETWORK).await;
    assert_eq!(
        restored_operators["items"][1]["declared_ixp_speed_mbps"],
        140_000
    );

    // Disabling OSM hides OSM boundaries/facilities/IXP/operator too.
    set_source_gate(&state.db, "OSM", false, "approved").await;
    let osm_off_detail = get_json(
        &app,
        &format!("{CITIES}/{}", fixtures.pl_city),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(
        osm_off_detail["boundaries"]
            .as_array()
            .expect("boundaries")
            .len(),
        1
    );
    assert_eq!(
        osm_off_detail["boundaries"][0]["source_key"],
        "EUROSTAT_GISCO"
    );
    assert_eq!(
        osm_off_detail["facilities"]
            .as_array()
            .expect("facilities")
            .len(),
        1
    );
    assert_eq!(osm_off_detail["ixps"].as_array().expect("ixps").len(), 1);
    assert_eq!(
        osm_off_detail["operators"]
            .as_array()
            .expect("operators")
            .len(),
        2
    );
    assert_eq!(
        osm_off_detail["city"]["sources"],
        json!(["EUROSTAT_GISCO", "GEONAMES", "PEERINGDB"])
    );
    let osm_off_sources = get_json(&app, SOURCES, &jar, IP_NETWORK).await;
    let osm_source = osm_off_sources["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .find(|source| source["key"] == "OSM")
        .expect("OSM source");
    assert_eq!(osm_source["enabled"], false);
    assert_eq!(osm_source["data_available"], false);
    set_source_gate(&state.db, "OSM", true, "approved").await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_city_source_gate_removes_city_derived_ixp_location(pool: PgPool) {
    let (state, app, jar) = logged_in(&pool).await;
    let fixtures = seed(&pool).await;

    let baseline = get_json(&app, IXPS, &jar, IP_NETWORK).await;
    assert_eq!(baseline["total"], 2);
    for item in baseline["items"].as_array().expect("items") {
        assert_eq!(item["location_precision"], "CITY");
        assert!(approx(&item["lat"], 52.2297));
        assert!(approx(&item["lon"], 21.0122));
    }

    // With GEONAMES disabled, cities disappear and PEERINGDB/OSM IXPs with
    // location=NULL must not inherit the city location or CITY precision.
    set_source_gate(&state.db, "GEONAMES", false, "approved").await;
    let cities = get_json(&app, CITIES, &jar, IP_NETWORK).await;
    assert_eq!(cities["total"], 0);
    let detail = get_error(
        &app,
        &format!("{CITIES}/{}", fixtures.pl_city),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(detail.0, StatusCode::NOT_FOUND);
    assert_eq!(detail.1["error"]["code"], "not_found");

    let ixps = get_json(&app, IXPS, &jar, IP_NETWORK).await;
    assert_eq!(ixps["total"], 2);
    for item in ixps["items"].as_array().expect("items") {
        assert_eq!(item["lat"], Value::Null);
        assert_eq!(item["lon"], Value::Null);
        assert_eq!(
            item["location_precision"], "UNKNOWN",
            "stored IXP precision is used when city location is gated"
        );
    }
    let bbox = get_json(
        &app,
        &format!("{IXPS}?bbox=20.5,51.8,21.5,52.6"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(bbox["total"], 0, "hidden city cannot supply bbox location");

    let sources = get_json(&app, SOURCES, &jar, IP_NETWORK).await;
    let geonames = sources["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .find(|source| source["key"] == "GEONAMES")
        .expect("GEONAMES source");
    assert_eq!(geonames["enabled"], false);
    assert_eq!(geonames["data_available"], false);

    // Pending city source behaves the same.
    set_source_gate(&state.db, "GEONAMES", true, "pending").await;
    let pending_cities = get_json(&app, CITIES, &jar, IP_NETWORK).await;
    assert_eq!(pending_cities["total"], 0);
    let pending_ixps = get_json(&app, IXPS, &jar, IP_NETWORK).await;
    for item in pending_ixps["items"].as_array().expect("items") {
        assert_eq!(item["lat"], Value::Null);
        assert_eq!(item["location_precision"], "UNKNOWN");
    }

    set_source_gate(&state.db, "GEONAMES", true, "approved").await;
    let restored_cities = get_json(&app, CITIES, &jar, IP_NETWORK).await;
    assert_eq!(restored_cities["total"], 2);
    let restored_ixps = get_json(&app, IXPS, &jar, IP_NETWORK).await;
    for item in restored_ixps["items"].as_array().expect("items") {
        assert_eq!(item["location_precision"], "CITY");
        assert!(approx(&item["lat"], 52.2297));
    }
}
