//! Prometheus metrics endpoint, HTTP middleware, and database gauges.
//!
//! `GET /metrics` is mounted on the public router but is fail-closed: every
//! method returns `404` when `METRICS_ENABLED=false` or
//! `METRICS_BEARER_TOKEN` is missing/empty, then non-GET methods (including
//! `HEAD`) return `405`, and requests without the exact
//! `Authorization: Bearer <token>` (constant-time byte comparison) return
//! `401`. The endpoint renders Prometheus text format 0.0.4 with
//! `Cache-Control: no-store`.
//!
//! The HTTP middleware observes every response except `/metrics` itself and
//! only records the method, the normalized route shared with the request log,
//! the numeric status code, and the request duration. Query strings, bodies,
//! headers, user IDs, and client IPs never become labels; distinct route
//! labels are capped at [`MAX_ROUTE_LABELS`] and overflow maps to `"other"`.
//!
//! Gauges are refreshed by a 60-second background task and on demand with a
//! 15-second cache. Each database query is best-effort: a failure is logged
//! with `tracing::error!` and `/metrics` still returns `200` with the metrics
//! it has. No metric collection error can fail the scrape.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header::{ALLOW, AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE, WWW_AUTHENTICATE};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use metrics::{counter, gauge, histogram};
use metrics_exporter_prometheus::{PrometheusBuilder, PrometheusHandle};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tokio::sync::Mutex as AsyncMutex;

use crate::AppState;
use crate::error::ApiError;
use crate::request_log::{RequestLogHandle, normalize_route};

/// Prometheus text exposition format version 0.0.4.
pub const METRICS_CONTENT_TYPE: &str = "text/plain; version=0.0.4; charset=utf-8";

/// Histogram bucket boundaries for `rf_http_request_duration_seconds`.
pub const HTTP_DURATION_BUCKETS: [f64; 8] = [0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0];

/// Maximum distinct normalized route labels per process; extra routes map to
/// `"other"` so unmatched paths cannot create unbounded series.
pub const MAX_ROUTE_LABELS: usize = 200;

/// Background gauge refresh cadence.
pub const GAUGE_REFRESH_INTERVAL: Duration = Duration::from_secs(60);
/// On-demand scrape cache lifetime; a scrape within this window reuses the
/// most recent gauge refresh attempt.
pub const GAUGE_CACHE_TTL: Duration = Duration::from_secs(15);
/// Upper bound on how long `/metrics` waits for a gauge refresh.
pub const GAUGE_REFRESH_TIMEOUT: Duration = Duration::from_secs(2);

pub const HTTP_REQUESTS_TOTAL: &str = "rf_http_requests_total";
pub const HTTP_REQUEST_DURATION_SECONDS: &str = "rf_http_request_duration_seconds";
pub const REQUEST_LOG_DROPPED_TOTAL: &str = "rf_request_log_dropped_total";
pub const SOURCES_ENABLED_TOTAL: &str = "rf_sources_enabled_total";
pub const SOURCES_STALE_TOTAL: &str = "rf_sources_stale_total";
pub const WORKERS_TOTAL: &str = "rf_workers_total";
pub const INGEST_RUNS_24H: &str = "rf_ingest_runs_24h";
pub const ALERT_EVENTS_PENDING_TOTAL: &str = "rf_alert_events_pending_total";
/// Latest successful backup timestamp per kind, sourced from the append-only
/// `backup_runs` table (migration 0057). A kind without any successful run
/// reports `0` so `RfBackupLastSuccessStale` also fires for never-succeeded
/// backups instead of silently omitting the series.
pub const BACKUP_LAST_SUCCESS_METRIC: &str = "rf_backup_last_success_timestamp_seconds";

/// Worker health labels aligned with `/admin/workers` and `/admin/slo`.
pub const WORKER_STATES: [&str; 4] = ["healthy", "unhealthy", "unknown", "never_run"];
/// `ingest_runs.status` values in the 24-hour window.
pub const INGEST_STATUSES: [&str; 3] = ["RUNNING", "SUCCEEDED", "FAILED"];

