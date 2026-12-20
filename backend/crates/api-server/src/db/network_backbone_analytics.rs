//! Wave 7 gated network backbone analytics query layer.
//!
//! Every route, segment, landing point and relation aggregate joins
//! `source_catalog sc ON sc.key = t.source_key AND sc.enabled AND
//! sc.license_status = 'approved'` and only counts active rows. Disabled,
//! pending or rejected sources therefore contribute zero rows and zero
//! aggregates. No raw payloads, contacts, e-mail addresses, phone numbers,
//! notes, IP addresses or consent references are selected, and `capacity_gbps`
//! is deliberately never summed or exposed because route capacity data is
//! incomplete.

use std::collections::HashMap;

use chrono::Utc;
use sqlx::PgPool;

use super::network::list_sources;
use super::network_curation::{source_gate_condition, visible_clause};
use super::query_error;
use crate::error::ApiError;
use crate::models::{
    BackboneCountryStats, BackboneOwnerStats, BackboneSourceStats, BackboneStatusStats,
    BackboneTotals, BackboneTypeStats, NetworkBackboneAnalyticsResponse, NetworkSourcesResponse,
};

/// `true` iff every route/landing backbone source is disabled or not approved.
/// The source set is derived from all route/landing/segment/relation source
/// keys present in storage plus the known empty-data scaffold keys, so a new
/// backbone source cannot silently bypass the gate.
fn backbone_gated_sql() -> String {
    format!(
        r#"
    SELECT NOT EXISTS (
        SELECT 1
        FROM source_catalog sc
        WHERE sc.key IN (
            SELECT source_key FROM network_routes
            UNION SELECT source_key FROM network_landing_points
            UNION SELECT source_key FROM network_route_segments
            UNION SELECT source_key FROM network_route_landings
            UNION SELECT unnest(
                ARRAY['OSM', 'EMODNET_HA', 'WIKIDATA', 'OPEN_FIBRE_DATA']::text[]
            )
        )
          AND {gate}
    )
"#,
        gate = source_gate_condition("sc"),
    )
}

fn backbone_cte_prefix() -> String {
    format!(
        r#"
    WITH filtered_routes AS (
        SELECT r.id, r.source_key, r.route_type, r.status, r.cross_border,
               r.length_km, r.owners
        FROM network_routes r
        JOIN source_catalog sc ON sc.key = r.source_key
         AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
        WHERE r.active
          AND {route_visible}
          AND (
              $1::text IS NULL
              OR EXISTS (
                  SELECT 1 FROM network_route_segments cs
                  JOIN source_catalog cssc ON cssc.key = cs.source_key
                   AND cssc.enabled AND cssc.license_status = 'approved' AND (NOT cssc.consent_required OR (cssc.consent_reference IS NOT NULL AND btrim(cssc.consent_reference) <> '' AND cssc.consent_date IS NOT NULL))
                  WHERE cs.route_id = r.id AND cs.active
                    AND (cs.from_country_code::text = $1 OR cs.to_country_code::text = $1)
              )
              OR EXISTS (
                  SELECT 1 FROM network_route_landings crl
                  JOIN source_catalog crlsc ON crlsc.key = crl.source_key
                   AND crlsc.enabled AND crlsc.license_status = 'approved' AND (NOT crlsc.consent_required OR (crlsc.consent_reference IS NOT NULL AND btrim(crlsc.consent_reference) <> '' AND crlsc.consent_date IS NOT NULL))
                  JOIN network_landing_points clp ON clp.id = crl.landing_id AND clp.active
                  JOIN source_catalog clpsc ON clpsc.key = clp.source_key
                   AND clpsc.enabled AND clpsc.license_status = 'approved' AND (NOT clpsc.consent_required OR (clpsc.consent_reference IS NOT NULL AND btrim(clpsc.consent_reference) <> '' AND clpsc.consent_date IS NOT NULL))
                  WHERE crl.route_id = r.id AND crl.active
                    AND {landing_visible_clp}
                    AND clp.country_code::text = $1
              )
          )
          AND ($2::text IS NULL OR r.route_type = $2)
          AND ($3::text IS NULL OR r.status = $3)
    ),
    filtered_landings AS (
        SELECT lp.id, lp.source_key, lp.country_code::text AS country_code
        FROM network_landing_points lp
        JOIN source_catalog lsc ON lsc.key = lp.source_key
         AND lsc.enabled AND lsc.license_status = 'approved' AND (NOT lsc.consent_required OR (lsc.consent_reference IS NOT NULL AND btrim(lsc.consent_reference) <> '' AND lsc.consent_date IS NOT NULL))
        WHERE lp.active
          AND {landing_visible}
          AND ($1::text IS NULL OR lp.country_code::text = $1)
    )"#,
        route_visible = visible_clause("ROUTE", "r.id"),
        landing_visible_clp = visible_clause("LANDING", "clp.id"),
        landing_visible = visible_clause("LANDING", "lp.id"),
    )
}

