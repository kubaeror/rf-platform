//! WebSDR receiver health checks and the curated receiver seed.
//!
//! The receiver list is admin-curated; this module never scrapes `websdr.org`
//! or a KiwiSDR directory. Every request is sent through the SSRF guard in
//! [`crate::url_guard`]: each redirect hop is resolved once, its addresses are
//! validated, and the HTTP client pins them for that hop while preserving
//! `Host` and TLS SNI.
//!
//! A check follows at most [`MAX_REDIRECTS`] redirects manually, reads at most
//! [`MAX_BODY_BYTES`] of the response, and reports `ONLINE` only when a 2xx
//! response contains one of the known receiver markers. Every failure is
//! `OFFLINE` with a short error string; response bodies are never stored.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use chrono::{DateTime, Utc};
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, LOCATION};
use serde::Deserialize;
use sqlx::PgPool;
use tokio::task::{Id, JoinSet};
use url::Url;
use uuid::Uuid;

use crate::RunStats;
use crate::context::WorkerContext;
use crate::db::{self, GeoPoint, WebSdrImportDraft, WebSdrReceiverDraft};
use crate::receiver_check::ReceiverCheck;
use crate::url_guard::{
    ResolvedReceiverUrl, resolve_receiver_url, resolve_redirect_target, validate_receiver_url,
    validate_receiver_url_syntax,
};

use super::{DEFAULT_ERROR_BACKOFF_SECS, next_allowed_at, sha256_hex};

/// `source_catalog` / `fetch_cache.source_key`.
pub const SOURCE_KEY: &str = "WEBSDR";

/// Stable per-receiver `fetch_cache.request_key`: the database UUID only, never
/// the receiver URL or its query string.
pub fn request_key(receiver_id: Uuid) -> String {
    format!("websdr:{receiver_id}")
}

/// Maximum number of redirects followed for one check.
pub const MAX_REDIRECTS: usize = 3;
/// Maximum response body read for marker detection (512 KB).
pub const MAX_BODY_BYTES: usize = 512 * 1024;
/// Maximum number of receiver checks in flight at once.
pub const MAX_CONCURRENT_CHECKS: usize = 4;

const MARKERS: [&str; 4] = ["WebSDR", "KiwiSDR", "OpenWebRX", "PhantomSDR"];

/// An HTTP client factory that always disables automatic redirects and pins the
/// approved DNS addresses for a single request hop.
///
/// The stored user agent is reapplied to every pinned client, so the worker's
/// outbound identity does not change between hops.
#[derive(Clone)]
pub struct CheckedClient {
    user_agent: String,
}

/// Build a checked-client factory with automatic redirects disabled.
///
/// Redirects are followed by [`check_receiver`] so every hop can be re-validated
/// and pinned against the SSRF guard.
pub fn build_client(user_agent: &str) -> anyhow::Result<CheckedClient> {
    Ok(CheckedClient {
        user_agent: user_agent.to_string(),
    })
}

impl CheckedClient {
    /// Build a client that resolves `target.url`'s host to the approved
    /// addresses. The URL host itself is left unchanged, so `Host` and TLS SNI
    /// still match the receiver name.
    pub fn pinned(&self, target: &ResolvedReceiverUrl) -> anyhow::Result<reqwest::Client> {
        // `resolve_to_addrs` only overrides the direct resolver. A system proxy
        // would resolve the host itself and bypass the pinned address, so
        // pinned checks always egress directly. A deployment that requires a
        // proxy must treat that proxy as the egress control instead.
        let mut builder = reqwest::Client::builder()
            .user_agent(&self.user_agent)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy();

        if !target.addresses.is_empty() {
            let host = target.url.host_str().context("receiver URL has no host")?;
            builder = builder.resolve_to_addrs(host, &target.addresses);
        }

        builder
            .build()
            .context("building the pinned WebSDR HTTP client")
    }
}

/// Cache outcome for one receiver check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckCacheOutcome {
    NotModified,
    Success {
        etag: Option<String>,
        last_modified: Option<String>,
        content_sha256: String,
    },
    Error,
}

/// A receiver health check plus the `fetch_cache` outcome to record.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckedReceiver {
    pub check: ReceiverCheck,
    pub cache: CheckCacheOutcome,
}

impl CheckedReceiver {
    fn error(check: ReceiverCheck) -> Self {
        Self {
            check,
            cache: CheckCacheOutcome::Error,
        }
    }

    fn with_type(mut self, sdr_type: &str) -> Self {
        self.check = self.check.for_type(sdr_type);
        self
    }
}

/// Check one receiver using the generic `/` marker probe.
///
/// `timeout` bounds the whole check: every redirect hop, DNS resolution, and
/// body read.
pub async fn check_receiver(
    client: &CheckedClient,
    url: &Url,
    timeout: Duration,
    allow_private: bool,
) -> ReceiverCheck {
    check_receiver_for(client, url, "OTHER", timeout, allow_private).await
}

/// Check one receiver, dispatching on `sdr_type`.
///
/// KiwiSDR is probed at `/status`, WebSDR at `/~~status`, and every other
/// receiver falls back to the `/` marker probe. A failed typed probe falls back
/// to `/` so a version-specific status endpoint never marks a working receiver
/// offline by itself.
pub async fn check_receiver_for(
    client: &CheckedClient,
    url: &Url,
    sdr_type: &str,
    timeout: Duration,
    allow_private: bool,
) -> ReceiverCheck {
    check_receiver_for_cached(client, url, sdr_type, timeout, allow_private, None)
        .await
        .check
}

/// Check one receiver with optional conditional validators and report the
/// cache outcome. A `304 Not Modified` means the receiver is online and
/// unchanged; it is never treated as `OFFLINE`.
pub async fn check_receiver_for_cached(
    client: &CheckedClient,
    url: &Url,
    sdr_type: &str,
    timeout: Duration,
    allow_private: bool,
    validators: Option<&fetch_runtime::ConditionalHeaders>,
) -> CheckedReceiver {
    let started = Instant::now();
    match tokio::time::timeout(
        timeout,
        check_receiver_for_inner(client, url, sdr_type, allow_private, validators),
    )
    .await
    {
        Ok(checked) => checked,
        Err(_) => CheckedReceiver::error(ReceiverCheck::offline(
            None,
            Some(elapsed_ms(started)),
            None,
            format!("timed out after {}", display_duration(timeout)),
        )),
    }
}

async fn check_receiver_for_inner(
    client: &CheckedClient,
    url: &Url,
    sdr_type: &str,
    allow_private: bool,
    validators: Option<&fetch_runtime::ConditionalHeaders>,
) -> CheckedReceiver {
    match sdr_type.to_ascii_uppercase().as_str() {
        "KIWISDR" => {
            let status_url = match url.join("status") {
                Ok(url) => url,
                Err(_) => return marker_check(client, url, allow_private, validators).await,
            };
            match fetch_body(client, &status_url, allow_private, validators).await {
                Ok(FetchResult::NotModified { status, latency_ms }) => CheckedReceiver {
                    check: ReceiverCheck::online(status, latency_ms, None).for_type("KIWISDR"),
                    cache: CheckCacheOutcome::NotModified,
                },
                Ok(FetchResult::Body(fetched)) => match parse_kiwi_status(&fetched.body) {
                    Some(status) => {
                        let mut check = if status.online {
                            ReceiverCheck::online(fetched.status, fetched.latency_ms, status.users)
                        } else {
                            ReceiverCheck::offline(
                                Some(fetched.status),
                                Some(fetched.latency_ms),
                                status.users,
                                status
                                    .offline_reason
                                    .unwrap_or_else(|| "KiwiSDR reports offline".to_string()),
                            )
                        };
                        check.users_max = status.users_max;
                        check.ext_api = status.ext_api;
                        check.bands_hz = status.bands_hz;
                        let check = check.for_type("KIWISDR");
                        let cache = if check.status == "ONLINE" {
                            fetched.cache_outcome()
                        } else {
                            CheckCacheOutcome::Error
                        };
                        CheckedReceiver { check, cache }
                    }
                    None => marker_check(client, url, allow_private, validators)
                        .await
                        .with_type("KIWISDR"),
                },
                Err(_) => marker_check(client, url, allow_private, validators)
                    .await
                    .with_type("KIWISDR"),
            }
        }
        "WEBSDR" => {
            let status_url = match url.join("~~status") {
                Ok(url) => url,
                Err(_) => {
                    return marker_check(client, url, allow_private, validators)
                        .await
                        .with_type("WEBSDR");
                }
            };
            match fetch_body(client, &status_url, allow_private, validators).await {
                Ok(FetchResult::NotModified { status, latency_ms }) => CheckedReceiver {
                    check: ReceiverCheck::online(status, latency_ms, None).for_type("WEBSDR"),
                    cache: CheckCacheOutcome::NotModified,
                },
                Ok(FetchResult::Body(fetched)) => match parse_websdr_status(&fetched.body) {
                    Some(status) => {
                        let mut check = if status.online {
                            ReceiverCheck::online(fetched.status, fetched.latency_ms, status.users)
                        } else {
                            ReceiverCheck::offline(
                                Some(fetched.status),
                                Some(fetched.latency_ms),
                                status.users,
                                status
                                    .offline_reason
                                    .unwrap_or_else(|| "WebSDR reports offline".to_string()),
                            )
                        };
                        check.users_max = status.users_max;
                        let check = check.for_type("WEBSDR");
                        let cache = if check.status == "ONLINE" {
                            fetched.cache_outcome()
                        } else {
                            CheckCacheOutcome::Error
                        };
                        CheckedReceiver { check, cache }
                    }
                    None => marker_check(client, url, allow_private, validators)
                        .await
                        .with_type("WEBSDR"),
                },
                Err(_) => marker_check(client, url, allow_private, validators)
                    .await
                    .with_type("WEBSDR"),
            }
        }
        "OPENWEBRX" => marker_check(client, url, allow_private, validators)
            .await
            .with_type("OPENWEBRX"),
        "PHANTOM" => marker_check(client, url, allow_private, validators)
            .await
            .with_type("PHANTOM"),
        _ => marker_check(client, url, allow_private, validators).await,
    }
}

