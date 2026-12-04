//! APRS-IS receive-only stream source.
//!
//! The worker connects to the filtered APRS-IS port (`14580`), logs in with a
//! licensed sponsor callsign and `pass -1`, parses TNC2 monitor lines, and
//! upserts one current row per station into `live_aprs`. The stream is
//! receive-only: this module never transmits, never requests a passcode, and
//! never sends packets back to the network.
//!
//! Parsing is split from the network loop so the TNC2, uncompressed,
//! compressed and Mic-E formats can be tested with fixtures and no socket.
//! Positions are validated against the configured filter rectangle, range
//! limits and a short position-jump guard. Duplicate `(callsign, info)` pairs
//! are suppressed for 30 s, matching the APRS-IS server's own duplicate
//! window.
//!
//! The server sends a `#` comment heartbeat every 20 s. A 90 s read timeout
//! (three missed comments) drops the session and reconnects with exponential
//! backoff capped at 300 s. APRS-IS does not replay missed packets; the gap is
//! accepted and `last_seen_at` makes stale rows disappear from the map.

use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use chrono::{DateTime, Datelike, NaiveDate, TimeDelta, Utc};
use serde_json::{Map, Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::RunStats;
use crate::config::Bbox;
use crate::context::WorkerContext;
use crate::db::{self, AprsDraft};
use crate::heartbeat::{HeartbeatStatus, upsert_heartbeat};
use crate::redact::short_error;
use crate::sources::SourceKind;

/// APRS protocol line length including CRLF.
pub const MAX_LINE_BYTES: usize = 512;
/// Longest stored free-text comment.
pub const MAX_COMMENT_CHARS: usize = 256;
/// DB/API source label.
pub const SOURCE: &str = "APRS_IS";
/// Internal licence label; APRS-IS has no formal open-data licence.
pub const LICENSE: &str = "AMATEUR_RADIO_PUBLIC";
/// Default row attribution. The source catalogue uses the community wording.
pub const ATTRIBUTION: &str = "APRS-IS / T2POLAND";
/// Local duplicate window, matching the APRS-IS server.
const DEDUPE_WINDOW: TimeDelta = TimeDelta::seconds(30);
/// A position jump larger than this within one minute is treated as spoofed.
const MAX_JUMP_KM: f64 = 1000.0;
/// A ground-speed above this from an implied position change is `LOW`.
const MAX_PLAUSIBLE_KMH: f64 = 300.0;
/// Ignore packet timestamps older than this for a position update.
const MAX_PACKET_AGE: TimeDelta = TimeDelta::hours(24);
/// Reject timestamps this far in the future.
const MAX_FUTURE: TimeDelta = TimeDelta::minutes(15);
/// Maximum bytes buffered for one line before rejecting it.
const MAX_READ_BYTES: usize = 2048;
/// Connect timeout for the TCP session.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// Refresh the accepted-position guard map after this long.
const POSITION_GUARD_MAX_AGE: TimeDelta = TimeDelta::hours(1);

/// A parse failure. The worker counts and ignores every variant except a login
/// rejection, which is a fatal configuration problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    Empty,
    TooLong,
    MalformedHeader,
    InvalidSource,
    InvalidPosition,
    Unsupported(char),
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => formatter.write_str("empty APRS line"),
            Self::TooLong => formatter.write_str("APRS line exceeds 512 bytes"),
            Self::MalformedHeader => formatter.write_str("malformed TNC2 header"),
            Self::InvalidSource => formatter.write_str("invalid APRS source callsign"),
            Self::InvalidPosition => formatter.write_str("invalid APRS position"),
            Self::Unsupported(dti) => write!(formatter, "unsupported APRS DTI {dti:?}"),
        }
    }
}

impl std::error::Error for ParseError {}

/// One parsed APRS station packet, ready for validation and a DB upsert.
#[derive(Debug, Clone, PartialEq)]
pub struct AprsPacket {
    pub callsign: String,
    pub base_callsign: String,
    pub ssid: Option<String>,
    /// `POSITION`, `WEATHER`, `TELEMETRY`, `STATUS`, or `OTHER`.
    pub packet_type: &'static str,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub altitude_m: Option<f64>,
    pub speed_kmh: Option<f64>,
    pub course_deg: Option<f64>,
    pub symbol_table: Option<char>,
    pub symbol_code: Option<char>,
    pub comment: Option<String>,
    pub weather: Option<Value>,
    pub telemetry: Option<Value>,
    pub observed_at: Option<DateTime<Utc>>,
    /// `HIGH`, `MEDIUM`, or `LOW`.
    pub confidence: &'static str,
    /// Full TNC2 line, internal only.
    pub raw: String,
    /// Hash of the info field for the 30 s duplicate window.
    pub fingerprint: u64,
}

impl AprsPacket {
    fn has_position(&self) -> bool {
        self.lat.is_some() && self.lon.is_some()
    }
}

/// Parse one TNC2 monitor line using the current clock.
pub fn parse_tnc2(raw: &str) -> Result<AprsPacket, ParseError> {
    parse_tnc2_at(raw, Utc::now())
}

/// Parse one TNC2 monitor line with an explicit clock.
///
/// The line may end in CRLF; the length limit is applied after trimming the
/// line ending. The parser is deliberately pure: range, bbox, age and spoofing
/// checks live in [`AprsFilter`].
pub fn parse_tnc2_at(raw: &str, now: DateTime<Utc>) -> Result<AprsPacket, ParseError> {
    let line = raw.trim_end_matches(['\r', '\n']);
    if line.is_empty() {
        return Err(ParseError::Empty);
    }
    if line.len() > MAX_LINE_BYTES {
        return Err(ParseError::TooLong);
    }

    let (header, info) = line.split_once(':').ok_or(ParseError::MalformedHeader)?;
    if info.is_empty() {
        return Err(ParseError::Empty);
    }
    let (source, destination) = header.split_once('>').ok_or(ParseError::MalformedHeader)?;
    if source.is_empty() || destination.is_empty() {
        return Err(ParseError::MalformedHeader);
    }
    // The destination/path is only needed for Mic-E latitude flags; a second
    // `>` is never valid in a TNC2 header.
    if destination.contains('>') {
        return Err(ParseError::MalformedHeader);
    }

    let (callsign, base_callsign, ssid) = parse_source(source)?;
    let fingerprint = fingerprint(info);

    let mut packet = AprsPacket {
        callsign,
        base_callsign,
        ssid,
        packet_type: "OTHER",
        lat: None,
        lon: None,
        altitude_m: None,
        speed_kmh: None,
        course_deg: None,
        symbol_table: None,
        symbol_code: None,
        comment: None,
        weather: None,
        telemetry: None,
        observed_at: None,
        confidence: "MEDIUM",
        raw: line.to_string(),
        fingerprint,
    };

    let first = info.chars().next().ok_or(ParseError::Empty)?;
    match first {
        '!' | '=' => {
            if is_compressed_info(&info[1..]) {
                parse_compressed(&mut packet, &info[1..], None)?;
            } else {
                parse_uncompressed(&mut packet, &info[1..], None, now)?;
            }
        }
        '/' | '@' => {
            let timestamp = info.get(1..8).ok_or(ParseError::InvalidPosition)?;
            let observed_at = parse_timestamp(timestamp, now);
            let rest = info.get(8..).unwrap_or_default();
            if is_compressed_info(rest) {
                parse_compressed(&mut packet, rest, observed_at)?;
            } else {
                parse_uncompressed(&mut packet, rest, observed_at, now)?;
            }
        }
        '\'' | '`' => parse_mic_e(&mut packet, destination, &info[1..], now)?,
        '_' => parse_positionless_weather(&mut packet, &info[1..], now)?,
        'T' if info.starts_with("T#") => parse_telemetry(&mut packet, &info[2..])?,
        '>' => {
            packet.packet_type = "STATUS";
            packet.comment = clean_comment(&info[1..]);
            packet.confidence = "MEDIUM";
        }
        ';' | ')' | ':' | '}' | '?' => return Err(ParseError::Unsupported(first)),
        other => return Err(ParseError::Unsupported(other)),
    }

    Ok(packet)
}

/// Whether a sponsor callsign is safe for the single-line APRS-IS login.
fn valid_login_callsign(callsign: &str) -> bool {
    if !(3..=9).contains(&callsign.len()) {
        return false;
    }
    let (base, ssid) = match callsign.split_once('-') {
        Some((base, ssid)) => (base, Some(ssid)),
        None => (callsign, None),
    };
    (3..=9).contains(&base.len())
        && base
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
        && ssid.is_none_or(|ssid| {
            (1..=2).contains(&ssid.len())
                && ssid
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric())
        })
}

/// Split an APRS source into `(full, base, ssid)`.
///
/// The full callsign is at most nine characters, the base at least three, and
/// the optional SSID is one or two alphanumerics. `-0` normalizes to no SSID.
fn parse_source(source: &str) -> Result<(String, String, Option<String>), ParseError> {
    let source = source.trim();
    if source.is_empty()
        || source.len() > 9
        || !source
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-')
    {
        return Err(ParseError::InvalidSource);
    }

    let (base, ssid) = match source.split_once('-') {
        Some((base, ssid)) => (base, Some(ssid)),
        None => (source, None),
    };

    if base.len() < 3
        || !base
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
    {
        return Err(ParseError::InvalidSource);
    }
    if let Some(ssid) = ssid
        && (ssid.is_empty() || ssid.len() > 2 || !ssid.chars().all(|c| c.is_ascii_alphanumeric()))
    {
        return Err(ParseError::InvalidSource);
    }

    let ssid = ssid
        .filter(|ssid| *ssid != "0")
        .map(str::to_ascii_uppercase);
    let full = match &ssid {
        Some(ssid) => format!("{}-{ssid}", base.to_ascii_uppercase()),
        None => base.to_ascii_uppercase(),
    };

    Ok((full, base.to_ascii_uppercase(), ssid))
}

/// `DefaultHasher` is stable within a process and is enough for a local LRU.
fn fingerprint(info: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    info.hash(&mut hasher);
    hasher.finish()
}

