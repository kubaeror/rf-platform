//! Daily watchdog digest delivery.
//!
//! A digest-enabled watchdog leaves non-test alert events in `PENDING` for the
//! regular dispatcher and instead receives one grouped message per local
//! calendar day once `digest_hour` has been reached. Quiet hours apply to the
//! digest too: a digest due inside a quiet window is deferred to the window's
//! end using the same `next_quiet_end` helper as the dispatcher.
//!
//! To avoid holding a database row lock across provider network calls, a
//! digest pass first claims the due events in a short transaction by pushing
//! their `next_attempt_at` to a lease timestamp, commits, performs the
//! channel/WebPush fan-out, and then records the outcome (SENT, retry, FAILED,
//! or SKIPPED) in a second short transaction. Concurrent passes skip claimed
//! events while the lease is active; a crash after claiming leaves the events
//! `PENDING` for a later pass after the lease expires. Delivery is at-least-once
//! across a crash between provider acceptance and the completion commit.

use std::time::Duration;

use anyhow::Context;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::watch;
use uuid::Uuid;

use crate::config::Config;
use crate::delivery::{AlertEventRow, DeliveryOutcome, deliver_digest, target_from_channel};
use crate::dispatcher::{
    RetryDecision, apply_webpush_fanout, mark_alert_failed, mark_alert_retry, max_attempts,
    retry_decision, retry_error, summarize_webpush_outcomes,
};
use crate::schedule::{digest_due_with_quiet, is_quiet};
use crate::webpush::{
    PushOutcome, PushSender, PushSubscription, WebPushSender, build_digest_payload,
    fan_out_webpush, serialize_payload,
};

/// Maximum number of events marked/delivered in one digest pass.
pub const MAX_DIGEST_EVENTS: i64 = 100;
/// Maximum number of events listed in the message body.
pub const MAX_DIGEST_ITEMS: usize = 20;
/// Lease applied to claimed digest events while the network delivery runs.
const DIGEST_CLAIM_LEASE: Duration = Duration::from_secs(300);

const DUE_WATCHDOG_IDS_SQL: &str = r"
SELECT id
FROM watchdogs
WHERE is_active
  AND digest_enabled
  AND user_id IS NOT NULL
ORDER BY id
";

const LOCK_WATCHDOG_SQL: &str = r"
SELECT id, user_id, name, channel_type, target_endpoint, digest_hour,
       last_digest_at, quiet_hours_start_min, quiet_hours_end_min
FROM watchdogs
WHERE id = $1
  AND is_active
  AND digest_enabled
  AND user_id IS NOT NULL
FOR UPDATE SKIP LOCKED
";

const DUE_EVENTS_SQL: &str = r"
SELECT id, watchdog_id, user_id, event_type, entity_type, entity_id,
       title, body, payload, status, attempts, next_attempt_at, sent_at,
       error, created_at
FROM alert_events
WHERE watchdog_id = $1
  AND status = 'PENDING'
  AND event_type <> 'TEST'
  AND next_attempt_at <= $2
ORDER BY created_at, id
LIMIT $3
FOR UPDATE
";

#[derive(sqlx::FromRow)]
struct DigestWatchdogRow {
    id: Uuid,
    user_id: Uuid,
    name: String,
    channel_type: String,
    target_endpoint: String,
    digest_hour: i16,
    last_digest_at: Option<DateTime<Utc>>,
    quiet_hours_start_min: Option<i16>,
    quiet_hours_end_min: Option<i16>,
}

/// Build one digest message from up to [`MAX_DIGEST_EVENTS`] queued events.
///
/// The subject is `Podsumowanie dzienne: <watchdog name>`; the body lists the
/// first [`MAX_DIGEST_ITEMS`] events with their details/deep links and appends
/// `… i N więcej` when more are grouped.
pub fn build_digest_message(
    watchdog_name: &str,
    events: &[AlertEventRow],
    public_base_url: &str,
) -> String {
    let mut message = format!("Podsumowanie dzienne: {}", watchdog_name.trim());
    message.push_str("\n\n");

    for (index, event) in events.iter().take(MAX_DIGEST_ITEMS).enumerate() {
        let title = event.title.trim();
        let title = if title.is_empty() {
            event.event_type.trim()
        } else {
            title
        };
        message.push_str(&format!("{}. {title}", index + 1));

        let body = event.body.trim();
        if !body.is_empty() {
            message.push('\n');
            message.push_str(body);
        }

        let link = event
            .payload
            .get("link")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|link| !link.is_empty());
        if let Some(link) = link
            && !body.contains(link)
        {
            message.push('\n');
            message.push_str(link);
        }
        message.push_str("\n\n");
    }

    let hidden = events.len().saturating_sub(MAX_DIGEST_ITEMS);
    if hidden > 0 {
        message.push_str(&format!("… i {hidden} więcej\n\n"));
    }

    let base = public_base_url.trim().trim_end_matches('/');
    if !base.is_empty() {
        message.push_str(base);
    } else {
        while message.ends_with('\n') {
            message.pop();
        }
    }

    message
}

/// Standalone digest pass using the current time and no shutdown signal.
pub async fn run_digest(
    pool: &PgPool,
    config: &Config,
    client: &reqwest::Client,
    now: DateTime<Utc>,
) -> anyhow::Result<usize> {
    let (_shutdown_tx, shutdown_rx) = watch::channel(false);
    run_digest_with_shutdown(pool, config, client, &shutdown_rx, now).await
}

