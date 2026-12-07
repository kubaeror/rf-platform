//! Phase C12a maritime read queries.
//!
//! Three source-gated current-only surfaces are built from the external GIS
//! tables:
//!
//! - `SIPAM` feeds the zone, port, and safety/infrastructure routes and three
//!   MVT layers;
//! - `EMODNET_HA` feeds the human-activities route and MVT layer;
//! - `EMODNET_BATHY` and `EMODNET_HABITATS` feed their own contour/habitat
//!   routes and MVT layers.
//!
//! Every query joins `source_catalog` and requires `enabled` plus
//! `license_status = 'approved'`, hides `retired_at` rows, and never reads the
//! UKE, C11, or C8a tables. The generic `attributes` object is returned with
//! the SIPAM CC BY-NC-SA free-text keys and any `raw` key stripped; the
//! workers already avoid storing them, and this second filter keeps a manual
//! or future row from leaking through the API.
//!
//! Geometry is returned as GeoJSON plus a `[min_lon, min_lat, max_lon,
//! max_lat]` bbox. EMODnet bathymetry is not for navigation; the list route
//! attaches that warning in its response metadata.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use uuid::Uuid;

use super::like_pattern;
use crate::db::stations::{Bbox, Pagination};
use crate::error::ApiError;
use crate::models::{
    MaritimeBathymetryPage, MaritimeContour, MaritimeFeature, MaritimeHabitat, Page,
};

/// Mandatory EMODnet bathymetry warning.
pub const NOT_FOR_NAVIGATION: &str = "EMODnet Bathymetry is not for navigation.";

const SIPAM_SOURCE: &str = "SIPAM";
const BATHY_SOURCE: &str = "EMODNET_BATHY";
const HABITAT_SOURCE: &str = "EMODNET_HABITATS";
const HUMAN_ACTIVITIES_SOURCE: &str = "EMODNET_HA";

const ZONE_TYPES: [&str; 5] = [
    "EEZ",
    "TERRITORIAL_SEA",
    "CONTIGUOUS_ZONE",
    "BASELINE",
    "COASTLINE",
];
const PORT_TYPES: [&str; 3] = ["PORT", "ROADSTEAD", "MARINA"];
const FEATURE_TYPES: [&str; 7] = [
    "WRECK",
    "RESTRICTED_ZONE",
    "TRAFFIC_ROUTE",
    "CABLE_PIPELINE",
    "SAFETY_ZONE",
    "WIND_FARM",
    "INVESTMENT_PERMIT",
];
const HUMAN_ACTIVITY_TYPES: [&str; 4] = [
    "WIND_FARM_POINT",
    "WIND_FARM_AREA",
    "PIPELINE",
    "PORT_POINT",
];

/// The SIPAM/EMODnet Human Activities surface a route renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaritimeGroup {
    Zones,
    Ports,
    Features,
    HumanActivities,
}

impl MaritimeGroup {
    pub const fn source(self) -> &'static str {
        match self {
            Self::HumanActivities => HUMAN_ACTIVITIES_SOURCE,
            Self::Zones | Self::Ports | Self::Features => SIPAM_SOURCE,
        }
    }

    pub const fn feature_types(self) -> &'static [&'static str] {
        match self {
            Self::Zones => &ZONE_TYPES,
            Self::Ports => &PORT_TYPES,
            Self::Features => &FEATURE_TYPES,
            Self::HumanActivities => &HUMAN_ACTIVITY_TYPES,
        }
    }
}

/// Maps a zone `type` query value to its stored feature type.
pub fn zone_feature_type(value: &str) -> Option<&'static str> {
    match value {
        "eez" => Some("EEZ"),
        "territorial_sea" => Some("TERRITORIAL_SEA"),
        "contiguous_zone" => Some("CONTIGUOUS_ZONE"),
        "baseline" => Some("BASELINE"),
        "coastline" => Some("COASTLINE"),
        _ => None,
    }
}

