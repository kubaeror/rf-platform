//! Decoding of ITU emission designators.
//!
//! An emission designator such as `5K00A3EJN` carries an optional bandwidth
//! (`5K00` = 5 kHz), a modulation class (`A`), a nature code (`3E`), and
//! optional additional information (`JN`). Real-world airport records also
//! contain non-standard codes, so decoding is deliberately tolerant: anything
//! outside the standard vocabulary degrades to [`Modulation::Unknown`] instead
//! of being guessed.

use crate::enums::Modulation;
use crate::error::ParseError;

/// A decoded ITU emission designator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmissionCode {
    /// Trimmed, upper-cased input.
    pub raw: String,
    /// Occupied bandwidth in hertz, when the input starts with a bandwidth.
    pub bandwidth_hz: Option<i32>,
    /// First designator character, when it is an ASCII letter.
    pub modulation_class: Option<char>,
    /// Platform modulation inferred from the class.
    pub modulation: Modulation,
    /// Two-character nature code, when present.
    pub nature: Option<String>,
    /// Remaining characters after the nature code, when present.
    pub info: Option<String>,
    /// Digital flag inferred from the second nature character.
    pub is_digital: Option<bool>,
}

/// Parses an ITU emission designator.
///
/// The input is trimmed and upper-cased. An optional leading bandwidth such as
/// `5K00` or `12M0` is decoded into hertz; when it is absent or malformed the
/// whole input is treated as the designator. Only the classes `A`, `F`, `G`,
/// `J`, and `P` map to a platform modulation, and digital operation is only
/// inferred from those classes when the nature code ends in `D` or `E`.
pub fn parse_emission_code(input: &str) -> Result<EmissionCode, ParseError> {
    let raw = input.trim().to_uppercase();
    if raw.is_empty() {
        return Err(ParseError::Empty);
    }

    let (bandwidth_hz, designator_start) = split_bandwidth(&raw);
    let designator = &raw[designator_start..];

    let mut chars = designator.chars();
    let first = chars.next();
    let second = chars.next();
    let third = chars.next();

    let modulation_class = first.filter(|ch| ch.is_ascii_alphabetic());

    let (nature, info) = match (second, third) {
        (Some(high), Some(low)) => {
            let rest: String = chars.collect();
            let info = if rest.is_empty() { None } else { Some(rest) };
            (Some(format!("{high}{low}")), info)
        }
        _ => (None, None),
    };

    let modulation = match modulation_class {
        Some('A') => Modulation::Am,
        Some('F') => Modulation::Fm,
        Some('G') => Modulation::Pm,
        Some('J') => Modulation::Ssb,
        Some('P') => Modulation::Pulse,
        _ => Modulation::Unknown,
    };

    let is_digital = match (modulation_class, nature.as_deref()) {
        (Some('A' | 'F' | 'G' | 'J' | 'P'), Some(nature)) => match nature.chars().nth(1) {
            Some('D') => Some(true),
            Some('E') => Some(false),
            _ => None,
        },
        _ => None,
    };

    Ok(EmissionCode {
        raw,
        bandwidth_hz,
        modulation_class,
        modulation,
        nature,
        info,
        is_digital,
    })
}

/// Splits an optional leading bandwidth from the designator.
///
/// Returns the bandwidth in hertz and the byte offset where the designator
/// begins. When the leading text is not a well-formed bandwidth, or the value
/// does not fit in an `i32`, the whole input is the designator.
fn split_bandwidth(raw: &str) -> (Option<i32>, usize) {
    let Some((unit_index, unit)) = raw.char_indices().find(|(_, ch)| ch.is_ascii_alphabetic())
    else {
        return (None, 0);
    };

    let multiplier = match unit {
        'H' => 1i64,
        'K' => 1_000,
        'M' => 1_000_000,
        'G' => 1_000_000_000,
        _ => return (None, 0),
    };

    let prefix = &raw[..unit_index];
    if prefix.is_empty() || prefix.len() > 4 || !prefix.bytes().all(|byte| byte.is_ascii_digit()) {
        return (None, 0);
    }

    let after_unit = unit_index + 1;
    let fraction_len = raw[after_unit..]
        .bytes()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if fraction_len > 3 {
        return (None, 0);
    }
    let designator_start = after_unit + fraction_len;

    let Ok(integer) = prefix.parse::<i64>() else {
        return (None, 0);
    };
    let fraction_digits = &raw[after_unit..designator_start];
    let fraction_value: i64 = if fraction_digits.is_empty() {
        0
    } else {
        let Ok(value) = fraction_digits.parse::<i64>() else {
            return (None, 0);
        };
        value
    };

    let scale = 10i64.pow(fraction_len as u32);
    // Round to the nearest hertz, half up.
    let fraction_hz = (fraction_value * multiplier + scale / 2) / scale;
    let total = integer * multiplier + fraction_hz;
    if total > i32::MAX as i64 {
        return (None, 0);
    }

    (Some(total as i32), designator_start)
}
