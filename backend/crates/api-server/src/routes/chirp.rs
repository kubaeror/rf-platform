//! CHIRP CSV export endpoint.
//!
//! Validates the station id and bbox filters from the station list plus a
//! frequency range and a row limit, then delegates the query and CSV rendering
//! to [`crate::db::chirp`]. The response is an attachment named after the
//! requested `as_of` date, or the current UTC date.

use axum::Router;
use axum::extract::{Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use chrono::{NaiveDate, Utc};
use core_models::coords::Coordinate;
use serde::Deserialize;
use uuid::Uuid;

use crate::AppState;
use crate::db::chirp::{self, ChirpFilters};
use crate::db::stations::Bbox;
use crate::error::ApiError;

/// The earliest date accepted by `as_of`.
const MIN_AS_OF: (i32, u32, u32) = (2026, 1, 1);

const DEFAULT_LIMIT: u32 = 1000;
const MAX_LIMIT: u32 = 5000;
const MAX_RADIUS_KM: f64 = 500.0;

const CSV_CONTENT_TYPE: &str = "text/csv; charset=utf-8";

#[derive(Debug, Deserialize)]
pub struct ChirpQuery {
    pub bbox: Option<String>,
    pub station_ids: Option<String>,
    pub freq_min_hz: Option<i64>,
    pub freq_max_hz: Option<i64>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub radius_km: Option<f64>,
    pub modulation: Option<String>,
    pub status: Option<String>,
    pub source_type: Option<String>,
}

pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/export/chirp", get(export_chirp))
}

pub async fn export_chirp(
    State(state): State<AppState>,
    Query(query): Query<ChirpQuery>,
) -> Result<Response, ApiError> {
    let filters = parse_query(query)?;
    let filename_date = filters
        .as_of
        .unwrap_or_else(|| Utc::now().date_naive())
        .format("%Y%m%d");
    let disposition = format!("attachment; filename=\"rf-chirp-{filename_date}.csv\"");

    let csv = chirp::export_csv(&state.db, &filters).await?;

    Ok((
        [
            (CONTENT_TYPE, CSV_CONTENT_TYPE),
            (CONTENT_DISPOSITION, disposition.as_str()),
        ],
        csv,
    )
        .into_response())
}

fn parse_query(query: ChirpQuery) -> Result<ChirpFilters, ApiError> {
    let (freq_min_hz, freq_max_hz) = parse_frequencies(query.freq_min_hz, query.freq_max_hz)?;
    let radius = parse_radius(query.lat, query.lon, query.radius_km)?;

    Ok(ChirpFilters {
        station_ids: parse_station_ids(query.station_ids.as_deref())?,
        bbox: parse_bbox(query.bbox.as_deref())?,
        freq_min_hz,
        freq_max_hz,
        as_of: parse_as_of(query.as_of.as_deref())?,
        limit: parse_limit(query.limit)?,
        lat: radius.map(|radius| radius.lat),
        lon: radius.map(|radius| radius.lon),
        radius_km: radius.map(|radius| radius.radius_km),
        modulation: normalize(query.modulation),
        status: normalize(query.status),
        source_type: normalize(query.source_type),
    })
}

/// The scanner's radius filters are an all-or-none group: a partial group
/// would silently export everything instead of the requested neighbourhood.
#[derive(Debug, Clone, Copy)]
struct RadiusFilter {
    lat: f64,
    lon: f64,
    radius_km: f64,
}

fn parse_radius(
    lat: Option<f64>,
    lon: Option<f64>,
    radius_km: Option<f64>,
) -> Result<Option<RadiusFilter>, ApiError> {
    match (lat, lon, radius_km) {
        (None, None, None) => Ok(None),
        (Some(lat), Some(lon), Some(radius_km)) => {
            Coordinate::new(lat, lon).map_err(|_| {
                ApiError::bad_request("lat and lon must be valid WGS84 coordinates")
            })?;
            if !radius_km.is_finite() || radius_km <= 0.0 {
                return Err(ApiError::bad_request("radius_km must be a positive number"));
            }
            if radius_km > MAX_RADIUS_KM {
                return Err(ApiError::bad_request("radius_km must not exceed 500"));
            }

            Ok(Some(RadiusFilter {
                lat,
                lon,
                radius_km,
            }))
        }
        _ => Err(ApiError::bad_request(
            "lat, lon, and radius_km must be provided together",
        )),
    }
}

fn normalize(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn parse_station_ids(value: Option<&str>) -> Result<Option<Vec<Uuid>>, ApiError> {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };

    let mut ids = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let id = Uuid::parse_str(part)
            .map_err(|_| ApiError::bad_request("station_ids must be comma-separated UUIDs"))?;
        ids.push(id);
    }

    Ok((!ids.is_empty()).then_some(ids))
}

fn parse_frequencies(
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

    if limit == 0 {
        return Err(ApiError::unprocessable("limit must be at least 1"));
    }
    if limit > MAX_LIMIT {
        return Err(ApiError::unprocessable("limit must not exceed 5000"));
    }

    Ok(i64::from(limit))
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

fn parse_bbox(value: Option<&str>) -> Result<Option<Bbox>, ApiError> {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };

    let parts: Vec<&str> = raw.split(',').collect();
    if parts.len() != 4 {
        return Err(ApiError::bad_request(
            "bbox must be min_lon,min_lat,max_lon,max_lat",
        ));
    }

    let mut coordinates = [0.0_f64; 4];
    for (index, part) in parts.iter().enumerate() {
        let coordinate = part
            .trim()
            .parse::<f64>()
            .map_err(|_| ApiError::bad_request("bbox coordinates must be numbers"))?;
        if !coordinate.is_finite() {
            return Err(ApiError::bad_request("bbox coordinates must be finite"));
        }
        coordinates[index] = coordinate;
    }

    let [min_lon, min_lat, max_lon, max_lat] = coordinates;
    if !(-180.0..=180.0).contains(&min_lon) || !(-180.0..=180.0).contains(&max_lon) {
        return Err(ApiError::bad_request(
            "bbox longitude must be between -180 and 180",
        ));
    }
    if !(-90.0..=90.0).contains(&min_lat) || !(-90.0..=90.0).contains(&max_lat) {
        return Err(ApiError::bad_request(
            "bbox latitude must be between -90 and 90",
        ));
    }
    if min_lon > max_lon || min_lat > max_lat {
        return Err(ApiError::bad_request(
            "bbox minimums must not exceed maximums",
        ));
    }

    Ok(Some(Bbox {
        min_lon,
        min_lat,
        max_lon,
        max_lat,
    }))
}