fn parse_uncompressed(
    packet: &mut AprsPacket,
    rest: &str,
    observed_at: Option<DateTime<Utc>>,
    _now: DateTime<Utc>,
) -> Result<(), ParseError> {
    let bytes = rest.as_bytes();
    if bytes.len() < 19 || !bytes[..19].is_ascii() {
        return Err(ParseError::InvalidPosition);
    }

    let lat_field = std::str::from_utf8(&bytes[..8]).map_err(|_| ParseError::InvalidPosition)?;
    let symbol_table = bytes[8] as char;
    let lon_field = std::str::from_utf8(&bytes[9..18]).map_err(|_| ParseError::InvalidPosition)?;
    let symbol_code = bytes[18] as char;

    let (lat, lat_ambiguous) = parse_latitude(lat_field)?;
    let (lon, lon_ambiguous) = parse_longitude(lon_field)?;

    packet.lat = Some(lat);
    packet.lon = Some(lon);
    packet.symbol_table = valid_symbol_table(symbol_table);
    packet.symbol_code = valid_symbol_code(symbol_code);
    packet.observed_at = observed_at;
    packet.confidence = if lat_ambiguous || lon_ambiguous {
        "MEDIUM"
    } else {
        "HIGH"
    };

    // The first 19 bytes are ASCII, so this is a char boundary; `get` keeps a
    // malformed line from ever panicking on a multi-byte character.
    let mut rest = rest.get(19..).ok_or(ParseError::InvalidPosition)?;
    let mut weather = None;

    if packet.symbol_code == Some('_') || looks_like_weather(rest) {
        let (parsed, consumed) = parse_weather(rest);
        weather = parsed;
        rest = &rest[consumed..];
    }

    if packet.symbol_code != Some('_')
        && let Some((course, speed)) = parse_course_speed(rest)
    {
        packet.course_deg = course;
        packet.speed_kmh = speed;
        rest = &rest[7..];
    }

    let (altitude, stripped) = strip_extensions(rest);
    packet.altitude_m = altitude;

    let (telemetry, comment) = extract_telemetry(&stripped);

    packet.comment = clean_comment(&comment);
    packet.weather = weather;
    packet.telemetry = telemetry;
    packet.packet_type = if packet.weather.is_some() || packet.symbol_code == Some('_') {
        "WEATHER"
    } else {
        "POSITION"
    };

    Ok(())
}

fn is_compressed_info(rest: &str) -> bool {
    matches!(rest.as_bytes().first(), Some(b'/' | b'\\'))
}

fn parse_compressed(
    packet: &mut AprsPacket,
    rest: &str,
    observed_at: Option<DateTime<Utc>>,
) -> Result<(), ParseError> {
    let bytes = rest.as_bytes();
    if bytes.len() < 13 || !bytes[..13].is_ascii() {
        return Err(ParseError::InvalidPosition);
    }

    let symbol_table = bytes[0] as char;
    if !matches!(symbol_table, '/' | '\\') {
        return Err(ParseError::InvalidPosition);
    }
    let lat_value = base91_u32(&bytes[1..5])?;
    let lon_value = base91_u32(&bytes[5..9])?;
    let lat = 90.0 - f64::from(lat_value) / 380_926.0;
    let lon = -180.0 + f64::from(lon_value) / 190_463.0;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return Err(ParseError::InvalidPosition);
    }

    packet.lat = Some(lat.round_to(6));
    packet.lon = Some(lon.round_to(6));
    packet.symbol_table = Some(symbol_table);
    packet.symbol_code = valid_symbol_code(bytes[9] as char);
    packet.observed_at = observed_at;
    packet.confidence = "HIGH";

    let t = bytes[12];

    if bytes[10] != b' ' {
        let c = base91_value(bytes[10]).ok_or(ParseError::InvalidPosition)?;
        let s = base91_value(bytes[11]).ok_or(ParseError::InvalidPosition)?;
        // Compression origin/NMEA source: `10` (GGA) turns `cs` into altitude.
        if (t >> 3) & 0b11 == 0b10 {
            let feet = 1.002_f64.powi(i32::from(u16::from(c) * 91 + u16::from(s)));
            packet.altitude_m = Some((feet * 0.3048).round_to(3));
        } else if c == 90 {
            // `{` is a pre-calculated radio range, not altitude.
        } else if c < 90 {
            packet.course_deg = Some(f64::from(c) * 4.0);
            let knots = 1.08_f64.powi(i32::from(s)) - 1.0;
            packet.speed_kmh = Some((knots * 1.852).round_to(3));
        }
    }

    // The fixed compressed field is ASCII and exactly 13 bytes.
    let mut rest = rest.get(13..).ok_or(ParseError::InvalidPosition)?;
    let mut weather = None;
    if packet.symbol_code == Some('_') || looks_like_weather(rest) {
        let (parsed, consumed) = parse_weather(rest);
        weather = parsed;
        rest = &rest[consumed..];
    }
    let (altitude, stripped) = strip_extensions(rest);
    if altitude.is_some() {
        packet.altitude_m = altitude;
    }
    let (telemetry, comment) = extract_telemetry(&stripped);
    packet.weather = weather;
    packet.telemetry = telemetry;
    packet.comment = clean_comment(&comment);
    packet.packet_type = if packet.weather.is_some() || packet.symbol_code == Some('_') {
        "WEATHER"
    } else {
        "POSITION"
    };

    Ok(())
}

fn base91_u32(bytes: &[u8]) -> Result<u32, ParseError> {
    if bytes.len() != 4 {
        return Err(ParseError::InvalidPosition);
    }
    let mut value = 0_u32;
    for byte in bytes {
        let digit = base91_value(*byte).ok_or(ParseError::InvalidPosition)?;
        value = value * 91 + u32::from(digit);
    }
    Ok(value)
}

fn parse_positionless_weather(
    packet: &mut AprsPacket,
    info: &str,
    now: DateTime<Utc>,
) -> Result<(), ParseError> {
    if info.len() < 6 || !info.as_bytes()[..6].is_ascii() {
        return Err(ParseError::InvalidPosition);
    }
    packet.observed_at = parse_timestamp(&info[..6], now);
    let rest = info.get(6..).ok_or(ParseError::InvalidPosition)?;
    let rest = rest.strip_prefix('z').unwrap_or(rest);
    let (weather, consumed) = parse_weather(rest);
    let (_, stripped) = strip_extensions(&rest[consumed..]);
    let (telemetry, comment) = extract_telemetry(&stripped);
    packet.weather = weather;
    packet.telemetry = telemetry;
    packet.comment = clean_comment(&comment);
    packet.packet_type = "WEATHER";
    packet.confidence = "MEDIUM";
    Ok(())
}

fn parse_telemetry(packet: &mut AprsPacket, body: &str) -> Result<(), ParseError> {
    let parts: Vec<&str> = body.split(',').collect();
    if parts.len() < 6 {
        return Err(ParseError::InvalidPosition);
    }
    let sequence = parts[0].trim();
    if sequence.is_empty() || sequence.len() > 3 {
        return Err(ParseError::InvalidPosition);
    }

    let mut analog = Vec::new();
    for part in parts.iter().skip(1).take(5) {
        analog.push(number_json(part.trim())?);
    }

    let digital = parts.get(6).map(|value| value.trim()).unwrap_or("");
    if !digital.is_empty()
        && (digital.len() != 8
            || !digital
                .chars()
                .all(|character| matches!(character, '0' | '1')))
    {
        return Err(ParseError::InvalidPosition);
    }

    packet.telemetry = Some(json!({
        "format": "TNC2",
        "sequence": sequence,
        "analog": analog,
        "digital": (!digital.is_empty()).then_some(digital),
    }));
    packet.packet_type = "TELEMETRY";
    packet.confidence = "HIGH";
    Ok(())
}

