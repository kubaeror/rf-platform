//! Shared SQL fixtures and HTTP helpers for the Wave 7 facility energy/context
//! detail and facility-depth analytics API/gate tests.
//!
//! Every row is synthetic and inserted with SQL; no worker or upstream network
//! is used. The seed adds temporary approved sources
//! (`TEST_ENERGY_DISCLOSURE`, `TEST_ENERGY_DISCLOSURE_ALT` and a synthetic
//! metadata-null `TEST_ENERGY_UNKNOWN_METADATA`), active PEERINGDB/OSM
//! facilities, synthetic energy rows (all three provenance values), context
//! rows for all five context types, hidden rows under pending/approved-disabled
//! sources (`EU_EED_DC_REPORTING`, `GLOBAL_ENERGY_MONITOR`,
//! `FACILITY_ENERGY_PUBLIC`, `NLR_ESIF_BENCHMARKS`, `ENTSOE_TRANSPARENCY`) and
//! inactive rows.

use serde_json::Value;
use sqlx::PgPool;

pub const FACILITIES: &str = "/api/infra/v1/network/facilities";
pub const ANALYTICS: &str = "/api/v1/analytics/network/facility-depth";
pub const SOURCES: &str = "/api/infra/v1/network/sources";

pub const ENERGY_SOURCE: &str = "TEST_ENERGY_DISCLOSURE";
pub const ENERGY_SOURCE_ALT: &str = "TEST_ENERGY_DISCLOSURE_ALT";
pub const ENERGY_SOURCE_UNKNOWN_META: &str = "TEST_ENERGY_UNKNOWN_METADATA";

pub const ENERGY_EMPTY_NOTICE: &str = "Brak danych energii/PUE — nie szacujemy.";
pub const OSM_GRID_NOTICE: &str =
    "Odległość do sieci OSM jest przybliżeniem topologicznym, nie gwarancją przyłącza.";
pub const WRI_POWER_PLANT_NOTICE: &str = "Odległość do najbliższej elektrowni (WRI GPPD v1.3.0, 2021) to kontekst — nie gwarancja przyłącza ani dostępnej mocy.";

#[allow(unused_imports)]
pub use super::network_routes::{
    assert_no_forbidden_keys, get, get_error, get_json, logged_in, set_source_gate,
};

pub fn detail_uri(facility_id: i64) -> String {
    format!("{FACILITIES}/{facility_id}")
}

pub fn assert_no_facility_context_forbidden(body: &Value) {
    assert_no_forbidden_keys(body);
    let serialized = serde_json::to_string(body).expect("serialize body");
    for key in [
        "address1",
        "postcode",
        "postal_code",
        "street",
        "ip",
        "ip_address",
        "ipaddr",
        "operator_customer",
        "raw_payload",
        "website",
        "uuid",
        "probe_id",
        "measurement_id",
    ] {
        let needle = format!("\"{key}\"");
        assert!(
            !serialized.contains(&needle),
            "forbidden facility/context key {key} leaked: {serialized}"
        );
    }
}

pub struct Fixture {
    pub facility_pl: i64,
    pub facility_de: i64,
    pub facility_fr: i64,
    pub inactive_facility: i64,
    pub inactive_energy: i64,
    pub inactive_context: i64,
    pub hidden_eu_eed_energy: i64,
    pub hidden_gem_energy: i64,
    pub hidden_public_energy: i64,
    pub hidden_nlr_energy: i64,
    pub hidden_entsoe_context: i64,
    pub hidden_nlr_context: i64,
}

async fn ensure_temp_source(
    pool: &PgPool,
    key: &str,
    category: &str,
    license: Option<&str>,
    attribution: Option<&str>,
    terms_url: Option<&str>,
    privacy_review: Option<&str>,
) {
    sqlx::query(
        "INSERT INTO source_catalog (
             key, name, category, license, attribution, terms_url,
             privacy_review, enabled, auth_mode, key_free, license_status,
             consent_required, data_freshness, refresh_interval_secs,
             daily_budget, stale_after_secs, confidence
         ) VALUES (
             $1, $2, $3, $4, $5, $6, $7, true, 'FREE_NO_KEY', true, 'approved',
             false, 'YEARLY', 31536000, 1, 31536000, 'LOW'
         ) ON CONFLICT (key) DO NOTHING",
    )
    .bind(key)
    .bind(format!("Synthetic test source {key}"))
    .bind(category)
    .bind(license)
    .bind(attribution)
    .bind(terms_url)
    .bind(privacy_review)
    .execute(pool)
    .await
    .expect("insert temporary facility context source");
}

