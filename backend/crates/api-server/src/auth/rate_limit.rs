use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::HeaderMap;
use axum::http::request::Parts;

use crate::AppState;
use crate::error::ApiError;

/// The client IP used for login rate limiting.
///
/// The API sits behind the Coolify/Traefik reverse proxy, which appends the
/// address it observed to `X-Forwarded-For`. Only the last non-empty hop is
/// trusted; earlier hops are client-controlled. Direct connections fall back
/// to `ConnectInfo<SocketAddr>`; tests without either use `"unknown"`.
#[derive(Debug, Clone)]
pub struct ClientIp(pub String);

impl<S> FromRequestParts<S> for ClientIp
where
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let connect_info = parts.extensions.get::<ConnectInfo<SocketAddr>>();
        Ok(Self(
            client_ip(&parts.headers, connect_info)
                .map(|address| address.to_string())
                .unwrap_or_else(|| "unknown".to_string()),
        ))
    }
}

/// The trusted client IP, or `None` when neither a valid forwarded hop nor a
/// socket peer is available (for example in tests without `ConnectInfo`).
///
/// The trusted proxy appends the address it observed to `X-Forwarded-For`, so
/// the last non-empty hop is the only one the client cannot forge. Looking at
/// the first hop would let a client rotate `X-Forwarded-For` and get a fresh
/// counter per value. All header lines are considered for the same reason.
pub(crate) fn client_ip(
    headers: &HeaderMap,
    connect_info: Option<&ConnectInfo<SocketAddr>>,
) -> Option<IpAddr> {
    if let Some(hop) = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .rfind(|hop| !hop.is_empty())
        && let Ok(address) = hop.parse::<IpAddr>()
    {
        return Some(address);
    }

    connect_info.map(|ConnectInfo(address)| address.ip())
}

/// Maximum login attempts per source IP, independent of the username.
///
/// Argon2 verification is deliberately expensive, so a client that rotates
/// random usernames must still hit a hard cap shared by all of them. Thirty
/// attempts leaves room for a shared NAT while bounding the work an attacker
/// can trigger from one address.
pub const LOGIN_IP_MAX_ATTEMPTS: u32 = 30;

/// Atomically increments a login counter and guarantees it expires.
///
/// `INCR` and `EXPIRE` run in one script, so a crash cannot leave a counter
/// without a TTL. The `TTL < 0` branch also repairs counters written by an
/// older process, which used a separate `EXPIRE` that could be lost.
const LOGIN_COUNTER_LUA: &str = r"
local count = redis.call('INCR', KEYS[1])
if count == 1 or redis.call('TTL', KEYS[1]) < 0 then
  redis.call('EXPIRE', KEYS[1], ARGV[1])
end
return count
";

/// Count a login attempt and reject it when either window is exhausted.
///
/// `INCR` runs before password verification, so the next attempt after the
/// limit is rejected even when it carries the correct password. The per-IP
/// counter is checked alongside the username+IP counter so random usernames
/// cannot bypass the cap. A successful login calls [`clear_login_attempts`].
pub async fn check_login_attempt(
    state: &AppState,
    username: &str,
    ip: &str,
) -> Result<(), ApiError> {
    let login_key = login_key(username, ip);
    check_counter(
        state,
        &login_key,
        i64::from(state.config.login_max_attempts),
    )
    .await?;

    let ip_key = login_ip_key(ip);
    check_counter(state, &ip_key, i64::from(LOGIN_IP_MAX_ATTEMPTS)).await
}

async fn check_counter(state: &AppState, key: &str, max: i64) -> Result<(), ApiError> {
    let mut connection = state.redis.get().await.map_err(rate_limiter_unavailable)?;

    let count: i64 = deadpool_redis::redis::Script::new(LOGIN_COUNTER_LUA)
        .key(key)
        .arg(state.config.login_window_secs)
        .invoke_async(&mut connection)
        .await
        .map_err(rate_limiter_unavailable)?;

    if count > max {
        return Err(ApiError::too_many_requests("too many login attempts"));
    }

    Ok(())
}

