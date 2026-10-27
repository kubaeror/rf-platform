use axum::http::HeaderMap;
use axum::http::header::COOKIE;

pub const SESSION_COOKIE: &str = "rf_session";
pub const CSRF_COOKIE: &str = "rf_csrf";

const SECONDS_PER_DAY: i64 = 86_400;

pub fn session_cookie(token: &str, secure: bool, ttl_days: i64) -> String {
    cookie(
        SESSION_COOKIE,
        token,
        secure,
        Some(ttl_days * SECONDS_PER_DAY),
        true,
    )
}

pub fn csrf_cookie(token: &str, secure: bool, ttl_days: i64) -> String {
    cookie(
        CSRF_COOKIE,
        token,
        secure,
        Some(ttl_days * SECONDS_PER_DAY),
        false,
    )
}

pub fn clear_cookie(name: &str, secure: bool) -> String {
    cookie(name, "", secure, Some(0), false)
}

pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(COOKIE)?.to_str().ok()?;

    raw.split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.to_string())
}

fn cookie(name: &str, value: &str, secure: bool, max_age: Option<i64>, http_only: bool) -> String {
    let mut cookie = format!("{name}={value}; Path=/; SameSite=Lax");

    if let Some(max_age) = max_age {
        cookie.push_str(&format!("; Max-Age={max_age}"));
    }
    if http_only {
        cookie.push_str("; HttpOnly");
    }
    if secure {
        cookie.push_str("; Secure");
    }

    cookie
}