/// Run one digest pass, stopping before the next watchdog when `shutdown`
/// becomes `true`. Returns the number of due watchdogs processed (including a
/// due watchdog with no events, whose `last_digest_at` was advanced).
pub async fn run_digest_with_shutdown(
    pool: &PgPool,
    config: &Config,
    client: &reqwest::Client,
    shutdown: &watch::Receiver<bool>,
    now: DateTime<Utc>,
) -> anyhow::Result<usize> {
    let sender = WebPushSender { client, config };
    run_digest_with_shutdown_sender(pool, config, client, shutdown, now, &sender).await
}

enum WebPushDigestDelivery {
    ConfigDisabled,
    NoSubscription,
    FanOut(Vec<PushOutcome>),
}

async fn run_digest_with_shutdown_sender(
    pool: &PgPool,
    config: &Config,
    client: &reqwest::Client,
    shutdown: &watch::Receiver<bool>,
    now: DateTime<Utc>,
    push_sender: &dyn PushSender,
) -> anyhow::Result<usize> {
    let candidates: Vec<Uuid> = sqlx::query_scalar(DUE_WATCHDOG_IDS_SQL)
        .fetch_all(pool)
        .await
        .context("listing digest watchdogs")?;

    let mut processed = 0;

    for watchdog_id in candidates {
        if *shutdown.borrow() {
            break;
        }

        // Claim phase: lock only long enough to validate the schedule and mark
        // the selected events with a short delivery lease, then commit before
        // any provider request.
        let mut claim_tx = pool
            .begin()
            .await
            .context("starting digest claim transaction")?;
        let watchdog: Option<DigestWatchdogRow> = sqlx::query_as(LOCK_WATCHDOG_SQL)
            .bind(watchdog_id)
            .fetch_optional(&mut *claim_tx)
            .await
            .context("locking a digest watchdog")?;
        let Some(watchdog) = watchdog else {
            claim_tx
                .rollback()
                .await
                .context("releasing skipped digest watchdog")?;
            continue;
        };

        if !digest_due_with_quiet(
            true,
            watchdog.digest_hour,
            watchdog.quiet_hours_start_min,
            watchdog.quiet_hours_end_min,
            watchdog.last_digest_at,
            now,
        ) {
            claim_tx
                .commit()
                .await
                .context("committing skipped digest transaction")?;
            continue;
        }
        if is_quiet(
            watchdog.quiet_hours_start_min,
            watchdog.quiet_hours_end_min,
            now,
        ) {
            claim_tx
                .commit()
                .await
                .context("committing quiet digest transaction")?;
            continue;
        }

        let events: Vec<AlertEventRow> = sqlx::query_as(DUE_EVENTS_SQL)
            .bind(watchdog.id)
            .bind(now)
            .bind(MAX_DIGEST_EVENTS)
            .fetch_all(&mut *claim_tx)
            .await
            .context("loading due digest events")?;

        if events.is_empty() {
            // A failed digest leaves its events PENDING with a future
            // `next_attempt_at`; only advance `last_digest_at` when the
            // watchdog truly has no non-test events waiting, otherwise the
            // scheduled retry (or another pass's lease) would be skipped until
            // the next local day.
            let has_pending: bool = sqlx::query_scalar(
                "SELECT EXISTS(\
                     SELECT 1 FROM alert_events \
                     WHERE watchdog_id = $1 AND status = 'PENDING' \
                       AND event_type <> 'TEST'\
                 )",
            )
            .bind(watchdog.id)
            .fetch_one(&mut *claim_tx)
            .await
            .context("checking pending digest events")?;

            if has_pending {
                claim_tx
                    .commit()
                    .await
                    .context("committing waiting digest transaction")?;
                continue;
            }

            sqlx::query("UPDATE watchdogs SET last_digest_at = $2 WHERE id = $1")
                .bind(watchdog.id)
                .bind(now)
                .execute(&mut *claim_tx)
                .await
                .context("recording empty digest pass")?;
            claim_tx
                .commit()
                .await
                .context("committing empty digest transaction")?;
            processed += 1;
            tracing::debug!(watchdog_id = %watchdog.id, "digest due with no events");
            continue;
        }

        let lease_until = now
            + chrono::Duration::from_std(DIGEST_CLAIM_LEASE)
                .unwrap_or_else(|_| chrono::Duration::minutes(5));
        for event in &events {
            sqlx::query(
                "UPDATE alert_events SET next_attempt_at = $2 \
                 WHERE id = $1 AND status = 'PENDING'",
            )
            .bind(event.id)
            .bind(lease_until)
            .execute(&mut *claim_tx)
            .await
            .context("claiming digest event")?;
        }

        let is_webpush = watchdog.channel_type.eq_ignore_ascii_case("WEBPUSH");
        let subscriptions: Vec<PushSubscription> = if is_webpush {
            sqlx::query_as(
                "SELECT id, endpoint, p256dh, auth FROM push_subscriptions \
                 WHERE user_id = $1 ORDER BY created_at, id",
            )
            .bind(watchdog.user_id)
            .fetch_all(&mut *claim_tx)
            .await
            .context("loading digest WebPush subscriptions")?
        } else {
            Vec::new()
        };
        claim_tx
            .commit()
            .await
            .context("committing digest claim transaction")?;

        if is_webpush {
            let delivery =
                deliver_webpush_digest(config, &watchdog, &events, &subscriptions, push_sender)
                    .await;
            let mut final_tx = pool
                .begin()
                .await
                .context("starting digest completion transaction")?;
            match delivery {
                WebPushDigestDelivery::ConfigDisabled => {
                    mark_digest_permanent_failed(&mut final_tx, &events, "webpush_not_configured")
                        .await?;
                    tracing::warn!(
                        watchdog_id = %watchdog.id,
                        "digest WebPush failed: webpush_not_configured"
                    );
                }
                WebPushDigestDelivery::NoSubscription => {
                    mark_digest_skipped(&mut final_tx, &events, "webpush_no_subscription").await?;
                }
                WebPushDigestDelivery::FanOut(outcomes) => {
                    apply_webpush_fanout(&mut final_tx, &subscriptions, &outcomes, now).await?;
                    let summary = summarize_webpush_outcomes(&outcomes);
                    if summary.delivered {
                        for event in &events {
                            mark_digest_event_sent(&mut final_tx, event.id, now).await?;
                        }
                        sqlx::query("UPDATE watchdogs SET last_digest_at = $2 WHERE id = $1")
                            .bind(watchdog.id)
                            .bind(now)
                            .execute(&mut *final_tx)
                            .await
                            .context("recording digest WebPush delivery")?;
                        tracing::debug!(
                            watchdog_id = %watchdog.id,
                            events = events.len(),
                            "daily digest delivered via WebPush"
                        );
                    } else if let Some(reason) = summary.transient_reason {
                        schedule_digest_retry(
                            &mut final_tx,
                            &events,
                            config,
                            summary.retry_after.unwrap_or(Duration::ZERO),
                            &reason,
                            now,
                        )
                        .await?;
                    } else if let Some(reason) = summary.permanent_reason {
                        mark_digest_permanent_failed(&mut final_tx, &events, &reason).await?;
                    } else {
                        let reason = if summary.gone {
                            "webpush_subscription_gone"
                        } else {
                            "webpush_no_subscription"
                        };
                        mark_digest_skipped(&mut final_tx, &events, reason).await?;
                    }
                }
            }
            final_tx
                .commit()
                .await
                .context("committing digest completion transaction")?;
            processed += 1;
            continue;
        }

        let message = build_digest_message(&watchdog.name, &events, &config.public_base_url);
        let outcome = match target_from_channel(&watchdog.channel_type, &watchdog.target_endpoint) {
            Some(target) => deliver_digest(client, &target, &message, config).await,
            None => DeliveryOutcome::Permanent(
                "unsupported watchdog channel or empty target".to_string(),
            ),
        };

        let mut final_tx = pool
            .begin()
            .await
            .context("starting digest completion transaction")?;
        match outcome {
            DeliveryOutcome::Sent => {
                for event in &events {
                    mark_digest_event_sent(&mut final_tx, event.id, now).await?;
                }
                sqlx::query("UPDATE watchdogs SET last_digest_at = $2 WHERE id = $1")
                    .bind(watchdog.id)
                    .bind(now)
                    .execute(&mut *final_tx)
                    .await
                    .context("recording digest delivery")?;
                tracing::debug!(
                    watchdog_id = %watchdog.id,
                    events = events.len(),
                    "daily digest delivered"
                );
            }
            DeliveryOutcome::Retry { after, reason } => {
                schedule_digest_retry(&mut final_tx, &events, config, after, &reason, now).await?;
            }
            DeliveryOutcome::Permanent(message) => {
                mark_digest_permanent_failed(&mut final_tx, &events, &message).await?;
            }
        }
        final_tx
            .commit()
            .await
            .context("committing digest completion transaction")?;
        processed += 1;
    }

    Ok(processed)
}

