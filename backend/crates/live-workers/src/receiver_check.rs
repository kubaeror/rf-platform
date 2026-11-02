//! Result type shared by the WebSDR checker and the database writer.
//!
//! Keeping [`ReceiverCheck`] outside `sources::web_sdr` lets `db.rs` record a
//! check without depending on the HTTP source module.

/// `web_sdr_checks.error` and `web_sdr_receivers` diagnostics stay readable.
const MAX_ERROR_CHARS: usize = 200;

/// Outcome of one receiver health check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiverCheck {
    /// `ONLINE` or `OFFLINE`.
    pub status: &'static str,
    pub http_status: Option<i32>,
    pub latency_ms: Option<i32>,
    /// Best-effort user count parsed from the page, if any.
    pub users: Option<i32>,
    /// Short diagnostic; never the response body.
    pub error: Option<String>,
}

impl ReceiverCheck {
    pub(crate) fn online(http_status: i32, latency_ms: i32, users: Option<i32>) -> Self {
        Self {
            status: "ONLINE",
            http_status: Some(http_status),
            latency_ms: Some(latency_ms),
            users,
            error: None,
        }
    }

    pub(crate) fn offline(
        http_status: Option<i32>,
        latency_ms: Option<i32>,
        users: Option<i32>,
        error: impl Into<String>,
    ) -> Self {
        Self {
            status: "OFFLINE",
            http_status,
            latency_ms,
            users,
            error: Some(short_error(error)),
        }
    }
}

pub(crate) fn short_error(message: impl Into<String>) -> String {
    let message = message.into().replace(['\r', '\n'], " ");
    if message.chars().count() <= MAX_ERROR_CHARS {
        return message;
    }

    let mut truncated: String = message.chars().take(MAX_ERROR_CHARS).collect();
    truncated.push('…');
    truncated
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_errors_are_single_line_and_bounded() {
        let check = ReceiverCheck::offline(None, None, None, "line one\nline two");
        assert_eq!(check.error.as_deref(), Some("line one line two"));

        let long = "ż".repeat(MAX_ERROR_CHARS + 10);
        let check = ReceiverCheck::offline(None, None, None, long);
        let error = check.error.expect("error");
        assert_eq!(error.chars().count(), MAX_ERROR_CHARS + 1);
        assert!(error.ends_with('…'));
    }
}
