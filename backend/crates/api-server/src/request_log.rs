//! API request log middleware, redaction, writer, and retention pruning.
//!
//! The middleware runs as an outer layer on the whole API router so every
//! request (including public login, the public Atom feed, unauthenticated
//! `401`s, and admin `403` denials) is observed with its final status. It only records
//! operational metadata: method, normalized path, redacted query string and
//! sorted query key names, status, duration, optional `Content-Length`,
//! trusted-proxy client IP, truncated User-Agent, and the authenticated actor
//! captured by `require_auth` through [`RequestLogContext`]. Request bodies,
//! cookies, authorization/CSRF headers, raw feed tokens, and raw sensitive
//! query values are never read or stored here.
//!
//! Logging is best-effort and non-blocking: entries are sent with `try_send`
//! into a bounded channel owned by [`RequestLogHandle`]. A full queue drops
//! the entry, increments the dropped counter, and emits a rate-limited warning
//! without changing the HTTP response. [`run_request_log_writer`] batches
//! inserts in the background and [`run_request_log_pruner`] deletes rows older
//! than the configured retention window in batches of 10,000.

use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{CONTENT_LENGTH, USER_AGENT};
use axum::http::{HeaderMap, Method};
use axum::middleware::Next;
use axum::response::Response;
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use tokio::sync::mpsc;
use url::form_urlencoded;
use uuid::Uuid;

use crate::AppState;
use crate::audit::normalize_path;
use crate::auth::rate_limit::client_ip;
use crate::config::clamp_request_log_retention_days;

/// Maximum persisted route length (`api_request_log_route_chk`).
pub const MAX_ROUTE_CHARS: usize = 300;
/// Maximum persisted query length (`api_request_log_query_len_chk`).
pub const MAX_QUERY_CHARS: usize = 1000;
/// Maximum characters kept for each persisted query key name.
pub const MAX_QUERY_KEY_CHARS: usize = 100;
/// Maximum number of distinct query key names persisted.
pub const MAX_QUERY_KEYS: usize = 30;
/// Maximum persisted User-Agent length (`api_request_log_ua_len_chk`).
pub const MAX_USER_AGENT_CHARS: usize = 300;
/// Writer batch size and timed flush interval.
pub const WRITER_BATCH_SIZE: usize = 100;
pub const WRITER_FLUSH_INTERVAL: Duration = Duration::from_millis(500);
/// Upper bound on graceful-shutdown flush wait before aborting the writer.
pub const WRITER_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);
/// Pruner cadence, batch size per statement, and cap per pass.
pub const PRUNER_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
pub const PRUNE_BATCH_SIZE: i64 = 10_000;
pub const MAX_PRUNE_BATCHES_PER_PASS: usize = 100;

const DROP_WARN_INTERVAL: Duration = Duration::from_secs(60);
const ALLOWED_METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

/// Authenticated actor learned by `require_auth` after a successful session
/// lookup. Stored in the request-scoped [`RequestLogContext`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorInfo {
    pub user_id: Uuid,
    pub username: String,
}

/// Request extension shared between the outer request-log middleware and
/// `require_auth`. Both hold the same `Arc<Mutex<_>>`: the middleware inserts
/// the context before `next.run`, and `require_auth` fills the actor slot
/// before calling the handler. This lets the outer middleware record `403`
/// denials from `require_admin` (and CSRF failures after authentication) with
/// the authenticated actor without changing any auth/CSRF response behavior.
#[derive(Debug, Clone, Default)]
pub struct RequestLogContext {
    pub actor: Arc<Mutex<Option<ActorInfo>>>,
}

impl RequestLogContext {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record the authenticated actor if the logging middleware is present.
    /// A poisoned lock is ignored so logging can never fail authentication.
    pub fn set_actor(&self, user_id: Uuid, username: impl Into<String>) {
        if let Ok(mut actor) = self.actor.lock() {
            *actor = Some(ActorInfo {
                user_id,
                username: username.into(),
            });
        }
    }

    pub fn actor(&self) -> Option<ActorInfo> {
        self.actor
            .lock()
            .ok()
            .and_then(|actor| actor.as_ref().cloned())
    }
}

