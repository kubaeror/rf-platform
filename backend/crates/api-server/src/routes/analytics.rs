//! Phase D1 coverage analytics endpoint.
//!
//! `GET /api/v1/analytics/coverage` is authenticated and read-only. It returns
//! the current UKE aggregate snapshot: active stations/channels per source,
//! band, operator, and voivodeship, plus quality gaps and enabled/approved
//! worker freshness. No external layer, historical snapshot, or `raw` field is
//! queried.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::routing::get;

use crate::AppState;
use crate::db::analytics;
use crate::error::ApiError;
use crate::models::CoverageResponse;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/analytics/coverage", get(get_coverage))
}

/// The complete current-state coverage snapshot.
pub async fn get_coverage(
    State(state): State<AppState>,
) -> Result<Json<CoverageResponse>, ApiError> {
    Ok(Json(analytics::load_coverage(&state.db).await?))
}
