//! Shared fixtures and HTTP helpers for the Wave 7 outage, network metric and
//! IXP traffic API/gate tests.
//!
//! Every row is synthetic and inserted with SQL; no worker or upstream network
//! is used. The seed reuses the Wave 6 network fixture for PL/DE cities, adds
//! two approved PCH IXP catalog rows, a RouteViews ASN used only to map an ASN
//! metric to PL, approved Cloudflare Radar outages/metrics, OONI anomaly
//! metrics, PCH traffic samples, pending IODA/IXP/ISOC/test rows and inactive
//! rows. Optional temporary consent traffic sources are created only inside
//! the tests that exercise them.

use serde_json::Value;
use sqlx::PgPool;

use super::network;

pub const OUTAGES: &str = "/api/infra/v1/network/outages";
pub const ANALYTICS: &str = "/api/v1/analytics/network/outages";
pub const IXP_TRAFFIC: &str = "/api/v1/analytics/network/ixp-traffic";
pub const SOURCES: &str = "/api/infra/v1/network/sources";

pub const RANGE: &str = "from=2026-12-01&to=2026-12-31";
pub const CLOUDFLARE_RADAR_SAMPLE_NOTICE: &str = "Dane Cloudflare Radar pochodzą z próbki sieci Cloudflare — nie są pełnym obrazem Internetu; brak zdarzenia nie oznacza braku awarii.";
pub const OONI_ANOMALY_NOTICE: &str = "Dane OONI to zagregowane wskaźniki anomalii — nie potwierdzona awaria; CC BY-NC-SA 4.0, tylko niekomercyjnie.";
pub const PCH_TRAFFIC_UNIT_NOTICE: &str = "PCH IXP Directory: publiczne statystyki tylko po weryfikacji jednostki/okresu; brak danych = brak wartości.";
pub const IXP_TRAFFIC_PENDING_NOTICE: &str =
    "Statystyki IXP_OPTIONAL: wymagana umowa i pisemna zgoda.";

#[allow(unused_imports)]
pub use super::network_routes::{
    assert_no_forbidden_keys, get, get_error, get_json, logged_in, set_source_gate,
};

pub fn assert_no_outage_forbidden(body: &Value) {
    assert_no_forbidden_keys(body);
    let serialized = serde_json::to_string(body).expect("serialize body");
    for key in [
        "ip",
        "ip_address",
        "ipaddr",
        "ipaddr4",
        "ipaddr6",
        "peer_ip",
        "uuid",
        "probe",
        "probe_id",
        "measurement_id",
        "raw_payload",
        "url",
        "test_url",
        "input",
        "contact_email",
        "contact_phone",
        "consent_reference",
        "consent_date",
        "privacy_review",
    ] {
        let needle = format!("\"{key}\"");
        assert!(
            !serialized.contains(&needle),
            "forbidden outage key {key} leaked: {serialized}"
        );
    }
}

pub struct Fixture {
    pub pl_city: i64,
    pub de_city: i64,
    pub pch_ixp_pl: i64,
    pub pch_ixp_de: i64,
    pub outage_pl_id: i64,
    pub outage_asn_id: i64,
    pub ioda_outage_id: i64,
}

#[allow(clippy::too_many_arguments)]
async fn insert_ixp(
    pool: &PgPool,
    external_id: &str,
    name: &str,
    city_id: i64,
    city_name: &str,
    country: &str,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_ixps (
             source_key, external_id, name, city_id, city_name, country_code,
             location, location_precision, status, net_count, fac_count, active
         ) VALUES (
             'PCH_IXP_DIRECTORY', $1, $2, $3, $4, $5,
             NULL, 'UNKNOWN', 'ACTIVE', 10, 2, true
         ) RETURNING id",
    )
    .bind(external_id)
    .bind(name)
    .bind(city_id)
    .bind(city_name)
    .bind(country)
    .fetch_one(pool)
    .await
    .expect("insert PCH IXP")
}

