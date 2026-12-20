//! Wave 7 gated country coverage queries and analytics.
//!
//! The coverage packs (`ARCEP_COVERAGE`/FR, `OFCOM_CONNECTED_NATIONS`/GB,
//! `RTR_BROADBAND_ATLAS`/AT and `ANACOM_COVERAGE`/PT) only expose rows where
//! both the coverage unit source and the coverage statistic source join
//! `source_catalog` with `enabled AND license_status = 'approved'` (plus the
//! written-consent condition when a source requires consent) and both the
//! unit and the statistic are active.
//!
//! Only aggregated unit fields are selected: no addresses, postcodes, point
//! coordinates, contacts, raw payloads or importer internals. `has_geometry`
//! is derived from `geom IS NOT NULL` without serializing geometry. Analytics
//! return `min_value`, SQL `percentile_cont(0.5)` median and `max_value` with
//! an explicit metric/unit and unit count; no unweighted average is computed.

use std::collections::HashMap;

use chrono::{NaiveDate, Utc};
use sqlx::PgPool;
use sqlx::postgres::Postgres;
use sqlx::{AssertSqlSafe, QueryBuilder};

use super::query_error;
use crate::db::stations::Pagination;
use crate::error::ApiError;
use crate::models::{
    NetworkCoverageAnalyticsResponse, NetworkCoverageCountryStats, NetworkCoveragePackSummary,
    NetworkCoverageSourceStats, NetworkCoverageTechStats, NetworkCoverageUnitSummary, Page,
};

macro_rules! join_display_values {
    ($first:literal $(, $rest:literal)*) => {
        concat!($first $(, ", ", $rest)*)
    };
}

macro_rules! coverage_allowlist {
    ($const_name:ident, $values_name:ident, $first:literal $(, $rest:literal)* $(,)?) => {
        pub const $values_name: &[&str] = &[$first $(, $rest)*];
        pub const $const_name: &str = join_display_values!($first $(, $rest)*);
    };
}

// Accepted `technology` values for coverage endpoints.
coverage_allowlist!(
    COVERAGE_TECHNOLOGIES,
    COVERAGE_TECHNOLOGY_VALUES,
    "FIXED",
    "FTTH",
    "FTTC",
    "DSL",
    "HFC",
    "FWA",
    "4G",
    "5G",
    "5G_SA",
    "VHCN",
    "GIGABIT",
);
// Accepted `metric` values for coverage endpoints.
coverage_allowlist!(
    COVERAGE_METRICS,
    COVERAGE_METRIC_VALUES,
    "COVERAGE_PCT",
    "PREMISES_COVERED",
    "PREMISES_TOTAL",
    "TAKEUP_PCT",
    "MAX_DOWNLOAD_MBPS",
    "MEDIAN_DOWNLOAD_MBPS",
);
// Accepted `level` values for coverage endpoints.
coverage_allowlist!(
    COVERAGE_LEVELS,
    COVERAGE_LEVEL_VALUES,
    "COUNTRY",
    "NUTS",
    "LAU",
    "MUNICIPALITY",
);
// Accepted `geography_type` values for coverage rows and filtering.
coverage_allowlist!(
    COVERAGE_GEOGRAPHY_TYPES,
    COVERAGE_GEOGRAPHY_TYPE_VALUES,
    "PREMISES",
    "OUTDOOR",
    "INDOOR",
);
// Accepted `source` values for the coverage endpoints.
coverage_allowlist!(
    COVERAGE_SOURCES,
    COVERAGE_SOURCE_VALUES,
    "ARCEP_COVERAGE",
    "OFCOM_CONNECTED_NATIONS",
    "RTR_BROADBAND_ATLAS",
    "ANACOM_COVERAGE",
);

/// Canonical output order for pack/analytics source summaries (`source_key`).
pub const COVERAGE_SOURCE_KEYS: [&str; 4] = [
    "ANACOM_COVERAGE",
    "ARCEP_COVERAGE",
    "OFCOM_CONNECTED_NATIONS",
    "RTR_BROADBAND_ATLAS",
];

/// Filters accepted by `GET /api/infra/v1/network/coverage`.
#[derive(Debug, Clone, Default)]
pub struct CoverageFilters {
    pub country: Option<String>,
    pub technology: Option<String>,
    pub metric: Option<String>,
    pub level: Option<String>,
    pub geography_type: Option<String>,
    pub source: Option<String>,
    pub period_date: Option<NaiveDate>,
}

