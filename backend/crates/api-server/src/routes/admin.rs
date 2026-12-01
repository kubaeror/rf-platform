use axum::Extension;
use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, patch};
use uuid::Uuid;

use crate::AppState;
use crate::auth::password::{hash_password, validate_password};
use crate::db::{ingest, like_pattern};
use crate::error::ApiError;
use crate::models::{
    CreateUserRequest, CurrentUser, DataStatusResponse, IngestRunSummary, ListIngestRunsQuery,
    ListUsersQuery, Page, Role, UpdateUserRequest, UserResponse, UserRow, UserSummary,
    UsersResponse,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/admin/users", get(list_users).post(create_user))
        .route("/api/v1/admin/users/{id}", patch(update_user))
        .route("/api/v1/admin/ingest-runs", get(list_ingest_runs))
        .route("/api/v1/admin/data-status", get(data_status))
}

pub async fn list_users(
    State(state): State<AppState>,
    Query(query): Query<ListUsersQuery>,
) -> Result<Json<UsersResponse>, ApiError> {
    let limit = i64::from(query.limit.unwrap_or(50).clamp(1, 200));
    let offset = i64::from(query.offset.unwrap_or(0));
    let pattern = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|query| !query.is_empty())
        .map(like_pattern);

    let (rows, total) = if let Some(pattern) = pattern {
        let rows = sqlx::query_as::<_, UserRow>(
            "SELECT id, username, role, is_active, last_login_at, created_at
             FROM users
             WHERE username ILIKE $1 ESCAPE '\\'
             ORDER BY username ASC
             LIMIT $2 OFFSET $3",
        )
        .bind(&pattern)
        .bind(limit)
        .bind(offset)
        .fetch_all(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, "admin user list failed");
            ApiError::internal("user list unavailable")
        })?;

        let total = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM users WHERE username ILIKE $1 ESCAPE '\\'",
        )
        .bind(&pattern)
        .fetch_one(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, "admin user count failed");
            ApiError::internal("user list unavailable")
        })?;

        (rows, total)
    } else {
        let rows = sqlx::query_as::<_, UserRow>(
            "SELECT id, username, role, is_active, last_login_at, created_at
             FROM users
             ORDER BY username ASC
             LIMIT $1 OFFSET $2",
        )
        .bind(limit)
        .bind(offset)
        .fetch_all(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, "admin user list failed");
            ApiError::internal("user list unavailable")
        })?;

        let total = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM users")
            .fetch_one(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(%error, "admin user count failed");
                ApiError::internal("user list unavailable")
            })?;

        (rows, total)
    };

    Ok(Json(UsersResponse {
        users: rows.into_iter().map(UserSummary::from).collect(),
        total,
    }))
}

/// Statuses allowed by the `ingest_runs_status_chk` constraint.
const INGEST_STATUSES: [&str; 3] = ["RUNNING", "SUCCEEDED", "FAILED"];

fn parse_ingest_sort(value: Option<&str>) -> Result<ingest::IngestRunSort, ApiError> {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(ingest::IngestRunSort::default());
    };

    ingest::IngestRunSort::parse(raw).ok_or_else(|| {
        ApiError::bad_request(format!(
            "sort must be one of {}",
            ingest::IngestRunSort::VALUES
        ))
    })
}

fn parse_ingest_order(value: Option<&str>) -> Result<Option<ingest::IngestRunDirection>, ApiError> {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };

    ingest::IngestRunDirection::parse(raw)
        .map(Some)
        .ok_or_else(|| {
            ApiError::bad_request(format!(
                "order must be one of {}",
                ingest::IngestRunDirection::VALUES
            ))
        })
}

pub async fn list_ingest_runs(
    State(state): State<AppState>,
    Query(query): Query<ListIngestRunsQuery>,
) -> Result<Json<Page<IngestRunSummary>>, ApiError> {
    let limit = i64::from(query.limit.unwrap_or(50).clamp(1, 200));
    let offset = i64::from(query.offset.unwrap_or(0));
    let status = normalize_filter(query.status);

    if let Some(status) = status.as_deref()
        && !INGEST_STATUSES.contains(&status)
    {
        return Err(ApiError::bad_request(
            "status must be one of RUNNING, SUCCEEDED, FAILED",
        ));
    }

    let order = ingest::IngestRunOrder::new(
        parse_ingest_sort(query.sort.as_deref())?,
        parse_ingest_order(query.order.as_deref())?,
    );

    let filters = ingest::IngestRunFilters {
        status,
        source_type: normalize_filter(query.source_type),
        order,
    };

    Ok(Json(
        ingest::list_ingest_runs(&state.db, &filters, limit, offset).await?,
    ))
}

pub async fn data_status(
    State(state): State<AppState>,
) -> Result<Json<DataStatusResponse>, ApiError> {
    Ok(Json(
        crate::db::data_status::load_data_status(&state.db).await?,
    ))
}