const TOTALS_SQL: &str = r#"
    SELECT
        (SELECT count(*) FROM filtered_routes)::bigint AS routes,
        (SELECT count(*) FROM filtered_routes WHERE status = 'ACTIVE')::bigint
            AS active_routes,
        (SELECT count(*) FROM filtered_routes WHERE cross_border)::bigint
            AS cross_border_routes,
        (SELECT count(*) FROM filtered_routes
         WHERE route_type = 'SUBMARINE_CABLE')::bigint AS submarine_cables,
        (SELECT count(*) FROM filtered_routes
         WHERE route_type = 'TERRESTRIAL_FIBER')::bigint AS terrestrial_fiber,
        (SELECT count(*) FROM filtered_landings)::bigint AS landing_points,
        (SELECT count(*) FROM network_route_segments bs
         JOIN source_catalog bssc ON bssc.key = bs.source_key
          AND bssc.enabled AND bssc.license_status = 'approved' AND (NOT bssc.consent_required OR (bssc.consent_reference IS NOT NULL AND btrim(bssc.consent_reference) <> '' AND bssc.consent_date IS NOT NULL))
         JOIN filtered_routes fr ON fr.id = bs.route_id
         WHERE bs.active)::bigint AS segments,
        (SELECT count(*) FROM network_route_segments bs
         JOIN source_catalog bssc ON bssc.key = bs.source_key
          AND bssc.enabled AND bssc.license_status = 'approved' AND (NOT bssc.consent_required OR (bssc.consent_reference IS NOT NULL AND btrim(bssc.consent_reference) <> '' AND bssc.consent_date IS NOT NULL))
         JOIN filtered_routes fr ON fr.id = bs.route_id
         WHERE bs.active AND bs.is_approximate)::bigint AS approximate_segments,
        (SELECT SUM(fr.length_km)::float8 FROM filtered_routes fr) AS known_length_km
"#;

const BY_STATUS_SQL: &str = r#"
    SELECT status, count(*)::bigint AS routes
    FROM filtered_routes
    GROUP BY status
    ORDER BY status ASC
"#;

const BY_TYPE_SQL: &str = r#"
    SELECT route_type, count(*)::bigint AS routes,
           SUM(length_km)::float8 AS known_length_km
    FROM filtered_routes
    GROUP BY route_type
    ORDER BY route_type ASC
"#;

const TOP_OWNERS_SQL: &str = r#"
    SELECT owner, count(*)::bigint AS routes
    FROM (
        SELECT DISTINCT fr.id AS route_id, o.owner
        FROM filtered_routes fr
        CROSS JOIN LATERAL unnest(COALESCE(fr.owners, ARRAY[]::text[])) AS o(owner)
    ) distinct_route_owners
    GROUP BY owner
    ORDER BY routes DESC, owner ASC
    LIMIT 20
"#;