pub async fn ensure_test_sources(pool: &PgPool) {
    ensure_temp_source(
        pool,
        ENERGY_SOURCE,
        "NETWORK_INFRA",
        Some("Test disclosure licence"),
        Some("Synthetic test energy disclosure attribution"),
        Some("https://example.test/terms"),
        Some("Brak danych osobowych; syntetyczny test"),
    )
    .await;
    ensure_temp_source(
        pool,
        ENERGY_SOURCE_ALT,
        "NETWORK_INFRA",
        Some("Test alternate disclosure licence"),
        Some("Synthetic alternate test energy attribution"),
        Some("https://example.test/alt-terms"),
        Some("Brak danych osobowych; syntetyczny test"),
    )
    .await;
    ensure_temp_source(
        pool,
        ENERGY_SOURCE_UNKNOWN_META,
        "DERIVED",
        None,
        None,
        None,
        None,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
async fn insert_facility(
    pool: &PgPool,
    source_key: &str,
    external_id: &str,
    name: &str,
    country_code: &str,
    city_name: Option<&str>,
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
        "INSERT INTO network_facilities (
             source_key, external_id, name, city_name, country_code,
             facility_type, location, location_precision, status, active
         ) VALUES (
             $1, $2, $3, $4, $5, 'DATACENTER',
             CASE WHEN $6::float8 IS NULL OR $7::float8 IS NULL
                  THEN NULL
                  ELSE ST_SetSRID(ST_MakePoint($6, $7), 4326)::geography END,
             $8, $9, $10
         ) RETURNING id",
    )
    .bind(source_key)
    .bind(external_id)
    .bind(name)
    .bind(city_name)
    .bind(country_code)
    .bind(lon)
    .bind(lat)
    .bind(location_precision)
    .bind(status)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert facility")
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_energy(
    pool: &PgPool,
    facility_id: i64,
    source_key: &str,
    metric: &str,
    value: f64,
    unit: &str,
    period_year: i16,
    provenance: &str,
    source_url: Option<&str>,
    active: bool,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_facility_energy (
             facility_id, source_key, metric, value, unit, period_year,
             provenance, source_url, active
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         RETURNING id",
    )
    .bind(facility_id)
    .bind(source_key)
    .bind(metric)
    .bind(value)
    .bind(unit)
    .bind(period_year)
    .bind(provenance)
    .bind(source_url)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert facility energy")
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_context(
    pool: &PgPool,
    facility_id: i64,
    source_key: &str,
    context_type: &str,
    value: f64,
    unit: &str,
    period_year: Option<i16>,
    provenance: &str,
    active: bool,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_facility_context (
             facility_id, source_key, context_type, value, unit, period_year,
             provenance, active
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         RETURNING id",
    )
    .bind(facility_id)
    .bind(source_key)
    .bind(context_type)
    .bind(value)
    .bind(unit)
    .bind(period_year)
    .bind(provenance)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert facility context")
}

pub async fn seed(pool: &PgPool) -> Fixture {
    ensure_test_sources(pool).await;

    let facility_pl = insert_facility(
        pool,
        "PEERINGDB",
        "test:facility:pl",
        "Testowy Obiekt PL",
        "PL",
        Some("Testowo"),
        Some((21.0, 52.0)),
        "EXACT_PUBLIC",
        "ACTIVE",
        true,
    )
    .await;
    let facility_de = insert_facility(
        pool,
        "PEERINGDB",
        "test:facility:de",
        "Testobjekt DE",
        "DE",
        Some("Teststadt"),
        Some((13.4, 52.5)),
        "EXACT_PUBLIC",
        "ACTIVE",
        true,
    )
    .await;
    let facility_fr = insert_facility(
        pool,
        "OSM",
        "test:facility:fr",
        "Objet Test FR",
        "FR",
        None,
        Some((2.35, 48.85)),
        "EXACT_PUBLIC",
        "ACTIVE",
        true,
    )
    .await;
    let inactive_facility = insert_facility(
        pool,
        "PEERINGDB",
        "test:facility:inactive",
        "Nieaktywny Obiekt",
        "PL",
        None,
        None,
        "UNKNOWN",
        "ACTIVE",
        false,
    )
    .await;

    // PL energy: primary approved disclosure source, alternate source, a
    // source with NULL attribution metadata, an inactive row and rows under
    // pending/approved-disabled sources that must stay hidden.
    for (metric, value, unit, year, provenance, source_url) in [
        (
            "PUE",
            1.4,
            "ratio",
            2024,
            "SOURCE",
            Some("https://example.test/disclosures/pl-pue-2024"),
        ),
        (
            "IT_POWER_KW",
            500.0,
            "kW",
            2024,
            "SOURCE",
            Some("https://example.test/disclosures/pl-power-2024"),
        ),
        ("IT_POWER_KW", 450.0, "kW", 2023, "SELF_REPORTED", None),
        (
            "PUE",
            1.5,
            "ratio",
            2023,
            "OPERATOR_DISCLOSURE",
            Some("https://example.test/disclosures/pl-pue-2023"),
        ),
    ] {
        insert_energy(
            pool,
            facility_pl,
            ENERGY_SOURCE,
            metric,
            value,
            unit,
            year,
            provenance,
            source_url,
            true,
        )
        .await;
    }
    insert_energy(
        pool,
        facility_pl,
        ENERGY_SOURCE_ALT,
        "PUE",
        1.6,
        "ratio",
        2024,
        "SELF_REPORTED",
        None,
        true,
    )
    .await;
    insert_energy(
        pool,
        facility_pl,
        ENERGY_SOURCE_ALT,
        "WATER_M3_YEAR",
        12000.0,
        "m3",
        2024,
        "SOURCE",
        Some("https://example.test/disclosures/pl-water"),
        true,
    )
    .await;
    insert_energy(
        pool,
        facility_pl,
        ENERGY_SOURCE_UNKNOWN_META,
        "REF",
        0.5,
        "ratio",
        2024,
        "SELF_REPORTED",
        None,
        true,
    )
    .await;
    let inactive_energy = insert_energy(
        pool,
        facility_pl,
        ENERGY_SOURCE,
        "PUE",
        1.1,
        "ratio",
        2022,
        "SOURCE",
        Some("https://example.test/disclosures/pl-pue-2022"),
        false,
    )
    .await;

    let hidden_eu_eed_energy = insert_energy(
        pool,
        facility_pl,
        "EU_EED_DC_REPORTING",
        "PUE",
        1.05,
        "ratio",
        2024,
        "SOURCE",
        None,
        true,
    )
    .await;
    let hidden_gem_energy = insert_energy(
        pool,
        facility_pl,
        "GLOBAL_ENERGY_MONITOR",
        "IT_POWER_KW",
        999.0,
        "kW",
        2024,
        "SOURCE",
        None,
        true,
    )
    .await;
    let hidden_public_energy = insert_energy(
        pool,
        facility_pl,
        "FACILITY_ENERGY_PUBLIC",
        "PUE",
        1.3,
        "ratio",
        2024,
        "OPERATOR_DISCLOSURE",
        Some("https://example.test/disclosures/pl-public-pue"),
        true,
    )
    .await;
    let hidden_nlr_energy = insert_energy(
        pool,
        facility_pl,
        "NLR_ESIF_BENCHMARKS",
        "PUE",
        1.25,
        "ratio",
        2024,
        "SOURCE",
        None,
        true,
    )
    .await;

    // DE energy.
    insert_energy(
        pool,
        facility_de,
        ENERGY_SOURCE,
        "PUE",
        1.2,
        "ratio",
        2024,
        "SOURCE",
        Some("https://example.test/disclosures/de-pue-2024"),
        true,
    )
    .await;
    insert_energy(
        pool,
        facility_de,
        ENERGY_SOURCE,
        "IT_POWER_KW",
        300.0,
        "kW",
        2024,
        "OPERATOR_DISCLOSURE",
        None,
        true,
    )
    .await;
    insert_energy(
        pool,
        facility_de,
        ENERGY_SOURCE,
        "PUE",
        1.1,
        "ratio",
        2023,
        "SOURCE",
        None,
        false,
    )
    .await;

    // PL context: all five context types from the approved sources.
    insert_context(
        pool,
        facility_pl,
        "OSM",
        "GRID_PROXIMITY",
        1.2,
        "km",
        Some(2024),
        "DERIVED",
        true,
    )
    .await;
    insert_context(
        pool,
        facility_pl,
        "WRI_POWER_PLANTS",
        "POWER_PLANT_PROXIMITY",
        8.4,
        "km",
        Some(2021),
        "DERIVED",
        true,
    )
    .await;
    insert_context(
        pool,
        facility_pl,
        "WRI_AQUEDUCT",
        "WATER_RISK",
        2.1,
        "score",
        Some(2024),
        "SOURCE",
        true,
    )
    .await;
    insert_context(
        pool,
        facility_pl,
        "GLOBAL_SOLAR_ATLAS",
        "SOLAR_PVOUT",
        3.2,
        "kWh/kWp/day",
        Some(2024),
        "SOURCE",
        true,
    )
    .await;
    insert_context(
        pool,
        facility_pl,
        "GLOBAL_WIND_ATLAS",
        "WIND_POWER_DENSITY",
        420.0,
        "W/m2",
        Some(2024),
        "SOURCE",
        true,
    )
    .await;
    let inactive_context = insert_context(
        pool,
        facility_pl,
        "OSM",
        "GRID_PROXIMITY",
        9.0,
        "km",
        Some(2023),
        "DERIVED",
        false,
    )
    .await;
    let hidden_entsoe_context = insert_context(
        pool,
        facility_pl,
        "ENTSOE_TRANSPARENCY",
        "GRID_PROXIMITY",
        0.5,
        "km",
        Some(2024),
        "DERIVED",
        true,
    )
    .await;
    let hidden_nlr_context = insert_context(
        pool,
        facility_pl,
        "NLR_ESIF_BENCHMARKS",
        "WATER_RISK",
        9.9,
        "score",
        Some(2024),
        "SOURCE",
        true,
    )
    .await;

    // DE context: GRID_PROXIMITY, WATER_RISK with known and NULL year.
    insert_context(
        pool,
        facility_de,
        "OSM",
        "GRID_PROXIMITY",
        2.0,
        "km",
        Some(2024),
        "DERIVED",
        true,
    )
    .await;
    insert_context(
        pool,
        facility_de,
        "WRI_AQUEDUCT",
        "WATER_RISK",
        3.0,
        "score",
        Some(2024),
        "SOURCE",
        true,
    )
    .await;
    insert_context(
        pool,
        facility_de,
        "WRI_AQUEDUCT",
        "WATER_RISK",
        2.5,
        "score",
        None,
        "SOURCE",
        true,
    )
    .await;

    Fixture {
        facility_pl,
        facility_de,
        facility_fr,
        inactive_facility,
        inactive_energy,
        inactive_context,
        hidden_eu_eed_energy,
        hidden_gem_energy,
        hidden_public_energy,
        hidden_nlr_energy,
        hidden_entsoe_context,
        hidden_nlr_context,
    }
}

pub async fn source_state(
    pool: &PgPool,
    key: &str,
) -> (
    bool,
    String,
    bool,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    sqlx::query_as(
        "SELECT enabled, license_status, consent_required, consent_reference,
                consent_date::text, privacy_review
         FROM source_catalog WHERE key = $1",
    )
    .bind(key)
    .fetch_one(pool)
    .await
    .expect("source state")
}