async fn marker_check(
    client: &CheckedClient,
    url: &Url,
    allow_private: bool,
    validators: Option<&fetch_runtime::ConditionalHeaders>,
) -> CheckedReceiver {
    match fetch_body(client, url, allow_private, validators).await {
        Ok(FetchResult::NotModified { status, latency_ms }) => CheckedReceiver {
            check: ReceiverCheck::online(status, latency_ms, None),
            cache: CheckCacheOutcome::NotModified,
        },
        Ok(FetchResult::Body(fetched)) => {
            let users = parse_users(&fetched.body);
            if has_marker(&fetched.body) {
                let check = ReceiverCheck::online(fetched.status, fetched.latency_ms, users);
                let cache = fetched.cache_outcome();
                CheckedReceiver { check, cache }
            } else {
                CheckedReceiver::error(ReceiverCheck::offline(
                    Some(fetched.status),
                    Some(fetched.latency_ms),
                    users,
                    "receiver marker not found",
                ))
            }
        }
        Err(check) => CheckedReceiver::error(check),
    }
}

struct FetchedBody {
    status: i32,
    latency_ms: i32,
    body: String,
    etag: Option<String>,
    last_modified: Option<String>,
    content_sha256: String,
}

impl FetchedBody {
    fn cache_outcome(&self) -> CheckCacheOutcome {
        CheckCacheOutcome::Success {
            etag: self.etag.clone(),
            last_modified: self.last_modified.clone(),
            content_sha256: self.content_sha256.clone(),
        }
    }
}

enum FetchResult {
    NotModified { status: i32, latency_ms: i32 },
    Body(FetchedBody),
}

/// Fetch one receiver URL, following and revalidating redirects manually.
#[allow(clippy::result_large_err)]
async fn fetch_body(
    client: &CheckedClient,
    url: &Url,
    allow_private: bool,
    validators: Option<&fetch_runtime::ConditionalHeaders>,
) -> Result<FetchResult, ReceiverCheck> {
    let mut current = match resolve_receiver_url(url.as_str(), allow_private).await {
        Ok(target) => target,
        Err(error) => {
            return Err(ReceiverCheck::offline(
                None,
                None,
                None,
                format!("invalid receiver URL: {error:#}"),
            ));
        }
    };

    let started = Instant::now();
    let mut redirects = 0_usize;

    loop {
        let request_client = match client.pinned(&current) {
            Ok(request_client) => request_client,
            Err(error) => {
                return Err(ReceiverCheck::offline(
                    None,
                    Some(elapsed_ms(started)),
                    None,
                    format!("building the pinned request failed: {error:#}"),
                ));
            }
        };

        let mut request = request_client.get(current.url.clone());
        if redirects == 0
            && let Some(validators) = validators
        {
            if let Some(etag) = validators.etag.as_deref() {
                request = request.header(IF_NONE_MATCH, etag);
            }
            if let Some(last_modified) = validators.last_modified.as_deref() {
                request = request.header(IF_MODIFIED_SINCE, last_modified);
            }
        }

        let response = match request.send().await {
            Ok(response) => response,
            Err(error) => {
                return Err(ReceiverCheck::offline(
                    None,
                    Some(elapsed_ms(started)),
                    None,
                    format!("request failed: {error}"),
                ));
            }
        };
        let status = response.status();

        if status == reqwest::StatusCode::NOT_MODIFIED {
            return Ok(FetchResult::NotModified {
                status: 304,
                latency_ms: elapsed_ms(started),
            });
        }

        if status.is_redirection() {
            let redirect_status = Some(i32::from(status.as_u16()));

            if redirects >= MAX_REDIRECTS {
                return Err(ReceiverCheck::offline(
                    redirect_status,
                    Some(elapsed_ms(started)),
                    None,
                    format!("too many redirects (max {MAX_REDIRECTS})"),
                ));
            }

            let Some(location) = response.headers().get(LOCATION) else {
                return Err(ReceiverCheck::offline(
                    redirect_status,
                    Some(elapsed_ms(started)),
                    None,
                    format!(
                        "HTTP {} redirect without a Location header",
                        status.as_u16()
                    ),
                ));
            };
            let location = match location.to_str() {
                Ok(location) => location,
                Err(_) => {
                    return Err(ReceiverCheck::offline(
                        redirect_status,
                        Some(elapsed_ms(started)),
                        None,
                        "redirect Location is not valid UTF-8",
                    ));
                }
            };

            let next = match current.url.join(location) {
                Ok(next) => next,
                Err(error) => {
                    return Err(ReceiverCheck::offline(
                        redirect_status,
                        Some(elapsed_ms(started)),
                        None,
                        format!("invalid redirect target: {error}"),
                    ));
                }
            };

            current = match resolve_redirect_target(next.as_str(), allow_private).await {
                Ok(next) => next,
                Err(error) => {
                    return Err(ReceiverCheck::offline(
                        redirect_status,
                        Some(elapsed_ms(started)),
                        None,
                        format!("{error:#}"),
                    ));
                }
            };
            redirects += 1;
            continue;
        }

        let latency_ms = elapsed_ms(started);
        let http_status = i32::from(status.as_u16());
        if !status.is_success() {
            return Err(ReceiverCheck::offline(
                Some(http_status),
                Some(latency_ms),
                None,
                format!("HTTP {}", status.as_u16()),
            ));
        }

        let etag = response
            .headers()
            .get(ETAG)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let last_modified = response
            .headers()
            .get(LAST_MODIFIED)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);

        let body = match read_capped(response).await {
            Ok(body) => body,
            Err(error) => {
                return Err(ReceiverCheck::offline(
                    Some(http_status),
                    Some(latency_ms),
                    None,
                    format!("reading response body failed: {error}"),
                ));
            }
        };
        let content_sha256 = sha256_hex(&body);

        return Ok(FetchResult::Body(FetchedBody {
            status: http_status,
            latency_ms,
            body: String::from_utf8_lossy(&body).into_owned(),
            etag,
            last_modified,
            content_sha256,
        }));
    }
}

async fn read_capped(mut response: reqwest::Response) -> anyhow::Result<Vec<u8>> {
    let mut body = Vec::new();

    while let Some(chunk) = response.chunk().await? {
        let remaining = MAX_BODY_BYTES.saturating_sub(body.len());
        if remaining == 0 {
            break;
        }
        let take = chunk.len().min(remaining);
        body.extend_from_slice(&chunk[..take]);
        if body.len() >= MAX_BODY_BYTES {
            break;
        }
    }

    Ok(body)
}

fn has_marker(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    MARKERS
        .iter()
        .any(|marker| lower.contains(&marker.to_ascii_lowercase()))
}

/// Extract a best-effort user count from a receiver page.
///
/// Common formats are supported: `Users: 3`, `users=3`, `"users": 3`,
/// `users online: 3`, and `3 users`. Anything ambiguous is ignored rather than
/// guessed.
pub fn parse_users(body: &str) -> Option<i32> {
    let lower = body.to_ascii_lowercase();

    for needle in ["users:", "users =", "users=", "\"users\":", "'users':"] {
        if let Some(position) = lower.find(needle)
            && let Some(count) = count_after(&lower[position + needle.len()..])
        {
            return Some(count);
        }
    }

    let mut start = 0;
    while let Some(relative) = lower[start..].find("users") {
        let position = start + relative;
        let after = &lower[position + "users".len()..];
        if let Some(count) = count_after(after) {
            return Some(count);
        }
        if let Some(count) = count_before(&lower[..position]) {
            return Some(count);
        }
        start = position + "users".len();
    }

    None
}

fn count_after(text: &str) -> Option<i32> {
    let mut index = 0;

    while index < text.len() {
        let rest = &text[index..];
        let character = rest.chars().next()?;

        if character.is_ascii_digit() {
            return leading_integer(rest);
        }
        if character.is_whitespace()
            || matches!(
                character,
                ':' | '=' | '"' | '\'' | '>' | '<' | '(' | ')' | '[' | ']' | ',' | '-' | '#'
            )
        {
            index += character.len_utf8();
            continue;
        }

        let mut matched_word = false;
        for word in ["online", "connected", "current", "active", "now"] {
            if rest
                .get(..word.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(word))
            {
                index += word.len();
                matched_word = true;
                break;
            }
        }
        if !matched_word {
            return None;
        }
    }

    None
}

