//! Wave 7 gated outage, network quality/traffic metric and IXP traffic query
//! layer.
//!
//! Every outage event, metric, metric-to-ASN country mapping, IXP traffic
//! sample, city/IXP name relation and source-selection query joins
//! `source_catalog` with `enabled AND license_status = 'approved'` and the
//! written-consent condition for `consent_required` sources. Consent-gated
//! sources (`IODA`, `IXP_TRAFFIC_OPTIONAL`, and temporary test sources) also
//! require non-empty `consent_reference` and `consent_date` evidence. Pending,
//! disabled and rejected sources therefore contribute zero rows, zero
//! aggregates and false availability flags.
//!
//! Only allowlisted fields are selected: no raw payloads, IP addresses,
//! probe/measurement identifiers, e-mail addresses, phone numbers, contacts,
//! consent references, notes or arbitrary URLs. `source_url` is the stored
//! allowlisted reference field from the outage event and is never fabricated.
//! IXP traffic samples are never joined with PeeringDB declared port capacity.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgPool;
use sqlx::postgres::Postgres;
use sqlx::{AssertSqlSafe, QueryBuilder};

use super::network::list_sources;
use super::network_curation::{resolved_target_sql, visible_clause};
use super::query_error;
use crate::db::stations::Pagination;
use crate::error::ApiError;
use crate::models::{
    NetworkIxpTrafficResponse, NetworkIxpTrafficSummary, NetworkMetricSummary,
    NetworkOutageCountryStats, NetworkOutageEventSummary, NetworkOutageSourceStats,
    NetworkOutagesAnalyticsResponse, NetworkOutagesTotals, NetworkSource, NetworkSourcesResponse,
    Page,
};

/// Polish notice about Cloudflare Radar's non-exhaustive sample of the Internet.
pub const CLOUDFLARE_RADAR_SAMPLE_NOTICE: &str = "Dane Cloudflare Radar pochodzą z próbki sieci Cloudflare — nie są pełnym obrazem Internetu; brak zdarzenia nie oznacza braku awarii.";
/// Polish notice about OONI aggregated anomaly indicators.
pub const OONI_ANOMALY_NOTICE: &str = "Dane OONI to zagregowane wskaźniki anomalii — nie potwierdzona awaria; CC BY-NC-SA 4.0, tylko niekomercyjnie.";
/// Polish notice about PCH IXP Directory public traffic unit/period verification.
pub const PCH_TRAFFIC_UNIT_NOTICE: &str = "PCH IXP Directory: publiczne statystyki tylko po weryfikacji jednostki/okresu; brak danych = brak wartości.";
/// Polish notice shown while `IXP_TRAFFIC_OPTIONAL` is not active.
pub const IXP_TRAFFIC_PENDING_NOTICE: &str =
    "Statystyki IXP_OPTIONAL: wymagana umowa i pisemna zgoda.";

/// Accepted outage scope values for `GET /api/infra/v1/network/outages`.
pub const OUTAGE_SCOPE_VALUES: &str = "COUNTRY, ASN";

/// Canonical source rows returned in outage analytics `by_source`/`freshness`.
pub const OUTAGE_ANALYTICS_SOURCE_KEYS: [&str; 6] = [
    "CLOUDFLARE_RADAR",
    "OONI",
    "PCH_IXP_DIRECTORY",
    "IODA",
    "IXP_TRAFFIC_OPTIONAL",
    "ISOC_PULSE",
];

