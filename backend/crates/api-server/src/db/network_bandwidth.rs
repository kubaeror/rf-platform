//! Wave 7 gated network bandwidth analytics query layer.
//!
//! The response keeps three independent sections: declared IXP port capacity
//! (`PEERINGDB` member rows, self-reported), country bandwidth indicators
//! (`WORLD_BANK_BANDWIDTH` archive and `ITU_DATAHUB_BANDWIDTH`, ITU/World Bank
//! IT.NET.BNDW and IT.NET.BNDW.PC) and measured last-mile performance
//! aggregates (`MLAB_NDT`/`OOKLA_OPEN`, only >=100-sample rows). Sections are
//! never mixed, summed or gap-filled.
//!
//! Every section joins `source_catalog` with `enabled AND license_status =
//! 'approved'` for both parents and relations; disabled/pending/rejected rows
//! are hidden and section availability flags flip false. No raw payloads,
//! IP addresses, UUIDs, tile geometry or contact data are selected.

use std::collections::HashMap;

use chrono::Utc;
use sqlx::PgPool;

use super::network::list_sources;
use super::network_curation::{resolved_target_sql, visible_clause};
use super::query_error;
use crate::error::ApiError;
use crate::models::{
    CountryBandwidthPoint, DeclaredIxpCapacity, DeclaredIxpCapacityRow, MeasuredPerformanceSample,
    NetworkBandwidthAnalyticsResponse, NetworkBandwidthSourceStats, NetworkSource,
};

/// Canonical order for `by_source` and `freshness` in this endpoint.
const BANDWIDTH_SOURCES: [&str; 5] = [
    "PEERINGDB",
    "WORLD_BANK_BANDWIDTH",
    "ITU_DATAHUB_BANDWIDTH",
    "MLAB_NDT",
    "OOKLA_OPEN",
];

const AVAILABILITY_SQL: &str = r#"
    SELECT
        (
            ($1::text IS NULL OR $1::text = 'PEERINGDB')
            AND EXISTS (
                SELECT 1 FROM source_catalog
                WHERE key = 'PEERINGDB'
                  AND enabled AND license_status = 'approved'
                  AND (
                      NOT consent_required
                      OR (
                          consent_reference IS NOT NULL
                          AND btrim(consent_reference) <> ''
                          AND consent_date IS NOT NULL
                      )
                  )
            )
        ) AS declared_ixp_available,
        (
            (
                $1::text IS NULL
                AND EXISTS (
                    SELECT 1 FROM source_catalog
                    WHERE key IN ('WORLD_BANK_BANDWIDTH', 'ITU_DATAHUB_BANDWIDTH')
                      AND enabled AND license_status = 'approved'
                      AND (
                          NOT consent_required
                          OR (
                              consent_reference IS NOT NULL
                              AND btrim(consent_reference) <> ''
                              AND consent_date IS NOT NULL
                          )
                      )
                )
            )
            OR (
                $1::text IN ('WORLD_BANK_BANDWIDTH', 'ITU_DATAHUB_BANDWIDTH')
                AND EXISTS (
                    SELECT 1 FROM source_catalog
                    WHERE key = $1::text
                      AND enabled AND license_status = 'approved'
                      AND (
                          NOT consent_required
                          OR (
                              consent_reference IS NOT NULL
                              AND btrim(consent_reference) <> ''
                              AND consent_date IS NOT NULL
                          )
                      )
                )
            )
        ) AS country_bandwidth_available,
        (
            CASE
                WHEN $1::text IS NULL THEN EXISTS (
                    SELECT 1 FROM source_catalog
                    WHERE key IN ('MLAB_NDT', 'OOKLA_OPEN')
                      AND enabled AND license_status = 'approved'
                      AND (
                          NOT consent_required
                          OR (
                              consent_reference IS NOT NULL
                              AND btrim(consent_reference) <> ''
                              AND consent_date IS NOT NULL
                          )
                      )
                )
                WHEN $1::text IN ('MLAB_NDT', 'OOKLA_OPEN') THEN EXISTS (
                    SELECT 1 FROM source_catalog
                    WHERE key = $1::text
                      AND enabled AND license_status = 'approved'
                      AND (
                          NOT consent_required
                          OR (
                              consent_reference IS NOT NULL
                              AND btrim(consent_reference) <> ''
                              AND consent_date IS NOT NULL
                          )
                      )
                )
                ELSE false
            END
        ) AS measured_available
