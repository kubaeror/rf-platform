//! API and live-worker health monitoring.
//!
//! The health loop probes the API's `/health` and `/ready` endpoints and reads
//! `worker_heartbeats`. It keeps the last observed state in memory and sends an
//! admin alert only when a component changes between healthy and unhealthy.
//! Admin webhook URLs and the Telegram bot token are never logged; delivery
//! failures are described by status or a generic transport reason only.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use anyhow::Context;
use chrono::{DateTime, Utc};
use reqwest::Client;
use serde_json::json;
use sqlx::PgPool;

use crate::config::Config;
use crate::delivery::{DISCORD_MESSAGE_LIMIT, TELEGRAM_MESSAGE_LIMIT, truncate_utf16};

/// Timeout for one API health probe.
pub const HEALTH_TIMEOUT: Duration = Duration::from_secs(5);
/// Timeout for one admin health alert request.
pub const ADMIN_ALERT_TIMEOUT: Duration = Duration::from_secs(10);
/// Timeout for the external dead-man switch ping.
pub const HEALTHCHECK_TIMEOUT: Duration = Duration::from_secs(5);
/// Grace added beyond two expected worker intervals before a heartbeat is stale.
pub const HEALTH_GRACE_SECS: u64 = 60;
/// Reserved state key for the API probes.
pub const API_STATE_KEY: &str = "api";
/// Prefix for per-source ingest state keys, for example `ingest:RRL`.
pub const INGEST_STATE_PREFIX: &str = "ingest:";

const TELEGRAM_API_BASE: &str = "https://api.telegram.org";

const WORKER_HEARTBEATS_SQL: &str = r"
SELECT worker, status, expected_interval_secs, last_success_at
FROM worker_heartbeats
ORDER BY worker
";

const INGEST_RUNS_SQL: &str = r"
SELECT DISTINCT ON (source_type)
       source_type, status, started_at, finished_at
FROM ingest_runs
ORDER BY source_type, started_at DESC, id DESC
";

/// In-memory health state shared by every health pass.
///
/// The default assumes components are healthy until the first observation says
/// otherwise. That avoids a failure alert for every component at process
/// startup, before any probe has run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthState {
    /// Whether both API probes succeeded on the last pass.
    pub api_ok: bool,
    /// Last observed health per worker name.
    pub workers: HashMap<String, bool>,
    /// Last observed health per ingest source, keyed by `Source::as_str()`
    /// (without the `ingest:` state-key prefix).
    pub ingests: HashMap<String, bool>,
    /// Workers whose heartbeat is not usable yet (no success or no interval).
    /// Kept so the unknown state is logged once instead of every pass.
    unknown_workers: HashSet<String>,
    /// Whether the missing-Telegram-token warning was already emitted.
    warned_missing_telegram_token: bool,
}

impl Default for HealthState {
    fn default() -> Self {
        Self {
            api_ok: true,
            workers: HashMap::new(),
            ingests: HashMap::new(),
            unknown_workers: HashSet::new(),
            warned_missing_telegram_token: false,
        }
    }
}

/// Whether a worker heartbeat age is still within its freshness window.
///
/// A worker is stale once its last successful run is older than
/// `expected_interval_secs * 2 + 60`. A quiet SondeHub stream with a 120 s
/// interval is therefore healthy at 30 s and up to 300 s.
pub fn worker_is_healthy(age_secs: u64, expected_interval_secs: u64) -> bool {
    age_secs <= stale_after_secs(expected_interval_secs)
}

fn stale_after_secs(expected_interval_secs: u64) -> u64 {
    expected_interval_secs
        .saturating_mul(2)
        .saturating_add(HEALTH_GRACE_SECS)
}

/// Record an observation and report whether it is a state transition.
///
/// `"api"` is reserved for the API probes; keys starting with `"ingest:"` are
/// ingest sources; every other key is a worker name. A worker or source seen for
/// the first time is assumed healthy, so an unhealthy first observation alerts
/// but a healthy one does not.
pub fn should_alert(state: &mut HealthState, key: &str, healthy: bool) -> bool {
    if key == API_STATE_KEY {
        let changed = state.api_ok != healthy;
        state.api_ok = healthy;
        return changed;
    }

    if let Some(source) = key.strip_prefix(INGEST_STATE_PREFIX) {
        let previous = state
            .ingests
            .insert(source.to_string(), healthy)
            .unwrap_or(true);
        return previous != healthy;
    }

    let previous = state
        .workers
        .insert(key.to_string(), healthy)
        .unwrap_or(true);
    previous != healthy
}

/// One API probe result.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Probe {
    ok: bool,
    detail: String,
}

/// One worker's derived health for a single pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WorkerObservation {
    healthy: bool,
    age_secs: u64,
    stale_after_secs: u64,
}

#[derive(Debug, sqlx::FromRow)]
struct WorkerHeartbeatRow {
    worker: String,
    status: String,
    expected_interval_secs: Option<i32>,
    last_success_at: Option<DateTime<Utc>>,
}

/// Classification of one source's newest ingest run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IngestHealth {
    /// Newest successful run is within the staleness window.
    Healthy,
    /// Newest run is `RUNNING` and still within the running limit.
    Running,
    /// The source has no ingest run at all.
    Missing,
    /// Newest run is `RUNNING` past the running limit.
    RunningTooLong,
    /// Newest run has a status other than `SUCCEEDED` or `RUNNING`.
    NotSucceeded,
    /// Newest run succeeded but is older than the staleness window.
    Stale,
}

impl IngestHealth {
    /// A run in progress is healthy until it exceeds the running limit.
    fn is_healthy(self) -> bool {
        matches!(self, Self::Healthy | Self::Running)
    }
}

/// One ingest run's derived health for a single pass.
#[derive(Debug, Clone, PartialEq, Eq)]
struct IngestObservation {
    health: IngestHealth,
    age_secs: Option<u64>,
    stale_after_secs: u64,
    running_max_secs: u64,
}

#[derive(Debug, sqlx::FromRow)]
struct IngestRunRow {
    source_type: String,
    status: String,
    started_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
}

/// Run one health check, then ping the external dead-man switch.
///
/// API failures are observations, not errors: an unreachable API produces an
/// unhealthy state and a transition alert, while a database error aborts the
/// pass so the next loop iteration retries. API observations are recorded and
/// reported before the heartbeat query, so a database failure cannot discard
/// an API transition. If no admin channel is configured the transition is
/// logged and the pass still succeeds.
///
/// The dead-man ping is sent after every completed pass, including a pass that
/// returned an error, because the process is still alive and its liveness is
/// exactly what the external monitor tracks. A ping failure only logs a
/// warning and never changes the pass result.
pub async fn run_health(
    pool: &PgPool,
    client: &Client,
    config: &Config,
    state: &mut HealthState,
) -> anyhow::Result<()> {
    let result = run_health_pass(pool, client, config, state).await;
    ping_dead_man_switch(client, config).await;
    result
}