fn count_before(text: &str) -> Option<i32> {
    let trimmed = text.trim_end();
    let mut start = trimmed.len();
    while start > 0 && trimmed.as_bytes()[start - 1].is_ascii_digit() {
        start -= 1;
    }

    if start == trimmed.len() {
        return None;
    }

    leading_integer(&trimmed[start..])
}

fn leading_integer(text: &str) -> Option<i32> {
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse().ok()
}

/// The subset of a KiwiSDR `/status` response the platform stores.
#[derive(Debug, Clone, PartialEq)]
pub struct KiwiStatus {
    pub online: bool,
    pub users: Option<i32>,
    pub users_max: Option<i32>,
    pub ext_api: Option<i16>,
    pub bands_hz: Option<serde_json::Value>,
    pub offline_reason: Option<String>,
}

/// Parse a KiwiSDR `/status` key=value document.
///
/// The response is plain text. `op_email` is deliberately ignored (PII).
pub fn parse_kiwi_status(body: &str) -> Option<KiwiStatus> {
    let mut values = HashMap::new();
    for line in body.lines() {
        let line = line.trim();
        if let Some((key, value)) = line.split_once('=') {
            values.insert(key.trim(), value.trim());
        }
    }
    if !values.contains_key("status") && !values.contains_key("offline") {
        return None;
    }

    let status = values.get("status").copied().unwrap_or("");
    let offline = values.get("offline").copied().unwrap_or("");
    let online = status.eq_ignore_ascii_case("active") && offline.eq_ignore_ascii_case("no");

    let users = values.get("users").and_then(|value| value.parse().ok());
    let users_max = values.get("users_max").and_then(|value| value.parse().ok());
    let ext_api = values
        .get("ext_api")
        .and_then(|value| value.parse::<i16>().ok());
    let bands_hz = values.get("bands").and_then(|value| parse_bands(value));

    Some(KiwiStatus {
        online,
        users,
        users_max,
        ext_api,
        bands_hz,
        offline_reason: (!online).then(|| {
            if status.is_empty() {
                "KiwiSDR status is not active".to_string()
            } else {
                format!("KiwiSDR status={status} offline={offline}")
            }
        }),
    })
}

/// Parse `bands=0-30000000` (or comma-separated ranges) into JSON ranges.
pub fn parse_bands(value: &str) -> Option<serde_json::Value> {
    let mut ranges = Vec::new();
    for part in value.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (low, high) = part.split_once('-')?;
        let low: i64 = low.trim().parse().ok()?;
        let high: i64 = high.trim().parse().ok()?;
        if low < 0 || high < low {
            return None;
        }
        ranges.push(serde_json::json!([low, high]));
    }
    (!ranges.is_empty()).then_some(serde_json::Value::Array(ranges))
}

/// The subset of a WebSDR `~~status` response the platform stores.
#[derive(Debug, Clone, PartialEq)]
pub struct WebSdrStatus {
    pub online: bool,
    pub users: Option<i32>,
    pub users_max: Option<i32>,
    pub offline_reason: Option<String>,
}

/// Parse a WebSDR `~~status` response.
///
/// Older receivers answer `ok`; newer ones send a small table whose header
/// includes a `users` column. A body that is neither is not a status document.
pub fn parse_websdr_status(body: &str) -> Option<WebSdrStatus> {
    let trimmed = body.trim();
    if trimmed.eq_ignore_ascii_case("ok") {
        return Some(WebSdrStatus {
            online: true,
            users: None,
            users_max: None,
            offline_reason: None,
        });
    }

    let mut max_users = false;
    let mut users_max = None;
    let mut users_index = None;
    let mut users = 0_i32;
    let mut saw_users = false;

    for line in trimmed.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("maxusers=") {
            max_users = true;
        }
        let tokens: Vec<&str> = line.split_whitespace().collect();
        for token in &tokens {
            if let Some(value) = token.strip_prefix("maxusers=")
                && let Ok(value) = value.parse::<i32>()
            {
                users_max = Some(value);
            }
        }
        if users_index.is_none() {
            users_index = tokens.iter().position(|token| *token == "users");
            if users_index.is_some() {
                continue;
            }
        }
        if let Some(index) = users_index
            && let Some(token) = tokens.get(index)
            && let Ok(value) = token.parse::<i32>()
        {
            users = users.saturating_add(value);
            saw_users = true;
        }
    }

    if max_users || users_index.is_some() {
        return Some(WebSdrStatus {
            online: true,
            users: saw_users.then_some(users),
            users_max,
            offline_reason: None,
        });
    }

    None
}

fn elapsed_ms(started: Instant) -> i32 {
    i32::try_from(started.elapsed().as_millis()).unwrap_or(i32::MAX)
}

fn display_duration(duration: Duration) -> String {
    if duration.as_secs() >= 1 {
        format!("{}s", duration.as_secs())
    } else {
        format!("{}ms", duration.as_millis())
    }
}

/// Check every active receiver and record the results.
///
/// At most [`MAX_CONCURRENT_CHECKS`] checks run in parallel. The database update
/// and the `web_sdr_checks` history row for each receiver are written in one
/// transaction by [`crate::db::record_web_sdr_check`].
pub async fn run_once(ctx: &WorkerContext) -> anyhow::Result<RunStats> {
    let targets = db::active_web_sdr_targets(&ctx.pool).await?;
    if targets.is_empty() {
        return Ok(RunStats::default());
    }

    let now = Utc::now();
    // One source-level reservation gates the whole fan-out run. The shared
    // fetch_budget row is per source, not per receiver; per-receiver backoff is
    // tracked in each `websdr:{receiver_id}` fetch_cache row below.
    let budget = fetch_runtime::reserve_budget(&ctx.pool, SOURCE_KEY, now).await?;
    if !budget.allowed {
        tracing::info!(
            next_allowed_at = ?budget.next_allowed_at,
            "WebSDR budget exhausted; skipping receiver checks"
        );
        return Ok(RunStats::default());
    }

    let client = build_client(&ctx.config.user_agent)?;
    let timeout = ctx.config.web_sdr_timeout;
    let allow_private = ctx.config.websdr_allow_private;

    let mut targets = targets.into_iter();
    let mut checks = JoinSet::new();
    let mut in_flight: HashMap<Id, db::WebSdrTarget> = HashMap::new();
    for _ in 0..MAX_CONCURRENT_CHECKS {
        let Some(prepared) = next_prepared(&ctx.pool, &mut targets, now).await? else {
            break;
        };
        spawn_check(
            &mut checks,
            &mut in_flight,
            prepared,
            client.clone(),
            timeout,
            allow_private,
        );
    }

    let mut seen = 0_i64;
    let mut changed = 0_i64;

    while let Some(joined) = checks.join_next_with_id().await {
        match joined {
            Ok((id, checked)) => {
                if let Some(target) = in_flight.remove(&id) {
                    record_cache_outcome(&ctx.pool, &target, &checked, now).await;
                    record_check(&ctx.pool, &target, &checked.check, &mut seen, &mut changed).await;
                } else {
                    tracing::warn!("a WebSDR check completed without receiver metadata");
                }
            }
            Err(error) => {
                if let Some(target) = in_flight.remove(&error.id()) {
                    tracing::warn!(receiver = %target.name, %error, "WebSDR check task failed");

                    let check = ReceiverCheck::offline(
                        None,
                        None,
                        None,
                        format!("check task failed: {error}"),
                    );
                    let checked = CheckedReceiver::error(check);
                    record_cache_outcome(&ctx.pool, &target, &checked, now).await;
                    record_check(&ctx.pool, &target, &checked.check, &mut seen, &mut changed).await;
                } else {
                    tracing::warn!(%error, "a WebSDR check task failed without receiver metadata");
                }
            }
        }

        if let Some(prepared) = next_prepared(&ctx.pool, &mut targets, now).await? {
            spawn_check(
                &mut checks,
                &mut in_flight,
                prepared,
                client.clone(),
                timeout,
                allow_private,
            );
        }
    }

    Ok(RunStats { seen, changed })
}

struct PreparedTarget {
    target: db::WebSdrTarget,
    validators: fetch_runtime::ConditionalHeaders,
}

