//! WebPush (RFC 8030/8291/8292) delivery with VAPID.
//!
//! Payloads are encrypted with `web-push` (AES-128-GCM via RFC 8188) and sent
//! with the shared `reqwest` client. Endpoints are re-validated against the
//! push-service allowlist before every send; subscriptions, endpoints, and
//! VAPID private keys are never logged.

use std::fmt::{self, Formatter};
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use url::Url;
use uuid::Uuid;
use web_push::request_builder::try_build_request;
use web_push::{ContentEncoding, SubscriptionInfo, VapidSignatureBuilder, WebPushMessageBuilder};

use crate::config::Config;
use crate::delivery::{AlertEventRow, parse_retry_after, read_response_body};
use crate::matcher::{bts_deep_link, repeater_deep_link, station_deep_link};
use crate::pass_reminders::satellite_pass_deep_link;

/// WebPush TTL: push services keep an undelivered alert for five minutes.
pub const WEBPUSH_TTL_SECS: u32 = 300;
/// Maximum serialized JSON payload size in bytes.
pub const MAX_PAYLOAD_BYTES: usize = 2048;
/// Timeout for one push-service request.
pub const WEBPUSH_TIMEOUT: Duration = Duration::from_secs(10);

const FALLBACK_PATH: &str = "/watchdogs";
const DEFAULT_SUBJECT: &str = "mailto:admin@localhost";

/// A stored browser subscription with its endpoint and encryption keys.
///
/// `Debug` redacts the endpoint and both keys because each is credential-like:
/// the endpoint embeds a provider token and the keys decrypt the user's push
/// messages.
#[derive(Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct PushSubscription {
    pub id: Uuid,
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
}

impl fmt::Debug for PushSubscription {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PushSubscription")
            .field("id", &self.id)
            .field("endpoint", &"<redacted>")
            .field("p256dh", &"<redacted>")
            .field("auth", &"<redacted>")
            .finish()
    }
}

/// The JSON notification payload consumed by the service worker:
/// `{ title, body, url, tag }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebPushPayload {
    pub title: String,
    pub body: String,
    pub url: String,
    pub tag: String,
}

/// Result of one WebPush send attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushOutcome {
    /// 2xx (normally 201 Created or 202 Accepted).
    Success,
    /// 404/410: the subscription is stale and must be deleted.
    Gone,
    /// 429 with a provider `Retry-After` (zero means use the normal schedule).
    RateLimited(Duration),
    /// A non-retryable 4xx or malformed request/keys.
    PermanentFailure(String),
    /// 5xx, timeout, or network failure.
    TransientFailure(String),
}

/// Injectable transport used by the dispatcher and digest pass so tests can
/// drive a local mock server without weakening the production allowlist.
pub trait PushSender: Send + Sync {
    fn send<'a>(
        &'a self,
        payload_json: &'a str,
        subscription: &'a PushSubscription,
    ) -> Pin<Box<dyn Future<Output = PushOutcome> + Send + 'a>>;
}

/// Production sender using the shared reqwest client and VAPID config.
pub struct WebPushSender<'a> {
    pub client: &'a reqwest::Client,
    pub config: &'a Config,
}

impl PushSender for WebPushSender<'_> {
    fn send<'a>(
        &'a self,
        payload_json: &'a str,
        subscription: &'a PushSubscription,
    ) -> Pin<Box<dyn Future<Output = PushOutcome> + Send + 'a>> {
        Box::pin(async move {
            deliver_webpush(self.client, self.config, payload_json, subscription).await
        })
    }
}

/// Send one serialized payload to every subscription and collect each result.
/// Network fan-out is separated from database bookkeeping so callers can keep
/// their transactions and row locks short.
pub async fn fan_out_webpush(
    sender: &dyn PushSender,
    subscriptions: &[PushSubscription],
    payload_json: &str,
) -> Vec<PushOutcome> {
    let mut outcomes = Vec::with_capacity(subscriptions.len());
    for subscription in subscriptions {
        outcomes.push(sender.send(payload_json, subscription).await);
    }
    outcomes
}

/// Validate that a push endpoint uses HTTPS, carries no credentials or custom
/// port, is not an IP literal, and belongs to an allowed push provider.
///
/// This mirrors the API allowlist: `fcm.googleapis.com`,
/// `updates.push.services.mozilla.com`, `web.push.apple.com`, and
/// `*.notify.windows.com`.
pub fn validate_endpoint_allowlist(raw: &str) -> bool {
    let raw = raw.trim();
    if !raw.starts_with("https://") {
        return false;
    }
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    match host.parse::<std::net::IpAddr>() {
        Ok(_) => false,
        Err(_) => {
            matches!(
                host.as_str(),
                "fcm.googleapis.com" | "updates.push.services.mozilla.com" | "web.push.apple.com"
            ) || host
                .strip_suffix(".notify.windows.com")
                .is_some_and(|prefix| !prefix.is_empty())
        }
    }
}

