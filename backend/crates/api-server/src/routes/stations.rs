//! Station list, detail, and history endpoints.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;
use chrono::NaiveDate;
use uuid::Uuid;

use crate::AppState;
use crate::db::stations::{self, Bbox, StationFilters, StationSort};
use crate::error::ApiError;
use crate::models::{
    HistoryItem, Page, StationDetail, StationDetailQuery, StationHistoryQuery, StationListQuery,
    StationSummary,
};
use crate::routes::{normalize, pagination};

/// The earliest date accepted by `as_of`.
const MIN_AS_OF: (i32, u32, u32) = (2026, 1, 1);

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/stations", get(list_stations))
        .route("/api/v1/stations/{id}", get(get_station))
        .route("/api/v1/stations/{id}/history", get(get_station_history))
}

pub async fn list_stations(
    State(state): State<AppState>,
    Query(query): Query<StationListQuery>,
) -> Result<Json<Page<StationSummary>>, ApiError> {
    let filters = StationFilters {
        q: normalize(query.q),
        kind: normalize(query.kind),
        status: normalize(query.status),
        source_type: normalize(query.source_type),
        bbox: parse_bbox(query.bbox.as_deref())?,
        sort: parse_sort(query.sort.as_deref())?,
        as_of: parse_as_of(query.as_of.as_deref())?,
        extended_q: false,
        rank_by_relevance: false,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        stations::list_stations(&state.db, &filters, page).await?,
    ))
}

pub async fn get_station(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(query): Query<StationDetailQuery>,
) -> Result<Json<StationDetail>, ApiError> {
    let as_of = parse_as_of(query.as_of.as_deref())?;

    stations::get_station(&state.db, id, as_of)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("station not found"))
}

pub async fn get_station_history(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(query): Query<StationHistoryQuery>,
) -> Result<Json<Page<HistoryItem>>, ApiError> {
    let page = pagination(query.limit, query.offset);

    stations::list_station_history(&state.db, id, page)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("station not found"))
}

fn parse_sort(value: Option<&str>) -> Result<StationSort, ApiError> {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(StationSort::default());
    };

    StationSort::parse(raw).ok_or_else(|| {
        ApiError::bad_request(format!("sort must be one of {}", StationSort::VALUES))
    })
}

pub(crate) fn parse_as_of(value: Option<&str>) -> Result<Option<NaiveDate>, ApiError> {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };

    let date = NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| ApiError::bad_request("as_of must be a YYYY-MM-DD date"))?;

    let min_as_of = NaiveDate::from_ymd_opt(MIN_AS_OF.0, MIN_AS_OF.1, MIN_AS_OF.2)
        .expect("minimum as_of date is valid");

    if date < min_as_of {
        return Err(ApiError::unprocessable(
            "as_of must be on or after 2026-01-01",
        ));
    }

    Ok(Some(date))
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
