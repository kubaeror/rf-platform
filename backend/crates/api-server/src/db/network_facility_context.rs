//! Wave 7 gated facility energy/context detail and facility-depth analytics.
//!
//! Every energy/context row is exposed only when both its own source and the
//! parent facility source join `source_catalog` with
//! `enabled AND license_status = 'approved'` (plus the written-consent clause
//! whenever `consent_required` is true), the row is active and the facility is
//! active. Only allowlisted columns are selected: no raw payloads, contacts,
//! notes, addresses, postcodes or consent evidence are read or serialized.
//! `source_url` is defensively restricted to safe external http(s) URLs.

use std::collections::{BTreeSet, HashMap};

use chrono::Utc;
use sqlx::{AssertSqlSafe, PgPool};

use super::network::get_facility_summary;
use super::network_curation::{resolve_public_id, visible_clause};
use super::query_error;
use crate::error::ApiError;
use crate::models::{
    NetworkFacilityContext, NetworkFacilityCountryStats, NetworkFacilityDepthAnalyticsResponse,
    NetworkFacilityDetail, NetworkFacilityEnergy, NetworkFacilityMetricSourceBreakdown,
    NetworkFacilityMetricStats, NetworkFacilitySourceStats, RouteAttribution,
};

/// Accepted energy metric values for the detail/analytics contract.
pub const FACILITY_ENERGY_METRICS: &str = "IT_POWER_KW, TOTAL_POWER_MW, ENERGY_KWH_YEAR, PUE, WUE_L_PER_KWH, ERF, REF, WATER_M3_YEAR, RACK_COUNT, OCCUPANCY_PCT, TIER";
/// Accepted context type values for the detail/analytics contract.
pub const FACILITY_CONTEXT_TYPES: &str =
    "GRID_PROXIMITY, WATER_RISK, SOLAR_PVOUT, WIND_POWER_DENSITY, POWER_PLANT_PROXIMITY";
/// Union allowlist accepted by the facility-depth analytics `metric` filter.
pub const FACILITY_METRICS: &str = "IT_POWER_KW, TOTAL_POWER_MW, ENERGY_KWH_YEAR, PUE, WUE_L_PER_KWH, ERF, REF, WATER_M3_YEAR, RACK_COUNT, OCCUPANCY_PCT, TIER, GRID_PROXIMITY, WATER_RISK, SOLAR_PVOUT, WIND_POWER_DENSITY, POWER_PLANT_PROXIMITY";

pub const ENERGY_EMPTY_NOTICE: &str = "Brak danych energii/PUE — nie szacujemy.";
pub const OSM_GRID_NOTICE: &str =
    "Odległość do sieci OSM jest przybliżeniem topologicznym, nie gwarancją przyłącza.";
pub const WRI_POWER_PLANT_NOTICE: &str = "Odległość do najbliższej elektrowni (WRI GPPD v1.3.0, 2021) to kontekst — nie gwarancja przyłącza ani dostępnej mocy.";

const MAX_ENERGY_ROWS: i64 = 100;
const MAX_CONTEXT_ROWS: i64 = 50;

const CONSENT_GATE_FACILITY: &str = r#"
    AND (
        NOT fsc.consent_required
        OR (
            fsc.consent_reference IS NOT NULL
            AND btrim(fsc.consent_reference) <> ''
            AND fsc.consent_date IS NOT NULL
        )
    )
"#;

const ENERGY_SELECT_SQL: &str = r#"
    SELECT e.metric, e.value::float8 AS value, e.unit, e.period_year,
           e.provenance, e.source_key, e.source_url
    FROM network_facility_energy e
    JOIN source_catalog sc ON sc.key = e.source_key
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
    WHERE e.facility_id = $1 AND e.active
    ORDER BY e.metric ASC, e.period_year DESC, e.source_key ASC, e.id ASC
    LIMIT $2
"#;