#[allow(clippy::too_many_arguments)]
async fn insert_outage(
    pool: &PgPool,
    source_key: &str,
    external_id: &str,
    title: &str,
    scope: &str,
    country_code: Option<&str>,
    asn: Option<i64>,
    city_id: Option<i64>,
    ixp_id: Option<i64>,
    severity: Option<&str>,
    started_at: Option<&str>,
    ended_at: Option<&str>,
    detected_at: &str,
    source_url: Option<&str>,
    active: bool,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, country_code, asn,
             city_id, ixp_id, severity, started_at, ended_at, detected_at,
             source_url, active
         ) VALUES (
             $1, $2, $3, $4, $5, $6, $7, $8, $9,
             $10::timestamptz, $11::timestamptz, $12::timestamptz, $13, $14
         ) RETURNING id",
    )
    .bind(source_key)
    .bind(external_id)
    .bind(title)
    .bind(scope)
    .bind(country_code)
    .bind(asn)
    .bind(city_id)
    .bind(ixp_id)
    .bind(severity)
    .bind(started_at)
    .bind(ended_at)
    .bind(detected_at)
    .bind(source_url)
    .bind(active)
    .fetch_one(pool)
    .await
    .expect("insert outage event")
}

#[allow(clippy::too_many_arguments)]
async fn insert_metric(
    pool: &PgPool,
    source_key: &str,
    scope: &str,
    entity_code: &str,
    metric: &str,
    period_start: &str,
    period_end: &str,
    value: f64,
    unit: &str,
    active: bool,
) {
    sqlx::query(
        "INSERT INTO network_network_metrics (
             source_key, scope, entity_code, metric, period_start, period_end,
             value, unit, active
         ) VALUES (
             $1, $2, $3, $4, $5::timestamptz, $6::timestamptz, $7, $8, $9
         )",
    )
    .bind(source_key)
    .bind(scope)
    .bind(entity_code)
    .bind(metric)
    .bind(period_start)
    .bind(period_end)
    .bind(value)
    .bind(unit)
    .bind(active)
    .execute(pool)
    .await
    .expect("insert network metric");
}

#[allow(clippy::too_many_arguments)]
async fn insert_ixp_sample(
    pool: &PgPool,
    source_key: &str,
    ixp_id: Option<i64>,
    ixp_external_id: &str,
    metric: &str,
    period_start: &str,
    period_end: &str,
    value: f64,
    sample_kind: &str,
    active: bool,
) {
    sqlx::query(
        "INSERT INTO network_ixp_traffic_samples (
             source_key, ixp_id, ixp_external_id, metric, period_start,
             period_end, value, sample_kind, active
         ) VALUES (
             $1, $2, $3, $4, $5::date, $6::date, $7, $8, $9
         )",
    )
    .bind(source_key)
    .bind(ixp_id)
    .bind(ixp_external_id)
    .bind(metric)
    .bind(period_start)
    .bind(period_end)
    .bind(value)
    .bind(sample_kind)
    .bind(active)
    .execute(pool)
    .await
    .expect("insert IXP traffic sample");
}

