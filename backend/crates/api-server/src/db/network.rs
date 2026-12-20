//! Wave 6 read queries for the gated Europe city and network infrastructure
//! surfaces.
//!
//! Every query joins `source_catalog sc ON sc.key = t.source_key AND
//! sc.enabled AND sc.license_status = 'approved'`, including every child table
//! and relation table used for counters, sources, and declared IXP capacity.
//! A disabled, pending, or rejected source therefore returns no rows and
//! contributes zero to every aggregate. City-derived IXP locations are only
//! available while the city row is active and its source passes the same gate.
//!
//! No raw payloads, contacts, e-mail addresses, phone numbers, notes, IP
//! addresses, or internal consent references are ever selected.

use chrono::{DateTime, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use super::network_curation::{
    approximate_clause, resolve_public_id, resolved_target_sql, visible_clause,
};
use super::{like_pattern, query_error};
use crate::db::stations::{Bbox, Pagination};
use crate::error::ApiError;
use crate::models::{
    NetworkCityBoundarySummary, NetworkCityDetail, NetworkCitySummary, NetworkFacilitySummary,
    NetworkIxpSummary, NetworkOperatorSummary, NetworkSource, NetworkSourcesResponse, Page,
};

macro_rules! join_display_values {
    ($first:literal $(, $rest:literal)*) => {
        concat!($first $(, ", ", $rest)*)
    };
}

/// Defines one canonical allowlist slice and its display string from a single
/// literal list so matcher, validation and error text cannot drift apart.
macro_rules! string_values {
    ($const_name:ident, $values_name:ident, $first:literal $(, $rest:literal)* $(,)?) => {
        pub const $values_name: &[&str] = &[$first $(, $rest)*];
        pub const $const_name: &str = join_display_values!($first $(, $rest)*);
    };
}

// Accepted PeeringDB `info_traffic` values (used by `traffic_class`).
string_values!(
    TRAFFIC_CLASS_VALUES,
    TRAFFIC_CLASSES,
    "0-20Mbps",
    "20-100Mbps",
    "100-1000Mbps",
    "1-5Gbps",
    "5-10Gbps",
    "10-20Gbps",
    "20-50Gbps",
    "50-100Gbps",
    "100-200Gbps",
    "200-300Gbps",
    "300-500Gbps",
    "500-1000Gbps",
    "1-5Tbps",
    "5-10Tbps",
    "10-20Tbps",
    "20-50Tbps",
    "50-100Tbps",
    "100+Tbps",
);
// Accepted PeeringDB `info_scope` values (used by `scope`).
string_values!(
    NETWORK_SCOPE_VALUES,
    NETWORK_SCOPES,
    "Global",
    "Regional",
    "Europe",
    "Africa",
    "Asia Pacific",
    "Australia",
    "Middle East",
    "North America",
    "South America",
    "Not Disclosed",
);

macro_rules! define_string_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $($variant:ident => $value:literal),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];
            pub const VALUES: &'static str = join_display_values!($($value),+);

            #[allow(clippy::should_implement_trait)]
            pub fn from_str(value: &str) -> Option<Self> {
                let trimmed = value.trim();
                Self::ALL
                    .iter()
                    .copied()
                    .find(|candidate| candidate.as_str().eq_ignore_ascii_case(trimmed))
            }

            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $value),+
                }
            }
        }
    };
}

define_string_enum! {
    pub enum FacilityType {
        Datacenter => "DATACENTER",
        Colocation => "COLOCATION",
        IxpFacility => "IXP_FACILITY",
        Other => "OTHER",
    }
}

define_string_enum! {
    pub enum NetworkStatus {
        Active => "ACTIVE",
        Planned => "PLANNED",
        Decommissioned => "DECOMMISSIONED",
        Unknown => "UNKNOWN",
    }
}

define_string_enum! {
    pub enum OperatorType {
        Network => "NETWORK",
        Isp => "ISP",
        Ixp => "IXP",
        FacilityOperator => "FACILITY_OPERATOR",
        Carrier => "CARRIER",
        Other => "OTHER",
    }
}

/// Returns the canonical PeeringDB value for a case-insensitive traffic class.
pub fn canonical_traffic_class(value: &str) -> Option<&'static str> {
    let trimmed = value.trim();
    TRAFFIC_CLASSES
        .iter()
        .find(|candidate| candidate.eq_ignore_ascii_case(trimmed))
        .copied()
}

/// Returns the canonical PeeringDB value for a case-insensitive scope.
pub fn canonical_network_scope(value: &str) -> Option<&'static str> {
    let trimmed = value.trim();
    NETWORK_SCOPES
        .iter()
        .find(|candidate| candidate.eq_ignore_ascii_case(trimmed))
        .copied()
}

