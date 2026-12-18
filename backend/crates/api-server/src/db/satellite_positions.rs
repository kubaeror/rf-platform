//! Phase C4b satellite positions: cached SGP4 positions and MVT tiles.
//!
//! The pure SGP4 propagation lives in `rf_engine::satellite_pass` and is
//! shared with pass predictions. Positions are predictions from the public
//! CelesTrak TLEs already stored in `satellites`; the API never exposes the
//! TLE lines themselves.

pub use rf_engine::satellite_pass::{SatellitePosition, position_from_tle};

// ---------------------------------------------------------------------------
// Cached database positions and MVT
// ---------------------------------------------------------------------------

use std::sync::{Arc, LazyLock};

use chrono::{DateTime, Duration, Utc};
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
