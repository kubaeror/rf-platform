//! Shared helpers for per-request HTTP caching in worker sources.
//!
//! `fetch_cache` stores request metadata only (validators, content hash,
//! status, next-allowed gate); response bodies are never persisted. These
//! helpers build stable, redacted request keys, wrap the existing
//! `fetch-runtime` cache calls, and keep request URLs out of error messages.

use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration as StdDuration;

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, Utc};
use reqwest::header::{
    ETAG, HeaderMap, HeaderName, HeaderValue, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED,
    RETRY_AFTER, USER_AGENT,
};
use reqwest::{RequestBuilder, Response};
use sha2::{Digest, Sha256};
use sqlx::PgPool;

pub use fetch_runtime::{ConditionalHeaders, ErrorStatus};

/// Per-run request cap: one `reserve_budget` reserves the run; every HTTP
/// attempt then consumes one slot from this atomic counter. Exhausting the cap
/// stops further HTTP and records an error on the refused request key.
pub struct RequestCap {
    used: AtomicUsize,
    max: usize,
}

impl RequestCap {
    pub const fn new(max: usize) -> Self {
        Self {
            used: AtomicUsize::new(0),
            max,
        }
    }

    pub fn try_acquire(&self) -> bool {
        let mut current = self.used.load(Ordering::SeqCst);
        loop {
            if current >= self.max {
                return false;
            }
            match self.used.compare_exchange(
                current,
                current + 1,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => return true,
                Err(actual) => current = actual,
            }
        }
    }

    pub fn used(&self) -> usize {
        self.used.load(Ordering::SeqCst)
    }

    pub const fn max(&self) -> usize {
        self.max
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestCapExceededError {
    pub source_key: String,
    pub max: usize,
}

impl fmt::Display for RequestCapExceededError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} per-run request cap of {} requests exhausted",
            self.source_key, self.max
        )
    }
}

impl std::error::Error for RequestCapExceededError {}

pub fn is_request_cap_exceeded(error: &anyhow::Error) -> Option<&RequestCapExceededError> {
    if let Some(cap) = error.downcast_ref::<RequestCapExceededError>() {
        return Some(cap);
    }
    error
        .chain()
        .skip(1)
        .find_map(|cause| cause.downcast_ref::<RequestCapExceededError>())
}

/// Reserves the one run-level budget unit. Returns `false` when the source's
/// run cadence/daily budget gate is closed (the worker returns a skipped run).
pub async fn reserve_run_budget(
    pool: &PgPool,
    source_key: &str,
    now: DateTime<Utc>,
) -> fetch_runtime::Result<bool> {
    Ok(fetch_runtime::reserve_budget(pool, source_key, now)
        .await?
        .allowed)
}

/// Atomically claims one HTTP-attempt slot from the run cap. On exhaustion it
/// records an ordinary request error (no source-budget move) and returns a
/// `RequestCapExceededError`.
pub async fn acquire_request_slot(
    cap: &RequestCap,
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    if cap.try_acquire() {
        return Ok(());
    }
    let message = format!(
        "{} per-run request cap of {} requests exhausted",
        source_key, cap.max
    );
    log_record_error(
        pool,
        source_key,
        request_key,
        now,
        ErrorStatus::Error,
        &message,
        Some(now + Duration::seconds(300)),
    )
    .await;
    Err(anyhow::Error::new(RequestCapExceededError {
        source_key: source_key.to_string(),
        max: cap.max,
    }))
}

/// True while a per-request `fetch_cache.next_allowed_at` backoff is active.
pub async fn cache_backoff_active(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    now: DateTime<Utc>,
) -> Result<bool> {
    let next = fetch_runtime::request_next_allowed_at(pool, source_key, request_key).await?;
    Ok(next.is_some_and(|next| next > now))
}

/// Removes one request's cache row (used to invalidate listing validators so a
/// failed dependent download is retried unconditionally next run).
pub async fn invalidate_request(pool: &PgPool, source_key: &str, request_key: &str) -> Result<()> {
    sqlx::query("DELETE FROM fetch_cache WHERE source_key = $1 AND request_key = $2")
        .bind(source_key)
        .bind(request_key)
        .execute(pool)
        .await?;
    Ok(())
}