/// Single admissible-source predicate shared by IXP traffic availability and
/// sample/analytics queries. `sc` must alias `source_catalog`:
/// - `PCH_IXP_DIRECTORY`: approved+enabled (plus DB consent gate if ever
///   flagged); the sample query additionally enforces PUBLIC_STATS.
/// - `IXP_TRAFFIC_OPTIONAL`: key-level written consent gate
///   (`consent_required = true` plus non-empty reference and date).
/// - any other temporary source: approved+enabled with complete written
///   consent evidence (non-empty `consent_reference` and non-null
///   `consent_date`); generic approved sources without that evidence (e.g.
///   OONI) are never admissible.
pub(crate) const IXP_TRAFFIC_ADMISSIBLE_SOURCE_SQL: &str = r#"
    sc.enabled
    AND sc.license_status = 'approved'
    AND (
        sc.key = 'PCH_IXP_DIRECTORY'
        OR (
            sc.key = 'IXP_TRAFFIC_OPTIONAL'
            AND sc.consent_required
            AND sc.consent_reference IS NOT NULL
            AND btrim(sc.consent_reference) <> ''
            AND sc.consent_date IS NOT NULL
        )
        OR (
            sc.key NOT IN ('PCH_IXP_DIRECTORY', 'IXP_TRAFFIC_OPTIONAL')
            AND sc.consent_reference IS NOT NULL
            AND btrim(sc.consent_reference) <> ''
            AND sc.consent_date IS NOT NULL
        )
    )
    AND (
        NOT sc.consent_required
        OR (
            sc.consent_reference IS NOT NULL
            AND btrim(sc.consent_reference) <> ''
            AND sc.consent_date IS NOT NULL
        )
    )
"#;

fn availability_sql() -> String {
    format!(
        r#"
    SELECT
        EXISTS (
            SELECT 1
            FROM source_catalog sc
            WHERE sc.key IN ('CLOUDFLARE_RADAR', 'IODA')
              AND sc.enabled
              AND sc.license_status = 'approved'
              AND (
                  NOT sc.consent_required
                  OR (
                      sc.consent_reference IS NOT NULL
                      AND btrim(sc.consent_reference) <> ''
                      AND sc.consent_date IS NOT NULL
                  )
              )
              AND (
                  sc.key <> 'IODA'
                  OR (
                      sc.consent_reference IS NOT NULL
                      AND btrim(sc.consent_reference) <> ''
                      AND sc.consent_date IS NOT NULL
                  )
              )
        ) AS outages_available,
        EXISTS (
            SELECT 1
            FROM source_catalog sc
            WHERE sc.key IN ('CLOUDFLARE_RADAR', 'OONI')
              AND sc.enabled
              AND sc.license_status = 'approved'
              AND (
                  NOT sc.consent_required
                  OR (
                      sc.consent_reference IS NOT NULL
                      AND btrim(sc.consent_reference) <> ''
                      AND sc.consent_date IS NOT NULL
                  )
              )
        ) AS metrics_available,
        EXISTS (
            SELECT 1
            FROM source_catalog sc
            WHERE {IXP_TRAFFIC_ADMISSIBLE_SOURCE_SQL}
        ) AS ixp_traffic_available,
        EXISTS (
            SELECT 1
            FROM source_catalog sc
            WHERE sc.key = 'IXP_TRAFFIC_OPTIONAL'
              AND sc.enabled
              AND sc.license_status = 'approved'
              AND sc.consent_required
              AND sc.consent_reference IS NOT NULL
              AND btrim(sc.consent_reference) <> ''
              AND sc.consent_date IS NOT NULL
        ) AS ixp_traffic_optional_active
"#
    )
}

const OUTAGE_SELECT_SQL: &str = r#"
    SELECT o.id, o.source_key, o.external_id, o.title, o.scope,
           o.country_code::text AS country_code, o.asn,
           c.id AS city_id, c.name AS city_name,
           ix.id AS ixp_id,
           o.severity, o.started_at, o.ended_at, o.detected_at, o.source_url
"#;

fn outage_relations_sql() -> (String, String, String, String) {
    (
        resolved_target_sql("CITY", "o.city_id"),
        visible_clause("CITY", "c.id"),
        resolved_target_sql("IXP", "o.ixp_id"),
        visible_clause("IXP", "ix.id"),
    )
}