const ALLOWED_METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
const OTHER_ROUTE: &str = "other";

static RECORDER: OnceLock<PrometheusHandle> = OnceLock::new();
static INSTALL_LOCK: Mutex<()> = Mutex::new(());

/// Install the process-wide Prometheus recorder once, or return the existing
/// handle. Safe to call repeatedly (for example from parallel tests).
pub fn install_recorder() -> anyhow::Result<PrometheusHandle> {
    if let Some(handle) = RECORDER.get() {
        return Ok(handle.clone());
    }

    let _guard = INSTALL_LOCK
        .lock()
        .map_err(|_| anyhow::anyhow!("metrics recorder install lock poisoned"))?;
    if let Some(handle) = RECORDER.get() {
        return Ok(handle.clone());
    }

    let builder = PrometheusBuilder::new()
        .set_buckets(&HTTP_DURATION_BUCKETS)
        .map_err(|error| anyhow::anyhow!("invalid Prometheus histogram buckets: {error}"))?;
    let handle = builder
        .install_recorder()
        .map_err(|error| anyhow::anyhow!("failed to install Prometheus recorder: {error}"))?;
    let _ = RECORDER.set(handle.clone());
    Ok(handle)
}

/// Per-`AppState` metrics wiring: the recorder handle, normalized route
/// cardinality tracker, and gauge refresh cache.
#[derive(Clone)]
pub struct MetricsState {
    handle: PrometheusHandle,
    route_labels: Arc<Mutex<RouteLabelTracker>>,
    gauge_cache: Arc<GaugeCache>,
    gauge_refresh_enabled: bool,
    gauge_refresh_timeout: Duration,
}

struct RouteLabelTracker {
    seen: HashSet<String>,
    limit: usize,
}

impl RouteLabelTracker {
    fn new(limit: usize) -> Self {
        Self {
            seen: HashSet::new(),
            limit: limit.max(1),
        }
    }

    fn label_for(&mut self, normalized: &str) -> String {
        if self.seen.contains(normalized) {
            return normalized.to_string();
        }
        if self.seen.len() >= self.limit {
            return OTHER_ROUTE.to_string();
        }
        self.seen.insert(normalized.to_string());
        normalized.to_string()
    }
}

struct GaugeCacheState {
    last_attempt: Option<DateTime<Utc>>,
    /// Incremented when an in-flight refresh attempt finishes (including when
    /// it is cancelled by the scrape timeout). Waiters compare this to decide
    /// whether another refresh completed while they waited on `refresh_lock`.
    epoch: u64,
}

struct GaugeCache {
    state: Mutex<GaugeCacheState>,
    refresh_lock: AsyncMutex<()>,
}

impl GaugeCache {
    fn new() -> Self {
        Self {
            state: Mutex::new(GaugeCacheState {
                last_attempt: None,
                epoch: 0,
            }),
            refresh_lock: AsyncMutex::new(()),
        }
    }

    /// Whether the cache is still fresh at the injected clock time. A clock
    /// rollback (negative elapsed) is stale so it cannot pin the cache; the
    /// refresh path then overwrites the timestamp with the rolled-back clock.
    fn is_fresh(&self, now: DateTime<Utc>) -> bool {
        let Ok(state) = self.state.lock() else {
            return true;
        };
        state.last_attempt.is_some_and(|previous| {
            now.signed_duration_since(previous)
                .to_std()
                .is_ok_and(|elapsed| elapsed < GAUGE_CACHE_TTL)
        })
    }

    fn mark_attempt(&self, now: DateTime<Utc>) {
        if let Ok(mut state) = self.state.lock() {
            state.last_attempt = Some(now);
        }
    }

    #[cfg(test)]
    fn latest_attempt(&self) -> Option<DateTime<Utc>> {
        self.state.lock().ok().and_then(|state| state.last_attempt)
    }

