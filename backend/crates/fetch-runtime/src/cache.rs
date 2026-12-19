use chrono::{DateTime, Utc};
use sqlx::PgPool;

use crate::Result;

pub struct ConditionalHeaders {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorStatus {
    Error,
    RateLimited,
}

impl ErrorStatus {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::RateLimited => "RATE_LIMITED",
        }
    }
}

pub async fn conditional_headers(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
) -> Result<ConditionalHeaders> {
    let row: Option<(Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT etag, last_modified
         FROM fetch_cache
         WHERE source_key = $1 AND request_key = $2",
    )
    .bind(source_key)
    .bind(request_key)
    .fetch_optional(pool)
    .await?;

    let (etag, last_modified) = row.unwrap_or((None, None));
    Ok(ConditionalHeaders {
        etag,
        last_modified,
    })
}

pub async fn record_success(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    now: DateTime<Utc>,
    etag: Option<&str>,
    last_modified: Option<&str>,
    content_sha256: &str,
) -> Result<()> {
    let mut tx = pool.begin().await?;

    sqlx::query(
        "INSERT INTO fetch_cache
             (source_key, request_key, etag, last_modified, content_sha256,
              fetched_at, next_allowed_at, status)
         VALUES ($1, $2, $3, $4, $5, $6, NULL, 'OK')
         ON CONFLICT (source_key, request_key) DO UPDATE
         SET etag = EXCLUDED.etag,
             last_modified = EXCLUDED.last_modified,
             content_sha256 = EXCLUDED.content_sha256,
             fetched_at = EXCLUDED.fetched_at,
             next_allowed_at = NULL,
             status = 'OK'",
    )
    .bind(source_key)
    .bind(request_key)
    .bind(etag)
    .bind(last_modified)
    .bind(content_sha256)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    mark_fresh(&mut tx, source_key, now).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn record_not_modified(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    let mut tx = pool.begin().await?;

    sqlx::query(
        "INSERT INTO fetch_cache
             (source_key, request_key, fetched_at, next_allowed_at, status)
         VALUES ($1, $2, $3, NULL, 'NOT_MODIFIED')
         ON CONFLICT (source_key, request_key) DO UPDATE
         SET fetched_at = EXCLUDED.fetched_at,
             next_allowed_at = NULL,
             status = 'NOT_MODIFIED'",
    )
    .bind(source_key)
    .bind(request_key)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    mark_fresh(&mut tx, source_key, now).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn record_error(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    now: DateTime<Utc>,
    status: ErrorStatus,
    message: &str,
    next_allowed_at: Option<DateTime<Utc>>,
) -> Result<()> {
    record_error_with_budget(
        pool,
        source_key,
        request_key,
        now,
        status,
        message,
        next_allowed_at,
        true,
    )
    .await
}

/// Records a per-request error transactionally.
///
/// Ordinary `Error` statuses never touch the source-wide `fetch_budget` gate;
/// `RateLimited` updates that gate with `GREATEST(existing, next_allowed_at)` in
/// the same transaction so future runs/reservations respect `Retry-After`
/// without racing concurrent sweeps.
pub async fn record_request_error(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    now: DateTime<Utc>,
    status: ErrorStatus,
    message: &str,
    next_allowed_at: Option<DateTime<Utc>>,
) -> Result<()> {
    let move_budget = matches!(status, ErrorStatus::RateLimited);
    record_error_with_budget(
        pool,
        source_key,
        request_key,
        now,
        status,
        message,
        next_allowed_at,
        move_budget,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn record_error_with_budget(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    now: DateTime<Utc>,
    status: ErrorStatus,
    message: &str,
    next_allowed_at: Option<DateTime<Utc>>,
    move_budget: bool,
) -> Result<()> {
    let mut tx = pool.begin().await?;

    sqlx::query(
        "INSERT INTO fetch_cache
             (source_key, request_key, fetched_at, next_allowed_at, status)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (source_key, request_key) DO UPDATE
         SET fetched_at = EXCLUDED.fetched_at,
             next_allowed_at = EXCLUDED.next_allowed_at,
             status = EXCLUDED.status",
    )
    .bind(source_key)
    .bind(request_key)
    .bind(now)
    .bind(next_allowed_at)
    .bind(status.as_str())
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO source_freshness (source_key, last_attempt_at, last_error)
         SELECT $1, $2, $3
         FROM source_catalog
         WHERE key = $1
         ON CONFLICT (source_key) DO UPDATE
         SET last_attempt_at = EXCLUDED.last_attempt_at,
             last_error = EXCLUDED.last_error",
    )
    .bind(source_key)
    .bind(now)
    .bind(message)
    .execute(&mut *tx)
    .await?;

    if move_budget && let Some(next_allowed_at) = next_allowed_at {
        sqlx::query(
            "INSERT INTO fetch_budget
                 (source_key, daily_limit, window_started_at, min_interval_secs)
             SELECT key, daily_budget, $2, COALESCE(refresh_interval_secs, 60)
             FROM source_catalog
             WHERE key = $1
             ON CONFLICT (source_key) DO NOTHING",
        )
        .bind(source_key)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "UPDATE fetch_budget
             SET next_allowed_at = GREATEST(next_allowed_at, $2)
             WHERE source_key = $1",
        )
        .bind(source_key)
        .bind(next_allowed_at)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(())
}

/// Returns the active per-request backoff gate, if any.
pub async fn request_next_allowed_at(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
) -> Result<Option<DateTime<Utc>>> {
    let value: Option<Option<DateTime<Utc>>> = sqlx::query_scalar(
        "SELECT next_allowed_at FROM fetch_cache
         WHERE source_key = $1 AND request_key = $2",
    )
    .bind(source_key)
    .bind(request_key)
    .fetch_optional(pool)
    .await?;
    Ok(value.flatten())
}

async fn mark_fresh(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    source_key: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO source_freshness
             (source_key, last_success_at, last_attempt_at, last_error, stale)
         SELECT $1, $2, $2, NULL, false
         FROM source_catalog
         WHERE key = $1
         ON CONFLICT (source_key) DO UPDATE
         SET last_success_at = EXCLUDED.last_success_at,
             last_attempt_at = EXCLUDED.last_attempt_at,
             last_error = NULL,
             stale = false",
    )
    .bind(source_key)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reserve_budget;
    use chrono::{Duration, TimeZone};

    fn at(seconds: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap() + Duration::seconds(seconds)
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn success_stores_hash_and_headers_then_304_keeps_hash(pool: PgPool) {
        let hash = "a".repeat(64);
        record_success(
            &pool,
            "RRL",
            "/rrl.zip",
            at(0),
            Some("etag-1"),
            Some("lm-1"),
            &hash,
        )
        .await
        .unwrap();

        let headers = conditional_headers(&pool, "RRL", "/rrl.zip").await.unwrap();
        assert_eq!(headers.etag.as_deref(), Some("etag-1"));
        assert_eq!(headers.last_modified.as_deref(), Some("lm-1"));

        record_not_modified(&pool, "RRL", "/rrl.zip", at(60))
            .await
            .unwrap();

        let (status, stored_hash, fetched_at, etag, last_modified): (
            String,
            String,
            DateTime<Utc>,
            Option<String>,
            Option<String>,
        ) = sqlx::query_as(
            "SELECT status, content_sha256, fetched_at, etag, last_modified
             FROM fetch_cache
             WHERE source_key = 'RRL' AND request_key = '/rrl.zip'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(status, "NOT_MODIFIED");
        assert_eq!(stored_hash, hash);
        assert_eq!(fetched_at, at(60));
        assert_eq!(etag.as_deref(), Some("etag-1"));
        assert_eq!(last_modified.as_deref(), Some("lm-1"));

        let (last_success, stale): (Option<DateTime<Utc>>, bool) = sqlx::query_as(
            "SELECT last_success_at, stale FROM source_freshness WHERE source_key = 'RRL'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(last_success, Some(at(60)));
        assert!(!stale);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn freshness_writes_create_rows_for_sources_added_after_migration(pool: PgPool) {
        sqlx::query(
            "INSERT INTO source_catalog (key, name, category, license_status, auth_mode, key_free)
             VALUES ('NEW_SOURCE', 'New source', 'EXTERNAL_STATIC', 'approved', 'FREE_NO_KEY', true)",
        )
        .execute(&pool)
        .await
        .unwrap();

        let hash = "b".repeat(64);
        record_success(&pool, "NEW_SOURCE", "/new.json", at(0), None, None, &hash)
            .await
            .unwrap();

        let (last_success, stale): (Option<DateTime<Utc>>, bool) = sqlx::query_as(
            "SELECT last_success_at, stale FROM source_freshness WHERE source_key = 'NEW_SOURCE'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(last_success, Some(at(0)));
        assert!(!stale);

        record_error(
            &pool,
            "NEW_SOURCE",
            "/new.json",
            at(60),
            ErrorStatus::RateLimited,
            "429",
            Some(at(180)),
        )
        .await
        .unwrap();

        let (last_error, last_attempt): (Option<String>, Option<DateTime<Utc>>) =
            sqlx::query_as(
                "SELECT last_error, last_attempt_at FROM source_freshness WHERE source_key = 'NEW_SOURCE'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(last_error.as_deref(), Some("429"));
        assert_eq!(last_attempt, Some(at(60)));
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn rate_limit_records_error_and_moves_budget_clock(pool: PgPool) {
        // A real request reserves budget before it can receive a 429, so the
        // budget row exists by the time the error is recorded.
        reserve_budget(&pool, "RRL", at(0)).await.unwrap();

        record_error(
            &pool,
            "RRL",
            "/rrl.zip",
            at(0),
            ErrorStatus::RateLimited,
            "429",
            Some(at(120)),
        )
        .await
        .unwrap();

        let (status, next_allowed): (String, Option<DateTime<Utc>>) = sqlx::query_as(
            "SELECT status, next_allowed_at FROM fetch_cache WHERE source_key = 'RRL' AND request_key = '/rrl.zip'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(status, "RATE_LIMITED");
        assert_eq!(next_allowed, Some(at(120)));

        let (last_error, last_attempt): (Option<String>, Option<DateTime<Utc>>) = sqlx::query_as(
            "SELECT last_error, last_attempt_at FROM source_freshness WHERE source_key = 'RRL'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(last_error.as_deref(), Some("429"));
        assert_eq!(last_attempt, Some(at(0)));

        let budget_next: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT next_allowed_at FROM fetch_budget WHERE source_key = 'RRL'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(budget_next, Some(at(120)));
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn request_error_preserves_budget_for_errors_and_moves_it_for_rate_limits(pool: PgPool) {
        let initial = reserve_budget(&pool, "RRL", at(0)).await.unwrap();
        assert!(initial.allowed);
        let gate_after_reserve: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT next_allowed_at FROM fetch_budget WHERE source_key = 'RRL'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(gate_after_reserve, Some(at(60)));

        record_request_error(
            &pool,
            "RRL",
            "/rrl.zip",
            at(1),
            ErrorStatus::Error,
            "server error",
            Some(at(300)),
        )
        .await
        .unwrap();
        let cache: (String, Option<DateTime<Utc>>) = sqlx::query_as(
            "SELECT status, next_allowed_at FROM fetch_cache
             WHERE source_key = 'RRL' AND request_key = '/rrl.zip'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(cache, ("ERROR".to_string(), Some(at(300))));
        let gate_after_error: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT next_allowed_at FROM fetch_budget WHERE source_key = 'RRL'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            gate_after_error, gate_after_reserve,
            "ordinary request errors must not move the source budget gate"
        );
        let request_next = request_next_allowed_at(&pool, "RRL", "/rrl.zip")
            .await
            .unwrap();
        assert_eq!(request_next, Some(at(300)));

        record_request_error(
            &pool,
            "RRL",
            "/rrl.zip",
            at(2),
            ErrorStatus::RateLimited,
            "429",
            Some(at(180)),
        )
        .await
        .unwrap();
        let budget_next: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT next_allowed_at FROM fetch_budget WHERE source_key = 'RRL'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            budget_next,
            Some(at(180)),
            "rate limits transactionally move the source budget gate"
        );
        let denied = reserve_budget(&pool, "RRL", at(30)).await.unwrap();
        assert!(!denied.allowed);
        assert_eq!(denied.next_allowed_at, Some(at(180)));
    }
}
