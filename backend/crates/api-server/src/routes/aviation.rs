//! Phase C3 aviation JSON endpoints.
//!
//! Every route is authenticated. The external tables are read-only here; the
//! OurAirports and OpenAIP workers own ingestion and provenance. Rows from a
//! disabled or non-approved source are never exposed.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;
use uuid::Uuid;

use crate::AppState;
use crate::db::aviation::{self, AirportFilters, AirspaceFilters, NavaidFilters};
use crate::db::stations::Bbox;
use crate::error::ApiError;
use crate::models::{
    Airport, AirportDetail, AirportQuery, Airspace, AirspaceQuery, Navaid, NavaidQuery, Page,
};
use crate::routes::{normalize, pagination};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/airports", get(list_airports))
        .route("/api/v1/airports/{id}", get(get_airport))
        .route("/api/v1/navaids", get(list_navaids))
        .route("/api/v1/airspaces", get(list_airspaces))
}

/// Approved airports with search, ICAO, type, and bbox filters.
pub async fn list_airports(
    State(state): State<AppState>,
    Query(query): Query<AirportQuery>,
) -> Result<Json<Page<Airport>>, ApiError> {
    let filters = AirportFilters {
        q: normalize(query.q),
        icao: normalize(query.icao).map(|value| value.to_ascii_uppercase()),
        airport_type: normalize(query.airport_type).map(|value| value.to_ascii_lowercase()),
        bbox: parse_bbox(query.bbox.as_deref())?,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        aviation::list_airports(&state.db, &filters, page).await?,
    ))
}

/// One airport with runways and voice frequencies.
pub async fn get_airport(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<AirportDetail>, ApiError> {
    aviation::get_airport(&state.db, id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("airport not found"))
}

/// Approved navaids with ident, type, frequency-range, and bbox filters.
pub async fn list_navaids(
    State(state): State<AppState>,
    Query(query): Query<NavaidQuery>,
) -> Result<Json<Page<Navaid>>, ApiError> {
    validate_frequency_range(query.min_frequency_hz, query.max_frequency_hz)?;

    let filters = NavaidFilters {
        q: normalize(query.q),
        ident: normalize(query.ident).map(|value| value.to_ascii_uppercase()),
        navaid_type: normalize(query.navaid_type).map(|value| value.to_ascii_uppercase()),
        min_frequency_hz: query.min_frequency_hz,
        max_frequency_hz: query.max_frequency_hz,
        bbox: parse_bbox(query.bbox.as_deref())?,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        aviation::list_navaids(&state.db, &filters, page).await?,
    ))
}

/// Approved airspaces with search, class, type, and bbox filters.
pub async fn list_airspaces(
    State(state): State<AppState>,
    Query(query): Query<AirspaceQuery>,
) -> Result<Json<Page<Airspace>>, ApiError> {
    let filters = AirspaceFilters {
        q: normalize(query.q),
        class: normalize(query.class).map(|value| value.to_ascii_uppercase()),
        airspace_type: normalize(query.airspace_type).map(|value| value.to_ascii_uppercase()),
        bbox: parse_bbox(query.bbox.as_deref())?,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        aviation::list_airspaces(&state.db, &filters, page).await?,
    ))
}

fn validate_frequency_range(
    min_frequency_hz: Option<i64>,
    max_frequency_hz: Option<i64>,
) -> Result<(), ApiError> {
    if min_frequency_hz.is_some_and(|value| value <= 0) {
        return Err(ApiError::bad_request(
            "min_frequency_hz must be greater than zero",
        ));
    }
    if max_frequency_hz.is_some_and(|value| value <= 0) {
        return Err(ApiError::bad_request(
            "max_frequency_hz must be greater than zero",
        ));
    }
    if let (Some(min), Some(max)) = (min_frequency_hz, max_frequency_hz)
        && min > max
    {
        return Err(ApiError::bad_request(
            "min_frequency_hz must not exceed max_frequency_hz",
        ));
    }
    Ok(())
}

fn parse_bbox(value: Option<&str>) -> Result<Option<Bbox>, ApiError> {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };

    let parts: Vec<&str> = raw.split(',').collect();
    if parts.len() != 4 {
        return Err(ApiError::bad_request(
            "bbox must be min_lon,min_lat,max_lon,max_lat",
        ));
    }

    let mut coordinates = [0.0_f64; 4];
    for (index, part) in parts.iter().enumerate() {
        let coordinate = part
            .trim()
            .parse::<f64>()
            .map_err(|_| ApiError::bad_request("bbox coordinates must be numbers"))?;
        if !coordinate.is_finite() {
            return Err(ApiError::bad_request("bbox coordinates must be finite"));
        }
        coordinates[index] = coordinate;
    }

    let [min_lon, min_lat, max_lon, max_lat] = coordinates;
    if !(-180.0..=180.0).contains(&min_lon) || !(-180.0..=180.0).contains(&max_lon) {
        return Err(ApiError::bad_request(
            "bbox longitude must be between -180 and 180",
        ));
    }
    if !(-90.0..=90.0).contains(&min_lat) || !(-90.0..=90.0).contains(&max_lat) {
        return Err(ApiError::bad_request(
            "bbox latitude must be between -90 and 90",
        ));
    }
    if min_lon > max_lon || min_lat > max_lat {
        return Err(ApiError::bad_request(
            "bbox minimums must not exceed maximums",
        ));
    }

    Ok(Some(Bbox {
        min_lon,
        min_lat,
        max_lon,
        max_lat,
    }))
}