/// Maps a port `type` query value to its stored feature type.
pub fn port_feature_type(value: &str) -> Option<&'static str> {
    match value {
        "port" => Some("PORT"),
        "roadstead" => Some("ROADSTEAD"),
        "marina" => Some("MARINA"),
        _ => None,
    }
}

/// Maps a feature `type` query value to its stored feature type.
pub fn safety_feature_type(value: &str) -> Option<&'static str> {
    match value {
        "wreck" => Some("WRECK"),
        "restricted_zone" => Some("RESTRICTED_ZONE"),
        "traffic_route" => Some("TRAFFIC_ROUTE"),
        "cable_pipeline" => Some("CABLE_PIPELINE"),
        "safety_zone" => Some("SAFETY_ZONE"),
        "wind_farm" => Some("WIND_FARM"),
        "investment_permit" => Some("INVESTMENT_PERMIT"),
        _ => None,
    }
}

/// Maps a human-activity `type` query value to the stored feature types.
pub fn human_activity_feature_types(value: &str) -> Option<&'static [&'static str]> {
    match value {
        "wind_farm" => Some(&["WIND_FARM_POINT", "WIND_FARM_AREA"]),
        "pipeline" => Some(&["PIPELINE"]),
        "port" => Some(&["PORT_POINT"]),
        _ => None,
    }
}

/// Filters for a generic maritime feature route.
#[derive(Debug, Clone, Default)]
pub struct FeatureFilters {
    /// Empty means every feature type of the group's source.
    pub feature_types: Vec<&'static str>,
    pub q: Option<String>,
    pub bbox: Option<Bbox>,
    pub status: Option<String>,
}

/// Filters for `GET /api/v1/maritime/bathymetry`.
#[derive(Debug, Clone, Default)]
pub struct ContourFilters {
    pub bbox: Option<Bbox>,
    pub min_elevation_m: Option<i32>,
    pub max_elevation_m: Option<i32>,
}

