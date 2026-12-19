//! Discord and Telegram delivery for queued watchdog alerts.
//!
//! The dispatcher in [`crate::dispatcher`] owns the outbox transaction. This
//! module only turns one [`AlertEventRow`] into one provider request and
//! classifies the response. Target endpoints and bot tokens are sensitive:
//! they are never logged, and error messages stored in the outbox are built
//! from the HTTP status and a short provider description only.

use std::fmt::{self, Formatter};
use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::StatusCode;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::config::Config;
use crate::matcher::WatchdogRow;

/// Maximum Discord message length in UTF-16 code units.
pub const DISCORD_MESSAGE_LIMIT: usize = 2000;
/// Maximum Telegram message length in UTF-16 code units.
pub const TELEGRAM_MESSAGE_LIMIT: usize = 4096;

const TELEGRAM_API_BASE: &str = "https://api.telegram.org";
const MAX_ERROR_DETAIL_UNITS: usize = 200;
const MAX_RETRY_AFTER_SECS: f64 = 86_400.0;
/// Provider error bodies are only read for a short description; cap the read so
/// a misbehaving or hostile endpoint cannot make the dispatcher buffer forever.
const MAX_RESPONSE_BODY_BYTES: usize = 64 * 1024;

/// One row of the `alert_events` outbox as seen by the dispatcher.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AlertEventRow {
    pub id: Uuid,
    pub watchdog_id: Uuid,
    pub user_id: Uuid,
    pub event_type: String,
    pub entity_type: String,
    pub entity_id: String,
    pub title: String,
    pub body: String,
    pub payload: Value,
    pub status: String,
    pub attempts: i32,
    pub next_attempt_at: DateTime<Utc>,
    pub sent_at: Option<DateTime<Utc>>,
    pub error: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// A validated destination for one alert.
#[derive(Clone, PartialEq, Eq)]
pub enum DeliveryTarget {
    /// A Discord webhook URL.
    Discord { webhook_url: String },
    /// A Telegram chat id or `@channel`.
    Telegram { chat_id: String },
}

impl fmt::Debug for DeliveryTarget {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Discord { .. } => formatter
                .debug_struct("Discord")
                .field("webhook_url", &"<redacted>")
                .finish(),
            Self::Telegram { .. } => formatter
                .debug_struct("Telegram")
                .field("chat_id", &"<redacted>")
                .finish(),
        }
    }
}

/// The result of one delivery attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveryOutcome {
    /// The provider accepted the message.
    Sent,
    /// The attempt failed but may be repeated. `after` is a provider-requested
    /// delay; a zero duration means the dispatcher's retry schedule applies.
    /// `reason` is a sanitized status or transport description suitable for
    /// `alert_events.error`.
    Retry { after: Duration, reason: String },
    /// The attempt failed in a way that will not succeed on retry.
    Permanent(String),
}

/// Map a watchdog row to its Discord/Telegram delivery target. `WEBPUSH` is
/// handled separately by the dispatcher through the user's subscriptions, and
/// unknown channel types are not deliverable.
pub fn target_from_watchdog(watchdog: &WatchdogRow) -> Option<DeliveryTarget> {
    target_from_channel(&watchdog.channel_type, &watchdog.target_endpoint)
}

pub(crate) fn target_from_channel(
    channel_type: &str,
    target_endpoint: &str,
) -> Option<DeliveryTarget> {
    let endpoint = target_endpoint.trim();
    if endpoint.is_empty() {
        return None;
    }

    match channel_type.trim().to_ascii_uppercase().as_str() {
        "DISCORD_WEBHOOK" => Some(DeliveryTarget::Discord {
            webhook_url: endpoint.to_string(),
        }),
        "TELEGRAM" => Some(DeliveryTarget::Telegram {
            chat_id: endpoint.to_string(),
        }),
        _ => None,
    }
}