#[derive(Debug, Clone, Default)]
pub struct CityFilters {
    pub country: Option<String>,
    pub q: Option<String>,
    pub bbox: Option<Bbox>,
    pub has_facilities: Option<bool>,
    pub has_ixps: Option<bool>,
    pub operator: Option<String>,
    pub min_population: Option<i64>,
    pub traffic_class: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct FacilityFilters {
    pub country: Option<String>,
    pub city_id: Option<i64>,
    pub operator: Option<String>,
    pub facility_type: Option<String>,
    pub status: Option<String>,
    pub source: Option<String>,
    pub bbox: Option<Bbox>,
    pub q: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct IxpFilters {
    pub country: Option<String>,
    pub city_id: Option<i64>,
    pub operator: Option<String>,
    pub status: Option<String>,
    pub source: Option<String>,
    pub bbox: Option<Bbox>,
    pub q: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct OperatorFilters {
    pub country: Option<String>,
    pub city_id: Option<i64>,
    pub operator_type: Option<String>,
    pub traffic_class: Option<String>,
    pub scope: Option<String>,
    pub q: Option<String>,
}

/// Matching between a gated active operator `op` and a gated active city `c`:
/// direct ownership of a facility/IXP, a facility presence relation, or an
/// active IXP membership. Every relation and endpoint is source-gated, uses
/// curated visibility and resolves merged city/operator source ids to targets.
fn city_operator_linked_sql() -> String {
    format!(
        "(
    EXISTS (
        SELECT 1 FROM network_facilities cf
        JOIN source_catalog cfsc ON cfsc.key = cf.source_key
            AND cfsc.enabled AND cfsc.license_status = 'approved' AND (NOT cfsc.consent_required OR (cfsc.consent_reference IS NOT NULL AND btrim(cfsc.consent_reference) <> '' AND cfsc.consent_date IS NOT NULL))
        WHERE {cf_city_resolved} = c.id AND cf.active AND {cf_visible}
          AND {cf_operator_resolved} = op.id
    )
    OR EXISTS (
        SELECT 1 FROM network_facility_operators cfo
        JOIN source_catalog cfosc ON cfosc.key = cfo.source_key
            AND cfosc.enabled AND cfosc.license_status = 'approved' AND (NOT cfosc.consent_required OR (cfosc.consent_reference IS NOT NULL AND btrim(cfosc.consent_reference) <> '' AND cfosc.consent_date IS NOT NULL))
        JOIN network_facilities cf ON cf.id = cfo.facility_id AND cf.active
        JOIN source_catalog cfsc ON cfsc.key = cf.source_key
            AND cfsc.enabled AND cfsc.license_status = 'approved' AND (NOT cfsc.consent_required OR (cfsc.consent_reference IS NOT NULL AND btrim(cfsc.consent_reference) <> '' AND cfsc.consent_date IS NOT NULL))
        WHERE {cfo_operator_resolved} = op.id AND cfo.active
          AND {cf_city_resolved} = c.id AND {cf_visible}
    )
    OR EXISTS (
        SELECT 1 FROM network_ixps cix
        JOIN source_catalog cixsc ON cixsc.key = cix.source_key
            AND cixsc.enabled AND cixsc.license_status = 'approved' AND (NOT cixsc.consent_required OR (cixsc.consent_reference IS NOT NULL AND btrim(cixsc.consent_reference) <> '' AND cixsc.consent_date IS NOT NULL))
        WHERE {cix_city_resolved} = c.id AND cix.active AND {cix_visible}
          AND {cix_operator_resolved} = op.id
    )
    OR EXISTS (
        SELECT 1 FROM network_ixp_members cim
        JOIN source_catalog cimsc ON cimsc.key = cim.source_key
            AND cimsc.enabled AND cimsc.license_status = 'approved' AND (NOT cimsc.consent_required OR (cimsc.consent_reference IS NOT NULL AND btrim(cimsc.consent_reference) <> '' AND cimsc.consent_date IS NOT NULL))
        JOIN network_ixps cix ON cix.id = cim.ixp_id AND cix.active
        JOIN source_catalog cixsc ON cixsc.key = cix.source_key
            AND cixsc.enabled AND cixsc.license_status = 'approved' AND (NOT cixsc.consent_required OR (cixsc.consent_reference IS NOT NULL AND btrim(cixsc.consent_reference) <> '' AND cixsc.consent_date IS NOT NULL))
        WHERE {cim_operator_resolved} = op.id AND cim.active
          AND {cix_city_resolved} = c.id AND {cix_visible}
    )
)",
        cf_city_resolved = resolved_target_sql("CITY", "cf.city_id"),
        cf_visible = visible_clause("FACILITY", "cf.id"),
        cf_operator_resolved = resolved_target_sql("OPERATOR", "cf.operator_id"),
        cfo_operator_resolved = resolved_target_sql("OPERATOR", "cfo.operator_id"),
        cix_city_resolved = resolved_target_sql("CITY", "cix.city_id"),
        cix_visible = visible_clause("IXP", "cix.id"),
        cix_operator_resolved = resolved_target_sql("OPERATOR", "cix.operator_id"),
        cim_operator_resolved = resolved_target_sql("OPERATOR", "cim.operator_id"),
    )
}

fn source_list_sql() -> String {
    r#"
    SELECT s.key, s.name, s.category, s.license, s.attribution, s.terms_url,
           s.enabled, s.license_status, s.consent_required, s.data_freshness,
           f.last_success_at,
           COALESCE(f.stale, false)
             OR f.last_success_at IS NULL
             OR f.last_success_at < now() - make_interval(
                  secs => COALESCE(s.stale_after_secs, 86400)::double precision
                ) AS stale,
           (
               (
                   NOT s.consent_required
                   OR (
                       s.consent_reference IS NOT NULL
                       AND btrim(s.consent_reference) <> ''
                       AND s.consent_date IS NOT NULL
                   )
               )
               AND (
                   s.key <> 'IODA'
                   OR (
                       s.consent_reference IS NOT NULL
                       AND btrim(s.consent_reference) <> ''
                       AND s.consent_date IS NOT NULL
                   )
               )
               AND (
                   s.key <> 'IXP_TRAFFIC_OPTIONAL'
                   OR (
                       s.consent_required
                       AND s.consent_reference IS NOT NULL
                       AND btrim(s.consent_reference) <> ''
                       AND s.consent_date IS NOT NULL
                   )
               )
           ) AS consent_ok,
           (
               (SELECT count(*) FROM network_cities t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_city_boundaries t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_facilities t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_ixps t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_operators t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_routes t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_landing_points t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_country_bandwidth t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_performance_samples t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_asns t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_prefixes t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_peering_edges t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_routing_observations t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_outage_events t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_network_metrics t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*)
                FROM network_ixp_traffic_samples t
                JOIN source_catalog sc ON sc.key = t.source_key
                WHERE t.source_key = s.key AND t.active
                  AND t.sample_kind IN ('PUBLIC_STATS', 'CUSTOMER_SCOPED')
                  AND (
                      (sc.key = 'PCH_IXP_DIRECTORY'
                          AND t.sample_kind = 'PUBLIC_STATS')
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
                  ))
             + (SELECT count(*) FROM network_coverage_units t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_coverage_stats t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_facility_energy t
                WHERE t.source_key = s.key AND t.active)
             + (SELECT count(*) FROM network_facility_context t
                WHERE t.source_key = s.key AND t.active)
             + CASE WHEN s.key = 'OSM' THEN
                   (SELECT count(*) FROM external_sites t WHERE t.source = 'OSM')
               ELSE 0 END
           ) AS record_count
    FROM source_catalog s
    LEFT JOIN source_freshness f ON f.source_key = s.key
    WHERE s.category = 'NETWORK_INFRA' OR s.key IN ('OSM', 'EMODNET_HA')
    ORDER BY s.key"#
        .to_string()
}

#[derive(Debug, sqlx::FromRow)]
struct SourceRow {
    key: String,
    name: String,
    category: String,
    license: Option<String>,
    attribution: Option<String>,
    terms_url: Option<String>,
    enabled: bool,
    license_status: String,
    consent_required: bool,
    data_freshness: String,
    last_success_at: Option<DateTime<Utc>>,
    stale: bool,
    consent_ok: bool,
    record_count: i64,
}

impl From<SourceRow> for NetworkSource {
    fn from(row: SourceRow) -> Self {
        let data_available = row.enabled
            && row.license_status == "approved"
            && row.consent_ok
            && row.record_count > 0;
        Self {
            key: row.key,
            name: row.name,
            category: row.category,
            license: row.license,
            attribution: row.attribution,
            terms_url: row.terms_url,
            enabled: row.enabled,
            license_status: row.license_status,
            consent_required: row.consent_required,
            data_freshness: row.data_freshness,
            last_success_at: row.last_success_at,
            stale: row.stale,
            record_count: row.record_count,
            data_available,
        }
    }
}

/// Lists `NETWORK_INFRA` sources plus `OSM`, sorted by key, with gated data
/// freshness and current row counts.
pub async fn list_sources(pool: &PgPool) -> Result<NetworkSourcesResponse, ApiError> {
    let rows = sqlx::query_as::<_, SourceRow>(sqlx::AssertSqlSafe(source_list_sql()))
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "network source list",
                "network source list failed",
                "network sources unavailable",
                error,
            )
        })?;

    Ok(NetworkSourcesResponse {
        generated_at: Utc::now(),
        sources: rows.into_iter().map(NetworkSource::from).collect(),
    })
}

const CITY_FROM: &str = "\
    FROM network_cities c
    JOIN source_catalog sc ON sc.key = c.source_key
     AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))";