fn outage_from_sql() -> String {
    let (city_resolved, city_visible, ixp_resolved, ixp_visible) = outage_relations_sql();
    format!(
        r#"
    FROM network_outage_events o
    JOIN source_catalog sc ON sc.key = o.source_key
     AND sc.enabled
     AND sc.license_status = 'approved'
     AND (
         NOT sc.consent_required
         OR (
             sc.consent_reference IS NOT NULL
             AND btrim(sc.consent_reference) <> ''
             AND sc.consent_date IS NOT NULL
         )
     )
     AND (
         sc.key <> 'IODA'
         OR (
             sc.consent_reference IS NOT NULL
             AND btrim(sc.consent_reference) <> ''
             AND sc.consent_date IS NOT NULL
         )
     )
     AND sc.key IN ('CLOUDFLARE_RADAR', 'IODA')
    LEFT JOIN LATERAL (
        SELECT c.id, c.name
        FROM network_cities c
        JOIN source_catalog csc ON csc.key = c.source_key
         AND csc.enabled
         AND csc.license_status = 'approved'
         AND (
             NOT csc.consent_required
             OR (
                 csc.consent_reference IS NOT NULL
                 AND btrim(csc.consent_reference) <> ''
                 AND csc.consent_date IS NOT NULL
             )
         )
        WHERE c.id = {city_resolved} AND c.active
          AND {city_visible}
        LIMIT 1
    ) c ON true
    LEFT JOIN LATERAL (
        SELECT ix.id
        FROM network_ixps ix
        JOIN source_catalog ixsc ON ixsc.key = ix.source_key
         AND ixsc.enabled
         AND ixsc.license_status = 'approved'
         AND (
             NOT ixsc.consent_required
             OR (
                 ixsc.consent_reference IS NOT NULL
                 AND btrim(ixsc.consent_reference) <> ''
                 AND ixsc.consent_date IS NOT NULL
             )
         )
        WHERE ix.id = {ixp_resolved} AND ix.active
          AND {ixp_visible}
        LIMIT 1
    ) ix ON true
    WHERE o.active
"#
    )
}

