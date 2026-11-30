//! WGS84 coordinates and parsers for the coordinate formats found in UKE data.
//!
//! Supported inputs are signed degrees/minutes/seconds strings (with the
//! hemisphere either before or after the minutes and seconds) and packed
//! `DDMMSS` / `DDDMMSS` values.

use std::sync::LazyLock;

use regex::Regex;

use crate::error::ParseError;

static HEMISPHERE_AFTER_DEGREES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"^\s*(?P<deg>\d{1,3})\s*(?P<hemi>[NSEW])\s*(?P<min>\d{1,2})\s*['′]\s*(?P<sec>\d{1,2}(?:[.,]\d+)?)\s*(?:''|["″])?\s*$"#,
    )
    .expect("DMS regex with hemisphere after degrees is valid")
});

static HEMISPHERE_AFTER_SECONDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"^\s*(?P<deg>\d{1,3})\s*[°º]?\s*(?P<min>\d{1,2})\s*['′]\s*(?P<sec>\d{1,2}(?:[.,]\d+)?)\s*(?:''|["″])?\s*(?P<hemi>[NSEW])\s*$"#,
    )
    .expect("DMS regex with hemisphere after seconds is valid")
});

/// A validated WGS84 coordinate in decimal degrees.
///
/// The fields are private so every value passes through [`Coordinate::new`],
/// including values produced by `serde` deserialization.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Coordinate {
    lat: f64,
    lon: f64,
}

impl Coordinate {
    /// Creates a coordinate, rejecting non-finite or out-of-range values.
    pub fn new(lat: f64, lon: f64) -> Result<Self, ParseError> {
        if !lat.is_finite() || !lon.is_finite() {
            return Err(ParseError::InvalidCoordinate(format!(
                "non-finite coordinate: lat={lat}, lon={lon}"
            )));
        }
        if !(-90.0..=90.0).contains(&lat) {
            return Err(ParseError::InvalidCoordinate(format!(
                "latitude out of range: {lat}"
            )));
        }
        if !(-180.0..=180.0).contains(&lon) {
            return Err(ParseError::InvalidCoordinate(format!(
                "longitude out of range: {lon}"
            )));
        }
        Ok(Self { lat, lon })
    }

    /// Latitude in decimal degrees, positive north.
    pub fn lat(&self) -> f64 {
        self.lat
    }

    /// Longitude in decimal degrees, positive east.
    pub fn lon(&self) -> f64 {
        self.lon
    }
}

/// Wire representation used only to validate deserialized coordinates.
#[derive(serde::Deserialize)]
struct CoordinateRepr {
    lat: f64,
    lon: f64,
}

impl<'de> serde::Deserialize<'de> for Coordinate {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let repr = CoordinateRepr::deserialize(deserializer)?;
        Coordinate::new(repr.lat, repr.lon).map_err(serde::de::Error::custom)
    }
}

/// Parses a latitude expressed as degrees/minutes/seconds.
///
/// Accepts `N`/`S` hemispheres, a degree symbol or bare degrees, and minutes
/// marked with either `'` or `′`. Seconds may be decimal (`.` or `,`).
pub fn parse_latitude_dms(value: &str) -> Result<f64, ParseError> {
    parse_dms(value, Axis::Latitude)
}

/// Parses a longitude expressed as degrees/minutes/seconds.
///
/// Accepts `E`/`W` hemispheres, a degree symbol or bare degrees, and minutes
/// marked with either `'` or `′`. Seconds may be decimal (`.` or `,`).
pub fn parse_longitude_dms(value: &str) -> Result<f64, ParseError> {
    parse_dms(value, Axis::Longitude)
}

/// Parses a latitude/longitude pair expressed as degrees/minutes/seconds.
pub fn parse_coordinate_dms(lat: &str, lon: &str) -> Result<Coordinate, ParseError> {
    Coordinate::new(parse_latitude_dms(lat)?, parse_longitude_dms(lon)?)
}

/// Parses a packed DMS value into unsigned decimal degrees.
///
/// Accepts `DDMMSS` (six digits) and `DDDMMSS` (seven digits).
pub fn parse_packed_dms_value(value: &str) -> Result<f64, ParseError> {
    let trimmed = value.trim();
    if !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid_packed_dms(value, "expected ASCII digits"));
    }

    let (degree_end, minute_end) = match trimmed.len() {
        6 => (2, 4),
        7 => (3, 5),
        _ => return Err(invalid_packed_dms(value, "expected 6 or 7 digits")),
    };

    let degrees = parse_packed_component(&trimmed[..degree_end], value)?;
    let minutes = parse_packed_component(&trimmed[degree_end..minute_end], value)?;
    let seconds = parse_packed_component(&trimmed[minute_end..], value)?;

    if minutes >= 60 {
        return Err(invalid_packed_dms(value, "minutes must be below 60"));
    }
    if seconds >= 60 {
        return Err(invalid_packed_dms(value, "seconds must be below 60"));
    }

    Ok(f64::from(degrees) + f64::from(minutes) / 60.0 + f64::from(seconds) / 3600.0)
}

/// Parses packed DMS latitude/longitude values, treating both as north/east.
pub fn parse_packed_coordinate(lat: &str, lon: &str) -> Result<Coordinate, ParseError> {
    let latitude = parse_packed_dms_value(lat)?;
    let longitude = parse_packed_dms_value(lon)?;

    if latitude > 90.0 {
        return Err(invalid_packed_dms(lat, "latitude out of range"));
    }
    if longitude > 180.0 {
        return Err(invalid_packed_dms(lon, "longitude out of range"));
    }

    Coordinate::new(latitude, longitude)
}