fn city_select_columns() -> String {
    let approx = approximate_clause("CITY", "c.id");
    let facility_visible = visible_clause("FACILITY", "f.id");
    let ixp_visible = visible_clause("IXP", "ix.id");
    let operator_visible = visible_clause("OPERATOR", "op.id");
    let facility_source_visible = visible_clause("FACILITY", "f.id");
    let ixp_source_visible = visible_clause("IXP", "ix.id");
    let operator_source_visible = visible_clause("OPERATOR", "op.id");
    let member_ixp_resolved = resolved_target_sql("IXP", "m.ixp_id");
    let city_operator_linked = city_operator_linked_sql();
    format!(
        "SELECT c.id, c.city_key, c.name, c.country_code::text AS country_code,
                CASE WHEN {approx} THEN NULL::float8
                     ELSE ST_Y(c.location::geometry)::float8 END AS lat,
                CASE WHEN {approx} THEN NULL::float8
                     ELSE ST_X(c.location::geometry)::float8 END AS lon,
                c.population, c.population_year, c.timezone, c.active,
                (SELECT count(*) FROM network_facilities f
                 JOIN source_catalog fsc ON fsc.key = f.source_key
                  AND fsc.enabled AND fsc.license_status = 'approved' AND (NOT fsc.consent_required OR (fsc.consent_reference IS NOT NULL AND btrim(fsc.consent_reference) <> '' AND fsc.consent_date IS NOT NULL))
                 WHERE {f_city_resolved} = c.id AND f.active AND {facility_visible}) AS facility_count,
                (SELECT count(*) FROM network_ixps ix
                 JOIN source_catalog isc ON isc.key = ix.source_key
                  AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
                 WHERE {ix_city_resolved} = c.id AND ix.active AND {ixp_visible}) AS ixp_count,
                (SELECT count(*) FROM network_city_boundaries b
                 JOIN source_catalog bsc ON bsc.key = b.source_key
                  AND bsc.enabled AND bsc.license_status = 'approved' AND (NOT bsc.consent_required OR (bsc.consent_reference IS NOT NULL AND btrim(bsc.consent_reference) <> '' AND bsc.consent_date IS NOT NULL))
                 WHERE b.city_id = c.id AND b.active) AS boundary_count,
                (SELECT count(DISTINCT op.id) FROM network_operators op
                 JOIN source_catalog osc ON osc.key = op.source_key
                  AND osc.enabled AND osc.license_status = 'approved' AND (NOT osc.consent_required OR (osc.consent_reference IS NOT NULL AND btrim(osc.consent_reference) <> '' AND osc.consent_date IS NOT NULL))
                 WHERE op.active AND {operator_visible} AND {city_operator_linked}) AS operator_count,
                (SELECT COALESCE(SUM(m.declared_speed_mbps), 0)::bigint
                 FROM network_ixps ix
                 JOIN source_catalog isc ON isc.key = ix.source_key
                  AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
                 JOIN network_ixp_members m ON {member_ixp_resolved} = ix.id AND m.active
                 JOIN source_catalog msc ON msc.key = m.source_key
                  AND msc.enabled AND msc.license_status = 'approved' AND (NOT msc.consent_required OR (msc.consent_reference IS NOT NULL AND btrim(msc.consent_reference) <> '' AND msc.consent_date IS NOT NULL))
                 WHERE {ix_city_resolved} = c.id AND ix.active AND {ixp_visible}) AS declared_ixp_speed_mbps,
                (SELECT COALESCE(SUM(m.port_count), 0)::bigint
                 FROM network_ixps ix
                 JOIN source_catalog isc ON isc.key = ix.source_key
                  AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
                 JOIN network_ixp_members m ON {member_ixp_resolved} = ix.id AND m.active
                 JOIN source_catalog msc ON msc.key = m.source_key
                  AND msc.enabled AND msc.license_status = 'approved' AND (NOT msc.consent_required OR (msc.consent_reference IS NOT NULL AND btrim(msc.consent_reference) <> '' AND msc.consent_date IS NOT NULL))
                 WHERE {ix_city_resolved} = c.id AND ix.active AND {ixp_visible}) AS declared_ixp_port_count,
                ARRAY(
                    SELECT sk FROM (
                        SELECT c.source_key AS sk
                        UNION
                        SELECT b.source_key FROM network_city_boundaries b
                        JOIN source_catalog bsc ON bsc.key = b.source_key
                         AND bsc.enabled AND bsc.license_status = 'approved' AND (NOT bsc.consent_required OR (bsc.consent_reference IS NOT NULL AND btrim(bsc.consent_reference) <> '' AND bsc.consent_date IS NOT NULL))
                        WHERE b.city_id = c.id AND b.active
                        UNION
                        SELECT f.source_key FROM network_facilities f
                        JOIN source_catalog fsc ON fsc.key = f.source_key
                         AND fsc.enabled AND fsc.license_status = 'approved' AND (NOT fsc.consent_required OR (fsc.consent_reference IS NOT NULL AND btrim(fsc.consent_reference) <> '' AND fsc.consent_date IS NOT NULL))
                        WHERE {f_city_resolved} = c.id AND f.active AND {facility_source_visible}
                        UNION
                        SELECT ix.source_key FROM network_ixps ix
                        JOIN source_catalog isc ON isc.key = ix.source_key
                         AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
                        WHERE {ix_city_resolved} = c.id AND ix.active AND {ixp_source_visible}
                        UNION
                        SELECT op.source_key FROM network_operators op
                        JOIN source_catalog osc ON osc.key = op.source_key
                         AND osc.enabled AND osc.license_status = 'approved' AND (NOT osc.consent_required OR (osc.consent_reference IS NOT NULL AND btrim(osc.consent_reference) <> '' AND osc.consent_date IS NOT NULL))
                        WHERE op.active AND {operator_source_visible} AND {city_operator_linked}
                    ) source_union
                    ORDER BY sk
                ) AS sources",
        f_city_resolved = resolved_target_sql("CITY", "f.city_id"),
        ix_city_resolved = resolved_target_sql("CITY", "ix.city_id"),
        facility_visible = facility_visible,
        ixp_visible = ixp_visible,
        operator_visible = operator_visible,
        facility_source_visible = facility_source_visible,
        ixp_source_visible = ixp_source_visible,
        operator_source_visible = operator_source_visible,
        member_ixp_resolved = member_ixp_resolved,
        city_operator_linked = city_operator_linked,
    )
}

#[derive(Debug, sqlx::FromRow)]
struct CityRow {
    id: i64,
    city_key: String,
    name: String,
    country_code: String,
    lat: Option<f64>,
    lon: Option<f64>,
    population: Option<i32>,
    population_year: Option<i16>,
    timezone: Option<String>,
    active: bool,
    facility_count: i64,
    ixp_count: i64,
    boundary_count: i64,
    operator_count: i64,
    declared_ixp_speed_mbps: i64,
    declared_ixp_port_count: i64,
    sources: Vec<String>,
}

impl From<CityRow> for NetworkCitySummary {
    fn from(row: CityRow) -> Self {
        Self {
            id: row.id,
            city_key: row.city_key,
            name: row.name,
            country_code: row.country_code,
            lat: row.lat,
            lon: row.lon,
            population: row.population,
            population_year: row.population_year,
            timezone: row.timezone,
            facility_count: row.facility_count,
            ixp_count: row.ixp_count,
            operator_count: row.operator_count,
            boundary_count: row.boundary_count,
            declared_ixp_speed_mbps: row.declared_ixp_speed_mbps,
            declared_ixp_port_count: row.declared_ixp_port_count,
            sources: row.sources,
            active: row.active,
        }
    }
}