pub async fn seed(pool: &PgPool) -> Fixture {
    let base = network::seed(pool).await;

    let pch_ixp_pl = insert_ixp(
        pool,
        "ix:pl-waw",
        "PCH IXP Warszawa",
        base.pl_city,
        "Warszawa",
        "PL",
    )
    .await;
    let pch_ixp_de = insert_ixp(
        pool,
        "ix:de-fra",
        "PCH IXP Frankfurt",
        base.de_city,
        "Berlin",
        "DE",
    )
    .await;

    // Minimal gated ASN so the OONI ASN metric can be resolved to PL through
    // the approved RouteViews source.
    sqlx::query(
        "INSERT INTO network_asns (
             asn, name, normalized_name, country_code, source_key, active
         ) VALUES (64500, 'Test ASN', 'test asn', 'PL', 'ROUTEVIEWS', true)",
    )
    .execute(pool)
    .await
    .expect("insert ASN for metric mapping");

    let outage_pl_id = insert_outage(
        pool,
        "CLOUDFLARE_RADAR",
        "cf:outage:pl",
        "Cloudflare outage PL",
        "COUNTRY",
        Some("PL"),
        None,
        Some(base.pl_city),
        Some(pch_ixp_pl),
        Some("HIGH"),
        Some("2026-12-18T10:00:00Z"),
        None,
        "2026-12-18T10:05:00Z",
        Some("https://radar.cloudflare.com/outages/cf-outage-pl"),
        true,
    )
    .await;
    let outage_asn_id = insert_outage(
        pool,
        "CLOUDFLARE_RADAR",
        "cf:outage:asn",
        "Cloudflare ASN outage",
        "ASN",
        Some("DE"),
        Some(64_500),
        None,
        None,
        Some("MEDIUM"),
        Some("2026-12-17T07:30:00Z"),
        Some("2026-12-17T09:00:00Z"),
        "2026-12-17T08:00:00Z",
        None,
        true,
    )
    .await;
    // Outside the December range.
    insert_outage(
        pool,
        "CLOUDFLARE_RADAR",
        "cf:outage:old",
        "Cloudflare old outage",
        "COUNTRY",
        Some("PL"),
        None,
        None,
        None,
        None,
        None,
        None,
        "2025-11-01T00:00:00Z",
        None,
        true,
    )
    .await;
    // Inactive row must stay hidden.
    insert_outage(
        pool,
        "CLOUDFLARE_RADAR",
        "cf:outage:inactive",
        "Cloudflare inactive outage",
        "COUNTRY",
        Some("PL"),
        None,
        None,
        None,
        None,
        None,
        None,
        "2026-12-19T00:00:00Z",
        None,
        false,
    )
    .await;
    let ioda_outage_id = insert_outage(
        pool,
        "IODA",
        "ioda:outage:pl",
        "IODA outage PL",
        "COUNTRY",
        Some("PL"),
        None,
        None,
        None,
        Some("HIGH"),
        None,
        None,
        "2026-12-16T12:00:00Z",
        None,
        true,
    )
    .await;
    insert_outage(
        pool,
        "ISOC_PULSE",
        "isoc:outage:pl",
        "ISOC Pulse pending outage",
        "COUNTRY",
        Some("PL"),
        None,
        None,
        None,
        None,
        None,
        None,
        "2026-12-15T12:00:00Z",
        None,
        true,
    )
    .await;
    insert_outage(
        pool,
        "TEST_PENDING",
        "test:outage:pl",
        "Pending test outage",
        "COUNTRY",
        Some("PL"),
        None,
        None,
        None,
        None,
        None,
        None,
        "2026-12-14T12:00:00Z",
        None,
        true,
    )
    .await;

    // Cloudflare quality/latency metrics (two PL quality points plus PL/DE
    // latency) and OONI ANOMALY_INDEX country + ASN metrics.
    insert_metric(
        pool,
        "CLOUDFLARE_RADAR",
        "COUNTRY",
        "PL",
        "QUALITY_INDEX",
        "2026-12-16T00:00:00Z",
        "2026-12-17T00:00:00Z",
        3.9,
        "index",
        true,
    )
    .await;
    insert_metric(
        pool,
        "CLOUDFLARE_RADAR",
        "COUNTRY",
        "PL",
        "QUALITY_INDEX",
        "2026-12-17T00:00:00Z",
        "2026-12-18T00:00:00Z",
        4.1,
        "index",
        true,
    )
    .await;
    insert_metric(
        pool,
        "CLOUDFLARE_RADAR",
        "COUNTRY",
        "PL",
        "LATENCY_MS",
        "2026-12-17T00:00:00Z",
        "2026-12-18T00:00:00Z",
        12.5,
        "ms",
        true,
    )
    .await;
    insert_metric(
        pool,
        "CLOUDFLARE_RADAR",
        "COUNTRY",
        "DE",
        "LATENCY_MS",
        "2026-12-18T00:00:00Z",
        "2026-12-19T00:00:00Z",
        20.0,
        "ms",
        true,
    )
    .await;
    insert_metric(
        pool,
        "OONI",
        "COUNTRY",
        "PL",
        "ANOMALY_INDEX",
        "2026-12-15T00:00:00Z",
        "2026-12-16T00:00:00Z",
        12.5,
        "percent",
        true,
    )
    .await;
    insert_metric(
        pool,
        "OONI",
        "ASN",
        "64500",
        "ANOMALY_INDEX",
        "2026-12-17T00:00:00Z",
        "2026-12-18T00:00:00Z",
        30.0,
        "percent",
        true,
    )
    .await;
    // Old, inactive and pending-source metrics must be hidden.
    insert_metric(
        pool,
        "CLOUDFLARE_RADAR",
        "COUNTRY",
        "PL",
        "QUALITY_INDEX",
        "2025-11-01T00:00:00Z",
        "2025-11-02T00:00:00Z",
        1.0,
        "index",
        true,
    )
    .await;
    insert_metric(
        pool,
        "CLOUDFLARE_RADAR",
        "COUNTRY",
        "PL",
        "LATENCY_MS",
        "2026-12-19T00:00:00Z",
        "2026-12-20T00:00:00Z",
        999.0,
        "ms",
        false,
    )
    .await;
    insert_metric(
        pool,
        "TEST_PENDING",
        "COUNTRY",
        "PL",
        "ANOMALY_INDEX",
        "2026-12-17T00:00:00Z",
        "2026-12-18T00:00:00Z",
        99.0,
        "percent",
        true,
    )
    .await;

    // PCH traffic samples: PL avg/peak and DE 95th, plus hidden old/inactive
    // and pending IXP_TRAFFIC_OPTIONAL rows.
    insert_ixp_sample(
        pool,
        "PCH_IXP_DIRECTORY",
        Some(pch_ixp_pl),
        "ix:pl-waw",
        "TRAFFIC_GBPS_AVG",
        "2026-12-01",
        "2026-12-02",
        123.456,
        "PUBLIC_STATS",
        true,
    )
    .await;
    insert_ixp_sample(
        pool,
        "PCH_IXP_DIRECTORY",
        Some(pch_ixp_pl),
        "ix:pl-waw",
        "TRAFFIC_GBPS_PEAK",
        "2026-12-02",
        "2026-12-03",
        200.5,
        "PUBLIC_STATS",
        true,
    )
    .await;
    insert_ixp_sample(
        pool,
        "PCH_IXP_DIRECTORY",
        Some(pch_ixp_de),
        "ix:de-fra",
        "TRAFFIC_GBPS_95TH",
        "2026-12-01",
        "2026-12-02",
        88.0,
        "PUBLIC_STATS",
        true,
    )
    .await;
    insert_ixp_sample(
        pool,
        "PCH_IXP_DIRECTORY",
        Some(pch_ixp_pl),
        "ix:pl-waw",
        "TRAFFIC_GBPS_95TH",
        "2025-11-01",
        "2025-11-02",
        10.0,
        "PUBLIC_STATS",
        true,
    )
    .await;
    insert_ixp_sample(
        pool,
        "PCH_IXP_DIRECTORY",
        Some(pch_ixp_pl),
        "ix:pl-waw",
        "TRAFFIC_GBPS_AVG",
        "2026-12-04",
        "2026-12-05",
        999.0,
        "PUBLIC_STATS",
        false,
    )
    .await;
    insert_ixp_sample(
        pool,
        "IXP_TRAFFIC_OPTIONAL",
        Some(pch_ixp_pl),
        "ix:pl-waw",
        "TRAFFIC_GBPS_AVG",
        "2026-12-01",
        "2026-12-02",
        999.0,
        "CUSTOMER_SCOPED",
        true,
    )
    .await;
    insert_ixp_sample(
        pool,
        "TEST_PENDING",
        Some(pch_ixp_pl),
        "ix:pl-waw",
        "TRAFFIC_GBPS_AVG",
        "2026-12-01",
        "2026-12-02",
        999.0,
        "PUBLIC_STATS",
        true,
    )
    .await;

    Fixture {
        pl_city: base.pl_city,
        de_city: base.de_city,
        pch_ixp_pl,
        pch_ixp_de,
        outage_pl_id,
        outage_asn_id,
        ioda_outage_id,
    }
}

