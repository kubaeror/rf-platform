//! Alert outbox dispatcher.
//!
//! One pass claims up to [`BATCH_SIZE`] due `PENDING` rows with
//! `FOR UPDATE SKIP LOCKED`. Each row is claimed, delivered, and committed in
//! its own transaction, so a database error can only roll back the row that
//! caused it and a row lock is never held across more than one HTTP request.
//! Rows whose watchdog is inactive or deleted are marked `SKIPPED` instead of
//! being retried forever.

use std::time::Duration;

use anyhow::Context;
use chrono::{DateTime, Utc};
use reqwest::redirect::Policy;
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::watch;
use uuid::Uuid;

use crate::config::Config;
use crate::delivery::{AlertEventRow, DeliveryOutcome, deliver, target_from_channel};
use crate::schedule::{is_quiet, next_quiet_end};
use crate::webpush::{
    PushOutcome, PushSender, PushSubscription, WebPushSender, build_alert_payload, fan_out_webpush,
    serialize_payload,
};

/// Maximum events claimed by one dispatcher pass.
pub const BATCH_SIZE: i64 = 50;
/// Timeout for one provider request.
pub const DELIVERY_TIMEOUT: Duration = Duration::from_secs(10);

/// Delays after the first, second, ... failed delivery attempt. The last
/// value is reused when `WATCHDOG_MAX_ATTEMPTS` is configured above five.
pub const RETRY_SCHEDULE: [Duration; 5] = [
    Duration::from_secs(60),
    Duration::from_secs(5 * 60),
    Duration::from_secs(15 * 60),
    Duration::from_secs(60 * 60),
    Duration::from_secs(6 * 60 * 60),
];

/// Delay before the next attempt after `attempts` failed delivery attempts.
pub fn retry_delay(attempts: i32) -> Duration {
    let index = usize::try_from(attempts.saturating_sub(1)).unwrap_or(usize::MAX);
    RETRY_SCHEDULE[index.min(RETRY_SCHEDULE.len() - 1)]
}

/// What to do after `attempts` failed delivery attempts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryDecision {
    Retry(Duration),
    Fail,
}

/// Decide whether to retry a transient failure and after how long.
///
/// `max_attempts` counts retries, not total deliveries: attempts `1..=max`
/// schedule a retry and the next failure is terminal. A non-zero provider
/// `retry_after` overrides the normal schedule.
pub fn retry_decision(attempts: i32, max_attempts: i32, after: Duration) -> RetryDecision {
    if attempts > max_attempts {
        return RetryDecision::Fail;
    }

    let delay = if after.is_zero() {
        retry_delay(attempts)
    } else {
        after
    };
    RetryDecision::Retry(delay)
}

const DISPATCH_ROW_SQL: &str = r"
SELECT e.id, e.watchdog_id, e.user_id, e.event_type, e.entity_type,
       e.entity_id, e.title, e.body, e.payload, e.status, e.attempts,
       e.next_attempt_at, e.sent_at, e.error, e.created_at,
       w.channel_type, w.target_endpoint, w.is_active AS watchdog_active,
       w.quiet_hours_start_min, w.quiet_hours_end_min, w.digest_enabled
FROM alert_events e
LEFT JOIN watchdogs w ON w.id = e.watchdog_id
WHERE e.status = 'PENDING'
  AND e.next_attempt_at <= $1
  AND NOT (
      COALESCE(w.is_active, false)
      AND COALESCE(w.digest_enabled, false)
      AND e.event_type <> 'TEST'
  )
ORDER BY e.next_attempt_at, e.created_at
LIMIT 1
FOR UPDATE OF e SKIP LOCKED
";

#[derive(sqlx::FromRow)]
struct QueuedAlertRow {
    #[sqlx(flatten)]
    event: AlertEventRow,
    channel_type: Option<String>,
    target_endpoint: Option<String>,
    watchdog_active: Option<bool>,
    quiet_hours_start_min: Option<i16>,
    quiet_hours_end_min: Option<i16>,
    digest_enabled: Option<bool>,
}

impl std::fmt::Debug for QueuedAlertRow {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("QueuedAlertRow")
            .field("event", &self.event)
            .field("channel_type", &self.channel_type)
            .field("target_endpoint", &"<redacted>")
            .field("watchdog_active", &self.watchdog_active)
            .field("quiet_hours_start_min", &self.quiet_hours_start_min)
            .field("quiet_hours_end_min", &self.quiet_hours_end_min)
            .field("digest_enabled", &self.digest_enabled)
            .finish()
    }
}

/// Build the HTTP client shared by every dispatcher pass.
pub fn delivery_client() -> anyhow::Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(DELIVERY_TIMEOUT)
        .redirect(Policy::none())
        .user_agent("rf-platform-watchdog/0.1")
        .build()
        .context("building delivery HTTP client")
}

/// Run one dispatcher pass and return the number of claimed events.
pub async fn run_dispatcher(pool: &PgPool, config: &Config) -> anyhow::Result<usize> {
    let client = delivery_client()?;
    // The standalone pass has no supervisor; keep a sender alive so the
    // cancellation check in `run_dispatcher_with_shutdown` stays pending.
    let (_shutdown_tx, shutdown_rx) = watch::channel(false);
    run_dispatcher_with_shutdown(pool, config, &client, &shutdown_rx).await
}

/// Run one dispatcher pass that stops claiming new rows when `shutdown`
/// becomes `true`.
///
/// `client` is reused across passes so the connection pool and TLS setup are
/// not rebuilt every dispatch interval. Each row is handled in its own
/// transaction. A failed update rolls back only that row, and the row lock is
/// released before the next provider request.
pub async fn run_dispatcher_with_shutdown(
    pool: &PgPool,
    config: &Config,
    client: &reqwest::Client,
    shutdown: &watch::Receiver<bool>,
) -> anyhow::Result<usize> {
    run_dispatcher_with_shutdown_at(pool, config, client, shutdown, Utc::now()).await
}

/// Deterministic-clock variant of [`run_dispatcher_with_shutdown`] used by
/// tests and callers that already captured the pass timestamp.
pub async fn run_dispatcher_with_shutdown_at(
    pool: &PgPool,
    config: &Config,
    client: &reqwest::Client,
    shutdown: &watch::Receiver<bool>,
    now: DateTime<Utc>,
) -> anyhow::Result<usize> {
    let sender = WebPushSender { client, config };
    run_dispatcher_with_shutdown_at_sender(pool, config, client, shutdown, now, &sender).await
}

async fn run_dispatcher_with_shutdown_at_sender(
    pool: &PgPool,
    config: &Config,
    client: &reqwest::Client,
    shutdown: &watch::Receiver<bool>,
    now: DateTime<Utc>,
    push_sender: &dyn PushSender,
) -> anyhow::Result<usize> {
    let max_rows = usize::try_from(BATCH_SIZE).unwrap_or(usize::MAX);
    let mut processed = 0;

    for _ in 0..max_rows {
        if *shutdown.borrow() {
            break;
        }

        let mut tx = pool
            .begin()
            .await
            .context("starting dispatcher transaction")?;
        let row: Option<QueuedAlertRow> = sqlx::query_as(DISPATCH_ROW_SQL)
            .bind(now)
            .fetch_optional(&mut *tx)
            .await
            .context("claiming a pending alert event")?;
        let Some(row) = row else {
            tx.commit()
                .await
                .context("committing empty dispatcher transaction")?;
            break;
        };

        process_row(&mut tx, client, config, row, now, push_sender).await?;
        tx.commit()
            .await
            .context("committing dispatcher transaction")?;
        processed += 1;
    }

    Ok(processed)
}