fn push_city_filters(query: &mut QueryBuilder<Postgres>, filters: &CityFilters) {
    query.push(" WHERE c.active AND ");
    query.push(visible_clause("CITY", "c.id"));

    if let Some(country) = filters.country.as_deref() {
        query.push(" AND c.country_code::text = ");
        query.push_bind(country);
    }

    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND c.normalized_name ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\'");
    }

    if let Some(bbox) = filters.bbox {
        query.push(" AND NOT ");
        query.push(approximate_clause("CITY", "c.id"));
        query.push(" AND ST_Intersects(c.location::geometry, ST_MakeEnvelope(");
        query.push_bind(bbox.min_lon);
        query.push(", ");
        query.push_bind(bbox.min_lat);
        query.push(", ");
        query.push_bind(bbox.max_lon);
        query.push(", ");
        query.push_bind(bbox.max_lat);
        query.push(", 4326))");
    }

    match filters.has_facilities {
        Some(true) => {
            let sql = format!(
                " AND EXISTS (SELECT 1 FROM network_facilities hf
                   JOIN source_catalog hfsc ON hfsc.key = hf.source_key
                    AND hfsc.enabled AND hfsc.license_status = 'approved' AND (NOT hfsc.consent_required OR (hfsc.consent_reference IS NOT NULL AND btrim(hfsc.consent_reference) <> '' AND hfsc.consent_date IS NOT NULL))
                   WHERE {} = c.id AND hf.active AND {})",
                resolved_target_sql("CITY", "hf.city_id"),
                visible_clause("FACILITY", "hf.id"),
            );
            query.push(sql);
        }
        Some(false) => {
            let sql = format!(
                " AND NOT EXISTS (SELECT 1 FROM network_facilities hf
                   JOIN source_catalog hfsc ON hfsc.key = hf.source_key
                    AND hfsc.enabled AND hfsc.license_status = 'approved' AND (NOT hfsc.consent_required OR (hfsc.consent_reference IS NOT NULL AND btrim(hfsc.consent_reference) <> '' AND hfsc.consent_date IS NOT NULL))
                   WHERE {} = c.id AND hf.active AND {})",
                resolved_target_sql("CITY", "hf.city_id"),
                visible_clause("FACILITY", "hf.id"),
            );
            query.push(sql);
        }
        None => {}
    }

    match filters.has_ixps {
        Some(true) => {
            let sql = format!(
                " AND EXISTS (SELECT 1 FROM network_ixps hix
                   JOIN source_catalog hixsc ON hixsc.key = hix.source_key
                    AND hixsc.enabled AND hixsc.license_status = 'approved' AND (NOT hixsc.consent_required OR (hixsc.consent_reference IS NOT NULL AND btrim(hixsc.consent_reference) <> '' AND hixsc.consent_date IS NOT NULL))
                   WHERE {} = c.id AND hix.active AND {})",
                resolved_target_sql("CITY", "hix.city_id"),
                visible_clause("IXP", "hix.id"),
            );
            query.push(sql);
        }
        Some(false) => {
            let sql = format!(
                " AND NOT EXISTS (SELECT 1 FROM network_ixps hix
                   JOIN source_catalog hixsc ON hixsc.key = hix.source_key
                    AND hixsc.enabled AND hixsc.license_status = 'approved' AND (NOT hixsc.consent_required OR (hixsc.consent_reference IS NOT NULL AND btrim(hixsc.consent_reference) <> '' AND hixsc.consent_date IS NOT NULL))
                   WHERE {} = c.id AND hix.active AND {})",
                resolved_target_sql("CITY", "hix.city_id"),
                visible_clause("IXP", "hix.id"),
            );
            query.push(sql);
        }
        None => {}
    }

    if let Some(operator) = filters.operator.as_deref() {
        let pattern = like_pattern(&operator.to_lowercase());
        let linked = city_operator_linked_sql();
        query.push(format!(
            " AND EXISTS (SELECT 1 FROM network_operators op
            JOIN source_catalog osc ON osc.key = op.source_key
             AND osc.enabled AND osc.license_status = 'approved' AND (NOT osc.consent_required OR (osc.consent_reference IS NOT NULL AND btrim(osc.consent_reference) <> '' AND osc.consent_date IS NOT NULL))
            WHERE op.active AND {} AND {linked} AND op.normalized_name ILIKE ",
            visible_clause("OPERATOR", "op.id")
        ));
        query.push_bind(pattern);
        query.push(" ESCAPE '\\')");
    }

    if let Some(min_population) = filters.min_population {
        query.push(" AND COALESCE(c.population, 0) >= ");
        query.push_bind(min_population);
    }

    if let Some(traffic_class) = filters.traffic_class.as_deref() {
        let linked = city_operator_linked_sql();
        query.push(format!(
            " AND EXISTS (SELECT 1 FROM network_operators op
            JOIN source_catalog osc ON osc.key = op.source_key
             AND osc.enabled AND osc.license_status = 'approved' AND (NOT osc.consent_required OR (osc.consent_reference IS NOT NULL AND btrim(osc.consent_reference) <> '' AND osc.consent_date IS NOT NULL))
            WHERE op.active AND {} AND op.operator_type = 'NETWORK'
              AND op.info_traffic = ",
            visible_clause("OPERATOR", "op.id")
        ));
        query.push_bind(traffic_class);
        query.push(format!(" AND {linked})"));
    }
}

/// Lists gated active European cities with gated counters, sources, and
/// declared IXP capacity sums.
pub async fn list_cities(
    pool: &PgPool,
    filters: &CityFilters,
    page: Pagination,
) -> Result<Page<NetworkCitySummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(city_select_columns());
    query.push(" ");
    query.push(CITY_FROM);
    push_city_filters(&mut query, filters);
    query.push(" ORDER BY c.name ASC, c.id ASC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<CityRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "network city list",
                "network city list failed",
                "network cities unavailable",
                error,
            )
        })?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) ");
    count.push(CITY_FROM);
    push_city_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "network city count",
                "network city count failed",
                "network cities unavailable",
                error,
            )
        })?;

    Ok(Page {
        items: rows.into_iter().map(NetworkCitySummary::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// One gated active city summary, or `None` for missing/inactive/gated cities.
pub async fn get_city(pool: &PgPool, id: i64) -> Result<Option<NetworkCitySummary>, ApiError> {
    let Some(id) = resolve_public_id(pool, "CITY", id).await? else {
        return Ok(None);
    };
    let mut query = QueryBuilder::<Postgres>::new(city_select_columns());
    query.push(" ");
    query.push(CITY_FROM);
    query.push(" WHERE c.active AND ");
    query.push(visible_clause("CITY", "c.id"));
    query.push(" AND c.id = ");
    query.push_bind(id);

    let row = query
        .build_query_as::<CityRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| {
            query_error(
                "network city detail",
                "network city detail failed",
                "network cities unavailable",
                error,
            )
        })?;

    Ok(row.map(NetworkCitySummary::from))
}

#[derive(Debug, sqlx::FromRow)]
struct BoundaryRow {
    id: i64,
    name: String,
    boundary_type: String,
    country_code: String,
    admin_code: Option<String>,
    nuts_code: Option<String>,
    lau_code: Option<String>,
    teryt_code: Option<String>,
    population: Option<i32>,
    area_km2: Option<f64>,
    source_key: String,
}

impl From<BoundaryRow> for NetworkCityBoundarySummary {
    fn from(row: BoundaryRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            boundary_type: row.boundary_type,
            country_code: row.country_code,
            admin_code: row.admin_code,
            nuts_code: row.nuts_code,
            lau_code: row.lau_code,
            teryt_code: row.teryt_code,
            population: row.population,
            area_km2: row.area_km2,
            source_key: row.source_key,
        }
    }
}

async fn city_boundaries(
    pool: &PgPool,
    city_id: i64,
) -> Result<Vec<NetworkCityBoundarySummary>, ApiError> {
    // Boundaries stay owned by their source city: a MERGE hides the source
    // city and therefore also its boundary geometry instead of re-labelling a
    // source polygon as if it belonged to the merge target.
    let rows = sqlx::query_as::<_, BoundaryRow>(
        "SELECT b.id, b.name, b.boundary_type, b.country_code::text AS country_code,
                b.admin_code, b.nuts_code, b.lau_code, b.teryt_code,
                b.population, b.area_km2::float8 AS area_km2, b.source_key
         FROM network_city_boundaries b
         JOIN source_catalog bsc ON bsc.key = b.source_key
          AND bsc.enabled AND bsc.license_status = 'approved' AND (NOT bsc.consent_required OR (bsc.consent_reference IS NOT NULL AND btrim(bsc.consent_reference) <> '' AND bsc.consent_date IS NOT NULL))
         WHERE b.city_id = $1 AND b.active
         ORDER BY b.name ASC, b.id ASC
         LIMIT 20",
    )
    .bind(city_id)
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "network city boundaries",
            "network city boundaries failed",
            "network cities unavailable",
            error,
        )
    })?;

    Ok(rows
        .into_iter()
        .map(NetworkCityBoundarySummary::from)
        .collect())
}