/// One pending row for `api_request_log`. The database assigns `id` and keeps
/// `created_at` as supplied by the middleware so request completion time is
/// preserved (Task 11 exposes persisted rows as `models::RequestLogEntry`).
#[derive(Debug, Clone, PartialEq)]
pub struct ApiRequestLogEntry {
    pub created_at: DateTime<Utc>,
    pub user_id: Option<Uuid>,
    pub username: Option<String>,
    pub method: String,
    pub route: String,
    pub query: Option<String>,
    pub query_keys: Vec<String>,
    pub status: i16,
    pub duration_ms: i32,
    pub response_bytes: Option<i64>,
    pub source_ip: Option<IpAddr>,
    pub user_agent: Option<String>,
}

/// Bounded, non-blocking sink held in [`AppState`].
///
/// Disabled handles have no channel and are a no-op; `AppState::for_test*`
/// constructs them so existing tests never need a writer task or database.
/// The server builds an enabled handle from the configured queue capacity and
/// spawns [`run_request_log_writer`] and [`run_request_log_pruner`].
#[derive(Clone)]
pub struct RequestLogHandle {
    pub tx: Option<mpsc::Sender<ApiRequestLogEntry>>,
    pub dropped: Arc<AtomicU64>,
    pub enabled: bool,
    last_drop_warn: Arc<Mutex<Option<Instant>>>,
    last_closed_warn: Arc<Mutex<Option<Instant>>>,
}

impl std::fmt::Debug for RequestLogHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RequestLogHandle")
            .field("enabled", &self.enabled)
            .field("dropped", &self.dropped.load(Ordering::Relaxed))
            .finish()
    }
}

impl RequestLogHandle {
    /// Disabled no-op handle without a channel or background task.
    pub fn disabled() -> Self {
        Self {
            tx: None,
            dropped: Arc::new(AtomicU64::new(0)),
            enabled: false,
            last_drop_warn: Arc::new(Mutex::new(None)),
            last_closed_warn: Arc::new(Mutex::new(None)),
        }
    }

    /// Create an enabled handle and its receiver. `capacity` is clamped to at
    /// least 1 here; configuration clamps the production value to 64..=16384.
    /// Tests use small capacities to exercise full-queue behavior.
    pub fn channel(capacity: usize) -> (Self, mpsc::Receiver<ApiRequestLogEntry>) {
        let (tx, rx) = mpsc::channel(capacity.max(1));
        (
            Self {
                tx: Some(tx),
                dropped: Arc::new(AtomicU64::new(0)),
                enabled: true,
                last_drop_warn: Arc::new(Mutex::new(None)),
                last_closed_warn: Arc::new(Mutex::new(None)),
            },
            rx,
        )
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Enqueue an entry without ever waiting. Full or closed channels drop the
    /// entry and never affect the response path; warnings are rate-limited so
    /// a flood cannot flood logs.
    pub fn try_record(&self, entry: ApiRequestLogEntry) {
        if !self.enabled {
            return;
        }
        let Some(tx) = self.tx.as_ref() else {
            return;
        };
        match tx.try_send(entry) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => {
                let dropped = self.dropped.fetch_add(1, Ordering::Relaxed) + 1;
                if should_warn(&self.last_drop_warn) {
                    tracing::warn!(
                        target: "api_request_log",
                        dropped,
                        "request log queue is full; dropping request log entries"
                    );
                }
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {
                if should_warn(&self.last_closed_warn) {
                    tracing::warn!(
                        target: "api_request_log",
                        "request log writer is closed; dropping request log entries"
                    );
                }
            }
        }
    }
}

fn should_warn(last: &Mutex<Option<Instant>>) -> bool {
    let Ok(mut last) = last.lock() else {
        return false;
    };
    let now = Instant::now();
    if last.is_some_and(|previous| now.duration_since(previous) < DROP_WARN_INTERVAL) {
        return false;
    }
    *last = Some(now);
    true
}

/// Middleware mounted outermost on the whole API router.
///
/// It creates and inserts [`RequestLogContext`] before the inner auth layers
/// run, captures request metadata before consuming the request, and records
/// the entry after `next.run` returns using the final response status and
/// `Content-Length` header. It never reads the body or modifies the response.
pub async fn request_log_middleware(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let context = RequestLogContext::default();
    let actor_slot = Arc::clone(&context.actor);
    request.extensions_mut().insert(context);

    if !state.request_log.enabled() {
        return next.run(request).await;
    }

    let started = Instant::now();
    let method = request.method().clone();
    let method_name = recordable_method(&method);
    let path = request.uri().path().to_string();
    let raw_query = request.uri().query().map(str::to_string);
    let source_ip = client_ip(
        request.headers(),
        request.extensions().get::<ConnectInfo<SocketAddr>>(),
    );
    let user_agent = user_agent(request.headers());

    let response = next.run(request).await;

    let Some(method) = method_name else {
        return response;
    };
    let status = response.status().as_u16() as i16;
    let response_bytes = response
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<i64>().ok())
        .filter(|value| *value >= 0);
    let route = {
        let normalized = normalize_route(&path);
        if normalized.is_empty() {
            "/".to_string()
        } else {
            normalized
        }
    };
    let (query, query_keys) = normalize_query(raw_query.as_deref());
    let actor = actor_slot.lock().ok().and_then(|actor| actor.clone());
    let duration_ms = started.elapsed().as_millis().min(i32::MAX as u128) as i32;

