//! Shared helpers for per-request HTTP caching in worker sources.
//!
//! `fetch_cache` stores request metadata only (validators, content hash,
//! status, next-allowed gate); response bodies are never persisted. These
//! helpers build stable, redacted request keys, wrap the existing
//! `fetch-runtime` cache calls, and keep request URLs out of error messages.

use std::fmt;

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use reqwest::header::{
    ETAG, HeaderMap, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, RETRY_AFTER,
};
use reqwest::{RequestBuilder, Response};
use sha2::{Digest, Sha256};
use sqlx::PgPool;

pub use fetch_runtime::{ConditionalHeaders, ErrorStatus};

/// Raised when `reserve_budget` denies a request. Callers can downcast this
/// from an `anyhow::Error`; `first_request` distinguishes a run skipped at its
/// first request (no cache write, skipped heartbeat) from a mid-run exhaustion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetExhaustedError {
    pub request_key: String,
    pub first_request: bool,
    pub next_allowed_at: Option<DateTime<Utc>>,
}

impl fmt::Display for BudgetExhaustedError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "request budget exhausted at {}",
            self.request_key
        )
    }
}

impl std::error::Error for BudgetExhaustedError {}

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
    fetch_runtime::record_error(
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

/// Reserves one request from the source budget. A denied mid-run request is
/// recorded as an error on its own key; the first request of a run is left
/// untouched so the worker can return a skipped heartbeat without any writes.
pub async fn reserve_request_budget(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    now: DateTime<Utc>,
    first_request: bool,
) -> Result<()> {
    let budget = fetch_runtime::reserve_budget(pool, source_key, now).await?;
    if budget.allowed {
        return Ok(());
    }
    if !first_request
        && let Err(error) = record_error(
            pool,
            source_key,
            request_key,
            now,
            ErrorStatus::Error,
            &format!("{source_key} request budget exhausted"),
            budget.next_allowed_at,
        )
        .await
    {
        tracing::error!(%error, "fetch-cache budget error write failed");
    }
    Err(anyhow::Error::new(BudgetExhaustedError {
        request_key: request_key.to_string(),
        first_request,
        next_allowed_at: budget.next_allowed_at,
    }))
}

pub fn is_budget_exhausted(error: &anyhow::Error) -> Option<&BudgetExhaustedError> {
    if let Some(budget) = error.downcast_ref::<BudgetExhaustedError>() {
        return Some(budget);
    }
    error
        .chain()
        .skip(1)
        .find_map(|cause| cause.downcast_ref::<BudgetExhaustedError>())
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
    // A per-request error records `next_allowed_at` on its fetch_cache row.
    // For ordinary errors it must not move the source-wide fetch_budget clock,
    // otherwise one failed layer/page would block sibling requests in the same
    // run. Rate limits deliberately keep the budget backoff.
    let preserve_budget = matches!(status, ErrorStatus::Error);
    log_record_error_with_budget_policy(
        pool,
        source_key,
        request_key,
        now,
        status,
        message,
        next_allowed_at,
        preserve_budget,
    )
    .await;
}

/// Variant for endpoints/queries where a failure (including a rate limit on a
/// primary mirror) must not move the source-wide budget gate; the fallback or
/// sibling queries inside the same run still need to reserve budget.
#[allow(clippy::too_many_arguments)]
pub async fn log_record_error_keep_budget(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    now: DateTime<Utc>,
    status: ErrorStatus,
    message: &str,
    next_allowed_at: Option<DateTime<Utc>>,
) {
    log_record_error_with_budget_policy(
        pool,
        source_key,
        request_key,
        now,
        status,
        message,
        next_allowed_at,
        true,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
async fn log_record_error_with_budget_policy(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    now: DateTime<Utc>,
    status: ErrorStatus,
    message: &str,
    next_allowed_at: Option<DateTime<Utc>>,
    preserve_budget: bool,
) {
    let previous_gate: Option<Option<DateTime<Utc>>> = if preserve_budget {
        sqlx::query_scalar("SELECT next_allowed_at FROM fetch_budget WHERE source_key = $1")
            .bind(source_key)
            .fetch_optional(pool)
            .await
            .unwrap_or(None)
    } else {
        None
    };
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
        return;
    }
    if let Some(previous) = previous_gate
        && let Err(error) =
            sqlx::query("UPDATE fetch_budget SET next_allowed_at = $2 WHERE source_key = $1")
                .bind(source_key)
                .bind(previous)
                .execute(pool)
                .await
    {
        tracing::error!(%error, source = source_key, "fetch-budget gate restore failed");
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
}
