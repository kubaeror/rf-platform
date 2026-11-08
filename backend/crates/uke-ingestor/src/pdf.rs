//! PDF text extraction through `pdftotext`.
//!
//! The ingestor shells out to Poppler's `pdftotext` (installed in the ingestor
//! image) and keeps the text parsing itself pure so it can be tested from
//! fixtures.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use tempfile::NamedTempFile;

use crate::error::{IngestError, Result};

/// Message reported when the Poppler binary is unavailable.
const PDFTOTEXT_MISSING: &str =
    "pdftotext was not found; install poppler-utils to parse PDF sources";

/// Size and time limits applied to one PDF extraction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfLimits {
    /// Maximum accepted PDF input size in bytes.
    pub max_input_bytes: u64,
    /// Maximum accepted extracted-text size in bytes.
    pub max_output_bytes: u64,
    /// Maximum time `pdftotext` may run.
    pub timeout: std::time::Duration,
    /// Directory for the temporary PDF input and text files.
    pub temp_dir: PathBuf,
}

impl Default for PdfLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: crate::config::DEFAULT_MAX_PDF_BYTES,
            max_output_bytes: crate::config::DEFAULT_MAX_PDF_OUTPUT_BYTES,
            timeout: std::time::Duration::from_secs(crate::config::DEFAULT_PDF_TIMEOUT_SECS),
            temp_dir: std::env::temp_dir().join("uke-ingestor"),
        }
    }
}

/// Extracts layout-preserved UTF-8 text from a PDF.
///
/// `pdftotext` is invoked through `timeout` as
/// `timeout --kill-after=5s <secs> pdftotext -layout -enc UTF-8 - - | head -c <cap>`,
/// with `pipefail`, the PDF bytes on stdin, and the text written to a temporary
/// file under [`PdfLimits::temp_dir`]. The `head` cap bounds the output while it
/// is produced, so a hostile PDF cannot fill the disk before the limit is
/// checked. Inputs and outputs over [`PdfLimits`] are rejected, and a timed-out
/// run becomes [`IngestError::Pdf`]. A missing binary is reported with an
/// actionable message.
pub fn extract_text(bytes: &[u8], limits: &PdfLimits) -> Result<String> {
    if bytes.len() as u64 > limits.max_input_bytes {
        return Err(IngestError::Pdf(format!(
            "PDF input is {} bytes, over the {} byte limit",
            bytes.len(),
            limits.max_input_bytes
        )));
    }
    if limits.timeout.is_zero() {
        return Err(IngestError::Pdf(
            "pdftotext timeout must be greater than zero".to_string(),
        ));
    }

    let mut input = create_temp_file(&limits.temp_dir, "pdf-input")?;
    input
        .write_all(bytes)
        .map_err(|error| IngestError::Pdf(format!("failed to write PDF input file: {error}")))?;
    input
        .flush()
        .map_err(|error| IngestError::Pdf(format!("failed to flush PDF input file: {error}")))?;

    let output = create_temp_file(&limits.temp_dir, "pdf-output")?;
    let output_path = output.path().to_path_buf();
    let stdin = input
        .reopen()
        .map_err(|error| IngestError::Pdf(format!("failed to open PDF input file: {error}")))?;

    let timeout_secs = limits.timeout.as_secs().max(1);
    let output_cap = limits.max_output_bytes.saturating_add(1);
    let pipeline = "set -o pipefail; \
        timeout --kill-after=5s \"$1\" pdftotext -layout -enc UTF-8 - - \
        | head -c \"$2\" > \"$3\"";
    let result = Command::new("bash")
        .arg("-c")
        .arg(pipeline)
        .arg("rf-pdf-extract")
        .arg(timeout_secs.to_string())
        .arg(output_cap.to_string())
        .arg(&output_path)
        .stdin(Stdio::from(stdin))
        .stdout(Stdio::null())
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
    let length = output
        .as_file()
        .metadata()
        .map_err(|error| IngestError::Pdf(format!("failed to inspect pdftotext output: {error}")))?
        .len();
    // `head` stops at one byte over the cap so the overflow is visible here even
    // when the pipeline's exit status is a broken pipe rather than a timeout.
    if length > limits.max_output_bytes {
        return Err(IngestError::Pdf(format!(
            "pdftotext output exceeded the {} byte limit",
            limits.max_output_bytes
        )));
    }

    match status.code() {
        Some(124 | 137) => {
            return Err(IngestError::Pdf("pdftotext timed out".to_string()));
        }
        Some(127) => {
            return Err(missing_binary_error());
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

    let text = std::fs::read(&output_path)
        .map_err(|error| IngestError::Pdf(format!("failed to read pdftotext output: {error}")))?;
    String::from_utf8(text)
        .map_err(|error| IngestError::Pdf(format!("pdftotext returned invalid UTF-8: {error}")))
}

/// Creates a mode-0600 temporary file under the configured ingest directory.
fn create_temp_file(directory: &Path, prefix: &str) -> Result<NamedTempFile> {
    std::fs::create_dir_all(directory).map_err(|error| {
        IngestError::Pdf(format!(
            "failed to create PDF temp directory {}: {error}",
            directory.display()
        ))
    })?;
    tempfile::Builder::new()
        .prefix(prefix)
        .tempfile_in(directory)
        .map_err(|error| {
            IngestError::Pdf(format!(
                "failed to create PDF temp file in {}: {error}",
                directory.display()
            ))
        })
}

fn command_missing(binary: &str, probe: &str) -> bool {
    Command::new(binary)
        .arg(probe)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_err()
}

/// Reports the actionable error for a missing external binary.
fn missing_binary_error() -> IngestError {
    // `timeout` and `head` are only wrappers/bounds; distinguish a missing
    // `pdftotext` so the message still points at poppler-utils.
    if command_missing("pdftotext", "-v") {
        IngestError::Pdf(PDFTOTEXT_MISSING.to_string())
    } else if command_missing("timeout", "--version") {
        IngestError::Pdf(
            "timeout was not found; install coreutils to bound pdftotext runs".to_string(),
        )
    } else if command_missing("head", "--version") {
        IngestError::Pdf(
            "head was not found; install coreutils to cap pdftotext output".to_string(),
        )
    } else {
        IngestError::Pdf(
            "a PDF extraction helper was not found; install poppler-utils and coreutils"
                .to_string(),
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
    fn rejects_zero_timeout_before_spawning() {
        let limits = PdfLimits {
            timeout: std::time::Duration::ZERO,
            ..PdfLimits::default()
        };
        let error = extract_text(b"%PDF-1.4", &limits).expect_err("zero timeout must be rejected");
        assert!(
            matches!(error, IngestError::Pdf(message) if message.contains("greater than zero"))
        );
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