/// Load conditional validators and skip a receiver that is still inside its
/// per-receiver error backoff window.
async fn next_prepared(
    pool: &PgPool,
    targets: &mut impl Iterator<Item = db::WebSdrTarget>,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<PreparedTarget>> {
    for target in targets {
        let key = request_key(target.id);
        let next_allowed_at: Option<Option<DateTime<Utc>>> = sqlx::query_scalar(
            "SELECT next_allowed_at FROM fetch_cache
             WHERE source_key = $1 AND request_key = $2",
        )
        .bind(SOURCE_KEY)
        .bind(&key)
        .fetch_optional(pool)
        .await?;
        if let Some(Some(next)) = next_allowed_at
            && next > now
        {
            tracing::info!(
                receiver = %target.name,
                next_allowed_at = ?next,
                "WebSDR receiver is backing off; skipping check"
            );
            continue;
        }
        let validators = fetch_runtime::conditional_headers(pool, SOURCE_KEY, &key).await?;
        return Ok(Some(PreparedTarget { target, validators }));
    }
    Ok(None)
}

async fn record_cache_outcome(
    pool: &PgPool,
    target: &db::WebSdrTarget,
    checked: &CheckedReceiver,
    now: DateTime<Utc>,
) {
    let key = request_key(target.id);
    let result = match &checked.cache {
        CheckCacheOutcome::NotModified => {
            fetch_runtime::record_not_modified(pool, SOURCE_KEY, &key, now).await
        }
        CheckCacheOutcome::Success {
            etag,
            last_modified,
            content_sha256,
        } => {
            fetch_runtime::record_success(
                pool,
                SOURCE_KEY,
                &key,
                now,
                etag.as_deref(),
                last_modified.as_deref(),
                content_sha256,
            )
            .await
        }
        CheckCacheOutcome::Error => {
            let message = checked
                .check
                .error
                .as_deref()
                .unwrap_or("WebSDR check failed");
            let message = crate::redact::short_error(&anyhow::anyhow!("{message}"));
            let next = next_allowed_at(now, None, DEFAULT_ERROR_BACKOFF_SECS);
            let result = fetch_runtime::record_error(
                pool,
                SOURCE_KEY,
                &key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(next),
            )
            .await;
            if result.is_ok() {
                // `record_error` also advances the shared fetch_budget
                // next_allowed_at; restore the normal reservation window so a
                // single receiver's backoff does not pause healthy receivers.
                if let Err(error) = sqlx::query(
                    "UPDATE fetch_budget
                     SET next_allowed_at = CASE
                         WHEN last_request_at IS NULL THEN NULL
                         ELSE last_request_at
                              + make_interval(secs => min_interval_secs)
                     END
                     WHERE source_key = $1",
                )
                .bind(SOURCE_KEY)
                .execute(pool)
                .await
                {
                    tracing::warn!(
                        receiver = %target.name,
                        %error,
                        "could not restore the WebSDR source budget window"
                    );
                }
            }
            result
        }
    };
    if let Err(error) = result {
        tracing::warn!(
            receiver = %target.name,
            %error,
            "could not record the WebSDR fetch cache outcome; continuing"
        );
    }
}

async fn record_check(
    pool: &PgPool,
    target: &db::WebSdrTarget,
    check: &ReceiverCheck,
    seen: &mut i64,
    changed: &mut i64,
) {
    match db::record_web_sdr_check(pool, target.id, check).await {
        Ok(true) => {
            *seen += 1;
            if target.status != check.status {
                *changed += 1;
            }
        }
        Ok(false) => {
            tracing::debug!(
                receiver = %target.name,
                "the WebSDR receiver disappeared before its check was recorded"
            );
        }
        Err(error) => {
            tracing::warn!(
                receiver = %target.name,
                %error,
                "could not record the WebSDR check; continuing"
            );
        }
    }
}

fn spawn_check(
    checks: &mut JoinSet<CheckedReceiver>,
    in_flight: &mut HashMap<Id, db::WebSdrTarget>,
    prepared: PreparedTarget,
    client: CheckedClient,
    timeout: Duration,
    allow_private: bool,
) {
    let target = prepared.target;
    let validators = prepared.validators;
    let url = target.url.clone();
    let sdr_type = target.sdr_type.clone();
    let handle = checks.spawn(async move {
        match validate_receiver_url_syntax(&url, allow_private) {
            Ok(url) => {
                check_receiver_for_cached(
                    &client,
                    &url,
                    &sdr_type,
                    timeout,
                    allow_private,
                    Some(&validators),
                )
                .await
            }
            Err(error) => CheckedReceiver::error(
                ReceiverCheck::offline(
                    None,
                    None,
                    None,
                    format!("invalid receiver URL: {error:#}"),
                )
                .for_type(&sdr_type),
            ),
        }
    });
    in_flight.insert(handle.id(), target);
}

/// One receiver row parsed from the seed CSV.
#[derive(Debug, Clone, PartialEq)]
pub struct SeedReceiver {
    pub name: String,
    pub url: String,
    pub location: Option<GeoPoint>,
    pub location_name: Option<String>,
    pub bands: Option<String>,
}

/// Parse a `name,url,lat,lon,location_name,bands` CSV.
///
/// Only `name` and `url` are required; `lat`/`lon` must be supplied together
/// and must be finite and in range. URLs are validated later, before any write.
pub fn parse_seed_csv(content: &str) -> anyhow::Result<Vec<SeedReceiver>> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .flexible(true)
        .from_reader(content.as_bytes());

    let headers = reader
        .headers()
        .context("reading the WebSDR CSV header")?
        .clone();

    let column = |name: &str| {
        headers
            .iter()
            .position(|header| header.eq_ignore_ascii_case(name))
    };
    let name_column = column("name").context("the WebSDR CSV is missing the `name` column")?;
    let url_column = column("url").context("the WebSDR CSV is missing the `url` column")?;
    let lat_column = column("lat");
    let lon_column = column("lon");
    let location_name_column = column("location_name");
    let bands_column = column("bands");

    let mut rows = Vec::new();

    for record in reader.records() {
        let record = record.context("reading a WebSDR CSV row")?;
        let line = record.position().map_or(0, csv::Position::line);

        let field = |column: Option<usize>| {
            column
                .and_then(|column| record.get(column))
                .map(str::trim)
                .filter(|value| !value.is_empty())
        };

        let name = field(Some(name_column))
            .with_context(|| format!("line {line}: the `name` field is required"))?;
        let url = field(Some(url_column))
            .with_context(|| format!("line {line}: the `url` field is required"))?;
        let location = parse_coordinates(field(lat_column), field(lon_column), line)?;

        rows.push(SeedReceiver {
            name: name.to_string(),
            url: url.to_string(),
            location,
            location_name: field(location_name_column).map(str::to_string),
            bands: field(bands_column).map(str::to_string),
        });
    }

    Ok(rows)
}

fn parse_coordinates(
    latitude: Option<&str>,
    longitude: Option<&str>,
    line: u64,
) -> anyhow::Result<Option<GeoPoint>> {
    match (latitude, longitude) {
        (None, None) => Ok(None),
        (Some(latitude), Some(longitude)) => {
            let latitude: f64 = latitude
                .parse()
                .with_context(|| format!("line {line}: invalid latitude {latitude:?}"))?;
            let longitude: f64 = longitude
                .parse()
                .with_context(|| format!("line {line}: invalid longitude {longitude:?}"))?;

            if !latitude.is_finite() || !(-90.0..=90.0).contains(&latitude) {
                bail!("line {line}: latitude {latitude} is out of range");
            }
            if !longitude.is_finite() || !(-180.0..=180.0).contains(&longitude) {
                bail!("line {line}: longitude {longitude} is out of range");
            }

            Ok(Some(GeoPoint {
                lat: latitude,
                lon: longitude,
            }))
        }
        _ => bail!("line {line}: `lat` and `lon` must be supplied together"),
    }
}

/// Seed receivers from a CSV, rejecting private/loopback URLs.
pub async fn seed_websdr(pool: &sqlx::PgPool, csv_path: &Path) -> anyhow::Result<RunStats> {
    seed_websdr_with_options(pool, csv_path, false).await
}

/// Seed receivers, optionally allowing private/loopback URLs for development.
///
/// The seed is idempotent by normalized URL. Repeated CSV rows with the same
/// URL are collapsed to the first occurrence, so `seen` and `changed` do not
/// depend on accidental duplicates. Existing rows keep their status, user count,
/// and `is_active` flag; only the curated fields are refreshed.
pub async fn seed_websdr_with_options(
    pool: &sqlx::PgPool,
    csv_path: &Path,
    allow_private: bool,
) -> anyhow::Result<RunStats> {
    let content = std::fs::read_to_string(csv_path)
        .with_context(|| format!("reading the WebSDR CSV {}", csv_path.display()))?;
    let rows = parse_seed_csv(&content)?;

    // Validate every URL before writing anything so a bad row cannot leave a
    // half-seeded list behind.
    let mut validated = Vec::with_capacity(rows.len());
    let mut seen_urls = HashSet::new();
    for row in rows {
        let url = validate_receiver_url(&row.url, allow_private)
            .await
            .with_context(|| format!("validating the receiver URL {:?}", row.url))?;
        if !seen_urls.insert(url.to_string()) {
            tracing::warn!(url = %url, "ignoring a duplicate WebSDR URL in the seed CSV");
            continue;
        }
        validated.push((row, url));
    }

    let mut changed = 0_i64;
    for (row, url) in &validated {
        let draft = WebSdrReceiverDraft {
            name: row.name.clone(),
            url: url.to_string(),
            location: row.location,
            location_name: row.location_name.clone(),
            bands: row.bands.clone(),
        };
        if db::upsert_web_sdr_receiver(pool, &draft).await? {
            changed += 1;
        }
    }

    Ok(RunStats {
        seen: i64::try_from(validated.len()).unwrap_or(i64::MAX),
        changed,
    })
}

#[derive(Debug, Deserialize)]
struct KiwiDirectory {
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    receivers: Vec<KiwiReceiver>,
}

#[derive(Debug, Deserialize)]
struct KiwiReceiver {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    offline: bool,
    #[serde(default)]
    flagged: bool,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    gps: Option<Vec<f64>>,
    #[serde(default)]
    grid: Option<String>,
    #[serde(default)]
    bands: Option<Vec<i64>>,
    #[serde(default)]
    users_max: Option<i32>,
    #[serde(default)]
    ext_api: Option<i16>,
    #[serde(default)]
    loc: Option<String>,
}