fn parse_mic_e(
    packet: &mut AprsPacket,
    destination: &str,
    info: &str,
    now: DateTime<Utc>,
) -> Result<(), ParseError> {
    let destination = destination.split(',').next().unwrap_or(destination);
    let dest = destination.as_bytes();
    if dest.len() < 6 || info.len() < 8 {
        return Err(ParseError::InvalidPosition);
    }

    let mut digits = [0_u8; 6];
    let mut north = false;
    let mut west = false;
    let mut lon_offset = false;
    let mut ambiguous = false;
    let mut standard_bits = 0_u8;
    let mut custom_bits = 0_u8;

    for index in 0..6 {
        let byte = dest[index];
        let (digit, class) = mic_e_digit(byte).ok_or(ParseError::InvalidPosition)?;
        digits[index] = digit;
        if class == MicEDigitClass::Standard {
            standard_bits += 1;
        } else if class == MicEDigitClass::Custom {
            custom_bits += 1;
        }
        if class == MicEDigitClass::Ambiguous {
            ambiguous = true;
        }
        match index {
            3 => north = (b'P'..=b'Z').contains(&byte),
            4 => lon_offset = (b'P'..=b'Z').contains(&byte),
            5 => west = (b'P'..=b'Z').contains(&byte),
            _ => {}
        }
    }

    let lat = digits[0] as f64 * 10.0
        + digits[1] as f64
        + (digits[2] as f64 * 10.0
            + digits[3] as f64
            + (digits[4] as f64 * 10.0 + digits[5] as f64) / 100.0)
            / 60.0;
    let lat = if north { lat } else { -lat };
    if !(-90.0..=90.0).contains(&lat) {
        return Err(ParseError::InvalidPosition);
    }

    let bytes = info.as_bytes();
    let d = i16::from(bytes[0]).saturating_sub(28);
    let m = i16::from(bytes[1]).saturating_sub(28);
    let h = i16::from(bytes[2]).saturating_sub(28);
    let sp = i16::from(bytes[3]).saturating_sub(28);
    let dc = i16::from(bytes[4]).saturating_sub(28);
    let se = i16::from(bytes[5]).saturating_sub(28);

    let mut lon_deg = d + if lon_offset { 100 } else { 0 };
    if (180..=189).contains(&lon_deg) {
        lon_deg -= 80;
    } else if (190..=199).contains(&lon_deg) {
        lon_deg -= 190;
    }
    let mut lon_min = m;
    if lon_min >= 60 {
        lon_min -= 60;
    }
    let lon = f64::from(lon_deg) + f64::from(lon_min) / 60.0 + f64::from(h) / 10_000.0;
    let lon = if west { -lon } else { lon };
    if !(-180.0..=180.0).contains(&lon) {
        return Err(ParseError::InvalidPosition);
    }

    let mut speed_tens = sp;
    if speed_tens >= 80 {
        speed_tens -= 80;
    }
    let units = dc / 10;
    let course_hundreds = dc % 10;
    let mut speed_knots = speed_tens * 10 + units;
    if speed_knots >= 800 {
        speed_knots -= 800;
    }
    let mut course = course_hundreds * 100 + se;
    if course >= 400 {
        course -= 400;
    }

    packet.lat = Some(lat.round_to(6));
    packet.lon = Some(lon.round_to(6));
    packet.symbol_table = valid_symbol_table(bytes[6] as char);
    packet.symbol_code = valid_symbol_code(bytes[7] as char);
    packet.speed_kmh = Some(f64::from(speed_knots) * 1.852);
    packet.course_deg = Some(f64::from(course));
    packet.observed_at = None;

    let mut comment = String::from_utf8_lossy(&bytes[8..]).into_owned();
    if packet.symbol_code == Some('_') || looks_like_weather(&comment) {
        let (weather, consumed) = parse_weather(&comment);
        packet.weather = weather;
        comment = comment[consumed..].to_string();
    }
    let (telemetry, stripped) = extract_telemetry(&comment);
    let (altitude, stripped) = strip_extensions(&stripped);
    packet.altitude_m = altitude;
    packet.comment = clean_comment(&stripped);
    packet.telemetry = telemetry;
    packet.packet_type = if packet.weather.is_some() || packet.symbol_code == Some('_') {
        "WEATHER"
    } else {
        "POSITION"
    };
    packet.confidence = if ambiguous || (standard_bits > 0 && custom_bits > 0) {
        "MEDIUM"
    } else {
        "HIGH"
    };
    let _ = now;

    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MicEDigitClass {
    Plain,
    Standard,
    Custom,
    Ambiguous,
}

fn mic_e_digit(byte: u8) -> Option<(u8, MicEDigitClass)> {
    match byte {
        b'0'..=b'9' => Some((byte - b'0', MicEDigitClass::Plain)),
        b'A'..=b'J' => Some((byte - b'A', MicEDigitClass::Custom)),
        b'P'..=b'Y' => Some((byte - b'P', MicEDigitClass::Standard)),
        b'K' | b'L' | b'Z' => Some((0, MicEDigitClass::Ambiguous)),
        _ => None,
    }
}

fn parse_latitude(field: &str) -> Result<(f64, bool), ParseError> {
    let bytes = field.as_bytes();
    if bytes.len() != 8 {
        return Err(ParseError::InvalidPosition);
    }
    let hemisphere = bytes[7];
    if !matches!(hemisphere, b'N' | b'S') {
        return Err(ParseError::InvalidPosition);
    }
    let (minutes, seconds, ambiguous) = parse_coordinate_digits(&bytes[..7], 2)?;
    let value = f64::from(minutes) + seconds / 60.0;
    if value > 90.0 {
        return Err(ParseError::InvalidPosition);
    }
    Ok((if hemisphere == b'S' { -value } else { value }, ambiguous))
}

fn parse_longitude(field: &str) -> Result<(f64, bool), ParseError> {
    let bytes = field.as_bytes();
    if bytes.len() != 9 {
        return Err(ParseError::InvalidPosition);
    }
    let hemisphere = bytes[8];
    if !matches!(hemisphere, b'E' | b'W') {
        return Err(ParseError::InvalidPosition);
    }
    let (degrees, minutes, ambiguous) = parse_coordinate_digits(&bytes[..8], 3)?;
    let value = f64::from(degrees) + minutes / 60.0;
    if value > 180.0 {
        return Err(ParseError::InvalidPosition);
    }
    Ok((if hemisphere == b'W' { -value } else { value }, ambiguous))
}

/// Parse `DDMM.hh` or `DDDMM.hh` into degrees and decimal minutes.
///
/// Spaces in the least-significant positions are APRS position ambiguity: they
/// are treated as zero and the caller marks the packet `MEDIUM`.
fn parse_coordinate_digits(
    bytes: &[u8],
    degree_digits: usize,
) -> Result<(u16, f64, bool), ParseError> {
    let dot = degree_digits + 2;
    if bytes.len() != dot + 3 || bytes[dot] != b'.' {
        return Err(ParseError::InvalidPosition);
    }

    let mut ambiguous = false;
    let mut digits = [0_u8; 8];
    for (index, byte) in bytes.iter().enumerate() {
        if index == dot {
            continue;
        }
        if *byte == b' ' {
            ambiguous = true;
            continue;
        }
        if !byte.is_ascii_digit() {
            return Err(ParseError::InvalidPosition);
        }
        digits[index] = byte - b'0';
    }

    let degrees = digits[..degree_digits]
        .iter()
        .fold(0_u16, |value, digit| value * 10 + u16::from(*digit));
    let minutes_tens = u16::from(digits[degree_digits]);
    let minutes_ones = u16::from(digits[degree_digits + 1]);
    let hundredths = u16::from(digits[dot + 1]) * 10 + u16::from(digits[dot + 2]);
    if minutes_tens > 5 {
        return Err(ParseError::InvalidPosition);
    }
    let minutes = f64::from(minutes_tens * 10 + minutes_ones) + f64::from(hundredths) / 100.0;
    if minutes >= 60.0 {
        return Err(ParseError::InvalidPosition);
    }

    Ok((degrees, minutes, ambiguous))
}

fn valid_symbol_table(character: char) -> Option<char> {
    if character.is_ascii_graphic() {
        Some(character)
    } else {
        None
    }
}

fn valid_symbol_code(character: char) -> Option<char> {
    if character.is_ascii_graphic() || character == ' ' {
        Some(character)
    } else {
        None
    }
}

fn course_speed_field(text: &str) -> bool {
    text.as_bytes()
        .iter()
        .all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b' '))
}

fn parse_course_speed(rest: &str) -> Option<(Option<f64>, Option<f64>)> {
    let bytes = rest.as_bytes();
    if bytes.len() < 7 || bytes[3] != b'/' {
        return None;
    }
    let course_text = std::str::from_utf8(&bytes[..3]).ok()?;
    let speed_text = std::str::from_utf8(&bytes[4..7]).ok()?;
    if !course_speed_field(course_text) || !course_speed_field(speed_text) {
        return None;
    }

    let course = if course_text
        .chars()
        .all(|character| character.is_ascii_digit())
    {
        let course: f64 = course_text.parse().ok()?;
        (course <= 360.0).then_some(course)
    } else {
        None
    };
    let speed = if speed_text
        .chars()
        .all(|character| character.is_ascii_digit())
    {
        let knots: f64 = speed_text.parse().ok()?;
        Some((knots * 1.852).round_to(3))
    } else {
        None
    };

    Some((course, speed))
}

/// Weather wind is `CCC/SSS`: direction in degrees and speed in **mph**.
fn parse_wind(rest: &str) -> Option<(Option<f64>, Option<f64>)> {
    let bytes = rest.as_bytes();
    if bytes.len() < 7 || bytes[3] != b'/' {
        return None;
    }
    let direction_text = std::str::from_utf8(&bytes[..3]).ok()?;
    let speed_text = std::str::from_utf8(&bytes[4..7]).ok()?;

    let direction = if direction_text
        .chars()
        .all(|character| character.is_ascii_digit())
    {
        let direction: f64 = direction_text.parse().ok()?;
        (direction <= 360.0).then_some(direction)
    } else {
        None
    };
    let speed = if speed_text
        .chars()
        .all(|character| character.is_ascii_digit())
    {
        Some(speed_text.parse::<f64>().ok()?)
    } else {
        None
    };

    Some((direction, speed))
}

fn looks_like_weather(rest: &str) -> bool {
    let bytes = rest.as_bytes();
    if bytes.len() >= 7
        && bytes[3] == b'/'
        && bytes[..3]
            .iter()
            .all(|byte| byte.is_ascii_digit() || *byte == b'.')
        && bytes[4..7]
            .iter()
            .all(|byte| byte.is_ascii_digit() || *byte == b'.')
    {
        return bytes
            .get(7)
            .is_some_and(|byte| matches!(byte, b'g' | b't' | b'r' | b'p' | b'P' | b'h' | b'b'));
    }
    matches!(
        bytes.first(),
        Some(b'g' | b't' | b'r' | b'p' | b'P' | b'h' | b'b')
    )
}

/// Parse the fixed-order weather fields. Returns the JSON value and the number
/// of consumed bytes so the remaining free text stays the comment.
fn parse_weather(rest: &str) -> (Option<Value>, usize) {
    let mut object = Map::new();
    let mut offset = 0;

    if let Some((direction, speed_mph)) = parse_wind(rest) {
        if let Some(direction) = direction {
            object.insert("wind_dir_deg".to_string(), json!(direction));
        }
        if let Some(speed_mph) = speed_mph {
            object.insert(
                "wind_speed_kmh".to_string(),
                json!((speed_mph * 1.609_344).round_to(3)),
            );
        }
        offset += 7;
    }

    // APRS weather fields are in imperial units; the API stores metric.
    offset += take_weather_field(
        rest,
        offset,
        "g",
        3,
        |text, object| {
            if let Some(value) = mph_to_kmh(text) {
                object.insert("wind_gust_kmh".to_string(), json!(value));
            }
        },
        &mut object,
    );
    offset += take_weather_field(
        rest,
        offset,
        "t",
        3,
        |text, object| {
            if let Some(value) = fahrenheit_to_celsius(text) {
                object.insert("temp_c".to_string(), json!(value));
            }
        },
        &mut object,
    );
    offset += take_weather_field(
        rest,
        offset,
        "r",
        3,
        |text, object| {
            if let Some(value) = hundredths_inch_to_mm(text) {
                object.insert("rain_1h_mm".to_string(), json!(value));
            }
        },
        &mut object,
    );
    offset += take_weather_field(
        rest,
        offset,
        "p",
        3,
        |text, object| {
            if let Some(value) = hundredths_inch_to_mm(text) {
                object.insert("rain_24h_mm".to_string(), json!(value));
            }
        },
        &mut object,
    );
    offset += take_weather_field(
        rest,
        offset,
        "P",
        3,
        |text, object| {
            if let Some(value) = hundredths_inch_to_mm(text) {
                object.insert("rain_midnight_mm".to_string(), json!(value));
            }
        },
        &mut object,
    );
    offset += take_weather_field(
        rest,
        offset,
        "h",
        2,
        |text, object| {
            if let Some(value) = humidity(text) {
                object.insert("humidity_pct".to_string(), json!(value));
            }
        },
        &mut object,
    );
    offset += take_weather_field(
        rest,
        offset,
        "b",
        5,
        |text, object| {
            if let Some(value) = pressure(text) {
                object.insert("pressure_hpa".to_string(), json!(value));
            }
        },
        &mut object,
    );

    // Luminosity and snowfall are optional and rarely present.
    offset += take_weather_field(
        rest,
        offset,
        "L",
        3,
        |text, object| {
            if let Some(value) = plain_number(text) {
                object.insert("luminosity_wm2".to_string(), json!(value));
            }
        },
        &mut object,
    );
    offset += take_weather_field(
        rest,
        offset,
        "s",
        3,
        |text, object| {
            if let Some(value) = inches_to_mm(text) {
                object.insert("snow_24h_mm".to_string(), json!(value));
            }
        },
        &mut object,
    );

    let value = (!object.is_empty()).then_some(Value::Object(object));
    (value, offset)
}