const CONTEXT_SELECT_SQL: &str = r#"
    SELECT c.context_type, c.value::float8 AS value, c.unit, c.period_year,
           c.provenance, c.source_key
    FROM network_facility_context c
    JOIN source_catalog sc ON sc.key = c.source_key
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
    WHERE c.facility_id = $1 AND c.active
    ORDER BY c.context_type ASC, c.period_year DESC NULLS LAST,
             c.source_key ASC, c.id ASC
    LIMIT $2
"#;

const ATTRIBUTION_SQL: &str = r#"
    SELECT sc.key AS source_key, sc.license, sc.attribution, sc.terms_url
    FROM source_catalog sc
    WHERE sc.key = ANY($1::text[])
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
    ORDER BY sc.key ASC
"#;

fn energy_cte_body() -> String {
    r#"
filtered_energy AS (
    SELECT e.facility_id, f.country_code::text AS country_code,
           e.metric, e.unit, e.value::float8 AS value,
           e.period_year, e.source_key
    FROM network_facility_energy e
    JOIN network_facilities f ON f.id = e.facility_id AND f.active
    JOIN source_catalog fsc ON fsc.key = f.source_key
     AND fsc.enabled
     AND fsc.license_status = 'approved'
"#
    .to_string()
    .replace(
        "JOIN network_facilities f ON f.id = e.facility_id AND f.active",
        &format!(
            "JOIN network_facilities f ON f.id = e.facility_id AND f.active AND {}",
            visible_clause("FACILITY", "f.id")
        ),
    )
}

fn context_cte_body() -> String {
    r#"
filtered_context AS (
    SELECT c.facility_id, f.country_code::text AS country_code,
           c.context_type AS metric, c.unit, c.value::float8 AS value,
           c.period_year, c.source_key
    FROM network_facility_context c
    JOIN network_facilities f ON f.id = c.facility_id AND f.active
    JOIN source_catalog fsc ON fsc.key = f.source_key
     AND fsc.enabled
     AND fsc.license_status = 'approved'
"#
    .to_string()
    .replace(
        "JOIN network_facilities f ON f.id = c.facility_id AND f.active",
        &format!(
            "JOIN network_facilities f ON f.id = c.facility_id AND f.active AND {}",
            visible_clause("FACILITY", "f.id")
        ),
    )
}

fn energy_cte() -> String {
    format!(
        "{body}
     {CONSENT_GATE_FACILITY}
    JOIN source_catalog esc ON esc.key = e.source_key
     AND esc.enabled
     AND esc.license_status = 'approved'
     AND (
         NOT esc.consent_required
         OR (
             esc.consent_reference IS NOT NULL
             AND btrim(esc.consent_reference) <> ''
             AND esc.consent_date IS NOT NULL
         )
     )
    WHERE e.active
      AND ($1::text IS NULL OR f.country_code::text = $1::text)
      AND ($2::text IS NULL OR e.metric = $2::text)
)",
        body = energy_cte_body()
    )
}

fn context_cte() -> String {
    format!(
        "{body}
     {CONSENT_GATE_FACILITY}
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
    WHERE c.active
      AND ($1::text IS NULL OR f.country_code::text = $1::text)
      AND ($2::text IS NULL OR c.context_type = $2::text)
)",
        body = context_cte_body()
    )
}

fn combined_ctes() -> String {
    format!("WITH {}, {}", energy_cte(), context_cte())
}

