//! Shared SQL fixtures and HTTP helpers for the Wave 7 country coverage API
//! and source-gate tests.
//!
//! Every row is synthetic and inserted with SQL; no worker or upstream network
//! is used. The fixture seeds four approved+enabled coverage packs
//! (`ARCEP_COVERAGE`/FR, `OFCOM_CONNECTED_NATIONS`/GB, `RTR_BROADBAND_ATLAS`/AT
//! and `ANACOM_COVERAGE`/PT) with active units (geometry present and NULL),
//! multiple periods, an inactive unit/stat, pending `EU_BROADBAND_COVERAGE`
//! and `IT_AGCOM_COVERAGE` (approved+disabled) rows, and synthetic COVERAGE
//! import runs carrying dataset versions.

use serde_json::Value;
use sqlx::PgPool;

pub const COVERAGE: &str = "/api/infra/v1/network/coverage";
pub const PACKS: &str = "/api/infra/v1/network/coverage/packs";
pub const ANALYTICS: &str = "/api/v1/analytics/network/coverage";
pub const SOURCES: &str = "/api/infra/v1/network/sources";

pub const ARCEP_LICENSE: &str = "Licence Ouverte / Open Licence (Etalab)";
pub const OFCOM_LICENSE: &str = "Open Government Licence v3.0";
pub const RTR_LICENSE: &str = "CC BY 3.0 AT";
pub const ANACOM_LICENSE: &str = "CC BY 4.0";

#[allow(unused_imports)]
pub use super::network_routes::{get, get_error, get_json, logged_in, set_source_gate};

pub fn assert_no_coverage_forbidden(body: &Value) {
    let serialized = serde_json::to_string(body).expect("serialize body");
    for key in [
        "address",
        "address1",
        "postcode",
        "postal_code",
        "lat",
        "lon",
        "latitude",
        "longitude",
        "raw",
        "raw_payload",
        "email",
        "phone",
        "contact",
        "contact_email",
        "contact_phone",
        "ip",
        "ip_address",
        "ipaddr",
        "ipaddr4",
        "ipaddr6",
        "operator_customer",
        "geom",
        "geometry",
        "notes",
        "consent_reference",
        "consent_date",
        "privacy_review",
    ] {
        let needle = format!("\"{key}\"");
        assert!(
            !serialized.contains(&needle),
            "forbidden coverage key {key} leaked: {serialized}"
        );
    }
}

pub struct Fixture {
    pub pending_unit: i64,
    pub disabled_unit: i64,
    pub inactive_unit: i64,
}

#[allow(clippy::too_many_arguments)]
async fn insert_unit(
    pool: &PgPool,
    source_key: &str,
    country_code: &str,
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
             CASE WHEN $6::text IS NULL THEN NULL ELSE ST_GeomFromText($6, 4326) END,
             $7
         ) RETURNING id",
    )
    .bind(source_key)
    .bind(country_code)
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
async fn insert_stat(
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

async fn insert_import_run(
    pool: &PgPool,
    source_key: &str,
    dataset_name: &str,
    dataset_version: Option<&str>,
    status: &str,
    started_at: &str,
) {
    sqlx::query(
        "INSERT INTO network_import_runs (
             source_key, import_kind, dataset_name, dataset_version, status,
             started_at, finished_at
         ) VALUES (
             $1, 'COVERAGE', $2, $3, $4, $5::timestamptz, $5::timestamptz
         )",
    )
    .bind(source_key)
    .bind(dataset_name)
    .bind(dataset_version)
    .bind(status)
    .bind(started_at)
    .execute(pool)
    .await
    .expect("insert coverage import run");
}

