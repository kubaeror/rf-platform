//! Read-only ingest-run queries for the admin API.
//!
//! The `resource_url` and `file_sha256` columns are never selected: the admin
//! status endpoint only exposes run progress and counters.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::error::ApiError;
use crate::models::{IngestRunSummary, Page};

/// A validated sort field for the ingest-run list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum IngestRunSort {
    #[default]
    StartedAt,
    SourceType,
    Status,
    RowsRead,
}

impl IngestRunSort {
    /// The accepted `sort` values, in the order shown to clients.
    pub const VALUES: &'static str = "started_at, source_type, status, rows_read";

    /// Parses an allowlisted `sort` value.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "started_at" => Some(Self::StartedAt),
            "source_type" => Some(Self::SourceType),
            "status" => Some(Self::Status),
            "rows_read" => Some(Self::RowsRead),
            _ => None,
        }
    }

    /// The allowlisted `ORDER BY` column.
    fn column(self) -> &'static str {
        match self {
            Self::StartedAt => "started_at",
            Self::SourceType => "source_type",
            Self::Status => "status",
            Self::RowsRead => "rows_read",
        }
    }

    /// The direction used when the request does not choose one.
    fn default_direction(self) -> IngestRunDirection {
        match self {
            // Newest runs first is the historical default.
            Self::StartedAt => IngestRunDirection::Desc,
            Self::SourceType | Self::Status | Self::RowsRead => IngestRunDirection::Asc,
        }
    }
}

/// A validated sort direction for the ingest-run list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IngestRunDirection {
    Asc,
    Desc,
}

impl IngestRunDirection {
    /// The accepted `order` values, in the order shown to clients.
    pub const VALUES: &'static str = "asc, desc";

    /// Parses an allowlisted `order` value.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "asc" => Some(Self::Asc),
            "desc" => Some(Self::Desc),
            _ => None,
        }
    }

    fn as_sql(self) -> &'static str {
        match self {
            Self::Asc => "ASC",
            Self::Desc => "DESC",
        }
    }
}

/// The validated ordering for the ingest-run list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IngestRunOrder {
    pub sort: IngestRunSort,
    pub direction: IngestRunDirection,
}

impl IngestRunOrder {
    /// Builds an ordering from a parsed sort and an optional direction.
    ///
    /// The direction defaults per sort: `started_at` is newest first, the
    /// other fields ascending.
    pub fn new(sort: IngestRunSort, direction: Option<IngestRunDirection>) -> Self {
        Self {
            sort,
            direction: direction.unwrap_or_else(|| sort.default_direction()),
        }
    }

    /// Pushes the `ORDER BY` clause.
    ///
    /// `id` is always the final tie-breaker in the same direction as the
    /// primary sort, so pagination cannot repeat or skip rows that share a
    /// sort key.
    fn push(self, builder: &mut QueryBuilder<Postgres>) {
        builder.push(" ORDER BY ");
        builder.push(self.sort.column());
        builder.push(" ");
        builder.push(self.direction.as_sql());
        builder.push(", id ");
        builder.push(self.direction.as_sql());
    }
}

impl Default for IngestRunOrder {
    fn default() -> Self {
        Self::new(IngestRunSort::default(), None)
    }
}

/// Filters for the ingest-run list.
#[derive(Debug, Clone, Default)]
pub struct IngestRunFilters {
    pub status: Option<String>,
    pub source_type: Option<String>,
    pub order: IngestRunOrder,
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

/// List ingest runs, optionally filtered by status and source type and ordered
/// by the requested allowlisted field. `total` counts the rows matching the
/// same filters and ignores the ordering.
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
    filters.order.push(&mut query);
    query.push(" LIMIT ");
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

#[cfg(test)]
mod tests {
    use super::*;

    fn order_sql(order: IngestRunOrder) -> String {
        let mut builder = QueryBuilder::<Postgres>::new("SELECT 1");
        order.push(&mut builder);
        builder.sql().as_str().to_string()
    }

    #[test]
    fn ingest_run_sort_parses_allowlisted_values() {
        for (value, expected) in [
            ("started_at", IngestRunSort::StartedAt),
            ("source_type", IngestRunSort::SourceType),
            ("status", IngestRunSort::Status),
            ("rows_read", IngestRunSort::RowsRead),
        ] {
            assert_eq!(IngestRunSort::parse(value), Some(expected), "{value}");
        }

        for value in [
            "",
            "id",
            "started_at_desc",
            "STARTED_AT",
            "rows_read,status",
        ] {
            assert_eq!(IngestRunSort::parse(value), None, "{value}");
        }
    }

    #[test]
    fn ingest_run_order_parses_allowlisted_values() {
        for (value, expected) in [
            ("asc", IngestRunDirection::Asc),
            ("desc", IngestRunDirection::Desc),
        ] {
            assert_eq!(IngestRunDirection::parse(value), Some(expected), "{value}");
        }

        for value in ["", "ASC", "DESC", "ascending", "asc,desc"] {
            assert_eq!(IngestRunDirection::parse(value), None, "{value}");
        }
    }

    #[test]
    fn ingest_run_order_defaults_per_sort() {
        assert_eq!(
            IngestRunOrder::default(),
            IngestRunOrder::new(IngestRunSort::StartedAt, None)
        );

        for (sort, direction) in [
            (IngestRunSort::StartedAt, IngestRunDirection::Desc),
            (IngestRunSort::SourceType, IngestRunDirection::Asc),
            (IngestRunSort::Status, IngestRunDirection::Asc),
            (IngestRunSort::RowsRead, IngestRunDirection::Asc),
        ] {
            assert_eq!(
                IngestRunOrder::new(sort, None).direction,
                direction,
                "{sort:?}"
            );
        }
    }

    #[test]
    fn ingest_run_order_is_allowlisted_with_id_tie_breaker() {
        for (sort, column) in [
            (IngestRunSort::StartedAt, "started_at"),
            (IngestRunSort::SourceType, "source_type"),
            (IngestRunSort::Status, "status"),
            (IngestRunSort::RowsRead, "rows_read"),
        ] {
            for (direction, sql_direction) in [
                (IngestRunDirection::Asc, "ASC"),
                (IngestRunDirection::Desc, "DESC"),
            ] {
                assert_eq!(
                    order_sql(IngestRunOrder::new(sort, Some(direction))),
                    format!("SELECT 1 ORDER BY {column} {sql_direction}, id {sql_direction}"),
                    "{sort:?} {direction:?}"
                );
            }
        }
    }
}
