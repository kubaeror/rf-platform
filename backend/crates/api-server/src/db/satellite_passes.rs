//! SGP4 satellite pass predictions.
//!
//! Passes are computed locally from the TLE stored in `satellites`; the TLE
//! lines themselves are never returned by the API.

use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;

use super::query_error;
use super::satellite_positions::{SatelliteTle, geodetic_to_ecef, tle_propagator};
use crate::error::ApiError;
use crate::models::{GeoPoint, SatellitePass, SatellitePassesResponse};

/// Sampling cadence for elevation crossings.
const PASS_STEP_SECONDS: f64 = 10.0;
/// Golden-section iterations used to refine the time of maximum elevation.
const MAX_REFINEMENT_ITERATIONS: usize = 30;

#[derive(Debug, Clone, Copy)]
struct Look {
    elevation_deg: f64,
    azimuth_deg: f64,
}

struct Observer {
    ecef_km: [f64; 3],
    sin_lat: f64,
    cos_lat: f64,
    sin_lon: f64,
    cos_lon: f64,
}

impl Observer {
    fn new(point: GeoPoint) -> Option<Self> {
        if !point.lat.is_finite()
            || !point.lon.is_finite()
            || !(-90.0..=90.0).contains(&point.lat)
            || !(-180.0..=180.0).contains(&point.lon)
        {
            return None;
        }

        let lat = point.lat.to_radians();
        let lon = point.lon.to_radians();
        let (sin_lat, cos_lat) = lat.sin_cos();
        let (sin_lon, cos_lon) = lon.sin_cos();
        Some(Self {
            ecef_km: geodetic_to_ecef(point.lat, point.lon),
            sin_lat,
            cos_lat,
            sin_lon,
            cos_lon,
        })
    }

