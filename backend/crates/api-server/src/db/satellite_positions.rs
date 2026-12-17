//! Phase C4b satellite positions: SGP4 propagation and geodetic conversion.
//!
//! Positions are predictions from the public CelesTrak TLEs already stored in
//! `satellites`. The API never exposes the TLE lines themselves.

use chrono::{DateTime, Utc};

const WGS84_A_KM: f64 = 6378.137;
const WGS84_F: f64 = 1.0 / 298.257223563;
const WGS84_E2: f64 = WGS84_F * (2.0 - WGS84_F);

/// The two TLE lines required to initialize SGP4 propagation.
///
/// The lines are consumed locally for prediction and are never serialized by
/// the API.
#[derive(Debug, Clone, Copy)]
pub struct SatelliteTle<'a> {
    pub line1: &'a str,
    pub line2: &'a str,
}

impl<'a> SatelliteTle<'a> {
    pub fn new(line1: &'a str, line2: &'a str) -> Self {
        Self { line1, line2 }
    }
}

/// Parsed TLE plus SGP4 constants, reusable across many timestamps.
struct TlePropagator {
    elements: sgp4::Elements,
    constants: sgp4::Constants,
}

impl TlePropagator {
    fn from_tle(name: Option<&str>, line1: &str, line2: &str) -> Option<Self> {
        let elements =
            sgp4::Elements::from_tle(name.map(str::to_string), line1.as_bytes(), line2.as_bytes())
                .ok()?;
        let constants = sgp4::Constants::from_elements(&elements).ok()?;
        Some(Self {
            elements,
            constants,
        })
    }

    /// Propagates to `at` and returns TEME-rotated ECEF position in km plus
    /// the inertial speed in km/s. Malformed or divergent states return `None`.
    fn propagate_ecef(&self, at: DateTime<Utc>) -> Option<([f64; 3], f64)> {
        let minutes = self
            .elements
            .datetime_to_minutes_since_epoch(&at.naive_utc())
            .ok()?;
        let prediction = self.constants.propagate(minutes).ok()?;

        let [x, y, z] = prediction.position;
        let theta = gmst_radians(at);
        let (sin, cos) = theta.sin_cos();
        let ecef = [x * cos + y * sin, -x * sin + y * cos, z];
        let [vx, vy, vz] = prediction.velocity;
        let velocity_km_s = (vx * vx + vy * vy + vz * vz).sqrt();
        Some((ecef, velocity_km_s))
    }
}

/// One propagated satellite position on WGS84.
#[derive(Debug, Clone)]
pub struct SatellitePosition {
    pub norad_cat_id: i64,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub altitude_km: f64,
    pub velocity_km_s: f64,
    pub tle_age_hours: f64,
}

