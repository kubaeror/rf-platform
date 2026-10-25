//! PUWG-92 (EPSG:2180) points, text parsing, and WGS84 projection.
//!
//! PUWG-92 is the Polish national spatial reference system, a transverse
//! Mercator projection on the GRS80 ellipsoid with its central meridian at
//! 19°E and a scale factor of 0.9993. In the legacy NMT/UKF text format the
//! first value is the northing and the second is the easting, e.g.
//! `x=486617&y=637928&h=110.7`.

use std::sync::LazyLock;

use proj4rs::Proj;
use proj4rs::adaptors::transform_vertex_2d;

use crate::coords::Coordinate;
use crate::error::ParseError;

const PUWG92_PROJ: &str = "+proj=tmerc +lat_0=0 +lon_0=19 +k=0.9993 +x_0=500000 +y_0=-5300000 +ellps=GRS80 +towgs84=0,0,0,0,0,0,0 +units=m +no_defs";

const WGS84_PROJ: &str = "+proj=longlat +ellps=WGS84 +towgs84=0,0,0,0,0,0,0 +no_defs";

static PUWG92: LazyLock<Proj> =
    LazyLock::new(|| Proj::from_proj_string(PUWG92_PROJ).expect("PUWG-92 proj string is valid"));

static WGS84: LazyLock<Proj> =
    LazyLock::new(|| Proj::from_proj_string(WGS84_PROJ).expect("WGS84 proj string is valid"));

/// A point in the PUWG-92 (EPSG:2180) system, in metres.
///
/// `x_northing` is the northing and `y_easting` is the easting, matching the
/// field order of the legacy NMT/UKF text format.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Puwg92Point {
    /// Northing in metres.
    pub x_northing: f64,
    /// Easting in metres.
    pub y_easting: f64,
    /// Optional ellipsoidal height in metres.
    pub height_m: Option<f64>,
}

/// Parses legacy NMT/UKF style PUWG-92 text such as `x=486617&y=637928&h=110.7`.
///
/// Fields are separated by `&` or `;` and each field is split on its first `=`.
/// Keys are case-insensitive and accept `x`/`northing`/`n` for the northing,
/// `y`/`easting`/`e` for the easting, and `h`/`z`/`height` for the height.
/// Unknown keys are ignored. Both `x` and `y` are required.
pub fn parse_puwg92_text(text: &str) -> Result<Puwg92Point, ParseError> {
    if text.trim().is_empty() {
        return Err(ParseError::Empty);
    }

    let mut x_northing = None;
    let mut y_easting = None;
    let mut height_m = None;

    for field in text.split(['&', ';']) {
        let field = field.trim();
        if field.is_empty() {
            continue;
        }

        let (key, value) = field
            .split_once('=')
            .ok_or_else(|| invalid_puwg92(text, "field is missing '='"))?;
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();

        match key.as_str() {
            "x" | "northing" | "n" => x_northing = Some(parse_metres(value, text)?),
            "y" | "easting" | "e" => y_easting = Some(parse_metres(value, text)?),
            "h" | "z" | "height" => height_m = Some(parse_metres(value, text)?),
            _ => {}
        }
    }

    let x_northing = x_northing.ok_or_else(|| invalid_puwg92(text, "missing northing (x)"))?;
    let y_easting = y_easting.ok_or_else(|| invalid_puwg92(text, "missing easting (y)"))?;

    Ok(Puwg92Point {
        x_northing,
        y_easting,
        height_m,
    })
}

/// Projects a PUWG-92 point to WGS84 decimal degrees.
pub fn puwg92_to_wgs84(point: Puwg92Point) -> Result<Coordinate, ParseError> {
    if !point.x_northing.is_finite() || !point.y_easting.is_finite() {
        return Err(invalid_puwg92(
            "non-finite PUWG-92 point",
            "northing and easting must be finite",
        ));
    }

    // proj4rs uses (easting, northing) order for projected coordinates.
    let (lon_rad, lat_rad) =
        transform_vertex_2d(&PUWG92, &WGS84, (point.y_easting, point.x_northing))
            .map_err(|err| ParseError::Projection(err.to_string()))?;

    let lat = lat_rad.to_degrees();
    let lon = lon_rad.to_degrees();

    if !lat.is_finite() || !lon.is_finite() {
        return Err(ParseError::Projection(
            "projection produced a non-finite coordinate".to_string(),
        ));
    }

    Coordinate::new(lat, lon).map_err(|err| {
        ParseError::InvalidPuwg92(format!(
            "projected point is not a valid WGS84 coordinate: {err}"
        ))
    })
}

/// Projects a WGS84 coordinate to PUWG-92 metres.
pub fn wgs84_to_puwg92(coordinate: Coordinate) -> Result<Puwg92Point, ParseError> {
    // proj4rs longlat coordinates are radians and use (easting, northing) order.
    let (easting, northing) = transform_vertex_2d(
        &WGS84,
        &PUWG92,
        (coordinate.lon().to_radians(), coordinate.lat().to_radians()),
    )
    .map_err(|err| ParseError::Projection(err.to_string()))?;

    if !easting.is_finite() || !northing.is_finite() {
        return Err(ParseError::Projection(
            "projection produced a non-finite point".to_string(),
        ));
    }

    Ok(Puwg92Point {
        x_northing: northing,
        y_easting: easting,
        height_m: None,
    })
}

fn parse_metres(value: &str, text: &str) -> Result<f64, ParseError> {
    let parsed = value
        .parse::<f64>()
        .map_err(|_| invalid_puwg92(text, "value is not a number"))?;
    if !parsed.is_finite() {
        return Err(invalid_puwg92(text, "value is not finite"));
    }
    Ok(parsed)
}

fn invalid_puwg92(value: &str, reason: &str) -> ParseError {
    ParseError::InvalidPuwg92(format!("{value}: {reason}"))
}