fn take_weather_field<F>(
    rest: &str,
    offset: usize,
    prefix: &str,
    digits: usize,
    mut apply: F,
    object: &mut Map<String, Value>,
) -> usize
where
    F: FnMut(&str, &mut Map<String, Value>),
{
    let bytes = rest.as_bytes();
    if bytes.len() < offset + 1 + digits || bytes[offset] != prefix.as_bytes()[0] {
        return 0;
    }
    let Some(field) = rest.get(offset + 1..offset + 1 + digits) else {
        return 0;
    };
    apply(field, object);
    1 + digits
}

fn plain_number(text: &str) -> Option<f64> {
    if text.is_empty() || !text.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    text.parse::<f64>().ok().filter(|value| value.is_finite())
}

fn mph_to_kmh(text: &str) -> Option<f64> {
    plain_number(text).map(|value| (value * 1.609_344).round_to(3))
}

fn fahrenheit_to_celsius(text: &str) -> Option<f64> {
    let value = text.parse::<f64>().ok()?;
    if !value.is_finite() {
        return None;
    }
    let celsius = (value - 32.0) * 5.0 / 9.0;
    if !(-90.0..=60.0).contains(&celsius) {
        return None;
    }
    Some(celsius.round_to(2))
}

fn hundredths_inch_to_mm(text: &str) -> Option<f64> {
    plain_number(text).map(|value| (value * 25.4 / 100.0).round_to(2))
}

fn inches_to_mm(text: &str) -> Option<f64> {
    plain_number(text).map(|value| (value * 25.4).round_to(2))
}

fn humidity(text: &str) -> Option<f64> {
    let value: u32 = text.parse().ok()?;
    if value > 100 {
        return None;
    }
    Some(if value == 0 { 100.0 } else { value as f64 })
}

fn pressure(text: &str) -> Option<f64> {
    let value: f64 = text.parse().ok()?;
    let hpa = value / 10.0;
    (800.0..=1100.0).contains(&hpa).then_some(hpa)
}

/// Remove `/A=hhhhhh` altitude, `/B=...` radio metadata and `/N...` status
/// extensions from the free text.
fn strip_extensions(rest: &str) -> (Option<f64>, String) {
    let mut altitude = None;
    let mut output = String::with_capacity(rest.len());
    let mut remaining = rest;

    while let Some(index) = remaining.find('/') {
        output.push_str(&remaining[..index]);
        // `index` points at ASCII `/`; the next byte is always a char boundary.
        let Some(tail) = remaining.get(index + 1..) else {
            break;
        };
        let mut consumed = None;

        if let Some(value) = tail.strip_prefix("A=") {
            if let Some(digits) = value.as_bytes().get(..6)
                && digits.iter().all(u8::is_ascii_digit)
            {
                let digits = std::str::from_utf8(digits).expect("ASCII digits are valid UTF-8");
                let feet: f64 = digits.parse().unwrap_or(0.0);
                let metres = (feet * 0.3048).round_to(3);
                if (-1000.0..=50_000.0).contains(&metres) {
                    altitude = Some(metres);
                }
                consumed = Some(8);
            }
        } else if tail.starts_with("B=") {
            let end = tail
                .find(|character: char| !(character.is_ascii_alphanumeric() || character == '='));
            consumed = Some(end.unwrap_or(tail.len()));
        } else if let Some(after_n) = tail.strip_prefix('N')
            && after_n
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
        {
            let end = after_n
                .find(|character: char| !character.is_ascii_alphanumeric())
                .unwrap_or(after_n.len());
            let total = 1 + end;
            if total <= 5 {
                consumed = Some(total);
            }
        }

        match consumed.and_then(|length| tail.get(length..)) {
            Some(next) => remaining = next,
            None => {
                output.push('/');
                remaining = tail;
            }
        }
    }

    output.push_str(remaining);
    (altitude, output)
}

/// Extract a base91 telemetry token (`|...|`) and return the free text without
/// that token. Invalid tokens are left untouched.
fn extract_telemetry(rest: &str) -> (Option<Value>, String) {
    let mut search_from = 0;
    while let Some(segment) = rest.get(search_from..) {
        let Some(start_relative) = segment.find('|') else {
            break;
        };
        let start = search_from + start_relative;
        let Some(after_start) = rest.get(start + 1..) else {
            break;
        };
        let Some(end_relative) = after_start.find('|') else {
            break;
        };
        let end = start + 1 + end_relative;
        let Some(token) = rest.get(start + 1..end) else {
            break;
        };
        if let Some(value) = parse_base91_telemetry(token) {
            let mut comment = String::with_capacity(rest.len() - (end - start + 1));
            comment.push_str(&rest[..start]);
            comment.push_str(&rest[end + 1..]);
            return (Some(value), comment);
        }
        search_from = end + 1;
    }
    (None, rest.to_string())
}

fn parse_base91_telemetry(token: &str) -> Option<Value> {
    let bytes = token.as_bytes();
    if bytes.len() < 4 || bytes.len() > 14 || !bytes.len().is_multiple_of(2) {
        return None;
    }
    let mut values = Vec::new();
    for pair in bytes.chunks(2) {
        let high = base91_value(pair[0])?;
        let low = base91_value(pair[1])?;
        values.push(u16::from(high) * 91 + u16::from(low));
    }
    if values.len() < 2 {
        return None;
    }

    let sequence = format!("{:02}", values[0]);
    let digital = if values.len() >= 7 {
        Some(format!(
            "{:08b}",
            values.last().copied().unwrap_or(0) & 0xff
        ))
    } else {
        None
    };
    let analog_end = if digital.is_some() {
        values.len() - 1
    } else {
        values.len()
    };
    let analog: Vec<Value> = values[1..analog_end]
        .iter()
        .map(|value| json!(value))
        .collect();

    Some(json!({
        "format": "BASE91",
        "sequence": sequence,
        "analog": analog,
        "digital": digital,
    }))
}

fn base91_value(byte: u8) -> Option<u8> {
    if (33..=123).contains(&byte) {
        Some(byte - 33)
    } else {
        None
    }
}

fn clean_comment(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|character| !character.is_control() || *character == '\t')
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(MAX_COMMENT_CHARS).collect())
}

fn number_json(text: &str) -> Result<Value, ParseError> {
    let value: f64 = text.parse().map_err(|_| ParseError::InvalidPosition)?;
    if !value.is_finite() {
        return Err(ParseError::InvalidPosition);
    }
    if value.fract() == 0.0 {
        Ok(json!(value as i64))
    } else {
        Ok(json!(value))
    }
}

/// Build a timestamp from APRS `DDHHMM` in the current UTC month.
fn parse_timestamp(raw: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let bytes = raw.as_bytes();
    if bytes.len() < 6 || !bytes[..6].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let day: u32 = std::str::from_utf8(&bytes[..2]).ok()?.parse().ok()?;
    let hour: u32 = std::str::from_utf8(&bytes[2..4]).ok()?.parse().ok()?;
    let minute: u32 = std::str::from_utf8(&bytes[4..6]).ok()?.parse().ok()?;
    if !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }

    let mut date = NaiveDate::from_ymd_opt(now.year(), now.month(), day)?;
    let mut timestamp = date.and_hms_opt(hour, minute, 0)?.and_utc();
    if timestamp > now + TimeDelta::days(1) {
        date = previous_month(now.year(), now.month(), day)?;
        timestamp = date.and_hms_opt(hour, minute, 0)?.and_utc();
    }
    Some(timestamp)
}

fn previous_month(year: i32, month: u32, day: u32) -> Option<NaiveDate> {
    let (year, month) = if month == 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    };
    for candidate_day in (1..=day).rev() {
        if let Some(date) = NaiveDate::from_ymd_opt(year, month, candidate_day) {
            return Some(date);
        }
    }
    None
}

/// Validation state for one stream session.
///
/// The filter is deliberately in-memory: an APRS packet is untrusted and a
/// per-packet DB lookup would not scale. It enforces the configured bbox,
/// age/range limits, deduplicates the 30 s window, and rejects implausible
/// position jumps.
#[derive(Debug)]
pub struct AprsFilter {
    pub bbox: Bbox,
    pub dedupe: HashMap<(String, u64), DateTime<Utc>>,
    pub positions: HashMap<String, (f64, f64, DateTime<Utc>)>,
    /// `APRS_MAX_PACKET_AGE_SECS`; the default is 24 h.
    pub max_age: TimeDelta,
}

impl AprsFilter {
    pub fn new(bbox: Bbox) -> Self {
        Self {
            bbox,
            dedupe: HashMap::new(),
            positions: HashMap::new(),
            max_age: MAX_PACKET_AGE,
        }
    }

    pub fn with_max_age(mut self, max_age: TimeDelta) -> Self {
        self.max_age = max_age;
        self
    }

