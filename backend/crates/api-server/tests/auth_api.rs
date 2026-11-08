//! Session authentication endpoint and middleware tests.
//!
//! Run with a local Postgres and Redis:
//! `DATABASE_URL=... REDIS_URL=redis://127.0.0.1:6379 cargo test -p api-server --test auth_api -- --ignored`

mod common;

use axum::http::{Method, StatusCode, header};
use serde_json::json;
use sqlx::PgPool;

use api_server::{AppState, CSRF_COOKIE, Role, SESSION_COOKIE, app, hash_token, verify_password};

use common::{
    CookieJar, body_json, clear_rate_limit, login, login_ok, request, seed_user, send, state,
};

const IP_LOGIN: &str = "198.51.100.1";
const IP_WRONG_PASSWORD: &str = "198.51.100.2";
const IP_RATE_LIMIT: &str = "198.51.100.3";
const IP_RATE_LIMIT_CLEAR: &str = "198.51.100.4";
const IP_ME: &str = "198.51.100.5";
const IP_LOGOUT: &str = "198.51.100.6";
const IP_CHANGE_PASSWORD: &str = "198.51.100.7";
const IP_CHANGE_PASSWORD_REVOKE: &str = "198.51.100.8";
const IP_CHANGE_PASSWORD_WRONG: &str = "198.51.100.10";
const IP_CHANGE_PASSWORD_UNCHANGED: &str = "198.51.100.14";
const IP_CHANGE_PASSWORD_POLICY: &str = "198.51.100.15";
const IP_CHANGE_PASSWORD_SELF: &str = "198.51.100.16";
const IP_EXPIRED: &str = "198.51.100.9";
const IP_UNKNOWN_USER: &str = "198.51.100.11";
const IP_INACTIVE_USER: &str = "198.51.100.12";
const IP_RATE_LIMIT_IP_ONLY: &str = "198.51.100.13";

