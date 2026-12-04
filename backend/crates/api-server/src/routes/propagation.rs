//! Phase C9a NOAA SWPC propagation JSON endpoints.
//!
//! Every route is authenticated. The API is read-only: the `noaa-swpc-worker`
//! owns ingestion, and nothing here writes `stations`/`network_sites`.
//!
//! Partial data is a normal state. Missing products render as `null`/empty
//! with `stale` flags, not as a 500.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::propagation::{
    self, ALERTS_DEFAULT_LIMIT, ALERTS_MAX_LIMIT, GRID_DEFAULT_STEP, GRID_MAX_STEP,
    OBSERVATIONS_DEFAULT_HOURS, OBSERVATIONS_DEFAULT_LIMIT, OBSERVATIONS_MAX_LIMIT,
};
use crate::error::ApiError;
use crate::models::{
    PropagationAlertsQuery, PropagationAlertsResponse, PropagationDrapQuery,
    PropagationDrapResponse, PropagationGridQuery, PropagationGridResponse,
    PropagationObservationsQuery, PropagationSeriesResponse, PropagationSourcesResponse,
    PropagationSummary,
};
use crate::routes::normalize;

use super::live::parse_bbox;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/propagation/summary", get(summary))
        .route("/api/v1/propagation/observations", get(observations))
        .route("/api/v1/propagation/alerts", get(alerts))
        .route("/api/v1/propagation/drap", get(drap))
        .route("/api/v1/propagation/drap/grid", get(drap_grid))
        .route("/api/v1/propagation/sources", get(sources))
}

/// Current Kp, scales, solar wind, X-ray, proton, D-RAP, F10.7, and alerts.
pub async fn summary(State(state): State<AppState>) -> Result<Json<PropagationSummary>, ApiError> {
    Ok(Json(propagation::summary(&state.db).await?))
}

/// One scalar product's time series.
pub async fn observations(
    State(state): State<AppState>,
    Query(query): Query<PropagationObservationsQuery>,
) -> Result<Json<PropagationSeriesResponse>, ApiError> {
    let product = normalize(query.product)
        .ok_or_else(|| ApiError::bad_request("product is required"))?
        .to_ascii_lowercase();
    if !propagation::is_known_product(&product) {
        return Err(ApiError::bad_request(format!(
            "unknown propagation product: {product}"
        )));
    }

    let hours = query.hours.unwrap_or(OBSERVATIONS_DEFAULT_HOURS);
    let max_hours = propagation::max_hours_for(&product);
    if hours <= 0 || hours > max_hours {
        return Err(ApiError::bad_request(format!(
            "hours must be between 1 and {max_hours}"
        )));
    }

    let limit = query.limit.unwrap_or(OBSERVATIONS_DEFAULT_LIMIT);
    if limit == 0 || limit > OBSERVATIONS_MAX_LIMIT {
        return Err(ApiError::bad_request(format!(
            "limit must be between 1 and {OBSERVATIONS_MAX_LIMIT}"
        )));
    }

    let component = match normalize(query.component) {
        Some(component) => {
            if !propagation::component_is_valid(&product, &component) {
                return Err(ApiError::bad_request(format!(
                    "component is not valid for {product}: {component}"
                )));
            }
            Some(component)
        }
        None => propagation::default_component(&product).map(str::to_string),
    };

    Ok(Json(
        propagation::observations(
            &state.db,
            &product,
            component.as_deref(),
            hours,
            i64::from(limit),
        )
        .await?,
    ))
}

/// Recent NOAA SWPC alerts, watches, and warnings.
pub async fn alerts(
    State(state): State<AppState>,
    Query(query): Query<PropagationAlertsQuery>,
) -> Result<Json<PropagationAlertsResponse>, ApiError> {
    let limit = query.limit.unwrap_or(ALERTS_DEFAULT_LIMIT);
    if limit == 0 || limit > ALERTS_MAX_LIMIT {
        return Err(ApiError::bad_request(format!(
            "limit must be between 1 and {ALERTS_MAX_LIMIT}"
        )));
    }

    Ok(Json(
        propagation::alerts(&state.db, i64::from(limit)).await?,
    ))
}

/// Nearest D-RAP HAF cell plus the Poland bbox summary.
pub async fn drap(
    State(state): State<AppState>,
    Query(query): Query<PropagationDrapQuery>,
) -> Result<Json<PropagationDrapResponse>, ApiError> {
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

    Ok(Json(propagation::drap(&state.db, lat, lon).await?))
}

/// Clipped/downsampled D-RAP HAF GeoJSON for the map layer.
///
/// `step` is a cell stride multiplier; the effective stride is raised until
/// the FeatureCollection has at most 2,000 cells.
pub async fn drap_grid(
    State(state): State<AppState>,
    Query(query): Query<PropagationGridQuery>,
) -> Result<Json<PropagationGridResponse>, ApiError> {
    let bbox = parse_bbox(query.bbox.as_deref())?;
    let step = query.step.unwrap_or(GRID_DEFAULT_STEP);
    if step == 0 || step > GRID_MAX_STEP {
        return Err(ApiError::bad_request(format!(
            "step must be between 1 and {GRID_MAX_STEP}"
        )));
    }

    Ok(Json(propagation::drap_grid(&state.db, bbox, step).await?))
}

/// Source licence, attribution, and per-product freshness metadata.
pub async fn sources(
    State(state): State<AppState>,
) -> Result<Json<PropagationSourcesResponse>, ApiError> {
    Ok(Json(propagation::sources(&state.db).await?))
}