    fn epoch(&self) -> u64 {
        self.state.lock().map(|state| state.epoch).unwrap_or(0)
    }

    fn finish_attempt(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.epoch = state.epoch.wrapping_add(1);
        }
    }
}

/// Marks a refresh attempt complete even if its future is dropped by the
/// scrape timeout, so waiters queued on the lock skip a duplicate refresh.
struct GaugeAttemptGuard<'a> {
    cache: &'a GaugeCache,
}

impl Drop for GaugeAttemptGuard<'_> {
    fn drop(&mut self) {
        self.cache.finish_attempt();
    }
}

impl MetricsState {
    pub fn new(handle: PrometheusHandle) -> Self {
        Self::with_route_limit(handle, MAX_ROUTE_LABELS)
    }

    /// Test/construction hook with an explicit route label cap.
    pub fn with_route_limit(handle: PrometheusHandle, limit: usize) -> Self {
        Self {
            handle,
            route_labels: Arc::new(Mutex::new(RouteLabelTracker::new(limit))),
            gauge_cache: Arc::new(GaugeCache::new()),
            gauge_refresh_enabled: true,
            gauge_refresh_timeout: GAUGE_REFRESH_TIMEOUT,
        }
    }

    /// Test seam: keep the HTTP middleware and dropped counter active while
    /// skipping database gauge refresh so pure HTTP tests do not touch the
    /// database.
    pub fn without_gauge_refresh(mut self) -> Self {
        self.gauge_refresh_enabled = false;
        self
    }

    /// Test seam: override the per-scrape gauge refresh timeout.
    pub fn with_gauge_refresh_timeout(mut self, timeout: Duration) -> Self {
        self.gauge_refresh_timeout = timeout;
        self
    }

    pub fn handle(&self) -> &PrometheusHandle {
        &self.handle
    }

    fn route_label(&self, normalized: &str) -> String {
        match self.route_labels.lock() {
            Ok(mut tracker) => tracker.label_for(normalized),
            Err(_) => OTHER_ROUTE.to_string(),
        }
    }

    /// Refresh database gauges when the 15-second cache is empty/expired.
    /// Both the cache timestamp and gauge queries use the injected `now` so
    /// tests are deterministic. The attempt timestamp is recorded before
    /// running queries so a database outage does not turn every scrape into a
    /// fresh burst of failing queries.
    pub async fn refresh_gauges_if_stale(&self, pool: &PgPool, now: DateTime<Utc>) {
        self.refresh_gauges_with(now, |attempt_at| async move {
            refresh_gauges_at(pool, attempt_at).await
        })
        .await;
    }

    async fn refresh_gauges_with<F, Fut>(&self, now: DateTime<Utc>, refresh: F)
    where
        F: FnOnce(DateTime<Utc>) -> Fut,
        Fut: std::future::Future<Output = ()>,
    {
        if !self.gauge_refresh_enabled {
            return;
        }
        // Capture the completion epoch before the freshness check so a refresh
        // that finishes while this scrape waits behind it is detected even
        // when our timestamp is older than the cached one (clock rollback).
        let observed_epoch = self.gauge_cache.epoch();
        if self.gauge_cache.is_fresh(now) {
            return;
        }
        let _guard = self.gauge_cache.refresh_lock.lock().await;
        // Only one queued waiter needs to refresh; skip if another attempt
        // completed while waiting. Otherwise record this attempt at the
        // actual (possibly rolled-back) clock time and refresh, overwriting
        // the old timestamp.
        if self.gauge_cache.epoch() != observed_epoch {
            return;
        }
        self.gauge_cache.mark_attempt(now);
        let _attempt_guard = GaugeAttemptGuard {
            cache: &self.gauge_cache,
        };
        refresh(now).await;
    }
}