/// Filters for `GET /api/v1/maritime/habitats`.
#[derive(Debug, Clone, Default)]
pub struct HabitatFilters {
    pub bbox: Option<Bbox>,
    pub eunis2019: Option<String>,
    pub substrate: Option<String>,
    pub biozone: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct FeatureRow {
    id: Uuid,
    source: String,
    dataset: String,
    external_id: String,
    name: Option<String>,
    name_short: Option<String>,
    feature_type: String,
    status: Option<String>,
    country: Option<String>,
    valid_from: Option<DateTime<Utc>>,
    valid_to: Option<DateTime<Utc>>,
    license: String,
    attribution: String,
    source_url: String,
    confidence: String,
    fetched_at: DateTime<Utc>,
    properties: Value,
    geometry: Option<Value>,
    min_lon: Option<f64>,
    min_lat: Option<f64>,
    max_lon: Option<f64>,
    max_lat: Option<f64>,
}

impl From<FeatureRow> for MaritimeFeature {
    fn from(row: FeatureRow) -> Self {
        let bbox = match (row.min_lon, row.min_lat, row.max_lon, row.max_lat) {
            (Some(min_lon), Some(min_lat), Some(max_lon), Some(max_lat)) => {
                Some([min_lon, min_lat, max_lon, max_lat])
            }
            _ => None,
        };

        Self {
            id: row.id,
            source: row.source,
            dataset: row.dataset,
            external_id: row.external_id,
            name: row.name,
            name_short: row.name_short,
            feature_type: row.feature_type,
            status: row.status,
            country: row.country,
            valid_from: row.valid_from,
            valid_to: row.valid_to,
            license: row.license,
            attribution: row.attribution,
            source_url: row.source_url,
            confidence: row.confidence,
            fetched_at: row.fetched_at,
            properties: row.properties,
            geometry: row.geometry,
            bbox,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct ContourRow {
    id: i64,
    source: String,
    dataset: String,
    external_id: String,
    elevation_m: i32,
    license: String,
    attribution: String,
    source_url: String,
    fetched_at: DateTime<Utc>,
    geometry: Value,
    min_lon: f64,
    min_lat: f64,
    max_lon: f64,
    max_lat: f64,
}

impl From<ContourRow> for MaritimeContour {
    fn from(row: ContourRow) -> Self {
        Self {
            id: row.id,
            source: row.source,
            dataset: row.dataset,
            external_id: row.external_id,
            elevation_m: row.elevation_m,
            license: row.license,
            attribution: row.attribution,
            source_url: row.source_url,
            fetched_at: row.fetched_at,
            geometry: row.geometry,
            bbox: [row.min_lon, row.min_lat, row.max_lon, row.max_lat],
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct HabitatRow {
    id: i64,
    source: String,
    dataset: String,
    external_id: String,
    eunis2019_code: Option<String>,
    eunis2019_description: Option<String>,
    eunis_level2: Option<String>,
    substrate: Option<String>,
    biozone: Option<String>,
    energy_class: Option<String>,
    salinity: Option<String>,
    oxygen: Option<String>,
    msfd_bbht: Option<String>,
    license: String,
    attribution: String,
    source_url: String,
    confidence: String,
    fetched_at: DateTime<Utc>,
    geometry: Value,
    min_lon: f64,
    min_lat: f64,
    max_lon: f64,
    max_lat: f64,
}

impl From<HabitatRow> for MaritimeHabitat {
    fn from(row: HabitatRow) -> Self {
        Self {
            id: row.id,
            source: row.source,
            dataset: row.dataset,
            external_id: row.external_id,
            eunis2019_code: row.eunis2019_code,
            eunis2019_description: row.eunis2019_description,
            eunis_level2: row.eunis_level2,
            substrate: row.substrate,
            biozone: row.biozone,
            energy_class: row.energy_class,
            salinity: row.salinity,
            oxygen: row.oxygen,
            msfd_bbht: row.msfd_bbht,
            license: row.license,
            attribution: row.attribution,
            source_url: row.source_url,
            confidence: row.confidence,
            fetched_at: row.fetched_at,
            geometry: row.geometry,
            bbox: [row.min_lon, row.min_lat, row.max_lon, row.max_lat],
        }
    }
}

/// Lists current features for one source group, ordered by
/// `(name NULLS LAST, external_id, id)` for stable pagination.
pub async fn list_features(
    pool: &PgPool,
    group: MaritimeGroup,
    filters: &FeatureFilters,
    page: Pagination,
) -> Result<Page<MaritimeFeature>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(FEATURE_COLUMNS);
    push_feature_scope(&mut query, group, filters);
    push_feature_filters(&mut query, filters);
    query.push(" ORDER BY f.name NULLS LAST, f.external_id, f.id LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<FeatureRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("maritime feature list", error))?;

    let total = feature_count(pool, group, filters).await?;

    Ok(Page {
        items: rows.into_iter().map(MaritimeFeature::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Lists current bathymetry contours ordered by
/// `(elevation_m, external_id, id)`, with the not-for-navigation warning.
pub async fn list_contours(
    pool: &PgPool,
    filters: &ContourFilters,
    page: Pagination,
) -> Result<MaritimeBathymetryPage, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(CONTOUR_COLUMNS);
    push_contour_scope(&mut query);
    push_contour_filters(&mut query, filters);
    query.push(" ORDER BY c.elevation_m, c.external_id, c.id LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<ContourRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("bathymetry contour list", error))?;

    let total = contour_count(pool, filters).await?;

    Ok(MaritimeBathymetryPage {
        items: rows.into_iter().map(MaritimeContour::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
        source: BATHY_SOURCE.to_string(),
        not_for_navigation: true,
        notice: NOT_FOR_NAVIGATION.to_string(),
    })
}

/// Lists current modelled seabed habitats ordered by
/// `(eunis2019_code NULLS LAST, external_id, id)`.
pub async fn list_habitats(
    pool: &PgPool,
    filters: &HabitatFilters,
    page: Pagination,
) -> Result<Page<MaritimeHabitat>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(HABITAT_COLUMNS);
    push_habitat_scope(&mut query);
    push_habitat_filters(&mut query, filters);
    query.push(" ORDER BY h.eunis2019_code NULLS LAST, h.external_id, h.id LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<HabitatRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("seabed habitat list", error))?;

    let total = habitat_count(pool, filters).await?;

    Ok(Page {
        items: rows.into_iter().map(MaritimeHabitat::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

async fn feature_count(
    pool: &PgPool,
    group: MaritimeGroup,
    filters: &FeatureFilters,
) -> Result<i64, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT count(*)");
    query.push(FEATURE_FROM);
    push_feature_scope(&mut query, group, filters);
    push_feature_filters(&mut query, filters);
    query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("maritime feature count", error))
}

async fn contour_count(pool: &PgPool, filters: &ContourFilters) -> Result<i64, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT count(*)");
    query.push(CONTOUR_FROM);
    push_contour_scope(&mut query);
    push_contour_filters(&mut query, filters);
    query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("bathymetry contour count", error))
}

async fn habitat_count(pool: &PgPool, filters: &HabitatFilters) -> Result<i64, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT count(*)");
    query.push(HABITAT_FROM);
    push_habitat_scope(&mut query);
    push_habitat_filters(&mut query, filters);
    query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("seabed habitat count", error))
}

const FEATURE_FROM: &str = "\
    FROM external_maritime_features f \
    JOIN source_catalog sc ON sc.key = f.source \
     AND sc.enabled AND sc.license_status = 'approved'";

const FEATURE_COLUMNS: &str = "\
    SELECT f.id, f.source, f.dataset, f.external_id, f.name, f.name_short, \
           f.feature_type, f.status, f.country, f.valid_from, f.valid_to, \
           f.license, f.attribution, f.source_url, f.confidence, f.fetched_at, \
           f.attributes - 'description' - 'comments' - 'notes' \
             - 'additional_description' - 'raw' AS properties, \
           ST_AsGeoJSON(f.geom)::jsonb AS geometry, \
           ST_XMin(Box3D(f.geom))::float8 AS min_lon, \
           ST_YMin(Box3D(f.geom))::float8 AS min_lat, \
           ST_XMax(Box3D(f.geom))::float8 AS max_lon, \
           ST_YMax(Box3D(f.geom))::float8 AS max_lat \
    FROM external_maritime_features f \
    JOIN source_catalog sc ON sc.key = f.source \
     AND sc.enabled AND sc.license_status = 'approved'";

const CONTOUR_FROM: &str = "\
    FROM external_bathymetry_contours c \
    JOIN source_catalog sc ON sc.key = c.source \
     AND sc.enabled AND sc.license_status = 'approved'";

const CONTOUR_COLUMNS: &str = "\
    SELECT c.id, c.source, c.dataset_version AS dataset, c.external_id, \
           c.elevation_m, c.license, c.attribution, c.source_url, c.fetched_at, \
           ST_AsGeoJSON(c.geom)::jsonb AS geometry, \
           ST_XMin(Box3D(c.geom))::float8 AS min_lon, \
           ST_YMin(Box3D(c.geom))::float8 AS min_lat, \
           ST_XMax(Box3D(c.geom))::float8 AS max_lon, \
           ST_YMax(Box3D(c.geom))::float8 AS max_lat \
    FROM external_bathymetry_contours c \
    JOIN source_catalog sc ON sc.key = c.source \
     AND sc.enabled AND sc.license_status = 'approved'";

const HABITAT_FROM: &str = "\
    FROM external_seabed_habitats h \
    JOIN source_catalog sc ON sc.key = h.source \
     AND sc.enabled AND sc.license_status = 'approved'";

const HABITAT_COLUMNS: &str = "\
    SELECT h.id, h.source, h.dataset_version AS dataset, h.external_id, \
           h.eunis2019_code, h.eunis2019_description, h.eunis_level2, \
           h.substrate, h.biozone, h.energy_class, h.salinity, h.oxygen, \
           h.msfd_bbht, h.license, h.attribution, h.source_url, h.confidence, \
           h.fetched_at, \
           ST_AsGeoJSON(h.geom)::jsonb AS geometry, \
           ST_XMin(Box3D(h.geom))::float8 AS min_lon, \
           ST_YMin(Box3D(h.geom))::float8 AS min_lat, \
           ST_XMax(Box3D(h.geom))::float8 AS max_lon, \
           ST_YMax(Box3D(h.geom))::float8 AS max_lat \
    FROM external_seabed_habitats h \
    JOIN source_catalog sc ON sc.key = h.source \
     AND sc.enabled AND sc.license_status = 'approved'";

fn push_feature_scope(
    query: &mut QueryBuilder<Postgres>,
    group: MaritimeGroup,
    filters: &FeatureFilters,
) {
    query.push(" WHERE f.retired_at IS NULL AND f.source = ");
    query.push_bind(group.source());

    let feature_types = if filters.feature_types.is_empty() {
        group.feature_types()
    } else {
        filters.feature_types.as_slice()
    };
    query.push(" AND f.feature_type IN (");
    for (index, feature_type) in feature_types.iter().enumerate() {
        if index > 0 {
            query.push(", ");
        }
        query.push_bind(*feature_type);
    }
    query.push(")");
}

fn push_feature_filters(query: &mut QueryBuilder<Postgres>, filters: &FeatureFilters) {
    if let Some(status) = filters.status.as_deref() {
        query.push(" AND lower(f.status) = lower(");
        query.push_bind(status);
        query.push(")");
    }
    if let Some(bbox) = filters.bbox {
        push_bbox(query, "f.geom", bbox);
    }
    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND (f.name ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR f.name_short ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR f.external_id ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\')");
    }
}

fn push_contour_scope(query: &mut QueryBuilder<Postgres>) {
    query.push(" WHERE c.retired_at IS NULL AND c.source = ");
    query.push_bind(BATHY_SOURCE);
}

fn push_contour_filters(query: &mut QueryBuilder<Postgres>, filters: &ContourFilters) {
    if let Some(min_elevation_m) = filters.min_elevation_m {
        query.push(" AND c.elevation_m >= ");
        query.push_bind(min_elevation_m);
    }
    if let Some(max_elevation_m) = filters.max_elevation_m {
        query.push(" AND c.elevation_m <= ");
        query.push_bind(max_elevation_m);
    }
    if let Some(bbox) = filters.bbox {
        push_bbox(query, "c.geom", bbox);
    }
}

fn push_habitat_scope(query: &mut QueryBuilder<Postgres>) {
    query.push(" WHERE h.retired_at IS NULL AND h.source = ");
    query.push_bind(HABITAT_SOURCE);
}

fn push_habitat_filters(query: &mut QueryBuilder<Postgres>, filters: &HabitatFilters) {
    if let Some(eunis2019) = filters.eunis2019.as_deref() {
        query.push(" AND lower(h.eunis2019_code) = lower(");
        query.push_bind(eunis2019);
        query.push(")");
    }
    if let Some(substrate) = filters.substrate.as_deref() {
        query.push(" AND lower(h.substrate) = lower(");
        query.push_bind(substrate);
        query.push(")");
    }
    if let Some(biozone) = filters.biozone.as_deref() {
        query.push(" AND lower(h.biozone) = lower(");
        query.push_bind(biozone);
        query.push(")");
    }
    if let Some(bbox) = filters.bbox {
        push_bbox(query, "h.geom", bbox);
    }
}

fn push_bbox(query: &mut QueryBuilder<Postgres>, column: &'static str, bbox: Bbox) {
    query.push(" AND ST_Intersects(");
    query.push(column);
    query.push(", ST_MakeEnvelope(");
    query.push_bind(bbox.min_lon);
    query.push(", ");
    query.push_bind(bbox.min_lat);
    query.push(", ");
    query.push_bind(bbox.max_lon);
    query.push(", ");
    query.push_bind(bbox.max_lat);
    query.push(", 4326))");
}

fn query_error(context: &'static str, error: sqlx::Error) -> ApiError {
    super::query_error(
        context,
        "maritime query failed",
        "maritime data unavailable",
        error,
    )
}