/// Build the single-alert notification payload, using the event's stored deep
/// link when present and the same entity mapping as the Atom feed otherwise.
pub fn build_alert_payload(event: &AlertEventRow, public_base_url: &str) -> WebPushPayload {
    let url = event
        .payload
        .get("link")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|link| !link.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            alert_deep_link_for_event(
                public_base_url,
                &event.entity_type,
                &event.entity_id,
                &event.payload,
            )
        });

    let title = {
        let title = event.title.trim();
        if title.is_empty() {
            let fallback = event.event_type.trim();
            if fallback.is_empty() {
                "Alert".to_string()
            } else {
                fallback.to_string()
            }
        } else {
            title.to_string()
        }
    };
    let body = event.body.trim().to_string();

    bounded_payload(title, body, url, event.id.to_string())
}

/// Serialize a payload to JSON for encryption.
pub fn serialize_payload(payload: &WebPushPayload) -> String {
    serde_json::json!({
        "title": payload.title,
        "body": payload.body,
        "url": payload.url,
        "tag": payload.tag,
    })
    .to_string()
}

/// Build the combined once-per-watchdog-notification payload for a digest.
/// It is sent as one notification per subscription.
pub fn build_digest_payload(
    watchdog_id: Uuid,
    watchdog_name: &str,
    events: &[AlertEventRow],
    public_base_url: &str,
) -> WebPushPayload {
    let digest = crate::digest::build_digest_message(watchdog_name, events, public_base_url);
    let heading = format!("Podsumowanie dzienne: {}", watchdog_name.trim());
    let body = digest
        .strip_prefix(&heading)
        .map(str::trim_start)
        .unwrap_or(&digest)
        .trim()
        .to_string();
    let url = with_base(public_base_url, FALLBACK_PATH);

    bounded_payload(heading, body, url, format!("digest-{watchdog_id}"))
}

/// Parse a NORAD catalog id from a string as a positive integer.
fn parse_positive_norad_id(value: &str) -> Option<i64> {
    value
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|norad_id| *norad_id > 0)
}

/// Extract a validated positive `norad_cat_id` from a stored alert payload.
fn payload_norad_cat_id(payload: &serde_json::Value) -> Option<i64> {
    match payload.get("norad_cat_id")? {
        serde_json::Value::Number(number) => number.as_i64().filter(|norad_id| *norad_id > 0),
        serde_json::Value::String(text) => parse_positive_norad_id(text),
        _ => None,
    }
}

fn is_satellite_entity_type(entity_type: &str) -> bool {
    matches!(
        entity_type.trim().to_ascii_uppercase().as_str(),
        "SATELLITE" | "SATELLITE_PASS"
    )
}

fn satellite_deep_link(public_base_url: &str, entity_id: &str) -> String {
    match parse_positive_norad_id(entity_id) {
        Some(norad_id) => satellite_pass_deep_link(public_base_url, norad_id),
        None => with_base(public_base_url, FALLBACK_PATH),
    }
}

/// Entity mapping for a stored alert, allowing the payload's validated
/// `norad_cat_id` as a fallback when a satellite entity id is missing/invalid.
fn alert_deep_link_for_event(
    public_base_url: &str,
    entity_type: &str,
    entity_id: &str,
    payload: &serde_json::Value,
) -> String {
    if is_satellite_entity_type(entity_type)
        && parse_positive_norad_id(entity_id).is_none()
        && let Some(norad_id) = payload_norad_cat_id(payload)
    {
        return satellite_deep_link(public_base_url, &norad_id.to_string());
    }
    alert_deep_link(public_base_url, entity_type, entity_id)
}

/// Same entity-to-deep-link mapping as the API Atom feed and watchdog bodies.
/// Station/channel, repeater, BTS, and satellite links delegate to the shared
/// matcher/reminder helpers so payload URLs stay identical to alert bodies.
pub fn alert_deep_link(public_base_url: &str, entity_type: &str, entity_id: &str) -> String {
    let entity_id = entity_id.trim();
    match entity_type.trim().to_ascii_uppercase().as_str() {
        "STATION" | "CHANNEL" => {
            let station_id = Uuid::parse_str(entity_id).ok().or_else(|| {
                entity_id
                    .split_once(':')
                    .and_then(|(prefix, _)| Uuid::parse_str(prefix).ok())
            });
            match station_id {
                Some(id) => station_deep_link(public_base_url, id),
                None => with_base(public_base_url, FALLBACK_PATH),
            }
        }
        "REPEATER" => match Uuid::parse_str(entity_id) {
            Ok(id) => repeater_deep_link(public_base_url, id),
            Err(_) => with_base(public_base_url, FALLBACK_PATH),
        },
        "BTS_SITE" if !entity_id.is_empty() => bts_deep_link(public_base_url, entity_id),
        "SATELLITE" | "SATELLITE_PASS" => satellite_deep_link(public_base_url, entity_id),
        _ => with_base(public_base_url, FALLBACK_PATH),
    }
}