async fn process_row(
    tx: &mut Transaction<'_, Postgres>,
    client: &reqwest::Client,
    config: &Config,
    row: QueuedAlertRow,
    now: DateTime<Utc>,
    push_sender: &dyn PushSender,
) -> anyhow::Result<()> {
    let event = row.event;

    if row.watchdog_active != Some(true) {
        return skip_event(tx, event.id, "watchdog is inactive or deleted").await;
    }

    // TEST alerts are the owner's connectivity check: they ignore quiet hours
    // and daily-digest grouping and are delivered immediately.
    if event.event_type != "TEST"
        && is_quiet(row.quiet_hours_start_min, row.quiet_hours_end_min, now)
        && let (Some(start), Some(end)) = (row.quiet_hours_start_min, row.quiet_hours_end_min)
    {
        let next_attempt_at = next_quiet_end(start, end, now);
        sqlx::query("UPDATE alert_events SET next_attempt_at = $2 WHERE id = $1")
            .bind(event.id)
            .bind(next_attempt_at)
            .execute(&mut **tx)
            .await
            .context("deferring alert event during quiet hours")?;
        tracing::debug!(
            event_id = %event.id,
            next_attempt_at = %next_attempt_at,
            "alert event deferred during quiet hours"
        );
        return Ok(());
    }

    let is_webpush = row
        .channel_type
        .as_deref()
        .is_some_and(|channel_type| channel_type.eq_ignore_ascii_case("WEBPUSH"));
    if is_webpush {
        return process_webpush_event(tx, config, &event, push_sender, now).await;
    }

    let target = row
        .channel_type
        .as_deref()
        .zip(row.target_endpoint.as_deref())
        .and_then(|(channel_type, endpoint)| target_from_channel(channel_type, endpoint));
    let Some(target) = target else {
        return skip_event(tx, event.id, "unsupported watchdog channel or empty target").await;
    };

    match deliver(client, &target, &event, config).await {
        DeliveryOutcome::Sent => {
            // `attempts` is the total number of delivery attempts, including
            // the successful one. The retry budget is separate.
            sqlx::query(
                "UPDATE alert_events \
                 SET status = 'SENT', sent_at = clock_timestamp(), \
                     attempts = attempts + 1, error = NULL \
                 WHERE id = $1",
            )
            .bind(event.id)
            .execute(&mut **tx)
            .await
            .context("marking alert event sent")?;
            tracing::debug!(event_id = %event.id, "alert event delivered");
        }
        DeliveryOutcome::Retry { after, reason } => {
            let attempts = event.attempts.saturating_add(1);
            match retry_decision(attempts, max_attempts(config), after) {
                RetryDecision::Fail => {
                    let error = retry_error(&reason, true);
                    mark_alert_failed(tx, event.id, attempts, &error).await?;
                    tracing::warn!(
                        event_id = %event.id,
                        attempts,
                        reason,
                        "alert event exhausted delivery attempts"
                    );
                }
                RetryDecision::Retry(delay) => {
                    let next_attempt_at = now
                        + chrono::Duration::from_std(delay)
                            .unwrap_or_else(|_| chrono::Duration::hours(6));
                    let error = retry_error(&reason, false);
                    mark_alert_retry(tx, event.id, attempts, next_attempt_at, &error).await?;
                    tracing::warn!(
                        event_id = %event.id,
                        attempts,
                        delay_secs = delay.as_secs_f64(),
                        reason,
                        "alert event scheduled for retry"
                    );
                }
            }
        }
        DeliveryOutcome::Permanent(message) => {
            let attempts = event.attempts.saturating_add(1);
            mark_alert_failed(tx, event.id, attempts, &message).await?;
            tracing::warn!(
                event_id = %event.id,
                attempts,
                "alert event failed permanently"
            );
        }
    }

    Ok(())
}

async fn process_webpush_event(
    tx: &mut Transaction<'_, Postgres>,
    config: &Config,
    event: &AlertEventRow,
    sender: &dyn PushSender,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    if !config.webpush_enabled() {
        let attempts = event.attempts.saturating_add(1);
        mark_alert_failed(tx, event.id, attempts, "webpush_not_configured").await?;
        tracing::warn!(
            event_id = %event.id,
            "WebPush alert failed: webpush_not_configured"
        );
        return Ok(());
    }

    let subscriptions: Vec<PushSubscription> = sqlx::query_as(
        "SELECT id, endpoint, p256dh, auth FROM push_subscriptions \
         WHERE user_id = $1 ORDER BY created_at, id",
    )
    .bind(event.user_id)
    .fetch_all(&mut **tx)
    .await
    .context("loading user push subscriptions")?;

    if subscriptions.is_empty() {
        return skip_event(tx, event.id, "webpush_no_subscription").await;
    }

    let payload = serialize_payload(&build_alert_payload(event, &config.public_base_url));
    let outcomes = fan_out_webpush(sender, &subscriptions, &payload).await;
    apply_webpush_fanout(tx, &subscriptions, &outcomes, now).await?;
    let summary = summarize_webpush_outcomes(&outcomes);

    if summary.delivered {
        sqlx::query(
            "UPDATE alert_events \
             SET status = 'SENT', sent_at = clock_timestamp(), \
                 attempts = attempts + 1, error = NULL \
             WHERE id = $1",
        )
        .bind(event.id)
        .execute(&mut **tx)
        .await
        .context("marking WebPush alert event sent")?;
        tracing::debug!(event_id = %event.id, "WebPush alert event delivered");
        return Ok(());
    }

    if let Some(reason) = summary.transient_reason {
        let attempts = event.attempts.saturating_add(1);
        match retry_decision(
            attempts,
            max_attempts(config),
            summary.retry_after.unwrap_or(Duration::ZERO),
        ) {
            RetryDecision::Fail => {
                let error = retry_error(&reason, true);
                mark_alert_failed(tx, event.id, attempts, &error).await?;
                tracing::warn!(
                    event_id = %event.id,
                    attempts,
                    reason,
                    "WebPush alert event exhausted delivery attempts"
                );
            }
            RetryDecision::Retry(delay) => {
                let next_attempt_at = now
                    + chrono::Duration::from_std(delay)
                        .unwrap_or_else(|_| chrono::Duration::hours(6));
                let error = retry_error(&reason, false);
                mark_alert_retry(tx, event.id, attempts, next_attempt_at, &error).await?;
                tracing::warn!(
                    event_id = %event.id,
                    attempts,
                    delay_secs = delay.as_secs_f64(),
                    reason,
                    "WebPush alert event scheduled for retry"
                );
            }
        }
        return Ok(());
    }

    if let Some(reason) = summary.permanent_reason {
        let attempts = event.attempts.saturating_add(1);
        mark_alert_failed(tx, event.id, attempts, &reason).await?;
        tracing::warn!(
            event_id = %event.id,
            attempts,
            "WebPush alert event failed permanently"
        );
        return Ok(());
    }

    let reason = if summary.gone {
        "webpush_subscription_gone"
    } else {
        "webpush_no_subscription"
    };
    skip_event(tx, event.id, reason).await
}

