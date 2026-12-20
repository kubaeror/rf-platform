//! Notification center queries over the existing `alert_events` outbox.
//!
//! Every query is scoped by the authenticated `user_id`. The API reads
//! `alert_events` and updates only `read_at`/`dismissed_at` (enforced by the
//! column-level grant in migration 0054); internal payloads, dedupe keys,
//! delivery attempts, and watchdog endpoints are never selected. `status` is
//! derived from the timestamps: `DISMISSED` wins over `READ`, otherwise
//! `UNREAD`.

use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use uuid::Uuid;

use super::query_error;
use crate::db::stations::Pagination;
use crate::db::watchdogs::begin_repeatable_read;
use crate::error::ApiError;
use crate::models::{NotificationSummary, Page};

/// Filter accepted by `GET /api/v1/notifications`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationFilter {
    /// `read_at IS NULL AND dismissed_at IS NULL` (the default view).
    Unread,
    /// Every non-dismissed alert (unread and read).
    All,
    /// Only dismissed alerts.
    Dismissed,
}

const NOTIFICATION_SELECT: &str = "\
    SELECT a.id, a.watchdog_id, w.name AS watchdog_name, a.event_type, \
           a.entity_type, a.entity_id, a.title, a.body, \
           CASE WHEN a.dismissed_at IS NOT NULL THEN 'DISMISSED' \
                WHEN a.read_at IS NOT NULL THEN 'READ' \
                ELSE 'UNREAD' END AS status, \
           a.read_at, a.dismissed_at, a.created_at \
    FROM alert_events a \
    LEFT JOIN watchdogs w ON w.id = a.watchdog_id";

const MARK_READ_SQL: &str = "\
    WITH updated AS ( \
        UPDATE alert_events \
        SET read_at = COALESCE(read_at, now()) \
        WHERE id = $1 AND user_id = $2 \
        RETURNING id, watchdog_id, event_type, entity_type, entity_id, \
                  title, body, read_at, dismissed_at, created_at \
    ) \
    SELECT u.id, u.watchdog_id, w.name AS watchdog_name, u.event_type, \
           u.entity_type, u.entity_id, u.title, u.body, \
           CASE WHEN u.dismissed_at IS NOT NULL THEN 'DISMISSED' \
                WHEN u.read_at IS NOT NULL THEN 'READ' \
                ELSE 'UNREAD' END AS status, \
           u.read_at, u.dismissed_at, u.created_at \
    FROM updated u \
    LEFT JOIN watchdogs w ON w.id = u.watchdog_id";

const DISMISS_SQL: &str = "\
    WITH updated AS ( \
        UPDATE alert_events \
        SET dismissed_at = COALESCE(dismissed_at, now()), \
            read_at = COALESCE(read_at, now()) \
        WHERE id = $1 AND user_id = $2 \
        RETURNING id, watchdog_id, event_type, entity_type, entity_id, \
                  title, body, read_at, dismissed_at, created_at \
    ) \
    SELECT u.id, u.watchdog_id, w.name AS watchdog_name, u.event_type, \
           u.entity_type, u.entity_id, u.title, u.body, \
           CASE WHEN u.dismissed_at IS NOT NULL THEN 'DISMISSED' \
                WHEN u.read_at IS NOT NULL THEN 'READ' \
                ELSE 'UNREAD' END AS status, \
           u.read_at, u.dismissed_at, u.created_at \
    FROM updated u \
    LEFT JOIN watchdogs w ON w.id = u.watchdog_id";

fn push_filter(builder: &mut QueryBuilder<Postgres>, filter: NotificationFilter) {
    match filter {
        NotificationFilter::Unread => {
            builder.push(" AND a.read_at IS NULL AND a.dismissed_at IS NULL");
        }
        NotificationFilter::All => {
            builder.push(" AND a.dismissed_at IS NULL");
        }
        NotificationFilter::Dismissed => {
            builder.push(" AND a.dismissed_at IS NOT NULL");
        }
    }
}

/// List the current user's notifications for one status filter, newest first
/// (`created_at DESC, id DESC`), with total count for pagination. The page and
/// its total run in one repeatable-read read-only transaction so concurrent
/// inserts or status changes cannot make them disagree.
pub async fn list_notifications(
    pool: &PgPool,
    user_id: Uuid,
    filter: NotificationFilter,
    page: Pagination,
) -> Result<Page<NotificationSummary>, ApiError> {
    let mut transaction = begin_repeatable_read(pool, "notification list begin").await?;

    let mut query = QueryBuilder::<Postgres>::new(NOTIFICATION_SELECT);
    query.push(" WHERE a.user_id = ");
    query.push_bind(user_id);
    push_filter(&mut query, filter);
    query.push(" ORDER BY a.created_at DESC, a.id DESC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let items = query
        .build_query_as::<NotificationSummary>()
        .fetch_all(&mut *transaction)
        .await
        .map_err(|error| {
            query_error(
                "notification list",
                "notification list failed",
                "notifications unavailable",
                error,
            )
        })?;

    let mut count =
        QueryBuilder::<Postgres>::new("SELECT count(*) FROM alert_events a WHERE a.user_id = ");
    count.push_bind(user_id);
    push_filter(&mut count, filter);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| {
            query_error(
                "notification count",
                "notification count failed",
                "notifications unavailable",
                error,
            )
        })?;

    transaction.commit().await.map_err(|error| {
        query_error(
            "notification list commit",
            "notification list failed",
            "notifications unavailable",
            error,
        )
    })?;

    Ok(Page {
        items,
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Number of unread, non-dismissed notifications for the current user.
pub async fn unread_count(pool: &PgPool, user_id: Uuid) -> Result<i64, ApiError> {
    sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM alert_events \
         WHERE user_id = $1 AND read_at IS NULL AND dismissed_at IS NULL",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .map_err(|error| {
        query_error(
            "notification unread count",
            "notification unread count failed",
            "notifications unavailable",
            error,
        )
    })
}

/// Mark one owned notification as read (idempotent; keeps the first read_at).
/// Returns `None` when the id does not exist for this user.
pub async fn mark_read(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<NotificationSummary>, ApiError> {
    sqlx::query_as::<_, NotificationSummary>(MARK_READ_SQL)
        .bind(id)
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map_err(|error| {
            query_error(
                "notification mark read",
                "notification mark read failed",
                "notifications unavailable",
                error,
            )
        })
}

/// Mark every owned unread, non-dismissed notification as read. Returns the
/// number of rows updated (0 on repeated calls).
pub async fn mark_all_read(pool: &PgPool, user_id: Uuid) -> Result<i64, ApiError> {
    let result = sqlx::query(
        "UPDATE alert_events SET read_at = now() \
         WHERE user_id = $1 AND read_at IS NULL AND dismissed_at IS NULL",
    )
    .bind(user_id)
    .execute(pool)
    .await
    .map_err(|error| {
        query_error(
            "notification mark all read",
            "notification mark all read failed",
            "notifications unavailable",
            error,
        )
    })?;

    Ok(result.rows_affected() as i64)
}

/// Dismiss one owned notification (idempotent; sets read_at if still null and
/// keeps the first dismissed_at). Returns `None` for a missing/foreign id.
pub async fn dismiss(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<NotificationSummary>, ApiError> {
    sqlx::query_as::<_, NotificationSummary>(DISMISS_SQL)
        .bind(id)
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map_err(|error| {
            query_error(
                "notification dismiss",
                "notification dismiss failed",
                "notifications unavailable",
                error,
            )
        })
}