/// Matrix source gate: `enabled` + `approved` + consent evidence when required.
pub async fn source_gate_open(pool: &PgPool, source_key: &str) -> anyhow::Result<bool> {
    let row: Option<(bool, String, bool, bool)> = sqlx::query_as(
        "SELECT enabled, license_status, consent_required,
                (consent_reference IS NOT NULL AND btrim(consent_reference) <> ''
                 AND consent_date IS NOT NULL)
         FROM source_catalog WHERE key = $1",
    )
    .bind(source_key)
    .fetch_optional(pool)
    .await?;
    Ok(match row {
        Some((enabled, license_status, consent_required, consent_recorded)) => {
            enabled && license_status == "approved" && (!consent_required || consent_recorded)
        }
        None => false,
    })
}

/// Builds the standard worker HTTP client (rustls, gzip auto-decode, HTTP/1.1).
pub fn build_http_client(
    user_agent: &str,
    connect_timeout: StdDuration,
    request_timeout: StdDuration,
) -> anyhow::Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(connect_timeout)
        .timeout(request_timeout)
        .user_agent(user_agent)
        .gzip(true)
        .http1_only()
        .build()
        .with_context(|| format!("could not build the HTTP client for {user_agent}"))
}

/// Request configuration for [`fetch_conditional`]. The caller owns request
/// keys (stable/redacted), response parsing, durable writes, and success/304
/// cache recording; the helper owns conditional headers, the per-request cap,
/// retries/backoff/`Retry-After`, body limits, and error recording.
pub struct ConditionalFetch<'a> {
    pub source_key: &'a str,
    pub label: &'a str,
    pub request_key: &'a str,
    pub url: &'a str,
    pub user_agent: &'a str,
    pub max_body_bytes: u64,
    pub max_attempts: u32,
    pub backoff_base: StdDuration,
    pub backoff_max: StdDuration,
    pub max_retry_after_sleep: StdDuration,
    /// When true, a 304 is an error unless a previous content hash exists.
    pub require_prior_for_304: bool,
}

/// Result of one conditional GET after retries/limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchOutcome {
    NotModified {
        prior_sha256: Option<String>,
    },
    Unchanged {
        sha256: String,
        etag: Option<String>,
        last_modified: Option<String>,
    },
    Fetched {
        body: Vec<u8>,
        sha256: String,
        etag: Option<String>,
        last_modified: Option<String>,
    },
}

fn is_loopback_url(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
    else {
        return false;
    };
    rest.starts_with("127.0.0.1:") || rest.starts_with("localhost:") || rest.starts_with("[::1]:")
}

fn retry_delay(url: &str, attempt: u32, base: StdDuration, max: StdDuration) -> StdDuration {
    if is_loopback_url(url) {
        return StdDuration::ZERO;
    }
    fetch_runtime::policy::backoff_delay(
        attempt,
        chrono::Duration::from_std(base).unwrap_or_default(),
        chrono::Duration::from_std(max).unwrap_or_default(),
    )
    .to_std()
    .unwrap_or(max)
}

async fn record_fetch_error(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    now: DateTime<Utc>,
    status: ErrorStatus,
    message: &str,
    next_allowed_at: Option<DateTime<Utc>>,
) {
    log_record_error(
        pool,
        source_key,
        request_key,
        now,
        status,
        message,
        next_allowed_at,
    )
    .await;
}

/// Performs one conditional GET with bounded attempts, backoff, 429/5xx
/// `Retry-After` handling, body-size limits, and redacted error recording on
/// every transport/HTTP/body failure. The one run-level budget reservation is
/// the caller's responsibility; every HTTP attempt consumes one request-cap
/// slot before any network I/O.
pub async fn fetch_conditional(
    pool: &PgPool,
    client: &reqwest::Client,
    cap: &RequestCap,
    now: DateTime<Utc>,
    request: ConditionalFetch<'_>,
) -> anyhow::Result<FetchOutcome> {
    fetch_conditional_with_headers(pool, client, cap, now, request, &[]).await
}

