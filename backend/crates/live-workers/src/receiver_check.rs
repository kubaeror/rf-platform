//! Result type shared by the WebSDR checker and the database writer.
//!
//! Keeping [`ReceiverCheck`] outside `sources::web_sdr` lets `db.rs` record a
//! check without depending on the HTTP source module.

/// `web_sdr_checks.error` and `web_sdr_receivers` diagnostics stay readable.
const MAX_ERROR_CHARS: usize = 200;

/// Outcome of one receiver health check.
#[derive(Debug, Clone, PartialEq)]
pub struct ReceiverCheck {
    /// `ONLINE` or `OFFLINE`.
    pub status: &'static str,
    pub http_status: Option<i32>,
    pub latency_ms: Option<i32>,
    /// Best-effort user count parsed from the page, if any.
    pub users: Option<i32>,
    /// Receiver capacity from a Kiwi `/status` response.
    pub users_max: Option<i32>,
    /// Kiwi external-API channel allowance: 0 browser-only, >0 API channels,
    /// `None` unpublished.
    pub ext_api: Option<i16>,
    /// Bands advertised by a Kiwi `/status` response as `[[low_hz, high_hz]]`.
    pub bands_hz: Option<serde_json::Value>,
    /// `WEBSDR`, `KIWISDR`, `OPENWEBRX`, `PHANTOM`, or `OTHER`.
    pub sdr_type: Option<String>,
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
            users_max: None,
            ext_api: None,
            bands_hz: None,
            sdr_type: None,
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
            users_max: None,
            ext_api: None,
            bands_hz: None,
            sdr_type: None,
            error: Some(short_error(error)),
        }
    }

    /// Attach the receiver type so `web_sdr_checks.sdr_type` records it.
    pub(crate) fn for_type(mut self, sdr_type: &str) -> Self {
        self.sdr_type = Some(sdr_type.to_string());
        self
    }
}

pub(crate) fn short_error(message: impl Into<String>) -> String {
    let message = message.into().replace(['\r', '\n'], " ");
    // Receiver URLs can carry query tokens; never persist them verbatim in
    // `web_sdr_checks.error`, `web_sdr_receivers.last_error`, or logs.
    let message = crate::redact::short_error(&anyhow::anyhow!("{message}"));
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