fn facility_depth_available_sql() -> String {
    format!(
        r#"
    SELECT (
        EXISTS (
            SELECT 1
            FROM network_facility_energy e
            JOIN network_facilities f ON f.id = e.facility_id AND f.active AND {facility_visible}
            JOIN source_catalog fsc ON fsc.key = f.source_key
             AND fsc.enabled
             AND fsc.license_status = 'approved'
             AND (
                 NOT fsc.consent_required
                 OR (
                     fsc.consent_reference IS NOT NULL
                     AND btrim(fsc.consent_reference) <> ''
                     AND fsc.consent_date IS NOT NULL
                 )
             )
            JOIN source_catalog esc ON esc.key = e.source_key
             AND esc.enabled
             AND esc.license_status = 'approved'
             AND (
                 NOT esc.consent_required
                 OR (
                     esc.consent_reference IS NOT NULL
                     AND btrim(esc.consent_reference) <> ''
                     AND esc.consent_date IS NOT NULL
                 )
             )
            WHERE e.active
        )
        OR EXISTS (
            SELECT 1
            FROM network_facility_context c
            JOIN network_facilities f ON f.id = c.facility_id AND f.active AND {facility_visible}
            JOIN source_catalog fsc ON fsc.key = f.source_key
             AND fsc.enabled
             AND fsc.license_status = 'approved'
             AND (
                 NOT fsc.consent_required
                 OR (
                     fsc.consent_reference IS NOT NULL
                     AND btrim(fsc.consent_reference) <> ''
                     AND fsc.consent_date IS NOT NULL
                 )
             )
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
            WHERE c.active
        )
    )
"#,
        facility_visible = visible_clause("FACILITY", "f.id"),
    )
}

const REPORTED_FACILITIES_SQL: &str = r#"
    SELECT count(DISTINCT facility_id)::bigint
    FROM (
        SELECT facility_id FROM filtered_energy
        UNION
        SELECT facility_id FROM filtered_context
    ) reported
"#;

const ENERGY_AGGREGATE_SQL: &str = r#"
    SELECT metric, unit, count(*)::bigint AS count,
           min(value)::float8 AS min,
           percentile_cont(0.5) WITHIN GROUP (ORDER BY value)::float8 AS median,
           max(value)::float8 AS max,
           max(period_year)::smallint AS period_max
    FROM filtered_energy
    GROUP BY metric, unit
    ORDER BY metric ASC, unit ASC
"#;

const CONTEXT_AGGREGATE_SQL: &str = r#"
    SELECT metric, unit, count(*)::bigint AS count,
           min(value)::float8 AS min,
           percentile_cont(0.5) WITHIN GROUP (ORDER BY value)::float8 AS median,
           max(value)::float8 AS max,
           max(period_year)::smallint AS period_max
    FROM filtered_context
    GROUP BY metric, unit
    ORDER BY metric ASC, unit ASC
"#;

const ENERGY_BREAKDOWN_SQL: &str = r#"
    SELECT metric, unit, source_key, count(*)::bigint AS count
    FROM filtered_energy
    GROUP BY metric, unit, source_key
    ORDER BY metric ASC, unit ASC, source_key ASC
"#;

const CONTEXT_BREAKDOWN_SQL: &str = r#"
    SELECT metric, unit, source_key, count(*)::bigint AS count
    FROM filtered_context
    GROUP BY metric, unit, source_key
    ORDER BY metric ASC, unit ASC, source_key ASC
"#;

const BY_COUNTRY_SQL: &str = r#"
    , country_codes AS (
        SELECT country_code FROM filtered_energy WHERE country_code IS NOT NULL
        UNION
        SELECT country_code FROM filtered_context WHERE country_code IS NOT NULL
    )
    SELECT cc.country_code,
           gc.name_pl AS country_name_pl,
           (
               SELECT count(DISTINCT u.facility_id)::bigint
               FROM (
                   SELECT facility_id, country_code FROM filtered_energy
                   UNION
                   SELECT facility_id, country_code FROM filtered_context
               ) u
               WHERE u.country_code = cc.country_code
           ) AS reported_facilities,
           (
               SELECT count(*)::bigint
               FROM filtered_energy fe
               WHERE fe.country_code = cc.country_code
           ) AS energy_values,
           (
               SELECT count(*)::bigint
               FROM filtered_context fc
               WHERE fc.country_code = cc.country_code
           ) AS context_values
    FROM country_codes cc
    JOIN geo_countries gc ON gc.code::text = cc.country_code
    ORDER BY cc.country_code ASC
"#;

const BY_SOURCE_SQL: &str = r#"
    SELECT source_key,
           sum(energy_values)::bigint AS energy_values,
           sum(context_values)::bigint AS context_values
    FROM (
        SELECT source_key, count(*)::bigint AS energy_values,
               0::bigint AS context_values
        FROM filtered_energy
        GROUP BY source_key
        UNION ALL
        SELECT source_key, 0::bigint AS energy_values,
               count(*)::bigint AS context_values
        FROM filtered_context
        GROUP BY source_key
    ) per_source
    GROUP BY source_key
    ORDER BY source_key ASC