fn by_country_tail() -> String {
    format!(
        r#"
    , route_country_links AS (
        SELECT DISTINCT fr.id AS route_id, fs.from_country_code::text AS country_code
        FROM filtered_routes fr
        JOIN network_route_segments fs ON fs.route_id = fr.id AND fs.active
        JOIN source_catalog fssc ON fssc.key = fs.source_key
         AND fssc.enabled AND fssc.license_status = 'approved' AND (NOT fssc.consent_required OR (fssc.consent_reference IS NOT NULL AND btrim(fssc.consent_reference) <> '' AND fssc.consent_date IS NOT NULL))
        WHERE fs.from_country_code IS NOT NULL
        UNION
        SELECT DISTINCT fr.id, fs.to_country_code::text
        FROM filtered_routes fr
        JOIN network_route_segments fs ON fs.route_id = fr.id AND fs.active
        JOIN source_catalog fssc ON fssc.key = fs.source_key
         AND fssc.enabled AND fssc.license_status = 'approved' AND (NOT fssc.consent_required OR (fssc.consent_reference IS NOT NULL AND btrim(fssc.consent_reference) <> '' AND fssc.consent_date IS NOT NULL))
        WHERE fs.to_country_code IS NOT NULL
        UNION
        SELECT DISTINCT fr.id, flp.country_code::text
        FROM filtered_routes fr
        JOIN network_route_landings frl ON frl.route_id = fr.id AND frl.active
        JOIN source_catalog frlsc ON frlsc.key = frl.source_key
         AND frlsc.enabled AND frlsc.license_status = 'approved' AND (NOT frlsc.consent_required OR (frlsc.consent_reference IS NOT NULL AND btrim(frlsc.consent_reference) <> '' AND frlsc.consent_date IS NOT NULL))
        JOIN network_landing_points flp ON flp.id = frl.landing_id AND flp.active
        JOIN source_catalog flpsc ON flpsc.key = flp.source_key
         AND flpsc.enabled AND flpsc.license_status = 'approved' AND (NOT flpsc.consent_required OR (flpsc.consent_reference IS NOT NULL AND btrim(flpsc.consent_reference) <> '' AND flpsc.consent_date IS NOT NULL))
        WHERE flp.country_code IS NOT NULL
          AND {landing_visible_flp}
    ),
    all_countries AS (
        SELECT DISTINCT country_code FROM route_country_links
        WHERE ($1::text IS NULL OR country_code = $1)
        UNION
        SELECT DISTINCT country_code FROM filtered_landings
        WHERE country_code IS NOT NULL
          AND ($1::text IS NULL OR country_code = $1)
    )
    SELECT ac.country_code, COALESCE(gc.name_pl, ac.country_code) AS country_name_pl,
           (SELECT count(DISTINCT rcl.route_id)
            FROM route_country_links rcl
            WHERE rcl.country_code = ac.country_code)::bigint AS routes,
           (SELECT count(DISTINCT rcl.route_id)
            FROM route_country_links rcl
            JOIN filtered_routes fr ON fr.id = rcl.route_id
            WHERE rcl.country_code = ac.country_code
              AND fr.route_type = 'SUBMARINE_CABLE')::bigint AS submarine_cables,
           (SELECT count(DISTINCT rcl.route_id)
            FROM route_country_links rcl
            JOIN filtered_routes fr ON fr.id = rcl.route_id
            WHERE rcl.country_code = ac.country_code
              AND fr.cross_border)::bigint AS cross_border_routes,
           (SELECT count(*) FROM filtered_landings fl
            WHERE fl.country_code = ac.country_code)::bigint AS landings
    FROM all_countries ac
    LEFT JOIN geo_countries gc ON gc.code::text = ac.country_code
    ORDER BY routes DESC, landings DESC, ac.country_code ASC
    LIMIT 50
"#,
        landing_visible_flp = visible_clause("LANDING", "flp.id"),
    )
}

const ROUTE_SOURCE_COUNTS_SQL: &str = r#"
    SELECT source_key, count(*)::bigint AS count
    FROM filtered_routes
    GROUP BY source_key
"#;

const LANDING_SOURCE_COUNTS_SQL: &str = r#"
    SELECT source_key, count(*)::bigint AS count
    FROM filtered_landings
    GROUP BY source_key
"#;

#[derive(Debug, sqlx::FromRow)]
struct TotalsRow {
    routes: i64,
    active_routes: i64,
    cross_border_routes: i64,
    submarine_cables: i64,
    terrestrial_fiber: i64,
    landing_points: i64,
    segments: i64,
    approximate_segments: i64,
    known_length_km: Option<f64>,
}

impl From<TotalsRow> for (BackboneTotals, Option<f64>) {
    fn from(row: TotalsRow) -> Self {
        (
            BackboneTotals {
                routes: row.routes,
                active_routes: row.active_routes,
                cross_border_routes: row.cross_border_routes,
                submarine_cables: row.submarine_cables,
                terrestrial_fiber: row.terrestrial_fiber,
                landing_points: row.landing_points,
                segments: row.segments,
                approximate_segments: row.approximate_segments,
            },
            row.known_length_km,
        )
    }
}

fn backbone_error(context: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        "network backbone analytics query failed",
        "network backbone analytics unavailable",
        error,
    )
}

