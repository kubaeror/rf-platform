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
    )
"#;

const TOTALS_SQL: &str = r#"
    SELECT
        (SELECT count(*)
         FROM network_cities c
         JOIN source_catalog sc ON sc.key = c.source_key
          AND sc.enabled AND sc.license_status = 'approved'
         WHERE c.active
           AND ($1::text IS NULL OR c.country_code::text = $1)) AS cities,
        (SELECT count(*)
         FROM network_city_boundaries b
         JOIN source_catalog sc ON sc.key = b.source_key
          AND sc.enabled AND sc.license_status = 'approved'
         WHERE b.active
           AND ($1::text IS NULL OR b.country_code::text = $1)) AS boundaries,
        (SELECT count(*)
         FROM network_facilities f
         JOIN source_catalog sc ON sc.key = f.source_key
          AND sc.enabled AND sc.license_status = 'approved'
         WHERE f.active
           AND ($1::text IS NULL OR f.country_code::text = $1)) AS facilities,
        (SELECT count(*)
         FROM network_ixps ix
         JOIN source_catalog sc ON sc.key = ix.source_key
          AND sc.enabled AND sc.license_status = 'approved'
         WHERE ix.active
           AND ($1::text IS NULL OR ix.country_code::text = $1)) AS ixps,
        (SELECT count(*)
         FROM network_operators op
         JOIN source_catalog sc ON sc.key = op.source_key
          AND sc.enabled AND sc.license_status = 'approved'
         WHERE op.active
           AND ($1::text IS NULL OR op.country_code::text = $1)) AS operators,
        (SELECT count(*)
         FROM network_facility_operators fo
         JOIN source_catalog sc ON sc.key = fo.source_key
          AND sc.enabled AND sc.license_status = 'approved'
         JOIN network_facilities f ON f.id = fo.facility_id AND f.active
         JOIN source_catalog fsc ON fsc.key = f.source_key
          AND fsc.enabled AND fsc.license_status = 'approved'
         WHERE fo.active
           AND ($1::text IS NULL OR f.country_code::text = $1)) AS facility_operators,
        (SELECT count(*)
         FROM network_ixp_members m
         JOIN source_catalog sc ON sc.key = m.source_key
          AND sc.enabled AND sc.license_status = 'approved'
         JOIN network_ixps ix ON ix.id = m.ixp_id AND ix.active
         JOIN source_catalog isc ON isc.key = ix.source_key
          AND isc.enabled AND isc.license_status = 'approved'
         WHERE m.active
           AND ($1::text IS NULL OR ix.country_code::text = $1)) AS ixp_members,
        (SELECT COALESCE(SUM(m.declared_speed_mbps), 0)::bigint
         FROM network_ixp_members m
         JOIN source_catalog sc ON sc.key = m.source_key
          AND sc.enabled AND sc.license_status = 'approved'
         JOIN network_ixps ix ON ix.id = m.ixp_id AND ix.active
         JOIN source_catalog isc ON isc.key = ix.source_key
          AND isc.enabled AND isc.license_status = 'approved'
         WHERE m.active
           AND ($1::text IS NULL OR ix.country_code::text = $1)) AS declared_ixp_speed_mbps,
        (SELECT COALESCE(SUM(m.operational_speed_mbps), 0)::bigint
         FROM network_ixp_members m
         JOIN source_catalog sc ON sc.key = m.source_key
          AND sc.enabled AND sc.license_status = 'approved'
         JOIN network_ixps ix ON ix.id = m.ixp_id AND ix.active
         JOIN source_catalog isc ON isc.key = ix.source_key
          AND isc.enabled AND isc.license_status = 'approved'
         WHERE m.active
           AND ($1::text IS NULL OR ix.country_code::text = $1)) AS operational_ixp_speed_mbps,
        (SELECT COALESCE(SUM(m.port_count), 0)::bigint
         FROM network_ixp_members m
         JOIN source_catalog sc ON sc.key = m.source_key
          AND sc.enabled AND sc.license_status = 'approved'
         JOIN network_ixps ix ON ix.id = m.ixp_id AND ix.active
         JOIN source_catalog isc ON isc.key = ix.source_key
          AND isc.enabled AND isc.license_status = 'approved'
         WHERE m.active
           AND ($1::text IS NULL OR ix.country_code::text = $1)) AS declared_ixp_port_count
"#;

const TRAFFIC_CLASSES_SQL: &str = r#"
    SELECT op.info_traffic, count(*)::bigint AS networks
    FROM network_operators op
    JOIN source_catalog sc ON sc.key = op.source_key
     AND sc.enabled AND sc.license_status = 'approved'
    WHERE op.active
      AND ($1::text IS NULL OR op.country_code::text = $1)
      AND op.operator_type = 'NETWORK'
      AND op.info_traffic IS NOT NULL
      AND btrim(op.info_traffic) <> ''
      AND ($2::text IS NULL OR op.info_traffic = $2)
    GROUP BY op.info_traffic
    ORDER BY networks DESC, op.info_traffic ASC
    LIMIT 20
"#;

