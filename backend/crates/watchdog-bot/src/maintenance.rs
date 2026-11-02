//! Alert outbox retention.
//!
//! The watchdog bot owns only the `alert_events` outbox. Live-source retention
//! (`sonde_positions`, `live_sondes`, `web_sdr_checks`, and
//! `live_repeater_history`) belongs to the `live-workers` binary and must not
//! be duplicated here.
//!
//! Retention follows the design table:
//! - `SENT` events are kept for 30 days after delivery.
//! - `FAILED` and `SKIPPED` events are kept for 90 days after creation.
//! - `PENDING` events are never pruned.

use anyhow::Context;
use sqlx::PgPool;

const DELETE_SENT_SQL: &str = r"
DELETE FROM alert_events
WHERE status = 'SENT'
  AND COALESCE(sent_at, created_at) < now() - interval '30 days'
";

const DELETE_FAILED_SQL: &str = r"
DELETE FROM alert_events
WHERE status IN ('FAILED', 'SKIPPED')
  AND created_at < now() - interval '90 days'
";

/// Delete alert events past their retention window.
///
/// Both deletes run in one transaction. A failure rolls back the whole pass,
/// so the next daily run retries from a consistent state.
pub async fn run_maintenance(pool: &PgPool) -> anyhow::Result<()> {
    let mut tx = pool
        .begin()
        .await
        .context("starting alert retention transaction")?;

    let sent = sqlx::query(DELETE_SENT_SQL)
        .execute(&mut *tx)
        .await
        .context("pruning sent alert events")?
        .rows_affected();

    let failed = sqlx::query(DELETE_FAILED_SQL)
        .execute(&mut *tx)
        .await
        .context("pruning failed alert events")?
        .rows_affected();

    tx.commit()
        .await
        .context("committing alert retention transaction")?;

    tracing::info!(sent, failed, "watchdog alert retention complete");

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use sqlx::PgPool;
    use uuid::Uuid;

    use super::*;

    async fn create_user(pool: &PgPool, username: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO users (username, password_hash) VALUES ($1, 'test-hash') RETURNING id",
        )
        .bind(username)
        .fetch_one(pool)
        .await
        .expect("user is created")
    }

    async fn create_watchdog(pool: &PgPool, user_id: Uuid) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO watchdogs \
             (user_id, name, channel_type, target_endpoint, freq_min_hz) \
             VALUES ($1, 'Retention test', 'DISCORD_WEBHOOK', \
                     'https://discord.com/api/webhooks/1/token', 145000000) \
             RETURNING id",
        )
        .bind(user_id)
        .fetch_one(pool)
        .await
        .expect("watchdog is created")
    }

    #[allow(clippy::too_many_arguments)]
    async fn insert_event(
        pool: &PgPool,
        watchdog_id: Uuid,
        user_id: Uuid,
        status: &str,
        created_days_ago: i32,
        sent_days_ago: Option<i32>,
        dedupe_key: &str,
    ) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO alert_events \
             (watchdog_id, user_id, event_type, entity_type, entity_id, title, body, \
              dedupe_key, status, created_at, sent_at) \
             VALUES ($1, $2, 'TEST', 'TEST', $3, 'Test', 'Test', $4, $5, \
                     now() - make_interval(days => $6), \
                     CASE WHEN $7::int IS NULL THEN NULL \
                          ELSE now() - make_interval(days => $7) END) \
             RETURNING id",
        )
        .bind(watchdog_id)
        .bind(user_id)
        .bind(format!("entity-{dedupe_key}"))
        .bind(dedupe_key)
        .bind(status)
        .bind(created_days_ago)
        .bind(sent_days_ago)
        .fetch_one(pool)
        .await
        .expect("alert event is inserted")
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn maintenance_prunes_only_old_alert_events(pool: PgPool) {
        let user = create_user(&pool, "retention").await;
        let watchdog = create_watchdog(&pool, user).await;

        let sent_old =
            insert_event(&pool, watchdog, user, "SENT", 40, Some(31), &"a".repeat(64)).await;
        // SENT retention is based on the delivery time, not creation time.
        let sent_recent =
            insert_event(&pool, watchdog, user, "SENT", 40, Some(1), &"b".repeat(64)).await;
        let sent_new =
            insert_event(&pool, watchdog, user, "SENT", 1, Some(1), &"c".repeat(64)).await;
        let failed_old =
            insert_event(&pool, watchdog, user, "FAILED", 100, None, &"d".repeat(64)).await;
        let failed_new =
            insert_event(&pool, watchdog, user, "FAILED", 1, None, &"e".repeat(64)).await;
        let skipped_old =
            insert_event(&pool, watchdog, user, "SKIPPED", 100, None, &"f".repeat(64)).await;
        // PENDING rows are never pruned, however old they are.
        let pending_old =
            insert_event(&pool, watchdog, user, "PENDING", 200, None, &"g".repeat(64)).await;
        let pending_new =
            insert_event(&pool, watchdog, user, "PENDING", 1, None, &"h".repeat(64)).await;

        run_maintenance(&pool).await.expect("maintenance pass");

        let remaining: HashSet<Uuid> = sqlx::query_scalar("SELECT id FROM alert_events")
            .fetch_all(&pool)
            .await
            .expect("remaining alert events")
            .into_iter()
            .collect();
        let expected: HashSet<Uuid> = [sent_recent, sent_new, failed_new, pending_old, pending_new]
            .into_iter()
            .collect();

        assert_eq!(
            remaining, expected,
            "only expired SENT/FAILED/SKIPPED rows may be pruned"
        );
        assert!(!remaining.contains(&sent_old));
        assert!(!remaining.contains(&failed_old));
        assert!(!remaining.contains(&skipped_old));
    }
}
