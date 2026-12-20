//! Wave 6 network analytics query layer.
//!
//! Every data aggregate joins `source_catalog sc ON sc.key = t.source_key AND
//! sc.enabled AND sc.license_status = 'approved'`, including every child table
//! and relation table. A disabled, pending, or rejected source therefore
//! contributes zero rows and zero aggregates. No raw payloads, contacts,
//! e-mail addresses, phone numbers, notes, IP addresses, or consent
//! references are ever selected; source metadata and freshness are reused
//! from the Task 8 network helper.

use chrono::Utc;
use sqlx::PgPool;

use super::network::{get_city, list_sources};
use super::network_curation::{resolved_target_sql, visible_clause};
use super::query_error;
use crate::error::ApiError;
use crate::models::{
    NetworkAnalyticsResponse, NetworkCountryStats, NetworkSourceStats, NetworkTotals,
    NetworkTrafficClassStats,
};

/// `true` iff every listed network data source is disabled or not approved.
/// Any approved+enabled source (even with empty data) makes the response
/// ungated.
const GATED_SQL: &str = r#"
    SELECT NOT EXISTS (
        SELECT 1
        FROM source_catalog
        WHERE key IN ('GEONAMES', 'GHSL_UCDB', 'OSM', 'PEERINGDB', 'EUROSTAT_GISCO', 'WIKIDATA')
          AND enabled
          AND license_status = 'approved'
          AND (
              NOT consent_required
              OR (
                  consent_reference IS NOT NULL
                  AND btrim(consent_reference) <> ''
                  AND consent_date IS NOT NULL
              )
          )
    )
"#;

fn totals_sql() -> String {
    let city = visible_clause("CITY", "c.id");
    let facility = visible_clause("FACILITY", "f.id");
    let ixp = visible_clause("IXP", "ix.id");
    let operator = visible_clause("OPERATOR", "op.id");
    let member_ixp = resolved_target_sql("IXP", "m.ixp_id");
    format!(
        r#"
    SELECT
        (SELECT count(*)
         FROM network_cities c
         JOIN source_catalog sc ON sc.key = c.source_key
          AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
         WHERE c.active AND {city}
           AND ($1::text IS NULL OR c.country_code::text = $1)) AS cities,
        (SELECT count(*)
         FROM network_city_boundaries b
         JOIN source_catalog sc ON sc.key = b.source_key
          AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
         WHERE b.active
           AND ($1::text IS NULL OR b.country_code::text = $1)) AS boundaries,
        (SELECT count(*)
         FROM network_facilities f
         JOIN source_catalog sc ON sc.key = f.source_key
          AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
         WHERE f.active AND {facility}
           AND ($1::text IS NULL OR f.country_code::text = $1)) AS facilities,
        (SELECT count(*)
         FROM network_ixps ix
         JOIN source_catalog sc ON sc.key = ix.source_key
          AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
         WHERE ix.active AND {ixp}
           AND ($1::text IS NULL OR ix.country_code::text = $1)) AS ixps,
        (SELECT count(*)
         FROM network_operators op
         JOIN source_catalog sc ON sc.key = op.source_key
          AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
         WHERE op.active AND {operator}
           AND ($1::text IS NULL OR op.country_code::text = $1)) AS operators,
        (SELECT count(*)
         FROM network_facility_operators fo
         JOIN source_catalog sc ON sc.key = fo.source_key
          AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
         JOIN network_facilities f ON f.id = fo.facility_id AND f.active
         JOIN source_catalog fsc ON fsc.key = f.source_key
          AND fsc.enabled AND fsc.license_status = 'approved' AND (NOT fsc.consent_required OR (fsc.consent_reference IS NOT NULL AND btrim(fsc.consent_reference) <> '' AND fsc.consent_date IS NOT NULL))
         WHERE fo.active AND {facility}
           AND ($1::text IS NULL OR f.country_code::text = $1)) AS facility_operators,
        (SELECT count(*)
         FROM network_ixp_members m
         JOIN source_catalog sc ON sc.key = m.source_key
          AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
         JOIN network_ixps ix ON ix.id = {member_ixp} AND ix.active
         JOIN source_catalog isc ON isc.key = ix.source_key
          AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
         WHERE m.active AND {ixp}
           AND ($1::text IS NULL OR ix.country_code::text = $1)) AS ixp_members,
        (SELECT COALESCE(SUM(m.declared_speed_mbps), 0)::bigint
         FROM network_ixp_members m
         JOIN source_catalog sc ON sc.key = m.source_key
          AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
         JOIN network_ixps ix ON ix.id = {member_ixp} AND ix.active
         JOIN source_catalog isc ON isc.key = ix.source_key
          AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
         WHERE m.active AND {ixp}
           AND ($1::text IS NULL OR ix.country_code::text = $1)) AS declared_ixp_speed_mbps,
        (SELECT COALESCE(SUM(m.operational_speed_mbps), 0)::bigint
         FROM network_ixp_members m
         JOIN source_catalog sc ON sc.key = m.source_key
          AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
         JOIN network_ixps ix ON ix.id = {member_ixp} AND ix.active
         JOIN source_catalog isc ON isc.key = ix.source_key
          AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
         WHERE m.active AND {ixp}
           AND ($1::text IS NULL OR ix.country_code::text = $1)) AS operational_ixp_speed_mbps,
        (SELECT COALESCE(SUM(m.port_count), 0)::bigint
         FROM network_ixp_members m
         JOIN source_catalog sc ON sc.key = m.source_key
          AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
         JOIN network_ixps ix ON ix.id = {member_ixp} AND ix.active
         JOIN source_catalog isc ON isc.key = ix.source_key
          AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
         WHERE m.active AND {ixp}
           AND ($1::text IS NULL OR ix.country_code::text = $1)) AS declared_ixp_port_count
"#,
        city = city,
        facility = facility,
        ixp = ixp,
        operator = operator,
        member_ixp = member_ixp,
    )
}

