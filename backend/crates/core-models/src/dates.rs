//! Date parsing for UKE source data.
//!
//! Sources mix Excel serial numbers, Polish `DD.MM.YYYY` dates, and ISO
//! `YYYY-MM-DD`, `YYYY/MM/DD`, and `DD/MM/YYYY` dates, often with a trailing
//! time. All values are reduced to a [`NaiveDate`]; times are discarded.

use chrono::{Days, NaiveDate};

use crate::error::ParseError;

/// Returns the first date included in ingested data (`2026-01-01`).
pub fn data_cutoff() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 1, 1).expect("2026-01-01 is a valid date")
}

/// Reports whether `date` is on or after the data cutoff.
pub fn is_on_or_after_cutoff(date: NaiveDate) -> bool {
    date >= data_cutoff()
}

/// Parses an optional date field.
///
/// Empty input and a lone `-` mean the field is absent and yield `None`.
pub fn parse_optional_date(input: &str) -> Result<Option<NaiveDate>, ParseError> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed == "-" {
        return Ok(None);
    }
    parse_date(trimmed).map(Some)
}

/// Parses a date from an Excel serial number or a common date format.
///
/// An optional time is split off at the first `T` or space and ignored.
/// Excel serials require at least five integer digits, so a bare year such as
/// `2026` is not mistaken for a serial.
pub fn parse_date(input: &str) -> Result<NaiveDate, ParseError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ParseError::Empty);
    }

    let date_part = trimmed.split(['T', ' ']).next().unwrap_or(trimmed).trim();
    if date_part.is_empty() {
        return Err(invalid_date(input));
    }

    if let Some(integer) = excel_serial_integer(date_part) {
        return parse_excel_serial(integer).ok_or_else(|| invalid_date(input));
    }

    let parsed = if is_year_first(date_part) {
        let format = if date_part.as_bytes()[4] == b'-' {
            "%Y-%m-%d"
        } else {
            "%Y/%m/%d"
        };
        NaiveDate::parse_from_str(date_part, format)
    } else if date_part.contains('.') {
        NaiveDate::parse_from_str(date_part, "%d.%m.%Y")
    } else if date_part.contains('/') {
        NaiveDate::parse_from_str(date_part, "%d/%m/%Y")
    } else {
        return Err(invalid_date(input));
    };

    parsed.map_err(|_| invalid_date(input))
}

/// Returns the integer part of an Excel serial number, if the input looks like
/// one: all digits with an optional fractional part and at least five integer
/// digits.
fn excel_serial_integer(date_part: &str) -> Option<&str> {
    let (integer, fraction) = match date_part.split_once('.') {
        Some((integer, fraction)) => (integer, Some(fraction)),
        None => (date_part, None),
    };

    if integer.len() < 5 || !integer.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if let Some(fraction) = fraction
        && (fraction.is_empty() || !fraction.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }

    Some(integer)
}

/// Converts an Excel serial number to a date.
///
/// Excel's 1900 date system includes a non-existent 1900-02-29 as serial 60,
/// so serials `1..=59` are counted from 1899-12-31 and serials `>= 61` from
/// 1899-12-30. Serial 60 is rejected.
fn parse_excel_serial(integer: &str) -> Option<NaiveDate> {
    let serial: u64 = integer.parse().ok()?;
    if serial < 1 || serial == 60 {
        return None;
    }

    let base = if serial <= 59 {
        NaiveDate::from_ymd_opt(1899, 12, 31)?
    } else {
        NaiveDate::from_ymd_opt(1899, 12, 30)?
    };
    base.checked_add_days(Days::new(serial))
}

/// Reports whether the date part starts with a four-digit year followed by a
/// `-` or `/` separator.
fn is_year_first(date_part: &str) -> bool {
    let bytes = date_part.as_bytes();
    bytes.len() >= 5
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && (bytes[4] == b'-' || bytes[4] == b'/')
}

fn invalid_date(input: &str) -> ParseError {
    ParseError::InvalidDate(input.to_string())
}