    /// Validate and admit a parsed packet. Returns `None` for a duplicate,
    /// out-of-box position, stale/future timestamp, or spoofed jump.
    pub fn accept(&mut self, mut packet: AprsPacket, now: DateTime<Utc>) -> Option<AprsPacket> {
        let key = (packet.callsign.clone(), packet.fingerprint);
        if let Some(seen) = self.dedupe.get(&key)
            && now - *seen <= DEDUPE_WINDOW
        {
            return None;
        }

        if let Some(observed_at) = packet.observed_at {
            if observed_at > now + MAX_FUTURE {
                return None;
            }
            if observed_at < now - self.max_age {
                return None;
            }
            if now - observed_at > TimeDelta::minutes(15) && packet.has_position() {
                packet.confidence = "MEDIUM";
            }
        }

        if let Some(lat) = packet.lat
            && let Some(lon) = packet.lon
        {
            if !lat.is_finite()
                || !lon.is_finite()
                || !(-90.0..=90.0).contains(&lat)
                || !(-180.0..=180.0).contains(&lon)
                || (lat == 0.0 && lon == 0.0)
            {
                return None;
            }
            if !self.bbox.contains(lon, lat) {
                return None;
            }

            if let Some((last_lat, last_lon, last_at)) = self.positions.get(&packet.callsign) {
                let elapsed = now - *last_at;
                if elapsed >= TimeDelta::zero() && elapsed <= TimeDelta::minutes(1) {
                    let distance = haversine_km(*last_lat, *last_lon, lat, lon);
                    if distance > MAX_JUMP_KM {
                        return None;
                    }
                    let hours = elapsed.num_milliseconds().max(1) as f64 / 3_600_000.0;
                    let implied_speed = distance / hours;
                    if implied_speed > MAX_PLAUSIBLE_KMH
                        && matches!(packet.symbol_code, Some('#' | '>' | 'v' | '-'))
                    {
                        packet.confidence = "LOW";
                    }
                }
            }

            if let Some(altitude) = packet.altitude_m
                && !(-1000.0..=50_000.0).contains(&altitude)
            {
                return None;
            }
            if let Some(speed) = packet.speed_kmh
                && !(0.0..=2000.0).contains(&speed)
            {
                return None;
            }
            if let Some(course) = packet.course_deg
                && !(0.0..=360.0).contains(&course)
            {
                return None;
            }

            self.positions
                .insert(packet.callsign.clone(), (lat, lon, now));
        }

        self.dedupe.insert(key, now);
        Some(packet)
    }

    /// Drop duplicate/position entries older than their windows.
    pub fn prune(&mut self, now: DateTime<Utc>) {
        self.dedupe.retain(|_, seen| now - *seen <= DEDUPE_WINDOW);
        self.positions
            .retain(|_, (_, _, seen)| now - *seen <= POSITION_GUARD_MAX_AGE);
    }
}

fn haversine_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    const EARTH_RADIUS_KM: f64 = 6371.0088;
    let lat1 = lat1.to_radians();
    let lat2 = lat2.to_radians();
    let delta_lat = (lat2 - lat1) / 2.0;
    let delta_lon = (lon2 - lon1).to_radians() / 2.0;
    let a = delta_lat.sin().powi(2) + lat1.cos() * lat2.cos() * delta_lon.sin().powi(2);
    2.0 * EARTH_RADIUS_KM * a.sqrt().asin()
}

/// Heartbeat state for one APRS stream attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamHealth {
    connected: bool,
    logged_in: bool,
    /// Set on a successful login and preserved through a disconnect so the
    /// reconnect loop can tell whether the session was stable.
    logged_in_at: Option<Instant>,
    /// A batch is still pending after a failed write. Keep the stream degraded
    /// (and keep the last error) until a retry succeeds.
    flush_error: Option<String>,
    status: HeartbeatStatus,
    stats: RunStats,
}

impl StreamHealth {
    pub fn new() -> Self {
        Self {
            connected: false,
            logged_in: false,
            logged_in_at: None,
            flush_error: None,
            status: HeartbeatStatus::Unknown,
            stats: RunStats::default(),
        }
    }

    pub fn begin_session(&mut self) {
        self.connected = false;
        self.logged_in = false;
        self.logged_in_at = None;
        self.flush_error = None;
    }

    pub fn connected(&mut self) {
        self.connected = true;
        self.status = HeartbeatStatus::Running;
    }

    pub fn logged_in(&mut self) {
        self.connected = true;
        self.logged_in = true;
        self.logged_in_at = Some(Instant::now());
        self.status = HeartbeatStatus::Ok;
    }

    pub fn logged_in_ok(&self) -> bool {
        self.logged_in
    }

    /// Whether the current (or most recent) logged-in session lasted long
    /// enough to prove the endpoint works.
    pub fn session_stable(&self, threshold: Duration) -> bool {
        self.logged_in_at
            .is_some_and(|logged_in_at| logged_in_at.elapsed() >= threshold)
    }

    pub fn logged_out(&mut self) {
        self.logged_in = false;
        self.status = HeartbeatStatus::Degraded;
    }

    pub fn login_rejected(&mut self) {
        self.connected = false;
        self.logged_in = false;
        self.logged_in_at = None;
        self.status = HeartbeatStatus::Failed;
    }

    /// Mark a read/connection stall as degraded. A FAILED session is terminal
    /// for this attempt and is never downgraded.
    pub fn stalled(&mut self) {
        if self.status != HeartbeatStatus::Failed {
            self.status = HeartbeatStatus::Degraded;
        }
    }

    /// Repeated connect failures reach the terminal FAILED state.
    pub fn failed(&mut self) {
        self.connected = false;
        self.logged_in = false;
        self.status = HeartbeatStatus::Failed;
    }

    pub fn flush_failed(&mut self, error: impl Into<String>) {
        self.flush_error = Some(error.into());
        self.stalled();
    }

    /// A retrying flush reached the database: the pending error is cleared.
    pub fn flush_succeeded(&mut self) {
        self.flush_error = None;
    }

    pub fn flush_error(&self) -> Option<&str> {
        self.flush_error.as_deref()
    }

    pub fn keepalive(&mut self) {
        self.status = if self.logged_in && self.flush_error.is_none() {
            HeartbeatStatus::Ok
        } else {
            HeartbeatStatus::Degraded
        };
    }

    pub fn record(&mut self, changed: bool) {
        self.stats.seen = self.stats.seen.saturating_add(1);
        if changed {
            self.stats.changed = self.stats.changed.saturating_add(1);
        }
    }

    pub fn status(&self) -> HeartbeatStatus {
        self.status
    }

    pub fn stats(&self) -> RunStats {
        self.stats
    }
}

impl Default for StreamHealth {
    fn default() -> Self {
        Self::new()
    }
}

/// Build the exact APRS-IS login line.
///
/// `pass -1` is receive-only. The software name/version must be one word each
/// and the filter is the login-line area filter.
pub fn login_line(
    callsign: &str,
    app_name: &str,
    app_version: &str,
    filter: &str,
) -> anyhow::Result<String> {
    let callsign = callsign.trim();
    if callsign.is_empty() {
        bail!("APRS_CALLSIGN is required for the APRS-IS login");
    }
    if callsign.eq_ignore_ascii_case("N0CALL") || callsign.starts_with("N0CALL-") {
        bail!("APRS_CALLSIGN must be a licensed sponsor callsign, not N0CALL");
    }
    if !valid_login_callsign(callsign) {
        bail!("APRS_CALLSIGN must be 3-9 alphanumerics with an optional 1-2 character SSID");
    }
    if filter.trim().is_empty() || filter.contains(['\r', '\n']) {
        bail!("APRS_FILTER must be a non-empty single line");
    }
    if app_name.is_empty() || app_version.is_empty() {
        bail!("APRS_APP_NAME and APRS_APP_VERSION must not be empty");
    }
    if app_name.contains(char::is_whitespace) || app_version.contains(char::is_whitespace) {
        bail!("APRS_APP_NAME and APRS_APP_VERSION must not contain spaces");
    }
    let line = format!("user {callsign} pass -1 vers {app_name} {app_version} filter {filter}\r\n");
    if line.len() > MAX_LINE_BYTES {
        bail!("the APRS login line exceeds 512 bytes");
    }
    Ok(line)
}

/// Build the server-side area filter from a bbox.
///
/// APRS area filters are `a/latN/lonW/latS/lonE` with a northern/western
/// upper-left corner first.
pub fn area_filter(bbox: Bbox) -> String {
    format!(
        "a/{}/{}/{}/{}",
        bbox.max_lat, bbox.min_lon, bbox.min_lat, bbox.max_lon
    )
}

/// Exponential reconnect delay: 1, 2, 4, ... capped at `cap`.
pub fn reconnect_delay(failures: u32, cap: Duration) -> Duration {
    reconnect_delay_with_base(failures, Duration::from_secs(1), cap)
}

/// [`reconnect_delay`] with an explicit base delay.
pub fn reconnect_delay_with_base(failures: u32, base: Duration, cap: Duration) -> Duration {
    let exponent = failures.saturating_sub(1).min(16);
    let factor = 1_u32 << exponent;
    base.saturating_mul(factor).min(cap)
}

/// Failure streak for continuous-mode reconnects.
#[derive(Debug, Clone, Copy)]
pub struct ReconnectBackoff {
    failures: u32,
    base: Duration,
    cap: Duration,
}

impl ReconnectBackoff {
    pub fn new(cap: Duration) -> Self {
        Self {
            failures: 0,
            base: Duration::from_secs(1),
            cap,
        }
    }

    pub fn with_base(base: Duration, cap: Duration) -> Self {
        Self {
            failures: 0,
            base,
            cap,
        }
    }

    pub fn connected(&mut self) {
        self.failures = 0;
    }

    pub fn failed(&mut self) -> Duration {
        self.failures = self.failures.saturating_add(1);
        reconnect_delay_with_base(self.failures, self.base, self.cap)
    }
}