fn outage_analytics_cte() -> String {
    let (city_resolved, city_visible, ixp_resolved, ixp_visible) = outage_relations_sql();
    format!(
        r#"
    WITH filtered_outages AS (
        SELECT o.id, o.source_key, o.external_id, o.title, o.scope,
               o.country_code::text AS country_code, o.asn,
               c.id AS city_id, c.name AS city_name,
               ix.id AS ixp_id,
               o.severity, o.started_at, o.ended_at, o.detected_at, o.source_url
        FROM network_outage_events o
        JOIN source_catalog sc ON sc.key = o.source_key
         AND sc.enabled
         AND sc.license_status = 'approved'
         AND (
             NOT sc.consent_required
             OR (
                 sc.consent_reference IS NOT NULL
                 AND btrim(sc.consent_reference) <> ''
                 AND sc.consent_date IS NOT NULL
             )
         )
         AND (
             sc.key <> 'IODA'
             OR (
                 sc.consent_reference IS NOT NULL
                 AND btrim(sc.consent_reference) <> ''
                 AND sc.consent_date IS NOT NULL
             )
         )
         AND sc.key IN ('CLOUDFLARE_RADAR', 'IODA')
        LEFT JOIN LATERAL (
            SELECT c.id, c.name
            FROM network_cities c
            JOIN source_catalog csc ON csc.key = c.source_key
             AND csc.enabled
             AND csc.license_status = 'approved'
             AND (
                 NOT csc.consent_required
                 OR (
                     csc.consent_reference IS NOT NULL
                     AND btrim(csc.consent_reference) <> ''
                     AND csc.consent_date IS NOT NULL
                 )
             )
            WHERE c.id = {city_resolved} AND c.active
              AND {city_visible}
            LIMIT 1
        ) c ON true
        LEFT JOIN LATERAL (
            SELECT ix.id
            FROM network_ixps ix
            JOIN source_catalog ixsc ON ixsc.key = ix.source_key
             AND ixsc.enabled
             AND ixsc.license_status = 'approved'
             AND (
                 NOT ixsc.consent_required
                 OR (
                     ixsc.consent_reference IS NOT NULL
                     AND btrim(ixsc.consent_reference) <> ''
                     AND ixsc.consent_date IS NOT NULL
                 )
             )
            WHERE ix.id = {ixp_resolved} AND ix.active
              AND {ixp_visible}
            LIMIT 1
        ) ix ON true
        WHERE o.active
          AND o.detected_at >= $2::timestamptz
          AND o.detected_at <= $3::timestamptz
          AND ($1::text IS NULL OR o.country_code::text = $1::text)
    ),
    filtered_metrics AS (
        SELECT m.id, m.source_key, m.scope, m.entity_code, m.metric, m.unit,
               m.value::float8 AS value, m.period_start, m.period_end,
               CASE
                   WHEN m.scope = 'COUNTRY' THEN m.entity_code
                   ELSE ma.country_code
               END AS country_code
        FROM network_network_metrics m
        JOIN source_catalog sc ON sc.key = m.source_key
         AND sc.enabled
         AND sc.license_status = 'approved'
         AND (
             NOT sc.consent_required
             OR (
                 sc.consent_reference IS NOT NULL
                 AND btrim(sc.consent_reference) <> ''
                 AND sc.consent_date IS NOT NULL
             )
         )
         AND sc.key IN ('CLOUDFLARE_RADAR', 'OONI')
        LEFT JOIN LATERAL (
            SELECT a.country_code::text AS country_code
            FROM network_asns src
            JOIN network_asns a ON a.id = {asn_resolved}
            JOIN source_catalog msc ON msc.key = a.source_key
             AND msc.enabled
             AND msc.license_status = 'approved'
             AND (
                 NOT msc.consent_required
                 OR (
                     msc.consent_reference IS NOT NULL
                     AND btrim(msc.consent_reference) <> ''
                     AND msc.consent_date IS NOT NULL
                 )
             )
            WHERE m.scope = 'ASN'
              AND src.active
              AND a.active
              AND {asn_visible}
              AND src.asn = CASE
                  WHEN m.entity_code ~ '^[1-9][0-9]{{0,9}}$'
                  THEN m.entity_code::bigint
              END
            LIMIT 1
        ) ma ON true
        WHERE m.active
          AND m.period_end >= $2::timestamptz
          AND m.period_start <= $3::timestamptz
          AND (
              $1::text IS NULL
              OR (m.scope = 'COUNTRY' AND m.entity_code = $1::text)
              OR (m.scope = 'ASN' AND ma.country_code = $1::text)
          )
    )
"#,
        city_resolved = city_resolved,
        city_visible = city_visible,
        ixp_resolved = ixp_resolved,
        ixp_visible = ixp_visible,
        asn_resolved = resolved_target_sql("ASN", "src.id"),
        asn_visible = visible_clause("ASN", "a.id"),
    )
}

const ANALYTICS_TOTALS_SQL: &str = r#"
    SELECT
        (SELECT count(*) FROM filtered_outages)::bigint AS outages,
        (SELECT count(DISTINCT country_code) FROM filtered_outages)::bigint AS countries,
        (SELECT count(DISTINCT asn) FROM filtered_outages)::bigint AS asns,
        (SELECT count(*) FROM filtered_metrics)::bigint AS metric_points
"#;

const ANALYTICS_BY_COUNTRY_SQL: &str = r#"
    , country_codes AS (
        SELECT country_code
        FROM filtered_outages
        WHERE country_code IS NOT NULL
        UNION
        SELECT country_code
        FROM filtered_metrics
        WHERE country_code IS NOT NULL
    )
    SELECT cc.country_code,
           gc.name_pl AS country_name_pl,
           (
               SELECT count(*) FROM filtered_outages fo
               WHERE fo.country_code = cc.country_code
           )::bigint AS outages,
           (
               SELECT count(DISTINCT fo.asn) FROM filtered_outages fo
               WHERE fo.country_code = cc.country_code
           )::bigint AS asns,
           (
               SELECT count(*) FROM filtered_metrics fm
               WHERE fm.country_code = cc.country_code
           )::bigint AS metric_points
    FROM country_codes cc
    JOIN geo_countries gc ON gc.code::text = cc.country_code
    ORDER BY outages DESC, metric_points DESC, cc.country_code ASC
    LIMIT 50
"#;