/// Deliver one alert to one target.
pub async fn deliver(
    client: &reqwest::Client,
    target: &DeliveryTarget,
    event: &AlertEventRow,
    config: &Config,
) -> DeliveryOutcome {
    deliver_with_telegram_base(client, target, event, config, TELEGRAM_API_BASE).await
}

/// Deliver one pre-composed digest message through the same channel and
/// retry/error classifier as a single alert.
pub async fn deliver_digest(
    client: &reqwest::Client,
    target: &DeliveryTarget,
    text: &str,
    config: &Config,
) -> DeliveryOutcome {
    deliver_text(client, target, text, config).await
}

async fn deliver_text(
    client: &reqwest::Client,
    target: &DeliveryTarget,
    text: &str,
    config: &Config,
) -> DeliveryOutcome {
    deliver_text_with_telegram_base(client, target, text, config, TELEGRAM_API_BASE).await
}

async fn deliver_with_telegram_base(
    client: &reqwest::Client,
    target: &DeliveryTarget,
    event: &AlertEventRow,
    config: &Config,
    telegram_api_base: &str,
) -> DeliveryOutcome {
    let text = message_text(event);
    deliver_text_with_telegram_base(client, target, &text, config, telegram_api_base).await
}

async fn deliver_text_with_telegram_base(
    client: &reqwest::Client,
    target: &DeliveryTarget,
    text: &str,
    config: &Config,
    telegram_api_base: &str,
) -> DeliveryOutcome {
    match target {
        DeliveryTarget::Discord { webhook_url } => {
            let payload = json!({
                "content": truncate_utf16(text, DISCORD_MESSAGE_LIMIT),
                "allowed_mentions": {"parse": []},
            });
            match client.post(webhook_url).json(&payload).send().await {
                Ok(response) => classify_response(response).await,
                Err(error) => transport_failure(&error),
            }
        }
        DeliveryTarget::Telegram { chat_id } => {
            let Some(token) = config
                .telegram_bot_token
                .as_deref()
                .map(str::trim)
                .filter(|token| !token.is_empty())
            else {
                return DeliveryOutcome::Permanent(
                    "TELEGRAM_BOT_TOKEN is not configured".to_string(),
                );
            };

            let endpoint = format!(
                "{}/bot{token}/sendMessage",
                telegram_api_base.trim_end_matches('/')
            );
            let payload = json!({
                "chat_id": chat_id,
                "text": truncate_utf16(text, TELEGRAM_MESSAGE_LIMIT),
                "disable_web_page_preview": true,
            });
            match client.post(endpoint).json(&payload).send().await {
                Ok(response) => classify_response(response).await,
                Err(error) => transport_failure(&error),
            }
        }
    }
}

async fn classify_response(response: reqwest::Response) -> DeliveryOutcome {
    let status = response.status();
    if status.is_success() {
        return DeliveryOutcome::Sent;
    }

    let retry_after_header = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let body = read_response_body(response).await;
    let reason = describe_failure(status, &body);

    if status == StatusCode::TOO_MANY_REQUESTS {
        let after = parse_retry_after(&body, retry_after_header.as_deref());
        tracing::warn!(
            status = status.as_u16(),
            retry_after_secs = after.as_secs_f64(),
            "alert delivery was rate limited"
        );
        return DeliveryOutcome::Retry { after, reason };
    }

    if status.is_client_error() {
        return DeliveryOutcome::Permanent(reason);
    }

    if status.is_server_error() {
        tracing::warn!(
            status = status.as_u16(),
            "alert delivery hit a server error"
        );
        return DeliveryOutcome::Retry {
            after: Duration::ZERO,
            reason,
        };
    }

    DeliveryOutcome::Permanent(reason)
}