"#;

/// Shared gated declared-capacity base for the totals and top-IXP queries.
/// Both only run when the declared section is available for an optional
/// `PEERINGDB`/unfiltered source, so no redundant source parameter is bound.
fn declared_from_sql(include_city: bool) -> String {
    let city_lateral = if include_city {
        format!(
            r#"
    LEFT JOIN LATERAL (
        SELECT c.name
        FROM network_cities c
        JOIN source_catalog csc ON csc.key = c.source_key
         AND csc.enabled AND csc.license_status = 'approved' AND (NOT csc.consent_required OR (csc.consent_reference IS NOT NULL AND btrim(csc.consent_reference) <> '' AND csc.consent_date IS NOT NULL))
        WHERE c.id = {city_resolved} AND c.active
          AND {city_visible}
        LIMIT 1
    ) c ON true"#,
            city_resolved = resolved_target_sql("CITY", "ix.city_id"),
            city_visible = visible_clause("CITY", "c.id"),
        )
    } else {
        String::new()
    };
    format!(
        r#"
    FROM network_ixp_members m
    JOIN source_catalog msc ON msc.key = m.source_key
     AND msc.enabled AND msc.license_status = 'approved' AND (NOT msc.consent_required OR (msc.consent_reference IS NOT NULL AND btrim(msc.consent_reference) <> '' AND msc.consent_date IS NOT NULL))
    JOIN network_ixps ix ON ix.id = {member_ixp_resolved} AND ix.active
    JOIN source_catalog isc ON isc.key = ix.source_key
     AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
    {city_lateral}
    WHERE m.active
      AND {ixp_visible}
      AND m.source_key = 'PEERINGDB'
      AND ix.source_key = 'PEERINGDB'
      AND ($1::text IS NULL OR ix.country_code::text = $1)"#,
        city_lateral = city_lateral,
        ixp_visible = visible_clause("IXP", "ix.id"),
        member_ixp_resolved = resolved_target_sql("IXP", "m.ixp_id"),
    )
}

fn declared_totals_sql() -> String {
    format!(
        r#"
    SELECT
        COALESCE(SUM(m.declared_speed_mbps), 0)::bigint AS total_declared_speed_mbps,
        COALESCE(SUM(m.operational_speed_mbps), 0)::bigint AS total_operational_speed_mbps,
        COALESCE(SUM(m.port_count), 0)::bigint AS total_declared_port_count,
        COALESCE(SUM(m.operational_port_count), 0)::bigint AS total_operational_port_count,
        COUNT(DISTINCT ix.id)::bigint AS ixp_count
    {from}"#,
        from = declared_from_sql(false),
    )
}

fn declared_top_ixps_sql() -> String {
    format!(
        r#"
    SELECT ix.id AS ixp_id, ix.name,
           COALESCE(c.name, CASE WHEN ix.city_id IS NULL THEN ix.city_name ELSE NULL END) AS city_name,
           ix.country_code::text AS country_code,
           SUM(m.declared_speed_mbps)::bigint AS declared_speed_mbps,
           SUM(m.operational_speed_mbps)::bigint AS operational_speed_mbps,
           SUM(m.port_count)::bigint AS declared_port_count,
           SUM(m.operational_port_count)::bigint AS operational_port_count,
           ix.source_key
    {from}
    GROUP BY ix.id, ix.name, ix.city_id, ix.city_name, ix.country_code, ix.source_key, c.name
    ORDER BY declared_speed_mbps DESC, ixp_id ASC
    LIMIT 20"#,
        from = declared_from_sql(true),
    )
}

