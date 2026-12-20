//! Phase C4 satellite catalog endpoints.
//!
//! Every route is authenticated and read-only. Positions and map tiles are not
//! part of C4; only the catalog, transponders, and frequency search are served.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::satellite_passes;
use crate::db::satellites::{self, SATELLITE_DIRECTIONS, SATELLITE_STATUSES, SatelliteFilters};
use crate::error::ApiError;
use crate::models::{
    GeoPoint, Page, SatelliteDetail, SatellitePassesQuery, SatellitePassesResponse, SatelliteQuery,
    SatelliteSummary,
};
use crate::routes::{normalize, pagination};

const PASSES_DEFAULT_HOURS: i32 = 24;
const PASSES_MIN_HOURS: i32 = 1;
const PASSES_MAX_HOURS: i32 = 72;
const PASSES_DEFAULT_MIN_ELEVATION_DEG: f64 = 10.0;
const PASSES_DEFAULT_LIMIT: u32 = 20;
const PASSES_MIN_LIMIT: u32 = 1;
const PASSES_MAX_LIMIT: u32 = 50;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/satellites", get(list_satellites))
        .route("/api/v1/satellites/{norad_id}", get(get_satellite))
        .route(
            "/api/v1/satellites/{norad_id}/passes",
            get(get_satellite_passes),
        )
        .route(
            "/api/v1/satellites/{norad_id}/passes.ics",
            get(crate::routes::satellite_ics::get_satellite_passes_ics),
        )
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

/// Validated query parameters shared by the JSON and ICS pass endpoints.
pub(crate) struct ValidatedPassQuery {
    pub observer: GeoPoint,
    pub hours: i32,
    pub min_elevation_deg: f64,
    pub limit: u32,
}

/// Validate `/passes` and `/passes.ics` query parameters identically.
pub(crate) fn validate_pass_query(
    query: SatellitePassesQuery,
) -> Result<ValidatedPassQuery, ApiError> {
    if query.as_of.is_some() {
        return Err(ApiError::bad_request(
            "as_of is not supported for satellite passes",
        ));
    }

    let lat = query
        .lat
        .ok_or_else(|| ApiError::bad_request("lat is required"))?;
    let lon = query
        .lon
        .ok_or_else(|| ApiError::bad_request("lon is required"))?;

    if !lat.is_finite() || !(-90.0..=90.0).contains(&lat) {
        return Err(ApiError::bad_request(
            "lat must be a finite number between -90 and 90",
        ));
    }
    if !lon.is_finite() || !(-180.0..=180.0).contains(&lon) {
        return Err(ApiError::bad_request(
            "lon must be a finite number between -180 and 180",
        ));
    }

    let hours = query.hours.unwrap_or(PASSES_DEFAULT_HOURS);
    if !(PASSES_MIN_HOURS..=PASSES_MAX_HOURS).contains(&hours) {
        return Err(ApiError::bad_request("hours must be between 1 and 72"));
    }

    let min_elevation_deg = query
        .min_elevation_deg
        .unwrap_or(PASSES_DEFAULT_MIN_ELEVATION_DEG);
    if !min_elevation_deg.is_finite() || !(0.0..=90.0).contains(&min_elevation_deg) {
        return Err(ApiError::bad_request(
            "min_elevation_deg must be a finite number between 0 and 90",
        ));
    }

    let limit = query.limit.unwrap_or(PASSES_DEFAULT_LIMIT);
    if !(PASSES_MIN_LIMIT..=PASSES_MAX_LIMIT).contains(&limit) {
        return Err(ApiError::bad_request("limit must be between 1 and 50"));
    }

    Ok(ValidatedPassQuery {
        observer: GeoPoint { lat, lon },
        hours,
        min_elevation_deg,
        limit,
    })
}

/// SGP4 pass predictions for one satellite over the observer's time window.
pub async fn get_satellite_passes(
    State(state): State<AppState>,
    Path(norad_id): Path<i64>,
    Query(query): Query<SatellitePassesQuery>,
) -> Result<Json<SatellitePassesResponse>, ApiError> {
    let parsed = validate_pass_query(query)?;

    Ok(Json(
        satellite_passes::get_passes(
            &state.db,
            norad_id,
            parsed.observer,
            parsed.hours,
            parsed.min_elevation_deg,
            parsed.limit as usize,
        )
        .await?,
    ))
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
