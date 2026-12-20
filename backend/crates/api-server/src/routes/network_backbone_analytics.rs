//! Wave 7 gated network backbone analytics JSON endpoint.
//!
//! `GET /api/v1/analytics/network/backbone` is authenticated, current-only
//! (rejects `as_of` with the shared current-data message), source-gated in the
//! database layer and validates optional ISO2 `country`, `route_type` and
//! `status` filters before calling `db::network_backbone_analytics`. GET
//! requests never require CSRF and JSON responses stay `Cache-Control:
//! no-store`.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::network_backbone_analytics;
use crate::error::ApiError;
use crate::models::{NetworkBackboneAnalyticsQuery, NetworkBackboneAnalyticsResponse};

use super::network_routes::{parse_country, parse_route_status, parse_route_type, reject_as_of};

pub fn router() -> Router<AppState> {
    Router::new().route(
        "/api/v1/analytics/network/backbone",
        get(get_backbone_analytics),
    )
}

pub async fn get_backbone_analytics(
    State(state): State<AppState>,
    Query(query): Query<NetworkBackboneAnalyticsQuery>,
) -> Result<Json<NetworkBackboneAnalyticsResponse>, ApiError> {
    reject_as_of(query.as_of)?;
    let country = parse_country(query.country)?;
    let route_type = parse_route_type(query.route_type)?;
    let status = parse_route_status(query.status)?;

    Ok(Json(
        network_backbone_analytics::load_backbone_analytics(
            &state.db,
            country.as_deref(),
            route_type.as_deref(),
            status.as_deref(),
        )
        .await?,
    ))
}
