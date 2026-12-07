//! Admin manual-import inbox queries.

use chrono::{DateTime, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use uuid::Uuid;

use super::{like_pattern, query_error};
use crate::error::ApiError;
use crate::models::{ManualImportSummary, ManualImportsResponse};

#[derive(Debug, Clone, Default)]
pub struct ManualImportFilters {
    pub source: Option<String>,
    pub status: Option<String>,
    pub q: Option<String>,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, sqlx::FromRow)]
struct ManualImportRow {
    id: i64,
    source_key: String,
    filename: String,
    content_sha256: String,
    bytes: i64,
    content_type: Option<String>,
    uploaded_by: Uuid,
    uploaded_by_username: String,
    uploaded_at: DateTime<Utc>,
    status: String,
    error: Option<String>,
    processed_at: Option<DateTime<Utc>>,
    license_confirmed: bool,
}

impl From<ManualImportRow> for ManualImportSummary {
    fn from(row: ManualImportRow) -> Self {
        Self {
            id: row.id,
            source_key: row.source_key,
            filename: row.filename,
            content_sha256: row.content_sha256,
            bytes: row.bytes,
            content_type: row.content_type,
            uploaded_by: row.uploaded_by,
            uploaded_by_username: row.uploaded_by_username,
            uploaded_at: row.uploaded_at,
            status: row.status,
            error: row.error,
            processed_at: row.processed_at,
            license_confirmed: row.license_confirmed,
        }
    }
}

const IMPORT_SELECT: &str = "\
    SELECT m.id, m.source_key, m.filename, m.content_sha256, m.bytes,
           m.content_type, m.uploaded_by, u.username AS uploaded_by_username,
           m.uploaded_at, m.status, m.error, m.processed_at,
           m.license_confirmed
    FROM manual_imports m
    JOIN users u ON u.id = m.uploaded_by";

/// List inbox rows newest first, with optional source/status/filename filters.
pub async fn list_imports(
    pool: &PgPool,
    filters: &ManualImportFilters,
) -> Result<ManualImportsResponse, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(IMPORT_SELECT);
    query.push(" WHERE TRUE");
    push_filters(&mut query, filters);
    query.push(" ORDER BY m.uploaded_at DESC, m.id DESC LIMIT ");
    query.push_bind(filters.limit);
    query.push(" OFFSET ");
    query.push_bind(filters.offset);

    let rows = query
        .build_query_as::<ManualImportRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "manual import list",
                "manual import list failed",
                "nie udało się pobrać importów",
                error,
            )
        })?;

    let mut count = QueryBuilder::<Postgres>::new("SELECT count(*) FROM manual_imports m");
    count.push(" WHERE TRUE");
    push_filters(&mut count, filters);
    let total = count
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "manual import count",
                "manual import count failed",
                "nie udało się pobrać importów",
                error,
            )
        })?;

    Ok(ManualImportsResponse {
        imports: rows.into_iter().map(ManualImportSummary::from).collect(),
        total,
    })
}

/// Fetch one import by id.
pub async fn get_import(pool: &PgPool, id: i64) -> Result<Option<ManualImportSummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(IMPORT_SELECT);
    query.push(" WHERE m.id = ").push_bind(id);
    let row = query
        .build_query_as::<ManualImportRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| {
            query_error(
                "manual import detail",
                "manual import detail failed",
                "nie udało się pobrać importu",
                error,
            )
        })?;
    Ok(row.map(ManualImportSummary::from))
}

pub struct NewManualImport<'a> {
    pub source_key: &'a str,
    pub filename: &'a str,
    pub content_sha256: &'a str,
    pub bytes: i64,
    pub content_type: Option<&'a str>,
    pub storage_key: &'a str,
    pub uploaded_by: Uuid,
    pub uploaded_by_username: &'a str,
}

