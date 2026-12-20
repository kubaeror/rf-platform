//! SQL operations for the API request log writer, admin reads, and retention
//! pruner.

use chrono::{DateTime, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use super::{like_pattern, query_error};
use crate::config::clamp_request_log_retention_days;
use crate::error::ApiError;
use crate::models::{Page, RequestLogEntry};
use crate::request_log::{ApiRequestLogEntry, PRUNE_BATCH_SIZE};

const REQUEST_LOG_SELECT: &str = "\
    SELECT id, created_at, user_id, username, method, route, query, query_keys,
           status, duration_ms, response_bytes, host(source_ip) AS source_ip,
           user_agent
    FROM api_request_log";

/// Validated filters shared by the admin list and export queries.
#[derive(Debug, Clone, Default)]
pub struct RequestLogFilters {
    pub username: Option<String>,
    pub method: Option<String>,
    pub route: Option<String>,
    pub status: Option<i16>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
}

/// List request-log rows newest first (`created_at DESC, id DESC`) with
/// filters and pagination.
pub async fn list_entries(
    pool: &PgPool,
    filters: &RequestLogFilters,
    limit: i64,
    offset: i64,
) -> Result<Page<RequestLogEntry>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(REQUEST_LOG_SELECT);
    query.push(" WHERE TRUE");
    push_filters(&mut query, filters);
    query.push(" ORDER BY created_at DESC, id DESC LIMIT ");
    query.push_bind(limit);
    query.push(" OFFSET ");
    query.push_bind(offset);

    let items = query
        .build_query_as::<RequestLogEntry>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "request log list",
                "request log list failed",
                "request log unavailable",
                error,
            )
        })?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) FROM api_request_log");
    count.push(" WHERE TRUE");
    push_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "request log count",
                "request log count failed",
                "request log unavailable",
                error,
            )
        })?;

    Ok(Page {
        items,
        total,
        limit,
        offset,
    })
}

/// Fetch at most `limit` newest rows for export, plus a `truncated` flag
/// detected by selecting `limit + 1` rows.
pub async fn export_entries(
    pool: &PgPool,
    filters: &RequestLogFilters,
    limit: i64,
) -> Result<(Vec<RequestLogEntry>, bool), ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(REQUEST_LOG_SELECT);
    query.push(" WHERE TRUE");
    push_filters(&mut query, filters);
    query.push(" ORDER BY created_at DESC, id DESC LIMIT ");
    query.push_bind(limit + 1);

    let mut items = query
        .build_query_as::<RequestLogEntry>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "request log export",
                "request log export failed",
                "request log unavailable",
                error,
            )
        })?;

    let truncated = items.len() as i64 > limit;
    if truncated {
        items.truncate(limit as usize);
    }

    Ok((items, truncated))
}

fn push_filters(query: &mut QueryBuilder<Postgres>, filters: &RequestLogFilters) {
    if let Some(username) = &filters.username {
        query.push(" AND lower(username) = lower(");
        query.push_bind(username.clone());
        query.push(")");
    }
    if let Some(method) = &filters.method {
        query.push(" AND method = ");
        query.push_bind(method.clone());
    }
    if let Some(route) = &filters.route {
        query.push(" AND route ILIKE ");
        query.push_bind(like_pattern(route));
        query.push(" ESCAPE '\\'");
    }
    if let Some(status) = filters.status {
        query.push(" AND status = ");
        query.push_bind(status);
    }
    if let Some(from) = filters.from {
        query.push(" AND created_at >= ");
        query.push_bind(from);
    }
    if let Some(to) = filters.to {
        query.push(" AND created_at <= ");
        query.push_bind(to);
    }
}

const INSERT_COLUMNS: &str = "\
    INSERT INTO api_request_log
        (created_at, user_id, username, method, route, query, query_keys,
         status, duration_ms, response_bytes, source_ip, user_agent) ";

/// Insert one batch of request-log entries using explicit columns. Empty
/// input is a no-op. `source_ip` is cast through text to `inet` so `NULL` and
/// IPv4/IPv6 strings bind consistently.
pub(crate) async fn insert_entries(
    pool: &PgPool,
    entries: &[ApiRequestLogEntry],
) -> Result<u64, sqlx::Error> {
    if entries.is_empty() {
        return Ok(0);
    }

    let mut query = QueryBuilder::<Postgres>::new(INSERT_COLUMNS);
    query.push_values(entries.iter(), |mut row, entry| {
        row.push_bind(entry.created_at);
        row.push_bind(entry.user_id);
        row.push_bind(entry.username.as_deref());
        row.push_bind(entry.method.as_str());
        row.push_bind(entry.route.as_str());
        row.push_bind(entry.query.as_deref());
        row.push_bind(entry.query_keys.clone());
        row.push_bind(entry.status);
        row.push_bind(entry.duration_ms);
        row.push_bind(entry.response_bytes);
        row.push("(");
        row.push_bind_unseparated(entry.source_ip.map(|ip| ip.to_string()));
        row.push_unseparated("::text)::inet");
        row.push_bind(entry.user_agent.as_deref());
    });

    let result = query.build().execute(pool).await?;
    Ok(result.rows_affected())
}

/// Delete at most 10,000 rows older than the retained window relative to the
/// injected `now`. Retention is clamped to `1..=365` days defensively.
pub(crate) async fn prune_batch(
    pool: &PgPool,
    retention_days: i64,
    now: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let days = i32::try_from(clamp_request_log_retention_days(retention_days)).unwrap_or(365);
    let result = sqlx::query(
        "WITH doomed AS (
             SELECT id
             FROM api_request_log
             WHERE created_at < $1::timestamptz - make_interval(days => $2)
             ORDER BY id
             LIMIT $3
         )
         DELETE FROM api_request_log
         USING doomed
         WHERE api_request_log.id = doomed.id",
    )
    .bind(now)
    .bind(days)
    .bind(PRUNE_BATCH_SIZE)
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}