const BY_COUNTRY_SQL: &str = r#"
    WITH country_codes AS (
        SELECT c.country_code::text AS country_code
        FROM network_cities c
        JOIN source_catalog sc ON sc.key = c.source_key
         AND sc.enabled AND sc.license_status = 'approved'
        WHERE c.active
          AND ($1::text IS NULL OR c.country_code::text = $1)
        UNION
        SELECT b.country_code::text
        FROM network_city_boundaries b
        JOIN source_catalog sc ON sc.key = b.source_key
         AND sc.enabled AND sc.license_status = 'approved'
        WHERE b.active
          AND ($1::text IS NULL OR b.country_code::text = $1)
        UNION
        SELECT f.country_code::text
        FROM network_facilities f
        JOIN source_catalog sc ON sc.key = f.source_key
         AND sc.enabled AND sc.license_status = 'approved'
        WHERE f.active AND f.country_code IS NOT NULL
          AND ($1::text IS NULL OR f.country_code::text = $1)
        UNION
        SELECT ix.country_code::text
        FROM network_ixps ix
        JOIN source_catalog sc ON sc.key = ix.source_key
         AND sc.enabled AND sc.license_status = 'approved'
        WHERE ix.active AND ix.country_code IS NOT NULL
          AND ($1::text IS NULL OR ix.country_code::text = $1)
        UNION
        SELECT op.country_code::text
        FROM network_operators op
        JOIN source_catalog sc ON sc.key = op.source_key
         AND sc.enabled AND sc.license_status = 'approved'
        WHERE op.active AND op.country_code IS NOT NULL
          AND ($1::text IS NULL OR op.country_code::text = $1)
    )
    SELECT cc.country_code,
           gc.name_pl AS country_name_pl,
           (SELECT count(*)
            FROM network_cities c
            JOIN source_catalog sc ON sc.key = c.source_key
             AND sc.enabled AND sc.license_status = 'approved'
            WHERE c.active AND c.country_code::text = cc.country_code) AS cities,
           (SELECT count(*)
            FROM network_city_boundaries b
            JOIN source_catalog sc ON sc.key = b.source_key
             AND sc.enabled AND sc.license_status = 'approved'
            WHERE b.active AND b.country_code::text = cc.country_code) AS boundaries,
           (SELECT count(*)
            FROM network_facilities f
            JOIN source_catalog sc ON sc.key = f.source_key
             AND sc.enabled AND sc.license_status = 'approved'
            WHERE f.active AND f.country_code::text = cc.country_code) AS facilities,
           (SELECT count(*)
            FROM network_ixps ix
            JOIN source_catalog sc ON sc.key = ix.source_key
             AND sc.enabled AND sc.license_status = 'approved'
            WHERE ix.active AND ix.country_code::text = cc.country_code) AS ixps,
           (SELECT count(*)
            FROM network_operators op
            JOIN source_catalog sc ON sc.key = op.source_key
             AND sc.enabled AND sc.license_status = 'approved'
            WHERE op.active AND op.country_code::text = cc.country_code) AS operators,
           (SELECT COALESCE(SUM(m.declared_speed_mbps), 0)::bigint
            FROM network_ixp_members m
            JOIN source_catalog sc ON sc.key = m.source_key
             AND sc.enabled AND sc.license_status = 'approved'
            JOIN network_ixps ix ON ix.id = m.ixp_id AND ix.active
            JOIN source_catalog isc ON isc.key = ix.source_key
             AND isc.enabled AND isc.license_status = 'approved'
            WHERE m.active
              AND ix.country_code::text = cc.country_code) AS declared_ixp_speed_mbps
    FROM country_codes cc
    JOIN geo_countries gc ON gc.code::text = cc.country_code
    ORDER BY facilities DESC, ixps DESC, cities DESC, cc.country_code ASC
    LIMIT 30
"#;

const TOP_CITY_IDS_SQL: &str = r#"
    SELECT c.id
    FROM network_cities c
    JOIN source_catalog sc ON sc.key = c.source_key
     AND sc.enabled AND sc.license_status = 'approved'
    WHERE c.active
      AND ($1::text IS NULL OR c.country_code::text = $1)
    ORDER BY (
        (SELECT count(*)
         FROM network_facilities f
         JOIN source_catalog fsc ON fsc.key = f.source_key
          AND fsc.enabled AND fsc.license_status = 'approved'
         WHERE f.city_id = c.id AND f.active)
        + (SELECT count(*)
           FROM network_ixps ix
           JOIN source_catalog isc ON isc.key = ix.source_key
            AND isc.enabled AND isc.license_status = 'approved'
           WHERE ix.city_id = c.id AND ix.active)
    ) DESC,
    (SELECT count(*)
     FROM network_facilities f
     JOIN source_catalog fsc ON fsc.key = f.source_key
      AND fsc.enabled AND fsc.license_status = 'approved'
     WHERE f.city_id = c.id AND f.active) DESC,
    c.id ASC
    LIMIT 20
"#;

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

    let totals = sqlx::query_as::<_, TotalsRow>(TOTALS_SQL)
        .bind(country)
        .fetch_one(pool)
        .await
        .map_err(|error| analytics_error("network analytics totals", error))?;

    let traffic_classes = sqlx::query_as::<_, NetworkTrafficClassStats>(TRAFFIC_CLASSES_SQL)
        .bind(country)
        .bind(traffic_class)
        .fetch_all(pool)
        .await
        .map_err(|error| analytics_error("network analytics traffic classes", error))?;

    let by_country = sqlx::query_as::<_, NetworkCountryStats>(BY_COUNTRY_SQL)
        .bind(country)
        .fetch_all(pool)
        .await
        .map_err(|error| analytics_error("network analytics countries", error))?;

    let top_city_ids = sqlx::query_scalar::<_, i64>(TOP_CITY_IDS_SQL)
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