const ANALYTICS_BY_METRIC_SQL: &str = r#"
    SELECT metric, unit, count(*)::bigint AS points,
           (array_agg(
               value
               ORDER BY period_end DESC, period_start DESC, source_key ASC, id DESC
           ))[1] AS latest_value,
           max(period_end) AS latest_period_end
    FROM filtered_metrics
    GROUP BY metric, unit
    ORDER BY metric ASC, unit ASC
    LIMIT 20
"#;

const ANALYTICS_OUTAGES_SQL: &str = r#"
    SELECT id, source_key, external_id, title, scope, country_code, asn,
           city_id, city_name, ixp_id, severity, started_at, ended_at,
           detected_at, source_url
    FROM filtered_outages
    ORDER BY detected_at DESC, id DESC
    LIMIT 50
"#;

const ANALYTICS_SOURCE_COUNTS_SQL: &str = r#"
    SELECT 'outage'::text AS kind, source_key, count(*)::bigint AS count
    FROM filtered_outages
    GROUP BY source_key
    UNION ALL
    SELECT 'metric'::text AS kind, source_key, count(*)::bigint AS count
    FROM filtered_metrics
    GROUP BY source_key
"#;

const IXP_TRAFFIC_SELECT_SQL: &str = r#"
    SELECT s.source_key, ix.id AS ixp_id, s.ixp_external_id,
           ix.name AS ixp_name, s.metric, s.period_start, s.period_end,
           s.value::float8 AS value, 'Gbps'::text AS unit, s.sample_kind
"#;

fn ixp_traffic_from_sql() -> String {
    format!(
        r#"
    FROM network_ixp_traffic_samples s
    JOIN source_catalog sc ON sc.key = s.source_key
     AND {IXP_TRAFFIC_ADMISSIBLE_SOURCE_SQL}
     AND (sc.key <> 'PCH_IXP_DIRECTORY' OR s.sample_kind = 'PUBLIC_STATS')
    LEFT JOIN LATERAL (
        SELECT ix.id, ix.name, ix.country_code::text AS country_code
        FROM network_ixps ix
        JOIN source_catalog ixsc ON ixsc.key = ix.source_key
         AND ixsc.enabled
         AND ixsc.license_status = 'approved'
         AND (
             NOT ixsc.consent_required
             OR (
                 ixsc.consent_reference IS NOT NULL
                 AND btrim(ixsc.consent_reference) <> ''
                 AND ixsc.consent_date IS NOT NULL
             )
         )
        WHERE ix.id = {ixp_resolved} AND ix.active
          AND {ixp_visible}
        LIMIT 1
    ) ix ON true
    WHERE s.active
      AND s.sample_kind IN ('PUBLIC_STATS', 'CUSTOMER_SCOPED')
"#,
        ixp_resolved = resolved_target_sql("IXP", "s.ixp_id"),
        ixp_visible = visible_clause("IXP", "ix.id"),
    )
}

const IXP_TRAFFIC_ORDER_SQL: &str = r#"
    ORDER BY s.period_end DESC, s.period_start DESC, s.source_key ASC,
             s.ixp_external_id ASC, s.metric ASC, s.id DESC
"#;

#[derive(Debug, Clone, Default)]
pub struct OutageFilters {
    pub country: Option<String>,
    pub asn: Option<i64>,
    pub scope: Option<String>,
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct IxpTrafficFilters {
    pub ixp_id: Option<i64>,
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
}

#[derive(Debug, sqlx::FromRow)]
struct AvailabilityRow {
    outages_available: bool,
    metrics_available: bool,
    ixp_traffic_available: bool,
    ixp_traffic_optional_active: bool,
}

#[derive(Debug, sqlx::FromRow)]
struct SourceKindCountRow {
    kind: String,
    source_key: String,
    count: i64,
}

#[derive(Debug, sqlx::FromRow)]
struct SourceCountRow {
    source_key: String,
    count: i64,
}

fn outage_error(context: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        "network outages query failed",
        "network outage data unavailable",
        error,
    )
}

fn traffic_error(context: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        "network IXP traffic query failed",
        "network IXP traffic data unavailable",
        error,
    )
}