/// Parse an approved KiwiSDR directory snapshot.
///
/// The file is an operator-supplied, permissioned mirror. This function never
/// fetches a URL: it filters the supplied rows to the configured bbox and
/// rejects flagged/offline/missing-position entries.
pub fn parse_kiwi_directory(
    content: &str,
    bbox: crate::config::Bbox,
) -> anyhow::Result<Vec<WebSdrImportDraft>> {
    let directory: KiwiDirectory =
        serde_json::from_str(content).context("parsing the curated KiwiSDR directory")?;

    let source_url = directory
        .source
        .clone()
        .unwrap_or_else(|| "kiwi.json".to_string());
    let mut drafts = Vec::new();

    for receiver in directory.receivers {
        if receiver.flagged || receiver.offline {
            continue;
        }
        if !receiver
            .status
            .as_deref()
            .is_some_and(|status| status.eq_ignore_ascii_case("active"))
        {
            continue;
        }
        let Some(id) = receiver
            .id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        let Some(raw_url) = receiver
            .url
            .as_deref()
            .map(str::trim)
            .filter(|url| !url.is_empty())
        else {
            continue;
        };
        if validate_receiver_url_syntax(raw_url, false).is_err() {
            continue;
        }
        let Some(gps) = receiver.gps.filter(|gps| gps.len() >= 2) else {
            continue;
        };
        let (lat, lon) = (gps[0], gps[1]);
        if !lat.is_finite()
            || !lon.is_finite()
            || !(-90.0..=90.0).contains(&lat)
            || !(-180.0..=180.0).contains(&lon)
            || !bbox.contains(lon, lat)
        {
            continue;
        }

        let bands_hz = receiver.bands.as_ref().and_then(|bands| {
            (bands.len() >= 2).then(|| serde_json::json!([[bands[0], bands[1]]]))
        });
        let bands_label = receiver.bands.as_ref().map(|bands| {
            if bands.len() >= 2 {
                format!("{}-{}", bands[0], bands[1])
            } else {
                bands
                    .iter()
                    .map(i64::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            }
        });

        drafts.push(WebSdrImportDraft {
            external_id: id.to_string(),
            name: receiver
                .name
                .clone()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| raw_url.to_string()),
            url: raw_url.to_string(),
            location: Some(GeoPoint { lat, lon }),
            location_name: receiver.loc.clone().or_else(|| receiver.grid.clone()),
            bands: bands_label,
            bands_hz,
            users_max: receiver.users_max,
            ext_api: receiver.ext_api,
            grid_locator: receiver.grid.clone(),
            source_url: Some(source_url.clone()),
            license: Some(
                "KiwiSDR directory reuse requires permission; receiver operator data".to_string(),
            ),
            attribution: Some("KiwiSDR / receiver operator".to_string()),
            confidence: "MEDIUM",
            is_flagged: false,
        });
    }

    Ok(drafts)
}