fn with_base(public_base_url: &str, path: &str) -> String {
    let base = public_base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        path.to_string()
    } else {
        format!("{base}{path}")
    }
}

/// Bound a payload to [`MAX_PAYLOAD_BYTES`] JSON bytes. When the body must be
/// shortened it ends with an ellipsis; the title/url/tag are trimmed only if
/// they alone exceed the budget.
fn bounded_payload(title: String, body: String, url: String, tag: String) -> WebPushPayload {
    let full = WebPushPayload {
        title: title.clone(),
        body: body.clone(),
        url: url.clone(),
        tag: tag.clone(),
    };
    if serialized_len(&full) <= MAX_PAYLOAD_BYTES {
        return full;
    }

    let mut payload = WebPushPayload {
        title,
        body: String::new(),
        url,
        tag,
    };
    if body.is_empty() {
        trim_fixed_fields(&mut payload, MAX_PAYLOAD_BYTES);
        return payload;
    }

    // Leave room for the ellipsis replacement in `body` (`"…"` is 3 bytes).
    trim_fixed_fields(&mut payload, MAX_PAYLOAD_BYTES - 3);

    let chars: Vec<char> = body.chars().collect();
    let mut low = 0usize;
    let mut high = chars.len();
    let mut best = 0usize;
    while low <= high {
        let mid = low + (high - low) / 2;
        let candidate_body = if mid == chars.len() {
            body.clone()
        } else {
            let mut truncated: String = chars[..mid].iter().collect();
            truncated.push('…');
            truncated
        };
        let candidate = WebPushPayload {
            title: payload.title.clone(),
            body: candidate_body,
            url: payload.url.clone(),
            tag: payload.tag.clone(),
        };
        if serialized_len(&candidate) <= MAX_PAYLOAD_BYTES {
            best = mid;
            low = mid.saturating_add(1);
        } else {
            if mid == 0 {
                break;
            }
            high = mid - 1;
        }
    }

    if best == chars.len() {
        payload.body = body;
    } else {
        let mut truncated: String = chars[..best].iter().collect();
        truncated.push('…');
        payload.body = truncated;
    }
    payload
}

fn trim_fixed_fields(payload: &mut WebPushPayload, budget: usize) {
    while serialized_len(payload) > budget {
        if !payload.title.is_empty() {
            payload.title.pop();
        } else if !payload.url.is_empty() {
            payload.url.pop();
        } else if !payload.tag.is_empty() {
            payload.tag.pop();
        } else {
            break;
        }
    }
}

fn serialized_len(payload: &WebPushPayload) -> usize {
    serialize_payload(payload).len()
}

/// Deliver one payload to one subscription. Re-validates the endpoint
/// allowlist before signing/sending.
pub async fn deliver_webpush(
    client: &reqwest::Client,
    config: &Config,
    payload_json: &str,
    subscription: &PushSubscription,
) -> PushOutcome {
    deliver_webpush_inner(
        client,
        config,
        payload_json,
        subscription,
        &subscription.endpoint,
        true,
    )
    .await
}