    let entry = ApiRequestLogEntry {
        created_at: Utc::now(),
        user_id: actor.as_ref().map(|actor| actor.user_id),
        username: actor.map(|actor| actor.username),
        method,
        route,
        query,
        query_keys,
        status,
        duration_ms,
        response_bytes,
        source_ip,
        user_agent,
    };

    // Log only normalized operational fields: never the raw query or UA.
    tracing::info!(
        target: "api_request",
        method = %entry.method,
        route = %entry.route,
        status = entry.status,
        duration_ms = entry.duration_ms,
        user_id = ?entry.user_id,
        source_ip = ?entry.source_ip,
        "api request"
    );
    state.request_log.try_record(entry);
    response
}

fn recordable_method(method: &Method) -> Option<String> {
    let value = method.as_str();
    ALLOWED_METHODS.contains(&value).then(|| value.to_string())
}

fn user_agent(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(USER_AGENT)?;
    let text = String::from_utf8_lossy(value.as_bytes());
    let truncated = truncate_chars(&text, MAX_USER_AGENT_CHARS);
    (!truncated.is_empty()).then_some(truncated)
}

/// Normalize a request path for the log: mask the public Atom feed token
/// segment (shared with the tracing redactor, including percent-encoded
/// variants), replace UUID/numeric/`uke:`/`cell:` segments with `:id`, and
/// truncate to 300 characters. Shared `audit::normalize_path` keeps the same
/// segment rules as the admin audit log without changing its behavior.
pub fn normalize_route(path: &str) -> String {
    let masked = crate::routes::watchdog_feed::redact_feed_token_path(path, "[redacted]");
    let normalized = normalize_path(&masked);
    truncate_chars(&normalized, MAX_ROUTE_CHARS)
}

/// Redact a query string and return `(normalized_query, sorted_query_keys)`.
///
/// Sensitive keys are matched case-insensitively when they contain `token`,
/// `secret`, `password`, `passcode`, `key`, `auth`, `csrf`, or `code`, or
/// equal `api_key`; their values become `[redacted]`. Other decoded values are
/// kept. Key names longer than [`MAX_QUERY_KEY_CHARS`] are truncated before
/// deduplication and pair rendering. The joined query is truncated to 1,000
/// characters and key names are sorted, deduplicated, and capped at 30. An
/// absent or empty query yields `(None, vec![])`.
pub fn normalize_query(raw: Option<&str>) -> (Option<String>, Vec<String>) {
    let Some(raw) = raw.filter(|value| !value.is_empty()) else {
        return (None, Vec::new());
    };

    let mut pairs = Vec::new();
    let mut keys = std::collections::BTreeSet::new();
    for (key, value) in form_urlencoded::parse(raw.as_bytes()) {
        let raw_key = key.into_owned();
        let sensitive = is_sensitive_query_key(&raw_key);
        // Bound key names before deduplication and pair rendering so an
        // oversized key cannot bypass the key cap or inflate persisted rows.
        let key = truncate_chars(&raw_key, MAX_QUERY_KEY_CHARS);
        if !key.is_empty() {
            keys.insert(key.clone());
        }
        let rendered_value = if sensitive {
            "[redacted]".to_string()
        } else {
            // form_urlencoded already decoded percent escapes and '+'.
            value.into_owned()
        };
        pairs.push(format!("{key}={rendered_value}"));
    }

    if pairs.is_empty() {
        return (None, Vec::new());
    }

    let joined = truncate_chars(&pairs.join("&"), MAX_QUERY_CHARS);
    let query_keys = keys.into_iter().take(MAX_QUERY_KEYS).collect();
    (Some(joined), query_keys)
}