async fn deliver_webpush_digest(
    config: &Config,
    watchdog: &DigestWatchdogRow,
    events: &[AlertEventRow],
    subscriptions: &[PushSubscription],
    sender: &dyn PushSender,
) -> WebPushDigestDelivery {
    if !config.webpush_enabled() {
        return WebPushDigestDelivery::ConfigDisabled;
    }
    if subscriptions.is_empty() {
        return WebPushDigestDelivery::NoSubscription;
    }
    let payload = serialize_payload(&build_digest_payload(
        watchdog.id,
        &watchdog.name,
        events,
        &config.public_base_url,
    ));
    let outcomes = fan_out_webpush(sender, subscriptions, &payload).await;
    WebPushDigestDelivery::FanOut(outcomes)
}

async fn mark_digest_event_sent(
    tx: &mut Transaction<'_, Postgres>,
    event_id: Uuid,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE alert_events \
         SET status = 'SENT', sent_at = $2, \
             attempts = attempts + 1, error = NULL \
         WHERE id = $1 AND status = 'PENDING'",
    )
    .bind(event_id)
    .bind(now)
    .execute(&mut **tx)
    .await
    .context("marking digest event sent")?;
    Ok(())
}

async fn mark_digest_permanent_failed(
    tx: &mut Transaction<'_, Postgres>,
    events: &[AlertEventRow],
    reason: &str,
) -> anyhow::Result<()> {
    for event in events {
        let attempts = event.attempts.saturating_add(1);
        mark_alert_failed(tx, event.id, attempts, reason).await?;
        tracing::warn!(
            event_id = %event.id,
            attempts,
            "digest event failed permanently"
        );
    }
    Ok(())
}

async fn schedule_digest_retry(
    tx: &mut Transaction<'_, Postgres>,
    events: &[AlertEventRow],
    config: &Config,
    after: Duration,
    reason: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    for event in events {
        let attempts = event.attempts.saturating_add(1);
        match retry_decision(attempts, max_attempts(config), after) {
            RetryDecision::Fail => {
                let error = retry_error(reason, true);
                mark_alert_failed(tx, event.id, attempts, &error).await?;
                tracing::warn!(
                    event_id = %event.id,
                    attempts,
                    reason,
                    "digest event exhausted delivery attempts"
                );
            }
            RetryDecision::Retry(delay) => {
                let next_attempt_at = now
                    + chrono::Duration::from_std(delay)
                        .unwrap_or_else(|_| chrono::Duration::hours(6));
                let error = retry_error(reason, false);
                mark_alert_retry(tx, event.id, attempts, next_attempt_at, &error).await?;
                tracing::warn!(
                    event_id = %event.id,
                    attempts,
                    delay_secs = delay.as_secs_f64(),
                    reason,
                    "digest event scheduled for retry"
                );
            }
        }
    }
    Ok(())
}