/// Insert one inbox row. The caller writes the object first and cleans it up
/// if this insert fails.
pub async fn insert_import(
    pool: &PgPool,
    new: &NewManualImport<'_>,
) -> Result<ManualImportSummary, ApiError> {
    #[derive(sqlx::FromRow)]
    struct Inserted {
        id: i64,
        uploaded_at: DateTime<Utc>,
    }

    let inserted = sqlx::query_as::<_, Inserted>(
        "INSERT INTO manual_imports
             (source_key, filename, content_sha256, bytes, content_type,
              storage_key, uploaded_by, status, license_confirmed)
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'UPLOADED', true)
         RETURNING id, uploaded_at",
    )
    .bind(new.source_key)
    .bind(new.filename)
    .bind(new.content_sha256)
    .bind(new.bytes)
    .bind(new.content_type)
    .bind(new.storage_key)
    .bind(new.uploaded_by)
    .fetch_one(pool)
    .await
    .map_err(|error| {
        query_error(
            "manual import insert",
            "manual import insert failed",
            "nie udało się zapisać importu",
            error,
        )
    })?;

    Ok(ManualImportSummary {
        id: inserted.id,
        source_key: new.source_key.to_string(),
        filename: new.filename.to_string(),
        content_sha256: new.content_sha256.to_string(),
        bytes: new.bytes,
        content_type: new.content_type.map(str::to_string),
        uploaded_by: new.uploaded_by,
        uploaded_by_username: new.uploaded_by_username.to_string(),
        uploaded_at: inserted.uploaded_at,
        status: "UPLOADED".to_string(),
        error: None,
        processed_at: None,
        license_confirmed: true,
    })
}

/// The result of a retry request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryOutcome {
    Updated,
    NotFound,
    NotFailed,
}

/// Reset a failed import to the inbox queue.
pub async fn mark_retry(pool: &PgPool, id: i64) -> Result<RetryOutcome, ApiError> {
    let updated: Option<i64> = sqlx::query_scalar(
        "UPDATE manual_imports
         SET status = 'UPLOADED', error = NULL, processed_at = NULL
         WHERE id = $1 AND status = 'FAILED'
         RETURNING id",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|error| {
        query_error(
            "manual import retry",
            "manual import retry failed",
            "nie udało się ponowić importu",
            error,
        )
    })?;

    if updated.is_some() {
        return Ok(RetryOutcome::Updated);
    }

    let exists: Option<String> =
        sqlx::query_scalar("SELECT status FROM manual_imports WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(|error| {
                query_error(
                    "manual import retry status",
                    "manual import retry status failed",
                    "nie udało się ponowić importu",
                    error,
                )
            })?;

    Ok(if exists.is_some() {
        RetryOutcome::NotFailed
    } else {
        RetryOutcome::NotFound
    })
}

/// The result of a delete request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteOutcome {
    Deleted { storage_key: String },
    NotFound,
    NotFailed,
}

/// Delete a failed inbox row and return its object key for storage cleanup.
pub async fn delete_failed(pool: &PgPool, id: i64) -> Result<DeleteOutcome, ApiError> {
    let deleted: Option<String> = sqlx::query_scalar(
        "DELETE FROM manual_imports
         WHERE id = $1 AND status = 'FAILED'
         RETURNING storage_key",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|error| {
        query_error(
            "manual import delete",
            "manual import delete failed",
            "nie udało się usunąć importu",
            error,
        )
    })?;

    if let Some(storage_key) = deleted {
        return Ok(DeleteOutcome::Deleted { storage_key });
    }

    let exists: Option<String> =
        sqlx::query_scalar("SELECT status FROM manual_imports WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(|error| {
                query_error(
                    "manual import delete status",
                    "manual import delete status failed",
                    "nie udało się usunąć importu",
                    error,
                )
            })?;

    Ok(if exists.is_some() {
        DeleteOutcome::NotFailed
    } else {
        DeleteOutcome::NotFound
    })
}

/// Download metadata for one import.
pub async fn get_download(
    pool: &PgPool,
    id: i64,
) -> Result<Option<(String, String, Option<String>)>, ApiError> {
    sqlx::query_as(
        "SELECT storage_key, filename, content_type
         FROM manual_imports
         WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|error| {
        query_error(
            "manual import download",
            "manual import download failed",
            "nie udało się pobrać importu",
            error,
        )
    })
}

fn push_filters(query: &mut QueryBuilder<Postgres>, filters: &ManualImportFilters) {
    if let Some(source) = &filters.source {
        query.push(" AND m.source_key = ");
        query.push_bind(source);
    }
    if let Some(status) = &filters.status {
        query.push(" AND m.status = ");
        query.push_bind(status);
    }
    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND m.filename ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\'");
    }
}
