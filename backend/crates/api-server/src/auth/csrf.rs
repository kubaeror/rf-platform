use axum::http::HeaderMap;

use crate::error::ApiError;

use super::cookie::{CSRF_COOKIE, cookie_value};
use super::session::new_token;

/// Request header that must echo the CSRF cookie value on state-changing requests.
pub const CSRF_HEADER: &str = "x-csrf-token";

pub fn new_csrf_token() -> String {
    new_token()
}

pub fn validate_csrf(headers: &HeaderMap) -> Result<(), ApiError> {
    let cookie_token = cookie_value(headers, CSRF_COOKIE);
    let header_token = headers
        .get(CSRF_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty());

    match (cookie_token, header_token) {
        (Some(cookie_token), Some(header_token))
            if constant_time_eq(cookie_token.as_bytes(), header_token.as_bytes()) =>
        {
            Ok(())
        }
        _ => Err(ApiError::forbidden("invalid csrf token")),
    }
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }

    let mut difference = 0u8;
    for (left, right) in left.iter().zip(right) {
        difference |= left ^ right;
    }

    difference == 0
}
