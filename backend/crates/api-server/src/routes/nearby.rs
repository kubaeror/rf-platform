//! Phase D3 station-to-external “nearby” endpoint.
//!
//! `GET /api/v1/stations/{id}/nearby` is authenticated and current-only. The
//! radius is bounded to 100–50 000 m, `limit` to 1–100 total items across
//! groups, and `as_of` is rejected. An unknown station is a 404; a station
//! without coordinates is an explicit empty 200.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;
use uuid::Uuid;

use crate::AppState;
use crate::db::nearby;
use crate::error::ApiError;
use crate::models::{NearbyQuery, NearbyResponse};

/// Default search radius in metres.
pub const DEFAULT_RADIUS_M: u32 = 5_000;
/// Smallest accepted radius.
pub const MIN_RADIUS_M: u32 = 100;
/// Largest accepted radius.
pub const MAX_RADIUS_M: u32 = 50_000;
/// Default total item cap.
pub const DEFAULT_LIMIT: u32 = 50;
/// Largest total item cap.
pub const MAX_LIMIT: u32 = 100;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/stations/{id}/nearby", get(get_nearby))
}

/// Current external features within the requested radius of one station.
pub async fn get_nearby(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(query): Query<NearbyQuery>,
) -> Result<Json<NearbyResponse>, ApiError> {
    if query.as_of.is_some() {
        return Err(ApiError::bad_request(
            "as_of is not supported for current data",
        ));
    }

    let radius_m = query.radius_m.unwrap_or(DEFAULT_RADIUS_M);
    if !(MIN_RADIUS_M..=MAX_RADIUS_M).contains(&radius_m) {
        return Err(ApiError::bad_request(
            "radius_m must be between 100 and 50000",
        ));
    }

    let limit = query.limit.unwrap_or(DEFAULT_LIMIT);
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(ApiError::bad_request("limit must be between 1 and 100"));
    }

    nearby::load_nearby(&state.db, id, radius_m, limit)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("station not found"))
}

#[cfg(test)]
mod tests {
    use super::{MAX_LIMIT, MAX_RADIUS_M, MIN_RADIUS_M};

    #[test]
    fn nearby_bounds_are_the_documented_values() {
        assert_eq!(MIN_RADIUS_M, 100);
        assert_eq!(MAX_RADIUS_M, 50_000);
        assert_eq!(MAX_LIMIT, 100);
    }
}