#[derive(Debug, sqlx::FromRow)]
struct SourceCountRow {
    source_key: String,
    count: i64,
}

/// Loads the current gated backbone analytics, optionally narrowed by ISO2
/// country, route type and route status. Filter values are validated by the
/// route before reaching this function and are only ever bound parameters.
pub async fn load_backbone_analytics(
    pool: &PgPool,
    country: Option<&str>,
    route_type: Option<&str>,
    status: Option<&str>,
) -> Result<NetworkBackboneAnalyticsResponse, ApiError> {
    let generated_at = Utc::now();
    let cte_prefix = backbone_cte_prefix();
    let by_country_tail = by_country_tail();
    let gated = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(backbone_gated_sql()))
        .fetch_one(pool)
        .await
        .map_err(|error| backbone_error("network backbone gate", error))?;

    let totals_row =
        sqlx::query_as::<_, TotalsRow>(sqlx::AssertSqlSafe(format!("{cte_prefix} {TOTALS_SQL}")))
            .bind(country)
            .bind(route_type)
            .bind(status)
            .fetch_one(pool)
            .await
            .map_err(|error| backbone_error("network backbone totals", error))?;
    let (totals, known_length_km) = totals_row.into();

    let by_country = sqlx::query_as::<_, BackboneCountryStats>(sqlx::AssertSqlSafe(format!(
        "{cte_prefix} {by_country_tail}"
    )))
    .bind(country)
    .bind(route_type)
    .bind(status)
    .fetch_all(pool)
    .await
    .map_err(|error| backbone_error("network backbone countries", error))?;

    let by_status = sqlx::query_as::<_, BackboneStatusStats>(sqlx::AssertSqlSafe(format!(
        "{cte_prefix} {BY_STATUS_SQL}"
    )))
    .bind(country)
    .bind(route_type)
    .bind(status)
    .fetch_all(pool)
    .await
    .map_err(|error| backbone_error("network backbone statuses", error))?;

    let by_type = sqlx::query_as::<_, BackboneTypeStats>(sqlx::AssertSqlSafe(format!(
        "{cte_prefix} {BY_TYPE_SQL}"
    )))
    .bind(country)
    .bind(route_type)
    .bind(status)
    .fetch_all(pool)
    .await
    .map_err(|error| backbone_error("network backbone types", error))?;

    let top_owners = sqlx::query_as::<_, BackboneOwnerStats>(sqlx::AssertSqlSafe(format!(
        "{cte_prefix} {TOP_OWNERS_SQL}"
    )))
    .bind(country)
    .bind(route_type)
    .bind(status)
    .fetch_all(pool)
    .await
    .map_err(|error| backbone_error("network backbone owners", error))?;

    let route_counts = sqlx::query_as::<_, SourceCountRow>(sqlx::AssertSqlSafe(format!(
        "{cte_prefix} {ROUTE_SOURCE_COUNTS_SQL}"
    )))
    .bind(country)
    .bind(route_type)
    .bind(status)
    .fetch_all(pool)
    .await
    .map_err(|error| backbone_error("network backbone route sources", error))?;
    let landing_counts = sqlx::query_as::<_, SourceCountRow>(sqlx::AssertSqlSafe(format!(
        "{cte_prefix} {LANDING_SOURCE_COUNTS_SQL}"
    )))
    .bind(country)
    .bind(route_type)
    .bind(status)
    .fetch_all(pool)
    .await
    .map_err(|error| backbone_error("network backbone landing sources", error))?;

    let route_counts: HashMap<String, i64> = route_counts
        .into_iter()
        .map(|row| (row.source_key, row.count))
        .collect();
    let landing_counts: HashMap<String, i64> = landing_counts
        .into_iter()
        .map(|row| (row.source_key, row.count))
        .collect();

    let NetworkSourcesResponse {
        generated_at: _,
        sources,
    } = list_sources(pool).await?;
    let by_source = sources
        .iter()
        .map(|source| BackboneSourceStats {
            source_key: source.key.clone(),
            routes: route_counts.get(&source.key).copied().unwrap_or(0),
            landings: landing_counts.get(&source.key).copied().unwrap_or(0),
            data_available: source.data_available,
        })
        .collect();

    Ok(NetworkBackboneAnalyticsResponse {
        generated_at,
        gated,
        totals,
        known_length_km,
        by_country,
        by_status,
        by_type,
        top_owners,
        by_source,
        freshness: sources,
    })
}
