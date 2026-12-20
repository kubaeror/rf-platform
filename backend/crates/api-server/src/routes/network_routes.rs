//! Wave 7 current-only, source-gated network route, landing point and city
//! connectivity JSON endpoints.
//!
//! All four routes live in the protected router (`require_auth`, GET), reject
//! `as_of` with the shared current-data message, validate every filter before
//! calling `db::network_routes`, never require CSRF for GET, and keep JSON
//! responses `Cache-Control: no-store` through the global middleware.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::network_routes::{
    self, LANDING_SCOPE_VALUES, LANDING_STATUS_VALUES, LandingFilters, LandingScope,
    ROUTE_STATUS_VALUES, ROUTE_TYPE_VALUES, RouteFilters, RouteStatus, RouteType,
};
use crate::error::ApiError;
use crate::models::{
    CityConnectivityResponse, NetworkCityConnectivityQuery, NetworkLandingPointSummary,
    NetworkLandingsQuery, NetworkRouteDetail, NetworkRouteDetailQuery, NetworkRouteSummary,
    NetworkRoutesQuery, Page,
};
use crate::routes::{normalize, pagination};

use super::live::parse_bbox;

const MAX_TEXT_CHARS: usize = 120;
const MAX_SOURCE_CHARS: usize = 40;
const MIN_YEAR: i16 = 1950;
const MAX_YEAR: i16 = 2100;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/infra/v1/network/routes", get(list_routes))
        .route("/api/infra/v1/network/routes/{id}", get(get_route))
        .route("/api/infra/v1/network/landings", get(list_landings))
        .route(
            "/api/infra/v1/network/cities/{id}/connectivity",
            get(get_city_connectivity),
        )
}

pub(crate) fn reject_as_of(as_of: Option<String>) -> Result<(), ApiError> {
    if as_of.is_some() {
        return Err(ApiError::bad_request(
            "as_of is not supported for current data",
        ));
    }
    Ok(())
}

pub(crate) fn parse_country(value: Option<String>) -> Result<Option<String>, ApiError> {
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

pub(crate) fn parse_route_type(value: Option<String>) -> Result<Option<String>, ApiError> {
    match normalize(value) {
        Some(value) => RouteType::from_str(&value)
            .map(|parsed| Some(parsed.as_str().to_string()))
            .ok_or_else(|| {
                ApiError::bad_request(format!("route_type must be one of {ROUTE_TYPE_VALUES}"))
            }),
        None => Ok(None),
    }
}

pub(crate) fn parse_route_status(value: Option<String>) -> Result<Option<String>, ApiError> {
    match normalize(value) {
        Some(value) => RouteStatus::from_str(&value)
            .map(|parsed| Some(parsed.as_str().to_string()))
            .ok_or_else(|| {
                ApiError::bad_request(format!("status must be one of {ROUTE_STATUS_VALUES}"))
            }),
        None => Ok(None),
    }
}

fn parse_landing_status(value: Option<String>) -> Result<Option<String>, ApiError> {
    match normalize(value) {
        Some(value) => RouteStatus::from_str(&value)
            .map(|parsed| Some(parsed.as_str().to_string()))
            .ok_or_else(|| {
                ApiError::bad_request(format!("status must be one of {LANDING_STATUS_VALUES}"))
            }),
        None => Ok(None),
    }
}

fn parse_landing_scope(value: Option<String>) -> Result<LandingScope, ApiError> {
    match normalize(value) {
        Some(value) => LandingScope::from_str(&value).ok_or_else(|| {
            ApiError::bad_request(format!("scope must be one of {LANDING_SCOPE_VALUES}"))
        }),
        None => Ok(LandingScope::Europe),
    }
}

fn parse_cross_border(value: Option<String>) -> Result<Option<bool>, ApiError> {
    match normalize(value) {
        Some(value) => match value.to_ascii_lowercase().as_str() {
            "true" => Ok(Some(true)),
            "false" => Ok(Some(false)),
            _ => Err(ApiError::bad_request(
                "cross_border must be one of true, false",
            )),
        },
        None => Ok(None),
    }
}

fn parse_year(value: Option<i16>) -> Result<Option<i16>, ApiError> {
    if let Some(year) = value
        && !(MIN_YEAR..=MAX_YEAR).contains(&year)
    {
        return Err(ApiError::bad_request(format!(
            "year must be between {MIN_YEAR} and {MAX_YEAR}"
        )));
    }
    Ok(value)
}

fn parse_source(value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };
    if value.chars().count() > MAX_SOURCE_CHARS {
        return Err(ApiError::bad_request(format!(
            "source must be at most {MAX_SOURCE_CHARS} characters"
        )));
    }
    Ok(Some(value.to_ascii_uppercase()))
}

fn parse_text(field: &str, value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };
    if value.chars().count() > MAX_TEXT_CHARS {
        return Err(ApiError::bad_request(format!(
            "{field} must be at most {MAX_TEXT_CHARS} characters"
        )));
    }
    Ok(Some(value))
}

pub async fn list_routes(
    State(state): State<AppState>,
    Query(query): Query<NetworkRoutesQuery>,
) -> Result<Json<Page<NetworkRouteSummary>>, ApiError> {
    reject_as_of(query.as_of)?;
    let filters = RouteFilters {
        country: parse_country(query.country)?,
        route_type: parse_route_type(query.route_type)?,
        status: parse_route_status(query.status)?,
        owner: parse_text("owner", query.owner)?,
        cross_border: parse_cross_border(query.cross_border)?,
        year: parse_year(query.year)?,
        source: parse_source(query.source)?,
        bbox: parse_bbox(query.bbox.as_deref())?,
        q: parse_text("q", query.q)?,
    };
    let page = pagination(query.limit, query.offset);
    Ok(Json(
        network_routes::list_routes(&state.db, &filters, page).await?,
    ))
}

pub async fn get_route(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<NetworkRouteDetailQuery>,
) -> Result<Json<NetworkRouteDetail>, ApiError> {
    reject_as_of(query.as_of)?;
    network_routes::get_route_detail(&state.db, id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("route not found"))
}

pub async fn list_landings(
    State(state): State<AppState>,
    Query(query): Query<NetworkLandingsQuery>,
) -> Result<Json<Page<NetworkLandingPointSummary>>, ApiError> {
    reject_as_of(query.as_of)?;
    let scope = parse_landing_scope(query.scope)?;
    let external_country = parse_country(query.external_country)?;
    if external_country.is_some() && scope == LandingScope::Europe {
        return Err(ApiError::bad_request(
            "external_country is only supported for scope EXTERNAL or ALL",
        ));
    }
    if query.city_id.is_some() && scope != LandingScope::Europe {
        return Err(ApiError::bad_request(
            "city_id is only supported for scope EUROPE",
        ));
    }
    if let Some(city_id) = query.city_id
        && city_id <= 0
    {
        return Err(ApiError::bad_request("city_id must be positive"));
    }
    let filters = LandingFilters {
        scope,
        country: parse_country(query.country)?,
        external_country,
        city_id: query.city_id,
        status: parse_landing_status(query.status)?,
        source: parse_source(query.source)?,
        bbox: parse_bbox(query.bbox.as_deref())?,
        q: parse_text("q", query.q)?,
    };
    let page = pagination(query.limit, query.offset);
    Ok(Json(
        network_routes::list_landings(&state.db, &filters, page).await?,
    ))
}

pub async fn get_city_connectivity(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<NetworkCityConnectivityQuery>,
) -> Result<Json<CityConnectivityResponse>, ApiError> {
    reject_as_of(query.as_of)?;
    network_routes::city_connectivity(&state.db, id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("city not found"))
}
