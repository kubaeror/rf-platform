//! Redaction of credentials embedded in error messages.
//!
//! Error chains can include the presigned SondeHub `wss://` URL, whose query
//! string carries a short-lived credential. Every error string that reaches
//! `worker_heartbeats.last_error` or the CLI must pass through [`short_error`],
//! which strips credentials, query strings, and fragments from every URL.

/// `worker_heartbeats.last_error` is free text, but keep it readable.
pub const MAX_ERROR_CHARS: usize = 500;

/// Redacted, length-bounded rendering of an error chain.
pub fn short_error(error: &anyhow::Error) -> String {
    let message = redact_urls(&format!("{error:#}"));
    if message.chars().count() <= MAX_ERROR_CHARS {
        return message;
    }

    let truncated: String = message.chars().take(MAX_ERROR_CHARS).collect();
    format!("{truncated}…")
}

/// Scheme, host, port, and path of a URL, without credentials, query, or
/// fragment.
pub(crate) fn redacted_url(raw: &str) -> String {
    redact_one_url(raw).unwrap_or_else(|| "<unparseable SondeHub URL>".to_string())
}

/// Remove credentials, query strings, and fragments from every URL in `text`.
fn redact_urls(text: &str) -> String {
    const SCHEMES: [&str; 4] = ["wss://", "ws://", "https://", "http://"];

    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(index) = SCHEMES.iter().filter_map(|scheme| rest.find(scheme)).min() {
        let (before, candidate) = rest.split_at(index);
        output.push_str(before);

        let end = candidate
            .find(char::is_whitespace)
            .unwrap_or(candidate.len());
        let (url, tail) = candidate.split_at(end);
        output.push_str(&redact_one_url(url).unwrap_or_else(|| {
            // Keep the host part of an unparseable URL but never its token.
            let cut = url.find(['?', '#']).unwrap_or(url.len());
            url[..cut].to_string()
        }));
        rest = tail;
    }
    output.push_str(rest);
    output
}

fn redact_one_url(url: &str) -> Option<String> {
    let mut parsed = reqwest::Url::parse(url).ok()?;
    let _ = parsed.set_username("");
    let _ = parsed.set_password(None);
    parsed.set_query(None);
    parsed.set_fragment(None);
    Some(parsed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_error_redacts_presigned_query_tokens() {
        let error = anyhow::anyhow!(
            "connecting to wss://ws-reader.v2.sondehub.org/?token=super-secret failed"
        );
        let text = short_error(&error);
        assert!(!text.contains("super-secret"), "{text}");
        assert!(text.contains("wss://ws-reader.v2.sondehub.org/"), "{text}");
    }

    #[test]
    fn redact_urls_handles_multiple_urls_and_unparseable_candidates() {
        let text = redact_urls(
            "GET https://example.test/a?token=one#frag then \
             wss://ws-reader.v2.sondehub.org/mqtt?token=two \
             and http://[bad?token=three",
        );
        assert!(!text.contains("one"), "{text}");
        assert!(!text.contains("two"), "{text}");
        assert!(!text.contains("three"), "{text}");
        assert!(text.contains("https://example.test/a"), "{text}");
        assert!(
            text.contains("wss://ws-reader.v2.sondehub.org/mqtt"),
            "{text}"
        );
        assert!(text.contains("http://[bad"), "{text}");
    }

    #[test]
    fn redacted_url_drops_credentials_query_and_fragment() {
        assert_eq!(
            redacted_url("wss://user:pass@ws-reader.v2.sondehub.org/mqtt?token=super-secret#frag"),
            "wss://ws-reader.v2.sondehub.org/mqtt"
        );
        assert_eq!(
            redacted_url("not a url?token=super-secret"),
            "<unparseable SondeHub URL>"
        );
    }

    #[test]
    fn short_error_truncates_on_character_boundaries() {
        let long = "ż".repeat(MAX_ERROR_CHARS + 10);
        let error = anyhow::anyhow!("{long}");
        let message = short_error(&error);
        assert_eq!(message.chars().count(), MAX_ERROR_CHARS + 1);
        assert!(message.ends_with('…'));

        let error = anyhow::anyhow!("short");
        assert_eq!(short_error(&error), "short");
    }
}