"#;

#[derive(Debug, sqlx::FromRow)]
struct EnergyRow {
    metric: String,
    value: f64,
    unit: String,
    period_year: i16,
    provenance: String,
    source_key: String,
    source_url: Option<String>,
}

impl From<EnergyRow> for NetworkFacilityEnergy {
    fn from(row: EnergyRow) -> Self {
        Self {
            metric: row.metric,
            value: row.value,
            unit: row.unit,
            period_year: row.period_year,
            provenance: row.provenance,
            source_key: row.source_key,
            source_url: sanitize_source_url(row.source_url),
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct AttributionRow {
    source_key: String,
    license: Option<String>,
    attribution: Option<String>,
    terms_url: Option<String>,
}

impl From<AttributionRow> for RouteAttribution {
    fn from(row: AttributionRow) -> Self {
        Self {
            source_key: row.source_key,
            license: row.license,
            attribution: row.attribution,
            terms_url: row.terms_url,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct MetricAggregateRow {
    metric: String,
    unit: String,
    count: i64,
    min: f64,
    median: f64,
    max: f64,
    period_max: Option<i16>,
}

#[derive(Debug, sqlx::FromRow)]
struct BreakdownRow {
    metric: String,
    unit: String,
    source_key: String,
    count: i64,
}

#[derive(Debug, sqlx::FromRow)]
struct SourceAggregateRow {
    source_key: String,
    energy_values: i64,
    context_values: i64,
}

fn facility_context_error(context: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        "network facility context query failed",
        "network facility energy/context data unavailable",
        error,
    )
}

/// Restricts `source_url` to a safe external http(s) URL: non-empty host, at
/// most 500 characters, no credentials (`@`), whitespace, control chars or
/// backslashes. Unsafe values are omitted rather than serialized.
fn sanitize_source_url(raw: Option<String>) -> Option<String> {
    let raw = raw?;
    let value = raw.trim();
    if value.is_empty() || value.len() > 500 || value.contains('@') || value.contains('\\') {
        return None;
    }
    if value
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return None;
    }
    let rest = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))?;
    if rest.is_empty() {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if host.is_empty() || host.starts_with(':') {
        return None;
    }
    Some(value.to_string())
}

fn detail_notices(
    energy: &[NetworkFacilityEnergy],
    context: &[NetworkFacilityContext],
) -> Vec<String> {
    let mut notices = Vec::new();
    if energy.is_empty() {
        notices.push(ENERGY_EMPTY_NOTICE.to_string());
    }
    if context
        .iter()
        .any(|row| row.context_type == "GRID_PROXIMITY")
    {
        notices.push(OSM_GRID_NOTICE.to_string());
    }
    if context
        .iter()
        .any(|row| row.context_type == "POWER_PLANT_PROXIMITY")
    {
        notices.push(WRI_POWER_PLANT_NOTICE.to_string());
    }
    notices
}

fn analytics_notices(
    energy_metrics: &[NetworkFacilityMetricStats],
    context_metrics: &[NetworkFacilityMetricStats],
) -> Vec<String> {
    let mut notices = Vec::new();
    if energy_metrics.is_empty() {
        notices.push(ENERGY_EMPTY_NOTICE.to_string());
    }
    if context_metrics
        .iter()
        .any(|row| row.metric == "GRID_PROXIMITY")
    {
        notices.push(OSM_GRID_NOTICE.to_string());
    }
    if context_metrics
        .iter()
        .any(|row| row.metric == "POWER_PLANT_PROXIMITY")
    {
        notices.push(WRI_POWER_PLANT_NOTICE.to_string());
    }
    notices
}

async fn load_energy(
    pool: &PgPool,
    facility_id: i64,
) -> Result<Vec<NetworkFacilityEnergy>, ApiError> {
    let rows = sqlx::query_as::<_, EnergyRow>(ENERGY_SELECT_SQL)
        .bind(facility_id)
        .bind(MAX_ENERGY_ROWS)
        .fetch_all(pool)
        .await
        .map_err(|error| facility_context_error("network facility energy", error))?;
    Ok(rows.into_iter().map(NetworkFacilityEnergy::from).collect())
}

async fn load_context(
    pool: &PgPool,
    facility_id: i64,
) -> Result<Vec<NetworkFacilityContext>, ApiError> {
    sqlx::query_as::<_, NetworkFacilityContext>(CONTEXT_SELECT_SQL)
        .bind(facility_id)
        .bind(MAX_CONTEXT_ROWS)
        .fetch_all(pool)
        .await
        .map_err(|error| facility_context_error("network facility context", error))
}

async fn load_attributions(
    pool: &PgPool,
    keys: Vec<String>,
) -> Result<Vec<RouteAttribution>, ApiError> {
    let rows = sqlx::query_as::<_, AttributionRow>(ATTRIBUTION_SQL)
        .bind(keys.clone())
        .fetch_all(pool)
        .await
        .map_err(|error| facility_context_error("network facility attributions", error))?;
    let mut by_key: HashMap<String, RouteAttribution> = rows
        .into_iter()
        .map(|row| {
            let attribution = RouteAttribution::from(row);
            (attribution.source_key.clone(), attribution)
        })
        .collect();
    Ok(keys
        .into_iter()
        .map(|source_key| {
            by_key.remove(&source_key).unwrap_or(RouteAttribution {
                source_key,
                license: None,
                attribution: None,
                terms_url: None,
            })
        })
        .collect())
}

/// Loads one gated facility detail with at most 100 energy rows and 50 context
/// rows, or `None` for a missing/inactive/gated facility.
pub async fn load_facility_detail(
    pool: &PgPool,
    id: i64,
) -> Result<Option<NetworkFacilityDetail>, ApiError> {
    let Some(id) = resolve_public_id(pool, "FACILITY", id).await? else {
        return Ok(None);
    };
    let Some(facility) = get_facility_summary(pool, id).await? else {
        return Ok(None);
    };
    let energy = load_energy(pool, id).await?;
    let context = load_context(pool, id).await?;

    let mut source_keys = BTreeSet::new();
    source_keys.insert(facility.source_key.clone());
    for row in &energy {
        source_keys.insert(row.source_key.clone());
    }
    for row in &context {
        source_keys.insert(row.source_key.clone());
    }
    let attributions = load_attributions(pool, source_keys.into_iter().collect()).await?;
    let notices = detail_notices(&energy, &context);

    Ok(Some(NetworkFacilityDetail {
        facility,
        energy,
        context,
        attributions,
        notices,
    }))
}

async fn load_metric_breakdowns(
    pool: &PgPool,
    cte_prefix: &str,
    breakdown_sql: &str,
    country: Option<&str>,
    metric: Option<&str>,
    context: &'static str,
) -> Result<HashMap<(String, String), Vec<NetworkFacilityMetricSourceBreakdown>>, ApiError> {
    let rows =
        sqlx::query_as::<_, BreakdownRow>(AssertSqlSafe(format!("{cte_prefix} {breakdown_sql}")))
            .bind(country)
            .bind(metric)
            .fetch_all(pool)
            .await
            .map_err(|error| facility_context_error(context, error))?;
    let mut grouped: HashMap<(String, String), Vec<NetworkFacilityMetricSourceBreakdown>> =
        HashMap::new();
    for row in rows {
        grouped.entry((row.metric, row.unit)).or_default().push(
            NetworkFacilityMetricSourceBreakdown {
                source_key: row.source_key,
                count: row.count,
            },
        );
    }
    Ok(grouped)
}

async fn load_metric_stats(
    pool: &PgPool,
    cte_prefix: &str,
    aggregate_sql: &str,
    breakdown_sql: &str,
    country: Option<&str>,
    metric: Option<&str>,
    context: &'static str,
) -> Result<Vec<NetworkFacilityMetricStats>, ApiError> {
    let mut breakdowns =
        load_metric_breakdowns(pool, cte_prefix, breakdown_sql, country, metric, context).await?;
    let rows = sqlx::query_as::<_, MetricAggregateRow>(AssertSqlSafe(format!(
        "{cte_prefix} {aggregate_sql}"
    )))
    .bind(country)
    .bind(metric)
    .fetch_all(pool)
    .await
    .map_err(|error| facility_context_error(context, error))?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let key = (row.metric.clone(), row.unit.clone());
            let source_breakdown = breakdowns.remove(&key).unwrap_or_default();
            NetworkFacilityMetricStats {
                metric: row.metric,
                unit: row.unit,
                count: row.count,
                min: row.min,
                median: row.median,
                max: row.max,
                period_max: row.period_max,
                source_breakdown,
            }
        })
        .collect())
}