/// Parses a packed DMS value leniently, reporting whether it was normalized.
///
/// Some sources publish packed values that the strict parser rejects: a
/// five-digit `DDMMS` value with the leading second digit omitted (`5240 1`
/// means `52°40′01″`) or a minute/second component at or above 60
/// (`515881` means `51°58′81″`, normalized to `51°59′21″`). This variant strips
/// whitespace, accepts five, six, and seven digits, and carries overflowing
/// minutes and seconds into the next larger unit. The returned flag is `true`
/// when a five-digit value or a carry was seen. Axis ranges are not checked
/// here; use [`parse_packed_coordinate_lenient`] for that.
pub fn parse_packed_dms_value_lenient(value: &str) -> Result<(f64, bool), ParseError> {
    let compact: String = value
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    if compact.is_empty() || !compact.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid_packed_dms(value, "expected ASCII digits"));
    }

    let (degree_end, minute_end) = match compact.len() {
        5 | 6 => (2, 4),
        7 => (3, 5),
        _ => return Err(invalid_packed_dms(value, "expected 5, 6 or 7 digits")),
    };

    let degrees = parse_packed_component(&compact[..degree_end], value)?;
    let minutes = parse_packed_component(&compact[degree_end..minute_end], value)?;
    let seconds = parse_packed_component(&compact[minute_end..], value)?;

    let normalized = compact.len() == 5 || minutes >= 60 || seconds >= 60;
    let total_seconds = u64::from(degrees) * 3600 + u64::from(minutes) * 60 + u64::from(seconds);

    Ok((total_seconds as f64 / 3600.0, normalized))
}

/// Parses packed DMS latitude/longitude values leniently, treating both as
/// north/east.
///
/// Returns the coordinate and whether either axis needed normalization. The
/// latitude and longitude ranges are still enforced.
pub fn parse_packed_coordinate_lenient(
    lat: &str,
    lon: &str,
) -> Result<(Coordinate, bool), ParseError> {
    let (latitude, latitude_normalized) = parse_packed_dms_value_lenient(lat)?;
    let (longitude, longitude_normalized) = parse_packed_dms_value_lenient(lon)?;

    if latitude > 90.0 {
        return Err(invalid_packed_dms(lat, "latitude out of range"));
    }
    if longitude > 180.0 {
        return Err(invalid_packed_dms(lon, "longitude out of range"));
    }

    Ok((
        Coordinate::new(latitude, longitude)?,
        latitude_normalized || longitude_normalized,
    ))
}

#[derive(Clone, Copy)]
enum Axis {
    Latitude,
    Longitude,
}

impl Axis {
    fn max_degrees(self) -> f64 {
        match self {
            Self::Latitude => 90.0,
            Self::Longitude => 180.0,
        }
    }

    fn accepts(self, hemisphere: char) -> bool {
        match self {
            Self::Latitude => matches!(hemisphere, 'N' | 'S'),
            Self::Longitude => matches!(hemisphere, 'E' | 'W'),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Latitude => "latitude",
            Self::Longitude => "longitude",
        }
    }
}

fn parse_dms(value: &str, axis: Axis) -> Result<f64, ParseError> {
    let (degrees, minutes, seconds, hemisphere) =
        dms_components(value).ok_or_else(|| invalid_dms(value, axis))?;

    if !axis.accepts(hemisphere) {
        return Err(invalid_dms(value, axis));
    }
    if minutes >= 60 {
        return Err(invalid_dms(value, axis));
    }
    if seconds >= 60.0 {
        return Err(invalid_dms(value, axis));
    }

    let max_degrees = axis.max_degrees();
    let degrees = f64::from(degrees);
    if degrees > max_degrees || (degrees == max_degrees && (minutes != 0 || seconds != 0.0)) {
        return Err(invalid_dms(value, axis));
    }

    let magnitude = degrees + f64::from(minutes) / 60.0 + seconds / 3600.0;
    if matches!(hemisphere, 'S' | 'W') {
        Ok(-magnitude)
    } else {
        Ok(magnitude)
    }
}

fn dms_components(value: &str) -> Option<(u32, u32, f64, char)> {
    let upper = value.trim().to_ascii_uppercase();
    let captures = HEMISPHERE_AFTER_DEGREES
        .captures(&upper)
        .or_else(|| HEMISPHERE_AFTER_SECONDS.captures(&upper))?;

    let degrees = captures.name("deg")?.as_str().parse().ok()?;
    let minutes = captures.name("min")?.as_str().parse().ok()?;
    let seconds = captures
        .name("sec")?
        .as_str()
        .replace(',', ".")
        .parse()
        .ok()?;
    let hemisphere = captures.name("hemi")?.as_str().chars().next()?;

    Some((degrees, minutes, seconds, hemisphere))
}

fn parse_packed_component(component: &str, value: &str) -> Result<u32, ParseError> {
    component
        .parse()
        .map_err(|_| invalid_packed_dms(value, "component is not a number"))
}

fn invalid_dms(value: &str, axis: Axis) -> ParseError {
    ParseError::InvalidCoordinate(format!("invalid {} DMS: {value}", axis.name()))
}

fn invalid_packed_dms(value: &str, reason: &str) -> ParseError {
    ParseError::InvalidPackedDms(format!("{value}: {reason}"))
}