/// Constant-time token comparison used for bearer-token verification.
///
/// Both inputs are hashed to fixed-size SHA-256 digests before folding over
/// exactly 32 bytes, so comparison work does not depend on input lengths or
/// leak the expected token length via early exit.
pub fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    let left_digest = Sha256::digest(left);
    let right_digest = Sha256::digest(right);
    let mut difference = 0u8;
    for (left_byte, right_byte) in left_digest.iter().zip(right_digest.iter()) {
        difference |= left_byte ^ right_byte;
    }
    difference == 0
}

/// Whether an `Authorization` header carries the exact `Bearer <expected>`
/// token. The auth scheme is matched case-insensitively and runs of spaces
/// between the scheme and token are accepted per RFC 7235.
pub fn bearer_token_matches(header: Option<&HeaderValue>, expected: &str) -> bool {
    let Some(header) = header else {
        return false;
    };
    let Ok(value) = header.to_str() else {
        return false;
    };
    let mut parts = value.trim().split(' ').filter(|part| !part.is_empty());
    let Some(scheme) = parts.next() else {
        return false;
    };
    let Some(token) = parts.next() else {
        return false;
    };
    if parts.next().is_some() {
        return false;
    }
    scheme.eq_ignore_ascii_case("bearer") && constant_time_eq(token.as_bytes(), expected.as_bytes())
}

fn normalized_method(method: &Method) -> &'static str {
    let value = method.as_str();
    if !ALLOWED_METHODS.contains(&value) {
        return "OTHER";
    }
    match value {
        "GET" => "GET",
        "POST" => "POST",
        "PUT" => "PUT",
        "PATCH" => "PATCH",
        "DELETE" => "DELETE",
        "HEAD" => "HEAD",
        "OPTIONS" => "OPTIONS",
        _ => "OTHER",
    }
}

fn normalized_route_label(path: &str) -> String {
    let normalized = normalize_route(path);
    if normalized.is_empty() {
        "/".to_string()
    } else {
        normalized
    }
}

/// Outermost HTTP middleware (installed in `lib.rs`): records request count
/// and duration for every response except `/metrics` itself. It never reads
/// the request body, never records query/headers/IP/user data, and never
/// changes the status, headers, or body of the downstream response.
pub async fn metrics_middleware(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let Some(metrics) = state
        .metrics
        .as_ref()
        .filter(|_| state.config.metrics_active())
    else {
        return next.run(request).await;
    };

    let path = request.uri().path().to_string();
    if path == "/metrics" {
        return next.run(request).await;
    }

    let method = normalized_method(request.method());
    let started = Instant::now();
    let response = next.run(request).await;
    let duration = started.elapsed().as_secs_f64();
    let route = metrics.route_label(&normalized_route_label(&path));
    let method = method.to_string();
    let status = response.status().as_u16().to_string();

    counter!(
        HTTP_REQUESTS_TOTAL,
        "method" => method.clone(),
        "route" => route.clone(),
        "status" => status
    )
    .increment(1);
    histogram!(
        HTTP_REQUEST_DURATION_SECONDS,
        "method" => method,
        "route" => route
    )
    .record(duration);

    response
}