/// Read at most [`MAX_RESPONSE_BODY_BYTES`] of an error response. The body is
/// only used for a short description, so an unbounded `text()` is unnecessary
/// and lets a bad endpoint exhaust dispatcher memory.
pub(crate) async fn read_response_body(mut response: reqwest::Response) -> String {
    let mut body = Vec::new();
    loop {
        if body.len() >= MAX_RESPONSE_BODY_BYTES {
            break;
        }
        match response.chunk().await {
            Ok(Some(chunk)) => {
                let remaining = MAX_RESPONSE_BODY_BYTES - body.len();
                let take = chunk.len().min(remaining);
                body.extend_from_slice(&chunk[..take]);
                if take < chunk.len() {
                    break;
                }
            }
            Ok(None) => break,
            Err(_) => {
                tracing::warn!("provider response body could not be read");
                break;
            }
        }
    }
    String::from_utf8_lossy(&body).into_owned()
}

/// Build a safe error message. Only the status and a short sanitized provider
/// description are kept; URLs and token-like values are redacted, and the
/// request URL (which may contain a webhook token or the Telegram bot token) is
/// never included.
fn describe_failure(status: StatusCode, body: &str) -> String {
    let detail = serde_json::from_str::<Value>(body).ok().and_then(|value| {
        value
            .get("description")
            .and_then(Value::as_str)
            .or_else(|| value.get("message").and_then(Value::as_str))
            .map(str::trim)
            .filter(|detail| !detail.is_empty())
            .map(|detail| truncate_utf16(&sanitize_detail(detail), MAX_ERROR_DETAIL_UNITS))
    });

    match detail {
        Some(detail) => format!("HTTP {}: {detail}", status.as_u16()),
        None => format!("HTTP {}", status.as_u16()),
    }
}

/// Provider descriptions are free text and can echo a webhook URL, a bot token,
/// or a query-string secret. Keep the human-readable part only.
fn sanitize_detail(detail: &str) -> String {
    detail
        .split_whitespace()
        .map(sanitize_word)
        .collect::<Vec<_>>()
        .join(" ")
}

fn sanitize_word(word: &str) -> String {
    let lower = word.to_ascii_lowercase();
    if ["http://", "https://", "ws://", "wss://"]
        .iter()
        .any(|scheme| lower.contains(scheme))
        || lower.contains("/api/webhooks/")
        || lower.contains("api.telegram.org")
    {
        return "[redacted-url]".to_string();
    }

    if let Some((name, _value)) = word.split_once('=')
        && is_sensitive_key(name.trim_start_matches(['?', '&']))
    {
        return "[redacted]".to_string();
    }

    if looks_like_token(word) {
        return "[redacted-token]".to_string();
    }

    word.to_string()
}

fn is_sensitive_key(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "token"
            | "access_token"
            | "bot_token"
            | "api_key"
            | "key"
            | "secret"
            | "client_secret"
            | "password"
            | "sig"
            | "signature"
            | "webhook"
            | "webhook_url"
            | "authorization"
    )
}

