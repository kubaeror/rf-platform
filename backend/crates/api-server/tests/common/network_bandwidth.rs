//! Shared SQL fixtures for the Wave 7 network bandwidth analytics tests.
//!
//! Reuses the Wave 6 network fixture for cities and the active PeeringDB IXP
//! with its 140000/100000 Mbps declared/operational member (plus an inactive
//! member and a pending `TEST_PENDING` member), then adds two years of country
//! bandwidth, M-Lab/Ookla measured performance samples, pending and inactive
//! rows. Every row is synthetic and inserted with SQL; no worker or upstream
//! network is used.

use sqlx::PgPool;

use super::network;

pub const BANDWIDTH: &str = "/api/v1/analytics/network/bandwidth";
pub const SOURCES: &str = "/api/infra/v1/network/sources";

#[allow(unused_imports)]
pub use super::network_routes::{assert_no_forbidden_keys, get, get_error, get_json, logged_in};

pub struct Fixture {
    pub pl_city: i64,
    pub de_city: i64,
}

#[allow(clippy::too_many_arguments)]
async fn insert_bandwidth(
    pool: &PgPool,
    source_key: &str,
    country_code: &str,
    year: i16,
    indicator: &str,
    value: f64,
    unit: &str,
    active: bool,
) {
    sqlx::query(
        "INSERT INTO network_country_bandwidth (
             source_key, country_code, year, indicator, value, unit, active
         ) VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(source_key)
    .bind(country_code)
    .bind(year)
    .bind(indicator)
    .bind(value)
    .bind(unit)
    .bind(active)
    .execute(pool)
    .await
    .expect("insert country bandwidth");
}

#[allow(clippy::too_many_arguments)]
async fn insert_performance(
    pool: &PgPool,
    source_key: &str,
    country_code: &str,
    city_id: Option<i64>,
    city_name: Option<&str>,
    operator_id: Option<i64>,
    operator_key: &str,
    operator_name: Option<&str>,
    network_kind: &str,
    period_start: &str,
    period_end: &str,
    sample_count: i64,
    median_download_mbps: Option<f64>,
    median_upload_mbps: Option<f64>,
    median_latency_ms: Option<f64>,
    active: bool,
) {
    sqlx::query(
        "INSERT INTO network_performance_samples (
             source_key, country_code, city_id, city_name, operator_id,
             operator_key, operator_name, network_kind, period_start,
             period_end, sample_count, median_download_mbps,
             median_upload_mbps, median_latency_ms, active
         ) VALUES (
             $1, $2, $3, $4, $5, $6, $7, $8, $9::date, $10::date, $11,
             $12, $13, $14, $15
         )",
    )
    .bind(source_key)
    .bind(country_code)
    .bind(city_id)
    .bind(city_name)
    .bind(operator_id)
    .bind(operator_key)
    .bind(operator_name)
    .bind(network_kind)
    .bind(period_start)
    .bind(period_end)
    .bind(sample_count)
    .bind(median_download_mbps)
    .bind(median_upload_mbps)
    .bind(median_latency_ms)
    .bind(active)
    .execute(pool)
    .await
    .expect("insert performance sample");
}

