//! Shared SQL fixtures and HTTP helpers for the Wave 7 multi-hop network path
//! and resilience simulation API/gate tests.
//!
//! Every row is synthetic and inserted with SQL; no worker or upstream network
//! is used. The fixture links four gated active cities (`PL`, `DE`, `FR`, `NL`)
//! with exact/approximate segments, one landing point, one relation attached to
//! a city-to-city route, a pending `OPEN_FIBRE_DATA` route/city/landing and
//! inactive rows.

use serde_json::Value;
use sqlx::PgPool;

pub const PATHS: &str = "/api/infra/v1/network/graph/paths";
pub const RESILIENCE: &str = "/api/infra/v1/network/graph/resilience";
pub const PATHS_NOTICE: &str = "Ścieżka wyznaczona z tras/segmentów źródłowych — nie jest to fizyczny pomiar ani gwarancja routingu BGP.";
pub const RESILIENCE_NOTICE: &str = "To symulacja logiczna, nie przewidywanie rzeczywistej awarii.";

#[allow(unused_imports)]
pub use super::network_routes::{
    assert_no_forbidden_keys, get, get_error, get_json, logged_in, set_source_gate,
};

pub fn assert_no_graph_forbidden(body: &Value) {
    assert_no_forbidden_keys(body);
    let serialized = serde_json::to_string(body).expect("serialize body");
    for key in [
        "ip",
        "ip_address",
        "ipaddr",
        "uuid",
        "probe_id",
        "measurement_id",
        "raw_payload",
        "website",
        "postcode",
        "postal_code",
        "address1",
        "street",
        "operator_customer",
    ] {
        let needle = format!("\"{key}\"");
        assert!(
            !serialized.contains(&needle),
            "forbidden graph key {key} leaked: {serialized}"
        );
    }
}

pub struct Fixture {
    pub city_a: i64,
    pub city_b: i64,
    pub city_c: i64,
    pub city_d: i64,
    pub pending_city: i64,
    pub inactive_city: i64,
    pub landing: i64,
    pub pending_landing: i64,
    pub inactive_landing: i64,
    pub route_ab: i64,
    pub route_bc: i64,
    pub route_cd: i64,
    pub route_ac: i64,
    pub route_a_landing: i64,
    pub route_landing_c: i64,
    pub route_pending: i64,
    pub route_inactive: i64,
    pub seg_ab: i64,
    pub seg_bc: i64,
    pub seg_cd: i64,
    pub seg_ac: i64,
    pub seg_a_landing: i64,
    pub seg_landing_c: i64,
    pub seg_pending: i64,
    pub seg_inactive: i64,
}

pub async fn ensure_graph_source(pool: &PgPool, key: &str, consent_required: bool) {
    let (enabled, license_status) = if consent_required {
        (false, "pending")
    } else {
        (true, "approved")
    };
    sqlx::query(
        "INSERT INTO source_catalog (
             key, name, category, license, attribution, terms_url,
             privacy_review, enabled, auth_mode, key_free, license_status,
             consent_required, data_freshness, refresh_interval_secs,
             daily_budget, stale_after_secs, confidence
         ) VALUES (
             $1, $2, 'NETWORK_INFRA', 'Test licence', 'Test attribution',
             'https://example.test/terms', 'Brak danych osobowych; test',
             $4, 'FREE_NO_KEY', true, $5, $3, 'YEARLY',
             31536000, 1, 31536000, 'LOW'
         ) ON CONFLICT (key) DO NOTHING",
    )
    .bind(key)
    .bind(format!("Synthetic graph source {key}"))
    .bind(consent_required)
    .bind(enabled)
    .bind(license_status)
    .execute(pool)
    .await
    .expect("insert synthetic graph source");
}

