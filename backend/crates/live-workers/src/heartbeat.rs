//! Worker heartbeats, advisory locks, and live retention.
//!
//! Every source task records its outcome in `worker_heartbeats` so the admin
//! page and the 6b health loop can detect a stalled worker. Source tasks also
//! take a Postgres advisory lock named after the source, which keeps two
//! replicas from ingesting the same feed at once.

use std::future::Future;
use std::time::Duration;

use anyhow::bail;
use sqlx::pool::PoolConnection;
use sqlx::{PgPool, Postgres};

use crate::RunStats;

const UPSERT_HEARTBEAT_SQL: &str = r"
INSERT INTO worker_heartbeats
    (worker, status, expected_interval_secs, last_started_at, last_finished_at,
     last_success_at, last_error, items_seen, items_changed, updated_at)
VALUES ($1, $2, $3, now(), now(), CASE WHEN $2 = 'OK' THEN now() ELSE NULL END, $4, $5, $6, now())
ON CONFLICT (worker) DO UPDATE SET
    status = EXCLUDED.status,
    expected_interval_secs = EXCLUDED.expected_interval_secs,
    last_started_at = EXCLUDED.last_started_at,
    last_finished_at = EXCLUDED.last_finished_at,
    last_success_at = CASE WHEN EXCLUDED.status = 'OK' THEN now() ELSE worker_heartbeats.last_success_at END,
    last_error = EXCLUDED.last_error,
    items_seen = EXCLUDED.items_seen,
    items_changed = EXCLUDED.items_changed,
    updated_at = now()
";

/// Heartbeat status values accepted by `worker_heartbeats`.
///
/// `UNKNOWN` is part of the schema CHECK (0008) and is used before a stream has
/// produced its first connection result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeartbeatStatus {
    Running,
    Ok,
    Degraded,
    Failed,
    Unknown,
}

impl HeartbeatStatus {
    /// Database representation, matching `worker_heartbeats_status_chk`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "RUNNING",
            Self::Ok => "OK",
            Self::Degraded => "DEGRADED",
            Self::Failed => "FAILED",
            Self::Unknown => "UNKNOWN",
        }
    }
}

/// Upsert the latest heartbeat for a worker.
///
/// `last_success_at` only moves forward on an `OK` heartbeat, so a later
/// failure keeps the last known good timestamp.
pub async fn upsert_heartbeat(
    pool: &PgPool,
    worker: &str,
    status: HeartbeatStatus,
    expected_interval: Duration,
    stats: RunStats,
    error: Option<&str>,
) -> anyhow::Result<()> {
    let expected_interval_secs = i64::try_from(expected_interval.as_secs()).unwrap_or(i64::MAX);

    sqlx::query(UPSERT_HEARTBEAT_SQL)
        .bind(worker)
        .bind(status.as_str())
        .bind(expected_interval_secs)
        .bind(error)
        .bind(stats.seen)
        .bind(stats.changed)
        .execute(pool)
        .await?;

    Ok(())
}

/// Delete live rows past their retention window.
///
/// Retention follows the design's table: sonde positions and WebSDR checks are
/// kept for 7 days, sondes 7 days after their last position, and repeater
/// history for 90 days. The whole prune runs in one transaction.
pub async fn run_maintenance(pool: &PgPool) -> anyhow::Result<()> {
    let mut tx = pool.begin().await?;

    let sonde_positions =
        sqlx::query("DELETE FROM sonde_positions WHERE observed_at < now() - interval '7 days'")
            .execute(&mut *tx)
            .await?
            .rows_affected();

    let live_sondes =
        sqlx::query("DELETE FROM live_sondes WHERE last_seen_at < now() - interval '7 days'")
            .execute(&mut *tx)
            .await?
            .rows_affected();

    let web_sdr_checks =
        sqlx::query("DELETE FROM web_sdr_checks WHERE checked_at < now() - interval '7 days'")
            .execute(&mut *tx)
            .await?
            .rows_affected();

    let repeater_history = sqlx::query(
        "DELETE FROM live_repeater_history WHERE observed_at < now() - interval '90 days'",
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();

    tx.commit().await?;

    tracing::info!(
        sonde_positions,
        live_sondes,
        web_sdr_checks,
        repeater_history,
        "live retention complete"
    );

    Ok(())
}

/// Run `future` while holding a session advisory lock named after `name`.
///
/// Returns `Ok(None)` without running the future when another replica already
/// holds the lock. The lock is released on completion, on error, and on panic
/// (the connection is closed in that case, which releases every session lock).
pub async fn run_locked<F, T>(pool: &PgPool, name: &str, future: F) -> anyhow::Result<Option<T>>
where
    F: Future<Output = anyhow::Result<T>>,
{
    let mut conn = pool.acquire().await?;

    let acquired: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtext($1))")
        .bind(name)
        .fetch_one(&mut *conn)
        .await?;
    if !acquired {
        return Ok(None);
    }

    let guard = AdvisoryLock {
        conn,
        name: name.to_string(),
        released: false,
    };

    let outcome = future.await;
    let release = guard.release().await;

    match (outcome, release) {
        (Ok(value), Ok(())) => Ok(Some(value)),
        (Ok(_), Err(error)) => Err(error),
        (Err(error), Ok(())) => Err(error),
        (Err(error), Err(release_error)) => {
            tracing::warn!(%release_error, "advisory lock release failed after a source error");
            Err(error)
        }
    }
}