/// Import an approved KiwiSDR snapshot into `web_sdr_receivers`.
///
/// New rows are staged inactive; existing rows keep `is_active`, `notes`,
/// `created_by`, and the health/status columns. The command never deletes a
/// row that is absent from the snapshot.
pub async fn import_kiwi_directory(
    pool: &sqlx::PgPool,
    path: &Path,
    bbox: crate::config::Bbox,
) -> anyhow::Result<RunStats> {
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("reading the KiwiSDR directory {}", path.display()))?;
    let drafts = parse_kiwi_directory(&content, bbox)?;

    let mut changed = 0_i64;
    for draft in &drafts {
        if db::upsert_imported_web_sdr(pool, draft).await? {
            changed += 1;
        }
    }

    Ok(RunStats {
        seen: i64::try_from(drafts.len()).unwrap_or(i64::MAX),
        changed,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::{Shutdown, TcpListener};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;

    use sqlx::PgPool;
    use uuid::Uuid;

    use crate::config::Config;

    use super::*;

    struct MockResponse {
        status: &'static str,
        headers: Vec<(&'static str, String)>,
        body: Vec<u8>,
        delay: Duration,
    }

    impl MockResponse {
        fn new(status: &'static str, body: impl Into<Vec<u8>>) -> Self {
            Self {
                status,
                headers: Vec::new(),
                body: body.into(),
                delay: Duration::ZERO,
            }
        }

        fn header(mut self, name: &'static str, value: impl Into<String>) -> Self {
            self.headers.push((name, value.into()));
            self
        }

        fn delay(mut self, delay: Duration) -> Self {
            self.delay = delay;
            self
        }
    }

    /// Serve `max_requests` HTTP/1.1 requests on a loopback port.
    fn spawn_server(routes: Vec<(&'static str, MockResponse)>, max_requests: usize) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let address = listener.local_addr().expect("mock server address");
        let routes: HashMap<&'static str, MockResponse> = routes.into_iter().collect();

        thread::spawn(move || {
            for _ in 0..max_requests {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };

                let mut request = [0_u8; 4096];
                let read = stream.read(&mut request).unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..read]);
                let path = request
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");

                let Some(response) = routes.get(path) else {
                    let _ = stream.write_all(
                        b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\
                          Connection: close\r\n\r\n",
                    );
                    continue;
                };

                if !response.delay.is_zero() {
                    thread::sleep(response.delay);
                }

                let mut head = format!(
                    "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                    response.status,
                    response.body.len()
                );
                for (name, value) in &response.headers {
                    head.push_str(&format!("{name}: {value}\r\n"));
                }
                head.push_str("\r\n");

                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&response.body);
                let _ = stream.flush();
                let _ = stream.shutdown(Shutdown::Both);
            }
        });

        format!("http://{address}")
    }

    /// Serve up to `max_requests` requests concurrently and report the peak
    /// number of requests being handled at once.
    fn spawn_concurrent_server(
        routes: Vec<(&'static str, MockResponse)>,
        max_requests: usize,
    ) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let address = listener.local_addr().expect("mock server address");
        let routes: Arc<HashMap<&'static str, MockResponse>> =
            Arc::new(routes.into_iter().collect());
        let current = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let peak_result = Arc::clone(&peak);

        thread::spawn(move || {
            for _ in 0..max_requests {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let routes = Arc::clone(&routes);
                let current = Arc::clone(&current);
                let peak = Arc::clone(&peak);

                thread::spawn(move || {
                    let active = current.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(active, Ordering::SeqCst);

                    let mut request = [0_u8; 4096];
                    let read = stream.read(&mut request).unwrap_or(0);
                    let request = String::from_utf8_lossy(&request[..read]);
                    let path = request
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("/");

                    if let Some(response) = routes.get(path) {
                        if !response.delay.is_zero() {
                            thread::sleep(response.delay);
                        }

                        let mut head = format!(
                            "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                            response.status,
                            response.body.len()
                        );
                        for (name, value) in &response.headers {
                            head.push_str(&format!("{name}: {value}\r\n"));
                        }
                        head.push_str("\r\n");

                        let _ = stream.write_all(head.as_bytes());
                        let _ = stream.write_all(&response.body);
                        let _ = stream.flush();
                    }

                    let _ = stream.shutdown(Shutdown::Both);
                    current.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });

        (format!("http://{address}"), peak_result)
    }

    fn test_client() -> CheckedClient {
        build_client("live-workers-test/0.1").expect("test client")
    }

    fn test_context(pool: &PgPool, timeout: Duration) -> WorkerContext {
        let config = Arc::new(
            Config::from_lookup(|key| match key {
                "LIVE_WEBSDR_TIMEOUT_SECS" => Some(timeout.as_secs().max(1).to_string()),
                "WEBSDR_ALLOW_PRIVATE" => Some("true".to_string()),
                _ => None,
            })
            .expect("config"),
        );
        WorkerContext::new(pool.clone(), config).expect("context")
    }

    async fn check_raw(
        client: &CheckedClient,
        raw: &str,
        allow_private: bool,
        timeout: Duration,
    ) -> ReceiverCheck {
        let url = validate_receiver_url_syntax(raw, allow_private).expect("test URL");
        check_receiver(client, &url, timeout, allow_private).await
    }

    async fn check_raw_for(
        client: &CheckedClient,
        raw: &str,
        sdr_type: &str,
        allow_private: bool,
        timeout: Duration,
    ) -> ReceiverCheck {
        let url = validate_receiver_url_syntax(raw, allow_private).expect("test URL");
        check_receiver_for(client, &url, sdr_type, timeout, allow_private).await
    }

    #[tokio::test]
    async fn pinned_client_reaches_a_host_without_dns() {
        let base = spawn_server(vec![("/websdr", MockResponse::new("200 OK", "WebSDR"))], 1);
        let address: std::net::SocketAddr = base
            .strip_prefix("http://")
            .expect("http base")
            .parse()
            .expect("mock server address");
        let url = Url::parse(&format!("http://pinned.invalid:{}/websdr", address.port()))
            .expect("pinned URL");
        let target = crate::url_guard::ResolvedReceiverUrl {
            url: url.clone(),
            addresses: vec![address],
        };
        let pinned = test_client().pinned(&target).expect("pinned client");
        let response = pinned.get(url).send().await.expect("pinned request");
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        assert_eq!(response.url().host_str(), Some("pinned.invalid"));
    }

    #[tokio::test]
    async fn websdr_checker_detects_markers_and_offline() {
        let base = spawn_server(
            vec![
                (
                    "/websdr",
                    MockResponse::new("200 OK", "<title>WebSDR</title><span>Users: 4</span>"),
                ),
                ("/kiwisdr", MockResponse::new("200 OK", "KiwiSDR")),
                ("/openwebrx", MockResponse::new("200 OK", "OpenWebRX")),
                ("/phantomsdr", MockResponse::new("200 OK", "PhantomSDR")),
                (
                    "/plain",
                    MockResponse::new("200 OK", "<html>nothing here</html>"),
                ),
                (
                    "/non-ascii",
                    MockResponse::new("200 OK", "WebSDR users éééé \u{fffd}\u{fffd}"),
                ),
                (
                    "/error",
                    MockResponse::new("503 Service Unavailable", "down"),
                ),
                ("/not-modified", MockResponse::new("304 Not Modified", "")),
            ],
            9,
        );
        let client = test_client();

        for path in ["/websdr", "/kiwisdr", "/openwebrx", "/phantomsdr"] {
            let check = check_raw(
                &client,
                &format!("{base}{path}"),
                true,
                Duration::from_secs(2),
            )
            .await;
            assert_eq!(check.status, "ONLINE", "{path}: {check:?}");
            assert_eq!(check.http_status, Some(200), "{path}");
            assert!(check.latency_ms.is_some(), "{path}");
            assert!(check.error.is_none(), "{path}: {check:?}");
        }

        let websdr = check_raw(
            &client,
            &format!("{base}/websdr"),
            true,
            Duration::from_secs(2),
        )
        .await;
        assert_eq!(websdr.users, Some(4));

        let non_ascii = check_raw(
            &client,
            &format!("{base}/non-ascii"),
            true,
            Duration::from_secs(2),
        )
        .await;
        assert_eq!(non_ascii.status, "ONLINE", "{non_ascii:?}");
        assert_eq!(non_ascii.users, None, "{non_ascii:?}");
        assert!(non_ascii.error.is_none(), "{non_ascii:?}");

        let plain = check_raw(
            &client,
            &format!("{base}/plain"),
            true,
            Duration::from_secs(2),
        )
        .await;
        assert_eq!(plain.status, "OFFLINE");
        assert_eq!(plain.http_status, Some(200));
        assert!(
            plain
                .error
                .as_deref()
                .unwrap_or_default()
                .contains("marker"),
            "{plain:?}"
        );

        let error = check_raw(
            &client,
            &format!("{base}/error"),
            true,
            Duration::from_secs(2),
        )
        .await;
        assert_eq!(error.status, "OFFLINE");
        assert_eq!(error.http_status, Some(503));
        assert!(
            error.error.as_deref().unwrap_or_default().contains("503"),
            "{error:?}"
        );

        let not_modified = check_raw(
            &client,
            &format!("{base}/not-modified"),
            true,
            Duration::from_secs(2),
        )
        .await;
        // A 304 means the receiver is reachable and unchanged; it must never
        // mark a live receiver OFFLINE.
        assert_eq!(not_modified.status, "ONLINE", "{not_modified:?}");
        assert_eq!(not_modified.http_status, Some(304));
        assert!(not_modified.error.is_none(), "{not_modified:?}");
    }

    #[tokio::test]
    async fn websdr_checker_times_out() {
        let base = spawn_server(
            vec![(
                "/slow",
                MockResponse::new("200 OK", "WebSDR").delay(Duration::from_secs(2)),
            )],
            1,
        );

        let check = check_raw(
            &test_client(),
            &format!("{base}/slow"),
            true,
            Duration::from_millis(100),
        )
        .await;

        assert_eq!(check.status, "OFFLINE");
        assert_eq!(check.http_status, None);
        assert!(
            check
                .error
                .as_deref()
                .unwrap_or_default()
                .contains("timed out"),
            "{check:?}"
        );
    }

    #[tokio::test]
    async fn websdr_checker_follows_redirects_and_revalidates_every_hop() {
        let base = spawn_server(
            vec![
                (
                    "/start",
                    MockResponse::new("302 Found", "").header("Location", "/sdr"),
                ),
                ("/sdr", MockResponse::new("200 OK", "OpenWebRX")),
                (
                    "/bad-scheme",
                    MockResponse::new("302 Found", "").header("Location", "file:///etc/passwd"),
                ),
                (
                    "/loop",
                    MockResponse::new("302 Found", "").header("Location", "/loop"),
                ),
            ],
            2 + 1 + 4,
        );
        let client = test_client();

        let followed = check_raw(
            &client,
            &format!("{base}/start"),
            true,
            Duration::from_secs(2),
        )
        .await;
        assert_eq!(followed.status, "ONLINE", "{followed:?}");
        assert_eq!(followed.http_status, Some(200));

        let blocked = check_raw(
            &client,
            &format!("{base}/bad-scheme"),
            true,
            Duration::from_secs(2),
        )
        .await;
        assert_eq!(blocked.status, "OFFLINE");
        assert_eq!(blocked.http_status, Some(302));
        assert!(
            blocked
                .error
                .as_deref()
                .unwrap_or_default()
                .contains("redirect target"),
            "{blocked:?}"
        );

        let looped = check_raw(
            &client,
            &format!("{base}/loop"),
            true,
            Duration::from_secs(2),
        )
        .await;
        assert_eq!(looped.status, "OFFLINE");
        assert_eq!(looped.http_status, Some(302));
        assert!(
            looped
                .error
                .as_deref()
                .unwrap_or_default()
                .contains("too many redirects"),
            "{looped:?}"
        );
    }

    #[tokio::test]
    async fn websdr_checker_caps_the_body() {
        let mut body = vec![b'x'; MAX_BODY_BYTES];
        body.extend_from_slice(b"WebSDR");
        let base = spawn_server(vec![("/huge", MockResponse::new("200 OK", body))], 1);

        let check = check_raw(
            &test_client(),
            &format!("{base}/huge"),
            true,
            Duration::from_secs(5),
        )
        .await;

        assert_eq!(check.status, "OFFLINE", "{check:?}");
        assert!(
            check
                .error
                .as_deref()
                .unwrap_or_default()
                .contains("marker"),
            "{check:?}"
        );
    }

    #[tokio::test]
    async fn websdr_checker_reports_blocked_urls_without_requesting_them() {
        let url = Url::parse("http://127.0.0.1:9/").expect("URL");
        let check = check_receiver(&test_client(), &url, Duration::from_secs(1), false).await;

        assert_eq!(check.status, "OFFLINE");
        assert_eq!(check.http_status, None);
        assert!(
            check
                .error
                .as_deref()
                .unwrap_or_default()
                .contains("not allowed"),
            "{check:?}"
        );
    }

    #[test]
    fn parse_users_handles_common_receiver_pages() {
        assert_eq!(parse_users("Users: 5"), Some(5));
        assert_eq!(parse_users("3 users online"), Some(3));
        assert_eq!(parse_users("users online: 7"), Some(7));
        assert_eq!(parse_users(r#""users": 12"#), Some(12));
        assert_eq!(parse_users("users = 0"), Some(0));
        assert_eq!(parse_users("no users here"), None);
        assert_eq!(parse_users("Users online since 2010"), None);
        assert_eq!(parse_users("users éééé"), None);
        assert_eq!(parse_users("users \u{fffd}\u{fffd}\u{fffd}\u{fffd}"), None);
        assert_eq!(parse_users(""), None);
    }

    #[test]
    fn parse_seed_csv_reads_documented_columns() {
        let content = "\
name,url,lat,lon,location_name,bands
Local SDR,http://127.0.0.1:8073/,52.2297,21.0122,Warsaw,80m/40m
No location,https://example.com/sdr,,,,
";
        let rows = parse_seed_csv(content).expect("parse seed CSV");

        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0],
            SeedReceiver {
                name: "Local SDR".to_string(),
                url: "http://127.0.0.1:8073/".to_string(),
                location: Some(GeoPoint {
                    lat: 52.2297,
                    lon: 21.0122,
                }),
                location_name: Some("Warsaw".to_string()),
                bands: Some("80m/40m".to_string()),
            }
        );
        assert_eq!(rows[1].location, None);
        assert_eq!(rows[1].location_name, None);
        assert_eq!(rows[1].bands, None);
    }

    #[test]
    fn parse_seed_csv_accepts_any_column_order() {
        let rows = parse_seed_csv("\u{feff}url,bands,name\nhttps://example.com/sdr,40m,Test\n")
            .expect("parse seed CSV");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "Test");
        assert_eq!(rows[0].bands.as_deref(), Some("40m"));
    }

    #[test]
    fn parse_seed_csv_rejects_invalid_rows() {
        for (content, expected) in [
            ("url,lat\nhttps://example.com/sdr,52.0\n", "`name`"),
            ("name,lat\nTest,52.0\n", "`url`"),
            ("name,url\n,https://example.com/sdr\n", "`name` field"),
            (
                "name,url,lat,lon\nTest,https://example.com/sdr,91,21\n",
                "latitude",
            ),
            (
                "name,url,lat,lon\nTest,https://example.com/sdr,52,181\n",
                "longitude",
            ),
            (
                "name,url,lat,lon\nTest,https://example.com/sdr,52\n",
                "together",
            ),
            (
                "name,url,lat,lon\nTest,https://example.com/sdr,abc,21\n",
                "latitude",
            ),
        ] {
            let error = parse_seed_csv(content).expect_err("invalid row must be rejected");
            assert!(
                error.to_string().contains(expected),
                "{content:?} produced an unrelated error: {error}"
            );
        }
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn seed_websdr_upserts_by_url_idempotently(pool: PgPool) {
        let path = std::env::temp_dir().join(format!("websdr-seed-{}.csv", Uuid::new_v4()));
        std::fs::write(
            &path,
            "name,url,lat,lon,location_name,bands\n\
             Local SDR,http://127.0.0.1:8073/,52.2297,21.0122,Warsaw,80m/40m\n",
        )
        .expect("write seed CSV");

        let stats = seed_websdr_with_options(&pool, &path, true)
            .await
            .expect("first seed");
        assert_eq!(
            stats,
            RunStats {
                seen: 1,
                changed: 1
            }
        );

        let stats = seed_websdr_with_options(&pool, &path, true)
            .await
            .expect("idempotent seed");
        assert_eq!(
            stats,
            RunStats {
                seen: 1,
                changed: 0
            }
        );

        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM web_sdr_receivers")
            .fetch_one(&pool)
            .await
            .expect("receiver count");
        assert_eq!(count, 1, "the seed must upsert by URL");

        // Changing a curated field updates the existing row, not a new one.
        std::fs::write(
            &path,
            "name,url,lat,lon,location_name,bands\n\
             Renamed SDR,http://127.0.0.1:8073/,52.2297,21.0122,Warsaw,40m\n",
        )
        .expect("rewrite seed CSV");

        let stats = seed_websdr_with_options(&pool, &path, true)
            .await
            .expect("updated seed");
        assert_eq!(
            stats,
            RunStats {
                seen: 1,
                changed: 1
            }
        );

        let row: (String, Option<String>) = sqlx::query_as(
            "SELECT name, bands FROM web_sdr_receivers \
             WHERE url = 'http://127.0.0.1:8073/'",
        )
        .fetch_one(&pool)
        .await
        .expect("seeded receiver");
        assert_eq!(row, ("Renamed SDR".to_string(), Some("40m".to_string())));

        let _ = std::fs::remove_file(&path);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn seed_websdr_collapses_duplicate_urls(pool: PgPool) {
        let path = std::env::temp_dir().join(format!("websdr-dupes-{}.csv", Uuid::new_v4()));
        std::fs::write(
            &path,
            "name,url\n\
             First,http://127.0.0.1:8073/\n\
             Duplicate,http://127.0.0.1:8073/\n",
        )
        .expect("write seed CSV");

        let stats = seed_websdr_with_options(&pool, &path, true)
            .await
            .expect("duplicate seed");
        assert_eq!(
            stats,
            RunStats {
                seen: 1,
                changed: 1
            }
        );

        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM web_sdr_receivers")
            .fetch_one(&pool)
            .await
            .expect("receiver count");
        assert_eq!(count, 1);
        let name: String = sqlx::query_scalar("SELECT name FROM web_sdr_receivers")
            .fetch_one(&pool)
            .await
            .expect("receiver name");
        assert_eq!(name, "First", "the first duplicate wins");

        let _ = std::fs::remove_file(&path);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn seed_websdr_reports_a_missing_file(pool: PgPool) {
        let missing = std::env::temp_dir().join(format!("websdr-missing-{}.csv", Uuid::new_v4()));

        let error = seed_websdr_with_options(&pool, &missing, true)
            .await
            .expect_err("a missing CSV must fail");
        assert!(
            error.to_string().contains("reading the WebSDR CSV"),
            "{error:#}"
        );
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn run_once_checks_active_receivers_with_bounded_concurrency(pool: PgPool) {
        let paths = [
            "/receiver-0",
            "/receiver-1",
            "/receiver-2",
            "/receiver-3",
            "/receiver-4",
        ];
        let routes = paths
            .iter()
            .map(|path| {
                (
                    *path,
                    MockResponse::new("200 OK", "WebSDR").delay(Duration::from_millis(300)),
                )
            })
            .collect();
        let (base, peak) = spawn_concurrent_server(routes, paths.len());

        for (index, path) in paths.iter().enumerate() {
            sqlx::query(
                "INSERT INTO web_sdr_receivers (name, url, status, is_active, sdr_type)
                 VALUES ($1, $2, 'UNKNOWN', true, 'OTHER')",
            )
            .bind(format!("Receiver {index}"))
            .bind(format!("{base}{path}"))
            .execute(&pool)
            .await
            .expect("active receiver");
        }

        // An inactive receiver must never be requested.
        sqlx::query(
            "INSERT INTO web_sdr_receivers (name, url, status, is_active, sdr_type)
             VALUES ('Inactive', $1, 'UNKNOWN', false, 'OTHER')",
        )
        .bind(format!("{base}/inactive"))
        .execute(&pool)
        .await
        .expect("inactive receiver");

        let config = Arc::new(
            Config::from_lookup(|key| match key {
                "LIVE_WEBSDR_TIMEOUT_SECS" => Some("2".to_string()),
                "WEBSDR_ALLOW_PRIVATE" => Some("true".to_string()),
                _ => None,
            })
            .expect("config"),
        );
        let ctx = WorkerContext::new(pool.clone(), config).expect("context");

        let stats = run_once(&ctx).await.expect("WebSDR run");

        assert_eq!(
            stats,
            RunStats {
                seen: 5,
                changed: 5
            }
        );
        let peak = peak.load(Ordering::SeqCst);
        assert!(
            (2..=MAX_CONCURRENT_CHECKS).contains(&peak),
            "expected parallel checks capped at {MAX_CONCURRENT_CHECKS}, saw {peak}"
        );

        let online: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM web_sdr_receivers \
             WHERE is_active AND status = 'ONLINE'",
        )
        .fetch_one(&pool)
        .await
        .expect("online receivers");
        assert_eq!(online, 5);

        let inactive_status: String =
            sqlx::query_scalar("SELECT status FROM web_sdr_receivers WHERE name = 'Inactive'")
                .fetch_one(&pool)
                .await
                .expect("inactive receiver status");
        assert_eq!(inactive_status, "UNKNOWN");

        let checks: i64 = sqlx::query_scalar("SELECT count(*) FROM web_sdr_checks")
            .fetch_one(&pool)
            .await
            .expect("check count");
        assert_eq!(checks, 5, "only active receivers get history rows");
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn run_once_keeps_checking_after_a_receiver_fails(pool: PgPool) {
        let base = spawn_server(vec![("/working", MockResponse::new("200 OK", "WebSDR"))], 1);

        for (name, url) in [
            ("Failing", "http://127.0.0.1:1/".to_string()),
            ("Working", format!("{base}/working")),
        ] {
            sqlx::query(
                "INSERT INTO web_sdr_receivers (name, url, status, is_active, sdr_type)
                 VALUES ($1, $2, 'UNKNOWN', true, 'OTHER')",
            )
            .bind(name)
            .bind(url)
            .execute(&pool)
            .await
            .expect("receiver");
        }

        let ctx = test_context(&pool, Duration::from_secs(1));
        let stats = run_once(&ctx).await.expect("WebSDR run");

        assert_eq!(
            stats,
            RunStats {
                seen: 2,
                changed: 2
            }
        );

        let statuses: Vec<(String, String)> =
            sqlx::query_as("SELECT name, status FROM web_sdr_receivers ORDER BY name")
                .fetch_all(&pool)
                .await
                .expect("receiver statuses");
        assert_eq!(
            statuses,
            vec![
                ("Failing".to_string(), "OFFLINE".to_string()),
                ("Working".to_string(), "ONLINE".to_string()),
            ]
        );

        let checks: Vec<(String, Option<String>)> = sqlx::query_as(
            "SELECT r.name, c.error
             FROM web_sdr_checks c
             JOIN web_sdr_receivers r ON r.id = c.receiver_id
             ORDER BY r.name",
        )
        .fetch_all(&pool)
        .await
        .expect("check history");
        assert_eq!(checks.len(), 2, "{checks:?}");
        assert!(
            checks[0]
                .1
                .as_deref()
                .unwrap_or_default()
                .contains("request failed"),
            "{checks:?}"
        );
        assert_eq!(checks[1].1, None, "{checks:?}");
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn run_once_logs_and_continues_after_a_per_receiver_db_error(pool: PgPool) {
        sqlx::query(
            r#"
            CREATE FUNCTION fail_websdr_update() RETURNS trigger AS $$
            BEGIN
                IF NEW.name = 'DB Error' THEN
                    RAISE EXCEPTION 'simulated WebSDR update failure';
                END IF;
                RETURN NEW;
            END;
            $$ LANGUAGE plpgsql
            "#,
        )
        .execute(&pool)
        .await
        .expect("trigger function");

        sqlx::query(
            "CREATE TRIGGER fail_websdr_update_trigger
             BEFORE UPDATE ON web_sdr_receivers
             FOR EACH ROW EXECUTE FUNCTION fail_websdr_update()",
        )
        .execute(&pool)
        .await
        .expect("trigger");

        let base = spawn_server(
            vec![
                ("/db-error", MockResponse::new("200 OK", "WebSDR")),
                ("/working", MockResponse::new("200 OK", "WebSDR")),
            ],
            2,
        );

        for (name, path) in [("DB Error", "/db-error"), ("Working", "/working")] {
            sqlx::query(
                "INSERT INTO web_sdr_receivers (name, url, status, is_active, sdr_type)
                 VALUES ($1, $2, 'UNKNOWN', true, 'OTHER')",
            )
            .bind(name)
            .bind(format!("{base}{path}"))
            .execute(&pool)
            .await
            .expect("receiver");
        }

        let ctx = test_context(&pool, Duration::from_secs(2));
        let stats = run_once(&ctx).await.expect("WebSDR run");

        // The failing receiver is not recorded, but the healthy one still is
        // and the run itself returns Ok.
        assert_eq!(
            stats,
            RunStats {
                seen: 1,
                changed: 1
            }
        );

        let statuses: Vec<(String, String)> =
            sqlx::query_as("SELECT name, status FROM web_sdr_receivers ORDER BY name")
                .fetch_all(&pool)
                .await
                .expect("receiver statuses");
        assert_eq!(
            statuses,
            vec![
                ("DB Error".to_string(), "UNKNOWN".to_string()),
                ("Working".to_string(), "ONLINE".to_string()),
            ]
        );

        let checked: Vec<String> = sqlx::query_scalar(
            "SELECT r.name
             FROM web_sdr_checks c
             JOIN web_sdr_receivers r ON r.id = c.receiver_id",
        )
        .fetch_all(&pool)
        .await
        .expect("check history");
        assert_eq!(checked, vec!["Working".to_string()]);
    }

    #[test]
    fn parses_kiwi_status_and_ignores_op_email() {
        let body = "\
status=active
offline=no
name=Silesia | Poland
op_email=operator@example.test
users=1
users_max=8
ext_api=0
bands=0-30000000
gps=(50.00, 19.01)
grid=JN99mx
loc=Poland
";
        let status = parse_kiwi_status(body).expect("Kiwi status");
        assert!(status.online);
        assert_eq!(status.users, Some(1));
        assert_eq!(status.users_max, Some(8));
        assert_eq!(status.ext_api, Some(0));
        assert_eq!(status.bands_hz, Some(serde_json::json!([[0, 30_000_000]])));

        let offline = parse_kiwi_status("status=active\noffline=yes\n").expect("offline status");
        assert!(!offline.online);

        assert!(parse_kiwi_status("<html>not a status page</html>").is_none());
    }

    #[test]
    fn parses_websdr_status_ok_and_table() {
        let ok = parse_websdr_status("ok\n").expect("ok body");
        assert!(ok.online);
        assert_eq!(ok.users, None);

        let table = "\
maxusers=50  skipmute=0
name overruns readb. blocks timestamp users
2-4M  0 20 86914757 1796351629.026442 1
4-6M  0 20 86959014 1796351629.042256 8
6-8M  0 20 86914757 1796351629.026442 3
";
        let status = parse_websdr_status(table).expect("table body");
        assert!(status.online);
        assert_eq!(status.users, Some(12));
        assert_eq!(status.users_max, Some(50));

        assert!(parse_websdr_status("<html>not a status page</html>").is_none());
    }

    #[test]
    fn curated_kiwi_import_filters_and_avoids_scraping() {
        let content = include_str!("fixtures/kiwi_directory.json");
        let drafts = parse_kiwi_directory(
            content,
            crate::config::Bbox {
                min_lon: 14.0,
                min_lat: 49.0,
                max_lon: 24.5,
                max_lat: 55.0,
            },
        )
        .expect("curated Kiwi directory");

        assert_eq!(
            drafts.len(),
            1,
            "flagged, offline and outside rows are skipped"
        );
        let draft = &drafts[0];
        assert_eq!(draft.external_id, "kiwi-warsaw");
        assert_eq!(draft.name, "Warszawa Kiwi");
        assert_eq!(draft.users_max, Some(8));
        assert_eq!(draft.bands_hz, Some(serde_json::json!([[0, 30_000_000]])));
        assert_eq!(draft.confidence, "MEDIUM");
    }

    #[tokio::test]
    async fn kiwi_and_websdr_status_probes_dispatch_by_type() {
        let base = spawn_server(
            vec![
                (
                    "/kiwi/status",
                    MockResponse::new(
                        "200 OK",
                        "status=active\noffline=no\nusers=3\nusers_max=8\next_api=0\nbands=0-30000000\n",
                    ),
                ),
                (
                    "/kiwi-html/status",
                    MockResponse::new("200 OK", "<html>not a status page</html>"),
                ),
                (
                    "/kiwi-html/",
                    MockResponse::new("200 OK", "<title>KiwiSDR</title>"),
                ),
                ("/websdr/~~status", MockResponse::new("200 OK", "ok\n")),
                (
                    "/table/~~status",
                    MockResponse::new(
                        "200 OK",
                        "maxusers=50  skipmute=0\nname overruns readb. blocks timestamp users\n2-4M 0 20 1 2 5\n4-6M 0 20 1 2 7\n",
                    ),
                ),
                ("/fallback/~~status", MockResponse::new("404 Not Found", "")),
                (
                    "/fallback/",
                    MockResponse::new("200 OK", "<title>WebSDR</title>"),
                ),
            ],
            8,
        );

        let kiwi = check_raw_for(
            &test_client(),
            &format!("{base}/kiwi/"),
            "KIWISDR",
            true,
            Duration::from_secs(2),
        )
        .await;
        assert_eq!(kiwi.status, "ONLINE", "{kiwi:?}");
        assert_eq!(kiwi.users, Some(3));
        assert_eq!(kiwi.users_max, Some(8));
        assert_eq!(kiwi.ext_api, Some(0));
        assert_eq!(kiwi.sdr_type.as_deref(), Some("KIWISDR"));

        let fallback = check_raw_for(
            &test_client(),
            &format!("{base}/kiwi-html/"),
            "KIWISDR",
            true,
            Duration::from_secs(2),
        )
        .await;
        assert_eq!(fallback.status, "ONLINE", "{fallback:?}");

        let websdr = check_raw_for(
            &test_client(),
            &format!("{base}/websdr/"),
            "WEBSDR",
            true,
            Duration::from_secs(2),
        )
        .await;
        assert_eq!(websdr.status, "ONLINE", "{websdr:?}");

        let table = check_raw_for(
            &test_client(),
            &format!("{base}/table/"),
            "WEBSDR",
            true,
            Duration::from_secs(2),
        )
        .await;
        assert_eq!(table.status, "ONLINE", "{table:?}");
        assert_eq!(table.users, Some(12));
        assert_eq!(table.users_max, Some(50));

        let marker = check_raw_for(
            &test_client(),
            &format!("{base}/fallback/"),
            "WEBSDR",
            true,
            Duration::from_secs(2),
        )
        .await;
        assert_eq!(marker.status, "ONLINE", "{marker:?}");
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn kiwi_import_stages_new_rows_inactive_and_preserves_admin_state(pool: PgPool) {
        let content = include_str!("fixtures/kiwi_directory.json");
        let path = std::env::temp_dir().join(format!("kiwi-import-{}.json", Uuid::new_v4()));
        std::fs::write(&path, content).expect("write Kiwi fixture");

        let bbox = crate::config::Bbox {
            min_lon: 14.0,
            min_lat: 49.0,
            max_lon: 24.5,
            max_lat: 55.0,
        };
        let stats = import_kiwi_directory(&pool, &path, bbox)
            .await
            .expect("first import");
        assert_eq!(
            stats,
            RunStats {
                seen: 1,
                changed: 1
            }
        );

        let row: (String, String, bool, i32, Option<String>) = sqlx::query_as(
            "SELECT source, sdr_type, is_active, users_max, attribution
             FROM web_sdr_receivers WHERE external_id = 'kiwi-warsaw'",
        )
        .fetch_one(&pool)
        .await
        .expect("imported receiver");
        assert_eq!(row.0, "KIWISDR");
        assert_eq!(row.1, "KIWISDR");
        assert!(!row.2, "new imports are staged inactive");
        assert_eq!(row.3, 8);
        assert_eq!(row.4.as_deref(), Some("KiwiSDR / receiver operator"));

        // An admin activation survives a second import.
        sqlx::query(
            "UPDATE web_sdr_receivers SET is_active = true WHERE external_id = 'kiwi-warsaw'",
        )
        .execute(&pool)
        .await
        .expect("admin activation");
        import_kiwi_directory(&pool, &path, bbox)
            .await
            .expect("second import");
        let active: bool = sqlx::query_scalar(
            "SELECT is_active FROM web_sdr_receivers WHERE external_id = 'kiwi-warsaw'",
        )
        .fetch_one(&pool)
        .await
        .expect("active flag");
        assert!(active, "import must not overwrite an admin activation");

        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM web_sdr_receivers")
            .fetch_one(&pool)
            .await
            .expect("receiver count");
        assert_eq!(
            count, 1,
            "the import is idempotent by (source, external_id)"
        );

        let _ = std::fs::remove_file(&path);
    }
}
