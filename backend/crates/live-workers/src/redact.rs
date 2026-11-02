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

/// Remove credentials, query strings, fragments, and token-like path segments
/// from every URL in `text`.
fn redact_urls(text: &str) -> String {
    const SCHEMES: [&str; 4] = ["wss://", "ws://", "https://", "http://"];

    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        // URL schemes are case-insensitive, so `WSS://…` must be found too.
        // ASCII lowercasing preserves byte offsets.
        let lower = rest.to_ascii_lowercase();
        let Some(index) = SCHEMES.iter().filter_map(|scheme| lower.find(scheme)).min() else {
            break;
        };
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
    let path = redact_path(parsed.path());
    parsed.set_path(&path);
    Some(parsed.to_string())
}

fn redact_path(path: &str) -> String {
    let mut output = String::with_capacity(path.len());
    for (index, segment) in path.split('/').enumerate() {
        if index > 0 {
            output.push('/');
        }
        if is_token_segment(segment) {
            output.push_str("REDACTED");
        } else {
            output.push_str(segment);
        }
    }
    output
}

/// Whether a path segment looks like a credential rather than a route name.
fn is_token_segment(segment: &str) -> bool {
    const KEYWORDS: [&str; 8] = [
        "token",
        "secret",
        "password",
        "api_key",
        "apikey",
        "signature",
        "credential",
        "auth",
    ];

    let lower = segment.to_ascii_lowercase();
    if KEYWORDS.iter().any(|keyword| lower.contains(keyword)) {
        return true;
    }

    let long = segment.len() >= 24;
    let mixed = segment.chars().any(|c| c.is_ascii_alphabetic())
        && segment.chars().any(|c| c.is_ascii_digit());
    long && (mixed || segment.chars().filter(|c| matches!(c, '-' | '_')).count() >= 2)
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
    fn redaction_is_case_insensitive_and_covers_path_tokens() {
        let text = redact_urls(
            "failed WSS://ws-reader.v2.sondehub.org/mqtt/0123456789abcdef0123456789abcdef?token=one \
             then HTTPS://example.test/token/two-secret",
        );
        assert!(!text.contains("one"), "{text}");
        assert!(!text.contains("two"), "{text}");
        assert!(!text.contains("0123456789abcdef"), "{text}");
        assert!(
            text.contains("wss://ws-reader.v2.sondehub.org/mqtt/REDACTED"),
            "{text}"
        );
        assert!(
            text.contains("https://example.test/REDACTED/REDACTED"),
            "{text}"
        );

        let error = anyhow::anyhow!(
            "connecting to WSS://ws-reader.v2.sondehub.org/mqtt/abcdef0123456789abcdef0123456789 failed"
        );
        let message = short_error(&error);
        assert!(!message.contains("abcdef0123456789"), "{message}");
        assert!(
            message.contains("wss://ws-reader.v2.sondehub.org/mqtt/REDACTED"),
            "{message}"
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
