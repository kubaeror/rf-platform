use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use sqlx::FromRow;
use uuid::Uuid;

use crate::AppState;
use crate::auth::cookie::{SESSION_COOKIE, cookie_value};
use crate::auth::csrf::validate_csrf;
use crate::auth::session::hash_token;
use crate::error::ApiError;
use crate::models::{CurrentUser, Role};

#[derive(Debug, FromRow)]
struct SessionUserRow {
    id: Uuid,
    username: String,
    role: String,
}

/// Reject requests without a live session for an active user.
///
/// On success the resolved [`CurrentUser`] is inserted into request
/// extensions for downstream handlers and guards.
pub async fn require_auth(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let Some(token) = cookie_value(request.headers(), SESSION_COOKIE) else {
        return ApiError::unauthorized("authentication required").into_response();
    };

    let token_hash = hash_token(&token);
    let row = sqlx::query_as::<_, SessionUserRow>(
        "SELECT u.id, u.username, u.role
         FROM sessions s
         JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = $1
           AND s.expires_at > now()
           AND u.is_active",
    )
    .bind(&token_hash)
    .fetch_optional(&state.db)
    .await;

    let row = match row {
        Ok(Some(row)) => row,
        Ok(None) => {
            return ApiError::unauthorized("authentication required").into_response();
        }
        Err(error) => {
            tracing::error!(%error, "session lookup failed");
            return ApiError::internal("authentication unavailable").into_response();
        }
    };

    let Some(role) = Role::from_str(&row.role) else {
        tracing::error!(role = %row.role, "user has an invalid role");
        return ApiError::internal("authentication unavailable").into_response();
    };

    let user = CurrentUser {
        id: row.id,
        username: row.username,
        role,
    };

    // Record the actor for the outer request-log middleware before the
    // handler or admin guard runs. Missing context is normal in tests that
    // mount auth middleware without the request logger.
    if let Some(context) = request
        .extensions()
        .get::<crate::request_log::RequestLogContext>()
    {
        context.set_actor(user.id, user.username.clone());
    }

    request.extensions_mut().insert(user);

    next.run(request).await
}

/// Require the authenticated principal to be an admin.
///
/// Must run after [`require_auth`].
pub async fn require_admin(
    State(_state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let Some(user) = request.extensions().get::<CurrentUser>() else {
        return ApiError::unauthorized("authentication required").into_response();
    };

    if user.role == Role::Admin {
        next.run(request).await
    } else {
        ApiError::forbidden("admin role required").into_response()
    }
}

/// Require the CSRF double-submit header on state-changing requests.
///
/// Must run after [`require_auth`] so unauthenticated requests still receive
/// 401 rather than 403.
pub async fn require_csrf(request: Request, next: Next) -> Response {
    if matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    ) {
        return next.run(request).await;
    }

    if let Err(error) = validate_csrf(request.headers()) {
        return error.into_response();
    }

    next.run(request).await
}
