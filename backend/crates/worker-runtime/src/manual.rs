//! Claim and completion helpers for the `manual_imports` inbox.

use anyhow::{Result, anyhow};
use sqlx::PgPool;

const MAX_ERROR_CHARS: usize = 2000;

#[derive(Debug, Clone)]
pub struct ClaimedImport {
    pub id: i64,
    pub filename: String,
    pub content_sha256: String,
    pub storage_key: String,
    pub attempts: i32,
}

/// Claim the oldest `UPLOADED` import for one source.
///
/// `FOR UPDATE SKIP LOCKED` keeps two workers/replicas from processing the
/// same row. A row already in `PARSING`, `SUCCEEDED`, or `FAILED` is invisible.
pub async fn claim_next(pool: &PgPool, source_key: &str) -> Result<Option<ClaimedImport>> {
    let row: Option<(i64, String, String, Option<String>, i32)> = sqlx::query_as(
        "WITH next AS (
             SELECT id
             FROM manual_imports
             WHERE source_key = $1 AND status = 'UPLOADED'
             ORDER BY uploaded_at ASC, id ASC
             FOR UPDATE SKIP LOCKED
             LIMIT 1
         )
         UPDATE manual_imports m
         SET status = 'PARSING', claimed_at = now(), attempts = m.attempts + 1
         FROM next
         WHERE m.id = next.id
         RETURNING m.id, m.filename, m.content_sha256, m.storage_key, m.attempts",
    )
    .bind(source_key)
    .fetch_optional(pool)
    .await?;

    row.map(
        |(id, filename, content_sha256, storage_key, attempts)| match storage_key {
            Some(storage_key) => Ok(ClaimedImport {
                id,
                filename,
                content_sha256,
                storage_key,
                attempts,
            }),
            None => Err(anyhow!(
                "manual import {id} has no storage key; cannot process"
            )),
        },
    )
    .transpose()
}

pub async fn mark_succeeded(pool: &PgPool, id: i64) -> Result<()> {
    sqlx::query(
        "UPDATE manual_imports
         SET status = 'SUCCEEDED', error = NULL, processed_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn mark_failed(pool: &PgPool, id: i64, error: &str) -> Result<()> {
    let error: String = error.chars().take(MAX_ERROR_CHARS).collect();
    sqlx::query(
        "UPDATE manual_imports
         SET status = 'FAILED', error = $2, processed_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(error)
    .execute(pool)
    .await?;
    Ok(())
}
