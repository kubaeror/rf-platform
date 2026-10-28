//! Authenticated Mapbox Vector Tile endpoints.

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::header::CONTENT_TYPE;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use chrono::NaiveDate;
use serde::Deserialize;

use crate::AppState;
use crate::db::tiles::{self, TileCoords, TileLayer};
use crate::error::ApiError;

/// The earliest date accepted by `as_of`.
const MIN_AS_OF: (i32, u32, u32) = (2026, 1, 1);

const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";

#[derive(Debug, Deserialize)]
pub struct TileQuery {
    pub as_of: Option<String>,
}

pub fn router() -> Router<AppState> {
    // Axum 0.8 does not accept a static `.mvt` suffix in the pattern, so the
    // final segment is parsed with an optional suffix in `get_tile`.
    Router::new().route("/api/v1/map/tiles/{layer}/{z}/{x}/{y}", get(get_tile))
}

pub async fn get_tile(
    State(state): State<AppState>,
    Path((layer, z, x, y)): Path<(String, String, String, String)>,
    Query(query): Query<TileQuery>,
) -> Result<Response, ApiError> {
    let layer =
        TileLayer::from_str(&layer).ok_or_else(|| ApiError::bad_request("unknown tile layer"))?;
    let coords = TileCoords::new(
        parse_coordinate("z", &z)?,
        parse_coordinate("x", &x)?,
        parse_coordinate("y", y.strip_suffix(".mvt").unwrap_or(&y))?,
    )?;
    let as_of = parse_as_of(query.as_of.as_deref())?;

    let tile = tiles::tile(&state.db, layer, coords, as_of).await?;

    Ok(([(CONTENT_TYPE, MVT_CONTENT_TYPE)], tile).into_response())
}

fn parse_coordinate(name: &str, value: &str) -> Result<u32, ApiError> {
    value
        .parse::<u32>()
        .map_err(|_| ApiError::bad_request(format!("{name} must be a non-negative integer")))
}

fn parse_as_of(value: Option<&str>) -> Result<Option<NaiveDate>, ApiError> {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };

    let date = NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| ApiError::bad_request("as_of must be a YYYY-MM-DD date"))?;

    let min_as_of = NaiveDate::from_ymd_opt(MIN_AS_OF.0, MIN_AS_OF.1, MIN_AS_OF.2)
        .expect("minimum as_of date is valid");

    if date < min_as_of {
        return Err(ApiError::unprocessable(
            "as_of must be on or after 2026-01-01",
        ));
    }

    Ok(Some(date))
}
