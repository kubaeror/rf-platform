//! Read-only SLO/data-health snapshot for the admin API.
//!
//! Aggregates the existing source catalog/freshness, worker health, ingest
//! run tables, and the append-only `backup_runs` history (migration 0057).
//! The loader takes an injected `now` so tests are deterministic; the route
//! passes `Utc::now()`.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use sqlx::PgPool;

use super::analytics::STALE_AFTER_FALLBACK_SECS;
use super::backup_runs::{
    self, BACKUP_RPO_HOURS, BACKUP_STALE_AFTER_SECS, LATEST_SUCCESS_SQL, RECENT_BACKUP_RUNS_LIMIT,
    RECENT_RUNS_SQL,
};
use super::live;
use crate::error::ApiError;
use crate::models::{
    SloBackups, SloIngest, SloIngestFailure, SloResponse, SloSourceRow, SloSources, SloWorkerRow,
    SloWorkers,
};

/// The trailing window for ingest counters and recent failures.
pub const INGEST_WINDOW_HOURS: i64 = 24;

/// The maximum number of failed ingest runs returned in the snapshot.
pub const RECENT_FAILURES_LIMIT: i64 = 5;

/// Fallback source staleness window when neither runtime nor catalog sets one.
pub const SOURCE_STALE_AFTER_FALLBACK_SECS: i64 = STALE_AFTER_FALLBACK_SECS;

pub(crate) const SOURCES_SQL: &str = "\
    SELECT sc.key AS source_key, sc.name, f.last_success_at, f.last_attempt_at, \
           COALESCE(f.stale_after_secs, sc.stale_after_secs::bigint, $1::bigint) \
               AS stale_after_secs \
    FROM source_catalog sc \
    LEFT JOIN source_freshness f ON f.source_key = sc.key \
    WHERE sc.enabled AND sc.license_status = 'approved' \
    ORDER BY sc.key";

const INGEST_COUNTS_SQL: &str = "\
    SELECT count(*) AS total_runs, \
           count(*) FILTER (WHERE status = 'SUCCEEDED') AS succeeded, \
           count(*) FILTER (WHERE status = 'FAILED') AS failed, \
           count(*) FILTER (WHERE status = 'RUNNING') AS running \
    FROM ingest_runs \
    WHERE started_at >= $1::timestamptz - ($2::bigint * INTERVAL '1 hour')";

const RECENT_FAILURES_SQL: &str = "\
    SELECT id, source_type, snapshot_date, finished_at, error \
    FROM ingest_runs \
    WHERE status = 'FAILED' \
      AND started_at >= $1::timestamptz - ($2::bigint * INTERVAL '1 hour') \
    ORDER BY started_at DESC, id DESC \
    LIMIT $3";

#[derive(Debug, sqlx::FromRow)]
pub(crate) struct SourceRow {
    pub(crate) source_key: String,
    pub(crate) name: String,
    pub(crate) last_success_at: Option<DateTime<Utc>>,
    pub(crate) last_attempt_at: Option<DateTime<Utc>>,
    pub(crate) stale_after_secs: i64,
}

#[derive(Debug, sqlx::FromRow)]
struct IngestCountsRow {
    total_runs: i64,
    succeeded: i64,
    failed: i64,
    running: i64,
}

#[derive(Debug, sqlx::FromRow)]
struct IngestFailureRow {
    id: i64,
    source_type: String,
    snapshot_date: Option<NaiveDate>,
    finished_at: Option<DateTime<Utc>>,
    error: Option<String>,
}

/// Whole seconds between `now` and `timestamp`, matching SQL `floor(epoch)`.
fn age_seconds(now: DateTime<Utc>, timestamp: DateTime<Utc>) -> i64 {
    (now - timestamp).num_milliseconds().div_euclid(1000)
}

