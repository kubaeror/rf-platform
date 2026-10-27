//! CHIRP-compatible CSV export for radio channel lists.
//!
//! CHIRP expects a fixed column order and a fixed set of default tone and
//! step values. Rows carry only the fields the platform knows about; the
//! remaining columns are written with CHIRP's defaults so imports do not warn.

use std::io;

use thiserror::Error;

/// CHIRP column header, in the order CHIRP expects.
const HEADER: [&str; 18] = [
    "Location",
    "Name",
    "Frequency",
    "Duplex",
    "Offset",
    "Tone",
    "rToneFreq",
    "cToneFreq",
    "DtcsCode",
    "DtcsPolarity",
    "Mode",
    "TStep",
    "Skip",
    "Comment",
    "URCALL",
    "RPT1CALL",
    "RPT2CALL",
    "DVCODE",
];

/// One channel row in a CHIRP export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChirpRow {
    /// CHIRP memory location, starting at 1.
    pub location: u32,
    /// Channel name shown on the radio.
    pub name: String,
    /// Receive frequency in hertz.
    pub frequency_hz: i64,
    /// Duplex direction: `+`, `-`, or `None` for simplex.
    pub duplex: Option<char>,
    /// Offset magnitude in hertz, when the channel uses a split.
    pub offset_hz: Option<i64>,
    /// CHIRP mode, for example `FM` or `NFM`.
    pub mode: String,
    /// Free-form comment column.
    pub comment: Option<String>,
}

/// Errors produced while building a CHIRP export.
#[derive(Debug, Error)]
pub enum ChirpError {
    /// The CSV writer rejected a record or failed to flush.
    #[error("failed to write CHIRP CSV: {0}")]
    Csv(#[from] csv::Error),
}

/// Renders rows as a CHIRP-compatible CSV document.
///
/// Frequencies and offsets are written in MHz with six decimal places. Tone
/// columns use CHIRP defaults and columns the platform does not populate are
/// left blank.
pub fn chirp_csv(rows: &[ChirpRow]) -> Result<String, ChirpError> {
    let mut writer = csv::WriterBuilder::new()
        .has_headers(false)
        // CHIRP treats a leading `;` as a comment marker, so quote any field
        // containing one to keep comments intact.
        .comment(Some(b';'))
        .from_writer(Vec::new());

    writer.write_record(HEADER)?;

    for row in rows {
        let location = row.location.to_string();
        let frequency = format_mhz(row.frequency_hz);
        let duplex = row.duplex.map(String::from).unwrap_or_default();
        let offset = row.offset_hz.map(format_mhz).unwrap_or_else(String::new);
        let comment = row.comment.as_deref().unwrap_or_default();

        writer.write_record([
            location.as_str(),
            row.name.as_str(),
            frequency.as_str(),
            duplex.as_str(),
            offset.as_str(),
            "",
            "88.5",
            "88.5",
            "023",
            "NN",
            row.mode.as_str(),
            "5.00",
            "",
            comment,
            "",
            "",
            "",
            "",
        ])?;
    }

    let bytes = writer
        .into_inner()
        .map_err(|error| ChirpError::Csv(error.into_error().into()))?;
    String::from_utf8(bytes).map_err(|error| {
        ChirpError::Csv(csv::Error::from(io::Error::new(
            io::ErrorKind::InvalidData,
            error,
        )))
    })
}

/// Formats a frequency in hertz as MHz with six decimal places.
fn format_mhz(hz: i64) -> String {
    format!("{:.6}", hz as f64 / 1_000_000.0)
}
