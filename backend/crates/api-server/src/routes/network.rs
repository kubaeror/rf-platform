//! Wave 6 gated Europe city and network infrastructure JSON endpoints.
//!
//! All six routes are authenticated, current-only, and source-gated in the
//! database layer. Every handler rejects `as_of` with the shared current-data
//! message and otherwise validates country, bbox, and enum filters before
//! calling `db::network`. GET requests never require CSRF and JSON responses
//! stay `Cache-Control: no-store`.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::network::{
    self, CityFilters, FacilityFilters, FacilityType, IxpFilters, NETWORK_SCOPE_VALUES,
    NetworkStatus, OperatorFilters, OperatorType, TRAFFIC_CLASS_VALUES, canonical_network_scope,
    canonical_traffic_class,
};
use crate::error::ApiError;
use crate::models::{
    NetworkAsOfQuery, NetworkCitiesQuery, NetworkCityDetail, NetworkCityDetailQuery,
    NetworkCitySummary, NetworkFacilitiesQuery, NetworkFacilitySummary, NetworkIxpSummary,
    NetworkIxpsQuery, NetworkOperatorSummary, NetworkOperatorsQuery, NetworkSourcesResponse, Page,
};
use crate::routes::{normalize, pagination};

use super::live::parse_bbox;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/infra/v1/network/sources", get(list_sources))
        .route("/api/infra/v1/network/cities", get(list_cities))
        .route("/api/infra/v1/network/cities/{id}", get(get_city))
        .route("/api/infra/v1/network/facilities", get(list_facilities))
        .route("/api/infra/v1/network/ixps", get(list_ixps))
        .route("/api/infra/v1/network/operators", get(list_operators))
}

fn reject_as_of(as_of: Option<String>) -> Result<(), ApiError> {
    if as_of.is_some() {
        return Err(ApiError::bad_request(
            "as_of is not supported for current data",
        ));
    }
    Ok(())
}

fn parse_country(value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };
    let country = value.to_ascii_uppercase();
    if country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err(ApiError::bad_request(
            "country must be a two-letter country code",
        ));
    }
    Ok(Some(country))
}

fn parse_facility_type(value: Option<String>) -> Result<Option<String>, ApiError> {
    match normalize(value) {
        Some(value) => FacilityType::from_str(&value)
            .map(|parsed| Some(parsed.as_str().to_string()))
            .ok_or_else(|| {
                ApiError::bad_request(format!("type must be one of {}", FacilityType::VALUES))
            }),
        None => Ok(None),
    }
}

fn parse_status(value: Option<String>) -> Result<Option<String>, ApiError> {
    match normalize(value) {
        Some(value) => NetworkStatus::from_str(&value)
            .map(|parsed| Some(parsed.as_str().to_string()))
            .ok_or_else(|| {
                ApiError::bad_request(format!("status must be one of {}", NetworkStatus::VALUES))
            }),
        None => Ok(None),
    }
}

fn parse_operator_type(value: Option<String>) -> Result<Option<String>, ApiError> {
    match normalize(value) {
        Some(value) => OperatorType::from_str(&value)
            .map(|parsed| Some(parsed.as_str().to_string()))
            .ok_or_else(|| {
                ApiError::bad_request(format!(
                    "operator_type must be one of {}",
                    OperatorType::VALUES
                ))
            }),
        None => Ok(None),
    }
}

fn parse_traffic_class(value: Option<String>) -> Result<Option<String>, ApiError> {
    match normalize(value) {
        Some(value) => canonical_traffic_class(&value)
            .map(|parsed| Some(parsed.to_string()))
            .ok_or_else(|| {
                ApiError::bad_request(format!(
                    "traffic_class must be one of {TRAFFIC_CLASS_VALUES}"
                ))
            }),
        None => Ok(None),
    }
}

fn parse_scope(value: Option<String>) -> Result<Option<String>, ApiError> {
    match normalize(value) {
        Some(value) => canonical_network_scope(&value)
            .map(|parsed| Some(parsed.to_string()))
            .ok_or_else(|| {
                ApiError::bad_request(format!("scope must be one of {NETWORK_SCOPE_VALUES}"))
            }),
        None => Ok(None),
    }
}

pub async fn list_sources(
    State(state): State<AppState>,
    Query(query): Query<NetworkAsOfQuery>,
) -> Result<Json<NetworkSourcesResponse>, ApiError> {
    reject_as_of(query.as_of)?;
    Ok(Json(network::list_sources(&state.db).await?))
}

pub async fn list_cities(
    State(state): State<AppState>,
    Query(query): Query<NetworkCitiesQuery>,
) -> Result<Json<Page<NetworkCitySummary>>, ApiError> {
    reject_as_of(query.as_of)?;
    if let Some(min_population) = query.min_population
        && min_population < 0
    {
        return Err(ApiError::bad_request("min_population must be non-negative"));
    }

    let filters = CityFilters {
        country: parse_country(query.country)?,
        q: normalize(query.q),
        bbox: parse_bbox(query.bbox.as_deref())?,
        has_facilities: query.has_facilities,
        has_ixps: query.has_ixps,
        operator: normalize(query.operator),
        min_population: query.min_population,
        traffic_class: parse_traffic_class(query.traffic_class)?,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(network::list_cities(&state.db, &filters, page).await?))
}

pub async fn get_city(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<NetworkCityDetailQuery>,
) -> Result<Json<NetworkCityDetail>, ApiError> {
    reject_as_of(query.as_of)?;
    network::get_city_detail(&state.db, id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("city not found"))
}

pub async fn list_facilities(
    State(state): State<AppState>,
    Query(query): Query<NetworkFacilitiesQuery>,
) -> Result<Json<Page<NetworkFacilitySummary>>, ApiError> {
    reject_as_of(query.as_of)?;
    let filters = FacilityFilters {
        country: parse_country(query.country)?,
        city_id: query.city_id,
        operator: normalize(query.operator),
        facility_type: parse_facility_type(query.facility_type)?,
        status: parse_status(query.status)?,
        source: normalize(query.source),
        bbox: parse_bbox(query.bbox.as_deref())?,
        q: normalize(query.q),
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        network::list_facilities(&state.db, &filters, page).await?,
    ))
}

pub async fn list_ixps(
    State(state): State<AppState>,
    Query(query): Query<NetworkIxpsQuery>,
) -> Result<Json<Page<NetworkIxpSummary>>, ApiError> {
    reject_as_of(query.as_of)?;
    let filters = IxpFilters {
        country: parse_country(query.country)?,
        city_id: query.city_id,
        operator: normalize(query.operator),
        status: parse_status(query.status)?,
        source: normalize(query.source),
        bbox: parse_bbox(query.bbox.as_deref())?,
        q: normalize(query.q),
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(network::list_ixps(&state.db, &filters, page).await?))
}

pub async fn list_operators(
    State(state): State<AppState>,
    Query(query): Query<NetworkOperatorsQuery>,
) -> Result<Json<Page<NetworkOperatorSummary>>, ApiError> {
    reject_as_of(query.as_of)?;
    let filters = OperatorFilters {
        country: parse_country(query.country)?,
        city_id: query.city_id,
        operator_type: parse_operator_type(query.operator_type)?,
        traffic_class: parse_traffic_class(query.traffic_class)?,
        scope: parse_scope(query.scope)?,
        q: normalize(query.q),
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        network::list_operators(&state.db, &filters, page).await?,
    ))
}