/// Classify one enabled/approved source using the same semantics as
/// `/analytics` freshness plus the explicit untried state.
pub(crate) fn source_state(
    last_success_at: Option<DateTime<Utc>>,
    last_attempt_at: Option<DateTime<Utc>>,
    stale_after_secs: i64,
    now: DateTime<Utc>,
) -> &'static str {
    if last_attempt_at.is_none() {
        return "UNTRIED";
    }

    match last_success_at {
        None => "STALE",
        Some(last_success) => {
            let age = now.signed_duration_since(last_success);
            if age > Duration::seconds(stale_after_secs) {
                "STALE"
            } else {
                "FRESH"
            }
        }
    }
}

fn percent(numerator: i64, denominator: i64) -> Option<f64> {
    if denominator <= 0 {
        None
    } else {
        Some(numerator as f64 / denominator as f64 * 100.0)
    }
}

fn query_error(context: &'static str, error: sqlx::Error) -> ApiError {
    super::query_error(context, "slo query failed", "SLO data unavailable", error)
}

/// Build the complete SLO/data-health snapshot at the supplied clock time.
pub async fn load_slo(pool: &PgPool, now: DateTime<Utc>) -> Result<SloResponse, ApiError> {
    let source_rows = sqlx::query_as::<_, SourceRow>(SOURCES_SQL)
        .bind(SOURCE_STALE_AFTER_FALLBACK_SECS)
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("slo sources", error))?;

    let mut fresh = 0i64;
    let mut stale = 0i64;
    let mut untried = 0i64;
    let mut rows = Vec::with_capacity(source_rows.len());

    for row in source_rows {
        let state = source_state(
            row.last_success_at,
            row.last_attempt_at,
            row.stale_after_secs,
            now,
        );
        match state {
            "FRESH" => fresh += 1,
            "STALE" => stale += 1,
            _ => untried += 1,
        }

        rows.push(SloSourceRow {
            source_key: row.source_key,
            name: row.name,
            last_success_at: row.last_success_at,
            age_seconds: row
                .last_success_at
                .map(|last_success| age_seconds(now, last_success)),
            stale_after_secs: row.stale_after_secs,
            state: state.to_string(),
        });
    }

    let total_sources = rows.len() as i64;
    let sources = SloSources {
        total: total_sources,
        fresh,
        stale,
        untried,
        fresh_percent: percent(fresh, total_sources),
        rows,
    };

    // Reuse the exact `/admin/workers` query and health evaluation, with the
    // injected clock so SLO results are deterministic in tests.
    let worker_statuses = live::list_workers_at(pool, &live::WorkerFilters::default(), now)
        .await?
        .workers;

    let mut healthy = 0i64;
    let mut unhealthy = 0i64;
    let mut unknown = 0i64;
    let mut worker_rows = Vec::with_capacity(worker_statuses.len());

    for worker in worker_statuses {
        let state = if !worker.has_run {
            "NEVER_RUN"
        } else {
            match worker.healthy {
                Some(true) => "HEALTHY",
                Some(false) => "UNHEALTHY",
                None => "UNKNOWN",
            }
        };

        match state {
            "HEALTHY" => healthy += 1,
            "UNHEALTHY" => unhealthy += 1,
            // NEVER_RUN is included in unknown so the counters cover total.
            _ => unknown += 1,
        }

        worker_rows.push(SloWorkerRow {
            worker: worker.worker,
            last_success_at: worker.last_success_at,
            expected_interval_secs: i64::from(worker.expected_interval_secs),
            age_seconds: worker.age_seconds,
            healthy: worker.healthy,
            state: state.to_string(),
        });
    }

    let total_workers = worker_rows.len() as i64;
    let workers = SloWorkers {
        total: total_workers,
        healthy,
        unhealthy,
        unknown,
        healthy_percent: percent(healthy, total_workers),
        rows: worker_rows,
    };

    let counts = sqlx::query_as::<_, IngestCountsRow>(INGEST_COUNTS_SQL)
        .bind(now)
        .bind(INGEST_WINDOW_HOURS)
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("slo ingest counts", error))?;

    let failure_rows = sqlx::query_as::<_, IngestFailureRow>(RECENT_FAILURES_SQL)
        .bind(now)
        .bind(INGEST_WINDOW_HOURS)
        .bind(RECENT_FAILURES_LIMIT)
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("slo recent failures", error))?;

    let recent_failures = failure_rows
        .into_iter()
        .map(|row| SloIngestFailure {
            id: row.id,
            source_type: row.source_type,
            snapshot_date: row.snapshot_date,
            finished_at: row.finished_at,
            error: row.error,
        })
        .collect();

    let ingest = SloIngest {
        window_hours: INGEST_WINDOW_HOURS,
        total_runs: counts.total_runs,
        succeeded: counts.succeeded,
        failed: counts.failed,
        running: counts.running,
        success_percent: percent(counts.succeeded, counts.succeeded + counts.failed),
        recent_failures,
    };

    let latest_backup_rows = sqlx::query_as::<_, backup_runs::BackupRunRow>(LATEST_SUCCESS_SQL)
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("slo backup latest success", error))?;

    let mut postgis = None;
    let mut seaweedfs = None;
    for row in latest_backup_rows {
        let kind = row.backup_kind.clone();
        let slo_row = backup_runs::slo_row_from_latest(row, now);
        match kind.as_str() {
            "POSTGIS" => postgis = slo_row,
            "SEAWEEDFS" => seaweedfs = slo_row,
            _ => {}
        }
    }

    let recent_backup_rows = sqlx::query_as::<_, backup_runs::BackupRunRow>(RECENT_RUNS_SQL)
        .bind(RECENT_BACKUP_RUNS_LIMIT)
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("slo recent backup runs", error))?;
    let recent_runs = recent_backup_rows
        .into_iter()
        .map(backup_runs::summary_from_row)
        .collect();

    let backups = SloBackups {
        rpo_hours: BACKUP_RPO_HOURS,
        postgis,
        seaweedfs,
        stale_after_secs: BACKUP_STALE_AFTER_SECS,
        recent_runs,
    };

    Ok(SloResponse {
        generated_at: now,
        sources,
        workers,
        ingest,
        backups,
    })
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn fixed_now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 14, 12, 0, 0)
            .single()
            .expect("valid timestamp")
    }

    #[test]
    fn source_state_matches_untried_stale_and_fresh_rules() {
        let now = fixed_now();
        let now_minus = |secs: i64| now - Duration::seconds(secs);

        assert_eq!(source_state(None, None, 3600, now), "UNTRIED");
        assert_eq!(
            source_state(Some(now_minus(10)), None, 3600, now),
            "UNTRIED"
        );
        assert_eq!(source_state(None, Some(now_minus(10)), 3600, now), "STALE");
        assert_eq!(
            source_state(Some(now_minus(3600)), Some(now_minus(3600)), 3600, now),
            "FRESH",
            "exact threshold boundary stays fresh (SQL `<`)"
        );
        assert_eq!(
            source_state(Some(now_minus(3601)), Some(now_minus(3601)), 3600, now),
            "STALE"
        );
    }

    #[test]
    fn percent_is_none_for_zero_denominator() {
        assert_eq!(percent(0, 0), None);
        assert_eq!(percent(0, -1), None);
        assert_eq!(percent(1, 4), Some(25.0));
        assert_eq!(percent(2, 2), Some(100.0));
    }

    #[test]
    fn age_seconds_uses_floor_semantics() {
        let now = fixed_now();
        assert_eq!(age_seconds(now, now - Duration::milliseconds(1509)), 1);
        assert_eq!(age_seconds(now, now - Duration::seconds(30)), 30);
    }

    #[test]
    fn ingest_window_hours_is_bound_into_queries() {
        assert_eq!(INGEST_WINDOW_HOURS, 24);
        for sql in [INGEST_COUNTS_SQL, RECENT_FAILURES_SQL] {
            assert!(
                !sql.contains("INTERVAL '24 hours'"),
                "ingest window must not be hardcoded: {sql}"
            );
            assert!(
                sql.contains("$2::bigint * INTERVAL '1 hour'"),
                "ingest window placeholder missing: {sql}"
            );
        }
        assert!(RECENT_FAILURES_SQL.contains("LIMIT $3"));
    }
}