/// Same as [`fetch_conditional`], adding caller-supplied request headers
/// (for example an `Authorization` bearer header) on every attempt. Header
/// values are never written to cache rows, errors, or logs.
pub async fn fetch_conditional_with_headers(
    pool: &PgPool,
    client: &reqwest::Client,
    cap: &RequestCap,
    now: DateTime<Utc>,
    request: ConditionalFetch<'_>,
    headers: &[(&str, &str)],
) -> anyhow::Result<FetchOutcome> {
    let mut extra_headers = Vec::with_capacity(headers.len());
    for (name, value) in headers {
        let header_name = HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| anyhow::anyhow!("invalid request header name"))?;
        let header_value = HeaderValue::from_str(value)
            .map_err(|_| anyhow::anyhow!("invalid request header value"))?;
        extra_headers.push((header_name, header_value));
    }
    let conditional = conditional_headers(pool, request.source_key, request.request_key).await?;
    let previous_hash =
        cached_content_sha256(pool, request.source_key, request.request_key).await?;
    let mut last_error = String::new();
    let mut last_rate_limited = false;
    let mut last_next_allowed: Option<DateTime<Utc>> = None;

    for attempt in 0..request.max_attempts {
        acquire_request_slot(cap, pool, request.source_key, request.request_key, now).await?;
        let mut builder = apply_conditionals(
            client
                .get(request.url)
                .header(USER_AGENT, request.user_agent),
            &conditional,
        );
        for (name, value) in &extra_headers {
            builder = builder.header(name.clone(), value.clone());
        }
        let response = match builder.send().await {
            Ok(response) => response,
            Err(error) => {
                last_error = format!(
                    "{} request failed: {}",
                    request.label,
                    without_url_message(&anyhow::Error::new(error))
                );
                last_rate_limited = false;
                last_next_allowed = Some(now + chrono::Duration::seconds(300));
                if attempt + 1 >= request.max_attempts {
                    break;
                }
                let delay = retry_delay(
                    request.url,
                    attempt,
                    request.backoff_base,
                    request.backoff_max,
                );
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                continue;
            }
        };
        let status = response.status();
        if status == reqwest::StatusCode::NOT_MODIFIED {
            if request.require_prior_for_304 && previous_hash.is_none() {
                let message = format!(
                    "{} returned 304 without a previous successful snapshot",
                    request.label
                );
                record_fetch_error(
                    pool,
                    request.source_key,
                    request.request_key,
                    now,
                    ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
                anyhow::bail!("{message}");
            }
            return Ok(FetchOutcome::NotModified {
                prior_sha256: previous_hash,
            });
        }
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            let retry_at = fetch_runtime::policy::parse_retry_after(
                response
                    .headers()
                    .get(RETRY_AFTER)
                    .and_then(|value| value.to_str().ok()),
                now,
            );
            last_error = format!("{} request failed: HTTP {status}", request.label);
            last_rate_limited = true;
            last_next_allowed = Some(retry_at.unwrap_or_else(|| now + chrono::Duration::hours(1)));
            if attempt + 1 >= request.max_attempts {
                break;
            }
            if let Some(retry_at) = retry_at {
                let delay = (retry_at - now).to_std().unwrap_or(StdDuration::ZERO);
                if delay > request.max_retry_after_sleep {
                    let message = format!("{last_error} (Retry-After {}s)", delay.as_secs());
                    record_fetch_error(
                        pool,
                        request.source_key,
                        request.request_key,
                        now,
                        ErrorStatus::RateLimited,
                        &message,
                        Some(retry_at),
                    )
                    .await;
                    anyhow::bail!("{message}");
                }
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                } else {
                    let delay = retry_delay(
                        request.url,
                        attempt,
                        request.backoff_base,
                        request.backoff_max,
                    );
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                    }
                }
            } else {
                let delay = retry_delay(
                    request.url,
                    attempt,
                    request.backoff_base,
                    request.backoff_max,
                );
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
            }
            continue;
        }
        if status.is_server_error() {
            let retry_at = fetch_runtime::policy::parse_retry_after(
                response
                    .headers()
                    .get(RETRY_AFTER)
                    .and_then(|value| value.to_str().ok()),
                now,
            );
            last_error = format!("{} request failed: HTTP {status}", request.label);
            last_rate_limited = false;
            last_next_allowed =
                Some(retry_at.unwrap_or_else(|| now + chrono::Duration::seconds(300)));
            if attempt + 1 >= request.max_attempts {
                break;
            }
            if let Some(retry_at) = retry_at {
                let delay = (retry_at - now).to_std().unwrap_or(StdDuration::ZERO);
                if delay > request.max_retry_after_sleep {
                    let message = format!("{last_error} (Retry-After {}s)", delay.as_secs());
                    record_fetch_error(
                        pool,
                        request.source_key,
                        request.request_key,
                        now,
                        ErrorStatus::Error,
                        &message,
                        Some(retry_at),
                    )
                    .await;
                    anyhow::bail!("{message}");
                }
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                } else {
                    let delay = retry_delay(
                        request.url,
                        attempt,
                        request.backoff_base,
                        request.backoff_max,
                    );
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                    }
                }
            } else {
                let delay = retry_delay(
                    request.url,
                    attempt,
                    request.backoff_base,
                    request.backoff_max,
                );
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
            }
            continue;
        }
        if !status.is_success() {
            let message = format!("{} request failed: HTTP {status}", request.label);
            record_fetch_error(
                pool,
                request.source_key,
                request.request_key,
                now,
                ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            anyhow::bail!("{message}");
        }

        let (etag, last_modified) = response_validators(&response);
        if response
            .content_length()
            .is_some_and(|length| length > request.max_body_bytes)
        {
            let message = format!(
                "{} response exceeds the {} byte limit",
                request.label, request.max_body_bytes
            );
            record_fetch_error(
                pool,
                request.source_key,
                request.request_key,
                now,
                ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            anyhow::bail!("{message}");
        }
        let body = match response.bytes().await {
            Ok(bytes) if bytes.len() as u64 <= request.max_body_bytes => bytes.to_vec(),
            Ok(_) => {
                let message = format!(
                    "{} response exceeds the {} byte limit",
                    request.label, request.max_body_bytes
                );
                record_fetch_error(
                    pool,
                    request.source_key,
                    request.request_key,
                    now,
                    ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
                anyhow::bail!("{message}");
            }
            Err(error) => {
                last_error = format!(
                    "{} body read failed: {}",
                    request.label,
                    without_url_message(&anyhow::Error::new(error))
                );
                last_rate_limited = false;
                last_next_allowed = Some(now + chrono::Duration::seconds(300));
                if attempt + 1 >= request.max_attempts {
                    break;
                }
                let delay = retry_delay(
                    request.url,
                    attempt,
                    request.backoff_base,
                    request.backoff_max,
                );
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                continue;
            }
        };
        let sha256 = sha256_hex(&body);
        if previous_hash.as_deref() == Some(sha256.as_str()) {
            return Ok(FetchOutcome::Unchanged {
                sha256,
                etag,
                last_modified,
            });
        }
        return Ok(FetchOutcome::Fetched {
            body,
            sha256,
            etag,
            last_modified,
        });
    }

    let message = format!(
        "{} request failed after {} attempts: {last_error}",
        request.label, request.max_attempts
    );
    let status = if last_rate_limited {
        ErrorStatus::RateLimited
    } else {
        ErrorStatus::Error
    };
    let next = last_next_allowed.unwrap_or_else(|| {
        now + chrono::Duration::seconds(if last_rate_limited { 3600 } else { 300 })
    });
    record_fetch_error(
        pool,
        request.source_key,
        request.request_key,
        now,
        status,
        &message,
        Some(next),
    )
    .await;
    anyhow::bail!("{message}")
}

/// Builds a deterministic, redacted key from a source prefix and parts.
///
/// Normal identifier parts are kept verbatim (`gios:list:page:0`). Any part
/// containing a URL, query string, userinfo, path/query delimiters, or a
/// secret-like token is replaced with a short stable hash so raw URLs,
/// credentials, and tokens can never reach `fetch_cache` or logs.
pub fn redacted_key(source_key: &str, parts: &[&str]) -> String {
    let mut segments = Vec::with_capacity(parts.len() + 1);
    let prefix = sanitize_segment(source_key);
    segments.push(if prefix.is_empty() {
        "source".to_string()
    } else {
        prefix
    });
    for part in parts {
        segments.push(sanitize_segment(part));
    }
    segments.join(":")
}

fn sanitize_segment(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "empty".to_string();
    }
    let lowered = trimmed.to_ascii_lowercase();
    let suspicious = trimmed.contains(['?', '#', '@', '=', '&', '/', '\\', '%'])
        || trimmed.contains("://")
        || lowered.contains("token")
        || lowered.contains("secret")
        || lowered.contains("password")
        || lowered.contains("authorization")
        || lowered.contains("bearer")
        || lowered.contains("api_key")
        || lowered.contains("apikey");
    let safe = trimmed
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'));
    if suspicious || !safe {
        return format!("redacted_{}", &sha256_hex(trimmed.as_bytes())[..16]);
    }
    trimmed.to_string()
}

