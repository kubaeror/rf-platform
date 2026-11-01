//! Live feed administration endpoints.
//!
//! Mounted under the admin router in `lib.rs`, so every route here is
//! admin-only. The handlers only expose operational metadata; source payloads
//! stay internal.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::routing::get;

use crate::AppState;
use crate::db::live;
use crate::error::ApiError;
use crate::models::WorkersResponse;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/admin/workers", get(list_workers))
}

/// Worker heartbeats with derived `age_seconds` and `healthy`.
pub async fn list_workers(
    State(state): State<AppState>,
) -> Result<Json<WorkersResponse>, ApiError> {
    Ok(Json(live::list_workers(&state.db).await?))
}
