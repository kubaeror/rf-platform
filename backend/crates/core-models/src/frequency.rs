//! Frequency parsing into exact integer hertz.
//!
//! Inputs come from UKE sources that mix decimal commas and dots, optional unit
//! suffixes, and separator-delimited channel lists. All arithmetic is exact
//! integer arithmetic; sub-hertz precision is rounded half up.

use crate::error::ParseError;

/// Unit used to interpret a frequency value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrequencyUnit {
    Hz,
    KHz,
    MHz,
    GHz,
}

impl FrequencyUnit {
    /// Number of hertz in one unit.
    pub const fn multiplier(&self) -> i128 {
        match self {
            Self::Hz => 1,
            Self::KHz => 1_000,
            Self::MHz => 1_000_000,
            Self::GHz => 1_000_000_000,
        }
    }
}

/// Parses a single frequency value into hertz.
///
/// A case-insensitive `GHz`, `MHz`, `kHz`, or `Hz` suffix overrides
/// `default_unit`. Both `145,500` and `145.500` are accepted; when both
/// separators are present, commas are treated as thousands separators.
pub fn parse_frequency_hz(input: &str, default_unit: FrequencyUnit) -> Result<i64, ParseError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ParseError::Empty);
    }

    let (value, suffix_unit) = strip_unit_suffix(trimmed);
    let unit = suffix_unit.unwrap_or(default_unit);
    let value = value.trim();

    let cleaned: String = value.chars().filter(|ch| !ch.is_whitespace()).collect();
    let cleaned = if cleaned.contains(',') && cleaned.contains('.') {
        cleaned.replace(',', "")
    } else {
        cleaned.replace(',', ".")
    };

    let mut pieces = cleaned.split('.');
    let integer = pieces.next().unwrap_or("");
    let fraction = pieces.next();
    if pieces.next().is_some() {
        return Err(invalid_frequency(input));
    }

    if !integer.chars().all(|ch| ch.is_ascii_digit()) {
        return Err(invalid_frequency(input));
    }
    let fraction = match fraction {
        Some(fraction)
            if !fraction.is_empty() && fraction.chars().all(|ch| ch.is_ascii_digit()) =>
        {
            fraction
        }
        Some(_) => return Err(invalid_frequency(input)),
        None => "",
    };
    if fraction.len() > 18 {
        return Err(invalid_frequency(input));
    }

    let multiplier = unit.multiplier();
    let integer_value: i128 = if integer.is_empty() {
        0
    } else {
        integer.parse().map_err(|_| invalid_frequency(input))?
    };
    let integer_hz = integer_value
        .checked_mul(multiplier)
        .ok_or_else(|| invalid_frequency(input))?;

    let fractional_hz = if fraction.is_empty() {
        0
    } else {
        let scale = 10i128
            .checked_pow(fraction.len() as u32)
            .ok_or_else(|| invalid_frequency(input))?;
        let fraction_value: i128 = fraction.parse().map_err(|_| invalid_frequency(input))?;
        let numerator = fraction_value
            .checked_mul(multiplier)
            .ok_or_else(|| invalid_frequency(input))?;
        // Round half up: the denominator is always even for at least one digit.
        (numerator + scale / 2) / scale
    };

    let total = integer_hz
        .checked_add(fractional_hz)
        .ok_or_else(|| invalid_frequency(input))?;
    if total <= 0 || total > i64::MAX as i128 {
        return Err(invalid_frequency(input));
    }

    Ok(total as i64)
}

/// Parses a separator-delimited list of frequencies into hertz.
///
/// Newlines, semicolons, and pipes separate values. A comma followed by
/// whitespace separates values, so `145,500, 145,600` is two comma-decimal
/// values. Within a part containing a dot, every bare comma separates values,
/// so `145.500,145.600` is two values, and every non-empty subpart must itself
/// contain a dot. A part without a dot may contain at most one comma (the
/// decimal separator); more is ambiguous. Mixed styles inside one bare-comma
/// part, such as `145,500,145.600`, are ambiguous.
pub fn parse_frequency_list_hz(
    input: &str,
    default_unit: FrequencyUnit,
) -> Result<Vec<i64>, ParseError> {
    let normalized = input.replace("\r\n", "\n").replace([';', '|'], "\n");
    let mut values = Vec::new();

    for raw_segment in normalized.split('\n') {
        let segment = raw_segment.trim();
        if segment.is_empty() {
            continue;
        }

        for part in split_on_comma_space(segment) {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }

            if part.contains('.') {
                for subpart in part.split(',') {
                    let subpart = subpart.trim();
                    if subpart.is_empty() {
                        continue;
                    }
                    if !subpart.contains('.') {
                        return Err(ParseError::AmbiguousFrequencyList(segment.to_string()));
                    }
                    values.push(parse_frequency_hz(subpart, default_unit)?);
                }
            } else {
                if part.matches(',').count() > 1 {
                    return Err(ParseError::AmbiguousFrequencyList(segment.to_string()));
                }
                values.push(parse_frequency_hz(part, default_unit)?);
            }
        }
    }

    Ok(values)
}

fn strip_unit_suffix(input: &str) -> (&str, Option<FrequencyUnit>) {
    const SUFFIXES: [(&str, FrequencyUnit); 4] = [
        ("GHz", FrequencyUnit::GHz),
        ("MHz", FrequencyUnit::MHz),
        ("kHz", FrequencyUnit::KHz),
        ("Hz", FrequencyUnit::Hz),
    ];

    for (suffix, unit) in SUFFIXES {
        let Some(cut) = input.len().checked_sub(suffix.len()) else {
            continue;
        };
        let Some(candidate) = input.get(cut..) else {
            continue;
        };
        if candidate.eq_ignore_ascii_case(suffix) {
            return (&input[..cut], Some(unit));
        }
    }

    (input, None)
}

/// Splits on commas that are immediately followed by whitespace.
fn split_on_comma_space(segment: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut iter = segment.char_indices().peekable();

    while let Some((index, ch)) = iter.next() {
        if ch == ','
            && let Some(&(_, next)) = iter.peek()
            && next.is_whitespace()
        {
            parts.push(&segment[start..index]);
            start = index + ch.len_utf8();
        }
    }

    parts.push(&segment[start..]);
    parts
}

fn invalid_frequency(input: &str) -> ParseError {
    ParseError::InvalidFrequency(input.to_string())
}