/// Run one health pass and return its result.
async fn run_health_pass(
    pool: &PgPool,
    client: &Client,
    config: &Config,
    state: &mut HealthState,
) -> anyhow::Result<()> {
    warn_missing_telegram_token(config, state);

    let (health, ready) = probe_api(client, config).await;
    let api_ok = health.ok && ready.ok;

    // Update the API observation before reading worker heartbeats. If the
    // database query fails, deliver the transition now instead of losing it;
    // the state is already updated so the next pass will not repeat it.
    let mut transitions = Vec::new();
    if should_alert(state, API_STATE_KEY, api_ok) {
        transitions.push(if api_ok {
            "✅ Zdrowie przywrócone: API odpowiada.".to_string()
        } else {
            api_failure_message(&health, &ready)
        });
    }

    let workers: Vec<WorkerHeartbeatRow> =
        match sqlx::query_as(WORKER_HEARTBEATS_SQL).fetch_all(pool).await {
            Ok(workers) => workers,
            Err(error) => {
                deliver_transitions(client, config, &transitions).await;
                return Err(error).context("loading worker heartbeats");
            }
        };
    let now = Utc::now();

    for row in &workers {
        match observe_worker(row, now) {
            Some(observation) => {
                state.unknown_workers.remove(&row.worker);
                if should_alert(state, &row.worker, observation.healthy) {
                    transitions.push(worker_transition_message(row, &observation));
                }
            }
            None => {
                if state.unknown_workers.insert(row.worker.clone()) {
                    tracing::info!(
                        worker = %row.worker,
                        "worker heartbeat has no usable success yet; health is unknown"
                    );
                }
            }
        }
    }

    let current_workers: HashSet<&str> = workers.iter().map(|row| row.worker.as_str()).collect();
    state
        .workers
        .retain(|worker, _| current_workers.contains(worker.as_str()));
    state
        .unknown_workers
        .retain(|worker| current_workers.contains(worker.as_str()));

    let ingest_runs: Vec<IngestRunRow> = if config.ingest_sources.is_empty() {
        // `WATCHDOG_INGEST_SOURCES=none` disables ingest monitoring without
        // reading ingest_runs at all.
        Vec::new()
    } else {
        match sqlx::query_as(INGEST_RUNS_SQL).fetch_all(pool).await {
            Ok(runs) => runs,
            Err(error) => {
                deliver_transitions(client, config, &transitions).await;
                return Err(error).context("loading ingest runs");
            }
        }
    };

    for source in &config.ingest_sources {
        let row = ingest_runs.iter().find(|row| row.source_type == *source);
        let observation = observe_ingest(
            row,
            now,
            config.ingest_stale_after,
            config.ingest_running_max,
        );
        tracing::debug!(
            source = %source,
            status = row.map_or("MISSING", |row| row.status.as_str()),
            age_secs = ?observation.age_secs,
            finished_at = ?row.and_then(|row| row.finished_at),
            state = ?observation.health,
            healthy = observation.health.is_healthy(),
            "ingest health observation"
        );
        if should_alert(
            state,
            &format!("{INGEST_STATE_PREFIX}{source}"),
            observation.health.is_healthy(),
        ) {
            transitions.push(ingest_transition_message(source, row, &observation));
        }
    }
    state
        .ingests
        .retain(|source, _| config.ingest_sources.contains(source));

    if transitions.is_empty() {
        tracing::debug!(
            api_ok,
            workers = workers.len(),
            ingests = config.ingest_sources.len(),
            "health check complete"
        );
        return Ok(());
    }

    deliver_transitions(client, config, &transitions).await;
    Ok(())
}

/// Ping the external dead-man switch, if configured.
///
/// The URL may embed a monitor token, so failures are logged by reason or HTTP
/// status only; the URL is never part of a log line. A failed ping must not
/// fail the health pass: the local process is still alive, and the external
/// monitor intentionally alerts when pings stop arriving.
async fn ping_dead_man_switch(client: &Client, config: &Config) {
    let Some(url) = config.healthcheck_url.as_deref() else {
        return;
    };

    match client.get(url).timeout(HEALTHCHECK_TIMEOUT).send().await {
        Ok(response) if response.status().is_success() => {
            tracing::debug!("watchdog healthcheck ping delivered");
        }
        Ok(response) => {
            tracing::warn!(
                status = response.status().as_u16(),
                "watchdog healthcheck ping failed"
            );
        }
        Err(error) => {
            tracing::warn!(
                reason = request_failure(&error),
                "watchdog healthcheck ping failed"
            );
        }
    }
}

/// Warn once when a Telegram admin chat is configured without a bot token.
///
/// This is independent of Discord: a working Discord webhook must not hide a
/// silently broken Telegram admin channel.
fn warn_missing_telegram_token(config: &Config, state: &mut HealthState) {
    if state.warned_missing_telegram_token {
        return;
    }
    if config.admin_telegram_chat_id.is_some() && !telegram_configured(config) {
        tracing::warn!("WATCHDOG_ADMIN_TELEGRAM_CHAT_ID is set but TELEGRAM_BOT_TOKEN is missing");
        state.warned_missing_telegram_token = true;
    }
}

/// Deliver one combined transition message, or log why it was not delivered.
async fn deliver_transitions(client: &Client, config: &Config, transitions: &[String]) {
    if transitions.is_empty() {
        return;
    }

    let message = transitions.join("\n");
    if !admin_channel_configured(config) {
        tracing::warn!(
            %message,
            "no admin health alert channel configured; health transition was not delivered"
        );
        return;
    }

    if send_admin_message(client, config, &message).await {
        tracing::info!(
            transitions = transitions.len(),
            "health transition alert delivered"
        );
    } else {
        // The observed transition still counts as reported. Repeating it every
        // minute would violate the no-repeat rule; the failure is logged for
        // operators instead.
        tracing::warn!(
            %message,
            "admin health alert could not be delivered"
        );
    }
}

async fn probe_api(client: &Client, config: &Config) -> (Probe, Probe) {
    let base = config.api_base_url.trim_end_matches('/');
    let health_url = format!("{base}/health");
    let ready_url = format!("{base}/ready");
    let (health, ready) = tokio::join!(probe(client, &health_url), probe(client, &ready_url));
    (health, ready)
}

async fn probe(client: &Client, url: &str) -> Probe {
    match client.get(url).timeout(HEALTH_TIMEOUT).send().await {
        Ok(response) => {
            let status = response.status();
            Probe {
                ok: status.is_success(),
                detail: format!("HTTP {}", status.as_u16()),
            }
        }
        Err(error) => Probe {
            ok: false,
            detail: request_failure(&error).to_string(),
        },
    }
}

