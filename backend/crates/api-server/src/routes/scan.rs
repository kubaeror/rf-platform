//! Channel-centric scanner endpoint.
//!
//! Validates the receiver location, radius, frequency range, and filters, then
//! delegates the query and link budget to [`crate::db::scan`].

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;
use chrono::NaiveDate;
use core_models::coords::Coordinate;
use rf_engine::propagation::Receiver;

use crate::AppState;
use crate::db::scan::{self as scan_db, ScanFilters};
use crate::db::stations::Pagination;
use crate::error::ApiError;
use crate::models::{Page, ScanItem, ScanQuery};

/// The earliest date accepted by `as_of`.
const MIN_AS_OF: (i32, u32, u32) = (2026, 1, 1);

const DEFAULT_RADIUS_KM: f64 = 50.0;
const MAX_RADIUS_KM: f64 = 500.0;
const DEFAULT_LIMIT: u32 = 100;
const MAX_LIMIT: u32 = 1000;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/scan", get(scan))
}

pub async fn scan(
    State(state): State<AppState>,
    Query(query): Query<ScanQuery>,
) -> Result<Json<Page<ScanItem>>, ApiError> {
    let (filters, receiver, page) = parse_query(query)?;

    Ok(Json(
        scan_db::scan(&state.db, &filters, receiver, page).await?,
    ))
}

fn parse_query(query: ScanQuery) -> Result<(ScanFilters, Receiver, Pagination), ApiError> {
    let lat = query
        .lat
        .ok_or_else(|| ApiError::bad_request("lat is required"))?;
    let lon = query
        .lon
        .ok_or_else(|| ApiError::bad_request("lon is required"))?;
    let coordinate = Coordinate::new(lat, lon)
        .map_err(|_| ApiError::bad_request("lat and lon must be valid WGS84 coordinates"))?;

    let radius_km = query.radius_km.unwrap_or(DEFAULT_RADIUS_KM);
    if !radius_km.is_finite() || radius_km <= 0.0 {
        return Err(ApiError::bad_request("radius_km must be a positive number"));
    }
    let radius_km = radius_km.min(MAX_RADIUS_KM);

    let freq_min_hz = query.freq_min_hz.unwrap_or(0);
    let freq_max_hz = query.freq_max_hz.unwrap_or(i64::MAX);
    if freq_min_hz < 0 || freq_max_hz < 0 {
        return Err(ApiError::bad_request("frequencies must not be negative"));
    }
    if freq_min_hz > freq_max_hz {
        return Err(ApiError::bad_request(
            "freq_min_hz must not exceed freq_max_hz",
        ));
    }

    let sensitivity_dbm = finite(query.sensitivity_dbm, -100.0, "sensitivity_dbm")?;
    let gain_dbi = finite(query.gain_dbi, 0.0, "gain_dbi")?;
    let loss_db = finite(query.loss_db, 0.0, "loss_db")?;

    let filters = ScanFilters {
        lat: coordinate.lat(),
        lon: coordinate.lon(),
        radius_km,
        freq_min_hz,
        freq_max_hz,
        modulation: normalize(query.modulation),
        status: normalize(query.status),
        source_type: normalize(query.source_type),
        as_of: parse_as_of(query.as_of.as_deref())?,
    };
    let receiver = Receiver {
        sensitivity_dbm,
        antenna_gain_dbi: gain_dbi,
        feedline_loss_db: loss_db,
    };
    let page = Pagination {
        limit: i64::from(query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)),
        offset: i64::from(query.offset.unwrap_or(0)),
    };

    Ok((filters, receiver, page))
}

fn finite(value: Option<f64>, default: f64, name: &str) -> Result<f64, ApiError> {
    match value {
        Some(value) if !value.is_finite() => Err(ApiError::bad_request(format!(
            "{name} must be a finite number"
        ))),
        Some(value) => Ok(value),
        None => Ok(default),
    }
}

fn normalize(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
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
