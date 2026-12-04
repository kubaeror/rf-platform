//! Phase C3 aviation read queries.
//!
//! Only rows from enabled, licence-approved sources are visible. OpenAIP stays
//! hidden while its licence is `pending`, and every query excludes soft-deleted
//! rows. External aviation rows never touch the regulatory `stations` tables.

use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use uuid::Uuid;

use super::{like_pattern, query_error};
use crate::db::stations::{Bbox, Pagination};
use crate::error::ApiError;
use crate::models::{Airport, AirportDetail, AirportFrequency, Airspace, Navaid, Page, Runway};

const AIRPORT_COLUMNS: &str = "\
    SELECT a.id, a.source, a.external_id, a.ident, a.icao, a.iata, a.name, \
           a.airport_type, a.municipality, a.iso_region, a.country, \
           a.scheduled_service, a.elevation_m, a.latitude AS lat, \
           a.longitude AS lon, \
           a.license, a.attribution, a.confidence \
    FROM external_airports a \
    JOIN source_catalog sc ON sc.key = a.source \
     AND sc.enabled AND sc.license_status = 'approved' \
    WHERE a.missing_since IS NULL";

const AIRPORT_COUNT: &str = "\
    SELECT count(*) FROM external_airports a \
    JOIN source_catalog sc ON sc.key = a.source \
     AND sc.enabled AND sc.license_status = 'approved' \
    WHERE a.missing_since IS NULL";

const NAVAID_COLUMNS: &str = "\
    SELECT n.id, n.source, n.external_id, n.ident, n.name, n.navaid_type, \
           n.frequency_hz, n.elevation_m, n.latitude AS lat, n.longitude AS lon, \
           n.iso_country, n.associated_airport, n.usage_type, n.power, \
           n.license, n.attribution, n.confidence \
    FROM external_navaids n \
    JOIN source_catalog sc ON sc.key = n.source \
     AND sc.enabled AND sc.license_status = 'approved' \
    WHERE n.missing_since IS NULL";

const NAVAID_COUNT: &str = "\
    SELECT count(*) FROM external_navaids n \
    JOIN source_catalog sc ON sc.key = n.source \
     AND sc.enabled AND sc.license_status = 'approved' \
    WHERE n.missing_since IS NULL";

const AIRSPACE_COLUMNS: &str = "\
    SELECT a.id, a.source, a.external_id, a.name, a.airspace_class, \
           a.airspace_type, a.icao, a.country, a.lower_limit_m, a.upper_limit_m, \
           a.lower_raw, a.upper_raw, a.license, a.attribution, a.confidence \
    FROM external_airspaces a \
    JOIN source_catalog sc ON sc.key = a.source \
     AND sc.enabled AND sc.license_status = 'approved' \
    WHERE a.missing_since IS NULL";

const AIRSPACE_COUNT: &str = "\
    SELECT count(*) FROM external_airspaces a \
    JOIN source_catalog sc ON sc.key = a.source \
     AND sc.enabled AND sc.license_status = 'approved' \
    WHERE a.missing_since IS NULL";

/// Filters for `GET /api/v1/airports`.
#[derive(Debug, Clone, Default)]
pub struct AirportFilters {
    pub q: Option<String>,
    pub icao: Option<String>,
    pub airport_type: Option<String>,
    pub bbox: Option<Bbox>,
}

/// Filters for `GET /api/v1/navaids`.
#[derive(Debug, Clone, Default)]
pub struct NavaidFilters {
    pub q: Option<String>,
    pub ident: Option<String>,
    pub navaid_type: Option<String>,
    pub min_frequency_hz: Option<i64>,
    pub max_frequency_hz: Option<i64>,
    pub bbox: Option<Bbox>,
}

/// Filters for `GET /api/v1/airspaces`.
#[derive(Debug, Clone, Default)]
pub struct AirspaceFilters {
    pub q: Option<String>,
    pub class: Option<String>,
    pub airspace_type: Option<String>,
    pub bbox: Option<Bbox>,
}