fn traffic_classes_sql() -> String {
    format!(
        r#"
    SELECT op.info_traffic, count(*)::bigint AS networks
    FROM network_operators op
    JOIN source_catalog sc ON sc.key = op.source_key
     AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
    WHERE op.active
      AND {operator}
      AND ($1::text IS NULL OR op.country_code::text = $1)
      AND op.operator_type = 'NETWORK'
      AND op.info_traffic IS NOT NULL
      AND btrim(op.info_traffic) <> ''
      AND ($2::text IS NULL OR op.info_traffic = $2)
    GROUP BY op.info_traffic
    ORDER BY networks DESC, op.info_traffic ASC
    LIMIT 20
"#,
        operator = visible_clause("OPERATOR", "op.id")
    )
}

fn by_country_sql() -> String {
    let city = visible_clause("CITY", "c.id");
    let facility = visible_clause("FACILITY", "f.id");
    let ixp = visible_clause("IXP", "ix.id");
    let operator = visible_clause("OPERATOR", "op.id");
    let member_ixp = resolved_target_sql("IXP", "m.ixp_id");
    format!(
        r#"
    WITH country_codes AS (
        SELECT c.country_code::text AS country_code
        FROM network_cities c
        JOIN source_catalog sc ON sc.key = c.source_key
         AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
        WHERE c.active AND {city}
          AND ($1::text IS NULL OR c.country_code::text = $1)
        UNION
        SELECT b.country_code::text
        FROM network_city_boundaries b
        JOIN source_catalog sc ON sc.key = b.source_key
         AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
        WHERE b.active
          AND ($1::text IS NULL OR b.country_code::text = $1)
        UNION
        SELECT f.country_code::text
        FROM network_facilities f
        JOIN source_catalog sc ON sc.key = f.source_key
         AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
        WHERE f.active AND f.country_code IS NOT NULL AND {facility}
          AND ($1::text IS NULL OR f.country_code::text = $1)
        UNION
        SELECT ix.country_code::text
        FROM network_ixps ix
        JOIN source_catalog sc ON sc.key = ix.source_key
         AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
        WHERE ix.active AND ix.country_code IS NOT NULL AND {ixp}
          AND ($1::text IS NULL OR ix.country_code::text = $1)
        UNION
        SELECT op.country_code::text
        FROM network_operators op
        JOIN source_catalog sc ON sc.key = op.source_key
         AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
        WHERE op.active AND op.country_code IS NOT NULL AND {operator}
          AND ($1::text IS NULL OR op.country_code::text = $1)
    )
    SELECT cc.country_code,
           COALESCE(gc.name_pl, cc.country_code) AS country_name_pl,
           (SELECT count(*)
            FROM network_cities c
            JOIN source_catalog sc ON sc.key = c.source_key
             AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
            WHERE c.active AND c.country_code::text = cc.country_code AND {city}) AS cities,
           (SELECT count(*)
            FROM network_city_boundaries b
            JOIN source_catalog sc ON sc.key = b.source_key
             AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
            WHERE b.active AND b.country_code::text = cc.country_code) AS boundaries,
           (SELECT count(*)
            FROM network_facilities f
            JOIN source_catalog sc ON sc.key = f.source_key
             AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
            WHERE f.active AND f.country_code::text = cc.country_code AND {facility}) AS facilities,
           (SELECT count(*)
            FROM network_ixps ix
            JOIN source_catalog sc ON sc.key = ix.source_key
             AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
            WHERE ix.active AND ix.country_code::text = cc.country_code AND {ixp}) AS ixps,
           (SELECT count(*)
            FROM network_operators op
            JOIN source_catalog sc ON sc.key = op.source_key
             AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
            WHERE op.active AND op.country_code::text = cc.country_code AND {operator}) AS operators,
           (SELECT COALESCE(SUM(m.declared_speed_mbps), 0)::bigint
            FROM network_ixp_members m
            JOIN source_catalog sc ON sc.key = m.source_key
             AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
            JOIN network_ixps ix ON ix.id = {member_ixp} AND ix.active
            JOIN source_catalog isc ON isc.key = ix.source_key
             AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
            WHERE m.active AND ix.country_code::text = cc.country_code AND {ixp}) AS declared_ixp_speed_mbps
    FROM country_codes cc
    LEFT JOIN geo_countries gc ON gc.code::text = cc.country_code
    ORDER BY facilities DESC, ixps DESC, cities DESC, cc.country_code ASC
    LIMIT 30
"#,
        city = city,
        facility = facility,
        ixp = ixp,
        operator = operator,
        member_ixp = member_ixp,
    )
}

