//! Wave 6 network read API tests (sources, cities, detail, facilities, IXPs,
//! operators).
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network -- --ignored`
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

const IP_NETWORK: &str = "198.51.100.210";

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
        "network-functional-admin",
        "network functional password",
    )
    .await;
    (state, app, jar)
}

type AppStateAlias = api_server::AppState;

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_sources_list_approved_and_pending_with_counts(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool).await;
    let _fixtures = seed(&pool).await;

    let body = get_json(&app, SOURCES, &jar, IP_NETWORK).await;
    assert_no_forbidden_keys(&body);
    assert!(body["generated_at"].as_str().is_some());

    let keys: Vec<&str> = body["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .map(|source| source["key"].as_str().expect("key"))
        .collect();
    assert_eq!(
        keys,
        vec![
            "EUROSTAT_GISCO",
            "GEONAMES",
            "GHSL_UCDB",
            "OSM",
            "PEERINGDB",
            "TEST_PENDING",
            "WIKIDATA"
        ]
    );

    let source = |key: &str| {
        body["sources"]
            .as_array()
            .expect("sources")
            .iter()
            .find(|source| source["key"] == key)
            .unwrap_or_else(|| panic!("missing source {key}: {body}"))
    };

    let gisco = source("EUROSTAT_GISCO");
    assert_eq!(gisco["category"], "NETWORK_INFRA");
    assert_eq!(gisco["enabled"], true);
    assert_eq!(gisco["license_status"], "approved");
    assert_eq!(gisco["consent_required"], false);
    assert_eq!(gisco["record_count"], 1);
    assert_eq!(gisco["data_available"], true);
    assert_eq!(gisco["data_freshness"], "YEARLY");
    assert!(gisco["license"].as_str().is_some());
    assert!(gisco["attribution"].as_str().is_some());
    assert!(gisco["terms_url"].as_str().is_some());

    let geonames = source("GEONAMES");
    assert_eq!(geonames["record_count"], 2);
    assert_eq!(geonames["data_available"], true);
    assert_eq!(geonames["stale"], false);
    assert!(geonames["last_success_at"].as_str().is_some());

    let osm = source("OSM");
    assert_eq!(osm["category"], "GEOSPATIAL");
    // one boundary, two facilities, one IXP, one operator
    assert_eq!(osm["record_count"], 5);
    assert_eq!(osm["data_available"], true);
    assert_eq!(osm["stale"], false);

    let peeringdb = source("PEERINGDB");
    // one facility, one IXP, two operators
    assert_eq!(peeringdb["record_count"], 4);
    assert_eq!(peeringdb["data_available"], true);
    assert_eq!(peeringdb["stale"], true);
    assert_eq!(
        peeringdb["license"],
        "PeeringDB Acceptable Use Policy (Internet research and analysis, non-commercial)"
    );

    let pending = source("TEST_PENDING");
    assert_eq!(pending["enabled"], true);
    assert_eq!(pending["license_status"], "pending");
    assert_eq!(pending["record_count"], 5);
    assert_eq!(pending["data_available"], false);
    assert_eq!(pending["stale"], true);

    let ghsl = source("GHSL_UCDB");
    assert_eq!(ghsl["record_count"], 0);
    assert_eq!(ghsl["data_available"], false);
    let wikidata = source("WIKIDATA");
    assert_eq!(wikidata["record_count"], 0);
    assert_eq!(wikidata["data_available"], false);

    let (status, error) = get_error(
        &app,
        &format!("{SOURCES}?as_of=2026-01-01"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        error["error"]["message"],
        "as_of is not supported for current data"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_cities_list_filters_pagination_and_validation(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool).await;
    let fixtures = seed(&pool).await;

    let body = get_json(&app, CITIES, &jar, IP_NETWORK).await;
    assert_no_forbidden_keys(&body);
    assert_eq!(body["total"], 2, "default Europe active gated cities");
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
    assert_eq!(ids(&body), vec![fixtures.de_city, fixtures.pl_city]);

    let pl = &body["items"][1];
    assert_eq!(pl["id"], fixtures.pl_city);
    assert_eq!(pl["city_key"], "pl:warszawa");
    assert_eq!(pl["name"], "Warszawa");
    assert_eq!(pl["country_code"], "PL");
    assert!(approx(&pl["lat"], 52.2297));
    assert!(approx(&pl["lon"], 21.0122));
    assert_eq!(pl["population"], 1_790_651);
    assert_eq!(pl["population_year"], 2021);
    assert_eq!(pl["timezone"], "Europe/Warsaw");
    assert_eq!(pl["facility_count"], 2);
    assert_eq!(pl["ixp_count"], 2);
    assert_eq!(pl["operator_count"], 3);
    assert_eq!(pl["boundary_count"], 2);
    assert_eq!(pl["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(pl["declared_ixp_port_count"], 2);
    assert_eq!(
        pl["sources"],
        json!(["EUROSTAT_GISCO", "GEONAMES", "OSM", "PEERINGDB"])
    );
    assert_eq!(pl["active"], true);

    let de = &body["items"][0];
    assert_eq!(de["id"], fixtures.de_city);
    assert_eq!(de["country_code"], "DE");
    assert_eq!(de["facility_count"], 1);
    assert_eq!(de["ixp_count"], 0);
    assert_eq!(de["operator_count"], 0);
    assert_eq!(de["boundary_count"], 0);
    assert_eq!(de["declared_ixp_speed_mbps"], 0);
    assert_eq!(de["declared_ixp_port_count"], 0);
    assert_eq!(de["sources"], json!(["GEONAMES", "OSM"]));

    let country_pl = get_json(&app, &format!("{CITIES}?country=PL"), &jar, IP_NETWORK).await;
    assert_eq!(ids(&country_pl), vec![fixtures.pl_city]);
    let country_lower = get_json(&app, &format!("{CITIES}?country=pl"), &jar, IP_NETWORK).await;
    assert_eq!(ids(&country_lower), vec![fixtures.pl_city]);

    let q = get_json(&app, &format!("{CITIES}?q=Warsz"), &jar, IP_NETWORK).await;
    assert_eq!(ids(&q), vec![fixtures.pl_city]);
    let q_escaped = get_json(&app, &format!("{CITIES}?q=%25"), &jar, IP_NETWORK).await;
    assert_eq!(q_escaped["total"], 0, "LIKE wildcards are escaped");

    let bbox = get_json(
        &app,
        &format!("{CITIES}?bbox=20.5,51.8,21.5,52.6"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(ids(&bbox), vec![fixtures.pl_city]);

    let has_ixps = get_json(&app, &format!("{CITIES}?has_ixps=true"), &jar, IP_NETWORK).await;
    assert_eq!(ids(&has_ixps), vec![fixtures.pl_city]);
    let no_ixps = get_json(&app, &format!("{CITIES}?has_ixps=false"), &jar, IP_NETWORK).await;
    assert_eq!(ids(&no_ixps), vec![fixtures.de_city]);
    let has_facilities = get_json(
        &app,
        &format!("{CITIES}?has_facilities=true"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(has_facilities["total"], 2);
    let no_facilities = get_json(
        &app,
        &format!("{CITIES}?has_facilities=false"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(no_facilities["total"], 0);

    let operator = get_json(
        &app,
        &format!("{CITIES}?operator=Test%20Network"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(ids(&operator), vec![fixtures.pl_city]);
    let osm_operator = get_json(
        &app,
        &format!("{CITIES}?operator=osm%20operator"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(ids(&osm_operator), vec![fixtures.pl_city]);

    let min_population = get_json(
        &app,
        &format!("{CITIES}?min_population=2000000"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(ids(&min_population), vec![fixtures.de_city]);
    let min_zero = get_json(
        &app,
        &format!("{CITIES}?min_population=0"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(min_zero["total"], 2);

    let traffic = get_json(
        &app,
        &format!("{CITIES}?traffic_class=1-5Gbps"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(ids(&traffic), vec![fixtures.pl_city]);
    let traffic_other = get_json(
        &app,
        &format!("{CITIES}?traffic_class=20-50Gbps"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(
        traffic_other["total"], 0,
        "pending operator is source-gated out"
    );

    let page = get_json(
        &app,
        &format!("{CITIES}?limit=1&offset=1"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(page["total"], 2);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(ids(&page), vec![fixtures.pl_city]);

    let clamped_low = get_json(&app, &format!("{CITIES}?limit=0"), &jar, IP_NETWORK).await;
    assert_eq!(clamped_low["limit"], 1);
    let clamped_high = get_json(&app, &format!("{CITIES}?limit=500"), &jar, IP_NETWORK).await;
    assert_eq!(clamped_high["limit"], 200);

    for uri in [
        format!("{CITIES}?country=POL"),
        format!("{CITIES}?country=P1"),
        format!("{CITIES}?bbox=1,2,3"),
        format!("{CITIES}?min_population=-1"),
        format!("{CITIES}?traffic_class=bogus"),
        format!("{CITIES}?offset=-1"),
        format!("{CITIES}?as_of=2026-01-01"),
    ] {
        let (status, error) = get_error(&app, &uri, &jar, IP_NETWORK).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
    }
    let (_, error) = get_error(
        &app,
        &format!("{CITIES}?traffic_class=bogus"),
        &jar,
        IP_NETWORK,
    )
    .await;
    let message = error["error"]["message"].as_str().expect("message");
    assert!(message.contains("1-5Gbps"), "{message}");
    let (_, as_of_error) = get_error(
        &app,
        &format!("{CITIES}?as_of=2026-01-01"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(
        as_of_error["error"]["message"],
        "as_of is not supported for current data"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_city_detail_lists_boundaries_network_objects_and_aggregates(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool).await;
    let fixtures = seed(&pool).await;

    let detail = get_json(
        &app,
        &format!("{CITIES}/{}", fixtures.pl_city),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_no_forbidden_keys(&detail);

    let city = &detail["city"];
    assert_eq!(city["id"], fixtures.pl_city);
    assert_eq!(city["facility_count"], 2);
    assert_eq!(city["ixp_count"], 2);
    assert_eq!(city["operator_count"], 3);
    assert_eq!(city["boundary_count"], 2);
    assert_eq!(city["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(city["declared_ixp_port_count"], 2);
    assert_eq!(
        detail["sources"],
        json!(["EUROSTAT_GISCO", "GEONAMES", "OSM", "PEERINGDB"])
    );

    let boundaries = detail["boundaries"].as_array().expect("boundaries");
    assert_eq!(boundaries.len(), 2);
    assert_eq!(boundaries[0]["name"], "Warszawa GISCO");
    assert_eq!(boundaries[1]["name"], "Warszawa OSM");
    let gisco = &boundaries[0];
    assert_eq!(gisco["boundary_type"], "URBAN_AREA");
    assert_eq!(gisco["country_code"], "PL");
    assert_eq!(gisco["nuts_code"], "PL91");
    assert_eq!(gisco["lau_code"], "PL911");
    assert_eq!(gisco["teryt_code"], "1465011");
    assert_eq!(gisco["population"], 1_790_651);
    assert!(approx(&gisco["area_km2"], 517.03));
    assert_eq!(gisco["source_key"], "EUROSTAT_GISCO");
    assert!(gisco["id"].as_i64().is_some());
    let osm_boundary = &boundaries[1];
    assert_eq!(osm_boundary["boundary_type"], "ADMIN");
    assert_eq!(osm_boundary["admin_code"], "PL-MZ");
    assert_eq!(osm_boundary["source_key"], "OSM");

    let facilities = detail["facilities"].as_array().expect("facilities");
    assert_eq!(facilities.len(), 2);
    assert_eq!(facilities[0]["name"], "OSM Facility Alpha");
    assert_eq!(facilities[1]["name"], "PeeringDB Facility Beta");
    assert_eq!(facilities[0]["operator_name"], "OSM Operator");
    assert_eq!(facilities[0]["declared_ixp_speed_mbps"], 0);
    assert_eq!(facilities[0]["operational_ixp_speed_mbps"], 0);
    assert_eq!(facilities[0]["declared_ixp_port_count"], 0);
    assert_eq!(facilities[1]["operator_name"], "Test Org");
    assert_eq!(facilities[1]["city_id"], fixtures.pl_city);
    assert_eq!(facilities[1]["city_name"], "Warszawa");
    assert_eq!(facilities[1]["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(facilities[1]["operational_ixp_speed_mbps"], 100_000);
    assert_eq!(facilities[1]["declared_ixp_port_count"], 2);
    assert!(approx(&facilities[1]["lat"], 52.24));
    assert!(approx(&facilities[1]["lon"], 21.05));

    let ixps = detail["ixps"].as_array().expect("ixps");
    assert_eq!(ixps.len(), 2);
    assert_eq!(ixps[0]["name"], "OSM IXP Alpha");
    assert_eq!(ixps[1]["name"], "PeeringDB IXP Beta");
    for ixp in ixps {
        assert_eq!(ixp["location_precision"], "CITY");
        assert_eq!(ixp["city_id"], fixtures.pl_city);
        assert_eq!(ixp["city_name"], "Warszawa");
        assert!(approx(&ixp["lat"], 52.2297));
        assert!(approx(&ixp["lon"], 21.0122));
    }
    assert_eq!(ixps[0]["declared_speed_mbps"], 0);
    assert_eq!(ixps[0]["operational_speed_mbps"], 0);
    assert_eq!(ixps[0]["declared_port_count"], 0);
    assert_eq!(ixps[0]["operational_port_count"], 0);
    assert_eq!(ixps[0]["rs_peer_port_count"], 0);
    let peeringdb_ixp = &ixps[1];
    assert_eq!(peeringdb_ixp["operator_name"], "Test Org");
    assert_eq!(peeringdb_ixp["net_count"], 12);
    assert_eq!(peeringdb_ixp["fac_count"], 3);
    assert_eq!(peeringdb_ixp["declared_speed_mbps"], 140_000);
    assert_eq!(peeringdb_ixp["operational_speed_mbps"], 100_000);
    assert_eq!(peeringdb_ixp["declared_port_count"], 2);
    assert_eq!(peeringdb_ixp["operational_port_count"], 1);
    assert_eq!(peeringdb_ixp["rs_peer_port_count"], 1);

    let operators = detail["operators"].as_array().expect("operators");
    assert_eq!(operators.len(), 3);
    assert_eq!(operators[0]["name"], "OSM Operator");
    assert_eq!(operators[1]["name"], "Test Network");
    assert_eq!(operators[2]["name"], "Test Org");
    let net = &operators[1];
    assert_eq!(net["asn"], 64_500);
    assert_eq!(net["operator_type"], "NETWORK");
    assert_eq!(net["country_code"], "PL");
    assert_eq!(net["info_traffic"], "1-5Gbps");
    assert_eq!(net["info_scope"], "Europe");
    assert_eq!(net["info_types"], json!(["NSP", "Content"]));
    assert_eq!(net["info_prefixes4"], 100);
    assert_eq!(net["info_prefixes6"], 20);
    assert_eq!(net["facility_count"], 1);
    assert_eq!(net["ixp_count"], 1);
    assert_eq!(net["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(net["source_key"], "PEERINGDB");
    let org = &operators[2];
    assert_eq!(org["operator_type"], "OTHER");
    assert_eq!(org["facility_count"], 1);
    assert_eq!(org["ixp_count"], 1);
    assert_eq!(org["declared_ixp_speed_mbps"], 0, "inactive member ignored");
    assert_eq!(org["info_traffic"], Value::Null);
    assert_eq!(org["info_types"], json!([]));

    // Inactive, pending and unknown cities are 404 not_found.
    for id in [fixtures.inactive_city, fixtures.pending_city, 999_999] {
        let (status, error) = get_error(&app, &format!("{CITIES}/{id}"), &jar, IP_NETWORK).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "city {id}");
        assert_eq!(error["error"]["code"], "not_found");
    }

    let (status, error) = get_error(
        &app,
        &format!("{CITIES}/{}?as_of=2026-01-01", fixtures.pl_city),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        error["error"]["message"],
        "as_of is not supported for current data"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_facilities_filters_enums_pagination_and_aggregates(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool).await;
    let fixtures = seed(&pool).await;

    let body = get_json(&app, FACILITIES, &jar, IP_NETWORK).await;
    assert_no_forbidden_keys(&body);
    assert_eq!(body["total"], 3);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
    let names: Vec<&str> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["name"].as_str().expect("name"))
        .collect();
    assert_eq!(
        names,
        vec![
            "No Location Facility",
            "OSM Facility Alpha",
            "PeeringDB Facility Beta"
        ]
    );

    let no_location = &body["items"][0];
    assert_eq!(no_location["country_code"], "DE");
    assert_eq!(no_location["status"], "PLANNED");
    assert_eq!(no_location["location_precision"], "UNKNOWN");
    assert_eq!(no_location["lat"], Value::Null);
    assert_eq!(no_location["lon"], Value::Null);
    assert_eq!(no_location["operator_name"], Value::Null);
    assert_eq!(no_location["city_name"], "Berlin");

    let osm_facility = &body["items"][1];
    assert_eq!(osm_facility["source_key"], "OSM");
    assert_eq!(osm_facility["operator_name"], "OSM Operator");
    assert_eq!(osm_facility["city_id"], fixtures.pl_city);
    assert_eq!(osm_facility["city_name"], "Warszawa");
    assert_eq!(osm_facility["country_code"], "PL");
    assert_eq!(osm_facility["facility_type"], "DATACENTER");
    assert_eq!(osm_facility["status"], "ACTIVE");
    assert_eq!(osm_facility["location_precision"], "EXACT_PUBLIC");
    assert!(approx(&osm_facility["lat"], 52.23));
    assert!(approx(&osm_facility["lon"], 21.02));
    assert_eq!(osm_facility["net_count"], 3);
    assert_eq!(osm_facility["ix_count"], 1);
    assert_eq!(osm_facility["carrier_count"], 2);
    assert_eq!(osm_facility["declared_ixp_speed_mbps"], 0);
    assert_eq!(osm_facility["operational_ixp_speed_mbps"], 0);
    assert_eq!(osm_facility["declared_ixp_port_count"], 0);
    assert!(osm_facility["fetched_at"].as_str().is_some());

    let peeringdb = &body["items"][2];
    assert_eq!(peeringdb["source_key"], "PEERINGDB");
    assert_eq!(peeringdb["operator_name"], "Test Org");
    assert_eq!(peeringdb["facility_type"], "COLOCATION");
    assert_eq!(peeringdb["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(peeringdb["operational_ixp_speed_mbps"], 100_000);
    assert_eq!(peeringdb["declared_ixp_port_count"], 2);

    let check_ids = |uri: String, expected: Vec<i64>| {
        let app = app.clone();
        let jar = jar.clone();
        async move {
            let body = get_json(&app, &uri, &jar, IP_NETWORK).await;
            assert_eq!(ids(&body), expected, "{uri}");
        }
    };
    check_ids(
        format!("{FACILITIES}?country=PL"),
        vec![
            body["items"][1]["id"].as_i64().unwrap(),
            body["items"][2]["id"].as_i64().unwrap(),
        ],
    )
    .await;
    check_ids(
        format!("{FACILITIES}?city_id={}", fixtures.de_city),
        vec![body["items"][0]["id"].as_i64().unwrap()],
    )
    .await;
    check_ids(
        format!("{FACILITIES}?operator=test%20org"),
        vec![body["items"][2]["id"].as_i64().unwrap()],
    )
    .await;
    check_ids(
        format!("{FACILITIES}?type=DATACENTER"),
        vec![body["items"][1]["id"].as_i64().unwrap()],
    )
    .await;
    check_ids(
        format!("{FACILITIES}?status=PLANNED"),
        vec![body["items"][0]["id"].as_i64().unwrap()],
    )
    .await;
    check_ids(
        format!("{FACILITIES}?source=PEERINGDB"),
        vec![body["items"][2]["id"].as_i64().unwrap()],
    )
    .await;
    check_ids(
        format!("{FACILITIES}?q=alpha"),
        vec![body["items"][1]["id"].as_i64().unwrap()],
    )
    .await;
    check_ids(
        format!("{FACILITIES}?q=berlin"),
        vec![body["items"][0]["id"].as_i64().unwrap()],
    )
    .await;
    let bbox = get_json(
        &app,
        &format!("{FACILITIES}?bbox=20.5,51.8,21.5,52.6"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(bbox["total"], 2, "Berlin facility has no location");
    let empty_bbox = get_json(
        &app,
        &format!("{FACILITIES}?bbox=13.0,52.0,14.0,53.0"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(
        empty_bbox["total"], 0,
        "locationless facility never matches bbox"
    );

    let page = get_json(
        &app,
        &format!("{FACILITIES}?limit=1&offset=1"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(page["total"], 3);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(ids(&page), vec![body["items"][1]["id"].as_i64().unwrap()]);

    for uri in [
        format!("{FACILITIES}?type=WAREHOUSE"),
        format!("{FACILITIES}?status=OFFLINE"),
        format!("{FACILITIES}?country=DEU"),
        format!("{FACILITIES}?bbox=1,2,3"),
        format!("{FACILITIES}?as_of=2026-01-01"),
    ] {
        let (status, error) = get_error(&app, &uri, &jar, IP_NETWORK).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
    }
    let (_, error) = get_error(
        &app,
        &format!("{FACILITIES}?type=WAREHOUSE"),
        &jar,
        IP_NETWORK,
    )
    .await;
    let message = error["error"]["message"].as_str().expect("message");
    assert!(
        message.contains("DATACENTER") && message.contains("COLOCATION"),
        "{message}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_ixps_location_capacity_filters_and_validation(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool).await;
    let fixtures = seed(&pool).await;

    let body = get_json(&app, IXPS, &jar, IP_NETWORK).await;
    assert_no_forbidden_keys(&body);
    assert_eq!(body["total"], 2);
    let names: Vec<&str> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, vec!["OSM IXP Alpha", "PeeringDB IXP Beta"]);

    let osm_ixp = &body["items"][0];
    assert_eq!(osm_ixp["operator_name"], "OSM Operator");
    assert_eq!(osm_ixp["city_id"], fixtures.pl_city);
    assert_eq!(osm_ixp["city_name"], "Warszawa");
    assert_eq!(osm_ixp["country_code"], "PL");
    assert_eq!(osm_ixp["status"], "ACTIVE");
    assert_eq!(osm_ixp["location_precision"], "CITY");
    assert!(approx(&osm_ixp["lat"], 52.2297));
    assert!(approx(&osm_ixp["lon"], 21.0122));
    assert_eq!(osm_ixp["declared_speed_mbps"], 0);
    assert_eq!(osm_ixp["operational_speed_mbps"], 0);
    assert_eq!(osm_ixp["declared_port_count"], 0);
    assert_eq!(osm_ixp["operational_port_count"], 0);
    assert_eq!(osm_ixp["rs_peer_port_count"], 0);

    let peeringdb = &body["items"][1];
    assert_eq!(peeringdb["source_key"], "PEERINGDB");
    assert_eq!(peeringdb["operator_name"], "Test Org");
    assert_eq!(peeringdb["location_precision"], "CITY");
    assert!(approx(&peeringdb["lat"], 52.2297));
    assert!(approx(&peeringdb["lon"], 21.0122));
    assert_eq!(peeringdb["net_count"], 12);
    assert_eq!(peeringdb["fac_count"], 3);
    assert_eq!(peeringdb["declared_speed_mbps"], 140_000);
    assert_eq!(peeringdb["operational_speed_mbps"], 100_000);
    assert_eq!(peeringdb["declared_port_count"], 2);
    assert_eq!(peeringdb["operational_port_count"], 1);
    assert_eq!(peeringdb["rs_peer_port_count"], 1);
    assert!(peeringdb["fetched_at"].as_str().is_some());

    let check_ids = |uri: String, expected: Vec<i64>| {
        let app = app.clone();
        let jar = jar.clone();
        async move {
            let body = get_json(&app, &uri, &jar, IP_NETWORK).await;
            assert_eq!(ids(&body), expected, "{uri}");
        }
    };
    let osm_id = osm_ixp["id"].as_i64().unwrap();
    let pd_id = peeringdb["id"].as_i64().unwrap();
    check_ids(format!("{IXPS}?country=PL"), vec![osm_id, pd_id]).await;
    check_ids(format!("{IXPS}?country=DE"), vec![]).await;
    check_ids(
        format!("{IXPS}?city_id={}", fixtures.pl_city),
        vec![osm_id, pd_id],
    )
    .await;
    check_ids(format!("{IXPS}?operator=test%20org"), vec![pd_id]).await;
    check_ids(format!("{IXPS}?operator=osm%20operator"), vec![osm_id]).await;
    check_ids(format!("{IXPS}?status=ACTIVE"), vec![osm_id, pd_id]).await;
    check_ids(format!("{IXPS}?status=PLANNED"), vec![]).await;
    check_ids(format!("{IXPS}?source=PEERINGDB"), vec![pd_id]).await;
    check_ids(format!("{IXPS}?source=OSM"), vec![osm_id]).await;
    check_ids(format!("{IXPS}?q=beta"), vec![pd_id]).await;
    let bbox = get_json(
        &app,
        &format!("{IXPS}?bbox=20.5,51.8,21.5,52.6"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(
        ids(&bbox),
        vec![osm_id, pd_id],
        "bbox matches city-derived IXP location"
    );
    let berlin_bbox = get_json(
        &app,
        &format!("{IXPS}?bbox=13.0,52.0,14.0,53.0"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(berlin_bbox["total"], 0);

    let page = get_json(&app, &format!("{IXPS}?limit=1&offset=1"), &jar, IP_NETWORK).await;
    assert_eq!(page["total"], 2);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(ids(&page), vec![pd_id]);

    for uri in [
        format!("{IXPS}?status=OFFLINE"),
        format!("{IXPS}?country=P"),
        format!("{IXPS}?bbox=1,2,3"),
        format!("{IXPS}?as_of=2026-01-01"),
    ] {
        let (status, error) = get_error(&app, &uri, &jar, IP_NETWORK).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
    }
    let (_, error) = get_error(&app, &format!("{IXPS}?status=OFFLINE"), &jar, IP_NETWORK).await;
    let message = error["error"]["message"].as_str().expect("message");
    assert!(
        message.contains("ACTIVE") && message.contains("DECOMMISSIONED"),
        "{message}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn network_operators_info_filters_and_validation(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool).await;
    let fixtures = seed(&pool).await;

    let body = get_json(&app, OPERATORS, &jar, IP_NETWORK).await;
    assert_no_forbidden_keys(&body);
    assert_eq!(body["total"], 3);
    let names: Vec<&str> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, vec!["OSM Operator", "Test Network", "Test Org"]);

    let net = &body["items"][1];
    assert_eq!(net["asn"], 64_500);
    assert_eq!(net["operator_type"], "NETWORK");
    assert_eq!(net["country_code"], "PL");
    assert_eq!(net["info_traffic"], "1-5Gbps");
    assert_eq!(net["info_scope"], "Europe");
    assert_eq!(net["info_types"], json!(["NSP", "Content"]));
    assert_eq!(net["info_prefixes4"], 100);
    assert_eq!(net["info_prefixes6"], 20);
    assert_eq!(net["facility_count"], 1);
    assert_eq!(net["ixp_count"], 1);
    assert_eq!(net["declared_ixp_speed_mbps"], 140_000);
    assert_eq!(net["source_key"], "PEERINGDB");

    let osm = &body["items"][0];
    assert_eq!(osm["asn"], 65_001);
    assert_eq!(osm["operator_type"], "ISP");
    assert_eq!(osm["info_traffic"], Value::Null);
    assert_eq!(osm["info_types"], json!([]));
    assert_eq!(osm["facility_count"], 1);
    assert_eq!(osm["ixp_count"], 1);
    assert_eq!(osm["declared_ixp_speed_mbps"], 0);

    let org = &body["items"][2];
    assert_eq!(org["asn"], Value::Null);
    assert_eq!(org["operator_type"], "OTHER");
    assert_eq!(org["facility_count"], 1);
    assert_eq!(org["ixp_count"], 1);
    assert_eq!(org["declared_ixp_speed_mbps"], 0);

    let check_ids = |uri: String, expected: Vec<i64>| {
        let app = app.clone();
        let jar = jar.clone();
        async move {
            let body = get_json(&app, &uri, &jar, IP_NETWORK).await;
            assert_eq!(ids(&body), expected, "{uri}");
        }
    };
    let osm_id = osm["id"].as_i64().unwrap();
    let net_id = net["id"].as_i64().unwrap();
    let org_id = org["id"].as_i64().unwrap();
    check_ids(
        format!("{OPERATORS}?country=PL"),
        vec![osm_id, net_id, org_id],
    )
    .await;
    check_ids(format!("{OPERATORS}?operator_type=NETWORK"), vec![net_id]).await;
    check_ids(format!("{OPERATORS}?operator_type=OTHER"), vec![org_id]).await;
    check_ids(format!("{OPERATORS}?traffic_class=1-5Gbps"), vec![net_id]).await;
    check_ids(format!("{OPERATORS}?scope=Europe"), vec![net_id]).await;
    check_ids(format!("{OPERATORS}?q=network"), vec![net_id]).await;
    check_ids(
        format!("{OPERATORS}?city_id={}", fixtures.pl_city),
        vec![osm_id, net_id, org_id],
    )
    .await;
    check_ids(format!("{OPERATORS}?city_id={}", fixtures.de_city), vec![]).await;

    let page = get_json(
        &app,
        &format!("{OPERATORS}?limit=1&offset=1"),
        &jar,
        IP_NETWORK,
    )
    .await;
    assert_eq!(page["total"], 3);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["offset"], 1);
    assert_eq!(ids(&page), vec![net_id]);

    for uri in [
        format!("{OPERATORS}?operator_type=BOGUS"),
        format!("{OPERATORS}?traffic_class=bogus"),
        format!("{OPERATORS}?scope=Mars"),
        format!("{OPERATORS}?country=PLX"),
        format!("{OPERATORS}?as_of=2026-01-01"),
    ] {
        let (status, error) = get_error(&app, &uri, &jar, IP_NETWORK).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
    }
    let (_, error) = get_error(
        &app,
        &format!("{OPERATORS}?operator_type=BOGUS"),
        &jar,
        IP_NETWORK,
    )
    .await;
    let message = error["error"]["message"].as_str().expect("message");
    assert!(
        message.contains("FACILITY_OPERATOR") && message.contains("CARRIER"),
        "{message}"
    );
}
