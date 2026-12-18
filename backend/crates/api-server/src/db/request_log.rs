//! SQL operations for the API request log writer and retention pruner.

use chrono::{DateTime, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::config::clamp_request_log_retention_days;
use crate::request_log::{ApiRequestLogEntry, PRUNE_BATCH_SIZE};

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