/// Shared WebPush summary over per-subscription outcomes.
#[derive(Debug, Default)]
pub(crate) struct WebPushSummary {
    pub delivered: bool,
    pub transient_reason: Option<String>,
    pub retry_after: Option<Duration>,
    pub permanent_reason: Option<String>,
    pub gone: bool,
}

pub(crate) fn summarize_webpush_outcomes(outcomes: &[PushOutcome]) -> WebPushSummary {
    let mut summary = WebPushSummary::default();
    for outcome in outcomes {
        match outcome {
            PushOutcome::Success => summary.delivered = true,
            PushOutcome::Gone => summary.gone = true,
            PushOutcome::RateLimited(after) => {
                if *after > Duration::ZERO {
                    summary.retry_after = Some(
                        summary
                            .retry_after
                            .map_or(*after, |current| current.max(*after)),
                    );
                }
                summary
                    .transient_reason
                    .get_or_insert_with(|| "HTTP 429".to_string());
            }
            PushOutcome::TransientFailure(reason) => {
                summary
                    .transient_reason
                    .get_or_insert_with(|| reason.clone());
            }
            PushOutcome::PermanentFailure(reason) => {
                summary
                    .permanent_reason
                    .get_or_insert_with(|| reason.clone());
            }
        }
    }
    summary
}

/// Apply the database side effects of one WebPush fan-out in a short
/// transaction after the network calls completed.
pub(crate) async fn apply_webpush_fanout(
    tx: &mut Transaction<'_, Postgres>,
    subscriptions: &[PushSubscription],
    outcomes: &[PushOutcome],
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    for (subscription, outcome) in subscriptions.iter().zip(outcomes) {
        match outcome {
            PushOutcome::Success => {
                sqlx::query(
                    "UPDATE push_subscriptions \
                     SET last_success_at = $2, failure_count = 0 WHERE id = $1",
                )
                .bind(subscription.id)
                .bind(now)
                .execute(&mut **tx)
                .await
                .context("recording WebPush success")?;
            }
            PushOutcome::Gone => {
                sqlx::query("DELETE FROM push_subscriptions WHERE id = $1")
                    .bind(subscription.id)
                    .execute(&mut **tx)
                    .await
                    .context("removing stale WebPush subscription")?;
                tracing::info!(
                    subscription_id = %subscription.id,
                    "removed stale WebPush subscription"
                );
            }
            PushOutcome::RateLimited(_)
            | PushOutcome::TransientFailure(_)
            | PushOutcome::PermanentFailure(_) => {
                record_webpush_failure(tx, subscription.id, now).await?;
            }
        }
    }
    Ok(())
}

/// Shared SQL helper: mark a pending event permanently failed.
pub(crate) async fn mark_alert_failed(
    tx: &mut Transaction<'_, Postgres>,
    event_id: Uuid,
    attempts: i32,
    error: &str,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE alert_events \
         SET status = 'FAILED', attempts = $2, error = $3 \
         WHERE id = $1 AND status = 'PENDING'",
    )
    .bind(event_id)
    .bind(attempts)
    .bind(error)
    .execute(&mut **tx)
    .await
    .context("marking alert event failed")?;
    Ok(())
}

/// Shared SQL helper: record a retry attempt and its next attempt time.
pub(crate) async fn mark_alert_retry(
    tx: &mut Transaction<'_, Postgres>,
    event_id: Uuid,
    attempts: i32,
    next_attempt_at: DateTime<Utc>,
    error: &str,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE alert_events \
         SET attempts = $2, next_attempt_at = $3, error = $4 \
         WHERE id = $1 AND status = 'PENDING'",
    )
    .bind(event_id)
    .bind(attempts)
    .bind(next_attempt_at)
    .bind(error)
    .execute(&mut **tx)
    .await
    .context("scheduling alert event retry")?;
    Ok(())
}

async fn record_webpush_failure(
    tx: &mut Transaction<'_, Postgres>,
    subscription_id: Uuid,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE push_subscriptions \
         SET last_failure_at = $2, failure_count = failure_count + 1 \
         WHERE id = $1",
    )
    .bind(subscription_id)
    .bind(now)
    .execute(&mut **tx)
    .await
    .context("recording WebPush failure")?;
    Ok(())
}

async fn skip_event(
    tx: &mut Transaction<'_, Postgres>,
    event_id: Uuid,
    reason: &str,
) -> anyhow::Result<()> {
    sqlx::query("UPDATE alert_events SET status = 'SKIPPED', error = $2 WHERE id = $1")
        .bind(event_id)
        .bind(reason)
        .execute(&mut **tx)
        .await
        .context("marking alert event skipped")?;
    tracing::warn!(event_id = %event_id, reason, "alert event skipped");
    Ok(())
}

/// Sanitized operator-facing retry reason for the outbox.
pub(crate) fn retry_error(reason: &str, exhausted: bool) -> String {
    if exhausted {
        format!("retryable delivery failure ({reason}); attempts exhausted")
    } else {
        format!("retryable delivery failure ({reason})")
    }
}