/// Loads gated facility-depth analytics, optionally narrowed by ISO2 country
/// and an allowlisted energy metric / context type. Median/min/max and
/// period_max are computed in SQL; no unweighted average or fabricated value
/// is produced. When no gated active energy/context data exists the response
/// returns `available=false`, `gated=true` and empty lists.
pub async fn load_facility_depth_analytics(
    pool: &PgPool,
    country: Option<&str>,
    metric: Option<&str>,
) -> Result<NetworkFacilityDepthAnalyticsResponse, ApiError> {
    let generated_at = Utc::now();
    let available: bool = sqlx::query_scalar(AssertSqlSafe(facility_depth_available_sql()))
        .fetch_one(pool)
        .await
        .map_err(|error| facility_context_error("network facility depth availability", error))?;
    let gated = !available;

    let combined = combined_ctes();
    let reported_facilities: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
        "{combined} {REPORTED_FACILITIES_SQL}"
    )))
    .bind(country)
    .bind(metric)
    .fetch_one(pool)
    .await
    .map_err(|error| facility_context_error("network facility depth reported facilities", error))?;

    let energy_cte_with = format!("WITH {}", energy_cte());
    let context_cte_with = format!("WITH {}", context_cte());

    let energy_metrics = load_metric_stats(
        pool,
        &energy_cte_with,
        ENERGY_AGGREGATE_SQL,
        ENERGY_BREAKDOWN_SQL,
        country,
        metric,
        "network facility depth energy metrics",
    )
    .await?;
    let context_metrics = load_metric_stats(
        pool,
        &context_cte_with,
        CONTEXT_AGGREGATE_SQL,
        CONTEXT_BREAKDOWN_SQL,
        country,
        metric,
        "network facility depth context metrics",
    )
    .await?;

    let by_country = sqlx::query_as::<_, NetworkFacilityCountryStats>(AssertSqlSafe(format!(
        "{combined} {BY_COUNTRY_SQL}"
    )))
    .bind(country)
    .bind(metric)
    .fetch_all(pool)
    .await
    .map_err(|error| facility_context_error("network facility depth countries", error))?;

    let source_rows = sqlx::query_as::<_, SourceAggregateRow>(AssertSqlSafe(format!(
        "{combined} {BY_SOURCE_SQL}"
    )))
    .bind(country)
    .bind(metric)
    .fetch_all(pool)
    .await
    .map_err(|error| facility_context_error("network facility depth sources", error))?;
    let by_source = source_rows
        .into_iter()
        .map(|row| NetworkFacilitySourceStats {
            source_key: row.source_key,
            energy_values: row.energy_values,
            context_values: row.context_values,
            data_available: row.energy_values + row.context_values > 0,
        })
        .collect();

    let notices = analytics_notices(&energy_metrics, &context_metrics);

    Ok(NetworkFacilityDepthAnalyticsResponse {
        generated_at,
        gated,
        available,
        reported_facilities,
        energy_metrics,
        context_metrics,
        by_country,
        by_source,
        notices,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        ENERGY_EMPTY_NOTICE, OSM_GRID_NOTICE, WRI_POWER_PLANT_NOTICE, analytics_notices,
        detail_notices, sanitize_source_url,
    };
    use crate::models::{
        NetworkFacilityContext, NetworkFacilityEnergy, NetworkFacilityMetricStats,
    };

    fn energy_row() -> NetworkFacilityEnergy {
        NetworkFacilityEnergy {
            metric: "PUE".to_string(),
            value: 1.4,
            unit: "ratio".to_string(),
            period_year: 2024,
            provenance: "SOURCE".to_string(),
            source_key: "TEST_ENERGY_DISCLOSURE".to_string(),
            source_url: None,
        }
    }

    fn context_row(context_type: &str) -> NetworkFacilityContext {
        NetworkFacilityContext {
            context_type: context_type.to_string(),
            value: 1.0,
            unit: "km".to_string(),
            period_year: Some(2024),
            provenance: "DERIVED".to_string(),
            source_key: "OSM".to_string(),
        }
    }

    fn metric(metric: &str) -> NetworkFacilityMetricStats {
        NetworkFacilityMetricStats {
            metric: metric.to_string(),
            unit: "km".to_string(),
            count: 1,
            min: 1.0,
            median: 1.0,
            max: 1.0,
            period_max: Some(2024),
            source_breakdown: Vec::new(),
        }
    }

    #[test]
    fn source_url_sanitizer_allows_only_safe_external_http_urls() {
        assert_eq!(
            sanitize_source_url(Some(" https://example.test/disclosure?a=1 ".to_string())),
            Some("https://example.test/disclosure?a=1".to_string())
        );
        assert_eq!(
            sanitize_source_url(Some("http://example.test/path".to_string())),
            Some("http://example.test/path".to_string())
        );
        for invalid in [
            "javascript:alert(1)",
            "https://user@example.test/path",
            "https://example.test/a b",
            "https://",
            "ftp://example.test/file",
            "https://example.test\\path",
        ] {
            assert_eq!(
                sanitize_source_url(Some(invalid.to_string())),
                None,
                "{invalid}"
            );
        }
        assert_eq!(
            sanitize_source_url(Some(format!("https://example.test/{}", "a".repeat(500)))),
            None
        );
        assert_eq!(sanitize_source_url(None), None);
    }

    #[test]
    fn notices_are_ordered_and_conditional() {
        assert_eq!(
            detail_notices(&[], &[]),
            vec![ENERGY_EMPTY_NOTICE.to_string()]
        );
        assert_eq!(detail_notices(&[energy_row()], &[]), Vec::<String>::new());
        assert_eq!(
            detail_notices(
                &[],
                &[
                    context_row("POWER_PLANT_PROXIMITY"),
                    context_row("GRID_PROXIMITY")
                ]
            ),
            vec![
                ENERGY_EMPTY_NOTICE.to_string(),
                OSM_GRID_NOTICE.to_string(),
                WRI_POWER_PLANT_NOTICE.to_string(),
            ]
        );
        assert_eq!(
            detail_notices(&[energy_row()], &[context_row("GRID_PROXIMITY")]),
            vec![OSM_GRID_NOTICE.to_string()]
        );
        assert_eq!(
            detail_notices(&[energy_row()], &[context_row("WATER_RISK")]),
            Vec::<String>::new()
        );

        assert_eq!(
            analytics_notices(&[], &[]),
            vec![ENERGY_EMPTY_NOTICE.to_string()]
        );
        assert_eq!(
            analytics_notices(&[metric("PUE")], &[]),
            Vec::<String>::new()
        );
        assert_eq!(
            analytics_notices(&[], &[metric("GRID_PROXIMITY")]),
            vec![ENERGY_EMPTY_NOTICE.to_string(), OSM_GRID_NOTICE.to_string(),]
        );
        assert_eq!(
            analytics_notices(
                &[metric("PUE")],
                &[metric("GRID_PROXIMITY"), metric("POWER_PLANT_PROXIMITY")]
            ),
            vec![
                OSM_GRID_NOTICE.to_string(),
                WRI_POWER_PLANT_NOTICE.to_string(),
            ]
        );
    }
}