const COUNTRY_BANDWIDTH_SQL: &str = r#"
    WITH filtered AS (
        SELECT cb.country_code::text AS country_code, cb.year, cb.indicator,
               cb.value::float8 AS value, cb.unit, cb.source_key
        FROM network_country_bandwidth cb
        JOIN source_catalog sc ON sc.key = cb.source_key
         AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
        WHERE cb.active
          AND cb.source_key IN ('WORLD_BANK_BANDWIDTH', 'ITU_DATAHUB_BANDWIDTH')
          AND ($1::text IS NULL OR cb.country_code::text = $1)
          AND ($2::smallint IS NULL OR cb.year = $2::smallint)
          AND ($3::text IS NULL OR $3::text = cb.source_key)
    ),
    ranked AS (
        SELECT f.*,
               CASE WHEN $2::smallint IS NULL THEN
                   row_number() OVER (
                       PARTITION BY f.country_code, f.indicator
                       ORDER BY f.year DESC,
                                CASE f.source_key
                                    WHEN 'ITU_DATAHUB_BANDWIDTH' THEN 0
                                    ELSE 1
                                END,
                                f.source_key
                   )
               ELSE 1 END AS row_rank
        FROM filtered f
    )
    SELECT r.country_code, gc.name_pl AS country_name_pl, r.year,
           r.indicator, r.value, r.unit, r.source_key
    FROM ranked r
    JOIN geo_countries gc ON gc.code::text = r.country_code
    WHERE r.row_rank = 1
    ORDER BY r.country_code ASC, r.indicator ASC
    LIMIT 100
"#;

fn measured_sql() -> String {
    format!(
        r#"
    SELECT p.source_key, p.country_code::text AS country_code,
           c.id AS city_id,
           CASE WHEN p.city_id IS NULL THEN p.city_name ELSE c.name END AS city_name,
           op.id AS operator_id,
           CASE WHEN p.operator_id IS NULL THEN p.operator_name ELSE op.name END AS operator_name,
           p.network_kind, p.period_start, p.period_end, p.sample_count,
           p.median_download_mbps::float8 AS median_download_mbps,
           p.median_upload_mbps::float8 AS median_upload_mbps,
           p.median_latency_ms::float8 AS median_latency_ms
    FROM network_performance_samples p
    JOIN source_catalog sc ON sc.key = p.source_key
     AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
    LEFT JOIN LATERAL (
        SELECT c.id, c.name
        FROM network_cities c
        JOIN source_catalog csc ON csc.key = c.source_key
         AND csc.enabled AND csc.license_status = 'approved' AND (NOT csc.consent_required OR (csc.consent_reference IS NOT NULL AND btrim(csc.consent_reference) <> '' AND csc.consent_date IS NOT NULL))
        WHERE c.id = {city_resolved} AND c.active
          AND {city_visible}
        LIMIT 1
    ) c ON true
    LEFT JOIN LATERAL (
        SELECT op.id, op.name
        FROM network_operators op
        JOIN source_catalog osc ON osc.key = op.source_key
         AND osc.enabled AND osc.license_status = 'approved' AND (NOT osc.consent_required OR (osc.consent_reference IS NOT NULL AND btrim(osc.consent_reference) <> '' AND osc.consent_date IS NOT NULL))
        WHERE op.id = {operator_resolved} AND op.active
          AND {operator_visible}
        LIMIT 1
    ) op ON true
    WHERE p.active
      AND p.sample_count >= 100
      AND p.source_key IN ('MLAB_NDT', 'OOKLA_OPEN')
      AND ($1::text IS NULL OR p.country_code::text = $1)
      AND ($2::bigint IS NULL OR c.id = $2)
      AND ($3::text IS NULL OR p.source_key = $3)
      AND ($4::text IS NULL OR p.network_kind = $4)
    ORDER BY p.period_end DESC, p.source_key ASC, p.country_code ASC,
             p.city_id ASC NULLS LAST, p.operator_key ASC, p.id ASC
    LIMIT $5
"#,
        city_resolved = resolved_target_sql("CITY", "p.city_id"),
        city_visible = visible_clause("CITY", "c.id"),
        operator_resolved = resolved_target_sql("OPERATOR", "p.operator_id"),
        operator_visible = visible_clause("OPERATOR", "op.id")
    )
}

