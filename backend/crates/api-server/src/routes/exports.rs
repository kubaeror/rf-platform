//! Station and live repeater export endpoints.
//!
//! Both endpoints are authenticated, read-only, and stream a downloadable
//! attachment rendered by [`crate::export`]. Filters and validation mirror the
//! existing station and live repeater list endpoints; repeater exports are
//! current-only and reject `as_of`.

use axum::Router;
use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderName, HeaderValue};
use axum::response::{Json, Response};
use axum::routing::get;
use chrono::Utc;
use std::collections::HashMap;

use crate::AppState;
use crate::db::exports::{self, RepeaterExportFilters, StationExportFilters};
use crate::error::ApiError;
use crate::export::{self, ExportFormat, REPEATER_EXPORT_COLUMNS, STATION_EXPORT_COLUMNS};
use crate::export_datasets;
use crate::models::{ExportManifestResponse, RepeaterExportQuery, StationExportQuery};
use crate::routes::live::{parse_bbox, reject_as_of};
use crate::routes::normalize;
use crate::routes::stations::parse_as_of;

const DEFAULT_LIMIT: u32 = 1000;
const MAX_LIMIT: u32 = 5000;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/export/stations", get(export_stations))
        .route("/api/v1/export/repeaters", get(export_repeaters))
        .route("/api/v1/export/manifest", get(export_manifest))
        .route("/api/v1/export/dataset", get(export_dataset))
}

/// Complete allowlisted export manifest.
pub async fn export_manifest() -> Json<ExportManifestResponse> {
    Json(export_datasets::manifest(Utc::now()))
}

/// Universal dataset download for one allowlisted resource and format.
pub async fn export_dataset(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    let download = export_datasets::download_dataset(&state.db, &query, Utc::now()).await?;
    export_response(&download.content_type, &download.filename, download.body)
}

pub async fn export_stations(
    State(state): State<AppState>,
    Query(query): Query<StationExportQuery>,
) -> Result<Response, ApiError> {
    let format = ExportFormat::from_query(query.format.as_deref())?;
    let (freq_min_hz, freq_max_hz) = parse_frequencies(query.freq_min_hz, query.freq_max_hz)?;
    let filters = StationExportFilters {
        q: normalize(query.q),
        kind: normalize(query.kind),
        status: normalize(query.status),
        source_type: normalize(query.source_type),
        bbox: parse_bbox(query.bbox.as_deref())?,
        freq_min_hz,
        freq_max_hz,
        as_of: parse_as_of(query.as_of.as_deref())?,
        limit: parse_limit(query.limit)?,
    };

    let filename_date = filters
        .as_of
        .unwrap_or_else(|| Utc::now().date_naive())
        .format("%Y%m%d");
    let rows = exports::export_stations(&state.db, &filters).await?;
    let (content_type, body) =
        export::render_points_with_columns(format, &rows, STATION_EXPORT_COLUMNS)?;
    let filename = format!("rf-stations-{filename_date}.{}", format.extension());
    export_response(&content_type, &filename, body)
}

pub async fn export_repeaters(
    State(state): State<AppState>,
    Query(query): Query<RepeaterExportQuery>,
) -> Result<Response, ApiError> {
    reject_as_of(query.as_of.as_deref())?;
    let format = ExportFormat::from_query(query.format.as_deref())?;
    let filters = RepeaterExportFilters {
        q: normalize(query.q),
        source_type: normalize(query.source_type),
        status: normalize(query.status),
        bbox: parse_bbox(query.bbox.as_deref())?,
        limit: parse_limit(query.limit)?,
    };

    let filename_date = Utc::now().date_naive().format("%Y%m%d");
    let rows = exports::export_repeaters(&state.db, &filters).await?;
    let (content_type, body) =
        export::render_points_with_columns(format, &rows, REPEATER_EXPORT_COLUMNS)?;
    let filename = format!("rf-repeaters-{filename_date}.{}", format.extension());
    export_response(&content_type, &filename, body)
}

pub(crate) fn parse_frequencies(
    min: Option<i64>,
    max: Option<i64>,
) -> Result<(Option<i64>, Option<i64>), ApiError> {
    if min.is_some_and(|value| value < 0) || max.is_some_and(|value| value < 0) {
        return Err(ApiError::bad_request("frequencies must not be negative"));
    }
    if let (Some(min), Some(max)) = (min, max)
        && min > max
    {
        return Err(ApiError::bad_request(
            "freq_min_hz must not exceed freq_max_hz",
        ));
    }

    Ok((min, max))
}

fn parse_limit(value: Option<u32>) -> Result<i64, ApiError> {
    let limit = value.unwrap_or(DEFAULT_LIMIT);

    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(ApiError::bad_request("limit must be between 1 and 5000"));
    }

    Ok(i64::from(limit))
}

fn export_response(content_type: &str, filename: &str, body: String) -> Result<Response, ApiError> {
    let disposition = export::content_disposition(filename);
    let mut response = Response::new(Body::from(body));
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_str(content_type)
            .map_err(|_| ApiError::internal("export response unavailable"))?,
    );
    headers.insert(
        CONTENT_DISPOSITION,
        HeaderValue::from_str(&disposition)
            .map_err(|_| ApiError::internal("export response unavailable"))?,
    );
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    Ok(response)
}