fn facility_from_sql() -> String {
    let op_resolved = resolved_target_sql("OPERATOR", "f.operator_id");
    let op_visible = visible_clause("OPERATOR", "op.id");
    let city_resolved = resolved_target_sql("CITY", "f.city_id");
    let city_visible = visible_clause("CITY", "c.id");
    let ixp_visible = visible_clause("IXP", "ix.id");
    let member_ixp_resolved = resolved_target_sql("IXP", "m.ixp_id");
    format!(
        "\
    FROM network_facilities f
    JOIN source_catalog sc ON sc.key = f.source_key
     AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
    LEFT JOIN LATERAL (
        SELECT op.name
        FROM network_operators op
        JOIN source_catalog osc ON osc.key = op.source_key
         AND osc.enabled AND osc.license_status = 'approved' AND (NOT osc.consent_required OR (osc.consent_reference IS NOT NULL AND btrim(osc.consent_reference) <> '' AND osc.consent_date IS NOT NULL))
        WHERE op.id = {op_resolved} AND op.active
          AND {op_visible}
        LIMIT 1
    ) op ON true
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
        SELECT COALESCE(SUM(m.declared_speed_mbps), 0)::bigint
                 AS declared_ixp_speed_mbps,
               COALESCE(SUM(m.operational_speed_mbps), 0)::bigint
                 AS operational_ixp_speed_mbps,
               COALESCE(SUM(m.port_count), 0)::bigint
                 AS declared_ixp_port_count
        FROM network_ixp_facilities ixf
        JOIN source_catalog ixfc ON ixfc.key = ixf.source_key
         AND ixfc.enabled AND ixfc.license_status = 'approved' AND (NOT ixfc.consent_required OR (ixfc.consent_reference IS NOT NULL AND btrim(ixfc.consent_reference) <> '' AND ixfc.consent_date IS NOT NULL))
        JOIN network_ixps ix ON ix.id = ixf.ixp_id AND ix.active
         AND {ixp_visible}
        JOIN source_catalog isc ON isc.key = ix.source_key
         AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
        JOIN network_ixp_members m ON {member_ixp_resolved} = ix.id AND m.active
        JOIN source_catalog msc ON msc.key = m.source_key
         AND msc.enabled AND msc.license_status = 'approved' AND (NOT msc.consent_required OR (msc.consent_reference IS NOT NULL AND btrim(msc.consent_reference) <> '' AND msc.consent_date IS NOT NULL))
        WHERE ixf.facility_id = f.id AND ixf.active
    ) agg ON true",
        op_resolved = op_resolved,
        op_visible = op_visible,
        city_resolved = city_resolved,
        city_visible = city_visible,
        ixp_visible = ixp_visible,
        member_ixp_resolved = member_ixp_resolved,
    )
}

fn facility_select_columns() -> String {
    let approx = approximate_clause("FACILITY", "f.id");
    format!(
        "SELECT f.id, f.name, op.name AS operator_name,
                CASE WHEN f.city_id IS NULL THEN NULL ELSE c.id END AS city_id,
                COALESCE(c.name, CASE WHEN f.city_id IS NULL THEN f.city_name ELSE NULL END) AS city_name,
                f.country_code::text AS country_code,
                f.facility_type, f.status,
                CASE WHEN {approx} THEN
                    CASE WHEN f.city_id IS NOT NULL
                              OR (f.city_name IS NOT NULL AND btrim(f.city_name) <> '')
                         THEN 'CITY' ELSE 'UNKNOWN' END
                    ELSE f.location_precision END AS location_precision,
                CASE WHEN {approx} THEN NULL::float8
                     ELSE ST_Y(f.location::geometry)::float8 END AS lat,
                CASE WHEN {approx} THEN NULL::float8
                     ELSE ST_X(f.location::geometry)::float8 END AS lon,
                f.net_count, f.ix_count, f.carrier_count,
                agg.declared_ixp_speed_mbps, agg.operational_ixp_speed_mbps,
                agg.declared_ixp_port_count,
                f.source_key, f.fetched_at"
    )
}

#[derive(Debug, sqlx::FromRow)]
struct FacilityRow {
    id: i64,
    name: String,
    operator_name: Option<String>,
    city_id: Option<i64>,
    city_name: Option<String>,
    country_code: Option<String>,
    facility_type: String,
    status: String,
    location_precision: String,
    lat: Option<f64>,
    lon: Option<f64>,
    net_count: Option<i32>,
    ix_count: Option<i32>,
    carrier_count: Option<i32>,
    declared_ixp_speed_mbps: i64,
    operational_ixp_speed_mbps: i64,
    declared_ixp_port_count: i64,
    source_key: String,
    fetched_at: DateTime<Utc>,
}

impl From<FacilityRow> for NetworkFacilitySummary {
    fn from(row: FacilityRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            operator_name: row.operator_name,
            city_id: row.city_id,
            city_name: row.city_name,
            country_code: row.country_code,
            facility_type: row.facility_type,
            status: row.status,
            location_precision: row.location_precision,
            lat: row.lat,
            lon: row.lon,
            net_count: row.net_count,
            ix_count: row.ix_count,
            carrier_count: row.carrier_count,
            declared_ixp_speed_mbps: row.declared_ixp_speed_mbps,
            operational_ixp_speed_mbps: row.operational_ixp_speed_mbps,
            declared_ixp_port_count: row.declared_ixp_port_count,
            source_key: row.source_key,
            fetched_at: row.fetched_at,
        }
    }
}

fn push_facility_filters(query: &mut QueryBuilder<Postgres>, filters: &FacilityFilters) {
    query.push(" WHERE f.active AND ");
    query.push(visible_clause("FACILITY", "f.id"));

    if let Some(country) = filters.country.as_deref() {
        query.push(" AND f.country_code::text = ");
        query.push_bind(country);
    }

    if let Some(city_id) = filters.city_id {
        query.push(" AND c.id = ");
        query.push_bind(city_id);
    }

    if let Some(operator) = filters.operator.as_deref() {
        let pattern = like_pattern(&operator.to_lowercase());
        let op_visible = visible_clause("OPERATOR", "fop.id");
        let direct_op = resolved_target_sql("OPERATOR", "f.operator_id");
        let member_op = resolved_target_sql("OPERATOR", "fof.operator_id");
        query.push(format!(
            " AND (EXISTS (SELECT 1 FROM network_operators fop
               JOIN source_catalog fopsc ON fopsc.key = fop.source_key
                AND fopsc.enabled AND fopsc.license_status = 'approved' AND (NOT fopsc.consent_required OR (fopsc.consent_reference IS NOT NULL AND btrim(fopsc.consent_reference) <> '' AND fopsc.consent_date IS NOT NULL))
               WHERE fop.id = {direct_op} AND fop.active AND {op_visible}
                 AND fop.normalized_name ILIKE "
        ));
        query.push_bind(pattern.clone());
        query.push(format!(
            " ESCAPE '\\') OR EXISTS (
               SELECT 1 FROM network_facility_operators fof
               JOIN source_catalog fofsc ON fofsc.key = fof.source_key
                AND fofsc.enabled AND fofsc.license_status = 'approved' AND (NOT fofsc.consent_required OR (fofsc.consent_reference IS NOT NULL AND btrim(fofsc.consent_reference) <> '' AND fofsc.consent_date IS NOT NULL))
               JOIN network_operators fop ON fop.id = {member_op} AND fop.active
               JOIN source_catalog fopsc ON fopsc.key = fop.source_key
                AND fopsc.enabled AND fopsc.license_status = 'approved' AND (NOT fopsc.consent_required OR (fopsc.consent_reference IS NOT NULL AND btrim(fopsc.consent_reference) <> '' AND fopsc.consent_date IS NOT NULL))
               WHERE fof.facility_id = f.id AND fof.active
                 AND {op_visible}
                 AND fop.normalized_name ILIKE "
        ));
        query.push_bind(pattern);
        query.push(" ESCAPE '\\'))");
    }

    if let Some(facility_type) = filters.facility_type.as_deref() {
        query.push(" AND f.facility_type = ");
        query.push_bind(facility_type);
    }

    if let Some(status) = filters.status.as_deref() {
        query.push(" AND f.status = ");
        query.push_bind(status);
    }

    if let Some(source) = filters.source.as_deref() {
        query.push(" AND f.source_key = ");
        query.push_bind(source);
    }

    if let Some(bbox) = filters.bbox {
        query.push(" AND NOT ");
        query.push(approximate_clause("FACILITY", "f.id"));
        query.push(
            " AND f.location IS NOT NULL AND ST_Intersects(f.location::geometry, ST_MakeEnvelope(",
        );
        query.push_bind(bbox.min_lon);
        query.push(", ");
        query.push_bind(bbox.min_lat);
        query.push(", ");
        query.push_bind(bbox.max_lon);
        query.push(", ");
        query.push_bind(bbox.max_lat);
        query.push(", 4326))");
    }

    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND (f.name ILIKE ");
        query.push_bind(pattern.clone());
        query.push(
            " ESCAPE '\\' OR COALESCE(c.name, CASE WHEN f.city_id IS NULL THEN f.city_name ELSE '' END) ILIKE ",
        );
        query.push_bind(pattern);
        query.push(" ESCAPE '\\')");
    }
}