fn source_record_counts_sql() -> String {
    format!(
        r#"
    SELECT
        (
            SELECT count(*)::bigint
            FROM network_ixp_members m
            JOIN source_catalog msc ON msc.key = m.source_key
             AND msc.enabled AND msc.license_status = 'approved' AND (NOT msc.consent_required OR (msc.consent_reference IS NOT NULL AND btrim(msc.consent_reference) <> '' AND msc.consent_date IS NOT NULL))
            JOIN network_ixps ix ON ix.id = {member_ixp_resolved} AND ix.active
            JOIN source_catalog isc ON isc.key = ix.source_key
             AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
            WHERE m.active
              AND {ixp_visible}
              AND m.source_key = 'PEERINGDB'
              AND ix.source_key = 'PEERINGDB'
        ) AS peeringdb_records,
        (
            SELECT count(*)::bigint
            FROM network_country_bandwidth cb
            JOIN source_catalog sc ON sc.key = cb.source_key
             AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
            WHERE cb.active AND cb.source_key = 'WORLD_BANK_BANDWIDTH'
        ) AS world_bank_records,
        (
            SELECT count(*)::bigint
            FROM network_country_bandwidth cb
            JOIN source_catalog sc ON sc.key = cb.source_key
             AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
            WHERE cb.active AND cb.source_key = 'ITU_DATAHUB_BANDWIDTH'
        ) AS itu_datahub_records,
        (
            SELECT count(*)::bigint
            FROM network_performance_samples p
            JOIN source_catalog sc ON sc.key = p.source_key
             AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
            WHERE p.active AND p.source_key = 'MLAB_NDT'
        ) AS mlab_records,
        (
            SELECT count(*)::bigint
            FROM network_performance_samples p
            JOIN source_catalog sc ON sc.key = p.source_key
             AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
            WHERE p.active AND p.source_key = 'OOKLA_OPEN'
        ) AS ookla_records
"#,
        ixp_visible = visible_clause("IXP", "ix.id"),
        member_ixp_resolved = resolved_target_sql("IXP", "m.ixp_id"),
    )
}

#[derive(Debug, sqlx::FromRow)]
struct AvailabilityRow {
    declared_ixp_available: bool,
    country_bandwidth_available: bool,
    measured_available: bool,
}

#[derive(Debug, Default, sqlx::FromRow)]
struct DeclaredTotalsRow {
    total_declared_speed_mbps: i64,
    total_operational_speed_mbps: i64,
    total_declared_port_count: i64,
    total_operational_port_count: i64,
    ixp_count: i64,
}

#[derive(Debug, sqlx::FromRow)]
struct SourceRecordCountsRow {
    peeringdb_records: i64,
    world_bank_records: i64,
    itu_datahub_records: i64,
    mlab_records: i64,
    ookla_records: i64,
}

fn bandwidth_error(context: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        "network bandwidth analytics query failed",
        "network bandwidth analytics unavailable",
        error,
    )
}

