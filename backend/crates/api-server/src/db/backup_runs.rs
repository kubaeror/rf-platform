//! Read-only backup status helpers shared by `/api/v1/admin/slo` and
//! `/metrics`.
//!
//! `backup_runs` (migration 0057) is append-only: the backup scripts insert
//! one finalized SUCCESS/FAILED row per run and never update or delete rows.
//! The SLO snapshot reports the latest SUCCESS per kind (with a 26-hour stale
//! threshold: 24 h RPO plus 2 h tolerance) and the ten newest runs overall.

use chrono::{DateTime, Utc};

use crate::models::{BackupRunSummary, BackupSloRow};

/// The two backup kinds recorded in `backup_runs.backup_kind`.
pub const BACKUP_KINDS: [&str; 2] = ["POSTGIS", "SEAWEEDFS"];

/// Target recovery point objective for both backup kinds.
pub const BACKUP_RPO_HOURS: i64 = 24;

/// A latest successful backup older than 26 h (24 h RPO + 2 h tolerance) is
/// stale. Exact threshold age stays fresh.
pub const BACKUP_STALE_AFTER_SECS: i64 = 93_600;

/// Maximum number of recent runs returned in the SLO snapshot.
pub const RECENT_BACKUP_RUNS_LIMIT: i64 = 10;

/// Matches the `backup_runs_error_len_chk` constraint in migration 0057.
pub const BACKUP_ERROR_MAX_CHARS: usize = 1000;

/// Latest successful run per kind. `DISTINCT ON` picks the newest
/// `finished_at` (then highest id) for each `backup_kind`.
pub(crate) const LATEST_SUCCESS_SQL: &str = "\
    SELECT DISTINCT ON (backup_kind)
           id, backup_kind, status, started_at, finished_at, size_bytes, error \
    FROM backup_runs \
    WHERE status = 'SUCCESS' AND finished_at IS NOT NULL \
    ORDER BY backup_kind, finished_at DESC, id DESC";

/// The ten newest runs across both kinds, newest first.
pub(crate) const RECENT_RUNS_SQL: &str = "\
    SELECT id, backup_kind, status, started_at, finished_at, size_bytes, error \
    FROM backup_runs \
    ORDER BY started_at DESC, id DESC \
    LIMIT $1";

#[derive(Debug, sqlx::FromRow)]
pub(crate) struct BackupRunRow {
    pub(crate) id: i64,
    pub(crate) backup_kind: String,
    pub(crate) status: String,
    pub(crate) started_at: DateTime<Utc>,
    pub(crate) finished_at: Option<DateTime<Utc>>,
    pub(crate) size_bytes: Option<i64>,
    pub(crate) error: Option<String>,
}

/// Whole seconds between `now` and `finished_at`, matching SQL `floor(epoch)`.
pub(crate) fn backup_age_seconds(now: DateTime<Utc>, finished_at: DateTime<Utc>) -> i64 {
    (now - finished_at).num_milliseconds().div_euclid(1000)
}

/// Strict `>` staleness rule: exactly 26 h stays fresh.
pub(crate) fn is_backup_stale(age_seconds: i64) -> bool {
    age_seconds > BACKUP_STALE_AFTER_SECS
}

/// Defensive DTO truncation; the database check and backup scripts already
/// enforce the 1000-character bound.
pub(crate) fn truncate_backup_error(error: Option<String>) -> Option<String> {
    error.map(|value| value.chars().take(BACKUP_ERROR_MAX_CHARS).collect())
}

/// Convert one latest-success row into the SLO backup card row.
pub(crate) fn slo_row_from_latest(row: BackupRunRow, now: DateTime<Utc>) -> Option<BackupSloRow> {
    let finished_at = row.finished_at?;
    let age_seconds = backup_age_seconds(now, finished_at);
    Some(BackupSloRow {
        kind: row.backup_kind,
        status: row.status,
        started_at: row.started_at,
        finished_at,
        age_seconds,
        size_bytes: row.size_bytes,
        stale: is_backup_stale(age_seconds),
        error: truncate_backup_error(row.error),
    })
}

/// Convert one row into the recent-runs summary.
pub(crate) fn summary_from_row(row: BackupRunRow) -> BackupRunSummary {
    BackupRunSummary {
        id: row.id,
        kind: row.backup_kind,
        status: row.status,
        started_at: row.started_at,
        finished_at: row.finished_at,
        size_bytes: row.size_bytes,
        error: truncate_backup_error(row.error),
    }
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
    fn stale_threshold_is_strictly_greater_than_26_hours() {
        assert_eq!(BACKUP_RPO_HOURS, 24);
        assert_eq!(BACKUP_STALE_AFTER_SECS, 26 * 3600);
        assert_eq!(RECENT_BACKUP_RUNS_LIMIT, 10);
        assert!(!is_backup_stale(BACKUP_STALE_AFTER_SECS - 1));
        assert!(
            !is_backup_stale(BACKUP_STALE_AFTER_SECS),
            "exact 26 h boundary stays fresh"
        );
        assert!(is_backup_stale(BACKUP_STALE_AFTER_SECS + 1));
    }

    #[test]
    fn backup_age_uses_floor_seconds() {
        let now = fixed_now();
        assert_eq!(
            backup_age_seconds(now, now - chrono::Duration::milliseconds(1509)),
            1
        );
        assert_eq!(
            backup_age_seconds(now, now - chrono::Duration::seconds(93_600)),
            93_600
        );
    }

    #[test]
    fn error_truncation_bounds_to_1000_characters_and_preserves_none() {
        assert_eq!(truncate_backup_error(None), None);
        assert_eq!(
            truncate_backup_error(Some("safe error".to_string())),
            Some("safe error".to_string())
        );
        let long = "ł".repeat(BACKUP_ERROR_MAX_CHARS + 25);
        let truncated = truncate_backup_error(Some(long)).expect("truncated error");
        assert_eq!(truncated.chars().count(), BACKUP_ERROR_MAX_CHARS);
    }
}
