//! Worker heartbeats, advisory locks, and live retention.
//!
//! Every source task records its outcome in `worker_heartbeats` so the admin
//! page and the 6b health loop can detect a stalled worker, and appends one
//! `worker_runs` row per finished run for history. Source tasks also take a
//! Postgres advisory lock named after the source, which keeps two replicas from
//! ingesting the same feed at once.

use std::future::Future;
use std::time::Duration;

use anyhow::bail;
use chrono::{DateTime, Utc};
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

/// Insert one finished run for a catalogued worker.
///
/// The `WHERE EXISTS` guard keeps an unseeded worker (for example a locally
/// renamed heartbeat) from failing the insert with a foreign-key error. Returns
/// `true` when a row was written.
pub async fn record_worker_run(
    pool: &PgPool,
    worker: &str,
    started_at: DateTime<Utc>,
    finished_at: DateTime<Utc>,
    status: HeartbeatStatus,
    stats: RunStats,
    error: Option<&str>,
) -> anyhow::Result<bool> {
    let inserted = sqlx::query(
        "INSERT INTO worker_runs
             (worker, started_at, finished_at, status, items_seen, items_changed, error)
         SELECT $1, $2, $3, $4, $5, $6, $7
         WHERE EXISTS (SELECT 1 FROM worker_catalog WHERE worker = $1)",
    )
    .bind(worker)
    .bind(started_at)
    .bind(finished_at)
    .bind(status.as_str())
    .bind(stats.seen)
    .bind(stats.changed)
    .bind(error)
    .execute(pool)
    .await?
    .rows_affected();

    Ok(inserted > 0)
}

/// Delete live rows past their retention window.
///
/// Retention follows the design's table: sonde positions and WebSDR checks are
/// kept for 7 days, sondes 7 days after their last position, APRS current state
/// 36 hours by default (24-48 h), repeater history and worker runs for 90 days.
/// Mesh position history defaults to 30 days; live mesh rows are pruned on the
/// source schedule (Meshtastic 24 h, MeshCore 90 d). The whole prune runs in one
/// transaction.
pub async fn run_maintenance(pool: &PgPool) -> anyhow::Result<()> {
    run_maintenance_with_retention(pool, 36, 30).await
}

