//! Phase C12a maritime JSON endpoints.
//!
//! Every route is authenticated and current-only: `as_of` is rejected and
//! retired rows never render. The external maritime tables are read-only here;
//! the SIPAM and three EMODnet workers own ingestion. A disabled or
//! licence-pending source exposes no rows, and SIPAM's CC BY-NC-SA free-text
//! attributes never reach the response. No route writes the UKE `stations`/
//! `network_sites`, C11 `broadcast_*`, or C8a `amateur_*` tables.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::maritime::{self, ContourFilters, FeatureFilters, HabitatFilters, MaritimeGroup};
use crate::error::ApiError;
use crate::models::{
    MaritimeBathymetryPage, MaritimeBathymetryQuery, MaritimeFeature, MaritimeFeatureQuery,
    MaritimeHabitat, MaritimeHabitatQuery, MaritimeHumanActivityQuery, MaritimePortQuery,
    MaritimeZoneQuery, Page,
};
use crate::routes::{normalize, pagination};

use super::live::parse_bbox;

const ZONE_TYPE_VALUES: &str = "eez, territorial_sea, contiguous_zone, baseline";
const PORT_TYPE_VALUES: &str = "port, roadstead, marina";
const FEATURE_TYPE_VALUES: &str = "wreck, restricted_zone, traffic_route, cable_pipeline, safety_zone, wind_farm, investment_permit";
const HUMAN_ACTIVITY_TYPE_VALUES: &str = "wind_farm, pipeline, port";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/maritime/zones", get(list_zones))
        .route("/api/v1/maritime/ports", get(list_ports))
        .route("/api/v1/maritime/features", get(list_features))
        .route("/api/v1/maritime/bathymetry", get(list_bathymetry))
        .route("/api/v1/maritime/habitats", get(list_habitats))
        .route(
            "/api/v1/maritime/human-activities",
            get(list_human_activities),
        )
}

/// SIPAM EEZ, territorial sea, contiguous zone, and baseline polygons.
pub async fn list_zones(
    State(state): State<AppState>,
    Query(query): Query<MaritimeZoneQuery>,
) -> Result<Json<Page<MaritimeFeature>>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;
    let feature_type = parse_type(
        query.feature_type,
        maritime::zone_feature_type,
        ZONE_TYPE_VALUES,
    )?;
    let filters = FeatureFilters {
        feature_types: feature_type.into_iter().collect(),
        bbox: parse_bbox(query.bbox.as_deref())?,
        ..FeatureFilters::default()
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        maritime::list_features(&state.db, MaritimeGroup::Zones, &filters, page).await?,
    ))
}

/// SIPAM ports, roadsteads, and marinas with search and bbox filters.
pub async fn list_ports(
    State(state): State<AppState>,
    Query(query): Query<MaritimePortQuery>,
) -> Result<Json<Page<MaritimeFeature>>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;
    let feature_type = parse_type(
        query.feature_type,
        maritime::port_feature_type,
        PORT_TYPE_VALUES,
    )?;
    let filters = FeatureFilters {
        feature_types: feature_type.into_iter().collect(),
        q: normalize(query.q),
        bbox: parse_bbox(query.bbox.as_deref())?,
        status: None,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        maritime::list_features(&state.db, MaritimeGroup::Ports, &filters, page).await?,
    ))
}

/// SIPAM wrecks, restricted/traffic/safety zones, cables, wind farms, and
/// investment permits with type/status/search/bbox filters.
pub async fn list_features(
    State(state): State<AppState>,
    Query(query): Query<MaritimeFeatureQuery>,
) -> Result<Json<Page<MaritimeFeature>>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;
    let feature_type = parse_type(
        query.feature_type,
        maritime::safety_feature_type,
        FEATURE_TYPE_VALUES,
    )?;
    let filters = FeatureFilters {
        feature_types: feature_type.into_iter().collect(),
        q: normalize(query.q),
        bbox: parse_bbox(query.bbox.as_deref())?,
        status: normalize(query.status).map(|value| value.to_ascii_lowercase()),
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        maritime::list_features(&state.db, MaritimeGroup::Features, &filters, page).await?,
    ))
}

/// EMODnet DTM 2024 contours. The response metadata repeats that the surface
/// is not for navigation.
pub async fn list_bathymetry(
    State(state): State<AppState>,
    Query(query): Query<MaritimeBathymetryQuery>,
) -> Result<Json<MaritimeBathymetryPage>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;
    if let (Some(min), Some(max)) = (query.min_elevation_m, query.max_elevation_m)
        && min > max
    {
        return Err(ApiError::bad_request(
            "min_elevation_m must not exceed max_elevation_m",
        ));
    }
    let filters = ContourFilters {
        bbox: parse_bbox(query.bbox.as_deref())?,
        min_elevation_m: query.min_elevation_m,
        max_elevation_m: query.max_elevation_m,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        maritime::list_contours(&state.db, &filters, page).await?,
    ))
}

/// EUSeaMap 2025 EUNIS habitat polygons with EUNIS/substrate/biozone/bbox
/// filters. The map is modelled, not a survey.
pub async fn list_habitats(
    State(state): State<AppState>,
    Query(query): Query<MaritimeHabitatQuery>,
) -> Result<Json<Page<MaritimeHabitat>>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;
    let filters = HabitatFilters {
        bbox: parse_bbox(query.bbox.as_deref())?,
        eunis2019: normalize(query.eunis2019),
        substrate: normalize(query.substrate),
        biozone: normalize(query.biozone),
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        maritime::list_habitats(&state.db, &filters, page).await?,
    ))
}

/// EMODnet Human Activities wind farms, pipelines, and ports. SIPAM features
/// never appear here: the two sources stay separated.
pub async fn list_human_activities(
    State(state): State<AppState>,
    Query(query): Query<MaritimeHumanActivityQuery>,
) -> Result<Json<Page<MaritimeFeature>>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;
    let feature_types = normalize(query.feature_type)
        .map(|value| value.to_ascii_lowercase())
        .map(|value| {
            maritime::human_activity_feature_types(&value)
                .map(|types| types.to_vec())
                .ok_or_else(|| {
                    ApiError::bad_request(format!(
                        "type must be one of {HUMAN_ACTIVITY_TYPE_VALUES}"
                    ))
                })
        })
        .transpose()?
        .unwrap_or_default();
    let filters = FeatureFilters {
        feature_types,
        q: normalize(query.q),
        bbox: parse_bbox(query.bbox.as_deref())?,
        status: normalize(query.status).map(|value| value.to_ascii_lowercase()),
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        maritime::list_features(&state.db, MaritimeGroup::HumanActivities, &filters, page).await?,
    ))
}

fn parse_type(
    value: Option<String>,
    parser: fn(&str) -> Option<&'static str>,
    allowed: &str,
) -> Result<Option<&'static str>, ApiError> {
    normalize(value)
        .map(|value| value.to_ascii_lowercase())
        .map(|value| {
            parser(&value)
                .ok_or_else(|| ApiError::bad_request(format!("type must be one of {allowed}")))
        })
        .transpose()
}

/// External maritime snapshots do not support time travel.
fn reject_as_of(as_of: Option<&str>) -> Result<(), ApiError> {
    if as_of.is_some() {
        return Err(ApiError::bad_request(
            "as_of is not supported for current data",
        ));
    }

    Ok(())
}