fn metrics_not_found() -> Response {
    let mut response = ApiError::not_found("not found").into_response();
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn unauthorized_response() -> Response {
    let mut response =
        ApiError::unauthorized("invalid or missing metrics bearer token").into_response();
    response.headers_mut().insert(
        WWW_AUTHENTICATE,
        HeaderValue::from_static("Bearer realm=\"metrics\""),
    );
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn metrics_method_not_allowed() -> Response {
    let mut response = ApiError::method_not_allowed("method not allowed").into_response();
    response
        .headers_mut()
        .insert(ALLOW, HeaderValue::from_static("GET"));
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// `GET /metrics` handler. Mounted on the public router outside auth/CSRF.
/// Disabled/unconfigured metrics return `404` for every method first; once a
/// token is configured, non-GET methods (including `HEAD`) are rejected with
/// `405` before auth so axum's implicit GET-for-HEAD fallback cannot execute
/// the handler.
pub async fn metrics_handler(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    let Some(expected_token) = state.config.metrics_token() else {
        return metrics_not_found();
    };
    if method != Method::GET {
        return metrics_method_not_allowed();
    }
    if !bearer_token_matches(headers.get(AUTHORIZATION), expected_token) {
        return unauthorized_response();
    }

    let Some(metrics) = state.metrics.as_ref() else {
        tracing::error!("metrics endpoint is configured but the recorder is not initialized");
        let mut response =
            ApiError::service_unavailable_with_code("metrics_unavailable", "metrics unavailable")
                .into_response();
        response
            .headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        return response;
    };

    refresh_gauges_with_timeout(&state, metrics).await;
    update_dropped_gauge(&state.request_log);

    let body = metrics.handle.render();
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, METRICS_CONTENT_TYPE)
        .header(CACHE_CONTROL, "no-store")
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn update_dropped_gauge(request_log: &RequestLogHandle) {
    // The handle's dropped count is a monotonic process-lifetime counter, so
    // publish it as a Prometheus counter (`absolute` only moves it forward).
    counter!(REQUEST_LOG_DROPPED_TOTAL).absolute(request_log.dropped());
}

async fn refresh_gauges_with_timeout(state: &AppState, metrics: &MetricsState) {
    match tokio::time::timeout(
        metrics.gauge_refresh_timeout,
        metrics.refresh_gauges_if_stale(&state.db, Utc::now()),
    )
    .await
    {
        Ok(()) => {}
        Err(_) => tracing::error!(
            operation = "metrics_gauges",
            "metrics gauge refresh timed out"
        ),
    }
}

/// Spawn the background gauge updater. It ticks immediately and then every 60
/// seconds (`GAUGE_REFRESH_INTERVAL`); database errors are logged and never
/// terminate the task or the process.
pub fn spawn_gauge_updater(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(GAUGE_REFRESH_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            let Some(metrics) = state
                .metrics
                .as_ref()
                .filter(|_| state.config.metrics_active())
            else {
                break;
            };
            update_dropped_gauge(&state.request_log);
            refresh_gauges_with_timeout(&state, metrics).await;
        }
    })
}

fn log_gauge_error(operation: &'static str, error: impl std::fmt::Display) {
    tracing::error!(operation, error = %error, "metrics gauge query failed");
}

#[derive(Debug, sqlx::FromRow)]
struct IngestStatusRow {
    status: String,
    runs: i64,
}

/// Refresh all database gauges at the supplied clock time. Each query is
/// independent: a failure is logged and only skips the gauges it feeds.
pub async fn refresh_gauges_at(pool: &PgPool, now: DateTime<Utc>) {
    refresh_source_gauges(pool, now).await;
    refresh_worker_gauges(pool, now).await;
    refresh_ingest_gauges(pool, now).await;
    refresh_alert_gauges(pool).await;
    collect_backup_gauges(pool, now).await;
}

async fn refresh_source_gauges(pool: &PgPool, now: DateTime<Utc>) {
    let rows = match sqlx::query_as::<_, crate::db::slo::SourceRow>(crate::db::slo::SOURCES_SQL)
        .bind(crate::db::slo::SOURCE_STALE_AFTER_FALLBACK_SECS)
        .fetch_all(pool)
        .await
    {
        Ok(rows) => rows,
        Err(error) => {
            log_gauge_error("sources", error);
            return;
        }
    };

    let enabled = rows.len() as f64;
    let stale = rows
        .iter()
        .filter(|row| {
            crate::db::slo::source_state(
                row.last_success_at,
                row.last_attempt_at,
                row.stale_after_secs,
                now,
            ) == "STALE"
        })
        .count() as f64;
    gauge!(SOURCES_ENABLED_TOTAL).set(enabled);
    gauge!(SOURCES_STALE_TOTAL).set(stale);
}

async fn refresh_worker_gauges(pool: &PgPool, now: DateTime<Utc>) {
    let response = match crate::db::live::list_workers_at(
        pool,
        &crate::db::live::WorkerFilters::default(),
        now,
    )
    .await
    {
        Ok(response) => response,
        Err(error) => {
            log_gauge_error("workers", error);
            return;
        }
    };

    let mut healthy = 0i64;
    let mut unhealthy = 0i64;
    let mut unknown = 0i64;
    let mut never_run = 0i64;
    for worker in response.workers {
        if !worker.has_run {
            never_run += 1;
        } else {
            match worker.healthy {
                Some(true) => healthy += 1,
                Some(false) => unhealthy += 1,
                None => unknown += 1,
            }
        }
    }
    let counts = [healthy, unhealthy, unknown, never_run];
    for (state, count) in WORKER_STATES.iter().zip(counts) {
        gauge!(WORKERS_TOTAL, "state" => (*state).to_string()).set(count as f64);
    }
}

async fn refresh_ingest_gauges(pool: &PgPool, now: DateTime<Utc>) {
    let rows = match sqlx::query_as::<_, IngestStatusRow>(
        "SELECT status, count(*) AS runs
         FROM ingest_runs
         WHERE started_at >= $1::timestamptz - ($2::bigint * INTERVAL '1 hour')
         GROUP BY status",
    )
    .bind(now)
    .bind(crate::db::slo::INGEST_WINDOW_HOURS)
    .fetch_all(pool)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            log_gauge_error("ingest_runs", error);
            return;
        }
    };

    let mut running = 0i64;
    let mut succeeded = 0i64;
    let mut failed = 0i64;
    for row in rows {
        match row.status.as_str() {
            "RUNNING" => running = row.runs,
            "SUCCEEDED" => succeeded = row.runs,
            "FAILED" => failed = row.runs,
            _ => {}
        }
    }
    for (status, value) in [
        ("RUNNING", running),
        ("SUCCEEDED", succeeded),
        ("FAILED", failed),
    ] {
        gauge!(INGEST_RUNS_24H, "status" => status).set(value as f64);
    }
}