/// Stream APRS-IS for `APRS_ONCE_SECS` (`--once`) or until the process stops.
pub async fn run_once(ctx: &WorkerContext) -> anyhow::Result<RunStats> {
    if !ctx.config.aprs_enabled {
        bail!("APRS_ENABLED is false; refusing to connect to APRS-IS");
    }
    if ctx.config.aprs_callsign.trim().is_empty() {
        bail!("APRS_CALLSIGN is required before the APRS worker can connect");
    }

    let mut filter = AprsFilter::new(ctx.config.aprs_bbox).with_max_age(TimeDelta::seconds(
        ctx.config.aprs_max_packet_age_secs as i64,
    ));
    let mut health = StreamHealth::new();

    if ctx.once {
        health.begin_session();
        stream_session(ctx, &mut filter, &mut health, Some(ctx.config.aprs_once)).await?;
        if !health.logged_in_ok() {
            bail!("the APRS-IS --once stream ended before a successful login");
        }
        return Ok(health.stats());
    }

    let mut backoff = ReconnectBackoff::with_base(
        ctx.config.aprs_reconnect_base,
        ctx.config.aprs_max_reconnect,
    );
    let mut consecutive_failures = 0_u32;
    loop {
        health.begin_session();
        match stream_session(ctx, &mut filter, &mut health, None).await {
            Ok(()) => {
                backoff.connected();
                consecutive_failures = 0;
            }
            Err(error) => {
                // A session that stayed logged in for the stable threshold
                // proves the endpoint/configuration works; a later transient
                // disconnect starts from the base delay again.
                if health.session_stable(ctx.config.aprs_stable_session) {
                    backoff.connected();
                    consecutive_failures = 0;
                }

                // A login rejection is a fatal configuration problem, not a
                // transient network failure: fail the heartbeat and stop.
                if health.status() == HeartbeatStatus::Failed
                    && error.to_string().contains("login rejected")
                {
                    let message = short_error(&error);
                    write_heartbeat(ctx, &health, Some(&message)).await;
                    return Err(error);
                }
                consecutive_failures = consecutive_failures.saturating_add(1);
                let message = short_error(&error);
                if consecutive_failures >= 5 {
                    health.failed();
                    write_heartbeat(ctx, &health, Some(&message)).await;
                }
                let delay = backoff.failed();
                tracing::warn!(error = %message, ?delay, "APRS-IS stream disconnected; reconnecting");
                tokio::time::sleep(delay).await;
            }
        }
    }
}

async fn stream_session(
    ctx: &WorkerContext,
    filter: &mut AprsFilter,
    health: &mut StreamHealth,
    once: Option<Duration>,
) -> anyhow::Result<()> {
    match stream_connected(ctx, filter, health, once).await {
        Ok(()) => Ok(()),
        Err(error) => {
            if health.status() != HeartbeatStatus::Failed {
                health.logged_out();
            }
            write_heartbeat(ctx, health, Some(&short_error(&error))).await;
            Err(error)
        }
    }
}

async fn stream_connected(
    ctx: &WorkerContext,
    filter: &mut AprsFilter,
    health: &mut StreamHealth,
    once: Option<Duration>,
) -> anyhow::Result<()> {
    let address = format!("{}:{}", ctx.config.aprs_server, ctx.config.aprs_port);
    let stream = match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(&address)).await {
        Ok(Ok(stream)) => stream,
        first => {
            let first_error = match first {
                Ok(Err(error)) => error.to_string(),
                Err(_) => "connect timed out".to_string(),
                Ok(Ok(_)) => unreachable!("the successful branch was handled above"),
            };
            let fallback = format!(
                "{}:{}",
                ctx.config.aprs_fallback_server, ctx.config.aprs_port
            );
            tracing::warn!(
                primary = %address,
                fallback = %fallback,
                error = %first_error,
                "APRS-IS primary connect failed; trying the fallback server"
            );
            tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(&fallback))
                .await
                .with_context(|| format!("connecting to APRS-IS fallback {fallback}"))?
                .with_context(|| format!("connecting to APRS-IS fallback {fallback}"))?
        }
    };
    let stream = stream;
    stream.set_nodelay(true)?;
    health.connected();

    // The server banner arrives before the login line is accepted.
    let mut reader = BufReader::new(stream);
    let banner = read_line_with_timeout(&mut reader, ctx.config.aprs_read_timeout)
        .await?
        .ok_or_else(|| anyhow!("APRS-IS closed before sending a banner"))?;
    if !banner.starts_with('#') {
        bail!("APRS-IS did not send the expected banner");
    }

    let login = login_line(
        &ctx.config.aprs_callsign,
        &ctx.config.aprs_app_name,
        &ctx.config.aprs_app_version,
        &ctx.config.aprs_filter,
    )?;
    reader.get_mut().write_all(login.as_bytes()).await?;
    reader.get_mut().flush().await?;

    // Wait for the login response. A `# logresp ... unverified` line is the
    // expected success response for a receive-only `pass -1` connection.
    loop {
        let line = read_line_with_timeout(&mut reader, ctx.config.aprs_read_timeout)
            .await?
            .ok_or_else(|| anyhow!("APRS-IS closed before the login response"))?;
        if let Some(rest) = line.strip_prefix("# logresp ") {
            if rest.contains("unverified") || rest.contains("verified") {
                health.logged_in();
                write_heartbeat(ctx, health, None).await;
                break;
            }
            bail!("APRS-IS login rejected: {}", rest.trim());
        }
        if line.starts_with("# Login by user not allowed") {
            health.login_rejected();
            bail!("APRS-IS login rejected: login by user not allowed");
        }
        // Ignore any other comment line while waiting for the response.
    }

    let mut keepalive = tokio::time::interval_at(
        Instant::now() + ctx.config.aprs_heartbeat_interval,
        ctx.config.aprs_heartbeat_interval,
    );
    let mut flush_tick = tokio::time::interval_at(
        Instant::now() + ctx.config.aprs_flush_interval,
        ctx.config.aprs_flush_interval,
    );
    let deadline = once.map(|duration| Instant::now() + duration);
    let mut pending: Vec<AprsPacket> = Vec::with_capacity(ctx.config.aprs_batch_size);

    // A dedicated reader owns the socket buffer and its partial line across
    // every select iteration. Cancelling a `read_until` future (as the old
    // select did on each heartbeat/flush tick) could drop buffered bytes and
    // reset the idle clock.
    let (line_tx, mut line_rx) = mpsc::channel::<anyhow::Result<String>>(64);
    let read_task = tokio::spawn(async move {
        loop {
            match read_line_capped(&mut reader, MAX_READ_BYTES).await {
                Ok(Some(line)) => {
                    if line_tx.send(Ok(line)).await.is_err() {
                        break;
                    }
                }
                Ok(None) => {
                    let _ = line_tx
                        .send(Err(anyhow!("APRS-IS closed the connection")))
                        .await;
                    break;
                }
                Err(error) => {
                    let _ = line_tx.send(Err(error)).await;
                    break;
                }
            }
        }
    });

    let mut last_line_at = Instant::now();
    let mut saw_line = false;
    let mut idle_deadline = last_line_at + ctx.config.aprs_read_timeout;

    let outcome = loop {
        tokio::select! {
            _ = wait_for_deadline(deadline) => {
                break Ok(());
            }
            _ = tokio::time::sleep_until(idle_deadline) => {
                let error = anyhow!(
                    "APRS-IS read timeout after {} seconds",
                    ctx.config.aprs_read_timeout.as_secs()
                );
                health.stalled();
                write_heartbeat(ctx, health, Some(&short_error(&error))).await;
                break Err(error);
            }
            _ = keepalive.tick() => {
                // A keepalive tick is not proof of life. The server sends a
                // comment every ~20 s; a full heartbeat interval without any
                // line is degraded, and the idle deadline closes the socket.
                // A pending failed batch also keeps the stream degraded until
                // a retry succeeds.
                let message = if let Some(error) = health.flush_error().map(str::to_string) {
                    Some(error)
                } else if !saw_line {
                    Some("no APRS-IS line received yet".to_string())
                } else if last_line_at.elapsed() >= ctx.config.aprs_heartbeat_interval {
                    Some(format!(
                        "no APRS-IS line for {} seconds",
                        last_line_at.elapsed().as_secs()
                    ))
                } else {
                    None
                };

                match message {
                    Some(message) => {
                        health.stalled();
                        write_heartbeat(ctx, health, Some(&message)).await;
                    }
                    None => {
                        health.keepalive();
                        write_heartbeat(ctx, health, None).await;
                    }
                }
                filter.prune(Utc::now());
            }
            _ = flush_tick.tick() => {
                if let Err(error) = flush(ctx, &mut pending, health).await {
                    tracing::warn!(%error, "APRS batch flush failed; batch retained for retry");
                }
            }
            result = line_rx.recv() => {
                let line = match result {
                    Some(Ok(line)) => line,
                    Some(Err(error)) => break Err(error),
                    None => break Err(anyhow!("the APRS-IS reader task ended")),
                };
                last_line_at = Instant::now();
                saw_line = true;
                idle_deadline = last_line_at + ctx.config.aprs_read_timeout;
                if line.is_empty() {
                    continue;
                }
                if line.starts_with('#') {
                    continue;
                }
                match parse_tnc2(&line) {
                    Ok(packet) => {
                        if let Some(packet) = filter.accept(packet, Utc::now()) {
                            pending.push(packet);
                            if pending.len() >= ctx.config.aprs_batch_size
                                && let Err(error) = flush(ctx, &mut pending, health).await
                            {
                                tracing::warn!(%error, "APRS batch flush failed; batch retained for retry");
                            }
                        }
                    }
                    Err(error) => {
                        tracing::debug!(error = %error, line = %line, "ignoring an unparseable APRS line");
                    }
                }
            }
        }
    };

    read_task.abort();
    let _ = read_task.await;

    let final_flush = flush(ctx, &mut pending, health).await;
    match (outcome, final_flush) {
        (Ok(()), Err(error)) => Err(error),
        (outcome, _) => outcome,
    }
}

async fn flush(
    ctx: &WorkerContext,
    pending: &mut Vec<AprsPacket>,
    health: &mut StreamHealth,
) -> anyhow::Result<()> {
    if pending.is_empty() {
        return Ok(());
    }
    let now = Utc::now();
    let drafts: Vec<AprsDraft> = pending
        .iter()
        .map(|packet| AprsDraft::from_packet(packet, now))
        .collect();
    match db::upsert_aprs_batch(&ctx.pool, &drafts).await {
        Ok(stats) => {
            pending.clear();
            health.flush_succeeded();
            // Every accepted packet is `seen`; only a row whose upsert actually
            // changed current state is `changed`.
            health.stats.seen = health.stats.seen.saturating_add(stats.seen);
            health.stats.changed = health.stats.changed.saturating_add(stats.changed);
            Ok(())
        }
        Err(error) => {
            let message = short_error(&error);
            health.flush_failed(message.clone());
            write_heartbeat(ctx, health, Some(&message)).await;
            Err(error)
        }
    }
}

