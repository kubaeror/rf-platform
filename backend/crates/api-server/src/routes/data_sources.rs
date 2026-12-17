//! Public data-source catalog endpoint.
//!
//! `GET /api/v1/data-sources` is mounted in the protected router and is
//! available to every authenticated user (not just admins). It returns the
//! allowlisted catalog metadata only and never exposes secret/internal fields.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::routing::get;

use crate::AppState;
use crate::db::data_sources;
use crate::error::ApiError;
use crate::models::DataSourcesResponse;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/data-sources", get(list_data_sources))
}

/// List every curated source with safe licence and freshness metadata.
pub async fn list_data_sources(
    State(state): State<AppState>,
) -> Result<Json<DataSourcesResponse>, ApiError> {
    Ok(Json(data_sources::list_data_sources(&state.db).await?))
}