/// [`run_maintenance`] with explicit APRS and mesh-position retention windows.
pub async fn run_maintenance_with_retention(
    pool: &PgPool,
    aprs_retention_hours: i64,
    mesh_position_retention_days: i64,
) -> anyhow::Result<()> {
    let aprs_retention_hours = aprs_retention_hours.clamp(24, 48);
    let mesh_position_retention_days = mesh_position_retention_days.max(1);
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

    let live_aprs = sqlx::query(
        "DELETE FROM live_aprs WHERE last_seen_at < now() - make_interval(hours => $1::int)",
    )
    .bind(aprs_retention_hours)
    .execute(&mut *tx)
    .await?
    .rows_affected();

    let mesh_live = sqlx::query(
        "DELETE FROM live_mesh_nodes
         WHERE (source = 'MESHTASTIC' AND last_seen_at < now() - interval '24 hours')
            OR (source = 'MESHCORE'  AND last_seen_at < now() - interval '90 days')",
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();

    let mesh_positions = sqlx::query(
        "DELETE FROM mesh_node_positions
         WHERE observed_at < now() - make_interval(days => $1::int)",
    )
    .bind(i32::try_from(mesh_position_retention_days).unwrap_or(i32::MAX))
    .execute(&mut *tx)
    .await?
    .rows_affected();

    let repeater_history = sqlx::query(
        "DELETE FROM live_repeater_history WHERE observed_at < now() - interval '90 days'",
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();

    let worker_runs = sqlx::query(
        "DELETE FROM worker_runs \
         WHERE finished_at < now() - interval '90 days' \
            OR (finished_at IS NULL AND started_at < now() - interval '90 days')",
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();

    tx.commit().await?;

    tracing::info!(
        sonde_positions,
        live_sondes,
        web_sdr_checks,
        live_aprs,
        mesh_live,
        mesh_positions,
        repeater_history,
        worker_runs,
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
    async fn worker_runs_record_ok_and_failed_rows(pool: PgPool) {
        let started_at = Utc::now() - chrono::Duration::seconds(5);
        let finished_at = Utc::now();

        assert!(
            record_worker_run(
                &pool,
                "brandmeister",
                started_at,
                finished_at,
                HeartbeatStatus::Ok,
                RunStats {
                    seen: 10,
                    changed: 2,
                },
                None,
            )
            .await
            .expect("record OK run")
        );
        assert!(
            record_worker_run(
                &pool,
                "brandmeister",
                started_at,
                finished_at,
                HeartbeatStatus::Failed,
                RunStats {
                    seen: 3,
                    changed: 0,
                },
                Some("upstream returned 503"),
            )
            .await
            .expect("record failed run")
        );

        let rows: Vec<(String, i64, i64, Option<String>)> = sqlx::query_as(
            "SELECT status, items_seen, items_changed, error \
             FROM worker_runs ORDER BY id",
        )
        .fetch_all(&pool)
        .await
        .expect("worker run rows");

        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, "OK");
        assert_eq!(rows[0].1, 10);
        assert_eq!(rows[0].2, 2);
        assert!(rows[0].3.is_none());
        assert_eq!(rows[1].0, "FAILED");
        assert_eq!(rows[1].1, 3);
        assert_eq!(rows[1].2, 0);
        assert_eq!(rows[1].3.as_deref(), Some("upstream returned 503"));
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn unseeded_worker_run_does_not_break_the_heartbeat(pool: PgPool) {
        let now = Utc::now();
        let inserted = record_worker_run(
            &pool,
            "unseeded-worker",
            now,
            now,
            HeartbeatStatus::Ok,
            RunStats::default(),
            None,
        )
        .await
        .expect("an unseeded worker is skipped, not an error");
        assert!(!inserted);
        assert_eq!(count(&pool, "worker_runs").await, 0);

        upsert_heartbeat(
            &pool,
            "unseeded-worker",
            HeartbeatStatus::Ok,
            Duration::from_secs(60),
            RunStats::default(),
            None,
        )
        .await
        .expect("the heartbeat still works");

        let status: String =
            sqlx::query_scalar("SELECT status FROM worker_heartbeats WHERE worker = $1")
                .bind("unseeded-worker")
                .fetch_one(&pool)
                .await
                .expect("heartbeat row");
        assert_eq!(status, "OK");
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

        sqlx::query(
            "INSERT INTO live_aprs (callsign, base_callsign, packet_type, last_seen_at, raw)
             VALUES
                ('OLD1', 'OLD1', 'OTHER', now() - interval '40 hours', '{}'::jsonb),
                ('NEW1', 'NEW1', 'OTHER', now(), '{}'::jsonb)",
        )
        .execute(&pool)
        .await
        .expect("live aprs");

        sqlx::query(
            "INSERT INTO live_mesh_nodes
                 (source, node_id, last_seen_at, raw, license, attribution, row_hash)
             VALUES
                 ('MESHTASTIC', '!00000001', now() - interval '25 hours',
                  '{}'::jsonb, 'test', 'test', repeat('a', 64)),
                 ('MESHTASTIC', '!00000002', now(),
                  '{}'::jsonb, 'test', 'test', repeat('b', 64)),
                 ('MESHCORE', repeat('c', 64), now() - interval '91 days',
                  '{}'::jsonb, 'test', 'test', repeat('c', 64)),
                 ('MESHCORE', repeat('d', 64), now() - interval '29 days',
                  '{}'::jsonb, 'test', 'test', repeat('d', 64))",
        )
        .execute(&pool)
        .await
        .expect("live mesh");

        sqlx::query(
            "INSERT INTO mesh_node_positions (source, node_id, observed_at, location)
             VALUES
                 ('MESHTASTIC', '!00000002', now() - interval '31 days',
                  ST_SetSRID(ST_MakePoint(21, 52), 4326)::geography),
                 ('MESHTASTIC', '!00000002', now(),
                  ST_SetSRID(ST_MakePoint(21, 52), 4326)::geography)",
        )
        .execute(&pool)
        .await
        .expect("mesh positions");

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

        sqlx::query(
            "INSERT INTO worker_runs (worker, started_at, finished_at, status) VALUES
                ('brandmeister', now() - interval '100 days',
                 now() - interval '99 days', 'OK'),
                ('brandmeister', now() - interval '1 hour', now(), 'FAILED')",
        )
        .execute(&pool)
        .await
        .expect("worker runs");

        run_maintenance(&pool).await.expect("maintenance");

        assert_eq!(count(&pool, "sonde_positions").await, 1);
        assert_eq!(count(&pool, "live_sondes").await, 1);
        assert_eq!(count(&pool, "live_aprs").await, 1);
        assert_eq!(count(&pool, "live_mesh_nodes").await, 2);
        assert_eq!(count(&pool, "mesh_node_positions").await, 1);
        assert_eq!(count(&pool, "web_sdr_checks").await, 1);
        assert_eq!(count(&pool, "live_repeater_history").await, 1);
        assert_eq!(count(&pool, "worker_runs").await, 1);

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

        let live_aprs: String = sqlx::query_scalar("SELECT callsign FROM live_aprs")
            .fetch_one(&pool)
            .await
            .expect("remaining APRS row");
        assert_eq!(live_aprs, "NEW1");

        let history_source: String =
            sqlx::query_scalar("SELECT source_id FROM live_repeater_history")
                .fetch_one(&pool)
                .await
                .expect("remaining history");
        assert_eq!(history_source, "new");

        let run_status: String = sqlx::query_scalar("SELECT status FROM worker_runs")
            .fetch_one(&pool)
            .await
            .expect("remaining worker run");
        assert_eq!(run_status, "FAILED");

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
    async fn maintenance_uses_the_configured_mesh_position_window(pool: PgPool) {
        sqlx::query(
            "INSERT INTO mesh_node_positions (source, node_id, observed_at, location)
             VALUES
                 ('MESHTASTIC', '!00000001', now() - interval '8 days',
                  ST_SetSRID(ST_MakePoint(21, 52), 4326)::geography),
                 ('MESHTASTIC', '!00000002', now() - interval '6 days',
                  ST_SetSRID(ST_MakePoint(21, 52), 4326)::geography)",
        )
        .execute(&pool)
        .await
        .expect("mesh positions");

        run_maintenance_with_retention(&pool, 36, 7)
            .await
            .expect("maintenance with a seven-day mesh window");

        let rows: Vec<String> =
            sqlx::query_scalar("SELECT node_id FROM mesh_node_positions ORDER BY node_id")
                .fetch_all(&pool)
                .await
                .expect("remaining mesh positions");
        assert_eq!(rows, vec!["!00000002".to_string()]);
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