/// Lists gated active facilities with gated operator/city metadata and gated
/// declared IXP capacity sums through `network_ixp_facilities`.
///
/// `operator_name` in each row is the facility's direct owner through the
/// gated operator lateral. The `operator` filter is deliberately broader: it
/// matches that direct owner OR any gated active relation operator attached
/// through `network_facility_operators`, so filtering by a relation operator
/// returns the facility while the displayed direct owner remains unchanged.
pub async fn list_facilities(
    pool: &PgPool,
    filters: &FacilityFilters,
    page: Pagination,
) -> Result<Page<NetworkFacilitySummary>, ApiError> {
    list_facilities_page(pool, filters, page, true).await
}

async fn list_facilities_page(
    pool: &PgPool,
    filters: &FacilityFilters,
    page: Pagination,
    include_count: bool,
) -> Result<Page<NetworkFacilitySummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(facility_select_columns());
    query.push(" ");
    query.push(facility_from_sql());
    push_facility_filters(&mut query, filters);
    query.push(" ORDER BY f.name ASC, f.id ASC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<FacilityRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "network facility list",
                "network facility list failed",
                "network facilities unavailable",
                error,
            )
        })?;

    let total = if include_count {
        let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) ");
        count.push(facility_from_sql());
        push_facility_filters(&mut count, filters);
        count
            .build_query_scalar::<i64>()
            .fetch_one(pool)
            .await
            .map_err(|error| {
                query_error(
                    "network facility count",
                    "network facility count failed",
                    "network facilities unavailable",
                    error,
                )
            })?
    } else {
        0
    };

    Ok(Page {
        items: rows.into_iter().map(NetworkFacilitySummary::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Loads one gated active facility summary (approved+enabled+consented source)
/// or `None` when missing/inactive/gated. Used by the facility detail API.
pub(crate) async fn get_facility_summary(
    pool: &PgPool,
    id: i64,
) -> Result<Option<NetworkFacilitySummary>, ApiError> {
    let Some(id) = resolve_public_id(pool, "FACILITY", id).await? else {
        return Ok(None);
    };
    let mut query = QueryBuilder::<Postgres>::new(facility_select_columns());
    query.push(" ");
    query.push(facility_from_sql());
    query.push(" WHERE f.id = ");
    query.push_bind(id);
    query.push(" AND ");
    query.push(visible_clause("FACILITY", "f.id"));
    query.push(
        " AND f.active
          AND (
              NOT sc.consent_required
              OR (
                  sc.consent_reference IS NOT NULL
                  AND btrim(sc.consent_reference) <> ''
                  AND sc.consent_date IS NOT NULL
              )
          )
          LIMIT 1",
    );
    let row = query
        .build_query_as::<FacilityRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| {
            query_error(
                "network facility detail",
                "network facility detail failed",
                "network facilities unavailable",
                error,
            )
        })?;
    Ok(row.map(NetworkFacilitySummary::from))
}

fn ixp_select_columns() -> String {
    let approx = approximate_clause("IXP", "ix.id");
    let city_approx = approximate_clause("CITY", "c.id");
    format!(
        "SELECT ix.id, ix.name, op.name AS operator_name,
                CASE WHEN ix.city_id IS NULL THEN NULL ELSE c.id END AS city_id,
                COALESCE(c.name, CASE WHEN ix.city_id IS NULL THEN ix.city_name ELSE NULL END) AS city_name,
                ix.country_code::text AS country_code, ix.status,
                CASE WHEN {approx} THEN
                    CASE WHEN ix.city_id IS NOT NULL
                              OR (ix.city_name IS NOT NULL AND btrim(ix.city_name) <> '')
                         THEN 'CITY' ELSE 'UNKNOWN' END
                    WHEN ix.location IS NULL AND c.location IS NOT NULL AND NOT {city_approx} THEN 'CITY'
                    ELSE ix.location_precision END AS location_precision,
                CASE WHEN {approx} OR (ix.location IS NULL AND {city_approx}) THEN NULL::float8
                     ELSE ST_Y(COALESCE(ix.location, c.location)::geometry)::float8 END AS lat,
                CASE WHEN {approx} OR (ix.location IS NULL AND {city_approx}) THEN NULL::float8
                     ELSE ST_X(COALESCE(ix.location, c.location)::geometry)::float8 END AS lon,
                ix.net_count, ix.fac_count,
                agg.declared_speed_mbps, agg.operational_speed_mbps,
                agg.declared_port_count, agg.operational_port_count,
                agg.rs_peer_port_count,
                ix.source_key, ix.fetched_at"
    )
}

fn ixp_from_sql() -> String {
    let op_resolved = resolved_target_sql("OPERATOR", "ix.operator_id");
    let op_visible = visible_clause("OPERATOR", "op.id");
    let city_resolved = resolved_target_sql("CITY", "ix.city_id");
    let city_visible = visible_clause("CITY", "c.id");
    let member_ixp_resolved = resolved_target_sql("IXP", "m.ixp_id");
    format!(
        "\
    FROM network_ixps ix
    JOIN source_catalog sc ON sc.key = ix.source_key
     AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
    LEFT JOIN LATERAL (
        SELECT op.name
        FROM network_operators op
        JOIN source_catalog osc ON osc.key = op.source_key
         AND osc.enabled AND osc.license_status = 'approved' AND (NOT osc.consent_required OR (osc.consent_reference IS NOT NULL AND btrim(osc.consent_reference) <> '' AND osc.consent_date IS NOT NULL))
        WHERE op.id = {op_resolved} AND op.active
          AND {op_visible}
        LIMIT 1
    ) op ON true
    LEFT JOIN LATERAL (
        SELECT c.id, c.name, c.location
        FROM network_cities c
        JOIN source_catalog csc ON csc.key = c.source_key
         AND csc.enabled AND csc.license_status = 'approved' AND (NOT csc.consent_required OR (csc.consent_reference IS NOT NULL AND btrim(csc.consent_reference) <> '' AND csc.consent_date IS NOT NULL))
        WHERE c.id = {city_resolved} AND c.active
          AND {city_visible}
        LIMIT 1
    ) c ON true
    LEFT JOIN LATERAL (
        SELECT COALESCE(SUM(m.declared_speed_mbps), 0)::bigint AS declared_speed_mbps,
               COALESCE(SUM(m.operational_speed_mbps), 0)::bigint AS operational_speed_mbps,
               COALESCE(SUM(m.port_count), 0)::bigint AS declared_port_count,
               COALESCE(SUM(m.operational_port_count), 0)::bigint AS operational_port_count,
               COALESCE(SUM(m.rs_peer_port_count), 0)::bigint AS rs_peer_port_count
        FROM network_ixp_members m
        JOIN source_catalog msc ON msc.key = m.source_key
         AND msc.enabled AND msc.license_status = 'approved' AND (NOT msc.consent_required OR (msc.consent_reference IS NOT NULL AND btrim(msc.consent_reference) <> '' AND msc.consent_date IS NOT NULL))
        WHERE {member_ixp_resolved} = ix.id AND m.active
    ) agg ON true",
        op_resolved = op_resolved,
        op_visible = op_visible,
        city_resolved = city_resolved,
        city_visible = city_visible,
        member_ixp_resolved = member_ixp_resolved,
    )
}

#[derive(Debug, sqlx::FromRow)]
struct IxpRow {
    id: i64,
    name: String,
    operator_name: Option<String>,
    city_id: Option<i64>,
    city_name: Option<String>,
    country_code: Option<String>,
    status: String,
    location_precision: String,
    lat: Option<f64>,
    lon: Option<f64>,
    net_count: Option<i32>,
    fac_count: Option<i32>,
    declared_speed_mbps: i64,
    operational_speed_mbps: i64,
    declared_port_count: i64,
    operational_port_count: i64,
    rs_peer_port_count: i64,
    source_key: String,
    fetched_at: DateTime<Utc>,
}

impl From<IxpRow> for NetworkIxpSummary {
    fn from(row: IxpRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            operator_name: row.operator_name,
            city_id: row.city_id,
            city_name: row.city_name,
            country_code: row.country_code,
            status: row.status,
            location_precision: row.location_precision,
            lat: row.lat,
            lon: row.lon,
            net_count: row.net_count,
            fac_count: row.fac_count,
            declared_speed_mbps: row.declared_speed_mbps,
            operational_speed_mbps: row.operational_speed_mbps,
            declared_port_count: row.declared_port_count,
            operational_port_count: row.operational_port_count,
            rs_peer_port_count: row.rs_peer_port_count,
            source_key: row.source_key,
            fetched_at: row.fetched_at,
        }
    }
}

fn push_ixp_filters(query: &mut QueryBuilder<Postgres>, filters: &IxpFilters) {
    query.push(" WHERE ix.active AND ");
    query.push(visible_clause("IXP", "ix.id"));

    if let Some(country) = filters.country.as_deref() {
        query.push(" AND ix.country_code::text = ");
        query.push_bind(country);
    }

    if let Some(city_id) = filters.city_id {
        query.push(" AND c.id = ");
        query.push_bind(city_id);
    }

    if let Some(operator) = filters.operator.as_deref() {
        let pattern = like_pattern(&operator.to_lowercase());
        let op_visible = visible_clause("OPERATOR", "iop.id");
        let direct_op = resolved_target_sql("OPERATOR", "ix.operator_id");
        let member_op = resolved_target_sql("OPERATOR", "im.operator_id");
        query.push(format!(
            " AND (EXISTS (SELECT 1 FROM network_operators iop
               JOIN source_catalog iopsc ON iopsc.key = iop.source_key
                AND iopsc.enabled AND iopsc.license_status = 'approved' AND (NOT iopsc.consent_required OR (iopsc.consent_reference IS NOT NULL AND btrim(iopsc.consent_reference) <> '' AND iopsc.consent_date IS NOT NULL))
               WHERE iop.id = {direct_op} AND iop.active AND {op_visible}
                 AND iop.normalized_name ILIKE "
        ));
        query.push_bind(pattern.clone());
        query.push(format!(
            " ESCAPE '\\') OR EXISTS (
               SELECT 1 FROM network_ixp_members im
               JOIN source_catalog imsc ON imsc.key = im.source_key
                AND imsc.enabled AND imsc.license_status = 'approved' AND (NOT imsc.consent_required OR (imsc.consent_reference IS NOT NULL AND btrim(imsc.consent_reference) <> '' AND imsc.consent_date IS NOT NULL))
               JOIN network_operators iop ON iop.id = {member_op} AND iop.active
               JOIN source_catalog iopsc ON iopsc.key = iop.source_key
                AND iopsc.enabled AND iopsc.license_status = 'approved' AND (NOT iopsc.consent_required OR (iopsc.consent_reference IS NOT NULL AND btrim(iopsc.consent_reference) <> '' AND iopsc.consent_date IS NOT NULL))
               WHERE im.ixp_id = ix.id AND im.active
                 AND {op_visible}
                 AND iop.normalized_name ILIKE "
        ));
        query.push_bind(pattern);
        query.push(" ESCAPE '\\'))");
    }

    if let Some(status) = filters.status.as_deref() {
        query.push(" AND ix.status = ");
        query.push_bind(status);
    }

    if let Some(source) = filters.source.as_deref() {
        query.push(" AND ix.source_key = ");
        query.push_bind(source);
    }

    if let Some(bbox) = filters.bbox {
        query.push(" AND NOT ");
        query.push(approximate_clause("IXP", "ix.id"));
        query.push(" AND NOT (ix.location IS NULL AND ");
        query.push(approximate_clause("CITY", "c.id"));
        query.push(")");
        query.push(
            " AND COALESCE(ix.location, c.location) IS NOT NULL
              AND ST_Intersects(COALESCE(ix.location, c.location)::geometry, ST_MakeEnvelope(",
        );
        query.push_bind(bbox.min_lon);
        query.push(", ");
        query.push_bind(bbox.min_lat);
        query.push(", ");
        query.push_bind(bbox.max_lon);
        query.push(", ");
        query.push_bind(bbox.max_lat);
        query.push(", 4326))");
    }

    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND (ix.name ILIKE ");
        query.push_bind(pattern.clone());
        query.push(
            " ESCAPE '\\' OR COALESCE(c.name, CASE WHEN ix.city_id IS NULL THEN ix.city_name ELSE '' END) ILIKE ",
        );
        query.push_bind(pattern);
        query.push(" ESCAPE '\\')");
    }
}

/// Lists gated active IXPs with city-derived locations only while the city is
/// active and its source is gated, plus gated active member aggregates.
///
/// `operator_name` in each row is the IXP's direct owner through the gated
/// operator lateral. The `operator` filter matches that direct owner OR any
/// gated active member operator through `network_ixp_members`, so filtering
/// by a member operator can return an IXP whose displayed direct owner is
/// different or absent.
pub async fn list_ixps(
    pool: &PgPool,
    filters: &IxpFilters,
    page: Pagination,
) -> Result<Page<NetworkIxpSummary>, ApiError> {
    list_ixps_page(pool, filters, page, true).await
}

async fn list_ixps_page(
    pool: &PgPool,
    filters: &IxpFilters,
    page: Pagination,
    include_count: bool,
) -> Result<Page<NetworkIxpSummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(ixp_select_columns());
    query.push(" ");
    query.push(ixp_from_sql());
    push_ixp_filters(&mut query, filters);
    query.push(" ORDER BY ix.name ASC, ix.id ASC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<IxpRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "network IXP list",
                "network IXP list failed",
                "network IXPs unavailable",
                error,
            )
        })?;

    let total = if include_count {
        let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) ");
        count.push(ixp_from_sql());
        push_ixp_filters(&mut count, filters);
        count
            .build_query_scalar::<i64>()
            .fetch_one(pool)
            .await
            .map_err(|error| {
                query_error(
                    "network IXP count",
                    "network IXP count failed",
                    "network IXPs unavailable",
                    error,
                )
            })?
    } else {
        0
    };

    Ok(Page {
        items: rows.into_iter().map(NetworkIxpSummary::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

const OPERATOR_FROM: &str = "\
    FROM network_operators op
    JOIN source_catalog sc ON sc.key = op.source_key
     AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))";

fn operator_select_sql() -> String {
    let facility_visible = visible_clause("FACILITY", "f.id");
    let ixp_visible = visible_clause("IXP", "ix.id");
    let f_operator_resolved = resolved_target_sql("OPERATOR", "f.operator_id");
    let fo_operator_resolved = resolved_target_sql("OPERATOR", "fo.operator_id");
    let ix_operator_resolved = resolved_target_sql("OPERATOR", "ix.operator_id");
    let m_operator_resolved = resolved_target_sql("OPERATOR", "m.operator_id");
    let member_ixp_resolved = resolved_target_sql("IXP", "m.ixp_id");
    format!(
        "\
    SELECT op.id, op.name, op.asn, op.operator_type,
           op.country_code::text AS country_code,
           op.info_traffic, op.info_scope, op.info_types,
           op.info_prefixes4, op.info_prefixes6, op.source_key,
           (SELECT count(DISTINCT f.id)
            FROM network_facilities f
            JOIN source_catalog fsc ON fsc.key = f.source_key
             AND fsc.enabled AND fsc.license_status = 'approved' AND (NOT fsc.consent_required OR (fsc.consent_reference IS NOT NULL AND btrim(fsc.consent_reference) <> '' AND fsc.consent_date IS NOT NULL))
            WHERE f.active AND {facility_visible} AND (
                {f_operator_resolved} = op.id
                OR EXISTS (
                    SELECT 1 FROM network_facility_operators fo
                    JOIN source_catalog fosc ON fosc.key = fo.source_key
                     AND fosc.enabled AND fosc.license_status = 'approved' AND (NOT fosc.consent_required OR (fosc.consent_reference IS NOT NULL AND btrim(fosc.consent_reference) <> '' AND fosc.consent_date IS NOT NULL))
                    WHERE fo.facility_id = f.id
                      AND {fo_operator_resolved} = op.id AND fo.active
                )
            )) AS facility_count,
           (SELECT count(DISTINCT ix.id)
            FROM network_ixps ix
            JOIN source_catalog isc ON isc.key = ix.source_key
             AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
            WHERE ix.active AND {ixp_visible} AND (
                {ix_operator_resolved} = op.id
                OR EXISTS (
                    SELECT 1 FROM network_ixp_members m
                    JOIN source_catalog msc ON msc.key = m.source_key
                     AND msc.enabled AND msc.license_status = 'approved' AND (NOT msc.consent_required OR (msc.consent_reference IS NOT NULL AND btrim(msc.consent_reference) <> '' AND msc.consent_date IS NOT NULL))
                    WHERE {member_ixp_resolved} = ix.id
                      AND {m_operator_resolved} = op.id AND m.active
                )
            )) AS ixp_count,
           (SELECT COALESCE(SUM(m.declared_speed_mbps), 0)::bigint
            FROM network_ixp_members m
            JOIN source_catalog msc ON msc.key = m.source_key
             AND msc.enabled AND msc.license_status = 'approved' AND (NOT msc.consent_required OR (msc.consent_reference IS NOT NULL AND btrim(msc.consent_reference) <> '' AND msc.consent_date IS NOT NULL))
            JOIN network_ixps ix ON ix.id = {member_ixp_resolved} AND ix.active
             AND {ixp_visible}
            JOIN source_catalog isc ON isc.key = ix.source_key
             AND isc.enabled AND isc.license_status = 'approved' AND (NOT isc.consent_required OR (isc.consent_reference IS NOT NULL AND btrim(isc.consent_reference) <> '' AND isc.consent_date IS NOT NULL))
            WHERE {m_operator_resolved} = op.id AND m.active) AS declared_ixp_speed_mbps
    FROM network_operators op
    JOIN source_catalog sc ON sc.key = op.source_key
     AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))",
        facility_visible = facility_visible,
        ixp_visible = ixp_visible,
        f_operator_resolved = f_operator_resolved,
        fo_operator_resolved = fo_operator_resolved,
        ix_operator_resolved = ix_operator_resolved,
        m_operator_resolved = m_operator_resolved,
        member_ixp_resolved = member_ixp_resolved,
    )
}

