//! Admin audit log read queries.
//!
//! The table is append-only and written by the admin audit middleware. This
//! module only reads it for the admin list endpoint, newest first, with exact
//! action/actor filters and inclusive `from`/`to` timestamp bounds.

use chrono::{DateTime, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use super::query_error;
use crate::error::ApiError;
use crate::models::{AdminAuditEntry, Page};

#[derive(Debug, Clone, Default)]
pub struct AdminAuditFilters {
    pub action: Option<String>,
    pub actor: Option<String>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
}

const AUDIT_SELECT: &str = "\
    SELECT id, actor_user_id, actor_username, action, target_type, target_id,
           outcome, detail, host(source_ip) AS source_ip, created_at
    FROM admin_audit_log";

/// List audit entries newest first (`created_at DESC, id DESC`) with filters.
pub async fn list_entries(
    pool: &PgPool,
    filters: &AdminAuditFilters,
    limit: i64,
    offset: i64,
) -> Result<Page<AdminAuditEntry>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(AUDIT_SELECT);
    query.push(" WHERE TRUE");
    push_filters(&mut query, filters);
    query.push(" ORDER BY created_at DESC, id DESC LIMIT ");
    query.push_bind(limit);
    query.push(" OFFSET ");
    query.push_bind(offset);

    let items = query
        .build_query_as::<AdminAuditEntry>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "admin audit list",
                "admin audit list failed",
                "audit log unavailable",
                error,
            )
        })?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) FROM admin_audit_log");
    count.push(" WHERE TRUE");
    push_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "admin audit count",
                "admin audit count failed",
                "audit log unavailable",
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

fn push_filters(query: &mut QueryBuilder<Postgres>, filters: &AdminAuditFilters) {
    if let Some(action) = &filters.action {
        query.push(" AND action = ");
        query.push_bind(action.clone());
    }
    if let Some(actor) = &filters.actor {
        query.push(" AND actor_username = ");
        query.push_bind(actor.clone());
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