async fn load_availability(pool: &PgPool) -> Result<AvailabilityRow, ApiError> {
    sqlx::query_as::<_, AvailabilityRow>(AssertSqlSafe(availability_sql()))
        .fetch_one(pool)
        .await
        .map_err(|error| outage_error("network outage availability", error))
}

fn push_outage_filters(query: &mut QueryBuilder<Postgres>, filters: &OutageFilters) {
    query.push(" AND o.detected_at >= ");
    query.push_bind(filters.from);
    query.push(" AND o.detected_at <= ");
    query.push_bind(filters.to);

    if let Some(country) = filters.country.as_deref() {
        query.push(" AND o.country_code::text = ");
        query.push_bind(country.to_string());
    }
    if let Some(asn) = filters.asn {
        query.push(" AND o.asn = ");
        query.push_bind(asn);
    }
    if let Some(scope) = filters.scope.as_deref() {
        query.push(" AND o.scope = ");
        query.push_bind(scope.to_string());
    }
}

/// Lists gated active outage events sorted `detected_at DESC, id DESC`.
pub async fn list_outages(
    pool: &PgPool,
    filters: &OutageFilters,
    page: Pagination,
) -> Result<Page<NetworkOutageEventSummary>, ApiError> {
    let from_sql = outage_from_sql();
    let mut query = QueryBuilder::<Postgres>::new(OUTAGE_SELECT_SQL);
    query.push(" ");
    query.push(from_sql.as_str());
    push_outage_filters(&mut query, filters);
    query.push(" ORDER BY o.detected_at DESC, o.id DESC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let items = query
        .build_query_as::<NetworkOutageEventSummary>()
        .fetch_all(pool)
        .await
        .map_err(|error| outage_error("network outage list", error))?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) ");
    count.push(from_sql.as_str());
    push_outage_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| outage_error("network outage count", error))?;

    Ok(Page {
        items,
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

fn push_ixp_traffic_filters(
    query: &mut QueryBuilder<Postgres>,
    ixp_id: Option<i64>,
    country: Option<&str>,
    from_date: NaiveDate,
    to_date: NaiveDate,
) {
    query.push(" AND s.period_end >= ");
    query.push_bind(from_date);
    query.push(" AND s.period_start <= ");
    query.push_bind(to_date);

    if let Some(ixp_id) = ixp_id {
        query.push(" AND ix.id = ");
        query.push_bind(ixp_id);
    }
    if let Some(country) = country {
        query.push(" AND ix.country_code = ");
        query.push_bind(country.to_string());
    }
}

async fn fetch_ixp_samples(
    pool: &PgPool,
    ixp_id: Option<i64>,
    country: Option<&str>,
    from_date: NaiveDate,
    to_date: NaiveDate,
    limit: i64,
) -> Result<Vec<NetworkIxpTrafficSummary>, ApiError> {
    let from_sql = ixp_traffic_from_sql();
    let mut query = QueryBuilder::<Postgres>::new(IXP_TRAFFIC_SELECT_SQL);
    query.push(" ");
    query.push(from_sql.as_str());
    push_ixp_traffic_filters(&mut query, ixp_id, country, from_date, to_date);
    query.push(IXP_TRAFFIC_ORDER_SQL);
    query.push(" LIMIT ");
    query.push_bind(limit);

    query
        .build_query_as::<NetworkIxpTrafficSummary>()
        .fetch_all(pool)
        .await
        .map_err(|error| traffic_error("network IXP traffic samples", error))
}

async fn fetch_ixp_source_counts(
    pool: &PgPool,
    country: Option<&str>,
    from_date: NaiveDate,
    to_date: NaiveDate,
) -> Result<HashMap<String, i64>, ApiError> {
    let from_sql = ixp_traffic_from_sql();
    let mut query =
        QueryBuilder::<Postgres>::new("SELECT s.source_key, count(*)::bigint AS count ");
    query.push(" ");
    query.push(from_sql.as_str());
    push_ixp_traffic_filters(&mut query, None, country, from_date, to_date);
    query.push(" GROUP BY s.source_key");

    let rows = query
        .build_query_as::<SourceCountRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| traffic_error("network IXP traffic source counts", error))?;
    Ok(rows
        .into_iter()
        .map(|row| (row.source_key, row.count))
        .collect())
}

fn outage_notices(ixp_traffic_optional_active: bool) -> Vec<String> {
    let mut notices = vec![
        CLOUDFLARE_RADAR_SAMPLE_NOTICE.to_string(),
        OONI_ANOMALY_NOTICE.to_string(),
        PCH_TRAFFIC_UNIT_NOTICE.to_string(),
    ];
    if !ixp_traffic_optional_active {
        notices.push(IXP_TRAFFIC_PENDING_NOTICE.to_string());
    }
    notices
}

/// Loads gated outage/quality analytics, optionally narrowed by ISO2 country
/// and an inclusive `[from, to]` UTC window.
pub async fn load_outage_analytics(
    pool: &PgPool,
    country: Option<&str>,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<NetworkOutagesAnalyticsResponse, ApiError> {
    let generated_at = Utc::now();
    let analytics_cte = outage_analytics_cte();
    let availability = load_availability(pool).await?;
    let outages_available = availability.outages_available;
    let metrics_available = availability.metrics_available;
    let ixp_traffic_available = availability.ixp_traffic_available;
    let ixp_traffic_optional_active = availability.ixp_traffic_optional_active;
    let gated = !outages_available && !metrics_available && !ixp_traffic_available;

    let totals = sqlx::query_as::<_, NetworkOutagesTotals>(AssertSqlSafe(format!(
        "{analytics_cte} {ANALYTICS_TOTALS_SQL}"
    )))
    .bind(country)
    .bind(from)
    .bind(to)
    .fetch_one(pool)
    .await
    .map_err(|error| outage_error("network outage analytics totals", error))?;

    let by_country = sqlx::query_as::<_, NetworkOutageCountryStats>(AssertSqlSafe(format!(
        "{analytics_cte} {ANALYTICS_BY_COUNTRY_SQL}"
    )))
    .bind(country)
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await
    .map_err(|error| outage_error("network outage analytics countries", error))?;

    let by_metric = sqlx::query_as::<_, NetworkMetricSummary>(AssertSqlSafe(format!(
        "{analytics_cte} {ANALYTICS_BY_METRIC_SQL}"
    )))
    .bind(country)
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await
    .map_err(|error| outage_error("network outage analytics metrics", error))?;

    let outages = sqlx::query_as::<_, NetworkOutageEventSummary>(AssertSqlSafe(format!(
        "{analytics_cte} {ANALYTICS_OUTAGES_SQL}"
    )))
    .bind(country)
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await
    .map_err(|error| outage_error("network outage analytics outages", error))?;

    let source_kind_counts = sqlx::query_as::<_, SourceKindCountRow>(AssertSqlSafe(format!(
        "{analytics_cte} {ANALYTICS_SOURCE_COUNTS_SQL}"
    )))
    .bind(country)
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await
    .map_err(|error| outage_error("network outage analytics source counts", error))?;
    let mut counts: HashMap<(String, String), i64> = HashMap::new();
    for row in source_kind_counts {
        let SourceKindCountRow {
            kind,
            source_key,
            count,
        } = row;
        counts.insert((kind, source_key), count);
    }

    let from_date = from.date_naive();
    let to_date = to.date_naive();
    let ixp_samples = if ixp_traffic_available {
        fetch_ixp_samples(pool, None, country, from_date, to_date, 50).await?
    } else {
        Vec::new()
    };
    let ixp_counts = if ixp_traffic_available {
        fetch_ixp_source_counts(pool, country, from_date, to_date).await?
    } else {
        HashMap::new()
    };

    let NetworkSourcesResponse {
        generated_at: _,
        sources,
    } = list_sources(pool).await?;
    let freshness_by_key: HashMap<String, NetworkSource> = sources
        .into_iter()
        .map(|source| (source.key.clone(), source))
        .collect();

    let mut by_source = Vec::with_capacity(OUTAGE_ANALYTICS_SOURCE_KEYS.len());
    let mut freshness = Vec::with_capacity(OUTAGE_ANALYTICS_SOURCE_KEYS.len());
    for key in OUTAGE_ANALYTICS_SOURCE_KEYS {
        let Some(source_row) = freshness_by_key.get(key) else {
            continue;
        };
        let count_of = |kind: &str| {
            counts
                .get(&(kind.to_string(), key.to_string()))
                .copied()
                .unwrap_or(0)
        };
        by_source.push(NetworkOutageSourceStats {
            source_key: key.to_string(),
            outages: count_of("outage"),
            metrics: count_of("metric"),
            ixp_samples: ixp_counts.get(key).copied().unwrap_or(0),
            data_available: source_row.data_available,
        });
        freshness.push(source_row.clone());
    }

    Ok(NetworkOutagesAnalyticsResponse {
        generated_at,
        gated,
        outages_available,
        metrics_available,
        ixp_traffic_available,
        notices: outage_notices(ixp_traffic_optional_active),
        totals,
        by_country,
        by_metric,
        outages,
        ixp_samples,
        by_source,
        freshness,
    })
}

/// Loads gated IXP traffic samples; returns an empty list with
/// `available=false` when no approved traffic source exists.
pub async fn load_ixp_traffic(
    pool: &PgPool,
    filters: &IxpTrafficFilters,
    limit: i64,
) -> Result<NetworkIxpTrafficResponse, ApiError> {
    let generated_at = Utc::now();
    let availability = load_availability(pool).await?;
    let available = availability.ixp_traffic_available;
    let optional_active = availability.ixp_traffic_optional_active;

    let samples = if available {
        fetch_ixp_samples(
            pool,
            filters.ixp_id,
            None,
            filters.from.date_naive(),
            filters.to.date_naive(),
            limit,
        )
        .await?
    } else {
        Vec::new()
    };

    let notice = if optional_active {
        PCH_TRAFFIC_UNIT_NOTICE.to_string()
    } else {
        format!("{PCH_TRAFFIC_UNIT_NOTICE} {IXP_TRAFFIC_PENDING_NOTICE}")
    };

    Ok(NetworkIxpTrafficResponse {
        generated_at,
        available,
        gated: !available,
        notice,
        samples,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        CLOUDFLARE_RADAR_SAMPLE_NOTICE, IXP_TRAFFIC_PENDING_NOTICE, OONI_ANOMALY_NOTICE,
        OUTAGE_ANALYTICS_SOURCE_KEYS, PCH_TRAFFIC_UNIT_NOTICE, outage_notices,
    };

    #[test]
    fn outage_notice_constants_are_stable() {
        assert_eq!(OUTAGE_ANALYTICS_SOURCE_KEYS.len(), 6);
        assert_eq!(
            CLOUDFLARE_RADAR_SAMPLE_NOTICE,
            "Dane Cloudflare Radar pochodzą z próbki sieci Cloudflare — nie są pełnym obrazem Internetu; brak zdarzenia nie oznacza braku awarii."
        );
        assert_eq!(
            OONI_ANOMALY_NOTICE,
            "Dane OONI to zagregowane wskaźniki anomalii — nie potwierdzona awaria; CC BY-NC-SA 4.0, tylko niekomercyjnie."
        );
        assert_eq!(
            PCH_TRAFFIC_UNIT_NOTICE,
            "PCH IXP Directory: publiczne statystyki tylko po weryfikacji jednostki/okresu; brak danych = brak wartości."
        );
        assert_eq!(
            IXP_TRAFFIC_PENDING_NOTICE,
            "Statystyki IXP_OPTIONAL: wymagana umowa i pisemna zgoda."
        );
    }

    #[test]
    fn pending_ixp_optional_notice_is_conditional() {
        assert_eq!(outage_notices(false).len(), 4);
        assert_eq!(outage_notices(true).len(), 3);
        assert!(!outage_notices(true).contains(&IXP_TRAFFIC_PENDING_NOTICE.to_string()));
    }
}