async fn mark_digest_skipped(
    tx: &mut Transaction<'_, Postgres>,
    events: &[AlertEventRow],
    reason: &str,
) -> anyhow::Result<()> {
    for event in events {
        sqlx::query(
            "UPDATE alert_events SET status = 'SKIPPED', error = $2 \
             WHERE id = $1 AND status = 'PENDING'",
        )
        .bind(event.id)
        .bind(reason)
        .execute(&mut **tx)
        .await
        .context("marking digest event skipped")?;
    }
    tracing::warn!(reason, "digest events skipped");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use chrono::{DateTime, Utc};
    use serde_json::{Value, json};
    use sqlx::PgPool;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::watch;
    use uuid::Uuid;

    use super::*;
    use crate::dispatcher::delivery_client;
    use crate::webpush::test_support::{LocalPushSender, generated_subscription_keys};

    struct MockReply {
        status: &'static str,
        body: &'static str,
    }

    struct MockState {
        replies: Mutex<VecDeque<MockReply>>,
        requests: AtomicUsize,
        bodies: Mutex<Vec<String>>,
    }

    async fn spawn_server(replies: Vec<MockReply>) -> (String, Arc<MockState>) {
        spawn_mock_server(replies, Duration::ZERO).await
    }

    async fn spawn_mock_server(
        replies: Vec<MockReply>,
        delay: Duration,
    ) -> (String, Arc<MockState>) {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock server");
        let address = listener.local_addr().expect("mock server address");
        let state = Arc::new(MockState {
            replies: Mutex::new(replies.into()),
            requests: AtomicUsize::new(0),
            bodies: Mutex::new(Vec::new()),
        });
        let server_state = Arc::clone(&state);

        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let body = drain_request(&mut stream).await;
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                server_state.bodies.lock().expect("bodies").push(body);
                let reply = {
                    let mut replies = server_state.replies.lock().expect("replies");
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

    async fn drain_request(stream: &mut tokio::net::TcpStream) -> String {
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

        let end = header_end.unwrap_or(buffer.len());
        String::from_utf8_lossy(&buffer[end..]).to_string()
    }

    fn test_config() -> Config {
        Config::from_lookup(|_| None).expect("default config")
    }

    fn fixed_time(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .expect("valid timestamp")
            .with_timezone(&Utc)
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

    async fn create_digest_watchdog(
        pool: &PgPool,
        user_id: Uuid,
        channel_type: &str,
        target_endpoint: &str,
        digest_enabled: bool,
        digest_hour: i16,
    ) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO watchdogs \
             (user_id, name, channel_type, target_endpoint, freq_min_hz, event_types, \
              digest_enabled, digest_hour) \
             VALUES ($1, 'Watchdog digest', $2, $3, 145000000, ARRAY['STATION_NEW'], $4, $5) \
             RETURNING id",
        )
        .bind(user_id)
        .bind(channel_type)
        .bind(target_endpoint)
        .bind(digest_enabled)
        .bind(digest_hour)
        .fetch_one(pool)
        .await
        .expect("digest watchdog is created")
    }

    #[allow(clippy::too_many_arguments)]
    async fn insert_event(
        pool: &PgPool,
        watchdog_id: Uuid,
        user_id: Uuid,
        event_type: &str,
        title: &str,
        body: &str,
        link: Option<&str>,
        next_attempt_at: DateTime<Utc>,
    ) -> Uuid {
        let payload = match link {
            Some(link) => json!({"link": link}),
            None => json!({}),
        };
        sqlx::query_scalar(
            "INSERT INTO alert_events \
             (watchdog_id, user_id, event_type, entity_type, entity_id, title, body, \
              payload, dedupe_key, next_attempt_at) \
             VALUES ($1, $2, $3, 'STATION', 'entity-1', $4, $5, $6, $7, $8) \
             RETURNING id",
        )
        .bind(watchdog_id)
        .bind(user_id)
        .bind(event_type)
        .bind(title)
        .bind(body)
        .bind(payload)
        .bind(Uuid::new_v4().to_string())
        .bind(next_attempt_at)
        .fetch_one(pool)
        .await
        .expect("alert event is inserted")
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

    async fn last_digest_at(pool: &PgPool, watchdog_id: Uuid) -> Option<DateTime<Utc>> {
        sqlx::query_scalar("SELECT last_digest_at FROM watchdogs WHERE id = $1")
            .bind(watchdog_id)
            .fetch_one(pool)
            .await
            .expect("watchdog is loaded")
    }

    fn event_row(index: usize) -> AlertEventRow {
        let now = fixed_time("2026-12-17T12:00:00Z");
        AlertEventRow {
            id: Uuid::new_v4(),
            watchdog_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            event_type: "STATION_NEW".to_string(),
            entity_type: "STATION".to_string(),
            entity_id: format!("entity-{index}"),
            title: format!("Tytuł {index}"),
            body: format!("Treść {index}"),
            payload: json!({"link": format!("https://rf.example/events/{index}")}),
            status: "PENDING".to_string(),
            attempts: 0,
            next_attempt_at: now,
            sent_at: None,
            error: None,
            created_at: now,
        }
    }

    #[test]
    fn digest_message_limits_entries_and_includes_links() {
        let events: Vec<AlertEventRow> = (1..=25).map(event_row).collect();
        let message = build_digest_message("Watchdog Warszawa", &events, "https://rf.example/");

        assert!(message.starts_with("Podsumowanie dzienne: Watchdog Warszawa"));
        assert!(message.contains("1. Tytuł 1"));
        assert!(message.contains("20. Tytuł 20"));
        assert!(!message.contains("Tytuł 21"));
        assert!(message.contains("https://rf.example/events/1"));
        assert!(message.contains("… i 5 więcej"));
        assert!(message.trim_end().ends_with("https://rf.example"));
        assert!(message.len() <= 10_000);

        let exact = build_digest_message("Watchdog", &events[..20], "https://rf.example");
        assert!(!exact.contains("więcej"));
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn digest_groups_events_into_one_message_and_marks_them_sent(pool: PgPool) {
        let user = create_user(&pool, "digest-group").await;
        let (base, server) = spawn_server(vec![MockReply {
            status: "204 No Content",
            body: "",
        }])
        .await;
        let watchdog = create_digest_watchdog(
            &pool,
            user,
            "DISCORD_WEBHOOK",
            &format!("{base}/webhook"),
            true,
            8,
        )
        .await;
        let now = fixed_time("2026-12-17T12:00:00Z");
        let due = now - chrono::Duration::minutes(1);
        let mut events = Vec::new();
        for index in 1..=3 {
            events.push(
                insert_event(
                    &pool,
                    watchdog,
                    user,
                    "STATION_NEW",
                    &format!("Nowa stacja {index}"),
                    &format!("Stacja {index} dodana."),
                    Some(&format!("https://rf.example/map?station={index}")),
                    due,
                )
                .await,
            );
        }

        let client = delivery_client().expect("delivery client");
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        let processed = run_digest_with_shutdown(&pool, &test_config(), &client, &shutdown_rx, now)
            .await
            .expect("digest pass");
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 1);

        let body = server
            .bodies
            .lock()
            .expect("bodies")
            .first()
            .cloned()
            .expect("body");
        let payload: Value = serde_json::from_str(&body).expect("discord JSON body");
        let content = payload["content"].as_str().expect("content string");
        assert!(content.contains("Podsumowanie dzienne: Watchdog digest"));
        for index in 1..=3 {
            assert!(content.contains(&format!("Nowa stacja {index}")));
            assert!(content.contains(&format!("https://rf.example/map?station={index}")));
        }
        assert!(content.contains("http://localhost:5173"));

        for event in events {
            let (status, attempts, sent_at, _, error) = event_state(&pool, event).await;
            assert_eq!(status, "SENT");
            assert_eq!(attempts, 1);
            assert_eq!(sent_at, Some(now));
            assert!(error.is_none());
        }
        assert_eq!(last_digest_at(&pool, watchdog).await, Some(now));

        let processed = run_digest_with_shutdown(&pool, &test_config(), &client, &shutdown_rx, now)
            .await
            .expect("second digest pass");
        assert_eq!(processed, 0, "one digest per local calendar day");
        assert_eq!(server.requests.load(Ordering::SeqCst), 1);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn digest_without_events_advances_last_digest_at(pool: PgPool) {
        let user = create_user(&pool, "digest-empty").await;
        let watchdog = create_digest_watchdog(
            &pool,
            user,
            "DISCORD_WEBHOOK",
            "https://discord.com/api/webhooks/1/token",
            true,
            8,
        )
        .await;
        let now = fixed_time("2026-12-17T12:00:00Z");
        let client = delivery_client().expect("delivery client");
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);

        let processed = run_digest_with_shutdown(&pool, &test_config(), &client, &shutdown_rx, now)
            .await
            .expect("empty digest pass");
        assert_eq!(processed, 1);
        assert_eq!(last_digest_at(&pool, watchdog).await, Some(now));

        let processed = run_digest_with_shutdown(&pool, &test_config(), &client, &shutdown_rx, now)
            .await
            .expect("repeat digest pass");
        assert_eq!(processed, 0);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn digest_failure_keeps_events_pending_and_schedules_retry(pool: PgPool) {
        let user = create_user(&pool, "digest-retry").await;
        let (base, server) = spawn_server(vec![
            MockReply {
                status: "500 Internal Server Error",
                body: "oops",
            },
            MockReply {
                status: "204 No Content",
                body: "",
            },
        ])
        .await;
        let watchdog = create_digest_watchdog(
            &pool,
            user,
            "DISCORD_WEBHOOK",
            &format!("{base}/webhook"),
            true,
            8,
        )
        .await;
        let now = fixed_time("2026-12-17T12:00:00Z");
        let due = now - chrono::Duration::minutes(1);
        let first = insert_event(
            &pool,
            watchdog,
            user,
            "STATION_NEW",
            "Pierwsze",
            "Treść",
            None,
            due,
        )
        .await;
        let second = insert_event(
            &pool,
            watchdog,
            user,
            "STATION_NEW",
            "Drugie",
            "Treść",
            None,
            due,
        )
        .await;

        let client = delivery_client().expect("delivery client");
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        let processed = run_digest_with_shutdown(&pool, &test_config(), &client, &shutdown_rx, now)
            .await
            .expect("failing digest pass");
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 1);
        assert_eq!(last_digest_at(&pool, watchdog).await, None);

        for event in [first, second] {
            let (status, attempts, sent_at, next_attempt_at, error) =
                event_state(&pool, event).await;
            assert_eq!(status, "PENDING");
            assert_eq!(attempts, 1);
            assert!(sent_at.is_none());
            assert_eq!(next_attempt_at, now + chrono::Duration::seconds(60));
            let error = error.unwrap_or_default();
            assert!(error.contains("retryable"), "{error}");
            assert!(error.contains("HTTP 500"), "{error}");
        }

        // A tick before the retry is due must not advance last_digest_at,
        // otherwise the scheduled retry would be skipped for the rest of the day.
        let between_now = now + chrono::Duration::seconds(5);
        let processed =
            run_digest_with_shutdown(&pool, &test_config(), &client, &shutdown_rx, between_now)
                .await
                .expect("waiting digest pass");
        assert_eq!(processed, 0);
        assert_eq!(server.requests.load(Ordering::SeqCst), 1);
        assert_eq!(last_digest_at(&pool, watchdog).await, None);

        let retry_now = now + chrono::Duration::seconds(61);
        let processed =
            run_digest_with_shutdown(&pool, &test_config(), &client, &shutdown_rx, retry_now)
                .await
                .expect("retry digest pass");
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 2);
        for event in [first, second] {
            let (status, attempts, sent_at, _, error) = event_state(&pool, event).await;
            assert_eq!(status, "SENT");
            assert_eq!(attempts, 2);
            assert_eq!(sent_at, Some(retry_now));
            assert!(error.is_none());
        }
        assert_eq!(last_digest_at(&pool, watchdog).await, Some(retry_now));
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn digest_missing_telegram_token_fails_events(pool: PgPool) {
        let user = create_user(&pool, "digest-telegram-token").await;
        let watchdog = create_digest_watchdog(&pool, user, "TELEGRAM", "-100123", true, 8).await;
        let now = fixed_time("2026-12-17T12:00:00Z");
        let event = insert_event(
            &pool,
            watchdog,
            user,
            "STATION_NEW",
            "Alert",
            "Treść",
            None,
            now - chrono::Duration::minutes(1),
        )
        .await;

        let client = delivery_client().expect("delivery client");
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        let processed = run_digest_with_shutdown(&pool, &test_config(), &client, &shutdown_rx, now)
            .await
            .expect("missing-token digest pass");
        assert_eq!(processed, 1);

        let (status, attempts, sent_at, _, error) = event_state(&pool, event).await;
        assert_eq!(status, "FAILED");
        assert_eq!(attempts, 1);
        assert!(sent_at.is_none());
        assert!(
            error.unwrap_or_default().contains("TELEGRAM_BOT_TOKEN"),
            "permanent failure names the missing token"
        );
        assert_eq!(last_digest_at(&pool, watchdog).await, None);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn digest_stops_when_shutdown_is_signalled(pool: PgPool) {
        let user = create_user(&pool, "digest-shutdown").await;
        let (base, server) = spawn_server(Vec::new()).await;
        let watchdog = create_digest_watchdog(
            &pool,
            user,
            "DISCORD_WEBHOOK",
            &format!("{base}/webhook"),
            true,
            8,
        )
        .await;
        let now = fixed_time("2026-12-17T12:00:00Z");
        let event = insert_event(
            &pool,
            watchdog,
            user,
            "STATION_NEW",
            "Alert",
            "Treść",
            None,
            now - chrono::Duration::minutes(1),
        )
        .await;

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        shutdown_tx.send(true).expect("shutdown is signalled");
        let client = delivery_client().expect("delivery client");
        let processed = run_digest_with_shutdown(&pool, &test_config(), &client, &shutdown_rx, now)
            .await
            .expect("cancelled digest pass");
        assert_eq!(processed, 0);
        assert_eq!(server.requests.load(Ordering::SeqCst), 0);
        let (status, attempts, sent_at, _, _) = event_state(&pool, event).await;
        assert_eq!(status, "PENDING");
        assert_eq!(attempts, 0);
        assert!(sent_at.is_none());
        assert_eq!(last_digest_at(&pool, watchdog).await, None);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn concurrent_digest_passes_send_only_one_request(pool: PgPool) {
        let user = create_user(&pool, "digest-concurrent").await;
        let (base, server) = spawn_mock_server(
            vec![MockReply {
                status: "204 No Content",
                body: "",
            }],
            Duration::from_millis(150),
        )
        .await;
        let watchdog = create_digest_watchdog(
            &pool,
            user,
            "DISCORD_WEBHOOK",
            &format!("{base}/webhook"),
            true,
            8,
        )
        .await;
        let now = fixed_time("2026-12-17T12:00:00Z");
        let event = insert_event(
            &pool,
            watchdog,
            user,
            "STATION_NEW",
            "Alert",
            "Treść",
            None,
            now - chrono::Duration::minutes(1),
        )
        .await;

        let client = delivery_client().expect("delivery client");
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        let config = test_config();
        let (first, second) = tokio::join!(
            run_digest_with_shutdown(&pool, &config, &client, &shutdown_rx, now),
            run_digest_with_shutdown(&pool, &config, &client, &shutdown_rx, now),
        );
        let first = first.expect("first digest pass");
        let second = second.expect("second digest pass");
        assert_eq!(
            first + second,
            1,
            "only one concurrent pass processes the watchdog"
        );
        assert_eq!(
            server.requests.load(Ordering::SeqCst),
            1,
            "no duplicate digest request"
        );
        let (status, attempts, _, _, _) = event_state(&pool, event).await;
        assert_eq!(status, "SENT");
        assert_eq!(attempts, 1);
        assert_eq!(last_digest_at(&pool, watchdog).await, Some(now));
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
    ) -> Option<(Option<DateTime<Utc>>, Option<DateTime<Utc>>, i32)> {
        sqlx::query_as(
            "SELECT last_success_at, last_failure_at, failure_count \
             FROM push_subscriptions WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(pool)
        .await
        .expect("push subscription state query")
    }

    async fn run_digest_sender(
        pool: &PgPool,
        config: &Config,
        sender: &dyn PushSender,
        now: DateTime<Utc>,
    ) -> usize {
        let client = delivery_client().expect("delivery client");
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        run_digest_with_shutdown_sender(pool, config, &client, &shutdown_rx, now, sender)
            .await
            .expect("WebPush digest pass")
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn digest_webpush_sends_one_combined_notification_per_subscription(pool: PgPool) {
        let user = create_user(&pool, "digest-webpush-combined").await;
        let watchdog = create_digest_watchdog(&pool, user, "WEBPUSH", "", true, 8).await;
        let first = insert_push_subscription(
            &pool,
            user,
            "https://fcm.googleapis.com/fcm/send/digest-first",
        )
        .await;
        let second = insert_push_subscription(
            &pool,
            user,
            "https://updates.push.services.mozilla.com/wpush/v2/digest-second",
        )
        .await;

        let (base, server) = spawn_server(vec![
            MockReply {
                status: "201 Created",
                body: "",
            },
            MockReply {
                status: "202 Accepted",
                body: "",
            },
        ])
        .await;
        let sender = LocalPushSender::new(base);
        let config = sender.config.clone();
        let now = fixed_time("2026-12-17T12:00:00Z");
        let due = now - chrono::Duration::minutes(1);
        let mut events = Vec::new();
        for index in 1..=3 {
            events.push(
                insert_event(
                    &pool,
                    watchdog,
                    user,
                    "STATION_NEW",
                    &format!("Nowa stacja {index}"),
                    &format!("Stacja {index} dodana."),
                    Some(&format!("https://rf.example/map?station={index}")),
                    due,
                )
                .await,
            );
        }

        let processed = run_digest_sender(&pool, &config, &sender, now).await;
        assert_eq!(processed, 1);
        assert_eq!(
            server.requests.load(Ordering::SeqCst),
            2,
            "each subscription receives exactly one combined digest notification"
        );
        let payloads = sender.payloads();
        assert_eq!(payloads.len(), 2);
        for raw in &payloads {
            assert!(
                raw.len() <= 2048,
                "digest WebPush payload must be <= 2048 bytes, got {}",
                raw.len()
            );
            let payload: Value = serde_json::from_str(raw).expect("digest JSON payload");
            assert_eq!(payload["title"], "Podsumowanie dzienne: Watchdog digest");
            let body = payload["body"].as_str().expect("body");
            for index in 1..=3 {
                assert!(body.contains(&format!("Nowa stacja {index}")));
            }
            assert!(body.contains("https://rf.example/map?station=1"));
            assert_eq!(payload["url"], "http://localhost:5173/watchdogs");
            assert!(payload["tag"].as_str().unwrap().starts_with("digest-"));
            assert_eq!(
                payload.as_object().unwrap().len(),
                4,
                "payload keys are exactly title/body/url/tag"
            );
        }

        for event in events {
            let (status, attempts, sent_at, _, error) = event_state(&pool, event).await;
            assert_eq!(status, "SENT");
            assert_eq!(attempts, 1);
            assert_eq!(sent_at, Some(now));
            assert!(error.is_none());
        }
        assert_eq!(last_digest_at(&pool, watchdog).await, Some(now));
        for subscription in [first, second] {
            let (success_at, _, failure_count) = subscription_state(&pool, subscription)
                .await
                .expect("subscription exists");
            assert!(success_at.is_some());
            assert_eq!(failure_count, 0);
        }
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn digest_webpush_missing_config_no_subscription_and_gone(pool: PgPool) {
        let user = create_user(&pool, "digest-webpush-terminal").await;
        let watchdog = create_digest_watchdog(&pool, user, "WEBPUSH", "", true, 8).await;
        let now = fixed_time("2026-12-17T12:00:00Z");
        let due = now - chrono::Duration::minutes(1);
        let (base, server) = spawn_server(Vec::new()).await;
        let sender = LocalPushSender::new(base);

        // Missing VAPID config: events fail permanently.
        let no_config_event = insert_event(
            &pool,
            watchdog,
            user,
            "STATION_NEW",
            "Alert",
            "Treść",
            None,
            due,
        )
        .await;
        let processed = run_digest_sender(&pool, &test_config(), &sender, now).await;
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 0);
        let (status, attempts, _, _, error) = event_state(&pool, no_config_event).await;
        assert_eq!(status, "FAILED");
        assert_eq!(attempts, 1);
        assert!(
            error.unwrap_or_default().contains("webpush_not_configured"),
            "missing config error"
        );
        assert_eq!(last_digest_at(&pool, watchdog).await, None);

        // Configured but no subscription: events are skipped.
        let config = sender.config.clone();
        let no_sub_event = insert_event(
            &pool,
            watchdog,
            user,
            "STATION_NEW",
            "Alert 2",
            "Treść",
            None,
            due,
        )
        .await;
        let processed = run_digest_sender(&pool, &config, &sender, now).await;
        assert_eq!(processed, 1);
        let (status, attempts, _, _, error) = event_state(&pool, no_sub_event).await;
        assert_eq!(status, "SKIPPED");
        assert_eq!(attempts, 0);
        assert_eq!(error.as_deref(), Some("webpush_no_subscription"));

        // A 404 removes the stale subscription and skips the grouped events.
        let stale = insert_push_subscription(
            &pool,
            user,
            "https://fcm.googleapis.com/fcm/send/gone-token",
        )
        .await;
        let server_replies = spawn_server(vec![MockReply {
            status: "410 Gone",
            body: "{}",
        }])
        .await;
        let sender = LocalPushSender::new(server_replies.0);
        let config = sender.config.clone();
        let gone_event = insert_event(
            &pool,
            watchdog,
            user,
            "STATION_NEW",
            "Alert 3",
            "Treść",
            None,
            due,
        )
        .await;
        let processed = run_digest_sender(&pool, &config, &sender, now).await;
        assert_eq!(processed, 1);
        assert_eq!(server_replies.1.requests.load(Ordering::SeqCst), 1);
        let (status, attempts, _, _, error) = event_state(&pool, gone_event).await;
        assert_eq!(status, "SKIPPED");
        assert_eq!(attempts, 0);
        assert_eq!(error.as_deref(), Some("webpush_subscription_gone"));
        assert!(
            subscription_state(&pool, stale).await.is_none(),
            "410 must remove the stale subscription"
        );
        assert_eq!(last_digest_at(&pool, watchdog).await, None);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn digest_webpush_transient_failure_schedules_retry_and_succeeds(pool: PgPool) {
        let user = create_user(&pool, "digest-webpush-retry").await;
        let watchdog = create_digest_watchdog(&pool, user, "WEBPUSH", "", true, 8).await;
        let subscription = insert_push_subscription(
            &pool,
            user,
            "https://fcm.googleapis.com/fcm/send/digest-retry",
        )
        .await;
        let (base, server) = spawn_server(vec![
            MockReply {
                status: "500 Internal Server Error",
                body: "oops",
            },
            MockReply {
                status: "201 Created",
                body: "",
            },
        ])
        .await;
        let sender = LocalPushSender::new(base);
        let config = sender.config.clone();
        let now = fixed_time("2026-12-17T12:00:00Z");
        let due = now - chrono::Duration::minutes(1);
        let first = insert_event(
            &pool,
            watchdog,
            user,
            "STATION_NEW",
            "Pierwsze",
            "Treść",
            None,
            due,
        )
        .await;
        let second = insert_event(
            &pool,
            watchdog,
            user,
            "STATION_NEW",
            "Drugie",
            "Treść",
            None,
            due,
        )
        .await;

        let processed = run_digest_sender(&pool, &config, &sender, now).await;
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 1);
        assert_eq!(last_digest_at(&pool, watchdog).await, None);
        for event in [first, second] {
            let (status, attempts, sent_at, next_attempt_at, error) =
                event_state(&pool, event).await;
            assert_eq!(status, "PENDING");
            assert_eq!(attempts, 1);
            assert!(sent_at.is_none());
            assert_eq!(next_attempt_at, now + chrono::Duration::seconds(60));
            let error = error.unwrap_or_default();
            assert!(error.contains("retryable delivery failure"), "{error}");
            assert!(error.contains("HTTP 500"), "{error}");
        }
        let (_, failure_at, failure_count) = subscription_state(&pool, subscription)
            .await
            .expect("subscription exists");
        assert!(failure_at.is_some());
        assert_eq!(failure_count, 1);

        let retry_now = now + chrono::Duration::seconds(61);
        let processed = run_digest_sender(&pool, &config, &sender, retry_now).await;
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 2);
        for event in [first, second] {
            let (status, attempts, sent_at, _, error) = event_state(&pool, event).await;
            assert_eq!(status, "SENT");
            assert_eq!(attempts, 2);
            assert_eq!(sent_at, Some(retry_now));
            assert!(error.is_none());
        }
        assert_eq!(last_digest_at(&pool, watchdog).await, Some(retry_now));
        let (success_at, _, failure_count) = subscription_state(&pool, subscription)
            .await
            .expect("subscription exists");
        assert!(success_at.is_some());
        assert_eq!(failure_count, 0);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn digest_respects_quiet_hours_and_catches_up_after_window_end(pool: PgPool) {
        let user = create_user(&pool, "digest-quiet").await;
        let (base, server) = spawn_server(vec![MockReply {
            status: "204 No Content",
            body: "",
        }])
        .await;
        let watchdog = create_digest_watchdog(
            &pool,
            user,
            "DISCORD_WEBHOOK",
            &format!("{base}/webhook"),
            true,
            23,
        )
        .await;
        sqlx::query(
            "UPDATE watchdogs
             SET quiet_hours_start_min = 22 * 60, quiet_hours_end_min = 7 * 60
             WHERE id = $1",
        )
        .bind(watchdog)
        .execute(&pool)
        .await
        .expect("quiet hours configured");

        let quiet_now = fixed_time("2026-12-17T22:30:00Z"); // 23:30 CET, inside quiet
        let event = insert_event(
            &pool,
            watchdog,
            user,
            "STATION_NEW",
            "Alert",
            "Treść",
            None,
            quiet_now - chrono::Duration::minutes(1),
        )
        .await;
        let client = delivery_client().expect("delivery client");
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        let processed =
            run_digest_with_shutdown(&pool, &test_config(), &client, &shutdown_rx, quiet_now)
                .await
                .expect("quiet digest pass");
        assert_eq!(processed, 0, "digest waits out quiet hours");
        assert_eq!(server.requests.load(Ordering::SeqCst), 0);
        let (status, attempts, sent_at, next_attempt_at, error) = event_state(&pool, event).await;
        assert_eq!(status, "PENDING");
        assert_eq!(attempts, 0);
        assert!(sent_at.is_none());
        assert_eq!(next_attempt_at, quiet_now - chrono::Duration::minutes(1));
        assert!(error.is_none());
        assert_eq!(last_digest_at(&pool, watchdog).await, None);

        // 07:00 CET next morning = 06:00 UTC: quiet window over, catch-up sends.
        let morning = fixed_time("2026-12-18T06:00:00Z");
        let processed =
            run_digest_with_shutdown(&pool, &test_config(), &client, &shutdown_rx, morning)
                .await
                .expect("catch-up digest pass");
        assert_eq!(processed, 1);
        assert_eq!(server.requests.load(Ordering::SeqCst), 1);
        let (status, attempts, sent_at, _, error) = event_state(&pool, event).await;
        assert_eq!(status, "SENT");
        assert_eq!(attempts, 1);
        assert_eq!(sent_at, Some(morning));
        assert!(error.is_none());
        assert_eq!(last_digest_at(&pool, watchdog).await, Some(morning));
    }
}