#[derive(Debug, sqlx::FromRow)]
struct OperatorRow {
    id: i64,
    name: String,
    asn: Option<i64>,
    operator_type: String,
    country_code: Option<String>,
    info_traffic: Option<String>,
    info_scope: Option<String>,
    info_types: Vec<String>,
    info_prefixes4: Option<i32>,
    info_prefixes6: Option<i32>,
    facility_count: i64,
    ixp_count: i64,
    declared_ixp_speed_mbps: i64,
    source_key: String,
}

impl From<OperatorRow> for NetworkOperatorSummary {
    fn from(row: OperatorRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            asn: row.asn,
            operator_type: row.operator_type,
            country_code: row.country_code,
            info_traffic: row.info_traffic,
            info_scope: row.info_scope,
            info_types: row.info_types,
            info_prefixes4: row.info_prefixes4,
            info_prefixes6: row.info_prefixes6,
            facility_count: row.facility_count,
            ixp_count: row.ixp_count,
            declared_ixp_speed_mbps: row.declared_ixp_speed_mbps,
            source_key: row.source_key,
        }
    }
}

fn push_operator_filters(query: &mut QueryBuilder<Postgres>, filters: &OperatorFilters) {
    query.push(" WHERE op.active AND ");
    query.push(visible_clause("OPERATOR", "op.id"));

    if let Some(country) = filters.country.as_deref() {
        query.push(" AND op.country_code::text = ");
        query.push_bind(country);
    }

    if let Some(city_id) = filters.city_id {
        let linked = city_operator_linked_sql();
        query.push(
            " AND EXISTS (SELECT 1 FROM network_cities c
            JOIN source_catalog csc ON csc.key = c.source_key
             AND csc.enabled AND csc.license_status = 'approved' AND (NOT csc.consent_required OR (csc.consent_reference IS NOT NULL AND btrim(csc.consent_reference) <> '' AND csc.consent_date IS NOT NULL))
            WHERE c.id = ",
        );
        query.push_bind(city_id);
        query.push(format!(
            " AND c.active AND {} AND {linked})",
            visible_clause("CITY", "c.id")
        ));
    }

    if let Some(operator_type) = filters.operator_type.as_deref() {
        query.push(" AND op.operator_type = ");
        query.push_bind(operator_type);
    }

    if let Some(traffic_class) = filters.traffic_class.as_deref() {
        query.push(" AND op.info_traffic = ");
        query.push_bind(traffic_class);
    }

    if let Some(scope) = filters.scope.as_deref() {
        query.push(" AND op.info_scope = ");
        query.push_bind(scope);
    }

    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND op.normalized_name ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\'");
    }
}