#[test]
fn role_round_trips_between_string_and_enum() {
    assert_eq!(Role::Admin.as_str(), "admin");
    assert_eq!(Role::User.as_str(), "user");
    assert_eq!(Role::from_str("admin"), Some(Role::Admin));
    assert_eq!(Role::from_str("user"), Some(Role::User));
    assert_eq!(Role::from_str("ADMIN"), None);
    assert_eq!(Role::from_str(""), None);
    assert_eq!(Role::from_str("moderator"), None);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn login_with_valid_credentials_sets_cookies_and_returns_user(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let user_id = seed_user(&state.db, "alice", "correct horse", Role::User, true).await;
    clear_rate_limit(&state, "alice", IP_LOGIN).await;

    let mut jar = CookieJar::default();
    let response = login(&app, &mut jar, IP_LOGIN, "alice", "correct horse").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        body_json(response).await,
        json!({"user": {"username": "alice", "role": "user"}})
    );
    assert!(jar.get(SESSION_COOKIE).is_some(), "session cookie missing");
    assert!(jar.get(CSRF_COOKIE).is_some(), "csrf cookie missing");

    let session_hash = hash_token(jar.session().expect("session token"));
    let stored_hash: String =
        sqlx::query_scalar("SELECT token_hash FROM sessions WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&state.db)
            .await
            .expect("session row");
    assert_eq!(stored_hash, session_hash);
    assert_ne!(
        jar.session().unwrap(),
        stored_hash,
        "the raw token must not be stored"
    );

    let last_login: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT last_login_at FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_one(&state.db)
            .await
            .expect("user row");
    assert!(last_login.is_some(), "last_login_at must be updated");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn login_with_wrong_password_returns_401_without_session_cookie(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    seed_user(&state.db, "alice", "correct horse", Role::User, true).await;
    clear_rate_limit(&state, "alice", IP_WRONG_PASSWORD).await;

    let mut jar = CookieJar::default();
    let response = login(&app, &mut jar, IP_WRONG_PASSWORD, "alice", "wrong").await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(jar.get(SESSION_COOKIE).is_none());
    assert!(jar.get(CSRF_COOKIE).is_none());
    assert_eq!(
        response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .count(),
        0
    );
    assert_eq!(body_json(response).await["error"]["code"], "unauthorized");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn unknown_username_returns_generic_401_without_session(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    clear_rate_limit(&state, "nobody", IP_UNKNOWN_USER).await;

    let mut jar = CookieJar::default();
    let response = login(&app, &mut jar, IP_UNKNOWN_USER, "nobody", "whatever").await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(jar.get(SESSION_COOKIE).is_none());
    assert!(jar.get(CSRF_COOKIE).is_none());
    assert_eq!(
        body_json(response).await,
        json!({
            "error": {
                "code": "unauthorized",
                "message": "invalid username or password"
            }
        }),
        "an unknown username must not reveal that the account is missing"
    );

    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&state.db)
        .await
        .expect("count sessions");
    assert_eq!(
        sessions, 0,
        "an unknown username must not create a session row"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn inactive_user_with_correct_password_returns_generic_401_without_session(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let user_id = seed_user(&state.db, "mallory", "correct horse", Role::User, false).await;
    clear_rate_limit(&state, "mallory", IP_INACTIVE_USER).await;

    let mut jar = CookieJar::default();
    let response = login(&app, &mut jar, IP_INACTIVE_USER, "mallory", "correct horse").await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(jar.get(SESSION_COOKIE).is_none());
    assert!(jar.get(CSRF_COOKIE).is_none());
    assert_eq!(
        body_json(response).await,
        json!({
            "error": {
                "code": "unauthorized",
                "message": "invalid username or password"
            }
        }),
        "an inactive account must not reveal that it exists"
    );

    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&state.db)
        .await
        .expect("count sessions");
    assert_eq!(sessions, 0, "an inactive account must not create a session");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn login_rate_limit_blocks_after_five_failures(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    seed_user(&state.db, "bob", "correct horse", Role::User, true).await;
    clear_rate_limit(&state, "bob", IP_RATE_LIMIT).await;

    for attempt in 1..=5 {
        let mut jar = CookieJar::default();
        let response = login(&app, &mut jar, IP_RATE_LIMIT, "bob", "wrong").await;
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "attempt {attempt} should be a normal credential failure"
        );
    }

    let mut jar = CookieJar::default();
    let response = login(&app, &mut jar, IP_RATE_LIMIT, "bob", "correct horse").await;
    assert_eq!(
        response.status(),
        StatusCode::TOO_MANY_REQUESTS,
        "the sixth attempt must be rate limited even with the right password"
    );
    assert_eq!(
        body_json(response).await["error"]["code"],
        "too_many_requests"
    );
    assert!(jar.get(SESSION_COOKIE).is_none());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn successful_login_clears_failed_attempt_counter(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    seed_user(&state.db, "carol", "correct horse", Role::User, true).await;
    clear_rate_limit(&state, "carol", IP_RATE_LIMIT_CLEAR).await;

    for _ in 0..4 {
        let mut jar = CookieJar::default();
        let response = login(&app, &mut jar, IP_RATE_LIMIT_CLEAR, "carol", "wrong").await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    let mut jar = CookieJar::default();
    let response = login(
        &app,
        &mut jar,
        IP_RATE_LIMIT_CLEAR,
        "carol",
        "correct horse",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    // If the successful login had not cleared the counter, this failure would
    // be the sixth attempt and would be answered with 429.
    let mut jar = CookieJar::default();
    let response = login(&app, &mut jar, IP_RATE_LIMIT_CLEAR, "carol", "wrong").await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn login_rate_limit_caps_random_usernames_per_ip(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    // A run-unique prefix keeps failed attempts from a previous run out of this
    // test even if that run panicked before its cleanup could run.
    let prefix = format!("ghost-{}", uuid::Uuid::new_v4());
    // The IP key is shared by every username; remove any counter left behind by
    // an earlier run before the first attempt.
    clear_rate_limit(&state, &format!("{prefix}-1"), IP_RATE_LIMIT_IP_ONLY).await;

    for attempt in 1..=30 {
        let username = format!("{prefix}-{attempt}");
        let mut jar = CookieJar::default();
        let response = login(&app, &mut jar, IP_RATE_LIMIT_IP_ONLY, &username, "wrong").await;
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "attempt {attempt} should be a normal credential failure"
        );
    }

    // Rotating the username must not reset the per-IP cap, and the rejected
    // attempt must not perform another password verification.
    let mut jar = CookieJar::default();
    let response = login(
        &app,
        &mut jar,
        IP_RATE_LIMIT_IP_ONLY,
        &format!("{prefix}-31"),
        "wrong",
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::TOO_MANY_REQUESTS,
        "the 31st attempt from one IP must be rate limited"
    );
    assert_eq!(
        body_json(response).await["error"]["code"],
        "too_many_requests"
    );
    assert!(jar.get(SESSION_COOKIE).is_none());

    cleanup_rate_limit_keys(&state, &prefix, IP_RATE_LIMIT_IP_ONLY).await;
}

/// Delete every Redis key created by the per-IP cap test and assert that the
/// IP-only counter is gone. A failed assertion above skips this cleanup, but
/// the run-unique prefix still prevents a rerun from inheriting its counters.
async fn cleanup_rate_limit_keys(state: &AppState, prefix: &str, ip: &str) {
    let mut connection = state.redis.get().await.expect("redis connection");
    let mut delete = deadpool_redis::redis::cmd("DEL");
    for attempt in 1..=31 {
        delete.arg(format!("login:{prefix}-{attempt}:{ip}"));
    }
    delete
        .arg(format!("login-ip:{ip}"))
        .query_async::<i64>(&mut connection)
        .await
        .expect("delete rate-limit keys");

    let exists: i64 = deadpool_redis::redis::cmd("EXISTS")
        .arg(format!("login-ip:{ip}"))
        .query_async(&mut connection)
        .await
        .expect("check IP rate-limit key");
    assert_eq!(
        exists, 0,
        "the per-IP rate-limit key must be deleted after the test"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn me_requires_session_and_returns_current_user(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let user_id = seed_user(&state.db, "dave", "correct horse", Role::User, true).await;
    let mut jar = CookieJar::default();
    let response = login_ok(&state, &app, &mut jar, IP_ME, "dave", "correct horse").await;
    assert_eq!(response.status(), StatusCode::OK);

    let anonymous = send(
        &app,
        request(
            Method::GET,
            "/api/v1/auth/me",
            IP_ME,
            &CookieJar::default(),
            false,
            None,
        ),
    )
    .await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

    let response = send(
        &app,
        request(Method::GET, "/api/v1/auth/me", IP_ME, &jar, false, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["user"]["id"], user_id.to_string());
    assert_eq!(body["user"]["username"], "dave");
    assert_eq!(body["user"]["role"], "user");
    assert!(body["user"].get("password_hash").is_none());
    assert!(!body.to_string().contains("password_hash"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn logout_deletes_session_clears_cookies_and_invalidates_old_cookie(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let user_id = seed_user(&state.db, "erin", "correct horse", Role::User, true).await;
    let mut jar = CookieJar::default();
    let response = login_ok(&state, &app, &mut jar, IP_LOGOUT, "erin", "correct horse").await;
    assert_eq!(response.status(), StatusCode::OK);

    let old_jar = jar.clone();
    let response = send(
        &app,
        request(
            Method::POST,
            "/api/v1/auth/logout",
            IP_LOGOUT,
            &jar,
            true,
            None,
        ),
    )
    .await;

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    jar.absorb(response.headers());
    assert!(
        jar.get(SESSION_COOKIE).is_none(),
        "session cookie not cleared"
    );
    assert!(jar.get(CSRF_COOKIE).is_none(), "csrf cookie not cleared");

    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&state.db)
        .await
        .expect("count sessions");
    assert_eq!(sessions, 0);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/auth/me",
            IP_LOGOUT,
            &old_jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn wrong_current_password_does_not_trigger_unauthorized(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    seed_user(&state.db, "ivan", "old password", Role::User, true).await;
    let mut jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut jar,
        IP_CHANGE_PASSWORD_WRONG,
        "ivan",
        "old password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    // A missing session must still be an authentication failure.
    let anonymous = CookieJar::default();
    let response = send(
        &app,
        request(
            Method::POST,
            "/api/v1/auth/change-password",
            IP_CHANGE_PASSWORD_WRONG,
            &anonymous,
            false,
            Some(json!({"current_password": "old password", "new_password": "new password"})),
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::UNAUTHORIZED,
        "change-password without a session must still be unauthorized"
    );

    let response = send(
        &app,
        request(
            Method::POST,
            "/api/v1/auth/change-password",
            IP_CHANGE_PASSWORD_WRONG,
            &jar,
            true,
            Some(json!({"current_password": "not the password", "new_password": "new password"})),
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "a wrong current password is a validation error, not an authentication failure"
    );
    assert_eq!(body_json(response).await["error"]["code"], "unprocessable");

    // The rejected attempt must not revoke the session cookie.
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/auth/me",
            IP_CHANGE_PASSWORD_WRONG,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "a wrong current password must not log the user out"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn wrong_current_password_leaves_stored_hash_unchanged(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let user_id = seed_user(&state.db, "henry", "old password", Role::User, true).await;
    let mut jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut jar,
        IP_CHANGE_PASSWORD_UNCHANGED,
        "henry",
        "old password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let hash_before: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(&state.db)
        .await
        .expect("user hash before");

    let response = send(
        &app,
        request(
            Method::POST,
            "/api/v1/auth/change-password",
            IP_CHANGE_PASSWORD_UNCHANGED,
            &jar,
            true,
            Some(json!({"current_password": "not the password", "new_password": "new password"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let hash_after: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(&state.db)
        .await
        .expect("user hash after");

    assert_eq!(
        hash_after, hash_before,
        "a rejected current password must not rewrite the stored hash"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn change_password_enforces_password_policy(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    seed_user(&state.db, "judy", "old password", Role::User, true).await;
    let mut jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut jar,
        IP_CHANGE_PASSWORD_POLICY,
        "judy",
        "old password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let change = |current: &str, new: &str| {
        request(
            Method::POST,
            "/api/v1/auth/change-password",
            IP_CHANGE_PASSWORD_POLICY,
            &jar,
            true,
            Some(json!({"current_password": current, "new_password": new})),
        )
    };

    let response = send(&app, change("old password", "elevenchars")).await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "an 11-character password must be rejected"
    );
    assert_eq!(
        body_json(response).await["error"]["message"],
        "password must be 12 to 128 characters"
    );

    // The rejected attempt must not change the password.
    clear_rate_limit(&state, "judy", IP_CHANGE_PASSWORD_POLICY).await;
    let mut unchanged = CookieJar::default();
    let response = login(
        &app,
        &mut unchanged,
        IP_CHANGE_PASSWORD_POLICY,
        "judy",
        "old password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(&app, change("old password", "new password")).await;
    assert_eq!(
        response.status(),
        StatusCode::NO_CONTENT,
        "a 12-character password must be accepted"
    );

    clear_rate_limit(&state, "judy", IP_CHANGE_PASSWORD_POLICY).await;
    let mut fresh = CookieJar::default();
    let response = login(
        &app,
        &mut fresh,
        IP_CHANGE_PASSWORD_POLICY,
        "judy",
        "new password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn self_change_password_rejects_the_users_own_username(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let username = "judyjudyjudy";
    seed_user(&state.db, username, "old password", Role::User, true).await;
    let mut jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut jar,
        IP_CHANGE_PASSWORD_SELF,
        username,
        "old password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &app,
        request(
            Method::POST,
            "/api/v1/auth/change-password",
            IP_CHANGE_PASSWORD_SELF,
            &jar,
            true,
            Some(json!({"current_password": "old password", "new_password": username})),
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "a self-service change must reject a new password equal to the username"
    );
    assert_eq!(
        body_json(response).await["error"]["message"],
        "password must not equal the username"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn change_password_requires_csrf_rejects_wrong_current_and_updates_hash(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let user_id = seed_user(&state.db, "frank", "old password", Role::User, true).await;
    let mut jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut jar,
        IP_CHANGE_PASSWORD,
        "frank",
        "old password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let change = |current: &str, new: &str, with_csrf: bool| {
        request(
            Method::POST,
            "/api/v1/auth/change-password",
            IP_CHANGE_PASSWORD,
            &jar,
            with_csrf,
            Some(json!({"current_password": current, "new_password": new})),
        )
    };

    let response = send(&app, change("old password", "new password", false)).await;
    assert_eq!(
        response.status(),
        StatusCode::FORBIDDEN,
        "change-password without the CSRF header must fail"
    );

    let response = send(&app, change("not the password", "new password", true)).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let response = send(&app, change("old password", "new password", true)).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let stored_hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(&state.db)
        .await
        .expect("user hash");
    assert!(verify_password(&stored_hash, "new password"));
    assert!(!verify_password(&stored_hash, "old password"));

    clear_rate_limit(&state, "frank", IP_CHANGE_PASSWORD).await;
    let mut old_jar = CookieJar::default();
    let response = login(
        &app,
        &mut old_jar,
        IP_CHANGE_PASSWORD,
        "frank",
        "old password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let mut new_jar = CookieJar::default();
    let response = login(
        &app,
        &mut new_jar,
        IP_CHANGE_PASSWORD,
        "frank",
        "new password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn change_password_revokes_other_sessions_but_keeps_current(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    seed_user(&state.db, "grace", "old password", Role::User, true).await;

    let mut current = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut current,
        IP_CHANGE_PASSWORD_REVOKE,
        "grace",
        "old password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let mut other = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut other,
        IP_CHANGE_PASSWORD_REVOKE,
        "grace",
        "old password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_ne!(current.session(), other.session());

    let response = send(
        &app,
        request(
            Method::POST,
            "/api/v1/auth/change-password",
            IP_CHANGE_PASSWORD_REVOKE,
            &current,
            true,
            Some(json!({"current_password": "old password", "new_password": "new password"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/auth/me",
            IP_CHANGE_PASSWORD_REVOKE,
            &other,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/auth/me",
            IP_CHANGE_PASSWORD_REVOKE,
            &current,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn require_auth_rejects_expired_and_inactive_sessions(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let user_id = seed_user(&state.db, "heidi", "correct horse", Role::User, true).await;
    let mut jar = CookieJar::default();
    let response = login_ok(&state, &app, &mut jar, IP_EXPIRED, "heidi", "correct horse").await;
    assert_eq!(response.status(), StatusCode::OK);

    let session_hash = hash_token(jar.session().expect("session token"));
    sqlx::query(
        "UPDATE sessions SET expires_at = now() - interval '1 minute' WHERE token_hash = $1",
    )
    .bind(&session_hash)
    .execute(&state.db)
    .await
    .expect("expire session");

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/auth/me",
            IP_EXPIRED,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::UNAUTHORIZED,
        "an expired session must be rejected"
    );

    sqlx::query("UPDATE sessions SET expires_at = now() + interval '1 hour' WHERE token_hash = $1")
        .bind(&session_hash)
        .execute(&state.db)
        .await
        .expect("unexpire session");
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(user_id)
        .execute(&state.db)
        .await
        .expect("deactivate user");

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/auth/me",
            IP_EXPIRED,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::UNAUTHORIZED,
        "a session for an inactive user must be rejected"
    );
}
