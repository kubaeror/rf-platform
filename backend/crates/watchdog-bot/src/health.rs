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
use crate::delivery::{DISCORD_MESSAGE_LIMIT, TELEGRAM_MESSAGE_LIMIT};

/// Timeout for one API health probe.
pub const HEALTH_TIMEOUT: Duration = Duration::from_secs(5);
/// Timeout for one admin health alert request.
pub const ADMIN_ALERT_TIMEOUT: Duration = Duration::from_secs(10);
/// Grace added beyond two expected worker intervals before a heartbeat is stale.
pub const HEALTH_GRACE_SECS: u64 = 60;
/// Reserved state key for the API probes.
pub const API_STATE_KEY: &str = "api";

const TELEGRAM_API_BASE: &str = "https://api.telegram.org";

const WORKER_HEARTBEATS_SQL: &str = r"
SELECT worker, expected_interval_secs, last_success_at
FROM worker_heartbeats
ORDER BY worker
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
}

impl Default for HealthState {
    fn default() -> Self {
        Self {
            api_ok: true,
            workers: HashMap::new(),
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
/// `"api"` is reserved for the API probes; every other key is a worker name. A
/// worker seen for the first time is assumed healthy, so an unhealthy first
/// observation alerts but a healthy one does not.
pub fn should_alert(state: &mut HealthState, key: &str, healthy: bool) -> bool {
    if key == API_STATE_KEY {
        let changed = state.api_ok != healthy;
        state.api_ok = healthy;
        return changed;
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
    age_secs: Option<u64>,
    stale_after_secs: u64,
}

#[derive(Debug, sqlx::FromRow)]
struct WorkerHeartbeatRow {
    worker: String,
    expected_interval_secs: Option<i32>,
    last_success_at: Option<DateTime<Utc>>,
}

/// Run one health check and send a transition alert when needed.
///
/// API failures are observations, not errors: an unreachable API produces an
/// unhealthy state and a transition alert, while a database error aborts the
/// pass so the next loop iteration retries. If no admin channel is configured
/// the transition is logged and the pass still succeeds.
pub async fn run_health(
    pool: &PgPool,
    client: &Client,
    config: &Config,
    state: &mut HealthState,
) -> anyhow::Result<()> {
    let (health, ready) = probe_api(client, config).await;
    let api_ok = health.ok && ready.ok;

    // Load heartbeats before mutating the in-memory state so a database error
    // leaves the previous observations intact for the next pass.
    let workers: Vec<WorkerHeartbeatRow> = sqlx::query_as(WORKER_HEARTBEATS_SQL)
        .fetch_all(pool)
        .await
        .context("loading worker heartbeats")?;
    let now = Utc::now();

    let mut transitions = Vec::new();
    if should_alert(state, API_STATE_KEY, api_ok) {
        transitions.push(if api_ok {
            "✅ Zdrowie przywrócone: API odpowiada.".to_string()
        } else {
            api_failure_message(&health, &ready)
        });
    }

    for row in &workers {
        let observation = observe_worker(row, now);
        if should_alert(state, &row.worker, observation.healthy) {
            transitions.push(worker_transition_message(row, &observation));
        }
    }

    let current_workers: HashSet<&str> = workers.iter().map(|row| row.worker.as_str()).collect();
    state
        .workers
        .retain(|worker, _| current_workers.contains(worker.as_str()));

    if transitions.is_empty() {
        tracing::debug!(api_ok, workers = workers.len(), "health check complete");
        return Ok(());
    }

    let message = transitions.join("\n");

    if !admin_channel_configured(config) {
        if config.admin_telegram_chat_id.is_some() && !telegram_configured(config) {
            tracing::warn!(
                "WATCHDOG_ADMIN_TELEGRAM_CHAT_ID is set but TELEGRAM_BOT_TOKEN is missing"
            );
        }
        tracing::warn!(
            %message,
            "no admin health alert channel configured; health transition was not delivered"
        );
        return Ok(());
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

    Ok(())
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

/// Derive worker health from `last_success_at` only.
///
/// A single `FAILED` or `DEGRADED` run is tolerated until the freshness window
/// expires, which avoids alerting on transient source errors. The current
/// `worker_heartbeats.status` is still shown on the admin page.
fn observe_worker(row: &WorkerHeartbeatRow, now: DateTime<Utc>) -> WorkerObservation {
    let expected_interval_secs =
        u64::try_from(row.expected_interval_secs.unwrap_or(0).max(0)).unwrap_or(0);
    let stale_after_secs = stale_after_secs(expected_interval_secs);

    let Some(last_success_at) = row.last_success_at else {
        return WorkerObservation {
            healthy: false,
            age_secs: None,
            stale_after_secs,
        };
    };

    let age_secs = u64::try_from(
        now.signed_duration_since(last_success_at)
            .num_seconds()
            .max(0),
    )
    .unwrap_or(0);

    WorkerObservation {
        healthy: worker_is_healthy(age_secs, expected_interval_secs),
        age_secs: Some(age_secs),
        stale_after_secs,
    }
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

    match observation.age_secs {
        Some(age_secs) => {
            let last_success = row
                .last_success_at
                .map(|value| value.to_rfc3339())
                .unwrap_or_else(|| "brak".to_string());
            format!(
                "🚨 Alert zdrowia: worker {} nie zgłasza sukcesu od {age_secs} s \
                 (limit {} s, ostatni sukces: {last_success}).",
                row.worker, observation.stale_after_secs
            )
        }
        None => format!(
            "🚨 Alert zdrowia: worker {} nie zgłosił jeszcze sukcesu (limit {} s).",
            row.worker, observation.stale_after_secs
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
            "content": truncate_chars(message, DISCORD_MESSAGE_LIMIT),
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
            "text": truncate_chars(message, TELEGRAM_MESSAGE_LIMIT),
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

fn truncate_chars(value: &str, limit: usize) -> String {
    value.chars().take(limit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn worker_without_success_reports_the_staleness_limit() {
        let row = WorkerHeartbeatRow {
            worker: "sondehub".to_string(),
            expected_interval_secs: Some(120),
            last_success_at: None,
        };
        let observation = observe_worker(&row, Utc::now());
        assert!(!observation.healthy);
        assert_eq!(observation.age_secs, None);

        let message = worker_transition_message(&row, &observation);
        assert!(message.contains("sondehub"), "{message}");
        assert!(message.contains("300"), "{message}");
    }
}
