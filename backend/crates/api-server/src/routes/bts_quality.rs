//! D15 read-only BTS quality endpoint.
//!
//! Mounted under the admin router, so `GET /api/v1/admin/bts/quality` is
//! admin-only. The route is GET-only: it accepts no body and writes nothing.
//! The snapshot is current-only and never exposes raw source payloads.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::routing::get;

use crate::AppState;
use crate::db::bts_quality;
use crate::error::ApiError;
use crate::models::BtsQualityResponse;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/admin/bts/quality", get(get_quality))
}

/// The current D15 BTS quality snapshot: totals, ratios, fixed buckets,
/// freshness, and the newest `bts-matcher` runs.
pub async fn get_quality(
    State(state): State<AppState>,
) -> Result<Json<BtsQualityResponse>, ApiError> {
    Ok(Json(bts_quality::load_bts_quality(&state.db).await?))
}