/// Reset both login counters after a successful login.
pub async fn clear_login_attempts(
    state: &AppState,
    username: &str,
    ip: &str,
) -> Result<(), ApiError> {
    let mut connection = state.redis.get().await.map_err(rate_limiter_unavailable)?;

    deadpool_redis::redis::cmd("DEL")
        .arg(login_key(username, ip))
        .arg(login_ip_key(ip))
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

fn login_ip_key(ip: &str) -> String {
    format!("login-ip:{ip}")
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use axum::http::{HeaderMap, HeaderValue};

    use super::*;

    fn xff(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_str(value).unwrap());
        headers
    }

    fn connect_info(ip: [u8; 4]) -> ConnectInfo<SocketAddr> {
        ConnectInfo(SocketAddr::new(IpAddr::V4(Ipv4Addr::from(ip)), 12345))
    }

    fn client_ip_string(
        headers: &HeaderMap,
        connect_info: Option<&ConnectInfo<SocketAddr>>,
    ) -> String {
        client_ip(headers, connect_info)
            .map(|address| address.to_string())
            .unwrap_or_else(|| "unknown".to_string())
    }

    #[test]
    fn client_ip_uses_the_last_xff_hop() {
        let headers = xff("198.51.100.10, 203.0.113.7");
        assert_eq!(
            client_ip(&headers, None),
            Some("203.0.113.7".parse().unwrap())
        );
        assert_eq!(client_ip_string(&headers, None), "203.0.113.7");
    }

    #[test]
    fn client_ip_skips_trailing_empty_hops() {
        let headers = xff("198.51.100.10, 203.0.113.7, ");
        assert_eq!(
            client_ip(&headers, None),
            Some("203.0.113.7".parse().unwrap())
        );
        assert_eq!(client_ip_string(&headers, None), "203.0.113.7");
    }

    #[test]
    fn client_ip_uses_the_last_xff_header_line() {
        let mut headers = xff("198.51.100.10");
        headers.append("x-forwarded-for", HeaderValue::from_static("203.0.113.7"));

        assert_eq!(
            client_ip(&headers, None),
            Some("203.0.113.7".parse().unwrap())
        );
        assert_eq!(client_ip_string(&headers, None), "203.0.113.7");
    }

    #[test]
    fn client_ip_shares_one_counter_across_forged_first_hops() {
        let connect_info = connect_info([192, 0, 2, 5]);
        let first = client_ip_string(&xff("1.2.3.4, 203.0.113.7"), Some(&connect_info));
        let second = client_ip_string(&xff("5.6.7.8, 203.0.113.7"), Some(&connect_info));

        assert_eq!(first, "203.0.113.7");
        assert_eq!(first, second);
        assert_eq!(login_key("alice", &first), login_key("alice", &second));
    }

    #[test]
    fn client_ip_falls_back_to_the_socket_without_a_valid_xff_hop() {
        let connect_info = connect_info([192, 0, 2, 5]);

        assert_eq!(
            client_ip_string(&HeaderMap::new(), Some(&connect_info)),
            "192.0.2.5"
        );
        assert_eq!(
            client_ip_string(&xff("not-an-ip, also-not-an-ip"), Some(&connect_info)),
            "192.0.2.5"
        );
    }

    #[test]
    fn client_ip_is_none_without_xff_or_socket() {
        assert_eq!(client_ip(&HeaderMap::new(), None), None);
        assert_eq!(client_ip_string(&HeaderMap::new(), None), "unknown");
    }

    /// A counter left without a TTL models a crash between `INCR` and
    /// `EXPIRE`. The next attempt must repair the expiry instead of leaving
    /// the login permanently blocked. Needs a reachable Redis:
    /// `REDIS_URL=redis://127.0.0.1:6379 cargo test -p api-server
    /// check_counter_repairs_missing_ttl -- --ignored`.
    #[tokio::test]
    #[ignore = "requires a reachable Redis instance"]
    async fn check_counter_repairs_missing_ttl() {
        let redis_url = std::env::var("REDIS_URL")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| crate::ApiConfig::for_test().redis_url);
        let state = crate::AppState::from_config(std::sync::Arc::new(
            crate::ApiConfig::for_test_with_redis(redis_url),
        ));

        let key = format!("rate-limit-test:{}", uuid::Uuid::new_v4());
        let mut connection = state.redis.get().await.expect("redis connection");

        // Seed a counter at the value 1 with no TTL, so the `count == 1`
        // branch cannot mask the missing expiry and only the `TTL < 0` repair
        // can set one.
        deadpool_redis::redis::cmd("SET")
            .arg(&key)
            .arg(1)
            .query_async::<()>(&mut connection)
            .await
            .expect("seed counter without ttl");

        let result = check_counter(&state, &key, 5).await;
        assert!(result.is_ok(), "an attempt under the limit must pass");

        let ttl: i64 = deadpool_redis::redis::cmd("TTL")
            .arg(&key)
            .query_async(&mut connection)
            .await
            .expect("read counter ttl");

        deadpool_redis::redis::cmd("DEL")
            .arg(&key)
            .query_async::<i64>(&mut connection)
            .await
            .expect("clean up counter");

        let window = i64::try_from(state.config.login_window_secs).expect("window fits i64");
        assert!(
            (1..=window).contains(&ttl),
            "expected a repaired ttl within 1..={window}, got {ttl}"
        );
    }
}