pub(crate) fn max_attempts(config: &Config) -> i32 {
    i32::try_from(config.max_attempts).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use chrono::DateTime;
    use serde_json::Value;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::watch;

    use super::*;
    use crate::webpush::test_support::{LocalPushSender, generated_subscription_keys};

    struct MockReply {
        status: &'static str,
        body: &'static str,
    }

    struct MockState {
        replies: Mutex<VecDeque<MockReply>>,
        requests: AtomicUsize,
    }

    async fn spawn_server(replies: Vec<MockReply>) -> (String, Arc<MockState>) {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock server");
        let address = listener.local_addr().expect("mock server address");
        let state = Arc::new(MockState {
            replies: Mutex::new(replies.into()),
            requests: AtomicUsize::new(0),
        });
        let server_state = Arc::clone(&state);

        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };

                drain_request(&mut stream).await;
                let reply = {
                    let mut replies = server_state.replies.lock().expect("mock replies");
                    replies.pop_front().unwrap_or(MockReply {
                        status: "500 Internal Server Error",
                        body: "",
                    })
                };
                server_state.requests.fetch_add(1, Ordering::SeqCst);

                let response = format!(
                    "HTTP/1.1 {}\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                    reply.status,
                    reply.body.len(),
                    reply.body
                );
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.flush().await;
            }
        });

        (format!("http://{address}"), state)
    }

    async fn drain_request(stream: &mut tokio::net::TcpStream) {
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
                break;
            }
        }
    }

    fn test_config() -> Config {
        Config::from_lookup(|_| None).expect("default config")
    }

    fn limited_config(max_attempts: u32) -> Config {
        let value = max_attempts.to_string();
        Config::from_lookup(move |key| (key == "WATCHDOG_MAX_ATTEMPTS").then(|| value.clone()))
            .expect("limited config")
    }

    async fn create_user(pool: &PgPool, username: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO users (username, password_hash) VALUES ($1, 'test-hash') RETURNING id",
        )
        .bind(username)
        .fetch_one(pool)
        .await
        .expect("user is created")
    }

    async fn create_watchdog_with_channel(
        pool: &PgPool,
        user_id: Uuid,
        channel_type: &str,
        target_endpoint: &str,
    ) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO watchdogs \
             (user_id, name, channel_type, target_endpoint, freq_min_hz, event_types) \
             VALUES ($1, 'Dispatch test', $2, $3, 145000000, \
                     ARRAY['STATION_NEW']) \
             RETURNING id",
        )
        .bind(user_id)
        .bind(channel_type)
        .bind(target_endpoint)
        .fetch_one(pool)
        .await
        .expect("watchdog is created")
    }

    async fn create_watchdog(pool: &PgPool, user_id: Uuid, target_endpoint: &str) -> Uuid {
        create_watchdog_with_channel(pool, user_id, "DISCORD_WEBHOOK", target_endpoint).await
    }

    async fn insert_event(
        pool: &PgPool,
        watchdog_id: Uuid,
        user_id: Uuid,
        dedupe_key: &str,
    ) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO alert_events \
             (watchdog_id, user_id, event_type, entity_type, entity_id, title, body, dedupe_key) \
             VALUES ($1, $2, 'STATION_NEW', 'STATION', 'entity-1', \
                     'Nowa stacja: SP5ABC', 'Stacja SP5ABC została dodana do rejestru.', $3) \
             RETURNING id",
        )
        .bind(watchdog_id)
        .bind(user_id)
        .bind(dedupe_key)
        .fetch_one(pool)
        .await
        .expect("alert event is inserted")
    }

    async fn insert_event_due(
        pool: &PgPool,
        watchdog_id: Uuid,
        user_id: Uuid,
        dedupe_key: &str,
        offset_secs: f64,
    ) -> Uuid {
        let id = insert_event(pool, watchdog_id, user_id, dedupe_key).await;
        sqlx::query(
            "UPDATE alert_events \
             SET next_attempt_at = now() + make_interval(secs => $2) \
             WHERE id = $1",
        )
        .bind(id)
        .bind(offset_secs)
        .execute(pool)
        .await
        .expect("alert event is scheduled");
        id
    }

    async fn set_watchdog_schedule(
        pool: &PgPool,
        watchdog_id: Uuid,
        quiet_start: Option<i16>,
        quiet_end: Option<i16>,
        digest_enabled: bool,
        digest_hour: i16,
    ) {
        sqlx::query(
            "UPDATE watchdogs \
             SET quiet_hours_start_min = $2, quiet_hours_end_min = $3, \
                 digest_enabled = $4, digest_hour = $5 \
             WHERE id = $1",
        )
        .bind(watchdog_id)
        .bind(quiet_start)
        .bind(quiet_end)
        .bind(digest_enabled)
        .bind(digest_hour)
        .execute(pool)
        .await
        .expect("watchdog schedule is updated");
    }

    async fn insert_event_with_type_at(
        pool: &PgPool,
        watchdog_id: Uuid,
        user_id: Uuid,
        dedupe_key: &str,
        event_type: &str,
        next_attempt_at: DateTime<Utc>,
    ) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO alert_events \
             (watchdog_id, user_id, event_type, entity_type, entity_id, title, body, \
              dedupe_key, next_attempt_at) \
             VALUES ($1, $2, $3, 'TEST', 'entity-1', 'Test alert', 'Treść testu', $4, $5) \
             RETURNING id",
        )
        .bind(watchdog_id)
        .bind(user_id)
        .bind(event_type)
        .bind(dedupe_key)
        .bind(next_attempt_at)
        .fetch_one(pool)
        .await
        .expect("typed alert event is inserted")
    }

    async fn insert_event_at(
        pool: &PgPool,
        watchdog_id: Uuid,
        user_id: Uuid,
        dedupe_key: &str,
        next_attempt_at: DateTime<Utc>,
    ) -> Uuid {
        insert_event_with_type_at(
            pool,
            watchdog_id,
            user_id,
            dedupe_key,
            "STATION_NEW",
            next_attempt_at,
        )
        .await
    }

    async fn event_state(
        pool: &PgPool,
        id: Uuid,
    ) -> (
        String,
        i32,
        Option<DateTime<Utc>>,
        DateTime<Utc>,
        Option<String>,
    ) {
        sqlx::query_as(
            "SELECT status, attempts, sent_at, next_attempt_at, error \
             FROM alert_events WHERE id = $1",
        )
        .bind(id)
        .fetch_one(pool)
        .await
        .expect("alert event is loaded")
    }

    async fn insert_push_subscription(pool: &PgPool, user_id: Uuid, endpoint: &str) -> Uuid {
        let (p256dh, auth) = generated_subscription_keys();
        sqlx::query_scalar(
            "INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth) \
             VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(user_id)
        .bind(endpoint)
        .bind(p256dh)
        .bind(auth)
        .fetch_one(pool)
        .await
        .expect("push subscription is inserted")
    }

    async fn subscription_state(
        pool: &PgPool,
        id: Uuid,
    ) -> (Option<DateTime<Utc>>, Option<DateTime<Utc>>, i32) {
        sqlx::query_as(
            "SELECT last_success_at, last_failure_at, failure_count \
             FROM push_subscriptions WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(pool)
        .await
        .expect("push subscription state query")
        .unwrap_or((None, None, 0))
    }

    async fn run_dispatcher_sender(
        pool: &PgPool,
        config: &Config,
        sender: &dyn PushSender,
        now: DateTime<Utc>,
    ) -> usize {
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        let client = delivery_client().expect("delivery client");
        run_dispatcher_with_shutdown_at_sender(pool, config, &client, &shutdown_rx, now, sender)
            .await
            .expect("WebPush dispatcher pass")
    }

    #[test]
    fn queued_alert_debug_redacts_target_endpoint() {
        let row = QueuedAlertRow {
            event: AlertEventRow {
                id: Uuid::nil(),
                watchdog_id: Uuid::nil(),
                user_id: Uuid::nil(),
                event_type: "STATION_NEW".to_string(),
                entity_type: "STATION".to_string(),
                entity_id: "entity-1".to_string(),
                title: "Nowa stacja".to_string(),
                body: "Treść".to_string(),
                payload: serde_json::json!({}),
                status: "PENDING".to_string(),
                attempts: 0,
                next_attempt_at: Utc::now(),
                sent_at: None,
                error: None,
                created_at: Utc::now(),
            },
            channel_type: Some("DISCORD_WEBHOOK".to_string()),
            target_endpoint: Some("https://discord.com/api/webhooks/1/secret-token".to_string()),
            watchdog_active: Some(true),
            quiet_hours_start_min: None,
            quiet_hours_end_min: None,
            digest_enabled: Some(false),
        };

        let debug = format!("{row:?}");
        assert!(!debug.contains("secret-token"), "{debug}");
        assert!(debug.contains("<redacted>"), "{debug}");
    }

    #[test]
    fn retry_schedule_matches_design() {
        assert_eq!(retry_delay(1), Duration::from_secs(60));
        assert_eq!(retry_delay(2), Duration::from_secs(5 * 60));
        assert_eq!(retry_delay(3), Duration::from_secs(15 * 60));
        assert_eq!(retry_delay(4), Duration::from_secs(60 * 60));
        assert_eq!(retry_delay(5), Duration::from_secs(6 * 60 * 60));
        assert_eq!(retry_delay(9), Duration::from_secs(6 * 60 * 60));
    }

    #[test]
    fn retries_use_the_full_schedule_before_failing() {
        let cases = [
            (1, RetryDecision::Retry(Duration::from_secs(60))),
            (2, RetryDecision::Retry(Duration::from_secs(5 * 60))),
            (3, RetryDecision::Retry(Duration::from_secs(15 * 60))),
            (4, RetryDecision::Retry(Duration::from_secs(60 * 60))),
            (5, RetryDecision::Retry(Duration::from_secs(6 * 60 * 60))),
            (6, RetryDecision::Fail),
            (7, RetryDecision::Fail),
        ];

        for (attempts, expected) in cases {
            assert_eq!(
                retry_decision(attempts, 5, Duration::ZERO),
                expected,
                "attempt {attempts} with five configured retries"
            );
        }

        assert_eq!(
            retry_decision(1, 1, Duration::ZERO),
            RetryDecision::Retry(Duration::from_secs(60)),
            "one configured retry schedules one delay"
        );
        assert_eq!(
            retry_decision(2, 1, Duration::ZERO),
            RetryDecision::Fail,
            "the failure after the configured retries is terminal"
        );
    }

    #[test]
    fn provider_retry_after_overrides_the_schedule_until_exhaustion() {
        let provider_delay = Duration::from_secs(90);
        assert_eq!(
            retry_decision(1, 5, provider_delay),
            RetryDecision::Retry(provider_delay)
        );
        assert_eq!(
            retry_decision(5, 5, provider_delay),
            RetryDecision::Retry(provider_delay)
        );
        assert_eq!(
            retry_decision(6, 5, provider_delay),
            RetryDecision::Fail,
            "the provider delay must not postpone the terminal state"
        );
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn dispatcher_dedupes_and_retries_safely(pool: PgPool) {
        let user = create_user(&pool, "dispatcher").await;
        let (base, server) = spawn_server(vec![
            MockReply {
                status: "204 No Content",
                body: "",
            },
            MockReply {
                status: "500 Internal Server Error",
                body: "oops",
            },
            MockReply {
                status: "500 Internal Server Error",
                body: "oops again",
            },
            MockReply {
                status: "429 Too Many Requests",
                body: r#"{"retry_after": 90}"#,
            },
        ])
        .await;
        let watchdog = create_watchdog(&pool, user, &format!("{base}/webhook")).await;

        let first = insert_event(&pool, watchdog, user, &"a".repeat(64)).await;
        let processed = run_dispatcher(&pool, &test_config())
            .await
            .expect("first dispatcher pass");
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 1);

        let (status, attempts, sent_at, _, error) = event_state(&pool, first).await;
        assert_eq!(status, "SENT");
        assert_eq!(attempts, 1);
        assert!(sent_at.is_some());
        assert!(error.is_none());

        let processed = run_dispatcher(&pool, &test_config())
            .await
            .expect("second dispatcher pass");
        assert_eq!(processed, 0, "a SENT event must not be claimed again");
        assert_eq!(
            server.requests.load(Ordering::SeqCst),
            1,
            "a SENT event must not be delivered twice"
        );

        let second = insert_event(&pool, watchdog, user, &"b".repeat(64)).await;
        let before_retry = Utc::now();
        let processed = run_dispatcher(&pool, &test_config())
            .await
            .expect("retry dispatcher pass");
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 2);

        let (status, attempts, _, next_attempt_at, error) = event_state(&pool, second).await;
        assert_eq!(status, "PENDING");
        assert_eq!(attempts, 1);
        assert!(
            next_attempt_at >= before_retry + chrono::Duration::seconds(50),
            "the first retry must be about a minute out, got {next_attempt_at}"
        );
        assert!(
            next_attempt_at <= Utc::now() + chrono::Duration::seconds(70),
            "the first retry must not be delayed beyond the schedule, got {next_attempt_at}"
        );
        let error = error.unwrap_or_default();
        assert!(error.contains("retryable"), "{error}");
        assert!(
            error.contains("HTTP 500"),
            "the sanitized provider status is stored: {error}"
        );

        sqlx::query("UPDATE alert_events SET next_attempt_at = now() WHERE id = $1")
            .bind(second)
            .execute(&pool)
            .await
            .expect("retry is due");
        let processed = run_dispatcher(&pool, &limited_config(1))
            .await
            .expect("exhaustion dispatcher pass");
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 3);

        let (status, attempts, _, _, error) = event_state(&pool, second).await;
        assert_eq!(status, "FAILED");
        assert_eq!(attempts, 2);
        let error = error.unwrap_or_default();
        assert!(error.contains("exhausted"), "{error}");
        assert!(
            error.contains("HTTP 500"),
            "the sanitized provider status is stored: {error}"
        );

        sqlx::query("UPDATE watchdogs SET is_active = false WHERE id = $1")
            .bind(watchdog)
            .execute(&pool)
            .await
            .expect("watchdog is deactivated");
        let third = insert_event(&pool, watchdog, user, &"c".repeat(64)).await;
        let processed = run_dispatcher(&pool, &test_config())
            .await
            .expect("inactive dispatcher pass");
        assert_eq!(processed, 1);
        assert_eq!(
            server.requests.load(Ordering::SeqCst),
            3,
            "an inactive watchdog must not receive a delivery"
        );

        let (status, _, _, _, error) = event_state(&pool, third).await;
        assert_eq!(status, "SKIPPED");
        assert!(
            error.unwrap_or_default().contains("inactive"),
            "the skip reason is stored for operators"
        );

        sqlx::query("UPDATE watchdogs SET is_active = true WHERE id = $1")
            .bind(watchdog)
            .execute(&pool)
            .await
            .expect("watchdog is reactivated");
        let fourth = insert_event(&pool, watchdog, user, &"d".repeat(64)).await;
        let before_rate_limit = Utc::now();
        let processed = run_dispatcher(&pool, &test_config())
            .await
            .expect("rate-limited dispatcher pass");
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 4);

        let (status, attempts, _, next_attempt_at, _) = event_state(&pool, fourth).await;
        assert_eq!(status, "PENDING");
        assert_eq!(attempts, 1);
        assert!(
            next_attempt_at >= before_rate_limit + chrono::Duration::seconds(80),
            "the provider retry_after must be honored, got {next_attempt_at}"
        );
        assert!(
            next_attempt_at <= Utc::now() + chrono::Duration::seconds(100),
            "the provider retry_after must not be extended, got {next_attempt_at}"
        );
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn dispatcher_uses_the_normal_schedule_for_zero_retry_after(pool: PgPool) {
        let user = create_user(&pool, "dispatcher-zero-retry").await;
        let (base, server) = spawn_server(vec![MockReply {
            status: "429 Too Many Requests",
            body: r#"{"retry_after": 0}"#,
        }])
        .await;
        let watchdog = create_watchdog(&pool, user, &format!("{base}/webhook")).await;
        let event = insert_event(&pool, watchdog, user, &"0".repeat(64)).await;

        let before_retry = Utc::now();
        let processed = run_dispatcher(&pool, &test_config())
            .await
            .expect("zero retry_after dispatcher pass");
        assert_eq!(
            processed, 1,
            "a zero retry_after must not make the row due again in the same pass"
        );
        assert_eq!(
            server.requests.load(Ordering::SeqCst),
            1,
            "the row is delivered once before the normal retry delay"
        );

        let (status, attempts, _, next_attempt_at, _) = event_state(&pool, event).await;
        assert_eq!(status, "PENDING");
        assert_eq!(attempts, 1);
        assert!(
            next_attempt_at >= before_retry + chrono::Duration::seconds(50),
            "a zero retry_after must use the normal one-minute schedule, got {next_attempt_at}"
        );
        assert!(
            next_attempt_at <= Utc::now() + chrono::Duration::seconds(70),
            "the normal schedule must not be extended, got {next_attempt_at}"
        );
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn dispatcher_isolates_rows_in_one_pass(pool: PgPool) {
        let user = create_user(&pool, "dispatcher-isolation").await;
        let (base, server) = spawn_server(vec![
            MockReply {
                status: "204 No Content",
                body: "",
            },
            MockReply {
                status: "404 Not Found",
                body: r#"{"message": "Unknown Webhook"}"#,
            },
        ])
        .await;
        let watchdog = create_watchdog(&pool, user, &format!("{base}/webhook")).await;

        // Explicit due times make the processing order deterministic.
        let sent = insert_event_due(&pool, watchdog, user, &"e".repeat(64), -2.0).await;
        let failed = insert_event_due(&pool, watchdog, user, &"f".repeat(64), -1.0).await;

        let processed = run_dispatcher(&pool, &test_config())
            .await
            .expect("dispatcher pass");
        assert_eq!(processed, 2, "both due rows are handled in one pass");
        assert_eq!(server.requests.load(Ordering::SeqCst), 2);

        let (status, attempts, sent_at, _, error) = event_state(&pool, sent).await;
        assert_eq!(status, "SENT");
        assert_eq!(attempts, 1);
        assert!(sent_at.is_some());
        assert!(error.is_none());

        let (status, attempts, sent_at, _, error) = event_state(&pool, failed).await;
        assert_eq!(status, "FAILED", "a 4xx is permanent for that row only");
        assert_eq!(attempts, 1);
        assert!(sent_at.is_none());
        assert!(
            error.unwrap_or_default().contains("404"),
            "the permanent failure reason is stored"
        );

        let processed = run_dispatcher(&pool, &test_config())
            .await
            .expect("second dispatcher pass");
        assert_eq!(processed, 0, "terminal rows are not claimed again");
        assert_eq!(
            server.requests.load(Ordering::SeqCst),
            2,
            "neither row is delivered twice"
        );
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn dispatcher_stops_when_shutdown_is_signalled(pool: PgPool) {
        let user = create_user(&pool, "dispatcher-shutdown").await;
        let (base, server) = spawn_server(Vec::new()).await;
        let watchdog = create_watchdog(&pool, user, &format!("{base}/webhook")).await;
        let event = insert_event(&pool, watchdog, user, &"a".repeat(64)).await;

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        shutdown_tx.send(true).expect("shutdown is signalled");

        let client = delivery_client().expect("delivery client");
        let processed = run_dispatcher_with_shutdown(&pool, &test_config(), &client, &shutdown_rx)
            .await
            .expect("cancelled dispatcher pass");
        assert_eq!(processed, 0, "a cancelled pass claims no rows");
        assert_eq!(
            server.requests.load(Ordering::SeqCst),
            0,
            "a cancelled pass makes no HTTP request"
        );

        let (status, attempts, _, _, _) = event_state(&pool, event).await;
        assert_eq!(status, "PENDING");
        assert_eq!(attempts, 0);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn dispatcher_marks_missing_telegram_token_failed(pool: PgPool) {
        let user = create_user(&pool, "dispatcher-telegram-token").await;
        let watchdog = create_watchdog_with_channel(&pool, user, "TELEGRAM", "-100123").await;
        let event = insert_event(&pool, watchdog, user, &"7".repeat(64)).await;

        let processed = run_dispatcher(&pool, &test_config())
            .await
            .expect("missing-token dispatcher pass");
        assert_eq!(processed, 1);

        let (status, attempts, sent_at, _, error) = event_state(&pool, event).await;
        assert_eq!(status, "FAILED", "a missing bot token is permanent");
        assert_eq!(attempts, 1, "the failed attempt is counted");
        assert!(sent_at.is_none());
        assert!(
            error.unwrap_or_default().contains("TELEGRAM_BOT_TOKEN"),
            "the permanent failure names the missing setting"
        );
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn dispatcher_retries_transport_failure(pool: PgPool) {
        let user = create_user(&pool, "dispatcher-transport").await;

        // Bind an ephemeral port and release it so the delivery request gets a
        // deterministic connection failure.
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind closed-port probe");
        let address = listener.local_addr().expect("probe address");
        drop(listener);

        let watchdog = create_watchdog(&pool, user, &format!("http://{address}/webhook")).await;
        let event = insert_event(&pool, watchdog, user, &"8".repeat(64)).await;
        let before = Utc::now();

        let processed = run_dispatcher(&pool, &test_config())
            .await
            .expect("transport-failure dispatcher pass");
        assert_eq!(processed, 1);

        let (status, attempts, sent_at, next_attempt_at, error) = event_state(&pool, event).await;
        assert_eq!(status, "PENDING", "a transport failure is retryable");
        assert_eq!(attempts, 1);
        assert!(sent_at.is_none());
        assert!(
            next_attempt_at >= before + chrono::Duration::seconds(50),
            "the first retry uses the normal schedule, got {next_attempt_at}"
        );
        let error = error.unwrap_or_default();
        assert!(error.contains("retryable delivery failure"), "{error}");
        assert!(
            error.contains("connection failed") || error.contains("request failed"),
            "the sanitized transport reason is stored: {error}"
        );
        assert!(!error.contains("127.0.0.1"), "{error}");
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn dispatcher_defers_non_test_event_during_quiet_hours(pool: PgPool) {
        let user = create_user(&pool, "dispatcher-quiet").await;
        let (base, server) = spawn_server(vec![MockReply {
            status: "204 No Content",
            body: "",
        }])
        .await;
        let watchdog = create_watchdog(&pool, user, &format!("{base}/webhook")).await;
        set_watchdog_schedule(&pool, watchdog, Some(22 * 60), Some(7 * 60), false, 8).await;

        // 23:30 UTC on Dec 17 is 00:30 CET on Dec 18, inside 22:00-07:00.
        let now = DateTime::parse_from_rfc3339("2026-12-17T23:30:00Z")
            .expect("fixed now")
            .with_timezone(&Utc);
        let event = insert_event_at(
            &pool,
            watchdog,
            user,
            &"1".repeat(64),
            now - chrono::Duration::minutes(1),
        )
        .await;

        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        let client = delivery_client().expect("delivery client");
        let processed =
            run_dispatcher_with_shutdown_at(&pool, &test_config(), &client, &shutdown_rx, now)
                .await
                .expect("quiet dispatcher pass");
        assert_eq!(
            processed, 1,
            "the deferred row is claimed and rescheduled once"
        );
        assert_eq!(server.requests.load(Ordering::SeqCst), 0);

        let (status, attempts, sent_at, next_attempt_at, error) = event_state(&pool, event).await;
        assert_eq!(status, "PENDING");
        assert_eq!(attempts, 0, "quiet deferral is not a delivery attempt");
        assert!(sent_at.is_none());
        assert_eq!(
            next_attempt_at,
            DateTime::parse_from_rfc3339("2026-12-18T06:00:00Z")
                .expect("expected quiet end")
                .with_timezone(&Utc),
            "next_attempt_at must jump to 07:00 CET (06:00 UTC)"
        );
        assert!(error.is_none());

        // A TEST alert bypasses quiet hours and is delivered immediately.
        let test_event = insert_event_with_type_at(
            &pool,
            watchdog,
            user,
            &"2".repeat(64),
            "TEST",
            now - chrono::Duration::minutes(1),
        )
        .await;
        let processed =
            run_dispatcher_with_shutdown_at(&pool, &test_config(), &client, &shutdown_rx, now)
                .await
                .expect("test dispatch during quiet hours");
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 1);

        let (status, attempts, sent_at, _, error) = event_state(&pool, test_event).await;
        assert_eq!(status, "SENT");
        assert_eq!(attempts, 1);
        assert!(sent_at.is_some());
        assert!(error.is_none());
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn dispatcher_skips_digest_events_but_sends_test_immediately(pool: PgPool) {
        let user = create_user(&pool, "dispatcher-digest-skip").await;
        let (base, server) = spawn_server(vec![MockReply {
            status: "204 No Content",
            body: "",
        }])
        .await;
        let watchdog = create_watchdog(&pool, user, &format!("{base}/webhook")).await;
        set_watchdog_schedule(&pool, watchdog, None, None, true, 8).await;

        let now = DateTime::parse_from_rfc3339("2026-12-17T12:00:00Z")
            .expect("fixed now")
            .with_timezone(&Utc);
        let pending = insert_event_at(
            &pool,
            watchdog,
            user,
            &"3".repeat(64),
            now - chrono::Duration::minutes(1),
        )
        .await;

        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        let client = delivery_client().expect("delivery client");
        let processed =
            run_dispatcher_with_shutdown_at(&pool, &test_config(), &client, &shutdown_rx, now)
                .await
                .expect("digest-skipping dispatcher pass");
        assert_eq!(processed, 0, "digest events are left for the digest pass");
        assert_eq!(server.requests.load(Ordering::SeqCst), 0);
        let (status, attempts, sent_at, _, _) = event_state(&pool, pending).await;
        assert_eq!(status, "PENDING");
        assert_eq!(attempts, 0);
        assert!(sent_at.is_none());

        let test_event = insert_event_with_type_at(
            &pool,
            watchdog,
            user,
            &"4".repeat(64),
            "TEST",
            now - chrono::Duration::minutes(1),
        )
        .await;
        let processed =
            run_dispatcher_with_shutdown_at(&pool, &test_config(), &client, &shutdown_rx, now)
                .await
                .expect("test alert on digest watchdog");
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 1);
        let (status, attempts, sent_at, _, _) = event_state(&pool, test_event).await;
        assert_eq!(status, "SENT");
        assert_eq!(attempts, 1);
        assert!(sent_at.is_some());
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn dispatcher_skips_pending_events_of_inactive_digest_watchdog(pool: PgPool) {
        let user = create_user(&pool, "dispatcher-inactive-digest").await;
        let (base, server) = spawn_server(Vec::new()).await;
        let watchdog = create_watchdog(&pool, user, &format!("{base}/webhook")).await;
        set_watchdog_schedule(&pool, watchdog, None, None, true, 8).await;
        sqlx::query("UPDATE watchdogs SET is_active = false WHERE id = $1")
            .bind(watchdog)
            .execute(&pool)
            .await
            .expect("deactivate digest watchdog");

        let now = DateTime::parse_from_rfc3339("2026-12-17T12:00:00Z")
            .expect("fixed now")
            .with_timezone(&Utc);
        let pending = insert_event_at(
            &pool,
            watchdog,
            user,
            &"e".repeat(64),
            now - chrono::Duration::minutes(1),
        )
        .await;

        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        let client = delivery_client().expect("delivery client");
        let processed =
            run_dispatcher_with_shutdown_at(&pool, &test_config(), &client, &shutdown_rx, now)
                .await
                .expect("inactive digest dispatcher pass");
        assert_eq!(processed, 1, "the inactive digest watchdog row is claimed");
        assert_eq!(server.requests.load(Ordering::SeqCst), 0);
        let (status, attempts, sent_at, _, error) = event_state(&pool, pending).await;
        assert_eq!(status, "SKIPPED");
        assert_eq!(attempts, 0);
        assert!(sent_at.is_none());
        assert_eq!(error.as_deref(), Some("watchdog is inactive or deleted"));
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn dispatcher_webpush_missing_config_fails_and_no_subscription_skips(pool: PgPool) {
        let user = create_user(&pool, "dispatcher-webpush-config").await;
        let watchdog = create_watchdog_with_channel(&pool, user, "WEBPUSH", "").await;
        let (base, server) = spawn_server(Vec::new()).await;
        let sender = LocalPushSender::new(base);

        // Missing VAPID configuration fails permanently before any send.
        let event = insert_event(&pool, watchdog, user, &"a1".repeat(32)).await;
        let processed = run_dispatcher_sender(&pool, &test_config(), &sender, Utc::now()).await;
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 0);
        let (status, attempts, sent_at, _, error) = event_state(&pool, event).await;
        assert_eq!(status, "FAILED");
        assert_eq!(attempts, 1);
        assert!(sent_at.is_none());
        assert!(
            error.unwrap_or_default().contains("webpush_not_configured"),
            "error must identify the missing WebPush config"
        );

        // With VAPID configured but no browser subscription, the event is
        // skipped with a clear reason.
        let config = sender.config.clone();
        let event = insert_event(&pool, watchdog, user, &"a2".repeat(32)).await;
        let processed = run_dispatcher_sender(&pool, &config, &sender, Utc::now()).await;
        assert_eq!(processed, 1);
        let (status, attempts, sent_at, _, error) = event_state(&pool, event).await;
        assert_eq!(status, "SKIPPED");
        assert_eq!(attempts, 0);
        assert!(sent_at.is_none());
        assert_eq!(error.as_deref(), Some("webpush_no_subscription"));
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn dispatcher_webpush_success_updates_stats_and_410_removes_subscription(pool: PgPool) {
        let user = create_user(&pool, "dispatcher-webpush-success").await;
        let watchdog = create_watchdog_with_channel(&pool, user, "WEBPUSH", "").await;
        let first = insert_push_subscription(
            &pool,
            user,
            "https://fcm.googleapis.com/fcm/send/first-token",
        )
        .await;
        let stale = insert_push_subscription(
            &pool,
            user,
            "https://fcm.googleapis.com/fcm/send/stale-token",
        )
        .await;

        let (base, server) = spawn_server(vec![
            MockReply {
                status: "201 Created",
                body: "",
            },
            MockReply {
                status: "410 Gone",
                body: "{}",
            },
            MockReply {
                status: "201 Created",
                body: "",
            },
        ])
        .await;
        let sender = LocalPushSender::new(base);
        let config = sender.config.clone();

        let event = insert_event_due(&pool, watchdog, user, &"b1".repeat(32), -2.0).await;
        let before = Utc::now();
        let processed = run_dispatcher_sender(&pool, &config, &sender, before).await;
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 2);
        let (status, attempts, sent_at, _, error) = event_state(&pool, event).await;
        assert_eq!(status, "SENT");
        assert_eq!(attempts, 1);
        assert!(sent_at.is_some());
        assert!(error.is_none());

        let (success_at, failure_at, failure_count) = subscription_state(&pool, first).await;
        assert!(
            success_at.is_some(),
            "successful subscription stats updated"
        );
        assert!(failure_at.is_none());
        assert_eq!(failure_count, 0);
        let stale_exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM push_subscriptions WHERE id = $1)",
        )
        .bind(stale)
        .fetch_one(&pool)
        .await
        .expect("stale lookup");
        assert!(!stale_exists, "410 must delete the stale subscription");

        // A second event only targets the surviving subscription.
        let second = insert_event_due(&pool, watchdog, user, &"b2".repeat(32), -1.0).await;
        let processed = run_dispatcher_sender(&pool, &config, &sender, Utc::now()).await;
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 3);
        let (status, attempts, _, _, _) = event_state(&pool, second).await;
        assert_eq!(status, "SENT");
        assert_eq!(attempts, 1);

        let payloads = sender.payloads();
        assert_eq!(payloads.len(), 3);
        let payload: Value = serde_json::from_str(&payloads[0]).expect("WebPush JSON payload");
        for key in ["title", "body", "url", "tag"] {
            assert!(payload.get(key).is_some(), "missing payload key {key}");
        }
        assert!(payload["title"].as_str().unwrap().contains("Nowa stacja"));
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn dispatcher_webpush_transient_and_429_reschedule(pool: PgPool) {
        let user = create_user(&pool, "dispatcher-webpush-retry").await;
        let watchdog = create_watchdog_with_channel(&pool, user, "WEBPUSH", "").await;
        let subscription = insert_push_subscription(
            &pool,
            user,
            "https://fcm.googleapis.com/fcm/send/retry-token",
        )
        .await;
        let (base, server) = spawn_server(vec![
            MockReply {
                status: "500 Internal Server Error",
                body: "oops",
            },
            MockReply {
                status: "429 Too Many Requests",
                body: r#"{"retry_after": 90}"#,
            },
        ])
        .await;
        let sender = LocalPushSender::new(base);
        let config = sender.config.clone();

        let event = insert_event(&pool, watchdog, user, &"c1".repeat(32)).await;
        let before = Utc::now();
        let processed = run_dispatcher_sender(&pool, &config, &sender, before).await;
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 1);
        let (status, attempts, sent_at, next_attempt_at, error) = event_state(&pool, event).await;
        assert_eq!(status, "PENDING");
        assert_eq!(attempts, 1);
        assert!(sent_at.is_none());
        assert!(
            next_attempt_at >= before + chrono::Duration::seconds(50),
            "first retry uses the normal schedule, got {next_attempt_at}"
        );
        let error = error.unwrap_or_default();
        assert!(error.contains("retryable delivery failure"), "{error}");
        assert!(error.contains("HTTP 500"), "{error}");
        let (_, failure_at, failure_count) = subscription_state(&pool, subscription).await;
        assert!(failure_at.is_some());
        assert_eq!(failure_count, 1);

        sqlx::query("UPDATE alert_events SET next_attempt_at = now() WHERE id = $1")
            .bind(event)
            .execute(&pool)
            .await
            .expect("event due again");
        let before_429 = Utc::now();
        let processed = run_dispatcher_sender(&pool, &config, &sender, before_429).await;
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 2);
        let (status, attempts, _, next_attempt_at, error) = event_state(&pool, event).await;
        assert_eq!(status, "PENDING");
        assert_eq!(attempts, 2);
        assert!(
            next_attempt_at >= before_429 + chrono::Duration::seconds(80),
            "provider retry_after must override the schedule, got {next_attempt_at}"
        );
        assert!(
            next_attempt_at <= Utc::now() + chrono::Duration::seconds(100),
            "provider retry_after must not be extended, got {next_attempt_at}"
        );
        let error = error.unwrap_or_default();
        assert!(error.contains("HTTP 429"), "{error}");
        let (_, _, failure_count) = subscription_state(&pool, subscription).await;
        assert_eq!(failure_count, 2);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn dispatcher_webpush_permanent_failure_all_gone_and_test_alert(pool: PgPool) {
        let user = create_user(&pool, "dispatcher-webpush-terminal").await;
        let watchdog = create_watchdog_with_channel(&pool, user, "WEBPUSH", "").await;
        let first = insert_push_subscription(
            &pool,
            user,
            "https://fcm.googleapis.com/fcm/send/permanent-token",
        )
        .await;

        let (base, server) = spawn_server(vec![
            MockReply {
                status: "400 Bad Request",
                body: "{}",
            },
            MockReply {
                status: "404 Not Found",
                body: "{}",
            },
            MockReply {
                status: "202 Accepted",
                body: "",
            },
        ])
        .await;
        let sender = LocalPushSender::new(base);
        let config = sender.config.clone();

        let event = insert_event(&pool, watchdog, user, &"d1".repeat(32)).await;
        let processed = run_dispatcher_sender(&pool, &config, &sender, Utc::now()).await;
        assert_eq!(processed, 1);
        let (status, attempts, _, _, error) = event_state(&pool, event).await;
        assert_eq!(status, "FAILED");
        assert_eq!(attempts, 1);
        assert!(error.unwrap_or_default().contains("HTTP 400"));
        let (_, failure_at, failure_count) = subscription_state(&pool, first).await;
        assert!(failure_at.is_some());
        assert_eq!(failure_count, 1);

        // A 404 with no other subscription removes the row and skips the event.
        let event = insert_event(&pool, watchdog, user, &"d2".repeat(32)).await;
        let processed = run_dispatcher_sender(&pool, &config, &sender, Utc::now()).await;
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 2);
        let (status, attempts, _, _, error) = event_state(&pool, event).await;
        assert_eq!(status, "SKIPPED");
        assert_eq!(attempts, 0);
        assert_eq!(error.as_deref(), Some("webpush_subscription_gone"));
        let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM push_subscriptions")
            .fetch_one(&pool)
            .await
            .expect("count subscriptions");
        assert_eq!(remaining, 0);

        // TEST alerts use the same WebPush path and deliver immediately.
        let fresh = insert_push_subscription(
            &pool,
            user,
            "https://fcm.googleapis.com/fcm/send/test-token",
        )
        .await;
        let now = DateTime::parse_from_rfc3339("2026-12-17T23:30:00Z")
            .expect("fixed now")
            .with_timezone(&Utc);
        set_watchdog_schedule(&pool, watchdog, Some(22 * 60), Some(7 * 60), false, 8).await;
        let test_event = insert_event_with_type_at(
            &pool,
            watchdog,
            user,
            &"d3".repeat(32),
            "TEST",
            now - chrono::Duration::minutes(1),
        )
        .await;
        let processed = run_dispatcher_sender(&pool, &config, &sender, now).await;
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 3);
        let (status, attempts, sent_at, _, error) = event_state(&pool, test_event).await;
        assert_eq!(status, "SENT");
        assert_eq!(attempts, 1);
        assert!(sent_at.is_some());
        assert!(error.is_none());
        let (success_at, _, _) = subscription_state(&pool, fresh).await;
        assert!(success_at.is_some());
    }
}
