//! Helpers for parsing loosely formatted numeric lists.
//!
//! Source files sometimes pack several values into one cell using semicolons,
//! pipes, newlines, or comma-plus-space as the list separator. Within a value,
//! both a comma and a dot are accepted as the decimal mark.

use crate::error::ParseError;

/// Parses a delimited list of decimal numbers.
///
/// Values are separated by `;`, `|`, newlines, or a comma followed by
/// whitespace. A comma not followed by whitespace is a decimal mark, so
/// `"12,50, 12,50"` is two values while `"5.0; 7.0\n9.0"` is three. Empty
/// input yields an empty vector; any unparsable token is rejected.
pub fn parse_decimal_list(input: &str) -> Result<Vec<f64>, ParseError> {
    let mut values = Vec::new();
    for token in split_tokens(input) {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let normalized = token.replace(',', ".");
        let value = normalized
            .parse()
            .map_err(|_| ParseError::InvalidNumberList(input.to_string()))?;
        values.push(value);
    }
    Ok(values)
}

/// Splits on explicit separators and on a comma followed by whitespace.
fn split_tokens(input: &str) -> Vec<&str> {
    let bytes = input.as_bytes();
    let mut tokens = Vec::new();
    let mut start = 0;
    let mut index = 0;

    while index < bytes.len() {
        let byte = bytes[index];
        let explicit = matches!(byte, b';' | b'|' | b'\n' | b'\r');
        let comma_space = byte == b',' && bytes.get(index + 1).is_some_and(u8::is_ascii_whitespace);

        if explicit || comma_space {
            tokens.push(&input[start..index]);
            index += 1;
            if comma_space {
                while index < bytes.len() && bytes[index].is_ascii_whitespace() {
                    index += 1;
                }
            }
            start = index;
        } else {
            index += 1;
        }
    }

    tokens.push(&input[start..]);
    tokens
}