async fn deliver_webpush_inner(
    client: &reqwest::Client,
    config: &Config,
    payload_json: &str,
    subscription: &PushSubscription,
    endpoint: &str,
    enforce_allowlist: bool,
) -> PushOutcome {
    if !config.webpush_enabled() {
        return PushOutcome::PermanentFailure("webpush_not_configured".to_string());
    }
    if enforce_allowlist && !validate_endpoint_allowlist(endpoint) {
        return PushOutcome::PermanentFailure("endpoint_not_allowed".to_string());
    }

    let private_key = config
        .webpush_vapid_private_key
        .as_deref()
        .map(str::trim)
        .unwrap_or_default();
    let subscription_info = SubscriptionInfo {
        endpoint: endpoint.to_string(),
        keys: web_push::SubscriptionKeys {
            p256dh: subscription.p256dh.clone(),
            auth: subscription.auth.clone(),
        },
    };

    // Only the test-only localhost override disables the library's endpoint
    // guard; production requests already passed our own allowlist above.
    let allow_insecure = !enforce_allowlist;
    let mut signature_builder =
        match VapidSignatureBuilder::from_base64(private_key, &subscription_info) {
            Ok(builder) => builder,
            Err(_) => {
                return PushOutcome::PermanentFailure(
                    "invalid VAPID private key configuration".to_string(),
                );
            }
        };
    signature_builder.allow_insecure_endpoint(allow_insecure);
    let subject = config
        .webpush_subject
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_SUBJECT);
    signature_builder.add_claim("sub", subject.to_string());

    let signature = match signature_builder.build() {
        Ok(signature) => signature,
        Err(_) => {
            return PushOutcome::PermanentFailure("VAPID signing failed".to_string());
        }
    };

    let mut message_builder = WebPushMessageBuilder::new(&subscription_info);
    message_builder.allow_insecure_endpoint(allow_insecure);
    message_builder.set_ttl(WEBPUSH_TTL_SECS);
    message_builder.set_vapid_signature(signature);
    message_builder.set_payload(ContentEncoding::Aes128Gcm, payload_json.as_bytes());
    let message = match message_builder.build() {
        Ok(message) => message,
        Err(_) => {
            return PushOutcome::PermanentFailure(
                "invalid push subscription keys or payload".to_string(),
            );
        }
    };

    let request = match try_build_request::<Vec<u8>>(message) {
        Ok(request) => request,
        Err(_) => {
            return PushOutcome::PermanentFailure("invalid delivery headers".to_string());
        }
    };
    let method = match reqwest::Method::from_bytes(request.method().as_str().as_bytes()) {
        Ok(method) => method,
        Err(_) => {
            return PushOutcome::PermanentFailure("invalid delivery request".to_string());
        }
    };
    let mut outbound = client.request(method, request.uri().to_string());
    for (name, value) in request.headers() {
        let Ok(header_name) = reqwest::header::HeaderName::from_bytes(name.as_str().as_bytes())
        else {
            return PushOutcome::PermanentFailure("invalid delivery headers".to_string());
        };
        let Ok(header_value) =
            reqwest::header::HeaderValue::from_str(value.to_str().unwrap_or_default())
        else {
            return PushOutcome::PermanentFailure("invalid delivery headers".to_string());
        };
        outbound = outbound.header(header_name, header_value);
    }

    let response = match tokio::time::timeout(
        WEBPUSH_TIMEOUT,
        outbound.body(request.into_body()).send(),
    )
    .await
    {
        Ok(Ok(response)) => response,
        Ok(Err(error)) => return transport_failure(&error),
        Err(_) => {
            tracing::warn!("WebPush delivery request timed out");
            return PushOutcome::TransientFailure("request timed out".to_string());
        }
    };

    classify_response(response).await
}

async fn classify_response(response: reqwest::Response) -> PushOutcome {
    let status = response.status();
    if status.is_success() {
        return PushOutcome::Success;
    }

    if status == reqwest::StatusCode::NOT_FOUND || status == reqwest::StatusCode::GONE {
        return PushOutcome::Gone;
    }

    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        let retry_after_header = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let body = read_response_body(response).await;
        let after = parse_retry_after(&body, retry_after_header.as_deref());
        tracing::warn!(
            status = status.as_u16(),
            retry_after_secs = after.as_secs_f64(),
            "WebPush delivery was rate limited"
        );
        return PushOutcome::RateLimited(after);
    }

    let reason = format!("HTTP {}", status.as_u16());
    if status.is_client_error() {
        PushOutcome::PermanentFailure(reason)
    } else if status.is_server_error() {
        tracing::warn!(
            status = status.as_u16(),
            "WebPush delivery hit a server error"
        );
        PushOutcome::TransientFailure(reason)
    } else {
        PushOutcome::PermanentFailure(reason)
    }
}

