//! Admin user-management endpoint tests.
//!
//! Run with a local Postgres and Redis:
//! `DATABASE_URL=... REDIS_URL=redis://127.0.0.1:6379 cargo test -p api-server --test admin_users -- --ignored`

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use api_server::{Role, app};

use common::{
    CookieJar, body_json, clear_rate_limit, login, login_as_admin, login_ok, request, seed_user,
    send, state,
};

const IP_ADMIN_LIST: &str = "203.0.113.10";
const IP_ADMIN_CREATE: &str = "203.0.113.11";
const IP_NON_ADMIN: &str = "203.0.113.12";
const IP_ADMIN_PATCH: &str = "203.0.113.13";
const IP_ADMIN_SELF: &str = "203.0.113.14";
const IP_ADMIN_RESET: &str = "203.0.113.15";
const IP_ADMIN_UNAUTH: &str = "203.0.113.16";
const IP_ADMIN_REVOKE: &str = "203.0.113.17";
const IP_ADMIN_POLICY_CREATE: &str = "203.0.113.18";
const IP_ADMIN_POLICY_RESET: &str = "203.0.113.19";

fn user_names(body: &Value) -> Vec<String> {
    body["users"]
        .as_array()
        .expect("users array")
        .iter()
        .map(|user| user["username"].as_str().expect("username").to_string())
        .collect()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_lists_users_with_pagination_search_and_no_password_hash(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN_LIST,
        "root",
        "root password",
    )
    .await;
    seed_user(&state.db, "alice", "password", Role::User, true).await;
    seed_user(&state.db, "alicia", "password", Role::User, true).await;
    seed_user(&state.db, "bob", "password", Role::User, false).await;

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/users?limit=2&offset=0",
            IP_ADMIN_LIST,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 4);
    let names = user_names(&body);
    assert_eq!(names.len(), 2, "limit must be applied: {names:?}");
    assert_eq!(
        names,
        vec!["alice", "alicia"],
        "users must be ordered by username"
    );
    assert!(body["users"][0].get("password_hash").is_none());
    assert!(body["users"][0].get("id").is_some());
    assert!(body["users"][0].get("role").is_some());
    assert!(body["users"][0].get("is_active").is_some());
    assert!(body["users"][0].get("last_login_at").is_some());
    assert!(body["users"][0].get("created_at").is_some());
    assert!(!body.to_string().contains("password_hash"));
    assert!(!body.to_string().contains("$argon2"));

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/users?q=ali",
            IP_ADMIN_LIST,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 2);
    assert_eq!(user_names(&body), vec!["alice", "alicia"]);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/users?limit=2&offset=2",
            IP_ADMIN_LIST,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 4);
    assert_eq!(user_names(&body), vec!["bob", "root"]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_create_user_returns_summary_and_duplicate_username_conflicts(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN_CREATE,
        "root",
        "root password",
    )
    .await;

    let response = send(
        &app,
        request(
            Method::POST,
            "/api/v1/admin/users",
            IP_ADMIN_CREATE,
            &jar,
            true,
            Some(json!({"username": "bob", "password": "bob password", "role": "user"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = body_json(response).await;
    assert_eq!(body["user"]["username"], "bob");
    assert_eq!(body["user"]["role"], "user");
    assert_eq!(body["user"]["is_active"], true);
    assert!(body["user"]["last_login_at"].is_null());
    assert!(!body.to_string().contains("password_hash"));
    assert!(!body.to_string().contains("$argon2"));

    clear_rate_limit(&state, "bob", IP_ADMIN_CREATE).await;
    let mut bob = CookieJar::default();
    let response = login(&app, &mut bob, IP_ADMIN_CREATE, "bob", "bob password").await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "created user must be able to log in"
    );

    let response = send(
        &app,
        request(
            Method::POST,
            "/api/v1/admin/users",
            IP_ADMIN_CREATE,
            &jar,
            true,
            Some(json!({"username": "bob", "password": "another password", "role": "user"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(body_json(response).await["error"]["code"], "conflict");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_create_user_enforces_password_policy(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN_POLICY_CREATE,
        "root",
        "root password",
    )
    .await;

    let response = send(
        &app,
        request(
            Method::POST,
            "/api/v1/admin/users",
            IP_ADMIN_POLICY_CREATE,
            &jar,
            true,
            Some(json!({"username": "shorty", "password": "elevenchars", "role": "user"})),
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "an 11-character password must be rejected"
    );
    assert_eq!(
        body_json(response).await["error"]["message"],
        "password must be 12 to 128 characters"
    );

    let response = send(
        &app,
        request(
            Method::POST,
            "/api/v1/admin/users",
            IP_ADMIN_POLICY_CREATE,
            &jar,
            true,
            Some(json!({"username": "twelve", "password": "twelve chars", "role": "user"})),
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::CREATED,
        "a 12-character password must be accepted"
    );

    clear_rate_limit(&state, "twelve", IP_ADMIN_POLICY_CREATE).await;
    let mut created = CookieJar::default();
    let response = login(
        &app,
        &mut created,
        IP_ADMIN_POLICY_CREATE,
        "twelve",
        "twelve chars",
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "the created user must be able to log in with the accepted password"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_password_reset_enforces_password_policy(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (admin, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN_POLICY_RESET,
        "root",
        "root password",
    )
    .await;
    let bob_id = seed_user(&state.db, "bobbytables12", "old password", Role::User, true).await;

    let response = send(
        &app,
        request(
            Method::PATCH,
            &format!("/api/v1/admin/users/{bob_id}"),
            IP_ADMIN_POLICY_RESET,
            &admin,
            true,
            Some(json!({"password": "BOBBYTABLES12"})),
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "a password equal to the target username must be rejected case-insensitively"
    );
    assert_eq!(
        body_json(response).await["error"]["message"],
        "password must not equal the username"
    );

    let response = send(
        &app,
        request(
            Method::PATCH,
            &format!("/api/v1/admin/users/{bob_id}"),
            IP_ADMIN_POLICY_RESET,
            &admin,
            true,
            Some(json!({"password": "new password"})),
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "a valid reset password must succeed"
    );

    clear_rate_limit(&state, "bobbytables12", IP_ADMIN_POLICY_RESET).await;
    let mut jar = CookieJar::default();
    let response = login(
        &app,
        &mut jar,
        IP_ADMIN_POLICY_RESET,
        "bobbytables12",
        "new password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn non_admin_users_get_403_from_admin_routes(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let alice_id = seed_user(&state.db, "alice", "alice password", Role::User, true).await;
    let mut jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut jar,
        IP_NON_ADMIN,
        "alice",
        "alice password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/users",
            IP_NON_ADMIN,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send(
        &app,
        request(
            Method::POST,
            "/api/v1/admin/users",
            IP_NON_ADMIN,
            &jar,
            true,
            Some(json!({"username": "mallory", "password": "password", "role": "user"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = send(
        &app,
        request(
            Method::PATCH,
            &format!("/api/v1/admin/users/{alice_id}"),
            IP_NON_ADMIN,
            &jar,
            true,
            Some(json!({"is_active": false})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_patch_updates_role_and_deactivation_invalidates_sessions(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (admin, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN_PATCH,
        "root",
        "root password",
    )
    .await;
    let bob_id = seed_user(&state.db, "bob", "bob password", Role::User, true).await;

    let mut bob = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut bob,
        IP_ADMIN_PATCH,
        "bob",
        "bob password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &app,
        request(
            Method::PATCH,
            &format!("/api/v1/admin/users/{bob_id}"),
            IP_ADMIN_PATCH,
            &admin,
            true,
            Some(json!({"role": "admin"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["user"]["role"], "admin");
    assert!(!body.to_string().contains("password_hash"));

    let response = send(
        &app,
        request(
            Method::PATCH,
            &format!("/api/v1/admin/users/{bob_id}"),
            IP_ADMIN_PATCH,
            &admin,
            true,
            Some(json!({"is_active": false})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["user"]["is_active"], false);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/auth/me",
            IP_ADMIN_PATCH,
            &bob,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::UNAUTHORIZED,
        "an existing session must stop working when the user is deactivated"
    );

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/users?q=bob",
            IP_ADMIN_PATCH,
            &admin,
            false,
            None,
        ),
    )
    .await;
    let body = body_json(response).await;
    assert_eq!(body["users"][0]["is_active"], false);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn deactivation_revokes_sessions_and_reactivation_does_not_restore_them(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (admin, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN_REVOKE,
        "root",
        "root password",
    )
    .await;
    let bob_id = seed_user(&state.db, "bob", "bob password", Role::User, true).await;

    let mut bob = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut bob,
        IP_ADMIN_REVOKE,
        "bob",
        "bob password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &app,
        request(
            Method::PATCH,
            &format!("/api/v1/admin/users/{bob_id}"),
            IP_ADMIN_REVOKE,
            &admin,
            true,
            Some(json!({"is_active": false})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions WHERE user_id = $1")
        .bind(bob_id)
        .fetch_one(&state.db)
        .await
        .expect("count sessions");
    assert_eq!(sessions, 0, "deactivation must revoke all sessions");

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/auth/me",
            IP_ADMIN_REVOKE,
            &bob,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let response = send(
        &app,
        request(
            Method::PATCH,
            &format!("/api/v1/admin/users/{bob_id}"),
            IP_ADMIN_REVOKE,
            &admin,
            true,
            Some(json!({"is_active": true})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/auth/me",
            IP_ADMIN_REVOKE,
            &bob,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::UNAUTHORIZED,
        "reactivation must not resurrect a session revoked by deactivation"
    );

    let mut fresh = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut fresh,
        IP_ADMIN_REVOKE,
        "bob",
        "bob password",
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "bob must be able to log in again"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_cannot_deactivate_or_demote_self(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN_SELF,
        "root",
        "root password",
    )
    .await;

    let response = send(
        &app,
        request(
            Method::PATCH,
            &format!("/api/v1/admin/users/{admin_id}"),
            IP_ADMIN_SELF,
            &jar,
            true,
            Some(json!({"is_active": false})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body_json(response).await["error"]["code"], "unprocessable");

    let response = send(
        &app,
        request(
            Method::PATCH,
            &format!("/api/v1/admin/users/{admin_id}"),
            IP_ADMIN_SELF,
            &jar,
            true,
            Some(json!({"role": "user"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/auth/me",
            IP_ADMIN_SELF,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["user"]["role"], "admin");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_password_reset_revokes_all_target_sessions(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (admin, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN_RESET,
        "root",
        "root password",
    )
    .await;
    let bob_id = seed_user(&state.db, "bob", "old password", Role::User, true).await;

    let mut bob = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut bob,
        IP_ADMIN_RESET,
        "bob",
        "old password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &app,
        request(
            Method::PATCH,
            &format!("/api/v1/admin/users/{bob_id}"),
            IP_ADMIN_RESET,
            &admin,
            true,
            Some(json!({"password": "new password"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        !body_json(response)
            .await
            .to_string()
            .contains("password_hash")
    );

    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions WHERE user_id = $1")
        .bind(bob_id)
        .fetch_one(&state.db)
        .await
        .expect("count sessions");
    assert_eq!(sessions, 0, "password reset must revoke all sessions");

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/auth/me",
            IP_ADMIN_RESET,
            &bob,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    clear_rate_limit(&state, "bob", IP_ADMIN_RESET).await;
    let mut jar = CookieJar::default();
    let response = login(&app, &mut jar, IP_ADMIN_RESET, "bob", "old password").await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let mut jar = CookieJar::default();
    let response = login(&app, &mut jar, IP_ADMIN_RESET, "bob", "new password").await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn unauthenticated_admin_requests_return_401(pool: PgPool) {
    let state = state(pool);
    let app = app(state);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/users",
            IP_ADMIN_UNAUTH,
            &CookieJar::default(),
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // Authentication runs before the CSRF check, so a state-changing request
    // without a session is 401, not 403.
    let response = send(
        &app,
        request(
            Method::POST,
            "/api/v1/admin/users",
            IP_ADMIN_UNAUTH,
            &CookieJar::default(),
            false,
            Some(json!({"username": "mallory", "password": "password", "role": "user"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}
