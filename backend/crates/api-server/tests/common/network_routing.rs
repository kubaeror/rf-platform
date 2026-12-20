//! Shared SQL fixtures for the Wave 7 logical routing API and gate tests.
//!
//! Reuses the Wave 6 network fixture for cities and the approved PeeringDB
//! operator/IXP presence, then seeds RouteViews ASNs/prefixes/peering edges/
//! observations, pending `RIPE_RIS` rows and inactive rows. Every row is
//! synthetic and inserted with SQL; no raw MRT/IP/next-hop/contact data exists.

use sqlx::PgPool;

use super::network;

pub const ASNS: &str = "/api/infra/v1/network/asns";
pub const PREFIXES: &str = "/api/infra/v1/network/prefixes";
pub const PEERING: &str = "/api/infra/v1/network/peering";
pub const ANALYTICS: &str = "/api/v1/analytics/network/routing";
pub const LOGICAL_NOTICE: &str =
    "Logiczna topologia BGP — nie oznacza fizycznego przebiegu trasy ani pojemności łącza.";

#[allow(unused_imports)]
pub use super::network_routes::{assert_no_forbidden_keys, get, get_error, get_json, logged_in};

pub struct Fixture {
    pub pl_city: i64,
    pub de_city: i64,
    pub operator_alpha: i64,
    pub operator_beta: i64,
    pub asn_alpha_id: i64,
    pub asn_beta_id: i64,
    pub asn_gamma_id: i64,
    pub asn_pending_id: i64,
    pub asn_inactive_id: i64,
}

async fn insert_operator(
    pool: &PgPool,
    external_id: &str,
    name: &str,
    normalized: &str,
    asn: i64,
    country_code: &str,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_operators (
             source_key, external_id, name, normalized_name, asn,
             operator_type, country_code, active
         ) VALUES ('PEERINGDB', $1, $2, $3, $4, 'NETWORK', $5, true)
         RETURNING id",
    )
    .bind(external_id)
    .bind(name)
    .bind(normalized)
    .bind(asn)
    .bind(country_code)
    .fetch_one(pool)
    .await
    .expect("insert routing operator")
}

#[allow(clippy::too_many_arguments)]
async fn insert_asn(
    pool: &PgPool,
    asn: i64,
    name: &str,
    normalized: &str,
    country_code: Option<&str>,
    operator_id: Option<i64>,
    source_key: &str,
    active: bool,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_asns (
             asn, name, normalized_name, country_code, operator_id,
             source_key, active
         ) VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING id",
    )
    .bind(asn)
    .bind(name)
    .bind(normalized)
    .bind(country_code)
    .bind(operator_id)
    .bind(source_key)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert ASN")
}

#[allow(clippy::too_many_arguments)]
async fn insert_prefix(
    pool: &PgPool,
    source_key: &str,
    prefix: &str,
    af: i16,
    origin_asn: i64,
    origin_asn_id: i64,
    rpki_status: &str,
    observed_at: &str,
    active: bool,
) {
    sqlx::query(
        "INSERT INTO network_prefixes (
             prefix, af, origin_asn, origin_asn_id, rpki_status,
             source_key, observed_at, active
         ) VALUES ($1::cidr, $2, $3, $4, $5, $6, $7::date, $8)",
    )
    .bind(prefix)
    .bind(af)
    .bind(origin_asn)
    .bind(origin_asn_id)
    .bind(rpki_status)
    .bind(source_key)
    .bind(observed_at)
    .bind(active)
    .execute(pool)
    .await
    .expect("insert prefix");
}

#[allow(clippy::too_many_arguments)]
async fn insert_edge(
    pool: &PgPool,
    source_key: &str,
    from_asn_id: i64,
    to_asn_id: i64,
    relationship: &str,
    collectors_count: i32,
    observed_at: &str,
    active: bool,
) {
    sqlx::query(
        "INSERT INTO network_peering_edges (
             from_asn_id, to_asn_id, relationship, source_key,
             observed_at, collectors_count, active
         ) VALUES ($1, $2, $3, $4, $5::date, $6, $7)",
    )
    .bind(from_asn_id)
    .bind(to_asn_id)
    .bind(relationship)
    .bind(source_key)
    .bind(observed_at)
    .bind(collectors_count)
    .bind(active)
    .execute(pool)
    .await
    .expect("insert peering edge");
}

#[allow(clippy::too_many_arguments)]
async fn insert_observation(
    pool: &PgPool,
    source_key: &str,
    collector: &str,
    peer_asn: i64,
    prefix: &str,
    as_path: &[i64],
    origin_asn: i64,
    observed_at: &str,
    active: bool,
) {
    sqlx::query(
        "INSERT INTO network_routing_observations (
             source_key, collector, peer_asn, prefix, as_path,
             origin_asn, observed_at, active
         ) VALUES ($1, $2, $3, $4::cidr, $5, $6, $7::timestamptz, $8)",
    )
    .bind(source_key)
    .bind(collector)
    .bind(peer_asn)
    .bind(prefix)
    .bind(as_path)
    .bind(origin_asn)
    .bind(observed_at)
    .bind(active)
    .execute(pool)
    .await
    .expect("insert routing observation");
}