/// Whether a query key's value must be replaced with `[redacted]`.
pub fn is_sensitive_query_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower == "api_key"
        || [
            "token", "secret", "password", "passcode", "key", "auth", "csrf", "code",
        ]
        .iter()
        .any(|needle| lower.contains(needle))
}

/// Truncate to at most `max_chars` Unicode scalar values without splitting a
/// UTF-8 sequence.
pub fn truncate_chars(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_string();
    }
    value.chars().take(max_chars).collect()
}

/// Background writer: drains the bounded channel, inserting batches of at most
/// `batch_size` entries or flushing every `flush_interval`, whichever happens
/// first. A database error discards only the failed batch, logs without entry
/// data, and continues receiving; channel closure flushes pending entries and
/// exits.
pub async fn run_request_log_writer(
    pool: PgPool,
    mut rx: mpsc::Receiver<ApiRequestLogEntry>,
    batch_size: usize,
    flush_interval: Duration,
) {
    let batch_size = batch_size.max(1);
    let flush_interval = if flush_interval.is_zero() {
        Duration::from_millis(1)
    } else {
        flush_interval
    };
    let mut pending: Vec<ApiRequestLogEntry> = Vec::new();
    let mut deadline = tokio::time::Instant::now() + flush_interval;

    loop {
        if pending.is_empty() {
            match rx.recv().await {
                Some(entry) => {
                    pending.push(entry);
                    deadline = tokio::time::Instant::now() + flush_interval;
                }
                None => break,
            }
        } else {
            tokio::select! {
                received = rx.recv() => {
                    match received {
                        Some(entry) => pending.push(entry),
                        None => {
                            flush_writer_batch(&pool, &mut pending).await;
                            break;
                        }
                    }
                }
                _ = tokio::time::sleep_until(deadline) => {
                    flush_writer_batch(&pool, &mut pending).await;
                    deadline = tokio::time::Instant::now() + flush_interval;
                }
            }
        }

        if pending.len() >= batch_size {
            flush_writer_batch(&pool, &mut pending).await;
            deadline = tokio::time::Instant::now() + flush_interval;
        }
    }

    flush_writer_batch(&pool, &mut pending).await;
}

/// Wait for the request-log writer to drain its final batch after the channel
/// sender has been dropped. On timeout (or a panicked task) the writer is
/// aborted so process shutdown remains bounded. Returns `true` when the task
/// exited normally.
pub async fn shutdown_request_log_writer(
    writer: &mut Option<tokio::task::JoinHandle<()>>,
    timeout: Duration,
) -> bool {
    let Some(mut writer) = writer.take() else {
        return true;
    };
    match tokio::time::timeout(timeout, &mut writer).await {
        Ok(Ok(())) => true,
        Ok(Err(error)) => {
            tracing::error!(
                target: "api_request_log",
                %error,
                "request log writer failed during shutdown"
            );
            false
        }
        Err(_) => {
            tracing::error!(
                target: "api_request_log",
                timeout_ms = timeout.as_millis().min(u128::from(u64::MAX)) as u64,
                "request log writer shutdown timed out; aborting"
            );
            writer.abort();
            let _ = writer.await;
            false
        }
    }
}

