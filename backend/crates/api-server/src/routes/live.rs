//! Live JSON endpoints.
//!
//! Live data is current-state only; every endpoint rejects `as_of`.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;
use uuid::Uuid;

use crate::AppState;
use crate::db::live::{self, RepeaterFilters, SondeFilters, WebSdrFilters};
use crate::db::stations::{Bbox, Pagination};
use crate::error::ApiError;
use crate::models::{
    LiveDetailQuery, LiveRepeaterDetail, LiveRepeaterQuery, LiveRepeaterSummary, LiveSondeDetail,
    LiveSondeDetailQuery, LiveSondeQuery, LiveSondeSummary, LiveSummary, Page, WebSdrQuery,
    WebSdrSummary,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/live/repeaters", get(list_repeaters))
        .route("/api/v1/live/repeaters/{id}", get(get_repeater))
        .route("/api/v1/live/sondes", get(list_sondes))
        .route("/api/v1/live/sondes/{serial}", get(get_sonde))
        .route("/api/v1/live/web-sdrs", get(list_web_sdrs))
        .route("/api/v1/live/summary", get(get_summary))
}

pub async fn list_repeaters(
    State(state): State<AppState>,
    Query(query): Query<LiveRepeaterQuery>,
) -> Result<Json<Page<LiveRepeaterSummary>>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;

    let filters = RepeaterFilters {
        q: normalize(query.q),
        source_type: normalize(query.source_type),
        status: normalize(query.status),
        bbox: parse_bbox(query.bbox.as_deref())?,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(live::list_repeaters(&state.db, &filters, page).await?))
}

pub async fn get_repeater(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(query): Query<LiveDetailQuery>,
) -> Result<Json<LiveRepeaterDetail>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;

    live::get_repeater(&state.db, id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("live repeater not found"))
}

pub async fn list_sondes(
    State(state): State<AppState>,
    Query(query): Query<LiveSondeQuery>,
) -> Result<Json<Page<LiveSondeSummary>>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;

    let filters = SondeFilters {
        q: normalize(query.q),
        status: normalize(query.status),
        bbox: parse_bbox(query.bbox.as_deref())?,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(live::list_sondes(&state.db, &filters, page).await?))
}

pub async fn get_sonde(
    State(state): State<AppState>,
    Path(serial): Path<String>,
    Query(query): Query<LiveSondeDetailQuery>,
) -> Result<Json<LiveSondeDetail>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;

    let hours = query.hours.unwrap_or(2).clamp(1, 6);
    live::get_sonde(&state.db, &serial, hours)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("live sonde not found"))
}

pub async fn list_web_sdrs(
    State(state): State<AppState>,
    Query(query): Query<WebSdrQuery>,
) -> Result<Json<Page<WebSdrSummary>>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;

    let filters = WebSdrFilters {
        status: normalize(query.status),
        bbox: parse_bbox(query.bbox.as_deref())?,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(live::list_web_sdrs(&state.db, &filters, page).await?))
}

pub async fn get_summary(
    State(state): State<AppState>,
    Query(query): Query<LiveDetailQuery>,
) -> Result<Json<LiveSummary>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;

    Ok(Json(live::summary(&state.db).await?))
}

/// Live endpoints do not support time travel.
fn reject_as_of(as_of: Option<&str>) -> Result<(), ApiError> {
    if as_of.is_some() {
        return Err(ApiError::bad_request(
            "as_of is not supported for live data",
        ));
    }

    Ok(())
}

fn normalize(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn pagination(limit: Option<u32>, offset: Option<u32>) -> Pagination {
    Pagination {
        limit: i64::from(limit.unwrap_or(50).clamp(1, 200)),
        offset: i64::from(offset.unwrap_or(0)),
    }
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