/// Propagates one CelesTrak TLE to `now`. Malformed or divergent TLEs return
/// `None`; the tile skips them instead of failing.
pub fn position_from_tle(
    norad_cat_id: i64,
    name: &str,
    line1: &str,
    line2: &str,
    tle_epoch: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Option<SatellitePosition> {
    let propagator = TlePropagator::from_tle(Some(name), line1, line2)?;
    let ([x_ecef, y_ecef, z_ecef], velocity_km_s) = propagator.propagate_ecef(now)?;
    let (lat, lon, altitude_km) = ecef_to_geodetic(x_ecef, y_ecef, z_ecef);
    let tle_age_hours = (now - tle_epoch).num_seconds().max(0) as f64 / 3600.0;

    Some(SatellitePosition {
        norad_cat_id,
        name: name.to_string(),
        lat,
        lon,
        altitude_km,
        velocity_km_s,
        tle_age_hours,
    })
}

/// Greenwich mean sidereal time in radians. UTC is treated as UT1, which is
/// accurate enough for a map layer.
fn gmst_radians(now: DateTime<Utc>) -> f64 {
    let julian_date = now.timestamp() as f64 / 86_400.0 + 2_440_587.5;
    let days = julian_date - 2_451_545.0;
    let centuries = days / 36_525.0;
    let degrees =
        280.460_618_37 + 360.985_647_366_29 * days + 0.000_387_933 * centuries * centuries
            - centuries * centuries * centuries / 38_710_000.0;
    degrees.rem_euclid(360.0).to_radians()
}

/// Converts TEME-rotated ECEF kilometres to WGS84 geodetic degrees and km.
fn ecef_to_geodetic(x: f64, y: f64, z: f64) -> (f64, f64, f64) {
    let lon = y.atan2(x);
    let p = x.hypot(y);

    if p < 1e-9 {
        let lat = if z >= 0.0 { 90.0 } else { -90.0 };
        let altitude = z.abs() - WGS84_A_KM * (1.0 - WGS84_F);
        return (lat, lon.to_degrees(), altitude);
    }

    let e2 = WGS84_E2;
    let mut lat = z.atan2(p * (1.0 - e2));
    let mut altitude = 0.0;

    for _ in 0..6 {
        let sin = lat.sin();
        let prime_vertical = WGS84_A_KM / (1.0 - e2 * sin * sin).sqrt();
        altitude = p / lat.cos() - prime_vertical;
        lat = z.atan2(p * (1.0 - e2 * prime_vertical / (prime_vertical + altitude)));
    }

    (lat.to_degrees(), lon.to_degrees(), altitude)
}

/// Converts WGS84 geodetic degrees to ECEF kilometres at zero altitude.
/// Shared by observer look-angle calculations for pass predictions.
pub(crate) fn geodetic_to_ecef(lat_deg: f64, lon_deg: f64) -> [f64; 3] {
    let lat = lat_deg.to_radians();
    let lon = lon_deg.to_radians();
    let (sin_lat, cos_lat) = lat.sin_cos();
    let prime_vertical = WGS84_A_KM / (1.0 - WGS84_E2 * sin_lat * sin_lat).sqrt();

    [
        prime_vertical * cos_lat * lon.cos(),
        prime_vertical * cos_lat * lon.sin(),
        prime_vertical * (1.0 - WGS84_E2) * sin_lat,
    ]
}

/// Parses a TLE into a reusable SGP4 propagator, or returns `None` when the
/// lines are malformed or the elements cannot initialize SGP4.
pub(crate) fn tle_propagator(
    line1: &str,
    line2: &str,
) -> Option<impl Fn(DateTime<Utc>) -> Option<[f64; 3]>> {
    let propagator = TlePropagator::from_tle(None, line1, line2)?;
    Some(move |at| propagator.propagate_ecef(at).map(|(ecef, _)| ecef))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    const ISS_LINE1: &str = "1 25544U 98067A   08264.51782528 -.00002182  00000-0 -11606-4 0  2927";
    const ISS_LINE2: &str = "2 25544  51.6416 247.4627 0006703 130.5360 325.0288 15.72125391563537";

    fn iss_epoch() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2008, 9, 20, 12, 25, 40)
            .single()
            .expect("valid epoch")
    }

    #[test]
    fn propagates_the_documented_iss_tle_to_a_plausible_orbit() {
        let now = Utc.with_ymd_and_hms(2008, 9, 20, 12, 25, 40).unwrap();
        let position = position_from_tle(
            25_544,
            "ISS (ZARYA)",
            ISS_LINE1,
            ISS_LINE2,
            iss_epoch(),
            now,
        )
        .expect("ISS TLE propagates");

        assert_eq!(position.norad_cat_id, 25_544);
        assert_eq!(position.name, "ISS (ZARYA)");
        assert!((-90.0..=90.0).contains(&position.lat));
        assert!((-180.0..=180.0).contains(&position.lon));
        assert!(
            (300.0..=500.0).contains(&position.altitude_km),
            "unexpected altitude {}",
            position.altitude_km
        );
        assert!(
            (7.4..=7.9).contains(&position.velocity_km_s),
            "unexpected velocity {}",
            position.velocity_km_s
        );
        assert!(position.tle_age_hours.abs() < 1e-6);
    }

    #[test]
    fn malformed_tle_returns_none() {
        let now = Utc.with_ymd_and_hms(2008, 9, 20, 12, 0, 0).unwrap();
        assert!(position_from_tle(1, "BROKEN", "not a tle", "still not a tle", now, now).is_none());
    }

    #[test]
    fn current_epoch_tle_is_accepted() {
        let now = Utc.with_ymd_and_hms(2026, 12, 6, 12, 0, 0).unwrap();
        let line1 = "1 25544U 98067A   26340.50000000  .00016717  00000-0  10270-3 0  9007";
        let line2 = "2 25544  51.6416 247.4627 0006703 130.5360 325.0288 15.72125391563537";
        let position = position_from_tle(25_544, "ISS (ZARYA)", line1, line2, now, now)
            .expect("current-epoch TLE propagates");
        assert!((300.0..=500.0).contains(&position.altitude_km));
        assert!((-90.0..=90.0).contains(&position.lat));
    }
}