/// Detect the `<bot id>:<secret>` shape used by Telegram bot tokens.
fn looks_like_token(word: &str) -> bool {
    let trimmed = word.trim_matches(|character: char| {
        !character.is_ascii_alphanumeric()
            && character != ':'
            && character != '-'
            && character != '_'
    });
    let Some((id, secret)) = trimmed.split_once(':') else {
        return false;
    };

    id.len() >= 6
        && id.bytes().all(|byte| byte.is_ascii_digit())
        && secret.len() >= 20
        && secret
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Classify a transport error without formatting it: reqwest's `Display`
/// includes the request URL, which may contain a webhook token or bot token.
fn transport_failure(error: &reqwest::Error) -> DeliveryOutcome {
    if error.is_builder() {
        return DeliveryOutcome::Permanent("invalid delivery request".to_string());
    }

    let reason = if error.is_timeout() {
        "request timed out"
    } else if error.is_connect() {
        "connection failed"
    } else if error.is_decode() {
        "invalid response"
    } else {
        "request failed"
    };
    tracing::warn!(reason, "alert delivery request failed");
    DeliveryOutcome::Retry {
        after: Duration::ZERO,
        reason: reason.to_string(),
    }
}

pub(crate) fn parse_retry_after(body: &str, header: Option<&str>) -> Duration {
    let value = serde_json::from_str::<Value>(body).ok();

    if let Some(milliseconds) = value
        .as_ref()
        .and_then(|value| value.get("retry_after_ms"))
        .and_then(Value::as_f64)
    {
        return duration_from_millis(milliseconds);
    }

    let seconds = value.as_ref().and_then(|value| {
        value
            .get("retry_after")
            .and_then(Value::as_f64)
            .or_else(|| value.get("parameters")?.get("retry_after")?.as_f64())
    });
    if let Some(seconds) = seconds {
        return duration_from_seconds(seconds);
    }

    if let Some(seconds) = header.and_then(|value| value.trim().parse::<f64>().ok()) {
        return duration_from_seconds(seconds);
    }

    Duration::from_secs(1)
}

fn duration_from_seconds(value: f64) -> Duration {
    // Anything below one second is unusable as a retry delay: the row could be
    // claimed again in the same dispatcher pass. Zero makes the dispatcher
    // apply the normal retry schedule instead.
    if !value.is_finite() || value < 1.0 {
        return Duration::ZERO;
    }
    Duration::from_secs_f64(value.min(MAX_RETRY_AFTER_SECS))
}

fn duration_from_millis(value: f64) -> Duration {
    if !value.is_finite() || value < 1000.0 {
        return Duration::ZERO;
    }
    Duration::from_secs_f64(value.min(MAX_RETRY_AFTER_SECS * 1000.0) / 1000.0)
}

fn message_text(event: &AlertEventRow) -> String {
    let title = event.title.trim();
    let body = event.body.trim();

    match (title.is_empty(), body.is_empty()) {
        (false, false) => format!("{title}\n\n{body}"),
        (false, true) => title.to_string(),
        (true, false) => body.to_string(),
        (true, true) => event.event_type.clone(),
    }
}

/// Truncate to a number of UTF-16 code units, the unit used by the provider
/// message limits. Never splits a surrogate pair (an emoji counts as two).
pub(crate) fn truncate_utf16(value: &str, limit: usize) -> String {
    let mut used = 0;
    let mut truncated = String::with_capacity(value.len().min(limit));
    for character in value.chars() {
        let width = character.len_utf16();
        if used + width > limit {
            break;
        }
        used += width;
        truncated.push(character);
    }
    truncated
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use chrono::Utc;
    use serde_json::{Value, json};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;
    use uuid::Uuid;

    use super::*;

    struct CapturedRequest {
        method: String,
        path: String,
        body: String,
    }

    async fn spawn_mock(
        status: &'static str,
        response_body: &'static str,
    ) -> (String, oneshot::Receiver<CapturedRequest>) {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock server");
        let address = listener.local_addr().expect("mock server address");
        let (sender, receiver) = oneshot::channel();

        tokio::spawn(async move {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let request = read_request(&mut stream).await;
            let _ = sender.send(request);
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
                response_body.len()
            );
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.flush().await;
        });

        (format!("http://{address}"), receiver)
    }

    async fn read_request(stream: &mut tokio::net::TcpStream) -> CapturedRequest {
        let mut buffer = Vec::new();
        let mut chunk = [0_u8; 4096];
        let mut header_end = None;
        let mut content_length = 0;

        loop {
            let read = stream.read(&mut chunk).await.unwrap_or(0);
            if read == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..read]);

            if header_end.is_none()
                && let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n")
            {
                let end = position + 4;
                header_end = Some(end);
                let headers = String::from_utf8_lossy(&buffer[..end]);
                content_length = headers
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        if !name.eq_ignore_ascii_case("content-length") {
                            return None;
                        }
                        value.trim().parse::<usize>().ok()
                    })
                    .unwrap_or(0);
            }

            if let Some(end) = header_end
                && buffer.len() >= end + content_length
            {
                break;
            }
        }

        let end = header_end.unwrap_or(buffer.len());
        let head = String::from_utf8_lossy(&buffer[..end]);
        let request_line = head.lines().next().unwrap_or_default();
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or_default().to_string();
        let path = parts.next().unwrap_or_default().to_string();
        let body = String::from_utf8_lossy(&buffer[end..]).to_string();

        CapturedRequest { method, path, body }
    }

    fn event() -> AlertEventRow {
        AlertEventRow {
            id: Uuid::new_v4(),
            watchdog_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            event_type: "STATION_NEW".to_string(),
            entity_type: "STATION".to_string(),
            entity_id: "entity-1".to_string(),
            title: "Nowa stacja: SP5ABC".to_string(),
            body: "Stacja SP5ABC została dodana do rejestru.".to_string(),
            payload: json!({"station_id": "entity-1"}),
            status: "PENDING".to_string(),
            attempts: 0,
            next_attempt_at: Utc::now(),
            sent_at: None,
            error: None,
            created_at: Utc::now(),
        }
    }

    fn config(token: Option<&str>) -> Config {
        let token = token.map(str::to_string);
        Config::from_lookup(move |key| match key {
            "TELEGRAM_BOT_TOKEN" => token.clone(),
            _ => None,
        })
        .expect("test config")
    }

    fn watchdog(channel_type: &str, target_endpoint: &str) -> WatchdogRow {
        WatchdogRow {
            id: Uuid::new_v4(),
            user_id: Some(Uuid::new_v4()),
            name: "Test".to_string(),
            channel_type: channel_type.to_string(),
            target_endpoint: target_endpoint.to_string(),
            center: None,
            radius_meters: None,
            teryt_code: None,
            station_id: None,
            bts_site_key: None,
            satellite_norad_id: None,
            freq_min_hz: Some(145_000_000),
            freq_max_hz: None,
            event_types: vec!["STATION_NEW".to_string()],
            is_active: true,
            quiet_hours_start_min: None,
            quiet_hours_end_min: None,
            quiet_hours_timezone: "Europe/Warsaw".to_string(),
            digest_enabled: false,
            digest_hour: 8,
            last_digest_at: None,
        }
    }

    #[tokio::test]
    async fn discord_payload_has_content_and_no_mentions() {
        let (base, request) = spawn_mock("204 No Content", "").await;
        let target = DeliveryTarget::Discord {
            webhook_url: format!("{base}/api/webhooks/123/token"),
        };

        let outcome = deliver(&reqwest::Client::new(), &target, &event(), &config(None)).await;
        assert_eq!(outcome, DeliveryOutcome::Sent);

        let request = request.await.expect("captured request");
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/api/webhooks/123/token");
        let body: Value = serde_json::from_str(&request.body).expect("JSON payload");
        let content = body["content"].as_str().expect("content string");
        assert!(content.contains("Nowa stacja: SP5ABC"));
        assert!(content.contains("Stacja SP5ABC"));
        assert_eq!(body["allowed_mentions"], json!({"parse": []}));
    }

    #[tokio::test]
    async fn telegram_uses_send_message_with_chat_id() {
        let (base, request) = spawn_mock("200 OK", r#"{"ok":true}"#).await;
        let target = DeliveryTarget::Telegram {
            chat_id: "-100123".to_string(),
        };

        let outcome = deliver_with_telegram_base(
            &reqwest::Client::new(),
            &target,
            &event(),
            &config(Some("TEST-TOKEN")),
            &base,
        )
        .await;
        assert_eq!(outcome, DeliveryOutcome::Sent);

        let request = request.await.expect("captured request");
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/botTEST-TOKEN/sendMessage");
        let body: Value = serde_json::from_str(&request.body).expect("JSON payload");
        assert_eq!(body["chat_id"], "-100123");
        assert_eq!(body["disable_web_page_preview"], json!(true));
        let text = body["text"].as_str().expect("text string");
        assert!(text.contains("Nowa stacja: SP5ABC"));
        assert!(text.contains("Stacja SP5ABC"));
    }

    #[tokio::test]
    async fn dispatcher_honors_retry_after() {
        let (base, _request) = spawn_mock(
            "429 Too Many Requests",
            r#"{"retry_after": 2.5, "global": false}"#,
        )
        .await;
        let target = DeliveryTarget::Discord {
            webhook_url: format!("{base}/api/webhooks/123/token"),
        };

        let outcome = deliver(&reqwest::Client::new(), &target, &event(), &config(None)).await;
        assert_eq!(
            outcome,
            DeliveryOutcome::Retry {
                after: Duration::from_millis(2500),
                reason: "HTTP 429".to_string(),
            }
        );
    }

    #[tokio::test]
    async fn permanent_4xx_does_not_retry() {
        let (base, _request) = spawn_mock(
            "404 Not Found",
            r#"{"message": "Unknown Webhook", "code": 10015}"#,
        )
        .await;
        let target = DeliveryTarget::Discord {
            webhook_url: format!("{base}/api/webhooks/123/secret-token"),
        };

        let outcome = deliver(&reqwest::Client::new(), &target, &event(), &config(None)).await;
        let DeliveryOutcome::Permanent(message) = outcome else {
            panic!("a 404 must be permanent, got {outcome:?}");
        };
        assert!(message.contains("404"), "{message}");
        assert!(message.contains("Unknown Webhook"), "{message}");
        assert!(!message.contains("secret-token"), "{message}");
        assert!(!message.contains("127.0.0.1"), "{message}");
    }

    #[tokio::test]
    async fn missing_telegram_token_is_permanent() {
        let target = DeliveryTarget::Telegram {
            chat_id: "-100123".to_string(),
        };

        let outcome = deliver(&reqwest::Client::new(), &target, &event(), &config(None)).await;
        let DeliveryOutcome::Permanent(message) = outcome else {
            panic!("a missing token must be permanent, got {outcome:?}");
        };
        assert!(message.contains("TELEGRAM_BOT_TOKEN"), "{message}");
    }

    #[tokio::test]
    async fn server_error_is_retryable() {
        let (base, _request) = spawn_mock("500 Internal Server Error", "oops").await;
        let target = DeliveryTarget::Discord {
            webhook_url: format!("{base}/api/webhooks/123/token"),
        };

        let outcome = deliver(&reqwest::Client::new(), &target, &event(), &config(None)).await;
        assert_eq!(
            outcome,
            DeliveryOutcome::Retry {
                after: Duration::ZERO,
                reason: "HTTP 500".to_string(),
            }
        );
    }

    #[tokio::test]
    async fn transport_failure_is_retryable() {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind closed-port probe");
        let address = listener.local_addr().expect("probe address");
        drop(listener);

        let target = DeliveryTarget::Discord {
            webhook_url: format!("http://{address}/api/webhooks/123/token"),
        };
        let outcome = deliver(&reqwest::Client::new(), &target, &event(), &config(None)).await;
        let DeliveryOutcome::Retry { after, reason } = outcome else {
            panic!("a connection failure must be retryable, got {outcome:?}");
        };
        assert_eq!(after, Duration::ZERO);
        assert!(
            reason.contains("connection failed") || reason.contains("request failed"),
            "{reason}"
        );
        assert!(!reason.contains("127.0.0.1"), "{reason}");
    }

    #[test]
    fn provider_error_detail_redacts_urls_and_tokens() {
        let detail = describe_failure(
            StatusCode::BAD_REQUEST,
            r#"{"message":"bad https://discord.com/api/webhooks/1/secret-token token=super-secret 123456789:AAHsecret_token_value_123456"}"#,
        );
        assert!(detail.contains("HTTP 400"), "{detail}");
        assert!(detail.contains("[redacted-url]"), "{detail}");
        assert!(detail.contains("[redacted]"), "{detail}");
        assert!(detail.contains("[redacted-token]"), "{detail}");
        assert!(!detail.contains("secret-token"), "{detail}");
        assert!(!detail.contains("super-secret"), "{detail}");
        assert!(!detail.contains("AAHsecret"), "{detail}");
    }

    #[test]
    fn retry_after_supports_milliseconds_and_telegram_parameters() {
        assert_eq!(
            parse_retry_after(r#"{"retry_after_ms": 1500}"#, None),
            Duration::from_millis(1500)
        );
        assert_eq!(
            parse_retry_after(
                r#"{"ok":false,"error_code":429,"parameters":{"retry_after":7}}"#,
                None
            ),
            Duration::from_secs(7)
        );
        assert_eq!(
            parse_retry_after("not json", Some("3")),
            Duration::from_secs(3)
        );
        assert_eq!(parse_retry_after("not json", None), Duration::from_secs(1));
    }

    #[test]
    fn zero_and_sub_second_retry_after_use_the_normal_schedule() {
        for body in [
            r#"{"retry_after": 0}"#,
            r#"{"retry_after": -5}"#,
            r#"{"retry_after": 0.5}"#,
            r#"{"retry_after_ms": 0}"#,
            r#"{"retry_after_ms": 500}"#,
        ] {
            assert_eq!(
                parse_retry_after(body, None),
                Duration::ZERO,
                "{body} must fall back to the normal retry schedule"
            );
        }

        assert_eq!(
            parse_retry_after("not json", Some("0")),
            Duration::ZERO,
            "a zero Retry-After header must fall back to the normal schedule"
        );
    }

    #[test]
    fn truncates_messages_to_provider_limits_in_utf16_units() {
        let discord = truncate_utf16(&"a".repeat(2500), DISCORD_MESSAGE_LIMIT);
        assert_eq!(discord.encode_utf16().count(), DISCORD_MESSAGE_LIMIT);
        let telegram = truncate_utf16(&"ż".repeat(5000), TELEGRAM_MESSAGE_LIMIT);
        assert_eq!(telegram.encode_utf16().count(), TELEGRAM_MESSAGE_LIMIT);
    }

    #[test]
    fn truncation_with_an_emoji_does_not_split_surrogate_pairs() {
        let emoji = "😀";
        assert_eq!(emoji.encode_utf16().count(), 2);

        let repeated = truncate_utf16(&emoji.repeat(1200), DISCORD_MESSAGE_LIMIT);
        assert_eq!(repeated.encode_utf16().count(), DISCORD_MESSAGE_LIMIT);
        assert_eq!(repeated.chars().count(), DISCORD_MESSAGE_LIMIT / 2);
        assert!(repeated.chars().all(|character| character == '😀'));

        let boundary = format!("{}😀", "a".repeat(DISCORD_MESSAGE_LIMIT - 1));
        let truncated = truncate_utf16(&boundary, DISCORD_MESSAGE_LIMIT);
        assert_eq!(truncated.encode_utf16().count(), DISCORD_MESSAGE_LIMIT - 1);
        assert!(!truncated.contains('😀'));
    }

    #[test]
    fn target_from_watchdog_maps_supported_channels() {
        assert_eq!(
            target_from_watchdog(&watchdog(
                "DISCORD_WEBHOOK",
                "https://discord.com/api/webhooks/1/token"
            )),
            Some(DeliveryTarget::Discord {
                webhook_url: "https://discord.com/api/webhooks/1/token".to_string()
            })
        );
        assert_eq!(
            target_from_watchdog(&watchdog("TELEGRAM", "-100123")),
            Some(DeliveryTarget::Telegram {
                chat_id: "-100123".to_string()
            })
        );
        assert_eq!(
            target_from_watchdog(&watchdog("WEBPUSH", "https://example.test")),
            None
        );
        assert_eq!(
            target_from_watchdog(&watchdog("DISCORD_WEBHOOK", "  ")),
            None
        );
    }

    #[test]
    fn target_debug_redacts_endpoints() {
        let discord = DeliveryTarget::Discord {
            webhook_url: "https://discord.com/api/webhooks/1/secret-token".to_string(),
        };
        let debug = format!("{discord:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains("secret-token"));

        let telegram = DeliveryTarget::Telegram {
            chat_id: "-100123".to_string(),
        };
        let debug = format!("{telegram:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains("-100123"));
    }
}