/// Lists gated active operators with gated facility/IXP presence counters and
/// declared member capacity sums.
pub async fn list_operators(
    pool: &PgPool,
    filters: &OperatorFilters,
    page: Pagination,
) -> Result<Page<NetworkOperatorSummary>, ApiError> {
    list_operators_page(pool, filters, page, true).await
}

async fn list_operators_page(
    pool: &PgPool,
    filters: &OperatorFilters,
    page: Pagination,
    include_count: bool,
) -> Result<Page<NetworkOperatorSummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(operator_select_sql());
    push_operator_filters(&mut query, filters);
    query.push(" ORDER BY op.name ASC, op.id ASC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<OperatorRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "network operator list",
                "network operator list failed",
                "network operators unavailable",
                error,
            )
        })?;

    let total = if include_count {
        let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) ");
        count.push(OPERATOR_FROM);
        push_operator_filters(&mut count, filters);
        count
            .build_query_scalar::<i64>()
            .fetch_one(pool)
            .await
            .map_err(|error| {
                query_error(
                    "network operator count",
                    "network operator count failed",
                    "network operators unavailable",
                    error,
                )
            })?
    } else {
        0
    };

    Ok(Page {
        items: rows.into_iter().map(NetworkOperatorSummary::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Full gated city detail with at most 20 boundaries and 50 items per child
/// list, each sorted `name ASC, id ASC`.
pub async fn get_city_detail(
    pool: &PgPool,
    id: i64,
) -> Result<Option<NetworkCityDetail>, ApiError> {
    let Some(id) = resolve_public_id(pool, "CITY", id).await? else {
        return Ok(None);
    };
    let Some(city) = get_city(pool, id).await? else {
        return Ok(None);
    };

    let boundaries = city_boundaries(pool, id).await?;
    let facility_filters = FacilityFilters {
        city_id: Some(id),
        ..FacilityFilters::default()
    };
    let facilities = list_facilities_page(
        pool,
        &facility_filters,
        Pagination {
            limit: 50,
            offset: 0,
        },
        false,
    )
    .await?
    .items;
    let ixp_filters = IxpFilters {
        city_id: Some(id),
        ..IxpFilters::default()
    };
    let ixps = list_ixps_page(
        pool,
        &ixp_filters,
        Pagination {
            limit: 50,
            offset: 0,
        },
        false,
    )
    .await?
    .items;
    let operator_filters = OperatorFilters {
        city_id: Some(id),
        ..OperatorFilters::default()
    };
    let operators = list_operators_page(
        pool,
        &operator_filters,
        Pagination {
            limit: 50,
            offset: 0,
        },
        false,
    )
    .await?
    .items;

    let sources = city.sources.clone();
    Ok(Some(NetworkCityDetail {
        city,
        boundaries,
        facilities,
        ixps,
        operators,
        sources,
    }))
}