// ---------------------------------------------------------------------------
// Cached database positions and MVT
// ---------------------------------------------------------------------------

use std::sync::{Arc, LazyLock};

use chrono::Duration;
use sqlx::PgPool;
use tokio::sync::Mutex;

use super::query_error;
use super::tiles::{SATELLITE_POSITIONS_MIN_ZOOM, TileCoords};
use crate::error::ApiError;

/// MVT server-side cap; a tile never carries more than this many satellites.
const TILE_FEATURE_LIMIT: i64 = 5_000;
const CACHE_TTL_SECS: i64 = 10;

#[derive(Clone)]
struct CachedPositions {
    database: Option<String>,
    at: DateTime<Utc>,
    positions: Arc<Vec<SatellitePosition>>,
}

static CACHE: LazyLock<Mutex<Option<CachedPositions>>> = LazyLock::new(|| Mutex::new(None));

/// Drops the process cache. Intended for DB-backed tests that change source
/// gates or TLE rows inside the 10-second window.
pub async fn clear_cache() {
    *CACHE.lock().await = None;
}

#[derive(Debug, sqlx::FromRow)]
struct TleRow {
    norad_cat_id: i64,
    name: String,
    tle_line1: String,
    tle_line2: String,
    tle_epoch: DateTime<Utc>,
}

/// Returns the propagated positions, reusing a 10-second process cache. The
/// cache is shared by every tile request in this API process.
pub async fn current_positions(pool: &PgPool) -> Result<Arc<Vec<SatellitePosition>>, ApiError> {
    let now = Utc::now();
    let database = pool.connect_options().get_database().map(str::to_string);
    let mut cache = CACHE.lock().await;

    if let Some(cached) = cache.as_ref()
        && cached.database == database
        && (now - cached.at).num_seconds() < CACHE_TTL_SECS
    {
        return Ok(cached.positions.clone());
    }

    let rows = sqlx::query_as::<_, TleRow>(
        "SELECT s.norad_cat_id, s.name, s.tle_line1, s.tle_line2, s.tle_epoch
         FROM satellites s
         JOIN source_catalog sc ON sc.key = 'CELESTRAK'
          AND sc.enabled AND sc.license_status = 'approved'
         WHERE s.status = 'IN_ORBIT'
           AND s.tle_line1 IS NOT NULL
           AND s.tle_line2 IS NOT NULL
           AND s.tle_epoch IS NOT NULL
           AND s.tle_epoch > $1
         ORDER BY s.norad_cat_id",
    )
    .bind(now - Duration::days(30))
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "satellite positions",
            "satellite TLE query failed",
            "satellite positions unavailable",
            error,
        )
    })?;

    let positions = rows
        .into_iter()
        .filter_map(|row| {
            position_from_tle(
                row.norad_cat_id,
                &row.name,
                &row.tle_line1,
                &row.tle_line2,
                row.tle_epoch,
                now,
            )
        })
        .collect::<Vec<_>>();
    let positions = Arc::new(positions);
    *cache = Some(CachedPositions {
        database,
        at: now,
        positions: positions.clone(),
    });

    Ok(positions)
}

/// Renders a `satellite_positions` MVT tile. Below zoom 4 the body is empty.
pub async fn mvt_tile(pool: &PgPool, coords: TileCoords) -> Result<Vec<u8>, ApiError> {
    if coords.z() < SATELLITE_POSITIONS_MIN_ZOOM {
        return Ok(Vec::new());
    }

    let positions = current_positions(pool).await?;
    let (min_lon, min_lat, max_lon, max_lat) = tile_bounds(coords);
    let visible = positions
        .iter()
        .filter(|position| {
            position.lon >= min_lon
                && position.lon <= max_lon
                && position.lat >= min_lat
                && position.lat <= max_lat
        })
        .cloned()
        .collect::<Vec<_>>();

    mvt_from_positions(pool, coords, &visible).await
}