/// Classify a transport error without formatting it. `reqwest::Error`'s
/// `Display` includes the request URL, which may contain an admin webhook token.
fn request_failure(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "timeout"
    } else if error.is_connect() {
        "connection failed"
    } else if error.is_decode() {
        "invalid response"
    } else {
        "request failed"
    }
}

/// Derive worker health from `last_success_at` and `status`.
///
/// A single `FAILED` or `DEGRADED` run is tolerated until the freshness window
/// expires, which avoids alerting on transient source errors after a successful
/// run. The current `worker_heartbeats.status` is still shown on the admin page.
///
/// A worker that has never succeeded is normally unknown: treating a missing
/// `last_success_at` as zero would alert immediately on every worker during its
/// normal first start. The exception is a worker whose first run already ended
/// `FAILED` or `DEGRADED` (for example a bad token or invalid configuration):
/// that state is permanently unhealthy and must alert. A missing/non-positive
/// `expected_interval_secs` still makes the freshness of a successful run
/// unknown, so that case is skipped. `None` means "skip this pass".
fn observe_worker(row: &WorkerHeartbeatRow, now: DateTime<Utc>) -> Option<WorkerObservation> {
    let expected_interval_secs = row
        .expected_interval_secs
        .and_then(|value| u64::try_from(value).ok())
        .filter(|value| *value > 0);

    let Some(last_success_at) = row.last_success_at else {
        return matches!(row.status.as_str(), "FAILED" | "DEGRADED").then_some(WorkerObservation {
            healthy: false,
            age_secs: 0,
            stale_after_secs: expected_interval_secs.map(stale_after_secs).unwrap_or(0),
        });
    };

    let expected_interval_secs = expected_interval_secs?;
    let stale_after_secs = stale_after_secs(expected_interval_secs);

    let age_secs = u64::try_from(
        now.signed_duration_since(last_success_at)
            .num_seconds()
            .max(0),
    )
    .unwrap_or(0);

    Some(WorkerObservation {
        healthy: worker_is_healthy(age_secs, expected_interval_secs),
        age_secs,
        stale_after_secs,
    })
}

fn api_failure_message(health: &Probe, ready: &Probe) -> String {
    let mut details = Vec::new();
    if !health.ok {
        details.push(format!("/health: {}", health.detail));
    }
    if !ready.ok {
        details.push(format!("/ready: {}", ready.detail));
    }

    let label = if !health.ok && !ready.ok {
        "API nie odpowiada"
    } else if !health.ok {
        "API /health nie odpowiada"
    } else {
        "API nie jest gotowe"
    };

    format!("🚨 Alert zdrowia: {label} ({}).", details.join(", "))
}

fn worker_transition_message(row: &WorkerHeartbeatRow, observation: &WorkerObservation) -> String {
    if observation.healthy {
        return format!(
            "✅ Zdrowie przywrócone: worker {} zgłasza sukces.",
            row.worker
        );
    }

    let Some(last_success_at) = row.last_success_at else {
        return format!(
            "🚨 Alert zdrowia: worker {} nie ma udanego przebiegu (status {}).",
            row.worker, row.status
        );
    };

    format!(
        "🚨 Alert zdrowia: worker {} nie zgłasza sukcesu od {} s \
         (limit {} s, ostatni sukces: {}).",
        row.worker,
        observation.age_secs,
        observation.stale_after_secs,
        last_success_at.to_rfc3339()
    )
}

/// Derive ingest health from the newest run for a source.
///
/// A missing run is unhealthy. A `RUNNING` run is healthy while it is younger
/// than `running_max` and unhealthy once it exceeds that limit, so a normal
/// long ingest does not alert while a stuck one does. Any other non-`SUCCEEDED`
/// status is unhealthy, and a successful run older than `stale_after` is stale.
/// Only the run's source, status, and age are logged; no resource URL or
/// ingest error text (which may contain source credentials) is read or logged.
fn observe_ingest(
    row: Option<&IngestRunRow>,
    now: DateTime<Utc>,
    stale_after: Duration,
    running_max: Duration,
) -> IngestObservation {
    let stale_after_secs = stale_after.as_secs();
    let running_max_secs = running_max.as_secs();
    let Some(row) = row else {
        return IngestObservation {
            health: IngestHealth::Missing,
            age_secs: None,
            stale_after_secs,
            running_max_secs,
        };
    };

    let age_secs = u64::try_from(
        now.signed_duration_since(row.started_at)
            .num_seconds()
            .max(0),
    )
    .unwrap_or(0);

    let health = match row.status.as_str() {
        "SUCCEEDED" if age_secs <= stale_after_secs => IngestHealth::Healthy,
        "SUCCEEDED" => IngestHealth::Stale,
        "RUNNING" if age_secs <= running_max_secs => IngestHealth::Running,
        "RUNNING" => IngestHealth::RunningTooLong,
        _ => IngestHealth::NotSucceeded,
    };

    IngestObservation {
        health,
        age_secs: Some(age_secs),
        stale_after_secs,
        running_max_secs,
    }
}

fn ingest_transition_message(
    source: &str,
    row: Option<&IngestRunRow>,
    observation: &IngestObservation,
) -> String {
    match observation.health {
        IngestHealth::Healthy => {
            format!("✅ Zdrowie przywrócone: ingest {source} zakończył się sukcesem.")
        }
        IngestHealth::Running => {
            format!("✅ Zdrowie przywrócone: ingest {source} jest w toku (RUNNING).")
        }
        IngestHealth::Missing => {
            format!("🚨 Alert zdrowia: ingest {source} nie ma żadnego przebiegu.")
        }
        IngestHealth::RunningTooLong => format!(
            "🚨 Alert zdrowia: ingest {source} jest w toku od {} s \
             (limit {} s, status RUNNING).",
            observation.age_secs.unwrap_or(0),
            observation.running_max_secs
        ),
        IngestHealth::NotSucceeded => {
            let status = row.map_or("UNKNOWN", |row| row.status.as_str());
            let started_at = row
                .map(|row| row.started_at.to_rfc3339())
                .unwrap_or_else(|| "unknown".to_string());
            format!(
                "🚨 Alert zdrowia: ingest {source} zakończył się statusem {status} \
                 (started_at: {started_at})."
            )
        }
        IngestHealth::Stale => format!(
            "🚨 Alert zdrowia: ingest {source} nie ma sukcesu od {} s \
             (limit {} s).",
            observation.age_secs.unwrap_or(0),
            observation.stale_after_secs
        ),
    }
}

fn admin_channel_configured(config: &Config) -> bool {
    config.admin_discord_webhook.is_some() || telegram_configured(config)
}