/// Loads the three separately gated bandwidth sections. All filter values are
/// validated by the route layer and only bound as SQL parameters.
pub async fn load_bandwidth_analytics(
    pool: &PgPool,
    country: Option<&str>,
    city_id: Option<i64>,
    source: Option<&str>,
    network_kind: Option<&str>,
    year: Option<i16>,
    limit: i64,
) -> Result<NetworkBandwidthAnalyticsResponse, ApiError> {
    let generated_at = Utc::now();

    let availability = sqlx::query_as::<_, AvailabilityRow>(AVAILABILITY_SQL)
        .bind(source)
        .fetch_one(pool)
        .await
        .map_err(|error| bandwidth_error("network bandwidth availability", error))?;
    let gated = !availability.declared_ixp_available
        && !availability.country_bandwidth_available
        && !availability.measured_available;

    let totals = if availability.declared_ixp_available {
        sqlx::query_as::<_, DeclaredTotalsRow>(sqlx::AssertSqlSafe(declared_totals_sql()))
            .bind(country)
            .fetch_one(pool)
            .await
            .map_err(|error| bandwidth_error("network bandwidth declared totals", error))?
    } else {
        DeclaredTotalsRow::default()
    };
    let top_ixps = if availability.declared_ixp_available {
        sqlx::query_as::<_, DeclaredIxpCapacityRow>(sqlx::AssertSqlSafe(declared_top_ixps_sql()))
            .bind(country)
            .fetch_all(pool)
            .await
            .map_err(|error| bandwidth_error("network bandwidth top ixps", error))?
    } else {
        Vec::new()
    };

    let country_bandwidth = if availability.country_bandwidth_available {
        sqlx::query_as::<_, CountryBandwidthPoint>(COUNTRY_BANDWIDTH_SQL)
            .bind(country)
            .bind(year)
            .bind(source)
            .fetch_all(pool)
            .await
            .map_err(|error| bandwidth_error("network bandwidth country data", error))?
    } else {
        Vec::new()
    };

    let measured_limit = limit;
    let measured = if availability.measured_available {
        sqlx::query_as::<_, MeasuredPerformanceSample>(sqlx::AssertSqlSafe(measured_sql()))
            .bind(country)
            .bind(city_id)
            .bind(source)
            .bind(network_kind)
            .bind(measured_limit)
            .fetch_all(pool)
            .await
            .map_err(|error| bandwidth_error("network bandwidth measured", error))?
    } else {
        Vec::new()
    };

    let record_counts =
        sqlx::query_as::<_, SourceRecordCountsRow>(sqlx::AssertSqlSafe(source_record_counts_sql()))
            .fetch_one(pool)
            .await
            .map_err(|error| bandwidth_error("network bandwidth source counts", error))?;
    let records: HashMap<&'static str, i64> = HashMap::from([
        ("PEERINGDB", record_counts.peeringdb_records),
        ("WORLD_BANK_BANDWIDTH", record_counts.world_bank_records),
        ("ITU_DATAHUB_BANDWIDTH", record_counts.itu_datahub_records),
        ("MLAB_NDT", record_counts.mlab_records),
        ("OOKLA_OPEN", record_counts.ookla_records),
    ]);

    let freshness_response = list_sources(pool).await?;
    let freshness_by_key: HashMap<String, NetworkSource> = freshness_response
        .sources
        .into_iter()
        .map(|source| (source.key.clone(), source))
        .collect();

    let selected_sources: Vec<&'static str> = BANDWIDTH_SOURCES
        .into_iter()
        .filter(|key| source.is_none_or(|selected| selected == *key))
        .collect();

    let mut freshness = Vec::with_capacity(selected_sources.len());
    let mut by_source = Vec::with_capacity(selected_sources.len());
    for key in &selected_sources {
        let Some(source_row) = freshness_by_key.get(*key).cloned() else {
            continue;
        };
        // `selected_sources` already contains only keys matching the optional
        // source filter, so every emitted source reports its own record count.
        let count = records.get(key).copied().unwrap_or(0);
        by_source.push(NetworkBandwidthSourceStats {
            source_key: (*key).to_string(),
            records: count,
            data_available: source_row.data_available,
        });
        freshness.push(source_row);
    }

    Ok(NetworkBandwidthAnalyticsResponse {
        generated_at,
        gated,
        declared_ixp_available: availability.declared_ixp_available,
        country_bandwidth_available: availability.country_bandwidth_available,
        measured_available: availability.measured_available,
        declared_ixp: DeclaredIxpCapacity {
            total_declared_speed_mbps: totals.total_declared_speed_mbps,
            total_operational_speed_mbps: totals.total_operational_speed_mbps,
            total_declared_port_count: totals.total_declared_port_count,
            total_operational_port_count: totals.total_operational_port_count,
            ixp_count: totals.ixp_count,
            top_ixps,
        },
        country_bandwidth,
        measured,
        by_source,
        freshness,
    })
}
