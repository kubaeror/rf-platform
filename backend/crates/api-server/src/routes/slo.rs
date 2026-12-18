//! Read-only admin SLO/data-health endpoint.
//!
//! Mounted under the admin router in `lib.rs`, so `GET /api/v1/admin/slo`
//! requires an authenticated admin session. Reads are not audited themselves
//! and use the existing `rf_api` SELECT grants.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::routing::get;
use chrono::Utc;

use crate::AppState;
use crate::db::slo;
use crate::error::ApiError;
use crate::models::SloResponse;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/admin/slo", get(get_slo))
}

pub async fn get_slo(State(state): State<AppState>) -> Result<Json<SloResponse>, ApiError> {
    Ok(Json(slo::load_slo(&state.db, Utc::now()).await?))
}