pub async fn seed(pool: &PgPool) -> Fixture {
    // Synthetic polygons deliberately cover France/UK/Portugal only as test
    // geometries; no real coverage data is stored.
    let fr_alpha = insert_unit(
        pool,
        "ARCEP_COVERAGE",
        "FR",
        "FR-LAU-1",
        "Testbourg Alpha",
        "LAU",
        Some("MULTIPOLYGON(((2.30 48.80, 2.40 48.80, 2.40 48.90, 2.30 48.90, 2.30 48.80)))"),
        true,
    )
    .await;
    let fr_beta = insert_unit(
        pool,
        "ARCEP_COVERAGE",
        "FR",
        "FR-LAU-2",
        "Testbourg Beta",
        "LAU",
        None,
        true,
    )
    .await;
    let fr_nuts = insert_unit(
        pool,
        "ARCEP_COVERAGE",
        "FR",
        "FR-NUTS-1",
        "Testbourg Region",
        "NUTS",
        None,
        true,
    )
    .await;
    let fr_delta = insert_unit(
        pool,
        "ARCEP_COVERAGE",
        "FR",
        "FR-LAU-3",
        "Testbourg Delta",
        "LAU",
        None,
        true,
    )
    .await;
    let inactive_unit = insert_unit(
        pool,
        "ARCEP_COVERAGE",
        "FR",
        "FR-INACTIVE-1",
        "Testbourg Inactive",
        "LAU",
        None,
        false,
    )
    .await;

    let gb_1 = insert_unit(
        pool,
        "OFCOM_CONNECTED_NATIONS",
        "GB",
        "GB-LAU-1",
        "Testburg",
        "LAU",
        Some("MULTIPOLYGON(((-1.90 52.40, -1.80 52.40, -1.80 52.50, -1.90 52.50, -1.90 52.40)))"),
        true,
    )
    .await;
    let gb_2 = insert_unit(
        pool,
        "OFCOM_CONNECTED_NATIONS",
        "GB",
        "GB-LAU-2",
        "Testburg North",
        "LAU",
        None,
        true,
    )
    .await;
    let gb_country = insert_unit(
        pool,
        "OFCOM_CONNECTED_NATIONS",
        "GB",
        "GB-COUNTRY-1",
        "Testburg Country",
        "COUNTRY",
        None,
        true,
    )
    .await;

    let at_1 = insert_unit(
        pool,
        "RTR_BROADBAND_ATLAS",
        "AT",
        "AT-MUN-1",
        "Testtal",
        "MUNICIPALITY",
        None,
        true,
    )
    .await;
    let at_2 = insert_unit(
        pool,
        "RTR_BROADBAND_ATLAS",
        "AT",
        "AT-MUN-2",
        "Testtal Ost",
        "MUNICIPALITY",
        None,
        true,
    )
    .await;

    let pt_1 = insert_unit(
        pool,
        "ANACOM_COVERAGE",
        "PT",
        "PT-LAU-1",
        "Testópolis",
        "LAU",
        Some("MULTIPOLYGON(((-9.20 38.70, -9.10 38.70, -9.10 38.80, -9.20 38.80, -9.20 38.70)))"),
        true,
    )
    .await;

    let pending_unit = insert_unit(
        pool,
        "EU_BROADBAND_COVERAGE",
        "PL",
        "PL-PENDING-1",
        "Pendingowo",
        "LAU",
        None,
        true,
    )
    .await;
    let disabled_unit = insert_unit(
        pool,
        "IT_AGCOM_COVERAGE",
        "IT",
        "IT-DISABLED-1",
        "Test Italia",
        "LAU",
        None,
        true,
    )
    .await;

    // ARCEP: latest period 2026-09-30 per unit/technology/metric; older
    // 2026-06-30 rows and an inactive future row must not become the default.
    insert_stat(
        pool,
        fr_alpha,
        "ARCEP_COVERAGE",
        "FTTH",
        "COVERAGE_PCT",
        80.0,
        "percent",
        "2026-09-30",
        "PREMISES",
        true,
    )
    .await;
    insert_stat(
        pool,
        fr_alpha,
        "ARCEP_COVERAGE",
        "FTTH",
        "COVERAGE_PCT",
        65.0,
        "percent",
        "2026-06-30",
        "PREMISES",
        true,
    )
    .await;
    insert_stat(
        pool,
        fr_alpha,
        "ARCEP_COVERAGE",
        "5G",
        "COVERAGE_PCT",
        91.0,
        "percent",
        "2026-09-30",
        "PREMISES",
        true,
    )
    .await;
    insert_stat(
        pool,
        fr_beta,
        "ARCEP_COVERAGE",
        "FTTH",
        "COVERAGE_PCT",
        60.0,
        "percent",
        "2026-09-30",
        "PREMISES",
        true,
    )
    .await;
    insert_stat(
        pool,
        fr_beta,
        "ARCEP_COVERAGE",
        "FTTH",
        "COVERAGE_PCT",
        50.0,
        "percent",
        "2026-06-30",
        "PREMISES",
        true,
    )
    .await;
    insert_stat(
        pool,
        fr_beta,
        "ARCEP_COVERAGE",
        "FTTH",
        "COVERAGE_PCT",
        99.0,
        "percent",
        "2026-12-31",
        "PREMISES",
        false,
    )
    .await;
    insert_stat(
        pool,
        fr_nuts,
        "ARCEP_COVERAGE",
        "FTTH",
        "COVERAGE_PCT",
        80.0,
        "percent",
        "2026-09-30",
        "PREMISES",
        true,
    )
    .await;
    insert_stat(
        pool,
        fr_delta,
        "ARCEP_COVERAGE",
        "FTTH",
        "COVERAGE_PCT",
        90.0,
        "percent",
        "2026-09-30",
        "PREMISES",
        true,
    )
    .await;
    insert_stat(
        pool,
        inactive_unit,
        "ARCEP_COVERAGE",
        "FTTH",
        "COVERAGE_PCT",
        99.0,
        "percent",
        "2026-09-30",
        "PREMISES",
        true,
    )
    .await;

    // OFCOM GB.
    insert_stat(
        pool,
        gb_1,
        "OFCOM_CONNECTED_NATIONS",
        "FTTH",
        "COVERAGE_PCT",
        75.0,
        "percent",
        "2026-09-30",
        "PREMISES",
        true,
    )
    .await;
    insert_stat(
        pool,
        gb_2,
        "OFCOM_CONNECTED_NATIONS",
        "FTTH",
        "COVERAGE_PCT",
        85.0,
        "percent",
        "2026-09-30",
        "PREMISES",
        true,
    )
    .await;
    insert_stat(
        pool,
        gb_country,
        "OFCOM_CONNECTED_NATIONS",
        "FTTH",
        "COVERAGE_PCT",
        95.0,
        "percent",
        "2026-09-30",
        "PREMISES",
        true,
    )
    .await;

    // RTR AT.
    insert_stat(
        pool,
        at_1,
        "RTR_BROADBAND_ATLAS",
        "FTTH",
        "COVERAGE_PCT",
        40.0,
        "percent",
        "2026-09-30",
        "PREMISES",
        true,
    )
    .await;
    insert_stat(
        pool,
        at_1,
        "RTR_BROADBAND_ATLAS",
        "GIGABIT",
        "COVERAGE_PCT",
        88.5,
        "percent",
        "2026-09-30",
        "PREMISES",
        true,
    )
    .await;
    insert_stat(
        pool,
        at_2,
        "RTR_BROADBAND_ATLAS",
        "GIGABIT",
        "COVERAGE_PCT",
        66.5,
        "percent",
        "2026-09-30",
        "PREMISES",
        true,
    )
    .await;

    // ANACOM PT.
    insert_stat(
        pool,
        pt_1,
        "ANACOM_COVERAGE",
        "FTTH",
        "COVERAGE_PCT",
        72.0,
        "percent",
        "2026-09-30",
        "PREMISES",
        true,
    )
    .await;
    insert_stat(
        pool,
        pt_1,
        "ANACOM_COVERAGE",
        "FIXED",
        "MAX_DOWNLOAD_MBPS",
        940.5,
        "Mbps",
        "2026-09-30",
        "PREMISES",
        true,
    )
    .await;
    insert_stat(
        pool,
        pt_1,
        "ANACOM_COVERAGE",
        "5G",
        "COVERAGE_PCT",
        95.0,
        "percent",
        "2026-09-30",
        "OUTDOOR",
        true,
    )
    .await;

    // Pending and approved+disabled sources: stored rows must stay hidden.
    insert_stat(
        pool,
        pending_unit,
        "EU_BROADBAND_COVERAGE",
        "FTTH",
        "COVERAGE_PCT",
        99.0,
        "percent",
        "2026-09-30",
        "PREMISES",
        true,
    )
    .await;
    insert_stat(
        pool,
        disabled_unit,
        "IT_AGCOM_COVERAGE",
        "FTTH",
        "COVERAGE_PCT",
        50.0,
        "percent",
        "2026-09-30",
        "PREMISES",
        true,
    )
    .await;

    // Dataset version rows: only the latest SUCCEEDED COVERAGE run per source
    // is exposed; failed or older runs are ignored.
    insert_import_run(
        pool,
        "ARCEP_COVERAGE",
        "arcep-mon-reseau-mobile",
        Some("arcep-2026-q2"),
        "SUCCEEDED",
        "2026-07-01T00:00:00Z",
    )
    .await;
    insert_import_run(
        pool,
        "ARCEP_COVERAGE",
        "arcep-mon-reseau-mobile",
        Some("arcep-2026-q3"),
        "SUCCEEDED",
        "2026-10-01T00:00:00Z",
    )
    .await;
    insert_import_run(
        pool,
        "ARCEP_COVERAGE",
        "arcep-mon-reseau-mobile",
        Some("arcep-2026-q4-failed"),
        "FAILED",
        "2026-12-01T00:00:00Z",
    )
    .await;
    insert_import_run(
        pool,
        "OFCOM_CONNECTED_NATIONS",
        "ofcom-connected-nations",
        Some("ofcom-2026-q3"),
        "SUCCEEDED",
        "2026-10-02T00:00:00Z",
    )
    .await;
    insert_import_run(
        pool,
        "RTR_BROADBAND_ATLAS",
        "rtr-breitbandatlas",
        Some("rtr-2026-q3"),
        "SUCCEEDED",
        "2026-10-03T00:00:00Z",
    )
    .await;
    insert_import_run(
        pool,
        "ANACOM_COVERAGE",
        "anacom-geo-rede-fixa",
        Some("anacom-2026-q3"),
        "SUCCEEDED",
        "2026-10-04T00:00:00Z",
    )
    .await;

    Fixture {
        pending_unit,
        disabled_unit,
        inactive_unit,
    }
}