/// Owns the dedicated lock connection and closes it if the lock was not
/// explicitly released.
struct AdvisoryLock {
    conn: PoolConnection<Postgres>,
    name: String,
    released: bool,
}

impl AdvisoryLock {
    async fn release(mut self) -> anyhow::Result<()> {
        let unlocked: bool = sqlx::query_scalar("SELECT pg_advisory_unlock(hashtext($1))")
            .bind(&self.name)
            .fetch_one(&mut *self.conn)
            .await?;
        self.released = true;

        if !unlocked {
            bail!("advisory lock {:?} was not held at release", self.name);
        }

        Ok(())
    }
}

impl Drop for AdvisoryLock {
    fn drop(&mut self) {
        if !self.released {
            // A dropped session releases its advisory locks. This covers a
            // panic in the guarded future and an unlock query that failed
            // before it could release the lock.
            self.conn.close_on_drop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Utc};

    type HeartbeatRow = (
        String,
        Option<DateTime<Utc>>,
        Option<String>,
        i64,
        i64,
        Option<i32>,
    );

    #[test]
    fn heartbeat_status_strings_match_schema() {
        assert_eq!(HeartbeatStatus::Running.as_str(), "RUNNING");
        assert_eq!(HeartbeatStatus::Ok.as_str(), "OK");
        assert_eq!(HeartbeatStatus::Degraded.as_str(), "DEGRADED");
        assert_eq!(HeartbeatStatus::Failed.as_str(), "FAILED");
        assert_eq!(HeartbeatStatus::Unknown.as_str(), "UNKNOWN");
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn heartbeat_upsert_keeps_last_success_on_failure(pool: PgPool) {
        upsert_heartbeat(
            &pool,
            "brandmeister",
            HeartbeatStatus::Ok,
            Duration::from_secs(900),
            RunStats {
                seen: 10,
                changed: 2,
            },
            None,
        )
        .await
        .expect("first heartbeat");

        let (success, error): (Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
            "SELECT last_success_at, last_error FROM worker_heartbeats WHERE worker = $1",
        )
        .bind("brandmeister")
        .fetch_one(&pool)
        .await
        .expect("heartbeat row");
        let first_success = success.expect("OK heartbeat sets last_success_at");
        assert!(error.is_none());

        upsert_heartbeat(
            &pool,
            "brandmeister",
            HeartbeatStatus::Failed,
            Duration::from_secs(900),
            RunStats {
                seen: 5,
                changed: 0,
            },
            Some("upstream returned 503"),
        )
        .await
        .expect("failed heartbeat");

        let (status, success, error, seen, changed, interval): HeartbeatRow = sqlx::query_as(
            "SELECT status, last_success_at, last_error, items_seen, items_changed, \
                    expected_interval_secs \
             FROM worker_heartbeats WHERE worker = $1",
        )
        .bind("brandmeister")
        .fetch_one(&pool)
        .await
        .expect("heartbeat row");

        assert_eq!(status, "FAILED");
        assert_eq!(success, Some(first_success));
        assert_eq!(error.as_deref(), Some("upstream returned 503"));
        assert_eq!(seen, 5);
        assert_eq!(changed, 0);
        assert_eq!(interval, Some(900));
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn maintenance_prunes_only_old_live_rows(pool: PgPool) {
        sqlx::query(
            "INSERT INTO sonde_positions (serial, observed_at) VALUES
                ('OLD', now() - interval '8 days'),
                ('NEW', now())",
        )
        .execute(&pool)
        .await
        .expect("sonde positions");

        sqlx::query(
            "INSERT INTO live_sondes (serial, last_seen_at) VALUES
                ('OLD', now() - interval '8 days'),
                ('NEW', now())",
        )
        .execute(&pool)
        .await
        .expect("live sondes");

        let receiver_id: uuid::Uuid = sqlx::query_scalar(
            "INSERT INTO web_sdr_receivers (name, url)
             VALUES ('Test receiver', 'https://example.test/sdr')
             RETURNING id",
        )
        .fetch_one(&pool)
        .await
        .expect("receiver");

        sqlx::query(
            "INSERT INTO web_sdr_checks (receiver_id, checked_at, status) VALUES
                ($1, now() - interval '8 days', 'OFFLINE'),
                ($1, now(), 'ONLINE')",
        )
        .bind(receiver_id)
        .execute(&pool)
        .await
        .expect("web sdr checks");

        sqlx::query(
            "INSERT INTO live_repeater_history
                (repeater_id, source_type, source_id, observed_at, status, change_kind)
             VALUES
                (gen_random_uuid(), 'BRANDMEISTER', 'old', now() - interval '100 days',
                 'ONLINE', 'NEW'),
                (gen_random_uuid(), 'BRANDMEISTER', 'new', now(), 'ONLINE', 'NEW')",
        )
        .execute(&pool)
        .await
        .expect("repeater history");

        run_maintenance(&pool).await.expect("maintenance");

        assert_eq!(count(&pool, "sonde_positions").await, 1);
        assert_eq!(count(&pool, "live_sondes").await, 1);
        assert_eq!(count(&pool, "web_sdr_checks").await, 1);
        assert_eq!(count(&pool, "live_repeater_history").await, 1);

        let sonde_serial: String = sqlx::query_scalar("SELECT serial FROM sonde_positions")
            .fetch_one(&pool)
            .await
            .expect("remaining position");
        assert_eq!(sonde_serial, "NEW");

        let live_serial: String = sqlx::query_scalar("SELECT serial FROM live_sondes")
            .fetch_one(&pool)
            .await
            .expect("remaining sonde");
        assert_eq!(live_serial, "NEW");

        let history_source: String =
            sqlx::query_scalar("SELECT source_id FROM live_repeater_history")
                .fetch_one(&pool)
                .await
                .expect("remaining history");
        assert_eq!(history_source, "new");

        // The surviving WebSDR check must be the fresh ONLINE row for this
        // receiver, not merely any one row.
        let (check_receiver, check_status): (uuid::Uuid, String) =
            sqlx::query_as("SELECT receiver_id, status FROM web_sdr_checks")
                .fetch_one(&pool)
                .await
                .expect("remaining web sdr check");
        assert_eq!(check_receiver, receiver_id);
        assert_eq!(check_status, "ONLINE");
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn advisory_lock_is_exclusive(pool: PgPool) {
        let mut holder = pool.acquire().await.expect("holder connection");
        let acquired: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtext($1))")
            .bind("test-source")
            .fetch_one(&mut *holder)
            .await
            .expect("holder acquires lock");
        assert!(acquired);

        let blocked = run_locked(&pool, "test-source", async { Ok(7_i32) })
            .await
            .expect("second replica runs");
        assert_eq!(blocked, None, "the lock must exclude a second replica");

        let unlocked: bool = sqlx::query_scalar("SELECT pg_advisory_unlock(hashtext($1))")
            .bind("test-source")
            .fetch_one(&mut *holder)
            .await
            .expect("holder releases lock");
        assert!(unlocked);
        drop(holder);

        let first = run_locked(&pool, "test-source", async { Ok(7_i32) })
            .await
            .expect("lock is free");
        assert_eq!(first, Some(7));

        let second = run_locked(&pool, "test-source", async { Ok(8_i32) })
            .await
            .expect("lock is released after completion");
        assert_eq!(second, Some(8));
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn advisory_lock_is_released_after_an_error(pool: PgPool) {
        let error = run_locked::<_, ()>(&pool, "error-source", async {
            Err(anyhow::anyhow!("simulated source failure"))
        })
        .await
        .expect_err("the source error is returned");
        assert!(error.to_string().contains("simulated source failure"));

        // A later run must be able to take the same lock immediately.
        let acquired = run_locked(&pool, "error-source", async { Ok(9_i32) })
            .await
            .expect("second run");
        assert_eq!(acquired, Some(9), "an error must release the advisory lock");
    }

    async fn count(pool: &PgPool, table: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
            .fetch_one(pool)
            .await
            .expect("count query")
    }
}
