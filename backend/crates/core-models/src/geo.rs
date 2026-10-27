//! Spherical geometry helpers for WGS84 coordinates.
//!
//! Distances use the mean Earth radius and are accurate enough for sorting and
//! coverage checks, not for surveying.

use crate::coords::Coordinate;

/// Mean Earth radius in kilometres (IUGG).
const EARTH_RADIUS_KM: f64 = 6371.0088;

/// Great-circle distance between two coordinates in kilometres.
pub fn haversine_km(a: Coordinate, b: Coordinate) -> f64 {
    let lat_a = a.lat().to_radians();
    let lat_b = b.lat().to_radians();
    let delta_lat = (b.lat() - a.lat()).to_radians();
    let delta_lon = (b.lon() - a.lon()).to_radians();

    let haversine = (delta_lat / 2.0).sin().powi(2)
        + lat_a.cos() * lat_b.cos() * (delta_lon / 2.0).sin().powi(2);

    2.0 * EARTH_RADIUS_KM * haversine.sqrt().min(1.0).asin()
}

/// Initial bearing from `a` to `b` in degrees, normalized to `0..360`.
///
/// The bearing follows the great-circle path at the starting point, measured
/// clockwise from true north.
pub fn initial_bearing_deg(a: Coordinate, b: Coordinate) -> f64 {
    let lat_a = a.lat().to_radians();
    let lat_b = b.lat().to_radians();
    let delta_lon = (b.lon() - a.lon()).to_radians();

    let y = delta_lon.sin() * lat_b.cos();
    let x = lat_a.cos() * lat_b.sin() - lat_a.sin() * lat_b.cos() * delta_lon.cos();
    let bearing = y.atan2(x).to_degrees();

    (bearing + 360.0) % 360.0
}
