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

/// Maximum Discord message length in characters.
pub const DISCORD_MESSAGE_LIMIT: usize = 2000;
/// Maximum Telegram message length in characters.
pub const TELEGRAM_MESSAGE_LIMIT: usize = 4096;

const TELEGRAM_API_BASE: &str = "https://api.telegram.org";
const MAX_ERROR_DETAIL_CHARS: usize = 200;
const MAX_RETRY_AFTER_SECS: f64 = 86_400.0;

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
    Retry { after: Duration },
    /// The attempt failed in a way that will not succeed on retry.
    Permanent(String),
}

/// Map a watchdog row to its delivery target. `WEBPUSH` and unknown channel
/// types are not deliverable in Step 6.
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

async fn deliver_with_telegram_base(
    client: &reqwest::Client,
    target: &DeliveryTarget,
    event: &AlertEventRow,
    config: &Config,
    telegram_api_base: &str,
) -> DeliveryOutcome {
    let text = message_text(event);

    match target {
        DeliveryTarget::Discord { webhook_url } => {
            let payload = json!({
                "content": truncate_chars(&text, DISCORD_MESSAGE_LIMIT),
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
                "text": truncate_chars(&text, TELEGRAM_MESSAGE_LIMIT),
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
    let body = response.text().await.unwrap_or_default();

    if status == StatusCode::TOO_MANY_REQUESTS {
        let after = parse_retry_after(&body, retry_after_header.as_deref());
        tracing::warn!(
            status = status.as_u16(),
            retry_after_secs = after.as_secs_f64(),
            "alert delivery was rate limited"
        );
        return DeliveryOutcome::Retry { after };
    }

    if status.is_client_error() {
        return DeliveryOutcome::Permanent(describe_failure(status, &body));
    }

    if status.is_server_error() {
        tracing::warn!(
            status = status.as_u16(),
            "alert delivery hit a server error"
        );
        return DeliveryOutcome::Retry {
            after: Duration::ZERO,
        };
    }

    DeliveryOutcome::Permanent(describe_failure(status, &body))
}

/// Build a safe error message. Only the status and a short provider
/// description are kept; the request URL (which may contain a webhook token or
/// the Telegram bot token) is never included.
fn describe_failure(status: StatusCode, body: &str) -> String {
    let detail = serde_json::from_str::<Value>(body).ok().and_then(|value| {
        value
            .get("description")
            .and_then(Value::as_str)
            .or_else(|| value.get("message").and_then(Value::as_str))
            .map(str::trim)
            .filter(|detail| !detail.is_empty())
            .map(|detail| truncate_chars(detail, MAX_ERROR_DETAIL_CHARS))
    });

    match detail {
        Some(detail) => format!("HTTP {}: {detail}", status.as_u16()),
        None => format!("HTTP {}", status.as_u16()),
    }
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
    }
}

fn parse_retry_after(body: &str, header: Option<&str>) -> Duration {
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

fn truncate_chars(value: &str, limit: usize) -> String {
    value.chars().take(limit).collect()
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
            freq_min_hz: Some(145_000_000),
            freq_max_hz: None,
            event_types: vec!["STATION_NEW".to_string()],
            is_active: true,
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
                after: Duration::from_millis(2500)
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
                after: Duration::ZERO
            }
        );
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
    fn truncates_messages_to_provider_limits() {
        let discord = truncate_chars(&"a".repeat(2500), DISCORD_MESSAGE_LIMIT);
        assert_eq!(discord.chars().count(), DISCORD_MESSAGE_LIMIT);
        let telegram = truncate_chars(&"ż".repeat(5000), TELEGRAM_MESSAGE_LIMIT);
        assert_eq!(telegram.chars().count(), TELEGRAM_MESSAGE_LIMIT);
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
