//! Ingest run progress reporting.
//!
//! [`ProgressReporter`] writes phase and row progress to `ingest_runs` through
//! its own pool connection, outside the snapshot data transaction, so an
//! operator can observe a long write while it is still uncommitted. Progress
//! is best effort: a failed write is logged and never fails the ingest.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sqlx::PgPool;

/// Default number of rows written per batch.
pub const DEFAULT_BATCH_SIZE: usize = 500;
/// Largest supported write batch.
pub const MAX_BATCH_SIZE: usize = 2000;
/// Largest station batch the writer may use.
pub const STATION_BATCH_MAX: usize = 500;
/// Largest channel batch the writer may use.
pub const CHANNEL_BATCH_MAX: usize = 1000;
/// Largest history batch the writer may use.
pub const HISTORY_BATCH_MAX: usize = 250;
/// Largest source provenance batch the writer may use.
pub const SOURCE_BATCH_MAX: usize = 1000;

/// Default row threshold between progress updates.
const DEFAULT_FLUSH_ROWS: usize = 500;
/// Default time threshold between progress updates.
const DEFAULT_FLUSH_INTERVAL: Duration = Duration::from_secs(1);
/// Upper bound on one progress write, including pool acquisition.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(2);

/// Stage of an ingest run recorded in `ingest_runs.phase`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phase {
    /// Downloading and archiving the source snapshot.
    #[default]
    Download,
    /// Parsing and validating the downloaded snapshot.
    Parse,
    /// Writing prepared rows to the database.
    Write,
    /// The run finished successfully.
    Done,
}

impl Phase {
    /// Returns the database label for this phase.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Download => "DOWNLOAD",
            Self::Parse => "PARSE",
            Self::Write => "WRITE",
            Self::Done => "DONE",
        }
    }
}

/// Additive counters reported by one write batch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProgressDelta {
    /// Prepared rows handled by the batch.
    pub processed: usize,
    /// Rows inserted by the batch.
    pub inserted: usize,
    /// Rows updated by the batch.
    pub updated: usize,
    /// Rows expired by the batch.
    pub expired: usize,
}

#[derive(Debug)]
struct ProgressState {
    phase: Phase,
    total: Option<usize>,
    processed: usize,
    inserted: usize,
    updated: usize,
    expired: usize,
    last_flush: Instant,
    flushed_processed: usize,
    flush_rows: usize,
    flush_interval: Duration,
}

#[derive(Debug, Clone, Copy)]
struct Snapshot {
    phase: Phase,
    total: Option<usize>,
    processed: usize,
    inserted: usize,
    updated: usize,
    expired: usize,
}

/// Writes best-effort progress for one ingest run.
///
/// Clones share the same state and pool, so the writer and the pipeline can
/// hold a reporter for the same run.
#[derive(Debug, Clone)]
pub struct ProgressReporter {
    pool: PgPool,
    run_id: i64,
    source: &'static str,
    state: Arc<Mutex<ProgressState>>,
}

impl ProgressReporter {
    /// Creates a reporter for `run_id` using `pool` for progress writes.
    pub fn new(pool: PgPool, run_id: i64, source: &'static str) -> Self {
        Self {
            pool,
            run_id,
            source,
            state: Arc::new(Mutex::new(ProgressState {
                phase: Phase::Download,
                total: None,
                processed: 0,
                inserted: 0,
                updated: 0,
                expired: 0,
                last_flush: Instant::now(),
                flushed_processed: 0,
                flush_rows: DEFAULT_FLUSH_ROWS,
                flush_interval: DEFAULT_FLUSH_INTERVAL,
            })),
        }
    }

    /// Overrides the row and time thresholds between flushes.
    ///
    /// The thresholds are independent of the write batch size: a small batch
    /// still flushes only after `rows` processed rows or `interval`.
    pub fn with_thresholds(self, rows: usize, interval: Duration) -> Self {
        {
            let mut state = self.lock();
            state.flush_rows = rows.max(1);
            state.flush_interval = interval;
        }
        self
    }

    /// Records a new phase and flushes it immediately.
    pub async fn set_phase(&self, phase: Phase) {
        {
            let mut state = self.lock();
            state.phase = phase;
        }
        self.flush().await;
    }