pub async fn seed(pool: &PgPool) -> Fixture {
    let base = network::seed(pool).await;

    let operator_alpha: i64 = sqlx::query_scalar(
        "SELECT id FROM network_operators
         WHERE source_key = 'PEERINGDB' AND asn = 64500 AND active
         LIMIT 1",
    )
    .fetch_one(pool)
    .await
    .expect("existing peeringdb operator 64500");
    let operator_beta = insert_operator(
        pool,
        "test:op:64501",
        "Test Operator Beta",
        "test operator beta",
        64501,
        "DE",
    )
    .await;

    // City-level precision for the approved PeeringDB IXP presence.
    sqlx::query(
        "UPDATE network_ixps
         SET location_precision = 'CITY'
         WHERE source_key = 'PEERINGDB' AND external_id = 'ix:1' AND active",
    )
    .execute(pool)
    .await
    .expect("set IXP city precision");

    let asn_alpha_id = insert_asn(
        pool,
        64500,
        "Test ASN Alpha",
        "test asn alpha",
        Some("PL"),
        Some(operator_alpha),
        "ROUTEVIEWS",
        true,
    )
    .await;
    let asn_beta_id = insert_asn(
        pool,
        64501,
        "Test ASN Beta",
        "test asn beta",
        Some("DE"),
        Some(operator_beta),
        "ROUTEVIEWS",
        true,
    )
    .await;
    let asn_gamma_id = insert_asn(
        pool,
        64502,
        "Test ASN Gamma",
        "test asn gamma",
        Some("PL"),
        None,
        "ROUTEVIEWS",
        true,
    )
    .await;
    let asn_pending_id = insert_asn(
        pool,
        64503,
        "Pending ASN",
        "pending asn",
        Some("PL"),
        None,
        "RIPE_RIS",
        true,
    )
    .await;
    let asn_inactive_id = insert_asn(
        pool,
        64504,
        "Inactive ASN",
        "inactive asn",
        Some("PL"),
        None,
        "ROUTEVIEWS",
        false,
    )
    .await;

    insert_prefix(
        pool,
        "ROUTEVIEWS",
        "198.51.100.0/24",
        4,
        64500,
        asn_alpha_id,
        "UNKNOWN",
        "2026-02-01",
        true,
    )
    .await;
    insert_prefix(
        pool,
        "ROUTEVIEWS",
        "2001:db8::/32",
        6,
        64500,
        asn_alpha_id,
        "UNKNOWN",
        "2026-02-02",
        true,
    )
    .await;
    insert_prefix(
        pool,
        "ROUTEVIEWS",
        "203.0.113.0/24",
        4,
        64501,
        asn_beta_id,
        "UNKNOWN",
        "2026-02-03",
        true,
    )
    .await;
    // Synthetic INVALID row to exercise the stored-column filter/count. The
    // API never fabricates RPKI status; core rows default to UNKNOWN.
    insert_prefix(
        pool,
        "ROUTEVIEWS",
        "192.0.2.0/24",
        4,
        64501,
        asn_beta_id,
        "INVALID",
        "2026-02-04",
        true,
    )
    .await;
    insert_prefix(
        pool,
        "RIPE_RIS",
        "198.51.100.0/24",
        4,
        64500,
        asn_alpha_id,
        "UNKNOWN",
        "2026-02-05",
        true,
    )
    .await;
    insert_prefix(
        pool,
        "ROUTEVIEWS",
        "198.18.0.0/24",
        4,
        64500,
        asn_alpha_id,
        "UNKNOWN",
        "2026-02-06",
        false,
    )
    .await;

    insert_edge(
        pool,
        "ROUTEVIEWS",
        asn_alpha_id,
        asn_beta_id,
        "UPSTREAM",
        5,
        "2026-02-05",
        true,
    )
    .await;
    insert_edge(
        pool,
        "ROUTEVIEWS",
        asn_beta_id,
        asn_alpha_id,
        "PEER",
        2,
        "2026-02-06",
        true,
    )
    .await;
    insert_edge(
        pool,
        "ROUTEVIEWS",
        asn_alpha_id,
        asn_beta_id,
        "PEER",
        3,
        "2026-02-04",
        true,
    )
    .await;
    // Same-relationship duplicate for the same ordered ASN pair: regression
    // fixture for distinct-pair totals versus raw by_source edge row counts.
    insert_edge(
        pool,
        "ROUTEVIEWS",
        asn_alpha_id,
        asn_beta_id,
        "PEER",
        4,
        "2026-02-03",
        true,
    )
    .await;
    insert_edge(
        pool,
        "RIPE_RIS",
        asn_alpha_id,
        asn_beta_id,
        "DOWNSTREAM",
        9,
        "2026-02-07",
        true,
    )
    .await;
    insert_edge(
        pool,
        "ROUTEVIEWS",
        asn_alpha_id,
        asn_beta_id,
        "PEER",
        1,
        "2026-02-08",
        false,
    )
    .await;

    insert_observation(
        pool,
        "ROUTEVIEWS",
        "rrc00",
        64500,
        "198.51.100.0/24",
        &[64500],
        64500,
        "2026-02-01T10:00:00Z",
        true,
    )
    .await;
    insert_observation(
        pool,
        "ROUTEVIEWS",
        "rrc01",
        64501,
        "203.0.113.0/24",
        &[64501],
        64501,
        "2026-02-02T10:00:00Z",
        true,
    )
    .await;
    insert_observation(
        pool,
        "RIPE_RIS",
        "rrc02",
        64500,
        "198.51.100.0/24",
        &[64500],
        64500,
        "2026-02-03T10:00:00Z",
        true,
    )
    .await;
    insert_observation(
        pool,
        "ROUTEVIEWS",
        "rrc00",
        64502,
        "198.18.0.0/24",
        &[64502],
        64502,
        "2026-02-04T10:00:00Z",
        false,
    )
    .await;

    Fixture {
        pl_city: base.pl_city,
        de_city: base.de_city,
        operator_alpha,
        operator_beta,
        asn_alpha_id,
        asn_beta_id,
        asn_gamma_id,
        asn_pending_id,
        asn_inactive_id,
    }
}