    fn look_at(&self, satellite_ecef_km: [f64; 3]) -> Look {
        let dx = satellite_ecef_km[0] - self.ecef_km[0];
        let dy = satellite_ecef_km[1] - self.ecef_km[1];
        let dz = satellite_ecef_km[2] - self.ecef_km[2];

        let east = -self.sin_lon * dx + self.cos_lon * dy;
        let north = -self.sin_lat * self.cos_lon * dx - self.sin_lat * self.sin_lon * dy
            + self.cos_lat * dz;
        let up =
            self.cos_lat * self.cos_lon * dx + self.cos_lat * self.sin_lon * dy + self.sin_lat * dz;

        let elevation_deg = up.atan2(east.hypot(north)).to_degrees();
        let mut azimuth_deg = east.atan2(north).to_degrees();
        if azimuth_deg < 0.0 {
            azimuth_deg += 360.0;
        }
        if azimuth_deg >= 360.0 {
            azimuth_deg -= 360.0;
        }

        Look {
            elevation_deg,
            azimuth_deg,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ActivePass {
    aos_offset: f64,
    aos_azimuth_deg: f64,
    max_offset: f64,
    max_elevation_deg: f64,
    max_azimuth_deg: f64,
}

/// Computes all complete satellite passes above `min_elevation_deg` during the
/// `hours` window starting at `start`, returning at most `limit` earliest
/// passes. Invalid arguments or a malformed TLE yield an empty list.
///
/// Elevation is sampled every 10 s; horizon crossings are linearly
/// interpolated and the maximum elevation time is refined with golden-section
/// search. A pass already in progress at `start` (AOS before the window) and a
/// pass without a LOS inside the window are discarded.
pub fn compute_passes(
    tle: SatelliteTle<'_>,
    observer: GeoPoint,
    start: DateTime<Utc>,
    hours: i32,
    min_elevation_deg: f64,
    limit: usize,
) -> Vec<SatellitePass> {
    let Some(propagate) = tle_propagator(tle.line1, tle.line2) else {
        return Vec::new();
    };
    compute_passes_with_propagator(&propagate, observer, start, hours, min_elevation_deg, limit)
}

fn compute_passes_with_propagator(
    propagate: &impl Fn(DateTime<Utc>) -> Option<[f64; 3]>,
    observer: GeoPoint,
    start: DateTime<Utc>,
    hours: i32,
    min_elevation_deg: f64,
    limit: usize,
) -> Vec<SatellitePass> {
    if hours <= 0
        || limit == 0
        || !min_elevation_deg.is_finite()
        || !(0.0..=90.0).contains(&min_elevation_deg)
    {
        return Vec::new();
    }
    let Some(observer) = Observer::new(observer) else {
        return Vec::new();
    };

    let total_seconds = f64::from(hours) * 3600.0;
    let steps = (total_seconds / PASS_STEP_SECONDS).round() as i64;
    let mut previous: Option<(f64, Look)> = None;
    let mut active: Option<ActivePass> = None;
    let mut passes = Vec::new();

    for step in 0..=steps {
        if passes.len() >= limit {
            break;
        }

        let offset = step as f64 * PASS_STEP_SECONDS;
        let Some(look) = look_at_offset(&propagate, &observer, start, offset) else {
            continue;
        };
        let above = look.elevation_deg >= min_elevation_deg;

        if let Some((previous_offset, previous_look)) = previous {
            let previous_above = previous_look.elevation_deg >= min_elevation_deg;

            if !previous_above && above && active.is_none() {
                let aos_offset = interpolate_crossing(
                    previous_offset,
                    previous_look.elevation_deg,
                    offset,
                    look.elevation_deg,
                    min_elevation_deg,
                );
                let aos_look =
                    look_at_offset(&propagate, &observer, start, aos_offset).unwrap_or(look);
                active = Some(ActivePass {
                    aos_offset,
                    aos_azimuth_deg: aos_look.azimuth_deg,
                    max_offset: offset,
                    max_elevation_deg: look.elevation_deg,
                    max_azimuth_deg: look.azimuth_deg,
                });
            } else if previous_above
                && !above
                && let Some(pass) = active.take()
            {
                let los_offset = interpolate_crossing(
                    previous_offset,
                    previous_look.elevation_deg,
                    offset,
                    look.elevation_deg,
                    min_elevation_deg,
                );
                let los_look =
                    look_at_offset(&propagate, &observer, start, los_offset).unwrap_or(look);
                if pass.aos_offset >= 0.0
                    && pass.aos_offset <= total_seconds
                    && los_offset >= pass.aos_offset
                    && los_offset <= total_seconds
                {
                    passes.push(finalize_pass(
                        &propagate,
                        &observer,
                        start,
                        pass,
                        los_offset,
                        los_look.azimuth_deg,
                    ));
                }
            }
        }

        if let Some(pass) = active.as_mut()
            && above
            && look.elevation_deg > pass.max_elevation_deg
        {
            pass.max_offset = offset;
            pass.max_elevation_deg = look.elevation_deg;
            pass.max_azimuth_deg = look.azimuth_deg;
        }

        previous = Some((offset, look));
    }

    passes
}

fn time_at_offset(start: DateTime<Utc>, offset_seconds: f64) -> DateTime<Utc> {
    start + Duration::milliseconds((offset_seconds * 1000.0).round() as i64)
}

fn look_at_offset(
    propagate: &impl Fn(DateTime<Utc>) -> Option<[f64; 3]>,
    observer: &Observer,
    start: DateTime<Utc>,
    offset_seconds: f64,
) -> Option<Look> {
    let ecef = propagate(time_at_offset(start, offset_seconds))?;
    Some(observer.look_at(ecef))
}

fn interpolate_crossing(t0: f64, e0: f64, t1: f64, e1: f64, threshold: f64) -> f64 {
    let denominator = e1 - e0;
    if denominator.abs() < 1e-12 {
        return t1;
    }
    let fraction = ((threshold - e0) / denominator).clamp(0.0, 1.0);
    t0 + (t1 - t0) * fraction
}

fn finalize_pass(
    propagate: &impl Fn(DateTime<Utc>) -> Option<[f64; 3]>,
    observer: &Observer,
    start: DateTime<Utc>,
    pass: ActivePass,
    los_offset: f64,
    los_azimuth_deg: f64,
) -> SatellitePass {
    let lower = (pass.max_offset - PASS_STEP_SECONDS).max(pass.aos_offset);
    let upper = (pass.max_offset + PASS_STEP_SECONDS).min(los_offset);
    let fallback_look = Look {
        elevation_deg: pass.max_elevation_deg,
        azimuth_deg: pass.max_azimuth_deg,
    };
    let (max_offset, max_look) = refine_maximum(
        propagate,
        observer,
        start,
        lower,
        upper,
        pass.max_offset,
        fallback_look,
    );

    let aos_at = time_at_offset(start, pass.aos_offset);
    let los_at = time_at_offset(start, los_offset);
    let max_elevation_at = time_at_offset(start, max_offset);

    SatellitePass {
        aos_at,
        los_at,
        max_elevation_at,
        max_elevation_deg: max_look.elevation_deg,
        aos_azimuth_deg: pass.aos_azimuth_deg,
        los_azimuth_deg,
        max_azimuth_deg: max_look.azimuth_deg,
        duration_secs: (los_at - aos_at).num_seconds().max(0),
    }
}

fn refine_maximum(
    propagate: &impl Fn(DateTime<Utc>) -> Option<[f64; 3]>,
    observer: &Observer,
    start: DateTime<Utc>,
    lower: f64,
    upper: f64,
    fallback_offset: f64,
    fallback_look: Look,
) -> (f64, Look) {
    let mut best_offset = fallback_offset;
    let mut best_look = fallback_look;

    if upper <= lower {
        return (best_offset, best_look);
    }

    let inverse_phi = (5.0_f64.sqrt() - 1.0) / 2.0;
    let mut a = lower;
    let mut b = upper;
    let mut c = b - inverse_phi * (b - a);
    let mut d = a + inverse_phi * (b - a);
    let mut fc = look_at_offset(propagate, observer, start, c);
    let mut fd = look_at_offset(propagate, observer, start, d);

    for _ in 0..MAX_REFINEMENT_ITERATIONS {
        let (Some(fc_look), Some(fd_look)) = (fc, fd) else {
            break;
        };
        if fc_look.elevation_deg > fd_look.elevation_deg {
            b = d;
            d = c;
            fd = fc;
            c = b - inverse_phi * (b - a);
            fc = look_at_offset(propagate, observer, start, c);
        } else {
            a = c;
            c = d;
            fc = fd;
            d = a + inverse_phi * (b - a);
            fd = look_at_offset(propagate, observer, start, d);
        }
    }

    for (offset, look) in [
        (c, fc),
        (d, fd),
        (
            (a + b) / 2.0,
            look_at_offset(propagate, observer, start, (a + b) / 2.0),
        ),
    ] {
        if let Some(look) = look
            && look.elevation_deg > best_look.elevation_deg
        {
            best_offset = offset;
            best_look = look;
        }
    }

    (best_offset, best_look)
}

#[derive(Debug, sqlx::FromRow)]
struct SatelliteTleRow {
    tle_line1: Option<String>,
    tle_line2: Option<String>,
    tle_epoch: Option<DateTime<Utc>>,
}

/// Loads one satellite's active TLE, computes passes for the observer, and
/// never exposes the TLE lines in the response.
pub async fn get_passes(
    pool: &PgPool,
    norad_id: i64,
    observer: GeoPoint,
    hours: i32,
    min_elevation_deg: f64,
    limit: usize,
) -> Result<SatellitePassesResponse, ApiError> {
    let row = sqlx::query_as::<_, SatelliteTleRow>(
        "SELECT tle_line1, tle_line2, tle_epoch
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
    let Some(propagate) = tle_propagator(&tle_line1, &tle_line2) else {
        return Err(ApiError::unprocessable_with_code(
            "satellite_has_no_tle",
            "satellite has no active TLE",
        ));
    };

    let generated_at = Utc::now();
    let passes = compute_passes_with_propagator(
        &propagate,
        observer,
        generated_at,
        hours,
        min_elevation_deg,
        limit,
    );

    Ok(SatellitePassesResponse {
        norad_cat_id: norad_id,
        observer,
        generated_at,
        hours,
        min_elevation_deg,
        passes,
    })
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, TimeZone, Utc};

    use super::compute_passes;
    use crate::db::satellite_positions::SatelliteTle;
    use crate::models::GeoPoint;

    const ISS_LINE1: &str = "1 25544U 98067A   08264.51782528 -.00002182  00000-0 -11606-4 0  2927";
    const ISS_LINE2: &str = "2 25544  51.6416 247.4627 0006703 130.5360 325.0288 15.72125391563537";

    fn iss_epoch() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2008, 9, 20, 12, 25, 40)
            .single()
            .expect("valid epoch")
    }

    fn warsaw() -> GeoPoint {
        GeoPoint {
            lat: 52.2297,
            lon: 21.0122,
        }
    }

    fn assert_within_seconds(actual: DateTime<Utc>, expected: DateTime<Utc>, tolerance: i64) {
        let delta = (actual - expected).num_seconds().abs();
        assert!(
            delta <= tolerance,
            "expected {actual} within {tolerance}s of {expected} (delta {delta}s)"
        );
    }

    #[test]
    fn compute_passes_finds_the_known_iss_pass_over_warsaw() {
        let passes = compute_passes(
            SatelliteTle::new(ISS_LINE1, ISS_LINE2),
            warsaw(),
            iss_epoch(),
            24,
            10.0,
            20,
        );

        assert!(
            !passes.is_empty(),
            "the fixed ISS TLE has passes over Warsaw"
        );
        assert!(
            (3..=5).contains(&passes.len()),
            "expected a handful of passes in 24h, got {}",
            passes.len()
        );

        for window in passes.windows(2) {
            assert!(window[0].los_at <= window[1].aos_at, "passes are ordered");
        }

        let first = &passes[0];
        assert_within_seconds(
            first.aos_at,
            Utc.with_ymd_and_hms(2008, 9, 20, 18, 22, 15).unwrap(),
            60,
        );
        assert_within_seconds(
            first.los_at,
            Utc.with_ymd_and_hms(2008, 9, 20, 18, 26, 59).unwrap(),
            60,
        );
        assert_within_seconds(
            first.max_elevation_at,
            Utc.with_ymd_and_hms(2008, 9, 20, 18, 24, 40).unwrap(),
            60,
        );
        assert!(
            (20.5..=23.5).contains(&first.max_elevation_deg),
            "unexpected first-pass max elevation {}",
            first.max_elevation_deg
        );

        for pass in &passes {
            assert!(pass.aos_at < pass.max_elevation_at);
            assert!(pass.max_elevation_at < pass.los_at);
            assert!(pass.max_elevation_deg >= 10.0);
            assert!(pass.duration_secs > 0);
            assert!(
                (pass.duration_secs - (pass.los_at - pass.aos_at).num_seconds()).abs() <= 1,
                "duration matches LOS - AOS"
            );
            for azimuth in [
                pass.aos_azimuth_deg,
                pass.los_azimuth_deg,
                pass.max_azimuth_deg,
            ] {
                assert!(
                    (0.0..=360.0).contains(&azimuth) && azimuth.is_finite(),
                    "azimuth {azimuth} outside 0..360"
                );
            }
        }
    }

    #[test]
    fn compute_passes_respects_limit_and_returns_earliest_passes() {
        let full = compute_passes(
            SatelliteTle::new(ISS_LINE1, ISS_LINE2),
            warsaw(),
            iss_epoch(),
            24,
            10.0,
            20,
        );
        let limited = compute_passes(
            SatelliteTle::new(ISS_LINE1, ISS_LINE2),
            warsaw(),
            iss_epoch(),
            24,
            10.0,
            1,
        );

        assert_eq!(limited.len(), 1);
        assert_eq!(limited[0].aos_at, full[0].aos_at);
        assert_eq!(limited[0].los_at, full[0].los_at);
    }

    #[test]
    fn compute_passes_returns_empty_when_the_threshold_is_nearly_zenith() {
        let passes = compute_passes(
            SatelliteTle::new(ISS_LINE1, ISS_LINE2),
            warsaw(),
            iss_epoch(),
            24,
            89.0,
            20,
        );
        assert!(passes.is_empty());
    }

    #[test]
    fn compute_passes_returns_empty_for_a_short_window() {
        let passes = compute_passes(
            SatelliteTle::new(ISS_LINE1, ISS_LINE2),
            warsaw(),
            iss_epoch(),
            1,
            10.0,
            20,
        );
        assert!(passes.is_empty(), "the first pass starts around 18:22 UTC");
    }

    #[test]
    fn compute_passes_discards_a_pass_that_started_before_the_window() {
        let start = Utc.with_ymd_and_hms(2008, 9, 20, 18, 24, 0).unwrap();
        let passes = compute_passes(
            SatelliteTle::new(ISS_LINE1, ISS_LINE2),
            warsaw(),
            start,
            1,
            10.0,
            20,
        );
        assert!(
            passes.is_empty(),
            "AOS outside the window must not produce a truncated pass"
        );
    }

    #[test]
    fn compute_passes_handles_malformed_tle_and_invalid_arguments() {
        let malformed = compute_passes(
            SatelliteTle::new("not a tle", "still not a tle"),
            warsaw(),
            iss_epoch(),
            24,
            10.0,
            20,
        );
        assert!(malformed.is_empty());

        let zero_hours = compute_passes(
            SatelliteTle::new(ISS_LINE1, ISS_LINE2),
            warsaw(),
            iss_epoch(),
            0,
            10.0,
            20,
        );
        assert!(zero_hours.is_empty());

        let zero_limit = compute_passes(
            SatelliteTle::new(ISS_LINE1, ISS_LINE2),
            warsaw(),
            iss_epoch(),
            24,
            10.0,
            0,
        );
        assert!(zero_limit.is_empty());

        let invalid_observer = compute_passes(
            SatelliteTle::new(ISS_LINE1, ISS_LINE2),
            GeoPoint {
                lat: 120.0,
                lon: 21.0,
            },
            iss_epoch(),
            24,
            10.0,
            20,
        );
        assert!(invalid_observer.is_empty());
    }
}