fn telegram_configured(config: &Config) -> bool {
    config.admin_telegram_chat_id.is_some()
        && config
            .telegram_bot_token
            .as_deref()
            .is_some_and(|token| !token.trim().is_empty())
}

/// Send one combined transition message to every configured admin channel.
///
/// Returns `true` when at least one channel accepted the message. Both
/// channels are attempted independently so a broken Discord webhook does not
/// suppress the Telegram copy.
async fn send_admin_message(client: &Client, config: &Config, message: &str) -> bool {
    let mut delivered = false;

    if let Some(webhook) = config.admin_discord_webhook.as_deref() {
        let payload = json!({
            "content": truncate_utf16(message, DISCORD_MESSAGE_LIMIT),
            "allowed_mentions": {"parse": []},
        });
        match client
            .post(webhook)
            .timeout(ADMIN_ALERT_TIMEOUT)
            .json(&payload)
            .send()
            .await
        {
            Ok(response) if response.status().is_success() => delivered = true,
            Ok(response) => tracing::warn!(
                channel = "discord",
                status = response.status().as_u16(),
                "admin health alert delivery failed"
            ),
            Err(error) => tracing::warn!(
                channel = "discord",
                reason = request_failure(&error),
                "admin health alert delivery failed"
            ),
        }
    }

    if let Some(chat_id) = config.admin_telegram_chat_id.as_deref()
        && let Some(token) = config
            .telegram_bot_token
            .as_deref()
            .map(str::trim)
            .filter(|token| !token.is_empty())
    {
        let endpoint = format!("{TELEGRAM_API_BASE}/bot{token}/sendMessage");
        let payload = json!({
            "chat_id": chat_id,
            "text": truncate_utf16(message, TELEGRAM_MESSAGE_LIMIT),
            "disable_web_page_preview": true,
        });
        match client
            .post(endpoint)
            .timeout(ADMIN_ALERT_TIMEOUT)
            .json(&payload)
            .send()
            .await
        {
            Ok(response) if response.status().is_success() => delivered = true,
            Ok(response) => tracing::warn!(
                channel = "telegram",
                status = response.status().as_u16(),
                "admin health alert delivery failed"
            ),
            Err(error) => tracing::warn!(
                channel = "telegram",
                reason = request_failure(&error),
                "admin health alert delivery failed"
            ),
        }
    }

    delivered
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use sqlx::postgres::PgPoolOptions;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;
    use tokio::task::JoinHandle;
    use tokio::time::timeout;

    use super::*;

    /// Longest wait for one mock socket read or write.
    const MOCK_IO_TIMEOUT: Duration = Duration::from_secs(5);

    /// In-memory writer used to assert that a warning was actually emitted.
    #[derive(Clone, Default)]
    struct CapturedLogs(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for CapturedLogs {
        fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .expect("captured logs")
                .extend_from_slice(buffer);
            Ok(buffer.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::writer::MakeWriter<'a> for CapturedLogs {
        type Writer = Self;

        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    impl CapturedLogs {
        fn contents(&self) -> String {
            String::from_utf8(self.0.lock().expect("captured logs").clone())
                .expect("captured logs are UTF-8")
        }
    }

    #[test]
    fn quiet_sondehub_heartbeat_stays_healthy() {
        // last_success_at 30 s ago, expected_interval_secs 120 -> healthy
        assert!(worker_is_healthy(30, 120));
    }

    #[test]
    fn health_alert_sends_only_on_transition() {
        let mut state = HealthState::default();
        assert!(should_alert(&mut state, "api", false));
        assert!(!should_alert(&mut state, "api", false));
        assert!(should_alert(&mut state, "api", true));
    }

    #[test]
    fn healthy_worker_does_not_alert_on_first_observation() {
        let mut state = HealthState::default();
        assert!(!should_alert(&mut state, "sondehub", true));
        assert!(!should_alert(&mut state, "sondehub", true));
    }

    #[test]
    fn stale_worker_alerts_once_and_recovers_once() {
        let mut state = HealthState::default();
        assert!(should_alert(&mut state, "brandmeister", false));
        assert!(!should_alert(&mut state, "brandmeister", false));
        assert!(should_alert(&mut state, "brandmeister", true));
        assert!(!should_alert(&mut state, "brandmeister", true));
    }

    #[test]
    fn ingest_alerts_only_on_transition() {
        let mut state = HealthState::default();
        assert!(should_alert(&mut state, "ingest:RRL", false));
        assert!(!should_alert(&mut state, "ingest:RRL", false));
        assert!(should_alert(&mut state, "ingest:RRL", true));
        assert!(!should_alert(&mut state, "ingest:RRL", true));
        // A healthy first observation stays quiet, matching workers.
        assert!(!should_alert(&mut state, "ingest:PWP", true));
    }

    #[test]
    fn ingest_health_classifies_missing_failed_stale_and_running() {
        let now = Utc::now();
        let stale_after = Duration::from_secs(35 * 24 * 60 * 60);
        let running_max = Duration::from_secs(24 * 60 * 60);
        let run = |status: &str, age: chrono::Duration| IngestRunRow {
            source_type: "RRL".to_string(),
            status: status.to_string(),
            started_at: now - age,
            finished_at: Some(now),
        };

        let missing = observe_ingest(None, now, stale_after, running_max);
        assert_eq!(missing.health, IngestHealth::Missing);
        assert!(!missing.health.is_healthy());
        assert_eq!(missing.age_secs, None);

        let fresh = observe_ingest(
            Some(&run("SUCCEEDED", chrono::Duration::hours(1))),
            now,
            stale_after,
            running_max,
        );
        assert_eq!(fresh.health, IngestHealth::Healthy);
        assert_eq!(fresh.age_secs, Some(3600));

        let failed = observe_ingest(
            Some(&run("FAILED", chrono::Duration::seconds(5))),
            now,
            stale_after,
            running_max,
        );
        assert_eq!(failed.health, IngestHealth::NotSucceeded);

        let stale = observe_ingest(
            Some(&run("SUCCEEDED", chrono::Duration::days(40))),
            now,
            stale_after,
            running_max,
        );
        assert_eq!(stale.health, IngestHealth::Stale);

        let boundary = run("SUCCEEDED", chrono::Duration::seconds(86_400 * 35));
        assert_eq!(
            observe_ingest(Some(&boundary), now, stale_after, running_max).health,
            IngestHealth::Healthy
        );
        let just_over = run("SUCCEEDED", chrono::Duration::seconds(86_400 * 35 + 1));
        assert_eq!(
            observe_ingest(Some(&just_over), now, stale_after, running_max).health,
            IngestHealth::Stale
        );

        let recent_running = observe_ingest(
            Some(&run("RUNNING", chrono::Duration::hours(1))),
            now,
            stale_after,
            running_max,
        );
        assert_eq!(recent_running.health, IngestHealth::Running);
        assert!(recent_running.health.is_healthy());

        let running_boundary = run("RUNNING", chrono::Duration::seconds(86_400));
        assert_eq!(
            observe_ingest(Some(&running_boundary), now, stale_after, running_max).health,
            IngestHealth::Running
        );

        let stale_running = observe_ingest(
            Some(&run("RUNNING", chrono::Duration::hours(25))),
            now,
            stale_after,
            running_max,
        );
        assert_eq!(stale_running.health, IngestHealth::RunningTooLong);
        assert!(!stale_running.health.is_healthy());
    }

    #[test]
    fn ingest_staleness_depends_on_the_observing_time() {
        // The same successful run is healthy when observed inside the window
        // and stale only because time passed when observed later. This covers
        // the age threshold independently of any new ingest run.
        let started_at = Utc::now() - chrono::Duration::days(34);
        let row = IngestRunRow {
            source_type: "RRL".to_string(),
            status: "SUCCEEDED".to_string(),
            started_at,
            finished_at: Some(started_at + chrono::Duration::minutes(5)),
        };
        let stale_after = Duration::from_secs(35 * 24 * 60 * 60);
        let running_max = Duration::from_secs(24 * 60 * 60);

        let early = observe_ingest(Some(&row), Utc::now(), stale_after, running_max);
        assert_eq!(early.health, IngestHealth::Healthy);
        assert_eq!(early.age_secs, Some(34 * 24 * 60 * 60));

        let later = observe_ingest(
            Some(&row),
            Utc::now() + chrono::Duration::days(2),
            stale_after,
            running_max,
        );
        assert_eq!(later.health, IngestHealth::Stale);
        assert_eq!(later.age_secs, Some(36 * 24 * 60 * 60));
    }

    #[test]
    fn running_too_long_message_does_not_say_finished() {
        let now = Utc::now();
        let row = IngestRunRow {
            source_type: "AIRPORT".to_string(),
            status: "RUNNING".to_string(),
            started_at: now - chrono::Duration::hours(25),
            finished_at: None,
        };
        let observation = observe_ingest(
            Some(&row),
            now,
            Duration::from_secs(35 * 24 * 60 * 60),
            Duration::from_secs(24 * 60 * 60),
        );
        let message = ingest_transition_message("AIRPORT", Some(&row), &observation);
        assert!(message.contains("AIRPORT"), "{message}");
        assert!(message.contains("jest w toku"), "{message}");
        assert!(message.contains("RUNNING"), "{message}");
        assert!(!message.contains("zakończył"), "{message}");
    }

    #[test]
    fn stale_boundary_is_two_intervals_plus_grace() {
        assert!(worker_is_healthy(300, 120));
        assert!(!worker_is_healthy(301, 120));
        assert!(worker_is_healthy(0, 0));
        assert!(!worker_is_healthy(61, 0));
    }

    #[test]
    fn api_failure_message_names_only_failed_probes() {
        let health = Probe {
            ok: false,
            detail: "HTTP 502".to_string(),
        };
        let ready = Probe {
            ok: true,
            detail: "HTTP 200".to_string(),
        };

        let message = api_failure_message(&health, &ready);
        assert!(message.contains("/health"), "{message}");
        assert!(message.contains("502"), "{message}");
        assert!(!message.contains("/ready"), "{message}");
    }

    #[test]
    fn missing_telegram_token_warning_is_independent_of_discord() {
        let config = Config::from_lookup(|key| match key {
            "WATCHDOG_ADMIN_DISCORD_WEBHOOK" => {
                Some("https://discord.com/api/webhooks/1/token".to_string())
            }
            "WATCHDOG_ADMIN_TELEGRAM_CHAT_ID" => Some("-100123".to_string()),
            _ => None,
        })
        .expect("admin config");

        let mut state = HealthState::default();
        warn_missing_telegram_token(&config, &mut state);
        assert!(
            state.warned_missing_telegram_token,
            "the warning must be emitted when Discord is configured"
        );
        assert!(
            !telegram_configured(&config),
            "the test config deliberately omits the bot token"
        );
    }

    #[tokio::test]
    async fn health_loop_pings_dead_man_switch() {
        let mock = spawn_health_mock().await;
        let api_base_url = mock.base_url.clone();
        let healthcheck_url = format!("{}/healthcheck", mock.base_url);
        let config = Config::from_lookup(move |key| match key {
            "API_BASE_URL" => Some(api_base_url.clone()),
            "WATCHDOG_HEALTHCHECK_URL" => Some(healthcheck_url.clone()),
            _ => None,
        })
        .expect("dead-man switch config");

        // A lazy pool fails the heartbeat query without a real database, which
        // exercises the "handled error" path: the pass returns an error but the
        // process is still alive, so the dead-man ping must still be sent.
        let pool = PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(100))
            .connect_lazy("postgres://rf:rf@127.0.0.1:1/rf_platform")
            .expect("lazy test pool");

        let mut state = HealthState::default();
        let result = run_health(&pool, &Client::new(), &config, &mut state).await;
        assert!(
            result.is_err(),
            "the lazy pool cannot serve the heartbeat query"
        );
        assert_eq!(
            mock.healthcheck_hits(),
            1,
            "every completed health pass must ping the dead-man switch"
        );
    }

    #[tokio::test]
    async fn dead_man_ping_failure_is_warning_only() {
        let config = Config::from_lookup(|key| match key {
            "WATCHDOG_HEALTHCHECK_URL" => {
                Some("http://127.0.0.1:1/unreachable-healthcheck".to_string())
            }
            _ => None,
        })
        .expect("dead-man switch config");

        let logs = CapturedLogs::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(logs.clone())
            .with_ansi(false)
            .finish();
        let _guard = tracing::subscriber::set_default(subscriber);

        // A refused connection only logs a warning; the helper returns `()`
        // and must never panic or fail the health pass.
        ping_dead_man_switch(&Client::new(), &config).await;

        let output = logs.contents();
        assert!(
            output.contains("watchdog healthcheck ping failed"),
            "a failed dead-man ping must emit a warning: {output}"
        );
        assert!(
            output.contains("reason"),
            "the warning must carry a generic failure reason: {output}"
        );
    }

    #[tokio::test]
    async fn dead_man_ping_is_skipped_when_unset() {
        let config = Config::from_lookup(|_| None).expect("defaults");
        assert!(config.healthcheck_url.is_none());
        ping_dead_man_switch(&Client::new(), &config).await;
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn health_pass_pings_dead_man_switch_after_success(pool: PgPool) {
        let mock = spawn_health_mock().await;
        let api_base_url = mock.base_url.clone();
        let healthcheck_url = format!("{}/healthcheck", mock.base_url);
        let mut config = Config::from_lookup(move |key| match key {
            "API_BASE_URL" => Some(api_base_url.clone()),
            "WATCHDOG_HEALTHCHECK_URL" => Some(healthcheck_url.clone()),
            _ => None,
        })
        .expect("dead-man switch config");
        config.ingest_sources.clear();

        let mut state = HealthState::default();
        run_health(&pool, &Client::new(), &config, &mut state)
            .await
            .expect("successful health pass");
        assert_eq!(
            mock.healthcheck_hits(),
            1,
            "a successful health pass must ping the dead-man switch"
        );
    }

    #[test]
    fn worker_without_success_is_unknown_not_unhealthy() {
        let row = WorkerHeartbeatRow {
            worker: "sondehub".to_string(),
            status: "RUNNING".to_string(),
            expected_interval_secs: Some(120),
            last_success_at: None,
        };
        assert!(
            observe_worker(&row, Utc::now()).is_none(),
            "a brand-new worker that has never succeeded must not alert on startup"
        );
    }

    #[test]
    fn brand_new_worker_statuses_do_not_alert() {
        for status in ["UNKNOWN", "RUNNING", "OK"] {
            let row = WorkerHeartbeatRow {
                worker: "sondehub".to_string(),
                status: status.to_string(),
                expected_interval_secs: Some(120),
                last_success_at: None,
            };
            assert!(
                observe_worker(&row, Utc::now()).is_none(),
                "status {status} without a successful run must stay unknown"
            );
        }
    }

    #[test]
    fn worker_failing_from_its_first_run_alerts() {
        for status in ["FAILED", "DEGRADED"] {
            let row = WorkerHeartbeatRow {
                worker: "sondehub".to_string(),
                status: status.to_string(),
                expected_interval_secs: Some(120),
                last_success_at: None,
            };
            let observation = observe_worker(&row, Utc::now())
                .unwrap_or_else(|| panic!("status {status} without success must be observed"));
            assert!(!observation.healthy, "status {status} must be unhealthy");

            let message = worker_transition_message(&row, &observation);
            assert!(message.contains("sondehub"), "{message}");
            assert!(message.contains(status), "{message}");
            assert!(message.contains("udanego przebiegu"), "{message}");
        }
    }

    #[test]
    fn worker_without_expected_interval_is_unknown() {
        let now = Utc::now();
        for expected_interval_secs in [None, Some(0), Some(-60)] {
            let row = WorkerHeartbeatRow {
                worker: "brandmeister".to_string(),
                status: "OK".to_string(),
                expected_interval_secs,
                last_success_at: Some(now),
            };
            assert!(
                observe_worker(&row, now).is_none(),
                "expected_interval_secs {expected_interval_secs:?} must be unknown"
            );
        }
    }

    #[test]
    fn negative_expected_interval_is_unknown_not_stale() {
        // A negative interval must not be cast to a huge unsigned value: the
        // worker is unknown, so even an old success must not alert.
        let now = Utc::now();
        let row = WorkerHeartbeatRow {
            worker: "brandmeister".to_string(),
            status: "OK".to_string(),
            expected_interval_secs: Some(-60),
            last_success_at: Some(now - chrono::Duration::hours(1)),
        };
        assert!(observe_worker(&row, now).is_none());
    }

    #[test]
    fn failed_worker_without_interval_still_alerts() {
        let row = WorkerHeartbeatRow {
            worker: "brandmeister".to_string(),
            status: "FAILED".to_string(),
            expected_interval_secs: None,
            last_success_at: None,
        };
        let observation = observe_worker(&row, Utc::now()).expect("failed first run");
        assert!(!observation.healthy);
        assert_eq!(observation.stale_after_secs, 0);
    }

    #[test]
    fn stale_worker_message_names_the_staleness_limit() {
        let row = WorkerHeartbeatRow {
            worker: "sondehub".to_string(),
            status: "DEGRADED".to_string(),
            expected_interval_secs: Some(120),
            last_success_at: Some(Utc::now() - chrono::Duration::seconds(400)),
        };
        let observation = observe_worker(&row, Utc::now()).expect("known heartbeat");
        assert!(!observation.healthy);

        let message = worker_transition_message(&row, &observation);
        assert!(message.contains("sondehub"), "{message}");
        assert!(message.contains("300"), "{message}");
    }

    /// One local server serving both the API probes and the admin webhook.
    struct HealthMock {
        base_url: String,
        api_status: Arc<AtomicU16>,
        webhook_bodies: Arc<Mutex<Vec<String>>>,
        healthcheck_hits: Arc<AtomicUsize>,
        shutdown: Option<oneshot::Sender<()>>,
        server: Option<JoinHandle<()>>,
    }

    impl HealthMock {
        fn webhook_bodies(&self) -> Vec<String> {
            self.webhook_bodies.lock().expect("webhook bodies").clone()
        }

        fn healthcheck_hits(&self) -> usize {
            self.healthcheck_hits.load(Ordering::SeqCst)
        }

        /// Discord JSON bodies parsed down to their `content` field.
        fn webhook_contents(&self) -> Vec<String> {
            self.webhook_bodies()
                .iter()
                .map(|body| {
                    let payload: serde_json::Value =
                        serde_json::from_str(body).expect("webhook body is JSON");
                    payload["content"]
                        .as_str()
                        .expect("webhook body has string content")
                        .to_string()
                })
                .collect()
        }
    }

    impl Drop for HealthMock {
        fn drop(&mut self) {
            if let Some(shutdown) = self.shutdown.take() {
                let _ = shutdown.send(());
            }
            if let Some(server) = self.server.take() {
                server.abort();
            }
        }
    }

    /// Start a minimal HTTP/1.1 server for `run_health`.
    ///
    /// `/health` and `/ready` mirror `api_status`; every other path is treated
    /// as the admin webhook and records its JSON body. The accept loop stops
    /// when the mock is dropped, and each connection has read/write timeouts so
    /// a stuck client cannot leak the task or hang the test.
    async fn spawn_health_mock() -> HealthMock {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind health mock");
        let address = listener.local_addr().expect("health mock address");
        let api_status = Arc::new(AtomicU16::new(200));
        let webhook_bodies: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let healthcheck_hits = Arc::new(AtomicUsize::new(0));
        let server_api_status = Arc::clone(&api_status);
        let server_webhook_bodies = Arc::clone(&webhook_bodies);
        let server_healthcheck_hits = Arc::clone(&healthcheck_hits);
        let (shutdown, mut shutdown_rx) = oneshot::channel();

        let server = tokio::spawn(async move {
            loop {
                let accepted = tokio::select! {
                    _ = &mut shutdown_rx => break,
                    accepted = listener.accept() => accepted,
                };
                let Ok((mut stream, _)) = accepted else {
                    break;
                };

                let (path, body) = timeout(MOCK_IO_TIMEOUT, read_http_request(&mut stream))
                    .await
                    .unwrap_or_else(|_| (String::new(), String::new()));
                let (status, response_body) = if path.starts_with("/healthcheck") {
                    server_healthcheck_hits.fetch_add(1, Ordering::SeqCst);
                    (200, String::new())
                } else if path.starts_with("/health") || path.starts_with("/ready") {
                    let status = server_api_status.load(Ordering::SeqCst);
                    (status, "{\"status\":\"ok\"}".to_string())
                } else if path.starts_with("/webhook") {
                    server_webhook_bodies
                        .lock()
                        .expect("webhook bodies")
                        .push(body);
                    (204, String::new())
                } else {
                    (404, String::new())
                };

                let response = format!(
                    "HTTP/1.1 {status} {}\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                    if status == 200 { "OK" } else { "Error" },
                    response_body.len(),
                    response_body
                );
                let _ = timeout(MOCK_IO_TIMEOUT, stream.write_all(response.as_bytes())).await;
                let _ = timeout(MOCK_IO_TIMEOUT, stream.flush()).await;
            }
        });

        HealthMock {
            base_url: format!("http://{address}"),
            api_status,
            webhook_bodies,
            healthcheck_hits,
            shutdown: Some(shutdown),
            server: Some(server),
        }
    }

    /// Read one request, returning its path and body.
    async fn read_http_request(stream: &mut tokio::net::TcpStream) -> (String, String) {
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
                let path = String::from_utf8_lossy(&buffer[..end])
                    .lines()
                    .next()
                    .and_then(|request_line| request_line.split_whitespace().nth(1))
                    .unwrap_or_default()
                    .to_string();
                let body = String::from_utf8_lossy(&buffer[end..end + content_length]).to_string();
                return (path, body);
            }
        }

        (String::new(), String::new())
    }

    async fn seed_heartbeat(
        pool: &PgPool,
        worker: &str,
        status: &str,
        expected_interval_secs: i32,
        last_success_at: Option<DateTime<Utc>>,
    ) {
        sqlx::query(
            "INSERT INTO worker_heartbeats \
             (worker, status, expected_interval_secs, last_success_at) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(worker)
        .bind(status)
        .bind(expected_interval_secs)
        .bind(last_success_at)
        .execute(pool)
        .await
        .expect("worker heartbeat is inserted");
    }

    async fn seed_ingest_run(
        pool: &PgPool,
        source_type: &str,
        status: &str,
        started_at: DateTime<Utc>,
    ) {
        sqlx::query(
            "INSERT INTO ingest_runs (source_type, status, started_at, finished_at) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(source_type)
        .bind(status)
        .bind(started_at)
        .bind(Some(started_at + chrono::Duration::minutes(5)))
        .execute(pool)
        .await
        .expect("ingest run is inserted");
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn ingest_health_alerts_on_missing_failed_stale_or_running_run(pool: PgPool) {
        let mock = spawn_health_mock().await;
        let api_base_url = mock.base_url.clone();
        let webhook_url = format!("{}/webhook", mock.base_url);
        let config = Config::from_lookup(move |key| match key {
            "API_BASE_URL" => Some(api_base_url.clone()),
            "WATCHDOG_ADMIN_DISCORD_WEBHOOK" => Some(webhook_url.clone()),
            "WATCHDOG_INGEST_SOURCES" => Some("RRL,BROADCAST_TV,PWP,GSM,AIRPORT".to_string()),
            "WATCHDOG_INGEST_STALE_SECS" => Some("3024000".to_string()),
            "WATCHDOG_INGEST_RUNNING_MAX_SECS" => Some("86400".to_string()),
            _ => None,
        })
        .expect("ingest health test config");

        let now = Utc::now();
        // A fresh successful run is healthy and must not alert.
        seed_ingest_run(&pool, "RRL", "SUCCEEDED", now - chrono::Duration::hours(1)).await;
        // A successful run older than 35 days is stale.
        seed_ingest_run(&pool, "PWP", "SUCCEEDED", now - chrono::Duration::days(40)).await;
        // A recent RUNNING run is in progress and must not alert.
        seed_ingest_run(&pool, "GSM", "RUNNING", now - chrono::Duration::hours(1)).await;
        // A RUNNING run past the 24 h limit is stuck and must alert.
        seed_ingest_run(
            &pool,
            "AIRPORT",
            "RUNNING",
            now - chrono::Duration::hours(25),
        )
        .await;
        // BROADCAST_TV has no ingest run at all.

        let client = Client::new();
        let mut state = HealthState::default();

        // Pass 1: missing BROADCAST_TV, stale PWP, and stuck AIRPORT alert;
        // fresh RRL and in-progress GSM stay quiet.
        run_health(&pool, &client, &config, &mut state)
            .await
            .expect("first ingest health pass");
        let contents = mock.webhook_contents();
        assert_eq!(contents.len(), 1, "one combined alert: {contents:?}");
        assert!(contents[0].contains("BROADCAST_TV"), "{}", contents[0]);
        assert!(contents[0].contains("PWP"), "{}", contents[0]);
        assert!(contents[0].contains("AIRPORT"), "{}", contents[0]);
        assert!(contents[0].contains("jest w toku"), "{}", contents[0]);
        assert!(!contents[0].contains("RRL"), "{}", contents[0]);
        assert!(!contents[0].contains("GSM"), "{}", contents[0]);
        assert!(
            !contents[0].contains("zakończył"),
            "a running-too-long alert must not say the run finished: {}",
            contents[0]
        );

        // Pass 2: identical inputs must not repeat the alert.
        run_health(&pool, &client, &config, &mut state)
            .await
            .expect("repeat ingest health pass");
        assert_eq!(
            mock.webhook_bodies().len(),
            1,
            "no alert without an ingest state change"
        );

        // Pass 3: a fresh RUNNING RRL run keeps the source healthy.
        let running_at = Utc::now() - chrono::Duration::minutes(30);
        seed_ingest_run(&pool, "RRL", "RUNNING", running_at).await;
        run_health(&pool, &client, &config, &mut state)
            .await
            .expect("running ingest health pass");
        assert_eq!(
            mock.webhook_bodies().len(),
            1,
            "a recent RUNNING run is in progress, not unhealthy"
        );

        // Pass 4: that RUNNING run becomes FAILED and must alert.
        seed_ingest_run(&pool, "RRL", "FAILED", Utc::now()).await;
        run_health(&pool, &client, &config, &mut state)
            .await
            .expect("failed ingest head pass");
        let contents = mock.webhook_contents();
        assert_eq!(contents.len(), 2, "one failed-ingest alert: {contents:?}");
        assert!(contents[1].contains("RRL"), "{}", contents[1]);
        assert!(contents[1].contains("FAILED"), "{}", contents[1]);
        assert!(contents[1].contains("Alert zdrowia"), "{}", contents[1]);

        // Pass 5: fresh successful runs recover every unhealthy source.
        let recovered_at = Utc::now();
        seed_ingest_run(&pool, "RRL", "SUCCEEDED", recovered_at).await;
        seed_ingest_run(&pool, "BROADCAST_TV", "SUCCEEDED", recovered_at).await;
        seed_ingest_run(&pool, "PWP", "SUCCEEDED", recovered_at).await;
        seed_ingest_run(&pool, "AIRPORT", "SUCCEEDED", recovered_at).await;
        run_health(&pool, &client, &config, &mut state)
            .await
            .expect("ingest recovery pass");
        let contents = mock.webhook_contents();
        assert_eq!(contents.len(), 3, "one recovery alert: {contents:?}");
        assert!(
            contents[2].contains("Zdrowie przywrócone"),
            "{}",
            contents[2]
        );
        for source in ["RRL", "BROADCAST_TV", "PWP", "AIRPORT"] {
            assert!(contents[2].contains(source), "{}", contents[2]);
        }

        // A final steady-state pass stays quiet.
        run_health(&pool, &client, &config, &mut state)
            .await
            .expect("steady-state ingest health pass");
        assert_eq!(
            mock.webhook_bodies().len(),
            3,
            "steady state must not alert"
        );
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn run_health_alerts_on_worker_and_api_transitions(pool: PgPool) {
        let mock = spawn_health_mock().await;
        let api_base_url = mock.base_url.clone();
        let webhook_url = format!("{}/webhook", mock.base_url);
        let mut config = Config::from_lookup(move |key| match key {
            "API_BASE_URL" => Some(api_base_url.clone()),
            "WATCHDOG_ADMIN_DISCORD_WEBHOOK" => Some(webhook_url.clone()),
            _ => None,
        })
        .expect("health test config");
        // This test is worker/API-scoped; an empty list keeps the default
        // missing-ingest alerts out of its webhook body count.
        config.ingest_sources.clear();

        let now = Utc::now();
        seed_heartbeat(&pool, "healthy-worker", "OK", 60, Some(now)).await;
        seed_heartbeat(
            &pool,
            "stale-worker",
            "OK",
            60,
            Some(now - chrono::Duration::hours(1)),
        )
        .await;
        // A worker that never succeeded stays unknown and must not alert.
        seed_heartbeat(&pool, "unknown-worker", "RUNNING", 60, None).await;
        // A non-positive interval is unknown in production `observe_worker`,
        // so even an old success must not produce an alert.
        seed_heartbeat(
            &pool,
            "negative-interval-worker",
            "OK",
            -60,
            Some(now - chrono::Duration::hours(1)),
        )
        .await;

        let client = Client::new();
        let mut state = HealthState::default();

        // Pass 1: only the stale worker transitions, so exactly one alert.
        run_health(&pool, &client, &config, &mut state)
            .await
            .expect("first health pass");
        let bodies = mock.webhook_bodies();
        assert_eq!(bodies.len(), 1, "one worker transition: {bodies:?}");
        let payload: serde_json::Value =
            serde_json::from_str(&bodies[0]).expect("webhook body is JSON");
        assert_eq!(
            payload["allowed_mentions"],
            json!({"parse": []}),
            "Discord payload disables mentions"
        );
        let contents = mock.webhook_contents();
        assert_eq!(contents.len(), 1, "one parsed alert: {contents:?}");
        assert!(contents[0].contains("stale-worker"), "{}", contents[0]);
        assert!(contents[0].contains("Alert zdrowia"), "{}", contents[0]);
        assert!(!contents[0].contains("healthy-worker"), "{}", contents[0]);
        assert!(!contents[0].contains("unknown-worker"), "{}", contents[0]);
        assert!(
            !contents[0].contains("negative-interval-worker"),
            "{}",
            contents[0]
        );

        // Pass 2: identical inputs must not repeat the alert.
        run_health(&pool, &client, &config, &mut state)
            .await
            .expect("repeat health pass");
        assert_eq!(
            mock.webhook_bodies().len(),
            1,
            "no alert without a state change"
        );

        // Pass 3: a fresh heartbeat recovers the worker. Use the Rust clock,
        // matching `run_health`, so the assertion does not depend on the
        // database server's clock.
        sqlx::query(
            "UPDATE worker_heartbeats SET last_success_at = $1 WHERE worker = 'stale-worker'",
        )
        .bind(Utc::now())
        .execute(&pool)
        .await
        .expect("worker heartbeat is refreshed");
        run_health(&pool, &client, &config, &mut state)
            .await
            .expect("worker recovery pass");
        let bodies = mock.webhook_bodies();
        assert_eq!(bodies.len(), 2, "worker recovery alert: {bodies:?}");
        let contents = mock.webhook_contents();
        assert_eq!(contents.len(), 2, "two parsed alerts: {contents:?}");
        assert!(contents[1].contains("stale-worker"), "{}", contents[1]);
        assert!(
            contents[1].contains("Zdrowie przywrócone"),
            "{}",
            contents[1]
        );

        // Pass 4: both API probes fail, producing one API alert.
        mock.api_status.store(503, Ordering::SeqCst);
        run_health(&pool, &client, &config, &mut state)
            .await
            .expect("API failure pass");
        let bodies = mock.webhook_bodies();
        assert_eq!(bodies.len(), 3, "API failure alert: {bodies:?}");
        let contents = mock.webhook_contents();
        assert_eq!(contents.len(), 3, "three parsed alerts: {contents:?}");
        assert!(contents[2].contains("API nie odpowiada"), "{}", contents[2]);
        assert!(contents[2].contains("/health: HTTP 503"), "{}", contents[2]);
        assert!(contents[2].contains("/ready: HTTP 503"), "{}", contents[2]);

        // Pass 5: the API recovers.
        mock.api_status.store(200, Ordering::SeqCst);
        run_health(&pool, &client, &config, &mut state)
            .await
            .expect("API recovery pass");
        let bodies = mock.webhook_bodies();
        assert_eq!(bodies.len(), 4, "API recovery alert: {bodies:?}");
        let contents = mock.webhook_contents();
        assert_eq!(contents.len(), 4, "four parsed alerts: {contents:?}");
        assert!(
            contents[3].contains("Zdrowie przywrócone: API"),
            "{}",
            contents[3]
        );

        // A final steady-state pass stays quiet.
        run_health(&pool, &client, &config, &mut state)
            .await
            .expect("steady-state health pass");
        assert_eq!(
            mock.webhook_bodies().len(),
            4,
            "steady state must not alert"
        );
    }
}