async fn flush_writer_batch(pool: &PgPool, pending: &mut Vec<ApiRequestLogEntry>) {
    if pending.is_empty() {
        return;
    }
    let batch = std::mem::take(pending);
    let batch_len = batch.len();
    match crate::db::request_log::insert_entries(pool, &batch).await {
        Ok(rows) => {
            tracing::debug!(target: "api_request_log", rows, "request log batch inserted");
        }
        Err(error) => log_db_error(
            "api_request_log writer",
            &error,
            Some(batch_len),
            "request log batch insert failed; dropping batch",
        ),
    }
}

/// Background retention pruner: runs immediately on startup and then every
/// 6 hours. Errors are logged without row data and retried on the next 6-hour
/// tick. Retention days are clamped to `1..=365` defensively.
pub async fn run_request_log_pruner(pool: PgPool, retention_days: i64) {
    let retention_days = clamp_request_log_retention_days(retention_days);
    let mut interval = tokio::time::interval(PRUNER_INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        match prune_request_log_once(&pool, retention_days, Utc::now()).await {
            Ok(deleted) => {
                if deleted > 0 {
                    tracing::info!(
                        target: "api_request_log",
                        deleted,
                        retention_days,
                        "request log retention pruned entries"
                    );
                }
            }
            Err(error) => log_db_error(
                "api_request_log pruner",
                &error,
                None,
                "request log retention prune failed; retrying in 6 hours",
            ),
        }
    }
}

/// Delete at most one 10,000-row batch of entries older than the clamped
/// retention window relative to the injected `now`.
pub async fn prune_request_log_batch(
    pool: &PgPool,
    retention_days: i64,
    now: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    crate::db::request_log::prune_batch(pool, retention_days, now).await
}

/// Run one pruner pass: repeatedly delete batches of 10,000 old rows until a
/// short batch is returned, capped at 100 batches per pass. Retention is
/// clamped to `1..=365` days, and `now` is injected for deterministic tests.
pub async fn prune_request_log_once(
    pool: &PgPool,
    retention_days: i64,
    now: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let retention_days = clamp_request_log_retention_days(retention_days);
    let mut total = 0u64;
    for _ in 0..MAX_PRUNE_BATCHES_PER_PASS {
        let deleted = prune_request_log_batch(pool, retention_days, now).await?;
        total += deleted;
        if deleted < PRUNE_BATCH_SIZE as u64 {
            break;
        }
    }
    Ok(total)
}