const CONSENT_GATE_UNIT: &str = r#"
     AND (
         NOT usc.consent_required
         OR (
             usc.consent_reference IS NOT NULL
             AND btrim(usc.consent_reference) <> ''
             AND usc.consent_date IS NOT NULL
         )
     )
"#;

const CONSENT_GATE_STAT: &str = r#"
     AND (
         NOT ssc.consent_required
         OR (
             ssc.consent_reference IS NOT NULL
             AND btrim(ssc.consent_reference) <> ''
             AND ssc.consent_date IS NOT NULL
         )
     )
"#;

const CONSENT_GATE_SOURCE_SC: &str = r#"
         AND (
             NOT sc.consent_required
             OR (
                 sc.consent_reference IS NOT NULL
                 AND btrim(sc.consent_reference) <> ''
                 AND sc.consent_date IS NOT NULL
             )
         )
"#;

fn coverage_sources_in_sql() -> String {
    COVERAGE_SOURCE_KEYS
        .iter()
        .map(|key| format!("'{key}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn packs_sql() -> String {
    format!(
        r#"
    WITH packs(source_key, country_code) AS (
        VALUES
            ('ANACOM_COVERAGE', 'PT'),
            ('ARCEP_COVERAGE', 'FR'),
            ('OFCOM_CONNECTED_NATIONS', 'GB'),
            ('RTR_BROADBAND_ATLAS', 'AT')
    ),
    stats AS (
        SELECT s.source_key,
               count(DISTINCT s.unit_id)::bigint AS unit_count,
               max(s.period_date) AS latest_period
        FROM network_coverage_stats s
        JOIN network_coverage_units u ON u.id = s.unit_id AND u.source_key = s.source_key
        JOIN source_catalog sc ON sc.key = s.source_key
         AND sc.enabled
         AND sc.license_status = 'approved'
         {consent_gate}
        WHERE s.active
          AND u.active
          AND s.source_key IN ({sources})
        GROUP BY s.source_key
    )
    SELECT p.source_key,
           p.country_code,
           sc.license,
           sc.attribution,
           sc.terms_url,
           ir.dataset_version,
           st.latest_period,
           COALESCE(st.unit_count, 0)::bigint AS unit_count,
           (COALESCE(st.unit_count, 0) > 0) AS data_available
    FROM packs p
    JOIN source_catalog sc ON sc.key = p.source_key
     AND sc.enabled
     AND sc.license_status = 'approved'
     {consent_gate}
    LEFT JOIN stats st ON st.source_key = p.source_key
    LEFT JOIN LATERAL (
        SELECT r.dataset_version
        FROM network_import_runs r
        WHERE r.source_key = p.source_key
          AND r.import_kind = 'COVERAGE'
          AND r.status = 'SUCCEEDED'
          AND r.dataset_version IS NOT NULL
          AND btrim(r.dataset_version) <> ''
        ORDER BY r.started_at DESC, r.id DESC
        LIMIT 1
    ) ir ON true
    ORDER BY p.source_key ASC
"#,
        consent_gate = CONSENT_GATE_SOURCE_SC,
        sources = coverage_sources_in_sql(),
    )
}

const COVERAGE_FILTERED_CTE: &str = r#"
    WITH filtered AS (
        SELECT s.id, s.unit_id, u.unit_code, u.unit_name,
               u.country_code::text AS country_code, u.level,
               s.technology, s.metric, s.value::float8 AS value, s.unit,
               s.period_date, s.geography_type, s.source_key,
               (u.geom IS NOT NULL) AS has_geometry
        FROM network_coverage_stats s
        JOIN network_coverage_units u ON u.id = s.unit_id AND u.source_key = s.source_key
        JOIN source_catalog usc ON usc.key = u.source_key
         AND usc.enabled
         AND usc.license_status = 'approved'
"#;

const COVERAGE_FILTERED_STAT_GATE: &str = r#"
        JOIN source_catalog ssc ON ssc.key = s.source_key
         AND ssc.enabled
         AND ssc.license_status = 'approved'
"#;

fn coverage_filtered_where() -> String {
    format!(
        r#"
        WHERE u.active
          AND s.active
          AND u.source_key IN ({sources})
          AND s.source_key IN ({sources})
"#,
        sources = coverage_sources_in_sql(),
    )
}

/// Newest period per `(unit_id, technology, metric)` wins; on ties a
/// PREMISES row is preferred over OUTDOOR/INDOOR and the higher row id breaks
/// remaining ties. Secondary geography rows for the same unit/technology/
/// metric/period are therefore hidden by default unless `geography_type`
/// filter (or explicit `period_date` path) selects them.
const COVERAGE_RANKED_CTE: &str = r#",
    ranked AS (
        SELECT f.*,
               row_number() OVER (
                   PARTITION BY f.unit_id, f.technology, f.metric
                   ORDER BY f.period_date DESC,
                            CASE f.geography_type
                                WHEN 'PREMISES' THEN 0
                                WHEN 'OUTDOOR' THEN 1
                                ELSE 2
                            END,
                            f.id DESC
               ) AS rn
        FROM filtered f
    )
"#;

const COVERAGE_SELECT_COLUMNS: &str = r#"
    SELECT unit_id, unit_code, unit_name, country_code, level, technology,
           metric, value, unit, period_date, geography_type, source_key,
           has_geometry
"#;

const COVERAGE_ORDER_SQL: &str = r#"
    ORDER BY value DESC, unit_name ASC, unit_code ASC, unit_id ASC,
             period_date DESC, technology ASC, metric ASC, geography_type ASC,
             source_key ASC
"#;

fn coverage_analytics_cte() -> String {
    format!(
        r#"
    WITH filtered AS (
        SELECT s.id, s.unit_id, s.source_key, s.technology, s.metric, s.unit,
               s.value::float8 AS value, s.period_date, s.geography_type,
               u.country_code::text AS country_code
        FROM network_coverage_stats s
        JOIN network_coverage_units u ON u.id = s.unit_id AND u.source_key = s.source_key
        JOIN source_catalog usc ON usc.key = u.source_key
         AND usc.enabled
         AND usc.license_status = 'approved'
         {consent_gate_unit}
        JOIN source_catalog ssc ON ssc.key = s.source_key
         AND ssc.enabled
         AND ssc.license_status = 'approved'
         {consent_gate_stat}
        WHERE u.active
          AND s.active
          AND u.source_key IN ({sources})
          AND s.source_key IN ({sources})
          AND ($1::text IS NULL OR u.country_code::text = $1::text)
          AND ($2::text IS NULL OR s.technology = $2::text)
    ),
    ranked AS (
        SELECT f.*,
               row_number() OVER (
                   PARTITION BY f.unit_id, f.technology, f.metric
                   ORDER BY f.period_date DESC,
                            CASE f.geography_type
                                WHEN 'PREMISES' THEN 0
                                WHEN 'OUTDOOR' THEN 1
                                ELSE 2
                            END,
                            f.id DESC
               ) AS rn
        FROM filtered f
    ),
    latest AS (
        SELECT * FROM ranked WHERE rn = 1
    )
"#,
        consent_gate_unit = CONSENT_GATE_UNIT,
        consent_gate_stat = CONSENT_GATE_STAT,
        sources = coverage_sources_in_sql(),
    )
}

const ANALYTICS_BY_COUNTRY_SQL: &str = r#"
    SELECT l.country_code,
           gc.name_pl AS country_name_pl,
           count(DISTINCT l.unit_id)::bigint AS units,
           max(l.period_date) AS latest_period
    FROM latest l
    JOIN geo_countries gc ON gc.code::text = l.country_code
    GROUP BY l.country_code, gc.name_pl
    ORDER BY l.country_code ASC
"#;

const ANALYTICS_COUNTRY_TECH_SQL: &str = r#"
    SELECT l.country_code,
           l.technology,
           l.metric,
           l.unit,
           l.source_key,
           count(DISTINCT l.unit_id)::bigint AS units,
           min(l.value)::float8 AS min_value,
           percentile_cont(0.5) WITHIN GROUP (ORDER BY l.value)::float8 AS median_value,
           max(l.value)::float8 AS max_value,
           max(l.period_date) AS period_max
    FROM latest l
    GROUP BY l.country_code, l.technology, l.metric, l.unit, l.source_key
    ORDER BY l.country_code ASC, l.technology ASC, l.metric ASC,
             l.unit ASC, l.source_key ASC
"#;

const ANALYTICS_BY_TECHNOLOGY_SQL: &str = r#"
    SELECT l.technology,
           l.metric,
           l.unit,
           l.source_key,
           count(DISTINCT l.unit_id)::bigint AS units,
           min(l.value)::float8 AS min_value,
           percentile_cont(0.5) WITHIN GROUP (ORDER BY l.value)::float8 AS median_value,
           max(l.value)::float8 AS max_value,
           max(l.period_date) AS period_max
    FROM latest l
    GROUP BY l.technology, l.metric, l.unit, l.source_key
    ORDER BY l.technology ASC, l.metric ASC, l.unit ASC, l.source_key ASC
"#;

const ANALYTICS_BY_SOURCE_SQL: &str = r#"
    SELECT l.source_key,
           count(DISTINCT l.unit_id)::bigint AS units,
           count(*)::bigint AS stats,
           max(l.period_date) AS latest_period
    FROM latest l
    GROUP BY l.source_key
"#;

#[derive(Debug, sqlx::FromRow)]
struct CountryRow {
    country_code: String,
    country_name_pl: String,
    units: i64,
    latest_period: NaiveDate,
}

#[derive(Debug, sqlx::FromRow)]
struct CountryTechRow {
    country_code: String,
    technology: String,
    metric: String,
    unit: String,
    source_key: String,
    units: i64,
    min_value: f64,
    median_value: f64,
    max_value: f64,
    period_max: NaiveDate,
}

impl CountryTechRow {
    fn into_stats(self) -> NetworkCoverageTechStats {
        NetworkCoverageTechStats {
            technology: self.technology,
            metric: self.metric,
            unit: self.unit,
            units: self.units,
            min_value: self.min_value,
            median_value: self.median_value,
            max_value: self.max_value,
            period_max: self.period_max,
            source_key: self.source_key,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct SourceAggRow {
    source_key: String,
    units: i64,
    stats: i64,
    latest_period: Option<NaiveDate>,
}

fn coverage_error(context: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        "network coverage query failed",
        "network coverage data unavailable",
        error,
    )
}

fn push_coverage_filters(query: &mut QueryBuilder<Postgres>, filters: &CoverageFilters) {
    if let Some(country) = filters.country.as_deref() {
        query.push(" AND u.country_code::text = ");
        query.push_bind(country.to_string());
    }
    if let Some(technology) = filters.technology.as_deref() {
        query.push(" AND s.technology = ");
        query.push_bind(technology.to_string());
    }
    if let Some(metric) = filters.metric.as_deref() {
        query.push(" AND s.metric = ");
        query.push_bind(metric.to_string());
    }
    if let Some(level) = filters.level.as_deref() {
        query.push(" AND u.level = ");
        query.push_bind(level.to_string());
    }
    if let Some(geography_type) = filters.geography_type.as_deref() {
        query.push(" AND s.geography_type = ");
        query.push_bind(geography_type.to_string());
    }
    if let Some(source) = filters.source.as_deref() {
        query.push(" AND u.source_key = ");
        query.push_bind(source.to_string());
        query.push(" AND s.source_key = ");
        query.push_bind(source.to_string());
    }
    if let Some(period_date) = filters.period_date {
        query.push(" AND s.period_date = ");
        query.push_bind(period_date);
    }
}

fn push_filtered_cte(query: &mut QueryBuilder<Postgres>, filters: &CoverageFilters) {
    query.push(COVERAGE_FILTERED_CTE);
    query.push(CONSENT_GATE_UNIT);
    query.push(COVERAGE_FILTERED_STAT_GATE);
    query.push(CONSENT_GATE_STAT);
    query.push(coverage_filtered_where());
    push_coverage_filters(query, filters);
    query.push(" )");
}

fn build_list_items_query(filters: &CoverageFilters, page: Pagination) -> QueryBuilder<Postgres> {
    let mut query = QueryBuilder::<Postgres>::new("");
    push_filtered_cte(&mut query, filters);
    if filters.period_date.is_none() {
        query.push(COVERAGE_RANKED_CTE);
    }
    query.push(COVERAGE_SELECT_COLUMNS);
    if filters.period_date.is_none() {
        query.push(" FROM ranked WHERE rn = 1 ");
    } else {
        query.push(" FROM filtered ");
    }
    query.push(COVERAGE_ORDER_SQL);
    query.push(" LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);
    query
}

fn build_list_count_query(filters: &CoverageFilters) -> QueryBuilder<Postgres> {
    let mut query = QueryBuilder::<Postgres>::new("");
    push_filtered_cte(&mut query, filters);
    if filters.period_date.is_none() {
        query.push(COVERAGE_RANKED_CTE);
        query.push(" SELECT count(*)::bigint FROM ranked WHERE rn = 1");
    } else {
        query.push(" SELECT count(*)::bigint FROM filtered");
    }
    query
}

/// Loads the four approved+enabled coverage packs with metadata from
/// `source_catalog`, the latest successful COVERAGE import run dataset version
/// and active gated unit/stat counts.
pub async fn load_coverage_packs(
    pool: &PgPool,
) -> Result<Vec<NetworkCoveragePackSummary>, ApiError> {
    sqlx::query_as::<_, NetworkCoveragePackSummary>(AssertSqlSafe(packs_sql()))
        .fetch_all(pool)
        .await
        .map_err(|error| coverage_error("network coverage packs", error))
}

/// Lists gated active coverage units/stats, returning only the newest period
/// per unit/technology/metric unless an explicit `period_date` is provided.
pub async fn list_coverage(
    pool: &PgPool,
    filters: &CoverageFilters,
    page: Pagination,
) -> Result<Page<NetworkCoverageUnitSummary>, ApiError> {
    let items = build_list_items_query(filters, page)
        .build_query_as::<NetworkCoverageUnitSummary>()
        .fetch_all(pool)
        .await
        .map_err(|error| coverage_error("network coverage list", error))?;

    let total = build_list_count_query(filters)
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| coverage_error("network coverage count", error))?;

    Ok(Page {
        items,
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Loads gated country coverage analytics with SQL median (`percentile_cont`)
/// and deterministic ordering. No unweighted average is returned. Medians are
/// computed per `(metric, unit, source_key)` group inside a country/technology
/// breakdown; `units` counts distinct latest unit rows across levels, so
/// callers must not read the aggregate unit count as a single-level total or
/// compare medians across different unit metrics without noting the unit.
pub async fn load_coverage_analytics(
    pool: &PgPool,
    country: Option<&str>,
    technology: Option<&str>,
) -> Result<NetworkCoverageAnalyticsResponse, ApiError> {
    let generated_at = Utc::now();
    let analytics_cte = coverage_analytics_cte();
    let packs = load_coverage_packs(pool).await?;
    let available = !packs.is_empty();
    let gated = !available;

    let country_rows = sqlx::query_as::<_, CountryRow>(AssertSqlSafe(format!(
        "{analytics_cte} {ANALYTICS_BY_COUNTRY_SQL}"
    )))
    .bind(country)
    .bind(technology)
    .fetch_all(pool)
    .await
    .map_err(|error| coverage_error("network coverage analytics countries", error))?;

    let country_tech_rows = sqlx::query_as::<_, CountryTechRow>(AssertSqlSafe(format!(
        "{analytics_cte} {ANALYTICS_COUNTRY_TECH_SQL}"
    )))
    .bind(country)
    .bind(technology)
    .fetch_all(pool)
    .await
    .map_err(|error| coverage_error("network coverage analytics country breakdown", error))?;

    let mut breakdown_by_country: HashMap<String, Vec<NetworkCoverageTechStats>> = HashMap::new();
    for row in country_tech_rows {
        breakdown_by_country
            .entry(row.country_code.clone())
            .or_default()
            .push(row.into_stats());
    }

    let by_country = country_rows
        .into_iter()
        .map(|row| NetworkCoverageCountryStats {
            technology_breakdown: breakdown_by_country
                .remove(&row.country_code)
                .unwrap_or_default(),
            country_code: row.country_code,
            country_name_pl: row.country_name_pl,
            units: row.units,
            latest_period: row.latest_period,
        })
        .collect();

    let by_technology = sqlx::query_as::<_, NetworkCoverageTechStats>(AssertSqlSafe(format!(
        "{analytics_cte} {ANALYTICS_BY_TECHNOLOGY_SQL}"
    )))
    .bind(country)
    .bind(technology)
    .fetch_all(pool)
    .await
    .map_err(|error| coverage_error("network coverage analytics technology", error))?;

    let source_rows = sqlx::query_as::<_, SourceAggRow>(AssertSqlSafe(format!(
        "{analytics_cte} {ANALYTICS_BY_SOURCE_SQL}"
    )))
    .bind(country)
    .bind(technology)
    .fetch_all(pool)
    .await
    .map_err(|error| coverage_error("network coverage analytics source", error))?;
    let mut source_map: HashMap<String, SourceAggRow> = source_rows
        .into_iter()
        .map(|row| (row.source_key.clone(), row))
        .collect();

    let by_source = COVERAGE_SOURCE_KEYS
        .iter()
        .map(|key| {
            let agg = source_map.remove(*key);
            NetworkCoverageSourceStats {
                source_key: (*key).to_string(),
                units: agg.as_ref().map_or(0, |row| row.units),
                stats: agg.as_ref().map_or(0, |row| row.stats),
                latest_period: agg.as_ref().and_then(|row| row.latest_period),
                data_available: agg.is_some_and(|row| row.stats > 0),
            }
        })
        .collect();

    Ok(NetworkCoverageAnalyticsResponse {
        generated_at,
        gated,
        available,
        country_code: country.map(str::to_string),
        packs,
        by_country,
        by_technology,
        by_source,
    })
}