/// Formats an `anyhow::Error` chain with every `http(s)://` URL stripped.
pub fn without_url_message(err: &anyhow::Error) -> String {
    let mut message = err.to_string();
    for cause in err.chain().skip(1) {
        message.push_str(": ");
        message.push_str(&cause.to_string());
    }
    strip_urls(&message)
}

fn strip_urls(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    loop {
        let next = ["http://", "https://"]
            .iter()
            .filter_map(|scheme| rest.find(scheme).map(|index| (index, scheme.len())))
            .min_by_key(|(index, _)| *index);
        let Some((index, _)) = next else {
            output.push_str(rest);
            break;
        };
        output.push_str(&rest[..index]);
        output.push_str("<redacted-url>");
        let after = &rest[index..];
        let end = after.find(char::is_whitespace).unwrap_or(after.len());
        rest = &after[end..];
    }
    output
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub async fn conditional_headers(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
) -> fetch_runtime::Result<ConditionalHeaders> {
    fetch_runtime::conditional_headers(pool, source_key, request_key).await
}

pub async fn cached_content_sha256(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
) -> fetch_runtime::Result<Option<String>> {
    let row: Option<Option<String>> = sqlx::query_scalar(
        "SELECT content_sha256 FROM fetch_cache
         WHERE source_key = $1 AND request_key = $2",
    )
    .bind(source_key)
    .bind(request_key)
    .fetch_optional(pool)
    .await?;
    Ok(row.flatten())
}

pub async fn record_success(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    now: DateTime<Utc>,
    etag: Option<&str>,
    last_modified: Option<&str>,
    content_sha256: &str,
) -> fetch_runtime::Result<()> {
    fetch_runtime::record_success(
        pool,
        source_key,
        request_key,
        now,
        etag,
        last_modified,
        content_sha256,
    )
    .await
}

pub async fn record_not_modified(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    now: DateTime<Utc>,
) -> fetch_runtime::Result<()> {
    fetch_runtime::record_not_modified(pool, source_key, request_key, now).await
}

pub async fn record_error(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    now: DateTime<Utc>,
    status: ErrorStatus,
    message: &str,
    next_allowed_at: Option<DateTime<Utc>>,
) -> fetch_runtime::Result<()> {
    fetch_runtime::record_request_error(
        pool,
        source_key,
        request_key,
        now,
        status,
        message,
        next_allowed_at,
    )
    .await
}

/// Records an error for one request with the URL redacted from the message.
pub async fn record_request_error(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    err: &anyhow::Error,
    next_allowed_at: Option<DateTime<Utc>>,
) -> fetch_runtime::Result<()> {
    record_error(
        pool,
        source_key,
        request_key,
        Utc::now(),
        ErrorStatus::Error,
        &without_url_message(err),
        next_allowed_at,
    )
    .await
}

pub fn apply_conditionals(builder: RequestBuilder, headers: &ConditionalHeaders) -> RequestBuilder {
    let mut builder = builder;
    if let Some(etag) = headers.etag.as_deref() {
        builder = builder.header(IF_NONE_MATCH, etag);
    }
    if let Some(last_modified) = headers.last_modified.as_deref() {
        builder = builder.header(IF_MODIFIED_SINCE, last_modified);
    }
    builder
}

pub fn response_validators(response: &Response) -> (Option<String>, Option<String>) {
    let header = |name: reqwest::header::HeaderName| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    };
    (header(ETAG), header(LAST_MODIFIED))
}

