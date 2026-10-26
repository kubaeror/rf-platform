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
/// Excel serials require at least five integer digits and are capped at
/// 73415 (2100-12-31), so a bare year such as `2026` is not mistaken for a
/// serial and compact numeric dates such as `20260101` are rejected rather
/// than interpreted as a far-future serial.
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
        NaiveDate::parse_from_str(date_part, format).ok()
    } else if date_part.contains('.') {
        parse_day_first(date_part, '.')
    } else if date_part.contains('/') {
        parse_day_first(date_part, '/')
    } else {
        return Err(invalid_date(input));
    };

    parsed.ok_or_else(|| invalid_date(input))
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
/// 1899-12-30. Serial 60 is rejected. Serials above 73415 (2100-12-31) are
/// rejected so compact `YYYYMMDD`/`YYYYMM` strings cannot become far-future
/// dates.
fn parse_excel_serial(integer: &str) -> Option<NaiveDate> {
    const MAX_SERIAL: u64 = 73_415;

    let serial: u64 = integer.parse().ok()?;
    if serial < 1 || serial == 60 || serial > MAX_SERIAL {
        return None;
    }

    let base = if serial <= 59 {
        NaiveDate::from_ymd_opt(1899, 12, 31)?
    } else {
        NaiveDate::from_ymd_opt(1899, 12, 30)?
    };
    base.checked_add_days(Days::new(serial))
}

/// Parses a day-first date with an exactly four-digit year.
///
/// `separator` is `.` or `/`. Day and month are one or two ASCII digits; the
/// year must be exactly four ASCII digits.
fn parse_day_first(date_part: &str, separator: char) -> Option<NaiveDate> {
    let mut parts = date_part.split(separator);
    let day = parts.next()?;
    let month = parts.next()?;
    let year = parts.next()?;
    if parts.next().is_some() {
        return None;
    }

    if !(1..=2).contains(&day.len())
        || !(1..=2).contains(&month.len())
        || year.len() != 4
        || !day.bytes().all(|byte| byte.is_ascii_digit())
        || !month.bytes().all(|byte| byte.is_ascii_digit())
        || !year.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }

    NaiveDate::from_ymd_opt(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?)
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