/// Inserts a temporary approved+enabled consent-required traffic source with
/// one active sample. Only used by tests that verify approved+consent traffic
/// sources are exposed while pending `IXP_TRAFFIC_OPTIONAL` stays hidden.
pub async fn insert_temp_consent_traffic_source(pool: &PgPool, fixture: &Fixture) {
    sqlx::query(
        "INSERT INTO source_catalog (
             key, name, category, license, attribution, terms_url,
             privacy_review, enabled, auth_mode, key_free, license_status,
             consent_required, consent_reference, consent_date,
             data_freshness, refresh_interval_secs, daily_budget,
             stale_after_secs, confidence
         ) VALUES (
             'TEST_IXP_TRAFFIC', 'Test IXP traffic source', 'NETWORK_INFRA',
             'Test licence', 'Test attribution', 'https://example.test/terms',
             'Brak danych osobowych; test', true, 'FREE_NO_KEY', true,
             'approved', true, 'TEST-CONSENT-IXP', '2026-12-01',
             'WEEKLY', 3600, 4, 1209600, 'LOW'
         )",
    )
    .execute(pool)
    .await
    .expect("insert temporary consent traffic source");

    insert_ixp_sample(
        pool,
        "TEST_IXP_TRAFFIC",
        Some(fixture.pch_ixp_pl),
        "ix:pl-waw",
        "TRAFFIC_GBPS_AVG",
        "2026-12-03",
        "2026-12-04",
        42.5,
        "CUSTOMER_SCOPED",
        true,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_temp_traffic_source(
    pool: &PgPool,
    fixture: &Fixture,
    key: &str,
    consent_required: bool,
    consent_reference: Option<&str>,
    consent_date: Option<&str>,
    value: f64,
    sample_kind: &str,
) {
    sqlx::query(
        "INSERT INTO source_catalog (
             key, name, category, license, attribution, terms_url,
             privacy_review, enabled, auth_mode, key_free, license_status,
             consent_required, consent_reference, consent_date,
             data_freshness, refresh_interval_secs, daily_budget,
             stale_after_secs, confidence
         ) VALUES (
             $1, 'Test IXP traffic source', 'NETWORK_INFRA',
             'Test licence', 'Test attribution', 'https://example.test/terms',
             'Brak danych osobowych; test', true, 'FREE_NO_KEY', true,
             'approved', $2, $3, $4::date,
             'WEEKLY', 3600, 4, 1209600, 'LOW'
         )",
    )
    .bind(key)
    .bind(consent_required)
    .bind(consent_reference)
    .bind(consent_date)
    .execute(pool)
    .await
    .expect("insert temporary traffic source");

    insert_extra_ixp_sample(
        pool,
        fixture,
        key,
        "TRAFFIC_GBPS_AVG",
        "2026-12-10",
        "2026-12-11",
        value,
        sample_kind,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_extra_ixp_sample(
    pool: &PgPool,
    fixture: &Fixture,
    source_key: &str,
    metric: &str,
    period_start: &str,
    period_end: &str,
    value: f64,
    sample_kind: &str,
) {
    insert_ixp_sample(
        pool,
        source_key,
        Some(fixture.pch_ixp_pl),
        "ix:pl-waw",
        metric,
        period_start,
        period_end,
        value,
        sample_kind,
        true,
    )
    .await;
}

pub async fn insert_recent_cloudflare_outage(pool: &PgPool, external_id: &str) {
    sqlx::query(
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, country_code,
             detected_at, active
         ) VALUES (
             'CLOUDFLARE_RADAR', $1, 'Cloudflare recent outage', 'COUNTRY', 'PL',
             now() - interval '1 day', true
         )",
    )
    .bind(external_id)
    .execute(pool)
    .await
    .expect("insert recent outage");
}
