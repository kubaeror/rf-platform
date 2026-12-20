//! SGP4 satellite pass predictions backed by the TLE stored in `satellites`.
//!
//! The pure propagation and pass math live in `rf_engine::satellite_pass` and
//! are shared with the watchdog bot. TLE lines are never returned by the API.

use chrono::{DateTime, Utc};
use rf_engine::satellite_pass::{Observer, SatelliteTle, compute_passes, tle_is_valid};
use sqlx::PgPool;

use super::query_error;
use crate::error::ApiError;
use crate::models::{GeoPoint, SatellitePassesResponse};

#[derive(Debug, sqlx::FromRow)]
struct SatelliteTleRow {
    name: String,
    tle_line1: Option<String>,
    tle_line2: Option<String>,
    tle_epoch: Option<DateTime<Utc>>,
}

/// Computed passes plus the satellite metadata needed by ICS export.
#[derive(Debug)]
pub struct ComputedSatellitePasses {
    pub satellite_name: String,
    pub response: SatellitePassesResponse,
}

/// Loads one satellite's active TLE, computes passes for the observer, and
/// never exposes the TLE lines in the response.
pub async fn compute_passes_for(
    pool: &PgPool,
    norad_id: i64,
    observer: GeoPoint,
    hours: i32,
    min_elevation_deg: f64,
    limit: usize,
    generated_at: DateTime<Utc>,
) -> Result<ComputedSatellitePasses, ApiError> {
    let row = sqlx::query_as::<_, SatelliteTleRow>(
        "SELECT name, tle_line1, tle_line2, tle_epoch
         FROM satellites
         WHERE norad_cat_id = $1",
    )
    .bind(norad_id)
    .fetch_optional(pool)
    .await
    .map_err(|error| {
        query_error(
            "satellite passes",
            "satellite TLE lookup failed",
            "satellite passes unavailable",
            error,
        )
    })?
    .ok_or_else(|| ApiError::not_found("satellite not found"))?;

    let (Some(tle_line1), Some(tle_line2), Some(_tle_epoch)) =
        (row.tle_line1, row.tle_line2, row.tle_epoch)
    else {
        return Err(ApiError::unprocessable_with_code(
            "satellite_has_no_tle",
            "satellite has no active TLE",
        ));
    };
    if !tle_is_valid(&tle_line1, &tle_line2) {
        return Err(ApiError::unprocessable_with_code(
            "satellite_has_no_tle",
            "satellite has no active TLE",
        ));
    }

    let passes = compute_passes(
        SatelliteTle::new(&tle_line1, &tle_line2),
        Observer {
            lat: observer.lat,
            lon: observer.lon,
        },
        generated_at,
        hours,
        min_elevation_deg,
        limit,
    );

    Ok(ComputedSatellitePasses {
        satellite_name: row.name,
        response: SatellitePassesResponse {
            norad_cat_id: norad_id,
            observer,
            generated_at,
            hours,
            min_elevation_deg,
            passes,
        },
    })
}

/// JSON endpoint helper: computes passes for the current time.
pub async fn get_passes(
    pool: &PgPool,
    norad_id: i64,
    observer: GeoPoint,
    hours: i32,
    min_elevation_deg: f64,
    limit: usize,
) -> Result<SatellitePassesResponse, ApiError> {
    Ok(compute_passes_for(
        pool,
        norad_id,
        observer,
        hours,
        min_elevation_deg,
        limit,
        Utc::now(),
    )
    .await?
    .response)
}
