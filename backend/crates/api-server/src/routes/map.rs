//! Authenticated Mapbox Vector Tile endpoints.

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH, VARY};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use chrono::NaiveDate;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::AppState;
use crate::db::tiles::{self, TileCoords, TileLayer};
use crate::error::ApiError;

/// The earliest date accepted by `as_of`.
const MIN_AS_OF: (i32, u32, u32) = (2026, 1, 1);

const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";

/// Live tiles change with every ingest, so they are only briefly cacheable.
const LIVE_CACHE_CONTROL: &str = "private, max-age=60";

/// Live-feed tiles change on a shorter polling cadence.
const LIVE_LAYER_CACHE_CONTROL: &str = "private, max-age=30";

/// Historical tiles are immutable snapshots.
const HISTORICAL_CACHE_CONTROL: &str = "private, max-age=86400, immutable";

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
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let layer =
        TileLayer::from_str(&layer).ok_or_else(|| ApiError::bad_request("unknown tile layer"))?;
    let coords = TileCoords::new(
        parse_coordinate("z", &z)?,
        parse_coordinate("x", &x)?,
        parse_coordinate("y", y.strip_suffix(".mvt").unwrap_or(&y))?,
    )?;
    if layer.is_live() && query.as_of.is_some() {
        return Err(ApiError::bad_request(
            "as_of is not supported for live data",
        ));
    }
    let as_of = parse_as_of(query.as_of.as_deref())?;

    let tile = tiles::tile(&state.db, layer, coords, as_of).await?;

    let etag = format!("\"{}\"", hex::encode(Sha256::digest(&tile)));
    let cache_control = if layer.is_live() {
        LIVE_LAYER_CACHE_CONTROL
    } else if as_of.is_some() {
        HISTORICAL_CACHE_CONTROL
    } else {
        LIVE_CACHE_CONTROL
    };

    if if_none_match_matches(&headers, &etag) {
        return Ok((
            StatusCode::NOT_MODIFIED,
            [
                (ETAG, etag.as_str()),
                (CACHE_CONTROL, cache_control),
                (VARY, "Cookie"),
            ],
        )
            .into_response());
    }

    Ok((
        [
            (CONTENT_TYPE, MVT_CONTENT_TYPE),
            (ETAG, etag.as_str()),
            (CACHE_CONTROL, cache_control),
            (VARY, "Cookie"),
        ],
        tile,
    )
        .into_response())
}

/// Returns true when an `If-None-Match` header lists the given ETag or `*`.
///
/// Weak validators (`W/"..."`) compare equal to the strong validator for the
/// same representation, so the `W/` prefix is ignored.
fn if_none_match_matches(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get(IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value.split(',').map(str::trim).any(|candidate| {
                let candidate = candidate.strip_prefix("W/").unwrap_or(candidate);
                candidate == etag || candidate == "*"
            })
        })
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
