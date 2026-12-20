//! WebPush subscription persistence.
//!
//! Endpoints and browser encryption keys are sensitive: list responses expose
//! only the endpoint host and delivery statistics, and nothing here logs the
//! full endpoint, p256dh, or auth values.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use url::Url;
use uuid::Uuid;

use crate::error::ApiError;
use crate::models::PushSubscriptionSummary;

/// Per-user subscription cap enforced on create and upsert.
pub const MAX_SUBSCRIPTIONS_PER_USER: i64 = 10;

#[derive(sqlx::FromRow)]
pub struct PushSubscriptionRow {
    pub id: Uuid,
    pub endpoint: String,
    pub created_at: DateTime<Utc>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub last_failure_at: Option<DateTime<Utc>>,
    pub failure_count: i32,
}

impl std::fmt::Debug for PushSubscriptionRow {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PushSubscriptionRow")
            .field("id", &self.id)
            .field("endpoint", &"<redacted>")
            .field("created_at", &self.created_at)
            .field("last_success_at", &self.last_success_at)
            .field("last_failure_at", &self.last_failure_at)
            .field("failure_count", &self.failure_count)
            .finish()
    }
}

impl PushSubscriptionRow {
    pub fn endpoint_host(&self) -> String {
        Url::parse(&self.endpoint)
            .ok()
            .and_then(|url| url.host_str().map(str::to_string))
            .unwrap_or_default()
    }

    pub fn to_summary(&self) -> PushSubscriptionSummary {
        PushSubscriptionSummary {
            id: self.id,
            endpoint_host: self.endpoint_host(),
            created_at: self.created_at,
            last_success_at: self.last_success_at,
            last_failure_at: self.last_failure_at,
            failure_count: self.failure_count,
        }
    }
}

pub async fn list_subscriptions(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Vec<PushSubscriptionSummary>, ApiError> {
    let rows = sqlx::query_as::<_, PushSubscriptionRow>(
        "SELECT id, endpoint, created_at, last_success_at, last_failure_at, \
                failure_count \
         FROM push_subscriptions WHERE user_id = $1 \
         ORDER BY created_at DESC, id DESC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(|error| query_error("push subscription list", error))?;

    Ok(rows.into_iter().map(|row| row.to_summary()).collect())
}

/// Insert or refresh a subscription. Updating an existing `(user_id, endpoint)`
/// keeps `id`, `created_at`, and delivery statistics. The subscription cap is
/// enforced under a per-user advisory lock so concurrent creates cannot exceed
/// it. Returns `None` when a new endpoint would exceed the cap.
pub async fn upsert_subscription(
    pool: &PgPool,
    user_id: Uuid,
    endpoint: &str,
    p256dh: &str,
    auth: &str,
    user_agent: Option<&str>,
) -> Result<Option<PushSubscriptionRow>, ApiError> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| query_error("push subscription upsert begin", error))?;

    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("push:{user_id}"))
        .execute(&mut *transaction)
        .await
        .map_err(|error| query_error("push subscription upsert lock", error))?;

    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(\
             SELECT 1 FROM push_subscriptions WHERE user_id = $1 AND endpoint = $2\
         )",
    )
    .bind(user_id)
    .bind(endpoint)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| query_error("push subscription upsert existence", error))?;

    if !exists {
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM push_subscriptions WHERE user_id = $1")
                .bind(user_id)
                .fetch_one(&mut *transaction)
                .await
                .map_err(|error| query_error("push subscription upsert count", error))?;

        if count >= MAX_SUBSCRIPTIONS_PER_USER {
            transaction
                .rollback()
                .await
                .map_err(|error| query_error("push subscription upsert rollback", error))?;
            return Ok(None);
        }
    }

    let row = sqlx::query_as::<_, PushSubscriptionRow>(
        "INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth, user_agent) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (user_id, endpoint) DO UPDATE SET \
             p256dh = EXCLUDED.p256dh, \
             auth = EXCLUDED.auth, \
             user_agent = EXCLUDED.user_agent \
         RETURNING id, endpoint, created_at, last_success_at, last_failure_at, \
                   failure_count",
    )
    .bind(user_id)
    .bind(endpoint)
    .bind(p256dh)
    .bind(auth)
    .bind(user_agent)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| query_error("push subscription upsert", error))?;

    transaction
        .commit()
        .await
        .map_err(|error| query_error("push subscription upsert commit", error))?;

    Ok(Some(row))
}

/// Delete one owned subscription. Returns `false` when the id is unknown or
/// belongs to another user.
pub async fn delete_subscription(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<bool, ApiError> {
    let deleted = sqlx::query("DELETE FROM push_subscriptions WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user_id)
        .execute(pool)
        .await
        .map_err(|error| query_error("push subscription delete", error))?
        .rows_affected();

    Ok(deleted > 0)
}

/// Delete one owned subscription by endpoint for idempotent logout cleanup.
pub async fn delete_subscription_by_endpoint(
    pool: &PgPool,
    user_id: Uuid,
    endpoint: &str,
) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM push_subscriptions WHERE user_id = $1 AND endpoint = $2")
        .bind(user_id)
        .bind(endpoint)
        .execute(pool)
        .await
        .map_err(|error| query_error("push subscription unsubscribe", error))?;

    Ok(())
}

fn query_error(context: &'static str, error: sqlx::Error) -> ApiError {
    super::query_error(
        context,
        "WebPush subscription query failed",
        "push subscription data unavailable",
        error,
    )
}
