//! Phase C4 satellite catalog endpoints.
//!
//! Every route is authenticated and read-only. Positions and map tiles are not
//! part of C4; only the catalog, transponders, and frequency search are served.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::satellites::{self, SATELLITE_DIRECTIONS, SATELLITE_STATUSES, SatelliteFilters};
use crate::error::ApiError;
use crate::models::{Page, SatelliteDetail, SatelliteQuery, SatelliteSummary};
use crate::routes::{normalize, pagination};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/satellites", get(list_satellites))
        .route("/api/v1/satellites/{norad_id}", get(get_satellite))
}

/// Satellite list/search. `category` accepts comma-separated CelesTrak group
/// memberships (`active`, `amateur`, `weather`, `stations`).
pub async fn list_satellites(
    State(state): State<AppState>,
    Query(query): Query<SatelliteQuery>,
) -> Result<Json<Page<SatelliteSummary>>, ApiError> {
    let status = normalize(query.status).map(|value| value.to_ascii_uppercase());
    validate_filter(status.as_deref(), &SATELLITE_STATUSES, "status")?;

    let direction = normalize(query.direction)
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_else(|| "any".to_string());
    validate_filter(Some(&direction), &SATELLITE_DIRECTIONS, "direction")?;

    if query.norad_id.is_some_and(|value| value <= 0) {
        return Err(ApiError::bad_request("norad_id must be positive"));
    }
    for (field, value) in [
        ("freq_hz", query.freq_hz),
        ("freq_min_hz", query.freq_min_hz),
        ("freq_max_hz", query.freq_max_hz),
    ] {
        if value.is_some_and(|value| value <= 0) {
            return Err(ApiError::bad_request(format!(
                "{field} must be a positive frequency in hertz"
            )));
        }
    }
    if query.freq_hz.is_some() && (query.freq_min_hz.is_some() || query.freq_max_hz.is_some()) {
        return Err(ApiError::bad_request(
            "use either freq_hz or freq_min_hz/freq_max_hz, not both",
        ));
    }
    if let (Some(min), Some(max)) = (query.freq_min_hz, query.freq_max_hz)
        && min > max
    {
        return Err(ApiError::bad_request(
            "freq_min_hz must not exceed freq_max_hz",
        ));
    }

    let categories = normalize(query.category)
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_ascii_lowercase)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let filters = SatelliteFilters {
        q: normalize(query.q),
        categories,
        status,
        norad_id: query.norad_id,
        freq_hz: query.freq_hz,
        freq_min_hz: query.freq_min_hz,
        freq_max_hz: query.freq_max_hz,
        direction,
        mode: normalize(query.mode),
        has_transponders: query.has_transponders,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        satellites::list_satellites(&state.db, &filters, page).await?,
    ))
}

/// One satellite by NORAD catalog ID, with active transponders first.
pub async fn get_satellite(
    State(state): State<AppState>,
    Path(norad_id): Path<i64>,
) -> Result<Json<SatelliteDetail>, ApiError> {
    satellites::get_satellite(&state.db, norad_id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("satellite not found"))
}

fn validate_filter(value: Option<&str>, allowed: &[&str], field: &str) -> Result<(), ApiError> {
    let Some(value) = value else {
        return Ok(());
    };

    if !allowed.contains(&value) {
        return Err(ApiError::bad_request(format!(
            "{field} must be one of {}",
            allowed.join(", ")
        )));
    }

    Ok(())
}