/// Builds the MVT from already-propagated positions. Exposed for tests that do
/// not want to depend on where a real satellite happens to be at runtime.
pub async fn mvt_from_positions(
    pool: &PgPool,
    coords: TileCoords,
    positions: &[SatellitePosition],
) -> Result<Vec<u8>, ApiError> {
    if positions.is_empty() {
        return Ok(Vec::new());
    }

    let mut names = Vec::with_capacity(positions.len());
    let mut norads = Vec::with_capacity(positions.len());
    let mut lons = Vec::with_capacity(positions.len());
    let mut lats = Vec::with_capacity(positions.len());
    let mut altitudes = Vec::with_capacity(positions.len());
    let mut velocities = Vec::with_capacity(positions.len());
    let mut ages = Vec::with_capacity(positions.len());

    for position in positions.iter().take(TILE_FEATURE_LIMIT as usize) {
        names.push(position.name.clone());
        norads.push(position.norad_cat_id);
        lons.push(position.lon);
        lats.push(position.lat);
        altitudes.push(position.altitude_km);
        velocities.push(position.velocity_km_s);
        ages.push(position.tle_age_hours);
    }

    let tile = sqlx::query_scalar::<_, Option<Vec<u8>>>(
        "WITH bounds AS (
             SELECT ST_TileEnvelope($1, $2, $3) AS geom,
                    ST_Transform(ST_TileEnvelope($1, $2, $3), 4326) AS geom4326
         ),
         features AS (
             SELECT * FROM unnest(
                 $4::text[], $5::bigint[], $6::float8[], $7::float8[],
                 $8::float8[], $9::float8[], $10::float8[]
             ) AS t(name, norad_cat_id, lon, lat, altitude_km, velocity_km_s, tle_age_hours)
         )
         SELECT ST_AsMVT(features.*, 'satellite_positions', 4096, 'geom')
         FROM (
             SELECT name, norad_cat_id, altitude_km, velocity_km_s, tle_age_hours,
                    ST_AsMVTGeom(
                        ST_Transform(ST_SetSRID(ST_MakePoint(lon, lat), 4326), 3857),
                        bounds.geom, 4096, 64, true
                    ) AS geom
             FROM features CROSS JOIN bounds
             WHERE ST_Intersects(
                 ST_SetSRID(ST_MakePoint(lon, lat), 4326), bounds.geom4326
             )
             LIMIT $11
         ) features",
    )
    .bind(coords.z() as i32)
    .bind(coords.x() as i32)
    .bind(coords.y() as i32)
    .bind(names)
    .bind(norads)
    .bind(lons)
    .bind(lats)
    .bind(altitudes)
    .bind(velocities)
    .bind(ages)
    .bind(TILE_FEATURE_LIMIT)
    .fetch_one(pool)
    .await
    .map_err(|error| {
        query_error(
            "satellite positions tile",
            "satellite MVT query failed",
            "satellite positions unavailable",
            error,
        )
    })?;

    Ok(tile.unwrap_or_default())
}

/// WGS84 bounds of an XYZ tile. Tiles never cross the antimeridian, so the
/// longitude range is contiguous.
fn tile_bounds(coords: TileCoords) -> (f64, f64, f64, f64) {
    let scale = (1_u64 << coords.z()) as f64;
    let min_lon = coords.x() as f64 / scale * 360.0 - 180.0;
    let max_lon = (coords.x() + 1) as f64 / scale * 360.0 - 180.0;
    let north = (std::f64::consts::PI * (1.0 - 2.0 * coords.y() as f64 / scale))
        .sinh()
        .atan()
        .to_degrees();
    let south = (std::f64::consts::PI * (1.0 - 2.0 * (coords.y() + 1) as f64 / scale))
        .sinh()
        .atan()
        .to_degrees();
    (min_lon, south, max_lon, north)
}

#[cfg(test)]
mod tile_tests {
    use super::*;

    #[test]
    fn tile_bounds_cover_poland_at_zoom_four() {
        // Tile 8/5 at z4 covers central Europe.
        let (min_lon, min_lat, max_lon, max_lat) = tile_bounds(TileCoords::new(4, 8, 5).unwrap());
        assert!(min_lon < 21.0 && max_lon > 21.0);
        assert!(min_lat < 52.0 && max_lat > 52.0);
    }
}