pub async fn seed(pool: &PgPool) -> Fixture {
    let base = network::seed(pool).await;

    // Two years, two indicators for PL and one latest year for DE.
    insert_bandwidth(
        pool,
        "WORLD_BANK_BANDWIDTH",
        "PL",
        2023,
        "IT.NET.BNDW",
        100.0,
        "Mbps",
        true,
    )
    .await;
    insert_bandwidth(
        pool,
        "WORLD_BANK_BANDWIDTH",
        "PL",
        2023,
        "IT.NET.BNDW.PC",
        0.1,
        "bps_per_user",
        true,
    )
    .await;
    insert_bandwidth(
        pool,
        "WORLD_BANK_BANDWIDTH",
        "PL",
        2024,
        "IT.NET.BNDW",
        1234.5,
        "Mbps",
        true,
    )
    .await;
    insert_bandwidth(
        pool,
        "WORLD_BANK_BANDWIDTH",
        "PL",
        2024,
        "IT.NET.BNDW.PC",
        0.42,
        "bps_per_user",
        true,
    )
    .await;
    insert_bandwidth(
        pool,
        "WORLD_BANK_BANDWIDTH",
        "DE",
        2024,
        "IT.NET.BNDW",
        500.0,
        "Mbps",
        true,
    )
    .await;
    insert_bandwidth(
        pool,
        "WORLD_BANK_BANDWIDTH",
        "DE",
        2024,
        "IT.NET.BNDW.PC",
        0.25,
        "bps_per_user",
        true,
    )
    .await;
    // Older ITU DataHub rows for the same countries; latest default remains
    // World Bank 2024, while source=ITU_DATAHUB_BANDWIDTH selects these.
    insert_bandwidth(
        pool,
        "ITU_DATAHUB_BANDWIDTH",
        "PL",
        2022,
        "IT.NET.BNDW",
        900.0,
        "Mbps",
        true,
    )
    .await;
    insert_bandwidth(
        pool,
        "ITU_DATAHUB_BANDWIDTH",
        "PL",
        2022,
        "IT.NET.BNDW.PC",
        0.9,
        "bps_per_user",
        true,
    )
    .await;
    insert_bandwidth(
        pool,
        "ITU_DATAHUB_BANDWIDTH",
        "DE",
        2022,
        "IT.NET.BNDW",
        450.0,
        "Mbps",
        true,
    )
    .await;
    insert_bandwidth(
        pool,
        "ITU_DATAHUB_BANDWIDTH",
        "DE",
        2022,
        "IT.NET.BNDW.PC",
        0.45,
        "bps_per_user",
        true,
    )
    .await;
    // Hidden rows: pending source and an inactive World Bank row.
    insert_bandwidth(
        pool,
        "TEST_PENDING",
        "PL",
        2025,
        "IT.NET.BNDW",
        99999.0,
        "Mbps",
        true,
    )
    .await;
    insert_bandwidth(
        pool,
        "WORLD_BANK_BANDWIDTH",
        "PL",
        2025,
        "IT.NET.BNDW.PC",
        99.0,
        "bps_per_user",
        false,
    )
    .await;

    let operator_id: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM network_operators
         WHERE source_key = 'PEERINGDB' AND asn = 64500 AND active
         LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .expect("lookup operator");

    // Measured samples: M-Lab (ALL) and Ookla (FIXED/MOBILE), two countries.
    insert_performance(
        pool,
        "MLAB_NDT",
        "PL",
        Some(base.pl_city),
        Some("Warszawa"),
        operator_id,
        "asn:64500",
        Some("Test Network"),
        "ALL",
        "2026-01-01",
        "2026-01-31",
        250,
        Some(150.5),
        Some(50.25),
        Some(18.5),
        true,
    )
    .await;
    insert_performance(
        pool,
        "MLAB_NDT",
        "DE",
        Some(base.de_city),
        Some("Berlin"),
        None,
        "",
        None,
        "ALL",
        "2026-01-01",
        "2026-01-31",
        150,
        Some(90.0),
        None,
        Some(25.0),
        true,
    )
    .await;
    insert_performance(
        pool,
        "OOKLA_OPEN",
        "PL",
        Some(base.pl_city),
        Some("Warszawa"),
        None,
        "name:orange",
        Some("Orange"),
        "FIXED",
        "2026-01-01",
        "2026-03-31",
        400,
        Some(200.0),
        Some(80.0),
        Some(12.0),
        true,
    )
    .await;
    insert_performance(
        pool,
        "OOKLA_OPEN",
        "DE",
        Some(base.de_city),
        Some("Berlin"),
        None,
        "name:telekom",
        Some("Telekom"),
        "MOBILE",
        "2026-01-01",
        "2026-03-31",
        180,
        Some(60.0),
        Some(20.0),
        Some(30.0),
        true,
    )
    .await;
    // Hidden rows: pending source and inactive M-Lab sample.
    insert_performance(
        pool,
        "TEST_PENDING",
        "PL",
        Some(base.pl_city),
        Some("Warszawa"),
        None,
        "name:pending",
        Some("Pending"),
        "ALL",
        "2026-04-01",
        "2026-04-30",
        500,
        Some(9999.0),
        Some(9999.0),
        Some(1.0),
        true,
    )
    .await;
    insert_performance(
        pool,
        "MLAB_NDT",
        "DE",
        Some(base.de_city),
        Some("Berlin"),
        None,
        "asn:64599",
        Some("Inactive"),
        "ALL",
        "2026-02-01",
        "2026-02-28",
        120,
        Some(1.0),
        Some(1.0),
        Some(1.0),
        false,
    )
    .await;

    Fixture {
        pl_city: base.pl_city,
        de_city: base.de_city,
    }
}