async fn read_line_with_timeout(
    reader: &mut BufReader<TcpStream>,
    timeout: Duration,
) -> anyhow::Result<Option<String>> {
    tokio::time::timeout(timeout, read_line_capped(reader, MAX_READ_BYTES))
        .await
        .context("timed out waiting for an APRS-IS line")?
}

/// Read one newline-terminated line without allocating past `max` bytes.
///
/// `fill_buf`/`consume` keep the reader's own buffer intact, so a partial line
/// survives a future that yields between bytes. EOF with a non-empty buffer
/// returns the final line.
async fn read_line_capped(
    reader: &mut BufReader<TcpStream>,
    max: usize,
) -> anyhow::Result<Option<String>> {
    let mut bytes = Vec::with_capacity(256);

    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            if bytes.is_empty() {
                return Ok(None);
            }
            break;
        }

        let newline = available.iter().position(|byte| *byte == b'\n');
        let take = newline.unwrap_or(available.len());
        if bytes.len().saturating_add(take) > max {
            bail!("APRS-IS line exceeds the {max}-byte read buffer");
        }
        bytes.extend_from_slice(&available[..take]);
        let consumed = newline.map_or(take, |index| index + 1);
        reader.consume(consumed);

        if newline.is_some() {
            break;
        }
    }

    // APRS-IS comments are often Latin-1; decode lossily so one non-UTF-8
    // comment cannot drop the stream.
    let line = String::from_utf8_lossy(&bytes);
    Ok(Some(line.trim_end_matches(['\r', '\n']).to_string()))
}

