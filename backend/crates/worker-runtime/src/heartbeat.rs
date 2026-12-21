//! Worker heartbeats and per-run history shared by manual workers.

use std::time::Duration;

use chrono::{DateTime, Utc};
use sqlx::PgPool;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunStats {
    pub seen: i64,
    pub changed: i64,
    /// True when the run intentionally skipped work (for example an exhausted
    /// budget) and must not advance `last_success_at`.
    pub skipped: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeartbeatStatus {
    Running,
    Ok,
    Skipped,
    Degraded,
    Failed,
    Unknown,
}

impl HeartbeatStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "RUNNING",
            Self::Ok => "OK",
            Self::Skipped => "SKIPPED",
            Self::Degraded => "DEGRADED",
            Self::Failed => "FAILED",
            Self::Unknown => "UNKNOWN",
        }
    }
}

pub async fn upsert_heartbeat(
    pool: &PgPool,
    worker: &str,
    status: HeartbeatStatus,
    expected_interval: Duration,
    stats: RunStats,
    error: Option<&str>,
) -> anyhow::Result<()> {
    let expected_interval_secs = i64::try_from(expected_interval.as_secs()).unwrap_or(i64::MAX);

    sqlx::query(
        "INSERT INTO worker_heartbeats
             (worker, status, expected_interval_secs, last_started_at,
              last_finished_at, last_success_at, last_error, items_seen,
              items_changed, updated_at)
         VALUES ($1, $2, $3, now(), now(),
                 CASE WHEN $2 = 'OK' THEN now() ELSE NULL END, $4, $5, $6, now())
         ON CONFLICT (worker) DO UPDATE SET
             status = EXCLUDED.status,
             expected_interval_secs = EXCLUDED.expected_interval_secs,
             last_started_at = EXCLUDED.last_started_at,
             last_finished_at = EXCLUDED.last_finished_at,
             last_success_at = CASE WHEN EXCLUDED.status = 'OK'
                                    THEN now()
                                    ELSE worker_heartbeats.last_success_at
                               END,
             last_error = EXCLUDED.last_error,
             items_seen = EXCLUDED.items_seen,
             items_changed = EXCLUDED.items_changed,
             updated_at = now()",
    )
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

/// Insert one finished run for a catalogued worker. Unseeded workers are
/// skipped so a local rename cannot break the heartbeat write.
pub async fn record_run(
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
             (worker, started_at, finished_at, status, items_seen,
              items_changed, error)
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

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn heartbeat_preserves_last_success_and_run_history_records(pool: PgPool) {
        let start = Utc.with_ymd_and_hms(2026, 12, 2, 10, 0, 0).unwrap();
        upsert_heartbeat(
            &pool,
            "repeaterbook",
            HeartbeatStatus::Ok,
            Duration::from_secs(300),
            RunStats {
                seen: 2,
                changed: 2,
                skipped: false,
            },
            None,
        )
        .await
        .unwrap();
        let first: DateTime<Utc> = sqlx::query_scalar(
            "SELECT last_success_at FROM worker_heartbeats WHERE worker = 'repeaterbook'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();

        upsert_heartbeat(
            &pool,
            "repeaterbook",
            HeartbeatStatus::Failed,
            Duration::from_secs(300),
            RunStats::default(),
            Some("boom"),
        )
        .await
        .unwrap();
        let (last_success, error): (DateTime<Utc>, Option<String>) = sqlx::query_as(
            "SELECT last_success_at, last_error FROM worker_heartbeats WHERE worker = 'repeaterbook'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(last_success, first);
        assert_eq!(error.as_deref(), Some("boom"));

        let wrote = record_run(
            &pool,
            "repeaterbook",
            start,
            start + chrono::Duration::seconds(1),
            HeartbeatStatus::Ok,
            RunStats {
                seen: 2,
                changed: 2,
                skipped: false,
            },
            None,
        )
        .await
        .unwrap();
        assert!(wrote);
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM worker_runs")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 1);
    }
}
