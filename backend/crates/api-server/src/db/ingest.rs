//! Read-only ingest-run queries for the admin API.
//!
//! The `resource_url` and `file_sha256` columns are never selected: the admin
//! status endpoint only exposes run progress and counters.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::error::ApiError;
use crate::models::{IngestRunSummary, Page};

/// Filters for the ingest-run list.
#[derive(Debug, Clone, Default)]
pub struct IngestRunFilters {
    pub status: Option<String>,
    pub source_type: Option<String>,
}

const SUMMARY_COLUMNS: &str = "\
    id, source_type, dataset_id, snapshot_date, status, phase, \
    rows_read, rows_skipped, rows_deduplicated, rows_total, rows_processed, \
    rows_inserted, rows_updated, rows_expired, \
    error, started_at, finished_at, last_progress_at";

#[derive(Debug, sqlx::FromRow)]
struct IngestRunRow {
    id: i64,
    source_type: String,
    dataset_id: Option<String>,
    snapshot_date: Option<NaiveDate>,
    status: String,
    phase: String,
    rows_read: i64,
    rows_skipped: Option<i64>,
    rows_deduplicated: Option<i64>,
    rows_total: Option<i64>,
    rows_processed: i64,
    rows_inserted: i64,
    rows_updated: i64,
    rows_expired: i64,
    error: Option<String>,
    started_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
    last_progress_at: DateTime<Utc>,
}

/// Normalize an ingestor-16 run for display.
///
/// Rows written before schema 17 always ended in `DOWNLOAD` and never recorded
/// write progress, so a successful run reports `DONE` and treats every read row
/// as processed. A run that recorded `rows_total` wrote progress, even when the
/// prepared and processed totals are both zero, so it is left untouched. This
/// is read-side only: stored rows are left untouched.
pub(crate) fn normalize_legacy_run(
    status: &str,
    phase: &mut String,
    rows_total: Option<i64>,
    rows_read: i64,
    rows_processed: &mut i64,
) {
    if status != "SUCCEEDED" || rows_total.is_some() {
        return;
    }

    if phase == "DOWNLOAD" {
        *phase = "DONE".to_string();
    }

    if *rows_processed == 0 {
        *rows_processed = rows_read;
    }
}

impl From<IngestRunRow> for IngestRunSummary {
    fn from(mut row: IngestRunRow) -> Self {
        normalize_legacy_run(
            &row.status,
            &mut row.phase,
            row.rows_total,
            row.rows_read,
            &mut row.rows_processed,
        );

        Self {
            id: row.id,
            source_type: row.source_type,
            dataset_id: row.dataset_id,
            snapshot_date: row.snapshot_date,
            status: row.status,
            phase: row.phase,
            rows_read: row.rows_read,
            rows_skipped: row.rows_skipped,
            rows_deduplicated: row.rows_deduplicated,
            rows_total: row.rows_total,
            rows_processed: row.rows_processed,
            rows_inserted: row.rows_inserted,
            rows_updated: row.rows_updated,
            rows_expired: row.rows_expired,
            error: row.error,
            started_at: row.started_at,
            finished_at: row.finished_at,
            last_progress_at: row.last_progress_at,
        }
    }
}

/// List ingest runs newest first, optionally filtered by status and source
/// type. `total` counts the rows matching the same filters.
pub async fn list_ingest_runs(
    pool: &PgPool,
    filters: &IngestRunFilters,
    limit: i64,
    offset: i64,
) -> Result<Page<IngestRunSummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT ");
    query.push(SUMMARY_COLUMNS);
    query.push(" FROM ingest_runs WHERE TRUE");
    push_filters(&mut query, filters);
    query.push(" ORDER BY started_at DESC, id DESC LIMIT ");
    query.push_bind(limit);
    query.push(" OFFSET ");
    query.push_bind(offset);

    let rows = query
        .build_query_as::<IngestRunRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("ingest run list", error))?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) FROM ingest_runs WHERE TRUE");
    push_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("ingest run count", error))?;

    Ok(Page {
        items: rows.into_iter().map(IngestRunSummary::from).collect(),
        total,
        limit,
        offset,
    })
}

fn push_filters(builder: &mut QueryBuilder<Postgres>, filters: &IngestRunFilters) {
    if let Some(status) = filters.status.as_deref() {
        builder.push(" AND status = ");
        builder.push_bind(status);
    }

    if let Some(source_type) = filters.source_type.as_deref() {
        builder.push(" AND source_type = ");
        builder.push_bind(source_type);
    }
}

fn query_error(context: &'static str, error: sqlx::Error) -> ApiError {
    super::query_error(
        context,
        "ingest run query failed",
        "ingest run data unavailable",
        error,
    )
}
