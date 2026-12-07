//! Admin manual-import inbox endpoints.
//!
//! Uploads are admin-only (mounted under the admin router), CSRF-protected,
//! extension/size validated, SHA-256 checksummed, and archived in the manual
//! prefix of the S3/SeaweedFS bucket. No parser runs here.

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::Response;
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use bytes::Bytes;
use chrono::Utc;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::AppState;
use crate::db::manual_imports::{
    self, DeleteOutcome, ManualImportFilters, NewManualImport, RetryOutcome,
};
use crate::error::ApiError;
use crate::manual_store::object_key;
use crate::models::{
    CurrentUser, ManualImportListQuery, ManualImportSummary, ManualImportsResponse,
};

const MANUAL_IMPORT_STATUSES: [&str; 4] = ["UPLOADED", "PARSING", "SUCCEEDED", "FAILED"];
const DEFAULT_MAX_BYTES: i64 = 64 * 1024 * 1024;
const BODY_LIMIT_BYTES: usize = 68 * 1024 * 1024;
const DEFAULT_EXTENSIONS: [&str; 6] = ["csv", "json", "xlsx", "zip", "pdf", "xml"];

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/admin/manual-imports", get(list_imports))
        .route(
            "/api/v1/admin/manual-imports/{source}/upload",
            post(upload_import),
        )
        .route(
            "/api/v1/admin/manual-imports/{id}/retry",
            post(retry_import),
        )
        .route(
            "/api/v1/admin/manual-imports/{id}/download",
            get(download_import),
        )
        .route("/api/v1/admin/manual-imports/{id}", delete(delete_import))
        .layer(DefaultBodyLimit::max(BODY_LIMIT_BYTES))
}

pub async fn list_imports(
    State(state): State<AppState>,
    Query(query): Query<ManualImportListQuery>,
) -> Result<Json<ManualImportsResponse>, ApiError> {
    let status = normalize(query.status);
    if let Some(status) = status.as_deref()
        && !MANUAL_IMPORT_STATUSES.contains(&status)
    {
        return Err(ApiError::bad_request(format!(
            "status must be one of {}",
            MANUAL_IMPORT_STATUSES.join(", ")
        )));
    }

    let limit = i64::from(query.limit.unwrap_or(50).clamp(1, 200));
    let offset = i64::from(query.offset.unwrap_or(0));
    let filters = ManualImportFilters {
        source: normalize(query.source),
        status,
        q: normalize(query.q),
        limit,
        offset,
    };

    Ok(Json(
        manual_imports::list_imports(&state.db, &filters).await?,
    ))
}

pub async fn upload_import(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(source_key): Path<String>,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<ManualImportSummary>), ApiError> {
    let policy = load_source_policy(&state, &source_key).await?;

    if policy.acquisition_mode != "SEMI_MANUAL" && policy.acquisition_mode != "MANUAL_ONLY" {
        return Err(ApiError::conflict("źródło nie przyjmuje ręcznych plików"));
    }
    if policy.license_status == "rejected" {
        return Err(ApiError::conflict("licencja źródła została odrzucona"));
    }

    let max_bytes = policy
        .manual_max_bytes
        .unwrap_or(DEFAULT_MAX_BYTES)
        .min(DEFAULT_MAX_BYTES);
    let allowed = allowed_extensions(policy.manual_file_types.as_deref());

    let mut file_bytes: Option<Vec<u8>> = None;
    let mut filename: Option<String> = None;
    let mut content_type: Option<String> = None;
    let mut license_confirmed = false;

    while let Some(field) = multipart.next_field().await.map_err(|error| {
        tracing::warn!(%error, "manual import multipart failed");
        ApiError::bad_request("nieprawidłowy formularz uploadu")
    })? {
        match field.name() {
            Some("file") => {
                filename = field.file_name().map(basename);
                content_type = field.content_type().map(str::to_string);
                let mut bytes = Vec::new();
                let mut field = field;
                while let Some(chunk) = field.chunk().await.map_err(|error| {
                    tracing::warn!(%error, "manual import file read failed");
                    ApiError::bad_request("nie udało się odczytać pliku")
                })? {
                    if bytes.len().saturating_add(chunk.len()) > max_bytes as usize {
                        return Err(ApiError::payload_too_large(format!(
                            "plik przekracza limit {} B",
                            max_bytes
                        )));
                    }
                    bytes.extend_from_slice(&chunk);
                }
                file_bytes = Some(bytes);
            }
            Some("license_confirmed") => {
                let value = field.text().await.map_err(|error| {
                    tracing::warn!(%error, "manual import license field failed");
                    ApiError::bad_request("nieprawidłowe potwierdzenie licencji")
                })?;
                license_confirmed = matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "true" | "1" | "on" | "yes"
                );
            }
            _ => {}
        }
    }

    let filename = filename.ok_or_else(|| ApiError::bad_request("brak pliku"))?;
    let bytes = file_bytes.ok_or_else(|| ApiError::bad_request("brak pliku"))?;
    if bytes.is_empty() {
        return Err(ApiError::bad_request("plik jest pusty"));
    }
    if !license_confirmed {
        return Err(ApiError::bad_request(
            "potwierdzenie licencji jest wymagane",
        ));
    }
    let extension = filename
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    if !allowed.iter().any(|allowed| allowed == &extension) {
        return Err(ApiError::bad_request(format!(
            "niedozwolone rozszerzenie pliku; dozwolone: {}",
            allowed.join(", ")
        )));
    }

    let sha256 = hex::encode(Sha256::digest(&bytes));
    let upload_id = Uuid::new_v4();
    let storage_key = object_key(&source_key, &filename, &sha256, Utc::now(), upload_id);
    state
        .manual_store
        .put(&storage_key, Bytes::from(bytes.clone()))
        .await
        .map_err(|error| {
            tracing::error!(%error, source = %source_key, "manual import object write failed");
            ApiError::internal("nie udało się zapisać pliku importu")
        })?;

    let size = i64::try_from(bytes.len())
        .map_err(|_| ApiError::payload_too_large("plik jest zbyt duży"))?;
    let new = NewManualImport {
        source_key: &source_key,
        filename: &filename,
        content_sha256: &sha256,
        bytes: size,
        content_type: content_type.as_deref(),
        storage_key: &storage_key,
        uploaded_by: user.id,
        uploaded_by_username: &user.username,
    };

    let summary = match manual_imports::insert_import(&state.db, &new).await {
        Ok(summary) => summary,
        Err(error) => {
            if let Err(cleanup_error) = state.manual_store.delete(&storage_key).await {
                tracing::error!(
                    %cleanup_error,
                    storage_key = %storage_key,
                    "manual import object cleanup failed after database error"
                );
            }
            return Err(error);
        }
    };

    tracing::info!(
        admin_user_id = %user.id,
        source_key = %source_key,
        import_id = summary.id,
        bytes = summary.bytes,
        "manual import uploaded"
    );

    Ok((StatusCode::CREATED, Json(summary)))
}