pub async fn create_user(
    State(state): State<AppState>,
    Json(payload): Json<CreateUserRequest>,
) -> Result<(StatusCode, Json<UserResponse>), ApiError> {
    let username = payload.username.trim();
    validate_username(username)?;
    validate_password(username, &payload.password)?;

    // Argon2 is CPU-bound; keep it off the async runtime worker.
    let password = payload.password.clone();
    let password_hash = tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(|error| {
            tracing::error!(%error, "admin password hash task failed");
            ApiError::internal("user create unavailable")
        })??;

    let row = sqlx::query_as::<_, UserRow>(
        "INSERT INTO users (username, password_hash, role)
         VALUES ($1, $2, $3)
         RETURNING id, username, role, is_active, last_login_at, created_at",
    )
    .bind(username)
    .bind(password_hash)
    .bind(payload.role.as_str())
    .fetch_one(&state.db)
    .await;

    match row {
        Ok(row) => Ok((StatusCode::CREATED, Json(UserResponse { user: row.into() }))),
        Err(error) if is_unique_violation(&error) => {
            Err(ApiError::conflict("username already exists"))
        }
        Err(error) => {
            tracing::error!(%error, "admin user create failed");
            Err(ApiError::internal("user create unavailable"))
        }
    }
}

pub async fn update_user(
    State(state): State<AppState>,
    Extension(current): Extension<CurrentUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateUserRequest>,
) -> Result<Json<UserResponse>, ApiError> {
    if payload.role.is_none() && payload.is_active.is_none() && payload.password.is_none() {
        return Err(ApiError::bad_request("no fields to update"));
    }

    if id == current.id && payload.is_active == Some(false) {
        return Err(ApiError::unprocessable(
            "cannot deactivate your own account",
        ));
    }

    if id == current.id && payload.role == Some(Role::User) {
        return Err(ApiError::unprocessable("cannot demote your own account"));
    }

    // Deactivation must revoke live sessions too, otherwise a session that was
    // valid before deactivation would work again after reactivation. Password
    // resets always revoke.
    let revoke_sessions = payload.password.is_some() || payload.is_active == Some(false);

    // The password policy compares against the target's username, so read it
    // and do the expensive Argon2 work before opening the write transaction.
    let target_username: Option<String> =
        sqlx::query_scalar("SELECT username FROM users WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(%error, "admin user lookup failed");
                ApiError::internal("user update unavailable")
            })?;

    let Some(target_username) = target_username else {
        return Err(ApiError::not_found("user not found"));
    };

    let password_hash = match payload.password.as_deref() {
        Some(password) => {
            validate_password(&target_username, password)?;
            let password = password.to_owned();
            // Argon2 is CPU-bound; keep it off the async runtime worker and
            // outside the transaction that holds a database connection.
            Some(
                tokio::task::spawn_blocking(move || hash_password(&password))
                    .await
                    .map_err(|error| {
                        tracing::error!(%error, "admin password hash task failed");
                        ApiError::internal("user update unavailable")
                    })??,
            )
        }
        None => None,
    };

    let mut transaction = state.db.begin().await.map_err(|error| {
        tracing::error!(%error, "admin user update transaction failed");
        ApiError::internal("user update unavailable")
    })?;

    let row = sqlx::query_as::<_, UserRow>(
        "UPDATE users
         SET role = COALESCE($2, role),
             is_active = COALESCE($3, is_active),
             password_hash = COALESCE($4, password_hash)
         WHERE id = $1
         RETURNING id, username, role, is_active, last_login_at, created_at",
    )
    .bind(id)
    .bind(payload.role.map(Role::as_str))
    .bind(payload.is_active)
    .bind(password_hash.as_deref())
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| {
        if matches!(&error, sqlx::Error::RowNotFound) {
            return ApiError::not_found("user not found");
        }
        tracing::error!(%error, "admin user update failed");
        ApiError::internal("user update unavailable")
    })?;

    if revoke_sessions {
        sqlx::query("DELETE FROM sessions WHERE user_id = $1")
            .bind(id)
            .execute(&mut *transaction)
            .await
            .map_err(|error| {
                tracing::error!(%error, "admin session revocation failed");
                ApiError::internal("user update unavailable")
            })?;
    }

    transaction.commit().await.map_err(|error| {
        tracing::error!(%error, "admin user update commit failed");
        ApiError::internal("user update unavailable")
    })?;

    Ok(Json(UserResponse { user: row.into() }))
}

fn normalize_filter(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn validate_username(username: &str) -> Result<(), ApiError> {
    if username.is_empty() {
        return Err(ApiError::bad_request("username must not be empty"));
    }

    if username.chars().count() > 50 {
        return Err(ApiError::bad_request("username is too long"));
    }

    Ok(())
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .is_some_and(|database_error| database_error.is_unique_violation())
}
