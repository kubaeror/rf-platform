//! PDF text extraction through `pdftotext`.
//!
//! The ingestor shells out to Poppler's `pdftotext` (installed in the ingestor
//! image) and keeps the text parsing itself pure so it can be tested from
//! fixtures.

use std::io::Write;
use std::process::{Command, Stdio};

use crate::error::{IngestError, Result};

/// Extracts layout-preserved UTF-8 text from a PDF.
///
/// `pdftotext` is invoked as `pdftotext -layout -enc UTF-8 - -` with the PDF
/// bytes on stdin. A missing binary is reported as [`IngestError::Pdf`] with
/// an actionable message.
pub fn extract_text(bytes: &[u8]) -> Result<String> {
    let mut child = Command::new("pdftotext")
        .args(["-layout", "-enc", "UTF-8", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                IngestError::Pdf(
                    "pdftotext was not found; install poppler-utils to parse PDF sources"
                        .to_string(),
                )
            } else {
                IngestError::Io(error)
            }
        })?;

    let write_result = child.stdin.take().map(|mut stdin| stdin.write_all(bytes));

    let output = child
        .wait_with_output()
        .map_err(|error| IngestError::Pdf(format!("failed to run pdftotext: {error}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = stderr.trim();
        return Err(IngestError::Pdf(if message.is_empty() {
            format!("pdftotext failed with status {}", output.status)
        } else {
            format!("pdftotext failed: {message}")
        }));
    }

    if let Some(Err(error)) = write_result {
        return Err(IngestError::Pdf(format!(
            "failed to send PDF to pdftotext: {error}"
        )));
    }

    String::from_utf8(output.stdout)
        .map_err(|error| IngestError::Pdf(format!("pdftotext returned invalid UTF-8: {error}")))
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
}
