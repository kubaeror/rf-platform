//! Shared helpers for the DB-backed API tests.
//!
//! The tests use `#[sqlx::test]` for an isolated database per test and the
//! local Redis instance for rate limiting. Every test uses a distinct
//! username/IP pair so Redis keys from a previous run cannot leak into it;
//! `clear_rate_limit` also removes a key explicitly before a test logs in.

#![allow(dead_code)]

pub mod amateur;
pub mod broadcast;
pub mod bts;
pub mod cell_sites;
pub mod infra;
pub mod maritime;
pub mod mvt;
pub mod network;
pub mod network_bandwidth;
pub mod network_consent;
pub mod network_coverage;
pub mod network_curation;
pub mod network_facility_context;
pub mod network_graph;
pub mod network_history;
pub mod network_outages;
pub mod network_routes;
pub mod network_routing;

use std::collections::BTreeMap;

use axum::Router;
use axum::body::Body;
use axum::http::header::{CONTENT_TYPE, COOKIE};
use axum::http::{HeaderMap, Method, Request};
use axum::response::Response;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use api_server::{ApiConfig, AppState, CSRF_COOKIE, Role, SESSION_COOKIE, hash_password};

pub const JSON_CONTENT_TYPE: &str = "application/json";

/// A minimal cookie jar that understands `Set-Cookie` and `Max-Age=0`.
#[derive(Default, Clone)]
pub struct CookieJar {
    cookies: BTreeMap<String, String>,
}

impl CookieJar {
    pub fn absorb(&mut self, headers: &HeaderMap) {
        for value in headers.get_all(axum::http::header::SET_COOKIE) {
            let Ok(raw) = value.to_str() else {
                continue;
            };
            let mut parts = raw.split(';');
            let Some((name, value)) = parts.next().and_then(|pair| pair.trim().split_once('='))
            else {
                continue;
            };
            let expired = parts.any(|attribute| {
                attribute
                    .trim()
                    .split_once('=')
                    .is_some_and(|(key, value)| key.eq_ignore_ascii_case("max-age") && value == "0")
            });

            if expired || value.is_empty() {
                self.cookies.remove(name);
            } else {
                self.cookies.insert(name.to_string(), value.to_string());
            }
        }
    }

    pub fn cookie_header(&self) -> Option<String> {
        if self.cookies.is_empty() {
            return None;
        }

        Some(
            self.cookies
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect::<Vec<_>>()
                .join("; "),
        )
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.cookies.get(name).map(String::as_str)
    }

    pub fn session(&self) -> Option<&str> {
        self.get(SESSION_COOKIE)
    }

    pub fn csrf(&self) -> Option<&str> {
        self.get(CSRF_COOKIE)
    }
}

pub fn state(pool: PgPool) -> AppState {
    let state = AppState::for_test_with_db(pool);

    // The DB tests must use the Redis instance selected by REDIS_URL, with the
    // local default as the documented fallback. Assert it here so a test run
    // cannot silently use the wrong Redis.
    let expected_redis_url = std::env::var("REDIS_URL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| ApiConfig::for_test().redis_url);
    assert_eq!(
        state.config.redis_url, expected_redis_url,
        "test state must honor REDIS_URL"
    );

    state
}

pub async fn send(app: &Router, request: Request<Body>) -> Response {
    app.clone().oneshot(request).await.expect("oneshot request")
}

pub fn request(
    method: Method,
    uri: &str,
    ip: &str,
    jar: &CookieJar,
    with_csrf: bool,
    body: Option<Value>,
) -> Request<Body> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("x-forwarded-for", ip);

    if let Some(cookies) = jar.cookie_header() {
        builder = builder.header(COOKIE, cookies);
    }

    if with_csrf && let Some(csrf) = jar.csrf() {
        builder = builder.header("x-csrf-token", csrf);
    }

    match body {
        Some(body) => builder
            .header(CONTENT_TYPE, JSON_CONTENT_TYPE)
            .body(Body::from(body.to_string()))
            .expect("json request"),
        None => builder.body(Body::empty()).expect("empty request"),
    }
}

pub async fn body_json(response: Response) -> Value {
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("collect body")
        .to_bytes();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

pub async fn body_text(response: Response) -> String {
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("collect body")
        .to_bytes();
    String::from_utf8_lossy(&bytes).to_string()
}

pub async fn body_bytes(response: Response) -> Vec<u8> {
    response
        .into_body()
        .collect()
        .await
        .expect("collect body")
        .to_bytes()
        .to_vec()
}

pub async fn seed_user(
    pool: &PgPool,
    username: &str,
    password: &str,
    role: Role,
    is_active: bool,
) -> Uuid {
    let password_hash = hash_password(password).expect("hash password");

    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO users (username, password_hash, role, is_active)
         VALUES ($1, $2, $3, $4)
         RETURNING id",
    )
    .bind(username)
    .bind(password_hash)
    .bind(role.as_str())
    .bind(is_active)
    .fetch_one(pool)
    .await
    .expect("insert user")
}

/// Delete both the per-username `login:{username}:{ip}` counter and the
/// per-IP `login-ip:{ip}` counter, leaving the caller with a clean
/// rate-limit state.
pub async fn clear_rate_limit(state: &AppState, username: &str, ip: &str) {
    let mut connection = state.redis.get().await.expect("redis connection");
    deadpool_redis::redis::cmd("DEL")
        .arg(format!("login:{username}:{ip}"))
        .arg(format!("login-ip:{ip}"))
        .query_async::<i64>(&mut connection)
        .await
        .expect("delete rate-limit keys");
}

pub async fn login(
    app: &Router,
    jar: &mut CookieJar,
    ip: &str,
    username: &str,
    password: &str,
) -> Response {
    let response = send(
        app,
        request(
            Method::POST,
            "/api/v1/auth/login",
            ip,
            jar,
            false,
            Some(json!({"username": username, "password": password})),
        ),
    )
    .await;

    jar.absorb(response.headers());
    response
}

pub async fn login_ok(
    state: &AppState,
    app: &Router,
    jar: &mut CookieJar,
    ip: &str,
    username: &str,
    password: &str,
) -> Response {
    clear_rate_limit(state, username, ip).await;
    login(app, jar, ip, username, password).await
}

pub async fn login_as_admin(
    pool: &PgPool,
    state: &AppState,
    app: &Router,
    ip: &str,
    username: &str,
    password: &str,
) -> (CookieJar, Uuid) {
    let id = seed_user(pool, username, password, Role::Admin, true).await;
    let mut jar = CookieJar::default();
    let response = login_ok(state, app, &mut jar, ip, username, password).await;
    assert_eq!(
        response.status(),
        axum::http::StatusCode::OK,
        "admin login failed: {}",
        body_text(response).await
    );

    (jar, id)
}

pub fn assert_no_password_hash(body: &Value) {
    let raw = body.to_string();
    assert!(
        !raw.contains("password_hash"),
        "response must not expose password_hash: {raw}"
    );
}