#[derive(Debug, sqlx::FromRow)]
struct AirportRow {
    id: Uuid,
    source: String,
    external_id: String,
    ident: Option<String>,
    icao: Option<String>,
    iata: Option<String>,
    name: String,
    airport_type: Option<String>,
    municipality: Option<String>,
    iso_region: Option<String>,
    country: Option<String>,
    scheduled_service: Option<bool>,
    elevation_m: Option<f64>,
    lat: Option<f64>,
    lon: Option<f64>,
    license: Option<String>,
    attribution: Option<String>,
    confidence: String,
}

impl From<AirportRow> for Airport {
    fn from(row: AirportRow) -> Self {
        Self {
            id: row.id,
            source: row.source,
            external_id: row.external_id,
            ident: row.ident,
            icao: row.icao,
            iata: row.iata,
            name: row.name,
            airport_type: row.airport_type,
            municipality: row.municipality,
            iso_region: row.iso_region,
            country: row.country,
            scheduled_service: row.scheduled_service,
            elevation_m: row.elevation_m,
            lat: row.lat,
            lon: row.lon,
            license: row.license,
            attribution: row.attribution,
            confidence: row.confidence,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct RunwayRow {
    id: Uuid,
    external_id: String,
    airport_ident: Option<String>,
    length_m: Option<f64>,
    width_m: Option<f64>,
    surface: Option<String>,
    lighted: Option<bool>,
    closed: Option<bool>,
    le_ident: Option<String>,
    le_lat: Option<f64>,
    le_lon: Option<f64>,
    le_elevation_m: Option<f64>,
    le_heading: Option<f64>,
    he_ident: Option<String>,
    he_lat: Option<f64>,
    he_lon: Option<f64>,
    he_elevation_m: Option<f64>,
    he_heading: Option<f64>,
}

impl From<RunwayRow> for Runway {
    fn from(row: RunwayRow) -> Self {
        Self {
            id: row.id,
            external_id: row.external_id,
            airport_ident: row.airport_ident,
            length_m: row.length_m,
            width_m: row.width_m,
            surface: row.surface,
            lighted: row.lighted,
            closed: row.closed,
            le_ident: row.le_ident,
            le_lat: row.le_lat,
            le_lon: row.le_lon,
            le_elevation_m: row.le_elevation_m,
            le_heading: row.le_heading,
            he_ident: row.he_ident,
            he_lat: row.he_lat,
            he_lon: row.he_lon,
            he_elevation_m: row.he_elevation_m,
            he_heading: row.he_heading,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct AirportFrequencyRow {
    id: Uuid,
    external_id: String,
    airport_ident: Option<String>,
    frequency_type: Option<String>,
    description: Option<String>,
    frequency_hz: i64,
}

impl From<AirportFrequencyRow> for AirportFrequency {
    fn from(row: AirportFrequencyRow) -> Self {
        Self {
            id: row.id,
            external_id: row.external_id,
            airport_ident: row.airport_ident,
            frequency_type: row.frequency_type,
            description: row.description,
            frequency_hz: row.frequency_hz,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct NavaidRow {
    id: Uuid,
    source: String,
    external_id: String,
    ident: Option<String>,
    name: Option<String>,
    navaid_type: Option<String>,
    frequency_hz: i64,
    elevation_m: Option<f64>,
    lat: Option<f64>,
    lon: Option<f64>,
    iso_country: Option<String>,
    associated_airport: Option<String>,
    usage_type: Option<String>,
    power: Option<String>,
    license: Option<String>,
    attribution: Option<String>,
    confidence: String,
}

impl From<NavaidRow> for Navaid {
    fn from(row: NavaidRow) -> Self {
        Self {
            id: row.id,
            source: row.source,
            external_id: row.external_id,
            ident: row.ident,
            name: row.name,
            navaid_type: row.navaid_type,
            frequency_hz: row.frequency_hz,
            elevation_m: row.elevation_m,
            lat: row.lat,
            lon: row.lon,
            iso_country: row.iso_country,
            associated_airport: row.associated_airport,
            usage_type: row.usage_type,
            power: row.power,
            license: row.license,
            attribution: row.attribution,
            confidence: row.confidence,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct AirspaceRow {
    id: Uuid,
    source: String,
    external_id: String,
    name: String,
    airspace_class: Option<String>,
    airspace_type: Option<String>,
    icao: Option<String>,
    country: Option<String>,
    lower_limit_m: Option<f64>,
    upper_limit_m: Option<f64>,
    lower_raw: serde_json::Value,
    upper_raw: serde_json::Value,
    license: Option<String>,
    attribution: Option<String>,
    confidence: String,
}

impl From<AirspaceRow> for Airspace {
    fn from(row: AirspaceRow) -> Self {
        Self {
            id: row.id,
            source: row.source,
            external_id: row.external_id,
            name: row.name,
            airspace_class: row.airspace_class,
            airspace_type: row.airspace_type,
            icao: row.icao,
            country: row.country,
            lower_limit_m: row.lower_limit_m,
            upper_limit_m: row.upper_limit_m,
            lower_raw: row.lower_raw,
            upper_raw: row.upper_raw,
            license: row.license,
            attribution: row.attribution,
            confidence: row.confidence,
        }
    }
}

/// Lists approved airports ordered by name.
pub async fn list_airports(
    pool: &PgPool,
    filters: &AirportFilters,
    page: Pagination,
) -> Result<Page<Airport>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(AIRPORT_COLUMNS);
    push_airport_filters(&mut query, filters);
    query.push(" ORDER BY lower(a.name), a.id LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<AirportRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "airport list",
                "airport list failed",
                "airports unavailable",
                error,
            )
        })?;

    let mut count = QueryBuilder::<Postgres>::new(AIRPORT_COUNT);
    push_airport_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "airport count",
                "airport count failed",
                "airports unavailable",
                error,
            )
        })?;

    Ok(Page {
        items: rows.into_iter().map(Airport::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Fetches one approved airport and its runways/frequencies.
pub async fn get_airport(pool: &PgPool, id: Uuid) -> Result<Option<AirportDetail>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(AIRPORT_COLUMNS);
    query.push(" AND a.id = ");
    query.push_bind(id);

    let airport = query
        .build_query_as::<AirportRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| {
            query_error(
                "airport detail",
                "airport detail failed",
                "airports unavailable",
                error,
            )
        })?;

    let Some(airport) = airport else {
        return Ok(None);
    };

    let runways = sqlx::query_as::<_, RunwayRow>(
        "SELECT id, external_id, airport_ident, length_m, width_m, surface, \
                lighted, closed, le_ident, le_lat, le_lon, le_elevation_m, \
                le_heading, he_ident, he_lat, he_lon, he_elevation_m, he_heading \
         FROM external_runways \
         WHERE source = $1 AND airport_external_id = $2 AND missing_since IS NULL \
         ORDER BY length_m DESC NULLS LAST, external_id",
    )
    .bind(&airport.source)
    .bind(&airport.external_id)
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "airport runways",
            "airport runway list failed",
            "airports unavailable",
            error,
        )
    })?;

    let frequencies = sqlx::query_as::<_, AirportFrequencyRow>(
        "SELECT id, external_id, airport_ident, frequency_type, description, frequency_hz \
         FROM external_airport_frequencies \
         WHERE source = $1 AND airport_external_id = $2 AND missing_since IS NULL \
         ORDER BY frequency_hz, external_id",
    )
    .bind(&airport.source)
    .bind(&airport.external_id)
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "airport frequencies",
            "airport frequency list failed",
            "airports unavailable",
            error,
        )
    })?;

    Ok(Some(AirportDetail {
        airport: airport.into(),
        runways: runways.into_iter().map(Runway::from).collect(),
        frequencies: frequencies
            .into_iter()
            .map(AirportFrequency::from)
            .collect(),
    }))
}

/// Lists approved navaids ordered by ident/name.
pub async fn list_navaids(
    pool: &PgPool,
    filters: &NavaidFilters,
    page: Pagination,
) -> Result<Page<Navaid>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(NAVAID_COLUMNS);
    push_navaid_filters(&mut query, filters);
    query.push(" ORDER BY lower(coalesce(n.ident, n.name, '')), n.id LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<NavaidRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "navaid list",
                "navaid list failed",
                "navaids unavailable",
                error,
            )
        })?;

    let mut count = QueryBuilder::<Postgres>::new(NAVAID_COUNT);
    push_navaid_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "navaid count",
                "navaid count failed",
                "navaids unavailable",
                error,
            )
        })?;

    Ok(Page {
        items: rows.into_iter().map(Navaid::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Lists approved airspaces ordered by name.
pub async fn list_airspaces(
    pool: &PgPool,
    filters: &AirspaceFilters,
    page: Pagination,
) -> Result<Page<Airspace>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(AIRSPACE_COLUMNS);
    push_airspace_filters(&mut query, filters);
    query.push(" ORDER BY lower(a.name), a.id LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<AirspaceRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "airspace list",
                "airspace list failed",
                "airspaces unavailable",
                error,
            )
        })?;

    let mut count = QueryBuilder::<Postgres>::new(AIRSPACE_COUNT);
    push_airspace_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "airspace count",
                "airspace count failed",
                "airspaces unavailable",
                error,
            )
        })?;

    Ok(Page {
        items: rows.into_iter().map(Airspace::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

fn push_airport_filters(query: &mut QueryBuilder<Postgres>, filters: &AirportFilters) {
    if let Some(icao) = &filters.icao {
        query.push(" AND a.icao = ");
        query.push_bind(icao);
    }
    if let Some(airport_type) = &filters.airport_type {
        query.push(" AND a.airport_type = ");
        query.push_bind(airport_type);
    }
    if let Some(bbox) = filters.bbox {
        push_point_bbox(query, "a.location", bbox);
    }
    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND (a.name ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR a.ident ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR a.icao ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR a.iata ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR a.municipality ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\')");
    }
}

fn push_navaid_filters(query: &mut QueryBuilder<Postgres>, filters: &NavaidFilters) {
    if let Some(ident) = &filters.ident {
        query.push(" AND n.ident = ");
        query.push_bind(ident);
    }
    if let Some(navaid_type) = &filters.navaid_type {
        query.push(" AND n.navaid_type = ");
        query.push_bind(navaid_type);
    }
    if let Some(min) = filters.min_frequency_hz {
        query.push(" AND n.frequency_hz >= ");
        query.push_bind(min);
    }
    if let Some(max) = filters.max_frequency_hz {
        query.push(" AND n.frequency_hz <= ");
        query.push_bind(max);
    }
    if let Some(bbox) = filters.bbox {
        push_point_bbox(query, "n.location", bbox);
    }
    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND (n.name ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR n.ident ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\')");
    }
}

fn push_airspace_filters(query: &mut QueryBuilder<Postgres>, filters: &AirspaceFilters) {
    if let Some(class) = &filters.class {
        query.push(" AND a.airspace_class = ");
        query.push_bind(class);
    }
    if let Some(airspace_type) = &filters.airspace_type {
        query.push(" AND a.airspace_type = ");
        query.push_bind(airspace_type);
    }
    if let Some(bbox) = filters.bbox {
        query.push(" AND ST_Intersects(a.geometry, ST_MakeEnvelope(");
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
        query.push(" AND a.name ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\'");
    }
}

/// Appends a planar bbox predicate on a point geography column.
fn push_point_bbox(query: &mut QueryBuilder<Postgres>, column: &str, bbox: Bbox) {
    query.push(" AND ");
    query.push(column);
    query.push(" IS NOT NULL AND ST_Intersects(");
    query.push(column);
    query.push("::geometry, ST_MakeEnvelope(");
    query.push_bind(bbox.min_lon);
    query.push(", ");
    query.push_bind(bbox.min_lat);
    query.push(", ");
    query.push_bind(bbox.max_lon);
    query.push(", ");
    query.push_bind(bbox.max_lat);
    query.push(", 4326))");
}
