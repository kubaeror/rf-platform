use axum::Extension;
use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::header::{SET_COOKIE, USER_AGENT};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use sqlx::FromRow;
use uuid::Uuid;

use crate::AppState;
use crate::auth::cookie::{
    CSRF_COOKIE, SESSION_COOKIE, clear_cookie, cookie_value, csrf_cookie, session_cookie,
};
use crate::auth::csrf::new_csrf_token;
use crate::auth::password::{hash_password, verify_password};
use crate::auth::rate_limit::{ClientIp, check_login_attempt, clear_login_attempts};
use crate::auth::session::{hash_token, new_token};
use crate::error::ApiError;
use crate::models::{
    ChangePasswordRequest, CurrentUser, LoginRequest, LoginResponse, LoginUser, MeResponse, MeUser,
    Role,
};

#[derive(Debug, FromRow)]
struct LoginRow {
    id: Uuid,
    username: String,
    password_hash: String,
    role: String,
    is_active: bool,
}

pub fn public_router() -> Router<AppState> {
    Router::new().route("/api/v1/auth/login", post(login))
}

pub fn protected_router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/auth/logout", post(logout))
        .route("/api/v1/auth/me", get(me))
        .route("/api/v1/auth/change-password", post(change_password))
}

pub async fn login(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Json(payload): Json<LoginRequest>,
) -> Result<Response, ApiError> {
    let username = payload.username.trim();
    if username.is_empty() || payload.password.is_empty() {
        return Err(ApiError::bad_request("username and password are required"));
    }

    if username.chars().count() > 50 {
        return Err(ApiError::unauthorized("invalid username or password"));
    }

    check_login_attempt(&state, username, &ip).await?;

    let user = sqlx::query_as::<_, LoginRow>(
        "SELECT id, username, password_hash, role, is_active
         FROM users
         WHERE username = $1",
    )
    .bind(username)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, "login lookup failed");
        ApiError::internal("login unavailable")
    })?;

    let Some(user) = user else {
        return Err(ApiError::unauthorized("invalid username or password"));
    };

    if !user.is_active || !verify_password(&user.password_hash, &payload.password) {
        return Err(ApiError::unauthorized("invalid username or password"));
    }

    let role = Role::from_str(&user.role).ok_or_else(|| {
        tracing::error!(role = %user.role, "user has an invalid role");
        ApiError::internal("login unavailable")
    })?;

    clear_login_attempts(&state, username, &ip).await?;

    sqlx::query("DELETE FROM sessions WHERE expires_at < now()")
        .execute(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, "expired session cleanup failed");
            ApiError::internal("login unavailable")
        })?;

    let token = new_token();
    let csrf_token = new_csrf_token();
    let ttl_days = state.config.session_ttl_days;
    let user_agent = headers
        .get(USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);

    let mut transaction = state.db.begin().await.map_err(|error| {
        tracing::error!(%error, "login transaction failed");
        ApiError::internal("login unavailable")
    })?;

    sqlx::query(
        "INSERT INTO sessions (user_id, token_hash, expires_at, ip_hash, user_agent)
         VALUES ($1, $2, now() + make_interval(days => $3), $4, $5)",
    )
    .bind(user.id)
    .bind(hash_token(&token))
    .bind(ttl_days as i32)
    .bind(hash_token(&ip))
    .bind(user_agent)
    .execute(&mut *transaction)
    .await
    .map_err(|error| {
        tracing::error!(%error, "session insert failed");
        ApiError::internal("login unavailable")
    })?;

    sqlx::query("UPDATE users SET last_login_at = now() WHERE id = $1")
        .bind(user.id)
        .execute(&mut *transaction)
        .await
        .map_err(|error| {
            tracing::error!(%error, "last_login_at update failed");
            ApiError::internal("login unavailable")
        })?;

    transaction.commit().await.map_err(|error| {
        tracing::error!(%error, "login commit failed");
        ApiError::internal("login unavailable")
    })?;

    let response = Json(LoginResponse {
        user: LoginUser {
            username: user.username,
            role,
        },
    })
    .into_response();

    with_auth_cookies(response, &state, &token, &csrf_token)
}

pub async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if let Some(token) = cookie_value(&headers, SESSION_COOKIE) {
        sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
            .bind(hash_token(&token))
            .execute(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(%error, "logout failed");
                ApiError::internal("logout unavailable")
            })?;
    }

    let mut response = StatusCode::NO_CONTENT.into_response();
    append_cookie(
        response.headers_mut(),
        &clear_cookie(SESSION_COOKIE, state.config.cookie_secure),
    )?;
    append_cookie(
        response.headers_mut(),
        &clear_cookie(CSRF_COOKIE, state.config.cookie_secure),
    )?;

    Ok(response)
}

pub async fn me(Extension(user): Extension<CurrentUser>) -> Json<MeResponse> {
    Json(MeResponse {
        user: MeUser {
            id: user.id,
            username: user.username,
            role: user.role,
        },
    })
}

pub async fn change_password(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    headers: HeaderMap,
    Json(payload): Json<ChangePasswordRequest>,
) -> Result<StatusCode, ApiError> {
    if payload.new_password.is_empty() {
        return Err(ApiError::bad_request("new password must not be empty"));
    }

    let stored_hash: Option<String> =
        sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
            .bind(user.id)
            .fetch_optional(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(%error, "password lookup failed");
                ApiError::internal("password change unavailable")
            })?;

    let Some(stored_hash) = stored_hash else {
        return Err(ApiError::unauthorized("authentication required"));
    };

    if !verify_password(&stored_hash, &payload.current_password) {
        return Err(ApiError::unprocessable("current password is incorrect"));
    }

    let new_hash = hash_password(&payload.new_password)?;
    let current_token_hash = cookie_value(&headers, SESSION_COOKIE).map(|token| hash_token(&token));

    let mut transaction = state.db.begin().await.map_err(|error| {
        tracing::error!(%error, "password change transaction failed");
        ApiError::internal("password change unavailable")
    })?;

    sqlx::query("UPDATE users SET password_hash = $2 WHERE id = $1")
        .bind(user.id)
        .bind(new_hash)
        .execute(&mut *transaction)
        .await
        .map_err(|error| {
            tracing::error!(%error, "password update failed");
            ApiError::internal("password change unavailable")
        })?;

    sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND token_hash <> $2")
        .bind(user.id)
        .bind(current_token_hash)
        .execute(&mut *transaction)
        .await
        .map_err(|error| {
            tracing::error!(%error, "session revocation failed");
            ApiError::internal("password change unavailable")
        })?;

    transaction.commit().await.map_err(|error| {
        tracing::error!(%error, "password change commit failed");
        ApiError::internal("password change unavailable")
    })?;

    Ok(StatusCode::NO_CONTENT)
}

fn with_auth_cookies(
    mut response: Response,
    state: &AppState,
    token: &str,
    csrf_token: &str,
) -> Result<Response, ApiError> {
    append_cookie(
        response.headers_mut(),
        &session_cookie(
            token,
            state.config.cookie_secure,
            state.config.session_ttl_days,
        ),
    )?;
    append_cookie(
        response.headers_mut(),
        &csrf_cookie(
            csrf_token,
            state.config.cookie_secure,
            state.config.session_ttl_days,
        ),
    )?;

    Ok(response)
}

fn append_cookie(headers: &mut HeaderMap, cookie: &str) -> Result<(), ApiError> {
    let value = HeaderValue::from_str(cookie)
        .map_err(|error| ApiError::internal(format!("invalid cookie header: {error}")))?;
    headers.append(SET_COOKIE, value);
    Ok(())
}