async fn wait_for_deadline(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

async fn write_heartbeat(ctx: &WorkerContext, health: &StreamHealth, error: Option<&str>) {
    let expected = SourceKind::Aprs.expected_interval(&ctx.config);
    if let Err(write_error) = upsert_heartbeat(
        &ctx.pool,
        SourceKind::Aprs.as_str(),
        health.status(),
        expected,
        health.stats(),
        error,
    )
    .await
    {
        tracing::warn!(%write_error, "could not write the APRS heartbeat");
    }
}

trait RoundTo {
    fn round_to(self, places: u32) -> Self;
}

impl RoundTo for f64 {
    fn round_to(self, places: u32) -> Self {
        let factor = 10_f64.powi(places as i32);
        (self * factor).round() / factor
    }
}

#[cfg(test)]
mod tests {
    use chrono::Timelike;

    use super::*;

    fn fixture_time() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-12-04T02:16:39Z")
            .expect("fixture timestamp")
            .with_timezone(&Utc)
    }

    #[test]
    fn parses_uncompressed_weather_fixture() {
        let raw = "SQ9IAB-13>APU25N,TCPIP*,qAC,T2KA:@040216z4958.89N/02004.33E_000/000g000t033r000p000P000h85b10511op. Rafal QRV SR9OA {UIV32N}";
        let packet = parse_tnc2_at(raw, fixture_time()).expect("fixture parses");

        assert_eq!(packet.callsign, "SQ9IAB-13");
        assert_eq!(packet.base_callsign, "SQ9IAB");
        assert_eq!(packet.ssid.as_deref(), Some("13"));
        assert_eq!(packet.packet_type, "WEATHER");
        assert_eq!(packet.lat, Some(49.9815));
        assert_eq!(packet.lon.map(|value| value.round_to(6)), Some(20.072167));
        assert_eq!(
            packet.observed_at,
            Some(fixture_time().with_second(0).unwrap())
        );
        assert_eq!(packet.symbol_table, Some('/'));
        assert_eq!(packet.symbol_code, Some('_'));
        assert_eq!(
            packet.comment.as_deref(),
            Some("op. Rafal QRV SR9OA {UIV32N}")
        );
        let weather = packet.weather.expect("weather");
        assert_eq!(weather["wind_dir_deg"], 0.0);
        assert_eq!(weather["temp_c"], 0.56);
        assert_eq!(weather["humidity_pct"], 85.0);
        assert_eq!(weather["pressure_hpa"], 1051.1);
    }

    #[test]
    fn parses_compressed_weather_fixture() {
        let raw = "SQ9IWE-13>APLRW1,WIDE1-1,qAO,SQ9IWE-3:!/5'orS>h7_ wX.../...g...t029h89b10400Wx Station";
        let packet = parse_tnc2_at(raw, fixture_time()).expect("fixture parses");

        assert_eq!(packet.lat.map(|value| value.round_to(6)), Some(50.285502));
        assert_eq!(packet.lon.map(|value| value.round_to(6)), Some(19.120995));
        assert_eq!(packet.symbol_code, Some('_'));
        assert_eq!(packet.packet_type, "WEATHER");
        assert_eq!(packet.comment.as_deref(), Some("Wx Station"));
        let weather = packet.weather.expect("weather");
        assert_eq!(weather["temp_c"], -1.67);
        assert_eq!(weather["humidity_pct"], 89.0);
        assert_eq!(weather["pressure_hpa"], 1040.0);
    }

    #[test]
    fn parses_mic_e_fixture() {
        let raw = "OK1ALX-12>TYUQ69,WIDE1-1,WIDE2-1,qAR,OK1LP-1:'+8#l -/]op.Libor@Home QTH";
        let packet = parse_tnc2_at(raw, fixture_time()).expect("fixture parses");

        assert_eq!(packet.callsign, "OK1ALX-12");
        assert_eq!(packet.lat.map(|value| value.round_to(4)), Some(49.8615));
        assert_eq!(packet.lon.map(|value| value.round_to(4)), Some(15.4674));
        assert_eq!(packet.speed_kmh, Some(0.0));
        assert_eq!(packet.course_deg, Some(17.0));
        assert_eq!(packet.symbol_table, Some('/'));
        assert_eq!(packet.symbol_code, Some(']'));
        assert_eq!(packet.comment.as_deref(), Some("op.Libor@Home QTH"));
        assert_eq!(packet.packet_type, "POSITION");
    }

    #[test]
    fn parses_altitude_and_strips_extensions() {
        let raw =
            "SP1AKB-7>APRSMC,TCPIP*,qAR,SP1AZ-5:!5354.41N/01414.42E#Dom#AKB/B=003/A=000105/N1";
        let packet = parse_tnc2_at(raw, fixture_time()).expect("fixture parses");

        assert_eq!(packet.lat.map(|value| value.round_to(6)), Some(53.906833));
        assert_eq!(packet.lon.map(|value| value.round_to(6)), Some(14.240333));
        assert_eq!(packet.altitude_m, Some(32.004));
        assert_eq!(packet.comment.as_deref(), Some("Dom#AKB"));
        assert_eq!(packet.packet_type, "POSITION");
    }

    #[test]
    fn n_status_extension_caps_at_five_bytes() {
        let raw = "SP1AKB-7>APRSMC,TCPIP*,qAR,SP1AZ-5:!5354.41N/01414.42E#Dom/N1234";
        let packet = parse_tnc2_at(raw, fixture_time()).expect("fixture parses");
        assert_eq!(packet.comment.as_deref(), Some("Dom"));

        // More than four payload characters is not the documented `/N` form.
        let raw = "SP1AKB-7>APRSMC,TCPIP*,qAR,SP1AZ-5:!5354.41N/01414.42E#Dom/N12345";
        let packet = parse_tnc2_at(raw, fixture_time()).expect("fixture parses");
        assert_eq!(packet.comment.as_deref(), Some("Dom/N12345"));
    }

    #[test]
    fn parses_telemetry_fixture() {
        let raw = "SR9WXL>AKLPRZ,WIDE2-1,qAR,SR9NH:T#012,075,004,000,000,100,00111110";
        let packet = parse_tnc2_at(raw, fixture_time()).expect("fixture parses");

        assert_eq!(packet.callsign, "SR9WXL");
        assert_eq!(packet.ssid, None);
        assert_eq!(packet.packet_type, "TELEMETRY");
        assert!(packet.lat.is_none());
        let telemetry = packet.telemetry.expect("telemetry");
        assert_eq!(telemetry["format"], "TNC2");
        assert_eq!(telemetry["sequence"], "012");
        assert_eq!(telemetry["analog"], json!([75, 4, 0, 0, 100]));
        assert_eq!(telemetry["digital"], "00111110");
    }

    #[test]
    fn rejects_malformed_and_unsupported_lines() {
        for (raw, expected) in [
            ("", ParseError::Empty),
            ("no header", ParseError::MalformedHeader),
            ("A>B:!123", ParseError::InvalidSource),
            (
                "SP5ABC-123>APRS:!5354.41N/01414.42E#",
                ParseError::InvalidSource,
            ),
            (
                "SP5ABC>APRS:!9154.41N/01414.42E#",
                ParseError::InvalidPosition,
            ),
            (
                "SP5ABC>APRS:!5354.41N/18114.42E#",
                ParseError::InvalidPosition,
            ),
            ("SP5ABC>APRS:;OBJECT", ParseError::Unsupported(';')),
            ("SP5ABC>APRS::MESSAGE", ParseError::Unsupported(':')),
            ("SP5ABC>APRS:'SHORT", ParseError::InvalidPosition),
        ] {
            assert_eq!(parse_tnc2_at(raw, fixture_time()), Err(expected), "{raw:?}");
        }
    }

    #[test]
    fn multibyte_characters_never_panic_fixed_offsets() {
        // `é` occupies bytes 18-19, crossing the old `&rest[19..]` boundary.
        let symbol_code = "SP5ABC>APRS:!5354.41N/01414.42é#";
        assert_eq!(
            parse_tnc2_at(symbol_code, fixture_time()),
            Err(ParseError::InvalidPosition)
        );

        // Multibyte inside an extension value must be left as comment text,
        // not sliced at byte six.
        let raw = "SP5ABC>APRS:!5354.41N/01414.42E#/A=12345é";
        let packet = parse_tnc2_at(raw, fixture_time()).expect("position still parses");
        assert!(
            (packet.lat.expect("lat") - 53.906833).abs() < 1e-5,
            "{:?}",
            packet.lat
        );
        assert_eq!(packet.comment.as_deref(), Some("/A=12345é"));

        // Compressed fixed field and `/N` extension boundaries.
        for raw in [
            "SP5ABC>APRS:!/5'orS>h7é wX.../...g...t029h89b10400",
            "SP5ABC>APRS:!5354.41N/01414.42E#/Né",
            "SP5ABC>APRS:_0216é...",
        ] {
            let _ = parse_tnc2_at(raw, fixture_time());
        }
    }

    #[test]
    fn login_line_rejects_callsign_and_filter_injection() {
        for callsign in ["SP5ABC\r\nuser X", "SP5ABC-123", "AB", "SP5_ABC"] {
            assert!(
                login_line(callsign, "app", "1", "a/1/1/0/2").is_err(),
                "{callsign:?} must be rejected"
            );
        }
        for filter in ["", "a/1/1/0/2\r\nuser X"] {
            assert!(
                login_line("SP5ABC", "app", "1", filter).is_err(),
                "{filter:?} must be rejected"
            );
        }
    }

    #[test]
    fn rejects_a_line_longer_than_the_protocol_limit() {
        let raw = format!("SP5ABC>APRS:!5354.41N/01414.42E#{}\r\n", "x".repeat(500));
        assert_eq!(
            parse_tnc2_at(&raw, fixture_time()),
            Err(ParseError::TooLong)
        );
    }

    #[test]
    fn filter_drops_duplicates_and_out_of_box_positions() {
        let mut filter = AprsFilter::new(Bbox {
            min_lon: 13.8,
            min_lat: 48.8,
            max_lon: 24.8,
            max_lat: 55.2,
        });
        let now = fixture_time();
        let raw = "SP5ABC>APRS:!5354.41N/01414.42E#";
        let packet = parse_tnc2_at(raw, now).expect("packet");

        assert!(filter.accept(packet.clone(), now).is_some());
        assert!(
            filter.accept(packet.clone(), now).is_none(),
            "30 s duplicate"
        );

        let outside = parse_tnc2_at("SP5ABC>APRS:!4040.00N/01010.00E#", now).expect("packet");
        assert!(filter.accept(outside, now).is_none(), "outside the bbox");
    }

    #[test]
    fn filter_rejects_old_and_future_timestamps() {
        let mut filter = AprsFilter::new(Bbox {
            min_lon: 13.8,
            min_lat: 48.8,
            max_lon: 24.8,
            max_lat: 55.2,
        });
        let now = fixture_time();
        let old = "SP5ABC>APRS:@010000z5354.41N/01414.42E#";
        let packet = parse_tnc2_at(old, now).expect("packet");
        assert!(filter.accept(packet, now).is_none());

        let future = "SP6ABC>APRS:@050000z5354.41N/01414.42E#";
        let packet = parse_tnc2_at(future, now).expect("packet");
        assert!(filter.accept(packet, now).is_none());
    }

    #[test]
    fn filter_rejects_an_impossible_position_jump() {
        let mut filter = AprsFilter::new(Bbox {
            min_lon: 13.8,
            min_lat: 48.8,
            max_lon: 24.8,
            max_lat: 55.2,
        });
        let now = fixture_time();
        let first = parse_tnc2_at("SP5ABC>APRS:!4851.00N/01351.00E#", now).expect("packet");
        assert!(filter.accept(first, now).is_some());

        let second = parse_tnc2_at("SP5ABC>APRS:!5509.00N/02445.00E#", now).expect("packet");
        assert!(
            filter.accept(second, now).is_none(),
            "a >1000 km jump in under a minute is spoofed"
        );
    }

    #[test]
    fn login_line_is_receive_only_and_uses_the_area_filter() {
        let line = login_line(
            "SP5ABC",
            "rf-platform-live-workers",
            "0.1",
            "a/55.2/13.8/48.8/24.8",
        )
        .expect("login line");
        assert_eq!(
            line,
            "user SP5ABC pass -1 vers rf-platform-live-workers 0.1 filter a/55.2/13.8/48.8/24.8\r\n"
        );
        assert!(line.contains("pass -1"));

        for callsign in ["", "N0CALL", "N0CALL-1"] {
            assert!(login_line(callsign, "app", "1", "a/1/1/0/2").is_err());
        }
    }

    #[test]
    fn area_filter_uses_upper_left_then_lower_right() {
        assert_eq!(
            area_filter(Bbox {
                min_lon: 13.8,
                min_lat: 48.8,
                max_lon: 24.8,
                max_lat: 55.2,
            }),
            "a/55.2/13.8/48.8/24.8"
        );
    }

    #[test]
    fn reconnect_delay_doubles_and_caps() {
        let cap = Duration::from_secs(300);
        assert_eq!(reconnect_delay(1, cap), Duration::from_secs(1));
        assert_eq!(reconnect_delay(2, cap), Duration::from_secs(2));
        assert_eq!(reconnect_delay(3, cap), Duration::from_secs(4));
        assert_eq!(reconnect_delay(9, cap), Duration::from_secs(256));
        assert_eq!(reconnect_delay(10, cap), cap);
        assert_eq!(reconnect_delay(100, cap), cap);
    }

    #[test]
    fn reconnect_backoff_resets_after_a_logged_in_session() {
        let mut backoff = ReconnectBackoff::new(Duration::from_secs(300));
        for _ in 0..9 {
            backoff.failed();
        }
        assert_eq!(backoff.failed(), Duration::from_secs(300));
        backoff.connected();
        assert_eq!(backoff.failed(), Duration::from_secs(1));
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn flush_failure_is_degraded_and_retried(pool: sqlx::PgPool) {
        use std::sync::Arc;

        use crate::config::Config;

        let config = Arc::new(Config::from_lookup(|_| None).expect("config"));
        let ctx = WorkerContext::new(pool.clone(), config).expect("context");

        sqlx::query(
            "CREATE FUNCTION c5_fail_aprs() RETURNS trigger AS $$
             BEGIN
                 RAISE EXCEPTION 'simulated APRS insert failure';
             END;
             $$ LANGUAGE plpgsql",
        )
        .execute(&pool)
        .await
        .expect("trigger function");
        sqlx::query(
            "CREATE TRIGGER c5_fail_aprs_trigger
             BEFORE INSERT OR UPDATE ON live_aprs
             FOR EACH ROW EXECUTE FUNCTION c5_fail_aprs()",
        )
        .execute(&pool)
        .await
        .expect("trigger");

        let packet = parse_tnc2_at("FAIL>APRS:!5354.41N/01414.42E#", Utc::now()).expect("packet");
        let mut pending = vec![packet];
        let mut health = StreamHealth::new();
        health.begin_session();
        health.logged_in();

        // Seed a successful heartbeat so the test can prove a later keepalive
        // does not advance last_success_at while the failed batch is pending.
        write_heartbeat(&ctx, &health, None).await;
        let first_success: Option<DateTime<Utc>> = sqlx::query_scalar(
            "SELECT last_success_at FROM worker_heartbeats WHERE worker = 'aprs'",
        )
        .fetch_one(&pool)
        .await
        .expect("initial success");

        let error = flush(&ctx, &mut pending, &mut health)
            .await
            .expect_err("the injected insert failure must surface");
        assert!(error.to_string().contains("simulated"), "{error}");
        assert_eq!(pending.len(), 1, "a failed batch is retained for retry");
        assert_eq!(health.status(), HeartbeatStatus::Degraded);
        assert_eq!(health.stats(), RunStats::default());
        let flush_error = health
            .flush_error()
            .expect("the failed batch is tracked")
            .to_string();

        // A keepalive tick must not turn a pending failed batch into OK or
        // clear the error/last success.
        health.keepalive();
        assert_eq!(health.status(), HeartbeatStatus::Degraded);
        write_heartbeat(&ctx, &health, Some(&flush_error)).await;

        let (status, last_error, last_success): (String, Option<String>, Option<DateTime<Utc>>) =
            sqlx::query_as(
                "SELECT status, last_error, last_success_at \
             FROM worker_heartbeats WHERE worker = 'aprs'",
            )
            .fetch_one(&pool)
            .await
            .expect("APRS heartbeat");
        assert_eq!(status, "DEGRADED");
        assert!(
            last_error
                .as_deref()
                .unwrap_or_default()
                .contains("simulated"),
            "{last_error:?}"
        );
        assert_eq!(
            last_success, first_success,
            "a degraded keepalive must not refresh last_success_at"
        );

        let (status, last_error): (String, Option<String>) = sqlx::query_as(
            "SELECT status, last_error FROM worker_heartbeats WHERE worker = 'aprs'",
        )
        .fetch_one(&pool)
        .await
        .expect("APRS heartbeat");
        assert_eq!(status, "DEGRADED");
        assert!(
            last_error
                .as_deref()
                .unwrap_or_default()
                .contains("simulated"),
            "{last_error:?}"
        );

        sqlx::query("DROP TRIGGER c5_fail_aprs_trigger ON live_aprs")
            .execute(&pool)
            .await
            .expect("drop trigger");
        sqlx::query("DROP FUNCTION c5_fail_aprs()")
            .execute(&pool)
            .await
            .expect("drop function");

        flush(&ctx, &mut pending, &mut health)
            .await
            .expect("retry succeeds");
        assert!(pending.is_empty());
        assert_eq!(
            health.stats(),
            RunStats {
                seen: 1,
                changed: 1
            }
        );
    }

    #[test]
    fn stream_health_tracks_login_and_keepalive() {
        let mut health = StreamHealth::new();
        assert_eq!(health.status(), HeartbeatStatus::Unknown);

        health.begin_session();
        health.connected();
        assert_eq!(health.status(), HeartbeatStatus::Running);

        health.logged_in();
        assert_eq!(health.status(), HeartbeatStatus::Ok);
        health.keepalive();
        assert_eq!(health.status(), HeartbeatStatus::Ok);
        assert_eq!(health.stats(), RunStats::default());

        health.logged_out();
        assert_eq!(health.status(), HeartbeatStatus::Degraded);
        health.login_rejected();
        assert_eq!(health.status(), HeartbeatStatus::Failed);
    }
}