pub async fn complete_source_consent(pool: &PgPool, key: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET consent_reference = 'synthetic-graph-consent', consent_date = now()
         WHERE key = $1",
    )
    .bind(key)
    .execute(pool)
    .await
    .expect("complete source consent");
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_city(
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
    .expect("insert graph city")
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_landing(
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
    .expect("insert graph landing point")
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_route(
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
    .expect("insert graph route")
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_segment(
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
    .expect("insert graph segment")
}

pub async fn insert_route_landing(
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
    .expect("insert graph route landing");
}

/// Inserts a single gated active OSM city-to-city route + exact segment.
/// Used by dense/multi-path tests that extend the base seed.
#[allow(clippy::too_many_arguments)]
pub async fn insert_simple_city_route(
    pool: &PgPool,
    external_suffix: &str,
    name: &str,
    from_city_id: i64,
    to_city_id: i64,
    from_country: &str,
    to_country: &str,
    length_km: f64,
    capacity_gbps: f64,
) -> (i64, i64) {
    let route_id = insert_route(
        pool,
        "OSM",
        &format!("graph:extra:route:{external_suffix}"),
        name,
        &name.to_ascii_lowercase(),
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        from_country != to_country,
        &["Graph Operator Extra"],
        Some(length_km),
        Some(capacity_gbps),
        Some(8),
        Some(2022),
        "MEDIUM",
        true,
    )
    .await;
    let segment_id = insert_segment(
        pool,
        route_id,
        "OSM",
        Some(&format!("graph:extra:seg:{external_suffix}")),
        Some(from_city_id),
        Some(to_city_id),
        None,
        None,
        from_country,
        to_country,
        "SOURCE_GEOMETRY",
        false,
        &format!(
            "LINESTRING({} {}, {} {})",
            10.0 + (from_city_id % 7) as f64 * 0.2,
            50.0 + (from_city_id % 5) as f64 * 0.2,
            10.0 + (to_city_id % 7) as f64 * 0.2,
            50.0 + (to_city_id % 5) as f64 * 0.2
        ),
        "MEDIUM",
        true,
    )
    .await;
    (route_id, segment_id)
}

pub async fn seed(pool: &PgPool) -> Fixture {
    let city_a = insert_city(
        pool,
        "PL",
        "graph:pl:a",
        "Testowo PL",
        "testowo pl",
        10.0,
        50.0,
        "GEONAMES",
        "graph-city-pl-a",
        true,
    )
    .await;
    let city_b = insert_city(
        pool,
        "DE",
        "graph:de:b",
        "Testburg DE",
        "testburg de",
        11.0,
        51.0,
        "GEONAMES",
        "graph-city-de-b",
        true,
    )
    .await;
    let city_c = insert_city(
        pool,
        "FR",
        "graph:fr:c",
        "Testville FR",
        "testville fr",
        12.0,
        50.5,
        "GEONAMES",
        "graph-city-fr-c",
        true,
    )
    .await;
    let city_d = insert_city(
        pool,
        "NL",
        "graph:nl:d",
        "Teststad NL",
        "teststad nl",
        13.0,
        51.5,
        "GEONAMES",
        "graph-city-nl-d",
        true,
    )
    .await;
    let pending_city = insert_city(
        pool,
        "PL",
        "graph:pl:pending",
        "Pending Graph City",
        "pending graph city",
        10.1,
        50.1,
        "OPEN_FIBRE_DATA",
        "graph-city-pending",
        true,
    )
    .await;
    let inactive_city = insert_city(
        pool,
        "PL",
        "graph:pl:inactive",
        "Inactive Graph City",
        "inactive graph city",
        10.2,
        50.2,
        "GEONAMES",
        "graph-city-inactive",
        false,
    )
    .await;

    let landing = insert_landing(
        pool,
        "EMODNET_HA",
        "graph:landing:l",
        "Graph Landing L",
        Some(city_a),
        Some("Testowo PL"),
        Some("PL"),
        "EUROPE",
        None,
        None,
        Some((10.5, 50.5)),
        "APPROXIMATE",
        "ACTIVE",
        true,
    )
    .await;
    let pending_landing = insert_landing(
        pool,
        "OPEN_FIBRE_DATA",
        "graph:landing:pending",
        "Pending Graph Landing",
        Some(city_a),
        Some("Testowo PL"),
        Some("PL"),
        "EUROPE",
        None,
        None,
        Some((10.6, 50.6)),
        "APPROXIMATE",
        "ACTIVE",
        true,
    )
    .await;
    let inactive_landing = insert_landing(
        pool,
        "OSM",
        "graph:landing:inactive",
        "Inactive Graph Landing",
        None,
        None,
        Some("PL"),
        "EUROPE",
        None,
        None,
        Some((10.7, 50.7)),
        "APPROXIMATE",
        "ACTIVE",
        false,
    )
    .await;

    let route_ab = insert_route(
        pool,
        "OSM",
        "graph:route:ab",
        "Graph Alpha",
        "graph alpha",
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        true,
        &["Graph Operator A"],
        Some(100.0),
        Some(400.0),
        Some(12),
        Some(2020),
        "HIGH",
        true,
    )
    .await;
    let route_bc = insert_route(
        pool,
        "EMODNET_HA",
        "graph:route:bc",
        "Graph Beta",
        "graph beta",
        "SUBMARINE_CABLE",
        "ACTIVE",
        true,
        &["Graph Operator B"],
        Some(200.0),
        Some(100.0),
        Some(24),
        Some(2021),
        "MEDIUM",
        true,
    )
    .await;
    let route_cd = insert_route(
        pool,
        "OSM",
        "graph:route:cd",
        "Graph Gamma",
        "graph gamma",
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        true,
        &["Graph Operator A"],
        Some(150.0),
        None,
        Some(6),
        Some(2022),
        "HIGH",
        true,
    )
    .await;
    let route_ac = insert_route(
        pool,
        "OSM",
        "graph:route:ac",
        "Graph Delta",
        "graph delta",
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        true,
        &["Graph Operator C"],
        None,
        Some(500.0),
        None,
        None,
        "MEDIUM",
        true,
    )
    .await;
    let route_a_landing = insert_route(
        pool,
        "WIKIDATA",
        "graph:route:al",
        "Graph Landing In",
        "graph landing in",
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        false,
        &["Graph Operator L"],
        Some(50.0),
        Some(300.0),
        Some(8),
        None,
        "MEDIUM",
        true,
    )
    .await;
    let route_landing_c = insert_route(
        pool,
        "WIKIDATA",
        "graph:route:lc",
        "Graph Landing Out",
        "graph landing out",
        "SUBMARINE_CABLE",
        "ACTIVE",
        true,
        &["Graph Operator L"],
        Some(60.0),
        Some(250.0),
        Some(16),
        Some(2023),
        "MEDIUM",
        true,
    )
    .await;
    let route_pending = insert_route(
        pool,
        "OPEN_FIBRE_DATA",
        "graph:route:pending",
        "Pending Graph Route",
        "pending graph route",
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        false,
        &["Pending Operator"],
        Some(999.0),
        Some(9999.0),
        Some(96),
        Some(2025),
        "LOW",
        true,
    )
    .await;
    let route_inactive = insert_route(
        pool,
        "OSM",
        "graph:route:inactive",
        "Inactive Graph Route",
        "inactive graph route",
        "TERRESTRIAL_FIBER",
        "ACTIVE",
        false,
        &[],
        Some(10.0),
        Some(10.0),
        None,
        None,
        "LOW",
        false,
    )
    .await;

    let seg_ab = insert_segment(
        pool,
        route_ab,
        "OSM",
        Some("graph:seg:ab"),
        Some(city_a),
        Some(city_b),
        None,
        None,
        "PL",
        "DE",
        "SOURCE_GEOMETRY",
        false,
        "LINESTRING(10 50, 10.5 50.5, 11 51, 12 52)",
        "HIGH",
        true,
    )
    .await;
    let seg_bc = insert_segment(
        pool,
        route_bc,
        "WIKIDATA",
        Some("graph:seg:bc"),
        Some(city_b),
        Some(city_c),
        None,
        None,
        "DE",
        "FR",
        "CURVED_APPROX",
        true,
        "LINESTRING(11 51, 11.5 50.5, 12 50.5)",
        "MEDIUM",
        true,
    )
    .await;
    let seg_cd = insert_segment(
        pool,
        route_cd,
        "OSM",
        Some("graph:seg:cd"),
        Some(city_c),
        Some(city_d),
        None,
        None,
        "FR",
        "NL",
        "SOURCE_GEOMETRY",
        false,
        "LINESTRING(12 50.5, 13 51.5)",
        "HIGH",
        true,
    )
    .await;
    let seg_ac = insert_segment(
        pool,
        route_ac,
        "OSM",
        Some("graph:seg:ac"),
        Some(city_a),
        Some(city_c),
        None,
        None,
        "PL",
        "FR",
        "SOURCE_GEOMETRY",
        false,
        "LINESTRING(10 50, 11.5 50.1, 12 50.5)",
        "MEDIUM",
        true,
    )
    .await;
    let seg_a_landing = insert_segment(
        pool,
        route_a_landing,
        "WIKIDATA",
        Some("graph:seg:al"),
        Some(city_a),
        None,
        None,
        Some(landing),
        "PL",
        "PL",
        "SOURCE_GEOMETRY",
        false,
        "LINESTRING(10 50, 10.5 50.5)",
        "MEDIUM",
        true,
    )
    .await;
    let seg_landing_c = insert_segment(
        pool,
        route_landing_c,
        "WIKIDATA",
        Some("graph:seg:lc"),
        None,
        Some(city_c),
        Some(landing),
        None,
        "PL",
        "FR",
        "SOURCE_GEOMETRY",
        false,
        "LINESTRING(10.5 50.5, 12 50.5)",
        "MEDIUM",
        true,
    )
    .await;
    let seg_pending = insert_segment(
        pool,
        route_pending,
        "OPEN_FIBRE_DATA",
        Some("graph:seg:pending"),
        Some(city_a),
        Some(city_d),
        None,
        None,
        "PL",
        "NL",
        "STRAIGHT_APPROX",
        true,
        "LINESTRING(10 50, 13 51.5)",
        "LOW",
        true,
    )
    .await;
    let seg_inactive = insert_segment(
        pool,
        route_inactive,
        "OSM",
        Some("graph:seg:inactive"),
        Some(city_a),
        Some(city_d),
        None,
        None,
        "PL",
        "NL",
        "SOURCE_GEOMETRY",
        false,
        "LINESTRING(10 50, 13 51.5)",
        "LOW",
        false,
    )
    .await;

    insert_route_landing(pool, route_a_landing, landing, "EMODNET_HA", 1, true).await;
    insert_route_landing(pool, route_landing_c, landing, "EMODNET_HA", 2, true).await;
    insert_route_landing(pool, route_bc, landing, "EMODNET_HA", 3, true).await;

    Fixture {
        city_a,
        city_b,
        city_c,
        city_d,
        pending_city,
        inactive_city,
        landing,
        pending_landing,
        inactive_landing,
        route_ab,
        route_bc,
        route_cd,
        route_ac,
        route_a_landing,
        route_landing_c,
        route_pending,
        route_inactive,
        seg_ab,
        seg_bc,
        seg_cd,
        seg_ac,
        seg_a_landing,
        seg_landing_c,
        seg_pending,
        seg_inactive,
    }
}
