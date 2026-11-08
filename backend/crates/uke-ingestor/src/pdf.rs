//! PDF text extraction through `pdftotext`.
//!
//! The ingestor shells out to Poppler's `pdftotext` (installed in the ingestor
//! image) and keeps the text parsing itself pure so it can be tested from
//! fixtures.

use std::io::Write;
use std::process::{Command, Stdio};

use tempfile::NamedTempFile;

use crate::error::{IngestError, Result};

/// Message reported when the Poppler binary is unavailable.
const PDFTOTEXT_MISSING: &str =
    "pdftotext was not found; install poppler-utils to parse PDF sources";

/// Size and time limits applied to one PDF extraction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfLimits {
    /// Maximum accepted PDF input size in bytes.
    pub max_input_bytes: u64,
    /// Maximum accepted extracted-text size in bytes.
    pub max_output_bytes: u64,
    /// Maximum time `pdftotext` may run.
    pub timeout: std::time::Duration,
}

impl Default for PdfLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: crate::config::DEFAULT_MAX_PDF_BYTES,
            max_output_bytes: crate::config::DEFAULT_MAX_PDF_OUTPUT_BYTES,
            timeout: std::time::Duration::from_secs(crate::config::DEFAULT_PDF_TIMEOUT_SECS),
        }
    }
}

/// Extracts layout-preserved UTF-8 text from a PDF.
///
/// `pdftotext` is invoked through `timeout` as
/// `timeout --kill-after=5s <secs> pdftotext -layout -enc UTF-8 - -`, with the
/// PDF bytes on stdin and text written to a temporary file. Inputs and outputs
/// over [`PdfLimits`] are rejected, and a timed-out run becomes
/// [`IngestError::Pdf`]. A missing binary is reported with an actionable
/// message.
pub fn extract_text(bytes: &[u8], limits: &PdfLimits) -> Result<String> {
    if bytes.len() as u64 > limits.max_input_bytes {
        return Err(IngestError::Pdf(format!(
            "PDF input is {} bytes, over the {} byte limit",
            bytes.len(),
            limits.max_input_bytes
        )));
    }

    let mut input = NamedTempFile::new()
        .map_err(|error| IngestError::Pdf(format!("failed to create PDF input file: {error}")))?;
    input
        .write_all(bytes)
        .map_err(|error| IngestError::Pdf(format!("failed to write PDF input file: {error}")))?;
    input
        .flush()
        .map_err(|error| IngestError::Pdf(format!("failed to flush PDF input file: {error}")))?;

    let output = NamedTempFile::new()
        .map_err(|error| IngestError::Pdf(format!("failed to create PDF output file: {error}")))?;
    let stdin = input
        .reopen()
        .map_err(|error| IngestError::Pdf(format!("failed to open PDF input file: {error}")))?;
    let stdout = output
        .reopen()
        .map_err(|error| IngestError::Pdf(format!("failed to open PDF output file: {error}")))?;

    let timeout_secs = limits.timeout.as_secs().max(1);
    let result = Command::new("timeout")
        .arg("--kill-after=5s")
        .arg(timeout_secs.to_string())
        .arg("pdftotext")
        .args(["-layout", "-enc", "UTF-8", "-", "-"])
        .stdin(Stdio::from(stdin))
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::piped())
        .output()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                missing_binary_error()
            } else {
                IngestError::Io(error)
            }
        })?;

    let status = result.status;
    match status.code() {
        Some(124 | 137) => {
            return Err(IngestError::Pdf("pdftotext timed out".to_string()));
        }
        Some(127) => {
            return Err(IngestError::Pdf(PDFTOTEXT_MISSING.to_string()));
        }
        _ => {}
    }

    if !status.success() {
        let stderr = String::from_utf8_lossy(&result.stderr);
        let message = stderr.trim();
        return Err(IngestError::Pdf(if message.is_empty() {
            format!("pdftotext failed with status {status}")
        } else {
            format!("pdftotext failed: {message}")
        }));
    }

    let length = output
        .as_file()
        .metadata()
        .map_err(|error| IngestError::Pdf(format!("failed to inspect pdftotext output: {error}")))?
        .len();
    if length > limits.max_output_bytes {
        return Err(IngestError::Pdf(format!(
            "pdftotext output is {length} bytes, over the {} byte limit",
            limits.max_output_bytes
        )));
    }

    let text = std::fs::read(output.path())
        .map_err(|error| IngestError::Pdf(format!("failed to read pdftotext output: {error}")))?;
    String::from_utf8(text)
        .map_err(|error| IngestError::Pdf(format!("pdftotext returned invalid UTF-8: {error}")))
}

/// Reports the actionable error for a missing external binary.
fn missing_binary_error() -> IngestError {
    // `timeout` is only a wrapper; distinguish a missing `pdftotext` so the
    // message still points at poppler-utils.
    let pdftotext_missing = Command::new("pdftotext")
        .arg("-v")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_err();
    if pdftotext_missing {
        IngestError::Pdf(PDFTOTEXT_MISSING.to_string())
    } else {
        IngestError::Pdf(
            "timeout was not found; install coreutils to bound pdftotext runs".to_string(),
        )
    }
}

/// Splits extracted PDF text into cleaned, non-empty lines.
///
/// Form feeds become line breaks, trailing whitespace is removed, and blank
/// lines are dropped. Leading whitespace is preserved so layout-based parsers
/// can still see column offsets.
pub fn parse_text(text: &str) -> Vec<String> {
    text.replace('\u{000c}', "\n")
        .lines()
        .map(|line| line.trim_end().to_string())
        .filter(|line| !line.trim().is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_form_feeds_and_blank_lines() {
        assert_eq!(parse_text("a\u{000c}b\n\n  c  \n"), vec!["a", "b", "  c"]);
    }

    #[test]
    fn keeps_leading_layout_spaces() {
        assert_eq!(parse_text("  indented\nnext"), vec!["  indented", "next"]);
    }

    #[test]
    fn rejects_input_over_limit_before_spawning() {
        let limits = PdfLimits {
            max_input_bytes: 3,
            ..PdfLimits::default()
        };
        let error = extract_text(b"abcd", &limits).expect_err("input must be rejected");
        assert!(matches!(error, IngestError::Pdf(message) if message.contains("limit")));
    }
}