pub async fn retry_import(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<Json<ManualImportSummary>, ApiError> {
    match manual_imports::mark_retry(&state.db, id).await? {
        RetryOutcome::Updated => {}
        RetryOutcome::NotFound => return Err(ApiError::not_found("nie znaleziono importu")),
        RetryOutcome::NotFailed => {
            return Err(ApiError::conflict("ponowić można tylko nieudany import"));
        }
    }

    tracing::info!(admin_user_id = %user.id, import_id = id, "manual import retried");

    manual_imports::get_import(&state.db, id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("nie znaleziono importu"))
}

pub async fn delete_import(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let summary = manual_imports::get_import(&state.db, id)
        .await?
        .ok_or_else(|| ApiError::not_found("nie znaleziono importu"))?;
    if summary.status != "FAILED" {
        return Err(ApiError::conflict("usunąć można tylko nieudany import"));
    }

    let (storage_key, _, _) = manual_imports::get_download(&state.db, id)
        .await?
        .ok_or_else(|| ApiError::not_found("nie znaleziono importu"))?;
    state
        .manual_store
        .delete(&storage_key)
        .await
        .map_err(|error| {
            tracing::error!(
                %error,
                import_id = id,
                "manual import object delete failed; database row kept"
            );
            ApiError::internal("nie udało się usunąć pliku importu")
        })?;

    match manual_imports::delete_failed(&state.db, id).await? {
        DeleteOutcome::Deleted { .. } => {
            tracing::info!(admin_user_id = %user.id, import_id = id, "manual import deleted");
            Ok(StatusCode::NO_CONTENT)
        }
        DeleteOutcome::NotFound => Err(ApiError::not_found("nie znaleziono importu")),
        DeleteOutcome::NotFailed => Err(ApiError::conflict("usunąć można tylko nieudany import")),
    }
}

pub async fn download_import(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Response, ApiError> {
    let (storage_key, filename, content_type) = manual_imports::get_download(&state.db, id)
        .await?
        .ok_or_else(|| ApiError::not_found("nie znaleziono importu"))?;
    let bytes = state
        .manual_store
        .get(&storage_key)
        .await
        .map_err(|error| {
            tracing::error!(%error, import_id = id, "manual import download failed");
            ApiError::internal("nie udało się pobrać pliku importu")
        })?;

    let safe_filename = filename.replace(['"', '\r', '\n'], "_");
    let disposition = HeaderValue::from_str(&format!("attachment; filename=\"{safe_filename}\""))
        .map_err(|_| ApiError::internal("nie udało się przygotować pliku"))?;

    let mut response = Response::new(Body::from(bytes));
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    if let Some(content_type) = content_type
        && let Ok(value) = HeaderValue::from_str(&content_type)
    {
        response.headers_mut().insert(CONTENT_TYPE, value);
    }
    response
        .headers_mut()
        .insert(CONTENT_DISPOSITION, disposition);
    Ok(response)
}

#[derive(Debug, sqlx::FromRow)]
struct SourcePolicy {
    acquisition_mode: String,
    license_status: String,
    manual_file_types: Option<Vec<String>>,
    manual_max_bytes: Option<i64>,
}

async fn load_source_policy(state: &AppState, source_key: &str) -> Result<SourcePolicy, ApiError> {
    sqlx::query_as::<_, SourcePolicy>(
        "SELECT acquisition_mode, license_status, manual_file_types,
                manual_max_bytes
         FROM source_catalog
         WHERE key = $1",
    )
    .bind(source_key)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, "manual import source policy failed");
        ApiError::internal("nie udało się odczytać źródła")
    })?
    .ok_or_else(|| ApiError::not_found("nie znaleziono źródła"))
}

fn allowed_extensions(policy: Option<&[String]>) -> Vec<String> {
    match policy {
        Some(types) if !types.is_empty() => types
            .iter()
            .map(|value| value.trim().trim_start_matches('.').to_ascii_lowercase())
            .collect(),
        _ => DEFAULT_EXTENSIONS
            .iter()
            .map(|value| value.to_string())
            .collect(),
    }
}

fn basename(filename: &str) -> String {
    filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("file")
        .trim()
        .to_string()
}

fn normalize(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}