async fn refresh_alert_gauges(pool: &PgPool) {
    match sqlx::query_scalar::<_, i64>("SELECT count(*) FROM alert_events WHERE status = 'PENDING'")
        .fetch_one(pool)
        .await
    {
        Ok(pending) => gauge!(ALERT_EVENTS_PENDING_TOTAL).set(pending as f64),
        Err(error) => log_gauge_error("alert_events_pending", error),
    }
}

/// Collect `rf_backup_last_success_timestamp_seconds{kind}` from `backup_runs`.
///
/// Only SUCCESS rows with a `finished_at` participate; the newest one per kind
/// wins. Both `POSTGIS` and `SEAWEEDFS` always emit a series: a kind with no
/// successful run reports `0` so the stale-backup alert catches a never-working
/// backup job. Any query error is logged and skips these gauges like the other
/// best-effort database gauges.
pub async fn collect_backup_gauges(pool: &PgPool, _now: DateTime<Utc>) {
    let rows = match sqlx::query_as::<_, crate::db::backup_runs::BackupRunRow>(
        crate::db::backup_runs::LATEST_SUCCESS_SQL,
    )
    .fetch_all(pool)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            log_gauge_error("backup_runs", error);
            return;
        }
    };

    for kind in crate::db::backup_runs::BACKUP_KINDS {
        let latest = rows
            .iter()
            .find(|row| row.backup_kind == kind)
            .and_then(|row| row.finished_at);
        match latest {
            Some(timestamp) => record_backup_last_success(kind, timestamp),
            None => {
                gauge!(BACKUP_LAST_SUCCESS_METRIC, "kind" => kind.to_string()).set(0.0);
            }
        }
    }
}

