//! Wave 7 gated read queries for network routes, landing points and direct
//! city connectivity.
//!
//! Every parent and related table joins `source_catalog sc ON sc.key =
//! t.source_key AND sc.enabled AND sc.license_status = 'approved'`. Disabled,
//! pending or rejected sources therefore contribute no rows, no child counters
//! and no coordinates (including bbox and landing-derived connectivity).
//! No raw payloads, contacts, e-mail addresses, phone numbers, notes, IP
//! addresses or consent references are ever selected.

use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use super::network_curation::{
    approximate_clause, resolve_public_id, resolved_target_sql, visible_clause,
};
use super::{like_pattern, query_error};
use crate::db::stations::{Bbox, Pagination};
use crate::error::ApiError;
use crate::models::{
    CityConnectivityResponse, CityRouteConnection, NetworkLandingPointSummary, NetworkRouteDetail,
    NetworkRouteSegmentSummary, NetworkRouteSummary, Page, RouteAttribution,
};

/// Accepted `route_type` values for `GET /api/infra/v1/network/routes`.
pub const ROUTE_TYPE_VALUES: &str = "TERRESTRIAL_FIBER, SUBMARINE_CABLE";
/// Accepted `status` values for route and landing filters.
pub const ROUTE_STATUS_VALUES: &str =
    "ACTIVE, PLANNED, UNDER_CONSTRUCTION, DECOMMISSIONED, UNKNOWN";
/// Accepted `scope` values for `GET /api/infra/v1/network/landings`.
pub const LANDING_SCOPE_VALUES: &str = "EUROPE, EXTERNAL, ALL";
/// Accepted `status` values for landing point filters.
pub const LANDING_STATUS_VALUES: &str =
    "ACTIVE, PLANNED, UNDER_CONSTRUCTION, DECOMMISSIONED, UNKNOWN";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteType {
    TerrestrialFiber,
    SubmarineCable,
}