/// Log a database failure without entries, SQL arguments, or raw error detail
/// that could echo row values. Only the operation, error code/constraint when
/// available, and batch length are emitted.
fn log_db_error(
    operation: &'static str,
    error: &sqlx::Error,
    batch_len: Option<usize>,
    message: &'static str,
) {
    let (code, constraint) = match error.as_database_error() {
        Some(database_error) => (
            database_error.code().map(|code| code.into_owned()),
            database_error.constraint().map(str::to_string),
        ),
        None => (None, None),
    };
    match batch_len {
        Some(batch_len) => tracing::error!(
            target: "api_request_log",
            operation,
            error_code = ?code,
            constraint = ?constraint,
            batch_len,
            "{message}"
        ),
        None => tracing::error!(
            target: "api_request_log",
            operation,
            error_code = ?code,
            constraint = ?constraint,
            "{message}"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry(route: &str) -> ApiRequestLogEntry {
        ApiRequestLogEntry {
            created_at: Utc::now(),
            user_id: None,
            username: None,
            method: "GET".to_string(),
            route: route.to_string(),
            query: None,
            query_keys: Vec::new(),
            status: 200,
            duration_ms: 1,
            response_bytes: None,
            source_ip: None,
            user_agent: None,
        }
    }

    #[test]
    fn normalizes_uuid_numeric_and_mobile_identifiers() {
        assert_eq!(
            normalize_route("/api/v1/admin/users/550e8400-e29b-41d4-a716-446655440000"),
            "/api/v1/admin/users/:id"
        );
        assert_eq!(
            normalize_route("/api/v1/stations/42/history"),
            "/api/v1/stations/:id/history"
        );
        assert_eq!(
            normalize_route("/api/v1/bts/overrides/uke:0123456789abcdef"),
            "/api/v1/bts/overrides/:id"
        );
        assert_eq!(
            normalize_route("/api/v1/bts/overrides/cell:700"),
            "/api/v1/bts/overrides/:id"
        );
        assert_eq!(
            normalize_route("/api/v1/admin/sources/RRL"),
            "/api/v1/admin/sources/RRL"
        );
    }

    #[test]
    fn masks_feed_token_path() {
        assert_eq!(
            normalize_route("/api/v1/feeds/watchdogs/rfwf_secret-token.atom"),
            "/api/v1/feeds/watchdogs/[redacted].atom"
        );
        for path in [
            "/api/v1/feeds/watchdogs/rfwf_secret%2Eatom",
            "/api/v1/feeds/watchdogs/rfwf_secret.a%74om",
            "/api/v1/feeds/watchdogs/%72fwf_secret.atom",
            "/api/v1/feeds/watchdogs/rfwf_secret%2Fpart%2Eatom",
        ] {
            assert_eq!(
                normalize_route(path),
                "/api/v1/feeds/watchdogs/[redacted].atom",
                "{path} must be masked"
            );
        }
        assert_eq!(
            normalize_route("/api/v1/feeds/watchdogs/"),
            "/api/v1/feeds/watchdogs/"
        );
        assert_eq!(
            normalize_route("/api/v1/feeds/watchdogs/not-an-atom"),
            "/api/v1/feeds/watchdogs/[redacted]"
        );
    }

    #[test]
    fn truncates_route_and_user_agent_by_characters() {
        let long_route = format!("/api/v1/{}", "ą".repeat(400));
        let normalized = normalize_route(&long_route);
        assert_eq!(normalized.chars().count(), MAX_ROUTE_CHARS);
        assert!(normalized.starts_with("/api/v1/"));

        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, "a".repeat(400).parse().expect("header value"));
        let truncated = user_agent(&headers).expect("user agent");
        assert_eq!(truncated.chars().count(), MAX_USER_AGENT_CHARS);
        assert!(truncated.chars().all(|character| character == 'a'));
        assert_eq!(truncate_chars("abc", 10), "abc");
        assert_eq!(truncate_chars("zażółć", 3), "zaż");
    }

    #[test]
    fn redacts_sensitive_query_values_and_keeps_others_decoded() {
        let (query, keys) = normalize_query(Some(
            "token=TOPSECRETVALUE&password=hunter2&q=Warszawa%20i%20Krak%C3%B3w",
        ));
        assert_eq!(
            query.as_deref(),
            Some("token=[redacted]&password=[redacted]&q=Warszawa i Kraków")
        );
        assert_eq!(keys, vec!["password", "q", "token"]);
        let query = query.expect("query");
        assert!(!query.contains("TOPSECRETVALUE"));
        assert!(!query.contains("hunter2"));
        let keys_joined = keys.join(",");
        assert!(!keys_joined.contains("TOPSECRETVALUE"));
        assert!(!keys_joined.contains("hunter2"));
    }

    #[test]
    fn redacts_all_sensitive_key_patterns_case_insensitively() {
        for key in [
            "token",
            "access_token",
            "SECRET",
            "mySecret",
            "password",
            "PASSWORD",
            "passcode",
            "key",
            "api_key",
            "Api_Key",
            "monkey",
            "auth",
            "Authorization",
            "csrf",
            "csrf_token",
            "code",
            "reset_code",
        ] {
            assert!(is_sensitive_query_key(key), "{key} must be sensitive");
            let raw = format!("{key}=SECRETVALUE");
            let (query, keys) = normalize_query(Some(&raw));
            assert_eq!(query.as_deref(), Some(format!("{key}=[redacted]").as_str()));
            assert!(!query.expect("query").contains("SECRETVALUE"));
            assert_eq!(keys, vec![key.to_string()]);
        }
        for key in ["q", "lat", "lon", "limit", "offset", "from", "to"] {
            assert!(!is_sensitive_query_key(key), "{key} must be preserved");
        }
    }

    #[test]
    fn empty_query_yields_none_and_no_keys() {
        assert_eq!(normalize_query(None), (None, Vec::new()));
        assert_eq!(normalize_query(Some("")), (None, Vec::new()));
    }

    #[test]
    fn query_keys_are_sorted_unique_and_capped_at_30() {
        let mut raw = String::from("q=one&q=two");
        for index in 0..20 {
            raw.push_str(&format!("&b{index:02}=v{index}"));
        }
        let (query, keys) = normalize_query(Some(&raw));
        assert!(query.is_some());
        assert_eq!(keys.len(), 21);
        let mut sorted = keys.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(keys, sorted);
        assert!(keys.contains(&"q".to_string()));
        assert_eq!(keys.iter().filter(|key| *key == "q").count(), 1);

        let mut many = String::new();
        for index in 0..40 {
            if index > 0 {
                many.push('&');
            }
            many.push_str(&format!("k{index:02}=v{index}"));
        }
        let (_, keys) = normalize_query(Some(&many));
        assert_eq!(keys.len(), MAX_QUERY_KEYS);
        let mut sorted = keys.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(keys, sorted);
    }

    #[test]
    fn query_keys_truncate_oversized_names_before_dedupe_and_pairs() {
        let shared_prefix = "k".repeat(MAX_QUERY_KEY_CHARS);
        let long_a = format!("{shared_prefix}_a");
        let long_b = format!("{shared_prefix}_b");
        let unicode = "ż".repeat(150);
        let sensitive_oversized = format!("{}_token", "t".repeat(140));
        let raw = format!(
            "{long_a}=one&{long_b}=two&{unicode}=trzy&{sensitive_oversized}=LEAKSECRET&q=ok"
        );
        let (query, keys) = normalize_query(Some(&raw));
        let query = query.expect("query");

        let expected_prefix = shared_prefix.clone();
        let expected_sensitive: String = sensitive_oversized
            .chars()
            .take(MAX_QUERY_KEY_CHARS)
            .collect();
        assert_eq!(
            keys,
            vec![
                expected_prefix.clone(),
                unicode.chars().take(MAX_QUERY_KEY_CHARS).collect(),
                expected_sensitive.clone(),
                "q".to_string()
            ]
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
        );
        for key in &keys {
            assert!(
                key.chars().count() <= MAX_QUERY_KEY_CHARS,
                "oversized key persisted: {key}"
            );
        }
        assert_eq!(
            query,
            format!(
                "{expected_prefix}=one&{expected_prefix}=two&{}=trzy&{expected_sensitive}=[redacted]&q=ok",
                "ż".repeat(MAX_QUERY_KEY_CHARS)
            )
        );
        assert!(!query.contains("LEAKSECRET"));
        assert!(!query.contains("_a="));
        assert!(!query.contains("_b="));
    }

    #[test]
    fn truncates_query_to_1000_chars_safely() {
        let raw = format!("q={}", "😀".repeat(1200));
        let (query, keys) = normalize_query(Some(&raw));
        let query = query.expect("query");
        assert_eq!(query.chars().count(), MAX_QUERY_CHARS);
        assert!(query.starts_with("q="));
        assert_eq!(keys, vec!["q".to_string()]);
    }

    #[test]
    fn full_channel_drops_without_blocking_and_counts() {
        let (handle, mut rx) = RequestLogHandle::channel(1);
        assert!(handle.enabled());
        handle.try_record(sample_entry("/one"));
        handle.try_record(sample_entry("/two"));
        assert_eq!(handle.dropped(), 1);
        assert_eq!(rx.try_recv().expect("first entry").route, "/one");

        drop(rx);
        handle.try_record(sample_entry("/three"));
        assert_eq!(handle.dropped(), 1, "closed channel ignores drops");
    }

    #[test]
    fn disabled_handle_is_a_noop() {
        let handle = RequestLogHandle::disabled();
        assert!(!handle.enabled());
        handle.try_record(sample_entry("/ignored"));
        assert_eq!(handle.dropped(), 0);
    }

    #[test]
    fn request_log_context_records_actor() {
        let context = RequestLogContext::default();
        assert_eq!(context.actor(), None);
        let user_id = Uuid::nil();
        context.set_actor(user_id, "admin");
        assert_eq!(
            context.actor(),
            Some(ActorInfo {
                user_id,
                username: "admin".to_string()
            })
        );
    }
}
