use axum::http::header::{COOKIE, HeaderMap, HeaderValue};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use http_body_util::BodyExt;
use serde_json::{Value, json};

use api_server::{
    ApiConfig, ApiError, CSRF_COOKIE, SESSION_COOKIE, clear_cookie, cookie_value, csrf_cookie,
    hash_password, hash_token, new_csrf_token, new_token, session_cookie, validate_csrf,
    verify_password,
};

fn is_lowercase_hex_64(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn csrf_headers(cookie: Option<&str>, token: Option<&str>) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if let Some(cookie) = cookie {
        headers.insert(COOKIE, HeaderValue::from_str(cookie).unwrap());
    }
    if let Some(token) = token {
        headers.insert("x-csrf-token", HeaderValue::from_str(token).unwrap());
    }
    headers
}

async fn body_json(response: axum::response::Response) -> Value {
    let body = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&body).unwrap()
}

#[test]
fn test_config_matches_documented_defaults() {
    let config = ApiConfig::for_test();
    assert_eq!(config.bind, "0.0.0.0:8080".parse().unwrap());
    assert!(!config.cookie_secure);
    assert_eq!(config.session_ttl_days, 30);
    assert_eq!(config.login_max_attempts, 5);
    assert_eq!(config.login_window_secs, 900);
    assert!(config.database_url.starts_with("postgres://"));
    assert!(config.redis_url.starts_with("redis://"));
}

#[test]
fn test_config_with_redis_uses_supplied_url() {
    let config = ApiConfig::for_test_with_redis("redis://127.0.0.1:6390");
    assert_eq!(config.redis_url, "redis://127.0.0.1:6390");
    assert_eq!(config.database_url, ApiConfig::for_test().database_url);
    assert_eq!(config.login_max_attempts, 5);
}

#[test]
fn password_hash_round_trips_and_rejects_wrong_password() {
    let hash = hash_password("secret").expect("hash password");
    assert_ne!(hash, "secret");
    assert!(verify_password(&hash, "secret"));
    assert!(!verify_password(&hash, "wrong"));
    assert!(!verify_password("not-a-valid-hash", "secret"));
}

#[test]
fn tokens_are_64_lowercase_hex_chars() {
    let token = new_token();
    assert!(
        is_lowercase_hex_64(&token),
        "new_token() returned {token:?}"
    );

    let hash = hash_token("abc");
    assert!(is_lowercase_hex_64(&hash), "hash_token() returned {hash:?}");
    assert_eq!(hash, hash_token("abc"), "hash_token must be stable");
    assert_eq!(
        hash, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        "hash_token must be SHA-256 hex"
    );
}

#[test]
fn session_cookie_has_expected_attributes() {
    let cookie = session_cookie("abc", true, 30);
    assert!(cookie.contains("rf_session=abc"), "{cookie}");
    assert!(cookie.contains("HttpOnly"), "{cookie}");
    assert!(cookie.contains("SameSite=Lax"), "{cookie}");
    assert!(cookie.contains("Path=/"), "{cookie}");
    assert!(cookie.contains("Max-Age=2592000"), "{cookie}");
    assert!(cookie.contains("Secure"), "{cookie}");
}

#[test]
fn csrf_cookie_is_readable_by_javascript() {
    let cookie = csrf_cookie("abc", false, 30);
    assert!(cookie.contains("rf_csrf=abc"), "{cookie}");
    assert!(!cookie.contains("HttpOnly"), "{cookie}");
    assert!(cookie.contains("SameSite=Lax"), "{cookie}");
    assert!(cookie.contains("Path=/"), "{cookie}");
    assert!(cookie.contains("Max-Age=2592000"), "{cookie}");
    assert!(!cookie.contains("Secure"), "{cookie}");
}

#[test]
fn clear_cookie_expires_immediately() {
    let cookie = clear_cookie(SESSION_COOKIE, true);
    assert!(cookie.contains("rf_session="), "{cookie}");
    assert!(cookie.contains("Max-Age=0"), "{cookie}");
    assert!(cookie.contains("Secure"), "{cookie}");
}

#[test]
fn cookie_value_finds_named_cookie() {
    let mut headers = HeaderMap::new();
    headers.insert(
        COOKIE,
        HeaderValue::from_static("a=1; rf_csrf=abc; rf_session=def"),
    );

    assert_eq!(cookie_value(&headers, CSRF_COOKIE).as_deref(), Some("abc"));
    assert_eq!(
        cookie_value(&headers, SESSION_COOKIE).as_deref(),
        Some("def")
    );
    assert_eq!(cookie_value(&headers, "missing"), None);

    let empty = HeaderMap::new();
    assert_eq!(cookie_value(&empty, CSRF_COOKIE), None);
}

#[test]
fn new_csrf_token_is_lowercase_hex() {
    let token = new_csrf_token();
    assert!(
        is_lowercase_hex_64(&token),
        "new_csrf_token() returned {token:?}"
    );
    assert_ne!(token, new_csrf_token());
}

#[test]
fn validate_csrf_accepts_matching_cookie_and_header() {
    let headers = csrf_headers(Some("rf_csrf=abc"), Some("abc"));
    assert!(validate_csrf(&headers).is_ok());
}

#[tokio::test]
async fn validate_csrf_rejects_missing_or_mismatched_tokens() {
    let cases = [
        ("missing cookie", None, Some("abc")),
        ("missing header", Some("rf_csrf=abc"), None),
        ("mismatched", Some("rf_csrf=abc"), Some("abd")),
        ("empty header", Some("rf_csrf=abc"), Some("")),
        ("prefix only", Some("rf_csrf=abc"), Some("ab")),
    ];

    for (label, cookie, token) in cases {
        let headers = csrf_headers(cookie, token);
        let error = validate_csrf(&headers).expect_err(label);
        let response = error.into_response();
        assert_eq!(
            response.status(),
            StatusCode::FORBIDDEN,
            "{label}: expected 403"
        );
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "forbidden", "{label}");
    }
}

#[tokio::test]
async fn unauthorized_error_renders_json_body() {
    let response = ApiError::unauthorized("x").into_response();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/json"
    );
    assert_eq!(
        body_json(response).await,
        json!({"error": {"code": "unauthorized", "message": "x"}})
    );
}

#[tokio::test]
async fn error_constructors_map_to_status_and_code() {
    let cases = [
        (
            ApiError::bad_request("m"),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            ApiError::unauthorized("m"),
            StatusCode::UNAUTHORIZED,
            "unauthorized",
        ),
        (ApiError::forbidden("m"), StatusCode::FORBIDDEN, "forbidden"),
        (ApiError::not_found("m"), StatusCode::NOT_FOUND, "not_found"),
        (ApiError::conflict("m"), StatusCode::CONFLICT, "conflict"),
        (
            ApiError::unprocessable("m"),
            StatusCode::UNPROCESSABLE_ENTITY,
            "unprocessable",
        ),
        (
            ApiError::internal("m"),
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
        ),
    ];

    for (error, status, code) in cases {
        let response = error.into_response();
        assert_eq!(response.status(), status, "expected {code}");
        assert_eq!(
            body_json(response).await,
            json!({"error": {"code": code, "message": "m"}})
        );
    }
}
