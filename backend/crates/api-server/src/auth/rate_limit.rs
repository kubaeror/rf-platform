use std::net::SocketAddr;

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::HeaderMap;
use axum::http::request::Parts;

use crate::AppState;
use crate::error::ApiError;

/// The client IP used for login rate limiting.
///
/// The API sits behind the Coolify reverse proxy, so the first hop of
/// `X-Forwarded-For` wins when present. Direct connections fall back to
/// `ConnectInfo<SocketAddr>`; tests without either use `"unknown"`.
#[derive(Debug, Clone)]
pub struct ClientIp(pub String);

impl<S> FromRequestParts<S> for ClientIp
where
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let connect_info = parts.extensions.get::<ConnectInfo<SocketAddr>>();
        Ok(Self(client_ip(&parts.headers, connect_info)))
    }
}

pub fn client_ip(headers: &HeaderMap, connect_info: Option<&ConnectInfo<SocketAddr>>) -> String {
    if let Some(value) = headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        && let Some(hop) = value.split(',').map(str::trim).find(|hop| !hop.is_empty())
        && let Ok(address) = hop.parse::<std::net::IpAddr>()
    {
        return address.to_string();
    }

    connect_info
        .map(|ConnectInfo(address)| address.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

/// Count a login attempt and reject it when the window is exhausted.
///
/// `INCR` runs before password verification, so the sixth attempt after five
/// failures is rejected even when it carries the correct password. A
/// successful login calls [`clear_login_attempts`].
pub async fn check_login_attempt(
    state: &AppState,
    username: &str,
    ip: &str,
) -> Result<(), ApiError> {
    let mut connection = state.redis.get().await.map_err(rate_limiter_unavailable)?;

    let key = login_key(username, ip);
    let count: i64 = deadpool_redis::redis::cmd("INCR")
        .arg(&key)
        .query_async(&mut connection)
        .await
        .map_err(rate_limiter_unavailable)?;

    if count == 1 {
        deadpool_redis::redis::cmd("EXPIRE")
            .arg(&key)
            .arg(state.config.login_window_secs)
            .query_async::<i64>(&mut connection)
            .await
            .map_err(rate_limiter_unavailable)?;
    }

    if count > i64::from(state.config.login_max_attempts) {
        return Err(ApiError::too_many_requests("too many login attempts"));
    }

    Ok(())
}

/// Reset the failure counter after a successful login.
pub async fn clear_login_attempts(
    state: &AppState,
    username: &str,
    ip: &str,
) -> Result<(), ApiError> {
    let mut connection = state.redis.get().await.map_err(rate_limiter_unavailable)?;

    deadpool_redis::redis::cmd("DEL")
        .arg(login_key(username, ip))
        .query_async::<i64>(&mut connection)
        .await
        .map_err(rate_limiter_unavailable)?;

    Ok(())
}

fn rate_limiter_unavailable(error: impl std::fmt::Display) -> ApiError {
    tracing::error!(%error, "rate limiter unavailable");
    ApiError::internal("rate limiter unavailable")
}

fn login_key(username: &str, ip: &str) -> String {
    format!("login:{username}:{ip}")
}