    /// Records the number of rows prepared for writing and flushes it.
    ///
    /// Lowering the total also lowers accumulated progress so the database
    /// bounds check cannot reject the update.
    pub async fn set_total(&self, total: usize) {
        {
            let mut state = self.lock();
            state.total = Some(total);
            state.processed = state.processed.min(total);
        }
        self.flush().await;
    }

    /// Adds one batch to the counters and flushes when a threshold is reached.
    pub async fn record(&self, delta: ProgressDelta) {
        let should_flush = {
            let mut state = self.lock();
            let processed = state.processed.saturating_add(delta.processed);
            state.processed = match state.total {
                Some(total) => processed.min(total),
                None => processed,
            };
            state.inserted = state.inserted.saturating_add(delta.inserted);
            state.updated = state.updated.saturating_add(delta.updated);
            state.expired = state.expired.saturating_add(delta.expired);

            state.processed.saturating_sub(state.flushed_processed) >= state.flush_rows
                || state.last_flush.elapsed() >= state.flush_interval
        };

        if should_flush {
            self.flush().await;
        }
    }

    /// Writes the current state to `ingest_runs`.
    ///
    /// The flush bookkeeping advances even when the update fails, so a broken
    /// progress connection is not hammered once per batch, and the error is
    /// logged instead of propagated.
    pub async fn flush(&self) {
        let (snapshot, elapsed) = {
            let mut state = self.lock();
            // Enforce the database bounds check here as well: `record` may run
            // before a total is known, and `set_total` may lower it later.
            let processed = match state.total {
                Some(total) => state.processed.min(total),
                None => state.processed,
            };
            state.processed = processed;
            let snapshot = Snapshot {
                phase: state.phase,
                total: state.total,
                processed,
                inserted: state.inserted,
                updated: state.updated,
                expired: state.expired,
            };
            let elapsed = state.last_flush.elapsed();
            state.last_flush = Instant::now();
            state.flushed_processed = snapshot.processed;
            (snapshot, elapsed)
        };

        let query = sqlx::query(
            "UPDATE ingest_runs \
             SET phase = $2, rows_total = $3, rows_processed = $4, \
                 rows_inserted = $5, rows_updated = $6, rows_expired = $7, \
                 last_progress_at = now() \
             WHERE id = $1 AND status = 'RUNNING'",
        )
        .bind(self.run_id)
        .bind(snapshot.phase.as_str())
        .bind(snapshot.total.map(|total| total as i64))
        .bind(snapshot.processed as i64)
        .bind(snapshot.inserted as i64)
        .bind(snapshot.updated as i64)
        .bind(snapshot.expired as i64);

        let result = tokio::time::timeout(FLUSH_TIMEOUT, query.execute(&self.pool)).await;

        match result {
            Ok(Ok(_)) => tracing::info!(
                run_id = self.run_id,
                source = self.source,
                phase = snapshot.phase.as_str(),
                processed = snapshot.processed,
                total = snapshot.total,
                inserted = snapshot.inserted,
                updated = snapshot.updated,
                expired = snapshot.expired,
                elapsed_ms = elapsed.as_millis() as u64,
                "ingest progress"
            ),
            Ok(Err(error)) => tracing::warn!(
                run_id = self.run_id,
                source = self.source,
                phase = snapshot.phase.as_str(),
                error = %error,
                "failed to record ingest progress"
            ),
            Err(_) => tracing::warn!(
                run_id = self.run_id,
                source = self.source,
                phase = snapshot.phase.as_str(),
                timeout_secs = FLUSH_TIMEOUT.as_secs(),
                "timed out recording ingest progress"
            ),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ProgressState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn poisoned_state_lock_is_recovered() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://rf:rf@127.0.0.1:1/rf_platform")
            .expect("lazy pool");
        let reporter = ProgressReporter::new(pool, 1, "RRL");
        let state = reporter.state.clone();

        let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = state.lock().expect("initial lock");
            panic!("poison the progress lock");
        }));
        assert!(poisoned.is_err(), "the lock must be poisoned");

        let guard = reporter.lock();
        assert_eq!(guard.processed, 0);
    }
}
