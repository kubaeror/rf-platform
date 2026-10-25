//! Text normalization helpers used to build stable lookup keys.

/// Collapses internal whitespace, trims, and lowercases.
pub fn normalize_text(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Collapses internal whitespace, trims, and ASCII-uppercases.
pub fn normalize_callsign(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_uppercase()
}

/// Normalizes a channel number by trimming, stripping trailing apostrophes and
/// quotes, and collapsing internal whitespace.
pub fn normalize_channel_number(value: &str) -> String {
    value
        .trim()
        .trim_end_matches(['\'', '"'])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Normalizes optional text, treating a blank result as absent.
pub fn normalize_optional_text(value: Option<&str>) -> Option<String> {
    value.map(normalize_text).filter(|value| !value.is_empty())
}

/// Normalizes an optional callsign, treating a blank result as absent.
pub fn normalize_optional_callsign(value: Option<&str>) -> Option<String> {
    value
        .map(normalize_callsign)
        .filter(|value| !value.is_empty())
}
