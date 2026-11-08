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
use crate::auth::password::{
    DUMMY_PASSWORD_HASH, hash_password, validate_password, verify_password,
};
use crate::auth::rate_limit::{ClientIp, check_login_attempt, clear_login_attempts};
use crate::auth::session::{hash_token, new_token};
use crate::error::ApiError;
use crate::models::{
    ChangePasswordRequest, CurrentUser, LoginRequest, LoginResponse, LoginUser, MeResponse, MeUser,
    Role,
};

#[derive(Clone, Debug, FromRow)]
struct LoginRow {
    id: Uuid,
    username: String,
    password_hash: String,
    role: String,
    is_active: bool,
}

/// Verify the supplied password against the real hash, or against the fixed
/// dummy hash when the username does not exist.
///
/// The verifier is a parameter so tests can observe that a missing user still
/// performs exactly one verification, against the dummy hash.
fn verify_login_password(
    verifier: impl Fn(&str, &str) -> bool,
    user: Option<&LoginRow>,
    password: &str,
) -> bool {
    let hash = user
        .map(|user| user.password_hash.as_str())
        .unwrap_or(DUMMY_PASSWORD_HASH);

    // Verify first, then reject a missing user: short-circuiting would skip
    // the dummy Argon2 work and reintroduce the timing signal.
    let verified = verifier(hash, password);
    user.is_some() && verified
}

/// Decide whether a login attempt authenticates.
///
/// Every attempt verifies a password hash before the missing-user and inactive
/// checks so the Argon2 work does not reveal whether an account exists. All
/// rejections return the same generic 401.
fn authenticate_with(
    verifier: impl Fn(&str, &str) -> bool,
    user: Option<LoginRow>,
    password: &str,
) -> Result<LoginRow, ApiError> {
    let verified = verify_login_password(verifier, user.as_ref(), password);

    let Some(user) = user else {
        return Err(ApiError::unauthorized("invalid username or password"));
    };

    if !user.is_active || !verified {
        return Err(ApiError::unauthorized("invalid username or password"));
    }

    Ok(user)
}

fn authenticate(user: Option<LoginRow>, password: &str) -> Result<LoginRow, ApiError> {
    authenticate_with(verify_password, user, password)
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

    // Argon2 is CPU-bound; run the whole credential decision on the blocking
    // pool so a burst of login attempts cannot stall the async worker. Missing
    // users still verify the dummy hash to keep the timing comparable.
    let password = payload.password.clone();
    let user = tokio::task::spawn_blocking(move || authenticate(user, &password))
        .await
        .map_err(|error| {
            tracing::error!(%error, "password verification task failed");
            ApiError::internal("login unavailable")
        })??;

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
    validate_password(&user.username, &payload.new_password)?;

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

    // Argon2 verification and hashing are CPU-bound. Run both on the blocking
    // pool so a password change cannot stall the async worker. A wrong current
    // password returns `None` without hashing the new password.
    let current_password = payload.current_password;
    let new_password = payload.new_password;
    let new_hash = tokio::task::spawn_blocking(move || {
        if !verify_password(&stored_hash, &current_password) {
            return Ok(None);
        }
        hash_password(&new_password).map(Some)
    })
    .await
    .map_err(|error| {
        tracing::error!(%error, "password change task failed");
        ApiError::internal("password change unavailable")
    })?;

    let Some(new_hash) = new_hash? else {
        return Err(ApiError::unprocessable("current password is incorrect"));
    };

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::password::DUMMY_PASSWORD_HASH;

    const DUMMY_PASSWORD: &str = "timing-equalization-dummy";

    fn login_row(password_hash: String, is_active: bool) -> LoginRow {
        LoginRow {
            id: Uuid::nil(),
            username: "timing-user".to_owned(),
            password_hash,
            role: "user".to_owned(),
            is_active,
        }
    }

    #[test]
    fn login_timing_always_verifies_a_password_hash() {
        assert!(
            verify_password(DUMMY_PASSWORD_HASH, DUMMY_PASSWORD),
            "the dummy hash must verify its sentinel password"
        );
        assert!(
            !verify_password(DUMMY_PASSWORD_HASH, "not the dummy password"),
            "the dummy hash must reject other passwords"
        );

        assert!(
            !verify_login_password(verify_password, None, DUMMY_PASSWORD),
            "a missing user must never authenticate, even with the dummy sentinel"
        );
        assert!(
            !verify_login_password(verify_password, None, "not the dummy password"),
            "a missing user with a wrong password must fail"
        );

        let real_hash = hash_password("correct horse").expect("hash password");
        let inactive = login_row(real_hash.clone(), false);
        assert!(
            verify_login_password(verify_password, Some(&inactive), "correct horse"),
            "an inactive account must verify its real password hash"
        );

        let active = login_row(real_hash, true);
        assert!(
            !verify_login_password(verify_password, Some(&active), "wrong"),
            "an active account with a wrong password must fail"
        );
    }

    #[test]
    fn missing_user_still_calls_the_verifier_once_with_the_dummy_hash() {
        use std::cell::RefCell;

        let calls = RefCell::new(Vec::new());
        let error = authenticate_with(
            |hash, password| {
                calls
                    .borrow_mut()
                    .push((hash.to_owned(), password.to_owned()));
                true
            },
            None,
            DUMMY_PASSWORD,
        )
        .expect_err("a missing user must never authenticate");

        assert_eq!(error.to_string(), "invalid username or password");
        assert_eq!(
            error.into_response().status(),
            StatusCode::UNAUTHORIZED,
            "a missing user must keep the generic 401 status"
        );

        let calls = calls.into_inner();
        assert_eq!(
            calls.len(),
            1,
            "the missing-user path must verify a password hash exactly once"
        );
        assert_eq!(
            calls[0].0, DUMMY_PASSWORD_HASH,
            "a missing user must verify the dummy hash"
        );
        assert_eq!(
            calls[0].1, DUMMY_PASSWORD,
            "the verifier must receive the supplied password"
        );
    }
}