impl RouteType {
    pub const VALUES: &'static str = ROUTE_TYPE_VALUES;

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Option<Self> {
        match value.trim().to_ascii_uppercase().as_str() {
            "TERRESTRIAL_FIBER" => Some(Self::TerrestrialFiber),
            "SUBMARINE_CABLE" => Some(Self::SubmarineCable),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TerrestrialFiber => "TERRESTRIAL_FIBER",
            Self::SubmarineCable => "SUBMARINE_CABLE",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteStatus {
    Active,
    Planned,
    UnderConstruction,
    Decommissioned,
    Unknown,
}

impl RouteStatus {
    pub const VALUES: &'static str = ROUTE_STATUS_VALUES;

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Option<Self> {
        match value.trim().to_ascii_uppercase().as_str() {
            "ACTIVE" => Some(Self::Active),
            "PLANNED" => Some(Self::Planned),
            "UNDER_CONSTRUCTION" => Some(Self::UnderConstruction),
            "DECOMMISSIONED" => Some(Self::Decommissioned),
            "UNKNOWN" => Some(Self::Unknown),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "ACTIVE",
            Self::Planned => "PLANNED",
            Self::UnderConstruction => "UNDER_CONSTRUCTION",
            Self::Decommissioned => "DECOMMISSIONED",
            Self::Unknown => "UNKNOWN",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LandingScope {
    #[default]
    Europe,
    External,
    All,
}

impl LandingScope {
    pub const VALUES: &'static str = LANDING_SCOPE_VALUES;

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Option<Self> {
        match value.trim().to_ascii_uppercase().as_str() {
            "EUROPE" => Some(Self::Europe),
            "EXTERNAL" => Some(Self::External),
            "ALL" => Some(Self::All),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Europe => "EUROPE",
            Self::External => "EXTERNAL",
            Self::All => "ALL",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct RouteFilters {
    pub country: Option<String>,
    pub route_type: Option<String>,
    pub status: Option<String>,
    pub owner: Option<String>,
    pub cross_border: Option<bool>,
    pub year: Option<i16>,
    pub source: Option<String>,
    pub bbox: Option<Bbox>,
    pub q: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct LandingFilters {
    pub scope: LandingScope,
    pub country: Option<String>,
    pub external_country: Option<String>,
    pub city_id: Option<i64>,
    pub status: Option<String>,
    pub source: Option<String>,
    pub bbox: Option<Bbox>,
    pub q: Option<String>,
}

fn route_select_sql() -> String {
    format!(
        r#"
    SELECT r.id, r.source_key, r.external_id, r.name, r.route_type, r.status,
           r.cross_border, COALESCE(r.owners, ARRAY[]::text[]) AS owners,
           r.length_km::float8 AS length_km,
           r.capacity_gbps::float8 AS capacity_gbps,
           r.fiber_pairs, r.rfs_year, r.confidence,
           EXISTS (
               SELECT 1 FROM network_route_segments hs
               JOIN source_catalog hssc ON hssc.key = hs.source_key
                AND hssc.enabled AND hssc.license_status = 'approved' AND (NOT hssc.consent_required OR (hssc.consent_reference IS NOT NULL AND btrim(hssc.consent_reference) <> '' AND hssc.consent_date IS NOT NULL))
               WHERE hs.route_id = r.id AND hs.active AND hs.is_approximate
           ) AS has_approximate_segments,
           (SELECT count(*) FROM network_route_segments cs
            JOIN source_catalog cssc ON cssc.key = cs.source_key
             AND cssc.enabled AND cssc.license_status = 'approved' AND (NOT cssc.consent_required OR (cssc.consent_reference IS NOT NULL AND btrim(cssc.consent_reference) <> '' AND cssc.consent_date IS NOT NULL))
            WHERE cs.route_id = r.id AND cs.active) AS segment_count,
           (SELECT count(*) FROM network_route_landings rl
            JOIN source_catalog rlsc ON rlsc.key = rl.source_key
             AND rlsc.enabled AND rlsc.license_status = 'approved' AND (NOT rlsc.consent_required OR (rlsc.consent_reference IS NOT NULL AND btrim(rlsc.consent_reference) <> '' AND rlsc.consent_date IS NOT NULL))
            JOIN network_landing_points lp
              ON lp.id = {landing_resolved} AND lp.active
            JOIN source_catalog lpsc ON lpsc.key = lp.source_key
             AND lpsc.enabled AND lpsc.license_status = 'approved' AND (NOT lpsc.consent_required OR (lpsc.consent_reference IS NOT NULL AND btrim(lpsc.consent_reference) <> '' AND lpsc.consent_date IS NOT NULL))
            WHERE rl.route_id = r.id AND rl.active AND {landing_visible}) AS landing_count,
           r.active"#,
        landing_resolved = resolved_target_sql("LANDING", "rl.landing_id"),
        landing_visible = visible_clause("LANDING", "lp.id"),
    )
}

const ROUTE_FROM: &str = "\
    FROM network_routes r
    JOIN source_catalog sc ON sc.key = r.source_key
     AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))";

fn push_route_filters(query: &mut QueryBuilder<Postgres>, filters: &RouteFilters) {
    query.push(" WHERE r.active AND ");
    query.push(visible_clause("ROUTE", "r.id"));

    if let Some(country) = filters.country.as_deref() {
        query.push(
            " AND (
                EXISTS (
                    SELECT 1 FROM network_route_segments fs
                    JOIN source_catalog fssc ON fssc.key = fs.source_key
                     AND fssc.enabled AND fssc.license_status = 'approved' AND (NOT fssc.consent_required OR (fssc.consent_reference IS NOT NULL AND btrim(fssc.consent_reference) <> '' AND fssc.consent_date IS NOT NULL))
                    WHERE fs.route_id = r.id AND fs.active
                      AND (fs.from_country_code::text = ",
        );
        query.push_bind(country.to_string());
        query.push(" OR fs.to_country_code::text = ");
        query.push_bind(country.to_string());
        query.push(format!(
            ")
                )
                OR EXISTS (
                    SELECT 1 FROM network_route_landings frl
                    JOIN source_catalog frlsc ON frlsc.key = frl.source_key
                     AND frlsc.enabled AND frlsc.license_status = 'approved' AND (NOT frlsc.consent_required OR (frlsc.consent_reference IS NOT NULL AND btrim(frlsc.consent_reference) <> '' AND frlsc.consent_date IS NOT NULL))
                    JOIN network_landing_points flp
                      ON flp.id = {flp_resolved} AND flp.active
                    JOIN source_catalog flpsc ON flpsc.key = flp.source_key
                     AND flpsc.enabled AND flpsc.license_status = 'approved' AND (NOT flpsc.consent_required OR (flpsc.consent_reference IS NOT NULL AND btrim(flpsc.consent_reference) <> '' AND flpsc.consent_date IS NOT NULL))
                    WHERE frl.route_id = r.id AND frl.active
                      AND {flp_visible}
                      AND flp.country_code::text = ",
            flp_resolved = resolved_target_sql("LANDING", "frl.landing_id"),
            flp_visible = visible_clause("LANDING", "flp.id"),
        ));
        query.push_bind(country.to_string());
        query.push(
            ")
            )",
        );
    }

    if let Some(route_type) = filters.route_type.as_deref() {
        query.push(" AND r.route_type = ");
        query.push_bind(route_type);
    }

    if let Some(status) = filters.status.as_deref() {
        query.push(" AND r.status = ");
        query.push_bind(status);
    }

    if let Some(owner) = filters.owner.as_deref() {
        query.push(" AND EXISTS (SELECT 1 FROM unnest(r.owners) AS o WHERE o ILIKE ");
        query.push_bind(like_pattern(owner));
        query.push(" ESCAPE '\\')");
    }

    if let Some(cross_border) = filters.cross_border {
        query.push(" AND r.cross_border = ");
        query.push_bind(cross_border);
    }

    if let Some(year) = filters.year {
        query.push(" AND r.rfs_year = ");
        query.push_bind(year);
    }

    if let Some(source) = filters.source.as_deref() {
        query.push(" AND r.source_key = ");
        query.push_bind(source);
    }

    if let Some(bbox) = filters.bbox {
        query.push(
            " AND EXISTS (
                SELECT 1 FROM network_route_segments bs
                JOIN source_catalog bssc ON bssc.key = bs.source_key
                 AND bssc.enabled AND bssc.license_status = 'approved' AND (NOT bssc.consent_required OR (bssc.consent_reference IS NOT NULL AND btrim(bssc.consent_reference) <> '' AND bssc.consent_date IS NOT NULL))
                WHERE bs.route_id = r.id AND bs.active
                  AND ST_Intersects(bs.geom, ST_MakeEnvelope(",
        );
        query.push_bind(bbox.min_lon);
        query.push(", ");
        query.push_bind(bbox.min_lat);
        query.push(", ");
        query.push_bind(bbox.max_lon);
        query.push(", ");
        query.push_bind(bbox.max_lat);
        query.push(", 4326)))");
    }

    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND r.normalized_name ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\'");
    }
}

#[derive(Debug, sqlx::FromRow)]
struct RouteRow {
    id: i64,
    source_key: String,
    external_id: String,
    name: String,
    route_type: String,
    status: String,
    cross_border: bool,
    owners: Vec<String>,
    length_km: Option<f64>,
    capacity_gbps: Option<f64>,
    fiber_pairs: Option<i16>,
    rfs_year: Option<i16>,
    confidence: String,
    has_approximate_segments: bool,
    segment_count: i64,
    landing_count: i64,
    active: bool,
}

impl From<RouteRow> for NetworkRouteSummary {
    fn from(row: RouteRow) -> Self {
        Self {
            id: row.id,
            source_key: row.source_key,
            external_id: row.external_id,
            name: row.name,
            route_type: row.route_type,
            status: row.status,
            cross_border: row.cross_border,
            owners: row.owners,
            length_km: row.length_km,
            capacity_gbps: row.capacity_gbps,
            fiber_pairs: row.fiber_pairs,
            rfs_year: row.rfs_year,
            confidence: row.confidence,
            has_approximate_segments: row.has_approximate_segments,
            segment_count: row.segment_count,
            landing_count: row.landing_count,
            active: row.active,
        }
    }
}

fn route_error(context: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        "network route query failed",
        "network routes unavailable",
        error,
    )
}

/// Lists gated active routes sorted `normalized_name ASC, id ASC` with gated
/// segment/landing counters.
pub async fn list_routes(
    pool: &PgPool,
    filters: &RouteFilters,
    page: Pagination,
) -> Result<Page<NetworkRouteSummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(route_select_sql());
    query.push(" ");
    query.push(ROUTE_FROM);
    push_route_filters(&mut query, filters);
    query.push(" ORDER BY r.normalized_name ASC, r.id ASC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<RouteRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| route_error("network route list", error))?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) ");
    count.push(ROUTE_FROM);
    push_route_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| route_error("network route count", error))?;

    Ok(Page {
        items: rows.into_iter().map(NetworkRouteSummary::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

async fn get_route_summary(
    pool: &PgPool,
    id: i64,
) -> Result<Option<NetworkRouteSummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(route_select_sql());
    query.push(" ");
    query.push(ROUTE_FROM);
    query.push(" WHERE r.active AND ");
    query.push(visible_clause("ROUTE", "r.id"));
    query.push(" AND r.id = ");
    query.push_bind(id);

    let row = query
        .build_query_as::<RouteRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| route_error("network route detail", error))?;
    Ok(row.map(NetworkRouteSummary::from))
}

fn route_segments_sql() -> String {
    let approx = approximate_clause("ROUTE", "s.route_id");
    let city_vis = visible_clause("CITY", "c.id");
    let landing_vis = visible_clause("LANDING", "lp.id");
    format!(
        "SELECT s.id, s.external_id,
                fc.id AS from_city_id,
                fc.name AS from_city_name,
                tc.id AS to_city_id,
                tc.name AS to_city_name,
                flp.id AS from_landing_id,
                flp.name AS from_landing_name,
                tlp.id AS to_landing_id,
                tlp.name AS to_landing_name,
                s.from_country_code::text AS from_country_code,
                s.to_country_code::text AS to_country_code,
                s.geometry_kind, s.is_approximate, s.confidence,
                CASE WHEN {approx} THEN 'null'::json
                     ELSE ST_AsGeoJSON(s.geom, 5)::json END AS geometry
         FROM network_route_segments s
         JOIN source_catalog ssc ON ssc.key = s.source_key
          AND ssc.enabled AND ssc.license_status = 'approved' AND (NOT ssc.consent_required OR (ssc.consent_reference IS NOT NULL AND btrim(ssc.consent_reference) <> '' AND ssc.consent_date IS NOT NULL))
         LEFT JOIN LATERAL (
             SELECT c.id, c.name FROM network_cities c
             JOIN source_catalog csc ON csc.key = c.source_key
              AND csc.enabled AND csc.license_status = 'approved' AND (NOT csc.consent_required OR (csc.consent_reference IS NOT NULL AND btrim(csc.consent_reference) <> '' AND csc.consent_date IS NOT NULL))
             WHERE c.id = {from_city_resolved} AND c.active
               AND {city_vis}
             LIMIT 1
         ) fc ON true
         LEFT JOIN LATERAL (
             SELECT c.id, c.name FROM network_cities c
             JOIN source_catalog csc ON csc.key = c.source_key
              AND csc.enabled AND csc.license_status = 'approved' AND (NOT csc.consent_required OR (csc.consent_reference IS NOT NULL AND btrim(csc.consent_reference) <> '' AND csc.consent_date IS NOT NULL))
             WHERE c.id = {to_city_resolved} AND c.active
               AND {city_vis}
             LIMIT 1
         ) tc ON true
         LEFT JOIN LATERAL (
             SELECT lp.id, lp.name FROM network_landing_points lp
             JOIN source_catalog lpsc ON lpsc.key = lp.source_key
              AND lpsc.enabled AND lpsc.license_status = 'approved' AND (NOT lpsc.consent_required OR (lpsc.consent_reference IS NOT NULL AND btrim(lpsc.consent_reference) <> '' AND lpsc.consent_date IS NOT NULL))
             WHERE lp.id = {from_landing_resolved} AND lp.active
               AND {landing_vis}
             LIMIT 1
         ) flp ON true
         LEFT JOIN LATERAL (
             SELECT lp.id, lp.name FROM network_landing_points lp
             JOIN source_catalog lpsc ON lpsc.key = lp.source_key
              AND lpsc.enabled AND lpsc.license_status = 'approved' AND (NOT lpsc.consent_required OR (lpsc.consent_reference IS NOT NULL AND btrim(lpsc.consent_reference) <> '' AND lpsc.consent_date IS NOT NULL))
             WHERE lp.id = {to_landing_resolved} AND lp.active
               AND {landing_vis}
             LIMIT 1
         ) tlp ON true
         WHERE s.route_id = $1 AND s.active
         ORDER BY s.id ASC
         LIMIT 100",
        from_city_resolved = resolved_target_sql("CITY", "s.from_city_id"),
        to_city_resolved = resolved_target_sql("CITY", "s.to_city_id"),
        from_landing_resolved = resolved_target_sql("LANDING", "s.from_landing_id"),
        to_landing_resolved = resolved_target_sql("LANDING", "s.to_landing_id"),
        city_vis = city_vis,
        landing_vis = landing_vis,
    )
}

#[derive(Debug, sqlx::FromRow)]
struct SegmentRow {
    id: i64,
    external_id: Option<String>,
    from_city_id: Option<i64>,
    from_city_name: Option<String>,
    to_city_id: Option<i64>,
    to_city_name: Option<String>,
    from_landing_id: Option<i64>,
    from_landing_name: Option<String>,
    to_landing_id: Option<i64>,
    to_landing_name: Option<String>,
    from_country_code: Option<String>,
    to_country_code: Option<String>,
    geometry_kind: String,
    is_approximate: bool,
    confidence: String,
    geometry: serde_json::Value,
}

impl From<SegmentRow> for NetworkRouteSegmentSummary {
    fn from(row: SegmentRow) -> Self {
        Self {
            id: row.id,
            external_id: row.external_id,
            from_city_id: row.from_city_id,
            from_city_name: row.from_city_name,
            to_city_id: row.to_city_id,
            to_city_name: row.to_city_name,
            from_landing_id: row.from_landing_id,
            from_landing_name: row.from_landing_name,
            to_landing_id: row.to_landing_id,
            to_landing_name: row.to_landing_name,
            from_country_code: row.from_country_code,
            to_country_code: row.to_country_code,
            geometry_kind: row.geometry_kind,
            is_approximate: row.is_approximate,
            confidence: row.confidence,
            geometry: row.geometry,
        }
    }
}

async fn route_segments(
    pool: &PgPool,
    route_id: i64,
) -> Result<Vec<NetworkRouteSegmentSummary>, ApiError> {
    let rows = sqlx::query_as::<_, SegmentRow>(sqlx::AssertSqlSafe(route_segments_sql()))
        .bind(route_id)
        .fetch_all(pool)
        .await
        .map_err(|error| route_error("network route segments", error))?;
    Ok(rows
        .into_iter()
        .map(NetworkRouteSegmentSummary::from)
        .collect())
}

fn landing_from_sql() -> String {
    let city_resolved = resolved_target_sql("CITY", "lp.city_id");
    let city_vis = visible_clause("CITY", "c.id");
    format!(
        " FROM network_landing_points lp
         JOIN source_catalog sc ON sc.key = lp.source_key
          AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
         LEFT JOIN LATERAL (
             SELECT c.id, c.name FROM network_cities c
             JOIN source_catalog csc ON csc.key = c.source_key
              AND csc.enabled AND csc.license_status = 'approved' AND (NOT csc.consent_required OR (csc.consent_reference IS NOT NULL AND btrim(csc.consent_reference) <> '' AND csc.consent_date IS NOT NULL))
             WHERE c.id = {city_resolved} AND c.active
               AND {city_vis}
             LIMIT 1
         ) c ON true",
        city_resolved = city_resolved,
        city_vis = city_vis,
    )
}

fn landing_select_sql() -> String {
    let approx = approximate_clause("LANDING", "lp.id");
    format!(
        "SELECT lp.id, lp.name, lp.scope,
                CASE WHEN lp.city_id IS NULL THEN NULL ELSE c.id END AS city_id,
                COALESCE(c.name, CASE WHEN lp.city_id IS NULL THEN lp.city_name ELSE NULL END) AS city_name,
                lp.country_code::text AS country_code,
                lp.external_country_code::text AS external_country_code,
                lp.external_country_name,
                CASE WHEN {approx} THEN
                    CASE WHEN lp.city_id IS NOT NULL
                              OR (lp.city_name IS NOT NULL AND btrim(lp.city_name) <> '')
                         THEN 'CITY' ELSE 'UNKNOWN' END
                    ELSE lp.location_precision END AS location_precision,
                lp.status,
                CASE WHEN {approx} THEN NULL::float8
                     ELSE ST_Y(lp.location::geometry)::float8 END AS lat,
                CASE WHEN {approx} THEN NULL::float8
                     ELSE ST_X(lp.location::geometry)::float8 END AS lon,
                lp.source_key {}",
        landing_from_sql(),
        approx = approx,
    )
}

#[derive(Debug, sqlx::FromRow)]
struct LandingRow {
    id: i64,
    name: String,
    scope: String,
    city_id: Option<i64>,
    city_name: Option<String>,
    country_code: Option<String>,
    external_country_code: Option<String>,
    external_country_name: Option<String>,
    location_precision: String,
    status: String,
    lat: Option<f64>,
    lon: Option<f64>,
    source_key: String,
}

impl From<LandingRow> for NetworkLandingPointSummary {
    fn from(row: LandingRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            scope: row.scope,
            city_id: row.city_id,
            city_name: row.city_name,
            country_code: row.country_code,
            external_country_code: row.external_country_code,
            external_country_name: row.external_country_name,
            location_precision: row.location_precision,
            status: row.status,
            lat: row.lat,
            lon: row.lon,
            source_key: row.source_key,
        }
    }
}

fn landing_error(context: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        "network landing query failed",
        "network landing points unavailable",
        error,
    )
}

fn push_landing_filters(query: &mut QueryBuilder<Postgres>, filters: &LandingFilters) {
    query.push(" WHERE lp.active AND ");
    query.push(visible_clause("LANDING", "lp.id"));

    match filters.scope {
        LandingScope::Europe => {
            query.push(" AND lp.scope = 'EUROPE'");
        }
        LandingScope::External => {
            query.push(" AND lp.scope = 'EXTERNAL'");
        }
        LandingScope::All => {}
    }

    if let Some(country) = filters.country.as_deref() {
        query.push(" AND lp.country_code::text = ");
        query.push_bind(country);
    }

    if let Some(external_country) = filters.external_country.as_deref() {
        query.push(" AND lp.external_country_code::text = ");
        query.push_bind(external_country);
    }

    if let Some(city_id) = filters.city_id {
        query.push(" AND c.id = ");
        query.push_bind(city_id);
    }

    if let Some(status) = filters.status.as_deref() {
        query.push(" AND lp.status = ");
        query.push_bind(status);
    }

    if let Some(source) = filters.source.as_deref() {
        query.push(" AND lp.source_key = ");
        query.push_bind(source);
    }

    if let Some(bbox) = filters.bbox {
        query.push(" AND NOT ");
        query.push(approximate_clause("LANDING", "lp.id"));
        query.push(
            " AND lp.location IS NOT NULL AND ST_Intersects(lp.location::geometry, ST_MakeEnvelope(",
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

    if let Some(pattern) = filters
        .q
        .as_deref()
        .map(|value| like_pattern(&value.to_lowercase()))
    {
        query.push(" AND lower(lp.name) ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\'");
    }
}

/// Lists gated active landing points, sorted `name ASC, id ASC`.
pub async fn list_landings(
    pool: &PgPool,
    filters: &LandingFilters,
    page: Pagination,
) -> Result<Page<NetworkLandingPointSummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(landing_select_sql());
    push_landing_filters(&mut query, filters);
    query.push(" ORDER BY lp.name ASC, lp.id ASC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<LandingRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| landing_error("network landing list", error))?;

    let mut count =
        QueryBuilder::<Postgres>::new(format!("SELECT count(*) {}", landing_from_sql()));
    push_landing_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| landing_error("network landing count", error))?;

    Ok(Page {
        items: rows
            .into_iter()
            .map(NetworkLandingPointSummary::from)
            .collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

fn route_landings_sql() -> String {
    let approx = approximate_clause("LANDING", "lp.id");
    let city_resolved = resolved_target_sql("CITY", "lp.city_id");
    let city_vis = visible_clause("CITY", "c.id");
    let landing_vis = visible_clause("LANDING", "lp.id");
    format!(
        "SELECT lp.id, lp.name, lp.scope,
                CASE WHEN lp.city_id IS NULL THEN NULL ELSE c.id END AS city_id,
                COALESCE(c.name, CASE WHEN lp.city_id IS NULL THEN lp.city_name ELSE NULL END) AS city_name,
                lp.country_code::text AS country_code,
                lp.external_country_code::text AS external_country_code,
                lp.external_country_name,
                CASE WHEN {approx} THEN
                    CASE WHEN lp.city_id IS NOT NULL
                              OR (lp.city_name IS NOT NULL AND btrim(lp.city_name) <> '')
                         THEN 'CITY' ELSE 'UNKNOWN' END
                    ELSE lp.location_precision END AS location_precision,
                lp.status,
                CASE WHEN {approx} THEN NULL::float8
                     ELSE ST_Y(lp.location::geometry)::float8 END AS lat,
                CASE WHEN {approx} THEN NULL::float8
                     ELSE ST_X(lp.location::geometry)::float8 END AS lon,
                lp.source_key
         FROM network_route_landings rl
         JOIN source_catalog rlsc ON rlsc.key = rl.source_key
          AND rlsc.enabled AND rlsc.license_status = 'approved' AND (NOT rlsc.consent_required OR (rlsc.consent_reference IS NOT NULL AND btrim(rlsc.consent_reference) <> '' AND rlsc.consent_date IS NOT NULL))
         JOIN network_landing_points lp
           ON lp.id = {landing_resolved} AND lp.active
         JOIN source_catalog sc ON sc.key = lp.source_key
          AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
         LEFT JOIN LATERAL (
             SELECT c.id, c.name FROM network_cities c
             JOIN source_catalog csc ON csc.key = c.source_key
              AND csc.enabled AND csc.license_status = 'approved' AND (NOT csc.consent_required OR (csc.consent_reference IS NOT NULL AND btrim(csc.consent_reference) <> '' AND csc.consent_date IS NOT NULL))
             WHERE c.id = {city_resolved} AND c.active
               AND {city_vis}
             LIMIT 1
         ) c ON true
         WHERE rl.route_id = $1 AND rl.active
           AND {landing_vis}
         ORDER BY lp.name ASC, lp.id ASC
         LIMIT 100",
        city_resolved = city_resolved,
        city_vis = city_vis,
        landing_resolved = resolved_target_sql("LANDING", "rl.landing_id"),
        landing_vis = landing_vis,
    )
}

async fn route_landings(
    pool: &PgPool,
    route_id: i64,
) -> Result<Vec<NetworkLandingPointSummary>, ApiError> {
    let rows = sqlx::query_as::<_, LandingRow>(sqlx::AssertSqlSafe(route_landings_sql()))
        .bind(route_id)
        .fetch_all(pool)
        .await
        .map_err(|error| landing_error("network route landings", error))?;
    Ok(rows
        .into_iter()
        .map(NetworkLandingPointSummary::from)
        .collect())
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

async fn route_attribution(pool: &PgPool, source_key: &str) -> Result<RouteAttribution, ApiError> {
    let row = sqlx::query_as::<_, AttributionRow>(
        "SELECT key AS source_key, license, attribution, terms_url
         FROM source_catalog
         WHERE key = $1 AND enabled AND license_status = 'approved'
           AND (NOT consent_required OR (consent_reference IS NOT NULL
                AND btrim(consent_reference) <> '' AND consent_date IS NOT NULL))
         LIMIT 1",
    )
    .bind(source_key)
    .fetch_optional(pool)
    .await
    .map_err(|error| route_error("network route attribution", error))?;
    Ok(row
        .map(RouteAttribution::from)
        .unwrap_or_else(|| RouteAttribution {
            source_key: source_key.to_string(),
            license: None,
            attribution: None,
            terms_url: None,
        }))
}

/// One gated route detail with at most 100 gated active segments and 100 gated
/// active landing points, or `None` for missing/inactive/gated routes.
pub async fn get_route_detail(
    pool: &PgPool,
    id: i64,
) -> Result<Option<NetworkRouteDetail>, ApiError> {
    let Some(id) = resolve_public_id(pool, "ROUTE", id).await? else {
        return Ok(None);
    };
    let Some(route) = get_route_summary(pool, id).await? else {
        return Ok(None);
    };
    let segments = route_segments(pool, id).await?;
    let landings = route_landings(pool, id).await?;
    let attribution = route_attribution(pool, &route.source_key).await?;
    Ok(Some(NetworkRouteDetail {
        route,
        segments,
        landings,
        attribution,
    }))
}

fn city_connectivity_sql() -> String {
    let city_visible = visible_clause("CITY", "c.id");
    let landing_visible = visible_clause("LANDING", "lp.id");
    format!(
        "\
    SELECT s.id AS segment_id, r.id AS route_id, r.name AS route_name,
           r.route_type, r.status, r.cross_border,
           s.is_approximate, s.geometry_kind, s.confidence,
           s.from_country_code::text AS from_country_code,
           s.to_country_code::text AS to_country_code,
           (
               COALESCE({from_city_resolved} = $1, false)
               OR EXISTS (
                   SELECT 1 FROM network_landing_points sfp
                   JOIN source_catalog sfpsc ON sfpsc.key = sfp.source_key
                    AND sfpsc.enabled AND sfpsc.license_status = 'approved' AND (NOT sfpsc.consent_required OR (sfpsc.consent_reference IS NOT NULL AND btrim(sfpsc.consent_reference) <> '' AND sfpsc.consent_date IS NOT NULL))
                   WHERE sfp.id = {from_landing_self_resolved}
                     AND {from_landing_city_resolved} = $1
                     AND sfp.active AND {from_landing_visible}
               )
           ) AS from_is_self,
           (
               COALESCE({to_city_resolved} = $1, false)
               OR EXISTS (
                   SELECT 1 FROM network_landing_points stp
                   JOIN source_catalog stpsc ON stpsc.key = stp.source_key
                    AND stpsc.enabled AND stpsc.license_status = 'approved' AND (NOT stpsc.consent_required OR (stpsc.consent_reference IS NOT NULL AND btrim(stpsc.consent_reference) <> '' AND stpsc.consent_date IS NOT NULL))
                   WHERE stp.id = {to_landing_self_resolved}
                     AND {to_landing_city_resolved} = $1
                     AND stp.active AND {to_landing_visible}
               )
           ) AS to_is_self,
           fc.id AS from_city_id, fc.name AS from_city_name,
           fc.country_code::text AS from_city_country,
           tc.id AS to_city_id, tc.name AS to_city_name,
           tc.country_code::text AS to_city_country,
           flp.id AS from_landing_id, flp.name AS from_landing_name,
           tlp.id AS to_landing_id, tlp.name AS to_landing_name
    FROM network_route_segments s
    JOIN network_routes r ON r.id = s.route_id AND r.active
    JOIN source_catalog rsc ON rsc.key = r.source_key
     AND rsc.enabled AND rsc.license_status = 'approved' AND (NOT rsc.consent_required OR (rsc.consent_reference IS NOT NULL AND btrim(rsc.consent_reference) <> '' AND rsc.consent_date IS NOT NULL))
    JOIN source_catalog ssc ON ssc.key = s.source_key
     AND ssc.enabled AND ssc.license_status = 'approved' AND (NOT ssc.consent_required OR (ssc.consent_reference IS NOT NULL AND btrim(ssc.consent_reference) <> '' AND ssc.consent_date IS NOT NULL))
    LEFT JOIN LATERAL (
        SELECT c.id, c.name, c.country_code FROM network_cities c
        JOIN source_catalog csc ON csc.key = c.source_key
         AND csc.enabled AND csc.license_status = 'approved' AND (NOT csc.consent_required OR (csc.consent_reference IS NOT NULL AND btrim(csc.consent_reference) <> '' AND csc.consent_date IS NOT NULL))
        WHERE c.id = {from_city_join_resolved} AND c.active
          AND {city_visible}
        LIMIT 1
    ) fc ON true
    LEFT JOIN LATERAL (
        SELECT c.id, c.name, c.country_code FROM network_cities c
        JOIN source_catalog csc ON csc.key = c.source_key
         AND csc.enabled AND csc.license_status = 'approved' AND (NOT csc.consent_required OR (csc.consent_reference IS NOT NULL AND btrim(csc.consent_reference) <> '' AND csc.consent_date IS NOT NULL))
        WHERE c.id = {to_city_join_resolved} AND c.active
          AND {city_visible}
        LIMIT 1
    ) tc ON true
    LEFT JOIN LATERAL (
        SELECT lp.id, lp.name FROM network_landing_points lp
        JOIN source_catalog lpsc ON lpsc.key = lp.source_key
         AND lpsc.enabled AND lpsc.license_status = 'approved' AND (NOT lpsc.consent_required OR (lpsc.consent_reference IS NOT NULL AND btrim(lpsc.consent_reference) <> '' AND lpsc.consent_date IS NOT NULL))
        WHERE lp.id = {from_landing_join_resolved} AND lp.active
          AND {landing_visible}
        LIMIT 1
    ) flp ON true
    LEFT JOIN LATERAL (
        SELECT lp.id, lp.name FROM network_landing_points lp
        JOIN source_catalog lpsc ON lpsc.key = lp.source_key
         AND lpsc.enabled AND lpsc.license_status = 'approved' AND (NOT lpsc.consent_required OR (lpsc.consent_reference IS NOT NULL AND btrim(lpsc.consent_reference) <> '' AND lpsc.consent_date IS NOT NULL))
        WHERE lp.id = {to_landing_join_resolved} AND lp.active
          AND {landing_visible}
        LIMIT 1
    ) tlp ON true
    WHERE s.active
      AND {route_vis}
      AND (
          {from_city_resolved} = $1
          OR {to_city_resolved} = $1
          OR EXISTS (
              SELECT 1 FROM network_landing_points clp1
              JOIN source_catalog clpsc ON clpsc.key = clp1.source_key
               AND clpsc.enabled AND clpsc.license_status = 'approved' AND (NOT clpsc.consent_required OR (clpsc.consent_reference IS NOT NULL AND btrim(clpsc.consent_reference) <> '' AND clpsc.consent_date IS NOT NULL))
              WHERE clp1.id = {from_landing_where_resolved}
                AND {where_from_landing_city_resolved} = $1
                AND clp1.active AND {where_from_landing_visible}
          )
          OR EXISTS (
              SELECT 1 FROM network_landing_points clp2
              JOIN source_catalog clpsc2 ON clpsc2.key = clp2.source_key
               AND clpsc2.enabled AND clpsc2.license_status = 'approved' AND (NOT clpsc2.consent_required OR (clpsc2.consent_reference IS NOT NULL AND btrim(clpsc2.consent_reference) <> '' AND clpsc2.consent_date IS NOT NULL))
              WHERE clp2.id = {to_landing_where_resolved}
                AND {where_to_landing_city_resolved} = $1
                AND clp2.active AND {where_to_landing_visible}
          )
      )
    ORDER BY r.name ASC, r.id ASC, s.id ASC
    LIMIT 200",
        route_vis = visible_clause("ROUTE", "r.id"),
        city_visible = city_visible,
        landing_visible = landing_visible,
        from_city_resolved = resolved_target_sql("CITY", "s.from_city_id"),
        to_city_resolved = resolved_target_sql("CITY", "s.to_city_id"),
        from_city_join_resolved = resolved_target_sql("CITY", "s.from_city_id"),
        to_city_join_resolved = resolved_target_sql("CITY", "s.to_city_id"),
        from_landing_join_resolved = resolved_target_sql("LANDING", "s.from_landing_id"),
        to_landing_join_resolved = resolved_target_sql("LANDING", "s.to_landing_id"),
        from_landing_self_resolved = resolved_target_sql("LANDING", "s.from_landing_id"),
        to_landing_self_resolved = resolved_target_sql("LANDING", "s.to_landing_id"),
        from_landing_where_resolved = resolved_target_sql("LANDING", "s.from_landing_id"),
        to_landing_where_resolved = resolved_target_sql("LANDING", "s.to_landing_id"),
        from_landing_city_resolved = resolved_target_sql("CITY", "sfp.city_id"),
        to_landing_city_resolved = resolved_target_sql("CITY", "stp.city_id"),
        from_landing_visible = visible_clause("LANDING", "sfp.id"),
        to_landing_visible = visible_clause("LANDING", "stp.id"),
        where_from_landing_city_resolved = resolved_target_sql("CITY", "clp1.city_id"),
        where_to_landing_city_resolved = resolved_target_sql("CITY", "clp2.city_id"),
        where_from_landing_visible = visible_clause("LANDING", "clp1.id"),
        where_to_landing_visible = visible_clause("LANDING", "clp2.id"),
    )
}

#[derive(Debug, sqlx::FromRow)]
struct ConnectivityRow {
    segment_id: i64,
    route_id: i64,
    route_name: String,
    route_type: String,
    status: String,
    cross_border: bool,
    is_approximate: bool,
    geometry_kind: Option<String>,
    confidence: String,
    from_country_code: Option<String>,
    to_country_code: Option<String>,
    from_is_self: bool,
    to_is_self: bool,
    from_city_id: Option<i64>,
    from_city_name: Option<String>,
    from_city_country: Option<String>,
    to_city_id: Option<i64>,
    to_city_name: Option<String>,
    to_city_country: Option<String>,
    from_landing_id: Option<i64>,
    from_landing_name: Option<String>,
    to_landing_id: Option<i64>,
    to_landing_name: Option<String>,
}

impl From<ConnectivityRow> for CityRouteConnection {
    fn from(row: ConnectivityRow) -> Self {
        debug_assert!(row.from_is_self || row.to_is_self);
        let other_is_to = row.from_is_self;
        let (
            other_city_id,
            other_city_name,
            other_country_code,
            other_landing_id,
            other_landing_name,
        ) = if other_is_to {
            (
                row.to_city_id,
                row.to_city_name,
                row.to_country_code.or(row.to_city_country),
                row.to_landing_id,
                row.to_landing_name,
            )
        } else {
            (
                row.from_city_id,
                row.from_city_name,
                row.from_country_code.or(row.from_city_country),
                row.from_landing_id,
                row.from_landing_name,
            )
        };
        Self {
            segment_id: row.segment_id,
            route_id: row.route_id,
            route_name: row.route_name,
            route_type: row.route_type,
            status: row.status,
            cross_border: row.cross_border,
            is_approximate: row.is_approximate,
            geometry_kind: row.geometry_kind,
            confidence: row.confidence,
            other_city_id,
            other_city_name,
            other_country_code,
            other_landing_id,
            other_landing_name,
        }
    }
}

/// Direct (not shortest-path) gated route connections for one gated active
/// city, sorted `route_name ASC, route_id ASC, segment_id ASC`, limit 200.
pub async fn city_connectivity(
    pool: &PgPool,
    city_id: i64,
) -> Result<Option<CityConnectivityResponse>, ApiError> {
    let Some(city_id) = resolve_public_id(pool, "CITY", city_id).await? else {
        return Ok(None);
    };
    let city_sql = format!(
        "SELECT c.id FROM network_cities c
         JOIN source_catalog sc ON sc.key = c.source_key
          AND sc.enabled AND sc.license_status = 'approved' AND (NOT sc.consent_required OR (sc.consent_reference IS NOT NULL AND btrim(sc.consent_reference) <> '' AND sc.consent_date IS NOT NULL))
         WHERE c.id = $1 AND c.active AND {}
         LIMIT 1",
        visible_clause("CITY", "c.id")
    );
    let city = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(city_sql))
        .bind(city_id)
        .fetch_optional(pool)
        .await
        .map_err(|error| {
            query_error(
                "network city connectivity city",
                "network city connectivity query failed",
                "network connectivity unavailable",
                error,
            )
        })?;
    if city.is_none() {
        return Ok(None);
    }

    let rows = sqlx::query_as::<_, ConnectivityRow>(sqlx::AssertSqlSafe(city_connectivity_sql()))
        .bind(city_id)
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "network city connectivity",
                "network city connectivity query failed",
                "network connectivity unavailable",
                error,
            )
        })?;

    Ok(Some(CityConnectivityResponse {
        city_id,
        routes: rows.into_iter().map(CityRouteConnection::from).collect(),
    }))
}