fn top_city_ids_sql() -> String {
    let city = visible_clause("CITY", "c.id");
    let facility = visible_clause("FACILITY", "f.id");
    let ixp = visible_clause("IXP", "ix.id");
    format!(
        r#"
    SELECT c.id
    FROM network_cities c
    JOIN source_catalog sc ON sc.key = c.source_key
     AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
    WHERE c.active AND {city}
      AND ($1::text IS NULL OR c.country_code::text = $1)
    ORDER BY (
        (SELECT count(*)
         FROM network_facilities f
         JOIN source_catalog fsc ON fsc.key = f.source_key
          AND fsc.enabled AND fsc.license_status = 'approved' AND (NOT fsc.consent_required OR (fsc.consent_reference IS NOT NULL AND btrim(fsc.consent_reference) <> '' AND fsc.consent_date IS NOT NULL))
         WHERE f.city_id = c.id AND f.active AND {facility})
        + (SELECT count(*)
           FROM network_ixps ix
           JOIN source_catalog isc ON isc.key = ix.source_key
            AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
           WHERE ix.city_id = c.id AND ix.active AND {ixp})
    ) DESC,
    (SELECT count(*)
     FROM network_facilities f
     JOIN source_catalog fsc ON fsc.key = f.source_key
      AND fsc.enabled AND fsc.license_status = 'approved' AND (NOT fsc.consent_required OR (fsc.consent_reference IS NOT NULL AND btrim(fsc.consent_reference) <> '' AND fsc.consent_date IS NOT NULL))
     WHERE f.city_id = c.id AND f.active AND {facility}) DESC,
    c.id ASC
    LIMIT 20
"#,
        city = city,
        facility = facility,
        ixp = ixp,
    )
}

