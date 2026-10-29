//! Station-to-point line-of-sight endpoint.
//!
//! Validates the station, channel, target location, target height, and receiver,
//! then delegates the load and computation to [`crate::db::los`].

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;
use chrono::NaiveDate;
use core_models::coords::Coordinate;
use rf_engine::propagation::Receiver;
use uuid::Uuid;

use crate::AppState;
use crate::db::los::{self as los_db, LosRequest};
use crate::error::ApiError;
use crate::models::{LosQuery, LosResponse};

/// The earliest date accepted by `as_of`.
const MIN_AS_OF: (i32, u32, u32) = (2026, 1, 1);

pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/los", get(los))
}

pub async fn los(
    State(state): State<AppState>,
    Query(query): Query<LosQuery>,
) -> Result<Json<LosResponse>, ApiError> {
    let request = parse_query(query)?;

    Ok(Json(los_db::los(&state.db, &request).await?))
}

fn parse_query(query: LosQuery) -> Result<LosRequest, ApiError> {
    let station_id = required(query.station_id.as_deref(), "station_id")?;
    let station_id = Uuid::parse_str(station_id)
        .map_err(|_| ApiError::bad_request("station_id must be a UUID"))?;

    let (channel_id, channel_key) =
        parse_channel(query.channel_id.as_deref(), query.channel_key.as_deref())?;

    let lat = query
        .lat
        .ok_or_else(|| ApiError::bad_request("lat is required"))?;
    let lon = query
        .lon
        .ok_or_else(|| ApiError::bad_request("lon is required"))?;
    let target = Coordinate::new(lat, lon)
        .map_err(|_| ApiError::bad_request("lat and lon must be valid WGS84 coordinates"))?;

    let target_height_m = query
        .target_height_m
        .ok_or_else(|| ApiError::bad_request("target_height_m is required"))?;
    if !target_height_m.is_finite() || target_height_m < 0.0 {
        return Err(ApiError::bad_request(
            "target_height_m must be a non-negative finite number",
        ));
    }

    let sensitivity_dbm = finite(query.sensitivity_dbm, -100.0, "sensitivity_dbm")?;
    let gain_dbi = finite(query.gain_dbi, 0.0, "gain_dbi")?;
    let loss_db = finite(query.loss_db, 0.0, "loss_db")?;

    Ok(LosRequest {
        station_id,
        channel_id,
        channel_key,
        target,
        target_height_m,
        receiver: Receiver {
            sensitivity_dbm,
            antenna_gain_dbi: gain_dbi,
            feedline_loss_db: loss_db,
        },
        as_of: parse_as_of(query.as_of.as_deref())?,
    })
}

fn required<'a>(value: Option<&'a str>, name: &str) -> Result<&'a str, ApiError> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request(format!("{name} is required")))
}

/// Resolve exactly one channel identifier. An empty value counts as absent,
/// matching the other query parameters.
fn parse_channel(
    channel_id: Option<&str>,
    channel_key: Option<&str>,
) -> Result<(Option<i64>, Option<String>), ApiError> {
    let channel_id = channel_id.map(str::trim).filter(|value| !value.is_empty());
    let channel_key = channel_key.map(str::trim).filter(|value| !value.is_empty());

    match (channel_id, channel_key) {
        (Some(_), Some(_)) | (None, None) => Err(ApiError::bad_request(
            "exactly one of channel_id or channel_key is required",
        )),
        (Some(raw), None) => {
            let id = raw
                .parse::<i64>()
                .ok()
                .filter(|value| *value > 0)
                .ok_or_else(|| ApiError::bad_request("channel_id must be a positive integer"))?;
            Ok((Some(id), None))
        }
        (None, Some(key)) => Ok((None, Some(key.to_string()))),
    }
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