/// Classify a transport error without formatting it: reqwest's `Display`
/// includes the endpoint URL/token.
fn transport_failure(error: &reqwest::Error) -> PushOutcome {
    if error.is_builder() {
        return PushOutcome::PermanentFailure("invalid delivery request".to_string());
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
    tracing::warn!(reason, "WebPush delivery request failed");
    PushOutcome::TransientFailure(reason.to_string())
}

/// Test-only entry point that sends to a local mock endpoint while still
/// exercising VAPID signing, payload encryption, and HTTP outcome mapping.
/// Production code always calls [`deliver_webpush`], which enforces the
/// allowlist.
#[cfg(test)]
pub(crate) async fn deliver_webpush_test_endpoint(
    client: &reqwest::Client,
    config: &Config,
    payload_json: &str,
    subscription: &PushSubscription,
    endpoint: &str,
) -> PushOutcome {
    deliver_webpush_inner(client, config, payload_json, subscription, endpoint, false).await
}

/// Test-only helpers shared by WebPush, dispatcher, and digest tests. Nothing
/// here is compiled into production code.
#[cfg(test)]
pub(crate) mod test_support {
    use std::sync::{Arc, Mutex};

    use super::*;

    pub fn config_with_keys(public: &str, private: &str, subject: Option<&str>) -> Config {
        let public = public.to_string();
        let private = private.to_string();
        let subject = subject.map(str::to_string);
        Config::from_lookup(move |key| match key {
            "WEBPUSH_VAPID_PUBLIC_KEY" => Some(public.clone()),
            "WEBPUSH_VAPID_PRIVATE_KEY" => Some(private.clone()),
            "WEBPUSH_SUBJECT" => subject.clone(),
            _ => None,
        })
        .expect("test WebPush config")
    }

    fn base64url(bytes: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
            let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
            let triple = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
            out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
            if chunk.len() > 1 {
                out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
            }
            if chunk.len() > 2 {
                out.push(TABLE[(triple & 0x3f) as usize] as char);
            }
        }
        out
    }

    fn random_private_key_bytes() -> String {
        loop {
            let first = *Uuid::new_v4().as_bytes();
            let second = *Uuid::new_v4().as_bytes();
            let mut bytes = [0u8; 32];
            bytes[..16].copy_from_slice(&first);
            bytes[16..].copy_from_slice(&second);
            let encoded = base64url(&bytes);
            if VapidSignatureBuilder::from_base64_no_sub(&encoded).is_ok() {
                return encoded;
            }
        }
    }

    pub fn generated_vapid_keys() -> (String, String) {
        let private = random_private_key_bytes();
        let builder = VapidSignatureBuilder::from_base64_no_sub(&private)
            .expect("generated VAPID private key is valid P-256");
        let public = base64url(&builder.get_public_key());
        (public, private)
    }

    pub fn generated_subscription_keys() -> (String, String) {
        let private = random_private_key_bytes();
        let builder = VapidSignatureBuilder::from_base64_no_sub(&private)
            .expect("generated subscription private key is valid P-256");
        let p256dh = base64url(&builder.get_public_key());
        let auth = base64url(&Uuid::new_v4().as_bytes()[..16]);
        (p256dh, auth)
    }

    pub fn test_vapid_config() -> Config {
        let (public, private) = generated_vapid_keys();
        config_with_keys(&public, &private, Some("mailto:test@example.test"))
    }

    /// Real VAPID/encryption sender pointed at a local mock server. Only the
    /// destination endpoint is overridden; production `deliver_webpush` still
    /// enforces the allowlist.
    pub struct LocalPushSender {
        pub client: reqwest::Client,
        pub config: Config,
        pub base: String,
        pub payloads: Arc<Mutex<Vec<String>>>,
    }

    impl LocalPushSender {
        pub fn new(base: impl Into<String>) -> Self {
            let client = reqwest::Client::builder()
                .timeout(WEBPUSH_TIMEOUT)
                .build()
                .expect("test push HTTP client");
            Self {
                client,
                config: test_vapid_config(),
                base: base.into(),
                payloads: Arc::new(Mutex::new(Vec::new())),
            }
        }

        pub fn payloads(&self) -> Vec<String> {
            self.payloads.lock().expect("payloads").clone()
        }
    }

    impl PushSender for LocalPushSender {
        fn send<'a>(
            &'a self,
            payload_json: &'a str,
            subscription: &'a PushSubscription,
        ) -> Pin<Box<dyn Future<Output = PushOutcome> + Send + 'a>> {
            self.payloads
                .lock()
                .expect("payloads")
                .push(payload_json.to_string());
            let client = self.client.clone();
            let config = self.config.clone();
            let endpoint = format!(
                "{}/push/{}",
                self.base.trim_end_matches('/'),
                subscription.id
            );
            Box::pin(async move {
                deliver_webpush_inner(
                    &client,
                    &config,
                    payload_json,
                    subscription,
                    &endpoint,
                    false,
                )
                .await
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use chrono::Utc;
    use serde_json::{Value, json};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;

    use super::test_support::*;
    use super::*;

    fn event() -> AlertEventRow {
        AlertEventRow {
            id: Uuid::new_v4(),
            watchdog_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            event_type: "STATION_NEW".to_string(),
            entity_type: "STATION".to_string(),
            entity_id: "00000000-0000-0000-0000-000000000001".to_string(),
            title: "Nowa stacja: SP5ABC".to_string(),
            body: "Stacja SP5ABC została dodana do rejestru.".to_string(),
            payload: json!({"link": "https://rf.example/map?station=1"}),
            status: "PENDING".to_string(),
            attempts: 0,
            next_attempt_at: Utc::now(),
            sent_at: None,
            error: None,
            created_at: Utc::now(),
        }
    }

    struct MockReply {
        status: &'static str,
        headers: &'static str,
        body: &'static str,
    }

    struct Captured {
        head: String,
        body: Vec<u8>,
    }

    async fn spawn_mock(reply: MockReply) -> (String, oneshot::Receiver<Captured>) {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock push server");
        let address = listener.local_addr().expect("mock address");
        let (sender, receiver) = oneshot::channel();

        tokio::spawn(async move {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 4096];
            let mut header_end = None;
            let mut content_length = 0;
            loop {
                let read = stream.read(&mut chunk).await.unwrap_or(0);
                if read == 0 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..read]);
                if header_end.is_none()
                    && let Some(position) = buffer.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    let end = position + 4;
                    header_end = Some(end);
                    content_length = String::from_utf8_lossy(&buffer[..end])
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
            let captured = Captured {
                head: String::from_utf8_lossy(&buffer[..end]).to_string(),
                body: buffer[end..].to_vec(),
            };
            let _ = sender.send(captured);
            let response = format!(
                "HTTP/1.1 {}\r\nContent-Type: application/json\r\n{}\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                reply.status,
                reply.headers,
                reply.body.len(),
                reply.body
            );
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.flush().await;
        });

        (format!("http://{address}"), receiver)
    }

    fn subscription(p256dh: String, auth: String) -> PushSubscription {
        PushSubscription {
            id: Uuid::new_v4(),
            endpoint: "https://fcm.googleapis.com/fcm/send/test-token".to_string(),
            p256dh,
            auth,
        }
    }

    #[test]
    fn allowlist_matches_the_api_contract() {
        for endpoint in [
            "https://fcm.googleapis.com/fcm/send/abc",
            "https://updates.push.services.mozilla.com/wpush/v2/abc",
            "https://web.push.apple.com/abc",
            "https://wns2-par02p.notify.windows.com/w/?token=abc",
            "https://a.b.notify.windows.com/path",
        ] {
            assert!(validate_endpoint_allowlist(endpoint), "{endpoint}");
        }

        for endpoint in [
            "http://fcm.googleapis.com/fcm/send/abc",
            "HTTPS://fcm.googleapis.com/fcm/send/abc",
            "https://evil.example/abc",
            "https://evilfcm.googleapis.com/fcm/send/abc",
            "https://fcm.googleapis.com.evil.test/abc",
            "https://user:pass@fcm.googleapis.com/fcm/send/abc",
            "https://fcm.googleapis.com:8443/fcm/send/abc",
            "https://127.0.0.1/fcm/send/abc",
            "https://10.0.0.5/fcm/send/abc",
            "https://[::1]/fcm/send/abc",
            "https://notify.windows.com/",
            "https://evilnotify.windows.com/path",
            "https://",
            "",
        ] {
            assert!(!validate_endpoint_allowlist(endpoint), "{endpoint}");
        }
    }

    #[test]
    fn payload_is_valid_json_and_truncates_long_body_under_two_kilobytes() {
        let mut long = event();
        long.title = "Długi alert".to_string();
        long.body = "Treść ".repeat(2000);
        long.payload = json!({"link": "https://rf.example/map?station=abc"});

        let payload = build_alert_payload(&long, "https://rf.example");
        let serialized = serialize_payload(&payload);
        assert!(
            serialized.len() <= MAX_PAYLOAD_BYTES,
            "{} bytes",
            serialized.len()
        );
        let parsed: Value = serde_json::from_str(&serialized).expect("valid JSON");
        let mut keys: Vec<&str> = parsed
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["body", "tag", "title", "url"]);
        assert_eq!(parsed["title"], "Długi alert");
        assert_eq!(parsed["url"], "https://rf.example/map?station=abc");
        assert_eq!(parsed["tag"], long.id.to_string());
        let body = parsed["body"].as_str().expect("body");
        assert!(
            body.ends_with('…'),
            "truncated body must end with an ellipsis"
        );
    }

    #[test]
    fn empty_body_stays_empty_when_oversized_fixed_fields_need_trimming() {
        let payload = bounded_payload(
            "T".repeat(3000),
            String::new(),
            format!("https://rf.example/{}", "u".repeat(3000)),
            "tag".to_string(),
        );
        assert!(payload.body.is_empty());
        let serialized = serialize_payload(&payload);
        assert!(
            serialized.len() <= MAX_PAYLOAD_BYTES,
            "{}",
            serialized.len()
        );
    }

    #[test]
    fn short_payload_is_not_changed_and_link_falls_back_to_entity_mapping() {
        let mut short = event();
        short.body = "Krótka treść".to_string();
        short.payload = json!({});
        let payload = build_alert_payload(&short, "https://rf.example/");
        assert_eq!(payload.title, "Nowa stacja: SP5ABC");
        assert_eq!(payload.body, "Krótka treść");
        assert_eq!(
            payload.url,
            "https://rf.example/map?station=00000000-0000-0000-0000-000000000001"
        );

        let site = AlertEventRow {
            entity_type: "BTS_SITE".to_string(),
            entity_id: "uke:0123456789abcdef".to_string(),
            payload: json!({}),
            ..event()
        };
        assert_eq!(
            alert_deep_link("https://rf.example", "BTS_SITE", &site.entity_id),
            "https://rf.example/bts?site=uke%3A0123456789abcdef"
        );
        let station_id = Uuid::parse_str("00000000-0000-0000-0000-000000000001").unwrap();
        assert_eq!(
            alert_deep_link(
                "https://rf.example",
                "CHANNEL",
                &format!("{station_id}:145500000-FM")
            ),
            format!("https://rf.example/map?station={station_id}")
        );
        let repeater_id = Uuid::parse_str("00000000-0000-0000-0000-000000000002").unwrap();
        assert_eq!(
            alert_deep_link("https://rf.example", "REPEATER", &repeater_id.to_string()),
            repeater_deep_link("https://rf.example", repeater_id)
        );
        assert_eq!(
            alert_deep_link("https://rf.example", "TEST", "x"),
            "https://rf.example/watchdogs"
        );
    }

    #[test]
    fn satellite_deep_links_accept_only_valid_positive_norad_ids() {
        for entity_type in ["SATELLITE", "SATELLITE_PASS", " satellite "] {
            assert_eq!(
                alert_deep_link("https://rf.example/", entity_type, " 25544 "),
                "https://rf.example/open-data/satellites?sat=25544"
            );
        }
        assert_eq!(
            alert_deep_link("https://rf.example", "SATELLITE", "43013"),
            "https://rf.example/open-data/satellites?sat=43013"
        );
        for invalid in [
            "",
            " ",
            "0",
            "-25544",
            "25544abc",
            "25544?x=1",
            "../25544",
            "12.5",
            "not-a-norad",
            "999999999999999999999999999999",
        ] {
            assert_eq!(
                alert_deep_link("https://rf.example", "SATELLITE", invalid),
                "https://rf.example/watchdogs",
                "invalid satellite id {invalid:?} must fall back safely"
            );
            assert_eq!(
                alert_deep_link("https://rf.example", "SATELLITE_PASS", invalid),
                "https://rf.example/watchdogs",
                "invalid satellite pass id {invalid:?} must fall back safely"
            );
        }

        // Payloads without a stored link may carry `norad_cat_id` instead.
        let mut satellite = event();
        satellite.event_type = "SATELLITE_PASS".to_string();
        satellite.entity_type = "SATELLITE".to_string();
        satellite.entity_id = "25544".to_string();
        satellite.payload = json!({});
        let payload = build_alert_payload(&satellite, "https://rf.example");
        assert_eq!(
            payload.url,
            "https://rf.example/open-data/satellites?sat=25544"
        );

        satellite.entity_id = "not-a-norad".to_string();
        satellite.payload = json!({"norad_cat_id": 43013});
        let payload = build_alert_payload(&satellite, "https://rf.example");
        assert_eq!(
            payload.url,
            "https://rf.example/open-data/satellites?sat=43013"
        );

        satellite.entity_id = String::new();
        satellite.payload = json!({"norad_cat_id": "25544"});
        let payload = build_alert_payload(&satellite, "https://rf.example");
        assert_eq!(
            payload.url,
            "https://rf.example/open-data/satellites?sat=25544"
        );

        for bad_payload in [
            json!({"norad_cat_id": 0}),
            json!({"norad_cat_id": -5}),
            json!({"norad_cat_id": "25544abc"}),
            json!({"norad_cat_id": "25544?x=1"}),
            json!({"norad_cat_id": null}),
            json!({"norad_cat_id": 25544.5}),
            json!({}),
        ] {
            satellite.entity_id = "0".to_string();
            satellite.payload = bad_payload;
            let payload = build_alert_payload(&satellite, "https://rf.example");
            assert_eq!(
                payload.url, "https://rf.example/watchdogs",
                "invalid satellite payload must fall back without leaking fields"
            );
            assert!(!payload.url.contains("secret"));
        }
    }

    #[tokio::test]
    async fn send_uses_vapid_ttl_300_and_encrypts_payload() {
        let (public, private) = generated_vapid_keys();
        let (p256dh, auth) = generated_subscription_keys();
        let config = config_with_keys(&public, &private, Some("mailto:test@example.test"));
        let payload = serialize_payload(&build_alert_payload(&event(), "https://rf.example"));
        let subscription = subscription(p256dh, auth);
        let (base, captured) = spawn_mock(MockReply {
            status: "201 Created",
            headers: "",
            body: "",
        })
        .await;
        let client = reqwest::Client::new();

        let outcome = deliver_webpush_test_endpoint(
            &client,
            &config,
            &payload,
            &subscription,
            &format!("{base}/push/test"),
        )
        .await;
        assert_eq!(outcome, PushOutcome::Success);

        let captured = captured.await.expect("captured request");
        let lower = captured.head.to_ascii_lowercase();
        assert!(
            captured.head.starts_with("POST /push/test HTTP/1.1"),
            "{}",
            captured.head
        );
        assert!(lower.contains("ttl: 300"), "{}", captured.head);
        assert!(
            lower.contains("authorization: vapid t="),
            "{}",
            captured.head
        );
        assert!(
            lower.contains("content-encoding: aes128gcm"),
            "{}",
            captured.head
        );
        assert!(!captured.body.is_empty());
        assert_ne!(captured.body, payload.as_bytes());
    }

    #[tokio::test]
    async fn response_mapping_covers_success_gone_rate_limit_permanent_and_transient() {
        let (public, private) = generated_vapid_keys();
        let (p256dh, auth) = generated_subscription_keys();
        let config = Arc::new(config_with_keys(
            &public,
            &private,
            Some("mailto:test@example.test"),
        ));
        let payload = serialize_payload(&build_alert_payload(&event(), "https://rf.example"));
        let subscription = subscription(p256dh, auth);
        let client = reqwest::Client::new();

        for (status, expected) in [
            ("201 Created", PushOutcome::Success),
            ("202 Accepted", PushOutcome::Success),
            ("404 Not Found", PushOutcome::Gone),
            ("410 Gone", PushOutcome::Gone),
            (
                "400 Bad Request",
                PushOutcome::PermanentFailure("HTTP 400".to_string()),
            ),
            (
                "401 Unauthorized",
                PushOutcome::PermanentFailure("HTTP 401".to_string()),
            ),
            (
                "500 Internal Server Error",
                PushOutcome::TransientFailure("HTTP 500".to_string()),
            ),
            (
                "503 Service Unavailable",
                PushOutcome::TransientFailure("HTTP 503".to_string()),
            ),
        ] {
            let (base, _captured) = spawn_mock(MockReply {
                status,
                headers: "",
                body: "{}",
            })
            .await;
            let outcome = deliver_webpush_test_endpoint(
                &client,
                &config,
                &payload,
                &subscription,
                &format!("{base}/push"),
            )
            .await;
            assert_eq!(outcome, expected, "status {status}");
        }

        let (base, _captured) = spawn_mock(MockReply {
            status: "429 Too Many Requests",
            headers: "Retry-After: 2\r\n",
            body: "{}",
        })
        .await;
        let outcome = deliver_webpush_test_endpoint(
            &client,
            &config,
            &payload,
            &subscription,
            &format!("{base}/push"),
        )
        .await;
        assert_eq!(outcome, PushOutcome::RateLimited(Duration::from_secs(2)));

        let (base, _captured) = spawn_mock(MockReply {
            status: "429 Too Many Requests",
            headers: "",
            body: r#"{"retry_after": 3}"#,
        })
        .await;
        let outcome = deliver_webpush_test_endpoint(
            &client,
            &config,
            &payload,
            &subscription,
            &format!("{base}/push"),
        )
        .await;
        assert_eq!(outcome, PushOutcome::RateLimited(Duration::from_secs(3)));
    }

    #[tokio::test]
    async fn transport_failure_is_transient_and_production_allowlist_rejects_localhost() {
        let (public, private) = generated_vapid_keys();
        let (p256dh, auth) = generated_subscription_keys();
        let config = config_with_keys(&public, &private, Some("mailto:test@example.test"));
        let payload = serialize_payload(&build_alert_payload(&event(), "https://rf.example"));
        let subscription = subscription(p256dh, auth);
        let client = reqwest::Client::new();

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind closed port");
        let address = listener.local_addr().expect("address");
        drop(listener);
        let outcome = deliver_webpush_test_endpoint(
            &client,
            &config,
            &payload,
            &subscription,
            &format!("http://{address}/push"),
        )
        .await;
        let PushOutcome::TransientFailure(reason) = outcome else {
            panic!("connection failure must be transient, got {outcome:?}");
        };
        assert!(
            reason.contains("connection failed") || reason.contains("request failed"),
            "{reason}"
        );
        assert!(!reason.contains("127.0.0.1"), "{reason}");

        let mut local_subscription = subscription.clone();
        local_subscription.endpoint = format!("http://{address}/push");
        assert_eq!(
            deliver_webpush(&client, &config, &payload, &local_subscription).await,
            PushOutcome::PermanentFailure("endpoint_not_allowed".to_string())
        );

        let disabled = Config::from_lookup(|_| None).expect("default config");
        let mut allowed_subscription = subscription;
        allowed_subscription.endpoint = "https://fcm.googleapis.com/fcm/send/token".to_string();
        assert_eq!(
            deliver_webpush(&client, &disabled, &payload, &allowed_subscription).await,
            PushOutcome::PermanentFailure("webpush_not_configured".to_string())
        );
    }

    #[test]
    fn subscription_debug_redacts_endpoint_and_keys() {
        let subscription = subscription("p256dh-secret".to_string(), "auth-secret".to_string());
        let debug = format!("{subscription:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains("p256dh-secret"));
        assert!(!debug.contains("auth-secret"));
        assert!(!debug.contains("fcm.googleapis.com"));
    }
}