pub fn retry_after_at(
    headers: &HeaderMap,
    now: DateTime<Utc>,
    fallback_seconds: i64,
) -> DateTime<Utc> {
    let retry_after = headers
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok());
    fetch_runtime::policy::parse_retry_after(retry_after, now)
        .unwrap_or_else(|| now + Duration::seconds(fallback_seconds))
}

pub async fn last_success_at(
    pool: &PgPool,
    source_key: &str,
) -> anyhow::Result<Option<DateTime<Utc>>> {
    let row: Option<Option<DateTime<Utc>>> =
        sqlx::query_scalar("SELECT last_success_at FROM source_freshness WHERE source_key = $1")
            .bind(source_key)
            .fetch_optional(pool)
            .await?;
    Ok(row.flatten())
}

/// Restores `last_success_at` after a run-level failure so per-request success
/// writes cannot mark a partially failed source fresh.
pub async fn restore_last_success(
    pool: &PgPool,
    source_key: &str,
    previous: Option<DateTime<Utc>>,
) -> anyhow::Result<()> {
    sqlx::query("UPDATE source_freshness SET last_success_at = $2 WHERE source_key = $1")
        .bind(source_key)
        .bind(previous)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn log_record_error(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    now: DateTime<Utc>,
    status: ErrorStatus,
    message: &str,
    next_allowed_at: Option<DateTime<Utc>>,
) {
    if let Err(error) = record_error(
        pool,
        source_key,
        request_key,
        now,
        status,
        message,
        next_allowed_at,
    )
    .await
    {
        tracing::error!(%error, source = source_key, request_key, "fetch-cache error write failed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacted_key_is_deterministic_and_sanitizes_urls_and_secrets() {
        assert_eq!(
            redacted_key("gios", &["list", "page", "0"]),
            "gios:list:page:0"
        );
        let raw = "https://user:secret@example.invalid/path?token=abc123";
        let first = redacted_key("source", &[raw]);
        let second = redacted_key("source", &[raw]);
        assert_eq!(first, second);
        for forbidden in ["?", "@", "://", "secret", "abc123", "token"] {
            assert!(!first.contains(forbidden), "{first:?} leaked {forbidden:?}");
        }
        let at = redacted_key("source", &["user@example.invalid"]);
        assert!(!at.contains('@'), "{at:?}");
    }

    #[test]
    fn without_url_message_strips_embedded_urls() {
        let error = anyhow::anyhow!("request to https://example.invalid/a?token=abc failed");
        let message = without_url_message(&error);
        assert!(!message.contains("example.invalid"), "{message}");
        assert!(!message.contains("abc"), "{message}");
        assert!(message.contains("request to"), "{message}");
    }

    #[test]
    fn request_cap_allows_exactly_the_documented_limit() {
        let cap = RequestCap::new(2);
        assert_eq!(cap.max(), 2);
        assert!(cap.try_acquire());
        assert!(cap.try_acquire());
        assert!(!cap.try_acquire(), "the third request exceeds the cap");
        assert_eq!(cap.used(), 2);
    }
}
