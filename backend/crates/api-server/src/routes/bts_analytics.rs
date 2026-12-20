//! Wave 5 derived BTS analytics endpoint.
//!
//! `GET /api/v1/analytics/bts` is authenticated, read-only, and current-only.
//! It reports aggregates over `bts_sites`/`bts_site_members` gated by the
//! `BTS_MATCH` source; a disabled or unapproved source answers 200 with
//! `gated=true` and zero/empty aggregates instead of an error. `raw` tables and
//! payloads are never read or exposed.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::bts_analytics;
use crate::error::ApiError;
use crate::models::{BtsAnalyticsQuery, BtsAnalyticsResponse};

pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/analytics/bts", get(get_bts_analytics))
}

/// Current derived BTS analytics snapshot.
pub async fn get_bts_analytics(
    State(state): State<AppState>,
    Query(query): Query<BtsAnalyticsQuery>,
) -> Result<Json<BtsAnalyticsResponse>, ApiError> {
    if query.as_of.is_some() {
        return Err(ApiError::bad_request(
            "as_of is not supported for current data",
        ));
    }

    Ok(Json(bts_analytics::load_bts_analytics(&state.db).await?))
}