#[derive(Debug, sqlx::FromRow)]
struct TotalsRow {
    cities: i64,
    boundaries: i64,
    facilities: i64,
    ixps: i64,
    operators: i64,
    facility_operators: i64,
    ixp_members: i64,
    declared_ixp_speed_mbps: i64,
    operational_ixp_speed_mbps: i64,
    declared_ixp_port_count: i64,
}

impl From<TotalsRow> for NetworkTotals {
    fn from(row: TotalsRow) -> Self {
        Self {
            cities: row.cities,
            boundaries: row.boundaries,
            facilities: row.facilities,
            ixps: row.ixps,
            operators: row.operators,
            facility_operators: row.facility_operators,
            ixp_members: row.ixp_members,
            declared_ixp_speed_mbps: row.declared_ixp_speed_mbps,
            operational_ixp_speed_mbps: row.operational_ixp_speed_mbps,
            declared_ixp_port_count: row.declared_ixp_port_count,
        }
    }
}

fn analytics_error(context: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        "network analytics query failed",
        "network analytics unavailable",
        error,
    )
}

/// Loads the current gated network analytics aggregate, optionally narrowed to
/// one ISO2 country. A country/traffic filter is validated by the route before
/// reaching this function; user input is only ever passed as bind parameters.
pub async fn load_network_analytics(
    pool: &PgPool,
    country: Option<&str>,
    traffic_class: Option<&str>,
) -> Result<NetworkAnalyticsResponse, ApiError> {
    let generated_at = Utc::now();

    let gated = sqlx::query_scalar::<_, bool>(GATED_SQL)
        .fetch_one(pool)
        .await
        .map_err(|error| analytics_error("network analytics gate", error))?;

    let totals = sqlx::query_as::<_, TotalsRow>(sqlx::AssertSqlSafe(totals_sql()))
        .bind(country)
        .fetch_one(pool)
        .await
        .map_err(|error| analytics_error("network analytics totals", error))?;

    let traffic_classes =
        sqlx::query_as::<_, NetworkTrafficClassStats>(sqlx::AssertSqlSafe(traffic_classes_sql()))
            .bind(country)
            .bind(traffic_class)
            .fetch_all(pool)
            .await
            .map_err(|error| analytics_error("network analytics traffic classes", error))?;

    let by_country =
        sqlx::query_as::<_, NetworkCountryStats>(sqlx::AssertSqlSafe(by_country_sql()))
            .bind(country)
            .fetch_all(pool)
            .await
            .map_err(|error| analytics_error("network analytics countries", error))?;

    let top_city_ids = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(top_city_ids_sql()))
        .bind(country)
        .fetch_all(pool)
        .await
        .map_err(|error| analytics_error("network analytics top cities", error))?;
    let mut top_cities = Vec::with_capacity(top_city_ids.len());
    for id in top_city_ids {
        if let Some(city) = get_city(pool, id).await? {
            top_cities.push(city);
        }
    }

    let source_response = list_sources(pool).await?;
    let by_source = source_response
        .sources
        .iter()
        .map(|source| NetworkSourceStats {
            source_key: source.key.clone(),
            record_count: source.record_count,
            data_available: source.data_available,
            stale: source.stale,
        })
        .collect();

    Ok(NetworkAnalyticsResponse {
        generated_at,
        gated,
        totals: NetworkTotals::from(totals),
        traffic_classes,
        by_country,
        top_cities,
        by_source,
        freshness: source_response.sources,
    })
}