/// Record the latest successful backup timestamp for `kind`. The alert rule in
/// `deploy/prometheus/alerts.yml` fires when `time() - timestamp > 93600`.
pub fn record_backup_last_success(kind: &str, timestamp: DateTime<Utc>) {
    gauge!(
        BACKUP_LAST_SUCCESS_METRIC,
        "kind" => kind.to_string()
    )
    .set(timestamp.timestamp() as f64);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_label_tracker_caps_distinct_routes_and_reuses_existing_labels() {
        let mut tracker = RouteLabelTracker::new(2);
        assert_eq!(tracker.label_for("/one"), "/one");
        assert_eq!(tracker.label_for("/one"), "/one");
        assert_eq!(tracker.label_for("/two"), "/two");
        assert_eq!(tracker.label_for("/three"), "other");
        assert_eq!(tracker.label_for("/one"), "/one");
        assert_eq!(tracker.seen.len(), 2);
    }

    #[test]
    fn bearer_token_matches_requires_exact_bearer_scheme_and_token() {
        let header = |value: &str| HeaderValue::from_str(value).expect("header value");
        assert!(bearer_token_matches(
            Some(&header("Bearer secret")),
            "secret"
        ));
        assert!(bearer_token_matches(
            Some(&header("bearer secret")),
            "secret"
        ));
        assert!(bearer_token_matches(
            Some(&header("Bearer   secret")),
            "secret"
        ));
        assert!(bearer_token_matches(
            Some(&header("  Bearer secret  ")),
            "secret"
        ));
        assert!(!bearer_token_matches(None, "secret"));
        assert!(!bearer_token_matches(
            Some(&header("Basic secret")),
            "secret"
        ));
        assert!(!bearer_token_matches(
            Some(&header("Bearer secret2")),
            "secret"
        ));
        assert!(!bearer_token_matches(Some(&header("Bearer")), "secret"));
        assert!(!bearer_token_matches(
            Some(&header("Bearer secret extra")),
            "secret"
        ));
        assert!(!bearer_token_matches(
            Some(&header("Bearer\tsecret")),
            "secret"
        ));
    }

    #[test]
    fn gauge_cache_freshness_uses_injected_clock_with_15s_ttl() {
        use chrono::TimeZone;

        let cache = GaugeCache::new();
        let now = Utc
            .with_ymd_and_hms(2026, 12, 18, 12, 0, 0)
            .single()
            .expect("timestamp");
        assert!(!cache.is_fresh(now), "empty cache must refresh");
        cache.mark_attempt(now);
        assert!(cache.is_fresh(now));
        assert!(cache.is_fresh(now + chrono::Duration::seconds(14)));
        assert!(cache.is_fresh(now + chrono::Duration::milliseconds(14_999)));
        assert!(
            !cache.is_fresh(now + chrono::Duration::seconds(15)),
            "15s boundary must refresh"
        );
        assert!(!cache.is_fresh(now + chrono::Duration::seconds(30)));
        assert!(
            !cache.is_fresh(now - chrono::Duration::seconds(1)),
            "clock rollback must not pin the cache"
        );
    }

    #[tokio::test]
    async fn gauge_cache_rollback_refreshes_and_overwrites_timestamp() {
        use chrono::TimeZone;
        use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

        let handle = install_recorder().expect("install recorder");
        let state = MetricsState::new(handle);
        let t0 = Utc
            .with_ymd_and_hms(2026, 12, 18, 12, 0, 0)
            .single()
            .expect("timestamp");

        let calls = Arc::new(AtomicUsize::new(0));
        let seen_at = Arc::new(AtomicI64::new(0));
        let first_calls = Arc::clone(&calls);
        state
            .refresh_gauges_with(t0, |at| async move {
                first_calls.fetch_add(1, Ordering::SeqCst);
                let _ = at;
            })
            .await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(state.gauge_cache.latest_attempt(), Some(t0));

        // Rolling the clock back makes the cache immediately stale.
        let rolled_back = t0 - chrono::Duration::seconds(5);
        assert!(state.gauge_cache.is_fresh(t0));
        assert!(!state.gauge_cache.is_fresh(rolled_back));

        let rollback_calls = Arc::clone(&calls);
        let rollback_at = Arc::clone(&seen_at);
        state
            .refresh_gauges_with(rolled_back, |at| async move {
                rollback_calls.fetch_add(1, Ordering::SeqCst);
                rollback_at.store(at.timestamp(), Ordering::SeqCst);
            })
            .await;
        assert_eq!(
            calls.load(Ordering::SeqCst),
            2,
            "rollback must trigger a refresh"
        );
        assert_eq!(
            seen_at.load(Ordering::SeqCst),
            rolled_back.timestamp(),
            "refresh queries must use the rolled-back clock"
        );
        assert_eq!(
            state.gauge_cache.latest_attempt(),
            Some(rolled_back),
            "rollback refresh must overwrite the cached timestamp"
        );

        // Freshness now follows the rolled-back timestamp, not the old one.
        let fresh = rolled_back + chrono::Duration::seconds(14);
        let fresh_calls = Arc::clone(&calls);
        state
            .refresh_gauges_with(fresh, |_at| async move {
                fresh_calls.fetch_add(1, Ordering::SeqCst);
            })
            .await;
        assert_eq!(
            calls.load(Ordering::SeqCst),
            2,
            "cache must stay fresh for 15s after the rolled-back refresh"
        );
        assert!(
            !state
                .gauge_cache
                .is_fresh(rolled_back + chrono::Duration::seconds(15))
        );

        let expired = rolled_back + chrono::Duration::seconds(15);
        let expired_calls = Arc::clone(&calls);
        state
            .refresh_gauges_with(expired, |_at| async move {
                expired_calls.fetch_add(1, Ordering::SeqCst);
            })
            .await;
        assert_eq!(
            calls.load(Ordering::SeqCst),
            3,
            "15s after the rolled-back attempt must refresh again"
        );
        assert_eq!(state.gauge_cache.latest_attempt(), Some(expired));
    }

    #[test]
    fn method_normalization_caps_unknown_methods() {
        assert_eq!(normalized_method(&Method::GET), "GET");
        assert_eq!(normalized_method(&Method::POST), "POST");
        assert_eq!(
            normalized_method(&Method::from_bytes(b"BREW").expect("method")),
            "OTHER"
        );
    }

    #[tokio::test]
    async fn concurrent_older_timestamp_does_not_refresh_behind_newer_scrape() {
        use chrono::TimeZone;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let handle = install_recorder().expect("install recorder");
        let state = MetricsState::new(handle);
        let newer = Utc
            .with_ymd_and_hms(2026, 12, 18, 12, 0, 5)
            .single()
            .expect("timestamp");
        let older = newer - chrono::Duration::seconds(5);

        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let first_state = state.clone();
        let first = tokio::spawn(async move {
            first_state
                .refresh_gauges_with(newer, |_at| async move {
                    let _ = started_tx.send(());
                    let _ = release_rx.await;
                })
                .await;
        });
        started_rx.await.expect("first refresh entered");

        let second_calls = Arc::new(AtomicUsize::new(0));
        let (second_entered_tx, mut second_entered_rx) = tokio::sync::oneshot::channel();
        let calls = Arc::clone(&second_calls);
        let second_state = state.clone();
        let second = tokio::spawn(async move {
            second_state
                .refresh_gauges_with(older, |_at| async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    let _ = second_entered_tx.send(());
                })
                .await;
        });
        assert!(
            tokio::time::timeout(Duration::from_millis(25), &mut second_entered_rx)
                .await
                .is_err(),
            "older scrape must wait behind the in-flight newer refresh"
        );
        release_tx.send(()).expect("release first refresh");
        first.await.expect("first refresh join");
        second.await.expect("second refresh join");

        assert_eq!(
            second_calls.load(Ordering::SeqCst),
            0,
            "older concurrent timestamp must not trigger a duplicate refresh"
        );
        assert_eq!(
            state.gauge_cache.latest_attempt(),
            Some(newer),
            "older timestamp must not move the cached attempt backwards"
        );
    }
}
