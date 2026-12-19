//! Admin audit log endpoint and middleware tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test admin_audit -- --ignored`

mod common;

use std::time::Duration;

use api_server::audit::{AuditOutcome, AuditRecord, audit_admin_middleware, record};
use api_server::models::{AdminAuditEntry, Role};
use api_server::{AppState, CurrentUser, app};
use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::header::CACHE_CONTROL;
use axum::http::{Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use chrono::{DateTime, TimeZone, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use common::{CookieJar, body_json, login_as_admin, login_ok, request, seed_user, send, state};

const IP_ADMIN: &str = "203.0.113.201";
const IP_PATCH: &str = "203.0.113.202";
const IP_USER: &str = "203.0.113.203";

async fn audit_entries(pool: &PgPool) -> Vec<AdminAuditEntry> {
    sqlx::query_as::<_, AdminAuditEntry>(
        "SELECT id, actor_user_id, actor_username, action, target_type,
                target_id, outcome, detail, host(source_ip) AS source_ip,
                created_at
         FROM admin_audit_log
         ORDER BY id ASC",
    )
    .fetch_all(pool)
    .await
    .expect("admin audit rows")
}

struct AuditSeed<'a> {
    actor_username: &'a str,
    action: &'a str,
    target_type: &'a str,
    target_id: Option<&'a str>,
    outcome: &'a str,
    detail: Value,
    source_ip: Option<&'a str>,
    created_at: DateTime<Utc>,
}

async fn insert_audit_row(pool: &PgPool, seed: AuditSeed<'_>) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO admin_audit_log
             (actor_username, action, target_type, target_id, outcome, detail,
              source_ip, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, ($7::text)::inet, $8)
         RETURNING id",
    )
    .bind(seed.actor_username)
    .bind(seed.action)
    .bind(seed.target_type)
    .bind(seed.target_id)
    .bind(seed.outcome)
    .bind(seed.detail)
    .bind(seed.source_ip)
    .bind(seed.created_at)
    .fetch_one(pool)
    .await
    .expect("insert audit row")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_mutations_record_success_with_actor_target_detail_and_ip(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (jar, admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN,
        "audit-root",
        "audit root password",
    )
    .await;

    // Query string and body must never be persisted in the audit detail.
    let secret_password = "very secret password 123";
    let response = send(
        &app,
        request(
            Method::POST,
            "/api/v1/admin/users?token=query-secret",
            IP_ADMIN,
            &jar,
            true,
            Some(json!({
                "username": "audit-created",
                "password": secret_password,
                "role": "user",
            })),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = body_json(response).await;
    let created_id = body["user"]["id"]
        .as_str()
        .expect("created user id")
        .to_string();

    let rows = audit_entries(&pool).await;
    assert_eq!(rows.len(), 1, "one mutation must produce one audit row");
    let row = &rows[0];
    assert_eq!(row.actor_user_id, Some(admin_id));
    assert_eq!(row.actor_username, "audit-root");
    assert_eq!(row.action, "POST /api/v1/admin/users");
    assert_eq!(row.target_type, "users");
    assert_eq!(row.target_id, None);
    assert_eq!(row.outcome, "SUCCESS");
    assert_eq!(
        row.detail,
        json!({"method": "POST", "path": "/api/v1/admin/users"})
    );
    let detail_keys = row
        .detail
        .as_object()
        .expect("detail object")
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(detail_keys, vec!["method".to_string(), "path".to_string()]);
    assert!(!row.detail.to_string().contains("password"));
    assert!(!row.detail.to_string().contains(secret_password));
    assert!(!row.detail.to_string().contains("query-secret"));
    assert_eq!(row.source_ip.as_deref(), Some(IP_ADMIN));

    // PATCH source records the normalized action/target type.
    let response = send(
        &app,
        request(
            Method::PATCH,
            "/api/v1/admin/sources/RRL",
            IP_PATCH,
            &jar,
            true,
            Some(json!({"enabled": true})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let rows = audit_entries(&pool).await;
    assert_eq!(rows.len(), 2);
    let source_row = &rows[1];
    assert_eq!(source_row.actor_user_id, Some(admin_id));
    assert_eq!(source_row.action, "PATCH /api/v1/admin/sources/RRL");
    assert_eq!(source_row.target_type, "sources");
    assert_eq!(source_row.target_id, None);
    assert_eq!(source_row.outcome, "SUCCESS");
    assert_eq!(
        source_row.detail,
        json!({"method": "PATCH", "path": "/api/v1/admin/sources/RRL"})
    );
    assert_eq!(source_row.source_ip.as_deref(), Some(IP_PATCH));

    // PATCH user normalizes the UUID segment and keeps the native target id.
    let response = send(
        &app,
        request(
            Method::PATCH,
            &format!("/api/v1/admin/users/{created_id}"),
            IP_ADMIN,
            &jar,
            true,
            Some(json!({"is_active": true})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let rows = audit_entries(&pool).await;
    assert_eq!(rows.len(), 3);
    let user_row = &rows[2];
    assert_eq!(user_row.action, "PATCH /api/v1/admin/users/:id");
    assert_eq!(user_row.target_type, "users");
    assert_eq!(user_row.target_id.as_deref(), Some(created_id.as_str()));
    assert_eq!(user_row.outcome, "SUCCESS");

    // GET is never recorded.
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/users",
            IP_ADMIN,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/audit",
            IP_ADMIN,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store"),
        "GET /api/v1/admin/audit must be non-cacheable"
    );
    for method in [Method::HEAD, Method::OPTIONS] {
        let response = send(
            &app,
            request(
                method.clone(),
                "/api/v1/admin/audit",
                IP_ADMIN,
                &jar,
                false,
                None,
            ),
        )
        .await;
        assert!(
            matches!(
                response.status(),
                StatusCode::OK | StatusCode::METHOD_NOT_ALLOWED
            ),
            "{method} /api/v1/admin/audit returned {}",
            response.status()
        );
    }
    assert_eq!(
        audit_entries(&pool).await.len(),
        3,
        "GET, HEAD, and OPTIONS requests must not be audited"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn denied_admin_mutation_records_denied_with_actor_and_401_is_not_recorded(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());

    // Unauthenticated requests are rejected by require_auth before the audit
    // middleware sees an actor and must not create rows.
    let anonymous = CookieJar::default();
    for (method, uri, with_csrf, body) in [
        (Method::GET, "/api/v1/admin/audit", false, None),
        (
            Method::POST,
            "/api/v1/admin/users",
            true,
            Some(json!({"username": "anon", "password": "anon password 123", "role": "user"})),
        ),
    ] {
        let response = send(
            &app,
            request(method, uri, IP_USER, &anonymous, with_csrf, body),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    assert!(audit_entries(&pool).await.is_empty());

    let user_id = seed_user(
        &state.db,
        "audit-user",
        "audit user password",
        Role::User,
        true,
    )
    .await;
    let mut user = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut user,
        IP_USER,
        "audit-user",
        "audit user password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/audit",
            IP_USER,
            &user,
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
            IP_USER,
            &user,
            true,
            Some(json!({
                "username": "mallory",
                "password": "mallory password 123",
                "role": "user",
            })),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let rows = audit_entries(&pool).await;
    assert_eq!(rows.len(), 1, "only the denied mutation is recorded");
    let row = &rows[0];
    assert_eq!(row.actor_user_id, Some(user_id));
    assert_eq!(row.actor_username, "audit-user");
    assert_eq!(row.action, "POST /api/v1/admin/users");
    assert_eq!(row.target_type, "users");
    assert_eq!(row.target_id, None);
    assert_eq!(row.outcome, "DENIED");
    assert_eq!(
        row.detail,
        json!({"method": "POST", "path": "/api/v1/admin/users"})
    );
    assert_eq!(row.source_ip.as_deref(), Some(IP_USER));
    assert!(!row.detail.to_string().contains("mallory password 123"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_audit_list_filters_orders_and_paginates(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN,
        "audit-list-root",
        "audit list password",
    )
    .await;

    let day1 = Utc.with_ymd_and_hms(2026, 1, 1, 10, 0, 0).unwrap();
    let day2 = Utc.with_ymd_and_hms(2026, 1, 2, 10, 0, 0).unwrap();
    let day3 = Utc.with_ymd_and_hms(2026, 1, 3, 10, 0, 0).unwrap();
    let row1 = insert_audit_row(
        &pool,
        AuditSeed {
            actor_username: "audit-list-root",
            action: "POST /api/v1/admin/users",
            target_type: "users",
            target_id: None,
            outcome: "SUCCESS",
            detail: json!({"method": "POST", "path": "/api/v1/admin/users"}),
            source_ip: Some("203.0.113.50"),
            created_at: day1,
        },
    )
    .await;
    let row2 = insert_audit_row(
        &pool,
        AuditSeed {
            actor_username: "alice",
            action: "PATCH /api/v1/admin/sources/RRL",
            target_type: "sources",
            target_id: None,
            outcome: "DENIED",
            detail: json!({"method": "PATCH", "path": "/api/v1/admin/sources/RRL"}),
            source_ip: None,
            created_at: day2,
        },
    )
    .await;
    let row3 = insert_audit_row(
        &pool,
        AuditSeed {
            actor_username: "audit-list-root",
            action: "DELETE /api/v1/admin/bts/overrides/:id",
            target_type: "bts",
            target_id: Some("42"),
            outcome: "SUCCESS",
            detail: json!({"method": "DELETE", "path": "/api/v1/admin/bts/overrides/42"}),
            source_ip: Some("2001:db8::1"),
            created_at: day3,
        },
    )
    .await;
    let row4 = insert_audit_row(
        &pool,
        AuditSeed {
            actor_username: "audit-list-root",
            action: "PATCH /api/v1/admin/users/:id",
            target_type: "users",
            target_id: Some("550e8400-e29b-41d4-a716-446655440000"),
            outcome: "SUCCESS",
            detail: json!({"method": "PATCH", "path": "/api/v1/admin/users/550e8400-e29b-41d4-a716-446655440000"}),
            source_ip: Some("203.0.113.51"),
            created_at: day3,
        },
    )
    .await;

    async fn get_list(app: &Router, jar: &CookieJar, query: &str) -> (StatusCode, Value) {
        let response = send(
            app,
            request(
                Method::GET,
                &format!("/api/v1/admin/audit{query}"),
                IP_ADMIN,
                jar,
                false,
                None,
            ),
        )
        .await;
        let status = response.status();
        assert_eq!(
            response
                .headers()
                .get(CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-store"),
            "{query}: admin audit JSON must be no-store"
        );
        (status, body_json(response).await)
    }

    // Default order: created_at DESC, id DESC; ties resolve by id DESC.
    let (status, body) = get_list(&app, &jar, "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 4);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
    let ids: Vec<i64> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_i64().expect("id"))
        .collect();
    assert_eq!(ids, vec![row4, row3, row2, row1]);
    let first = &body["items"][0];
    assert_eq!(first["actor_username"], "audit-list-root");
    assert_eq!(first["action"], "PATCH /api/v1/admin/users/:id");
    assert_eq!(first["target_type"], "users");
    assert_eq!(first["target_id"], "550e8400-e29b-41d4-a716-446655440000");
    assert_eq!(first["outcome"], "SUCCESS");
    assert_eq!(first["detail"]["method"], "PATCH");
    assert_eq!(first["source_ip"], "203.0.113.51");
    assert!(first["actor_user_id"].is_null());
    assert!(first["created_at"].as_str().is_some());
    assert!(body["items"][2]["source_ip"].is_null());
    assert_eq!(body["items"][1]["source_ip"], "2001:db8::1");

    // action exact filter.
    let (status, body) = get_list(&app, &jar, "?action=POST%20%2Fapi%2Fv1%2Fadmin%2Fusers").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 1);
    assert_eq!(body["items"][0]["id"], row1);

    let (status, body) = get_list(&app, &jar, "?action=POST").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 0, "action filter is an exact match");
    assert!(body["items"].as_array().expect("items").is_empty());

    // actor exact filter.
    let (status, body) = get_list(&app, &jar, "?actor=audit-list-root").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 3);
    let actor_items = body["items"].as_array().expect("items");
    assert!(
        actor_items
            .iter()
            .all(|item| item["actor_username"] == "audit-list-root")
    );

    let (status, body) = get_list(&app, &jar, "?actor=audit").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 0, "actor filter is an exact match");

    // from/to RFC3339 boundaries are inclusive.
    let (status, body) = get_list(
        &app,
        &jar,
        "?from=2026-01-02T10:00:00Z&to=2026-01-02T10:00:00Z",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 1);
    assert_eq!(body["items"][0]["id"], row2);

    let (status, body) = get_list(
        &app,
        &jar,
        "?from=2026-01-02T11:00:00%2B01:00&to=2026-01-03T23:59:59Z",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 3);
    let range_ids: Vec<i64> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_i64().expect("id"))
        .collect();
    assert_eq!(range_ids, vec![row4, row3, row2]);

    // Pagination and clamping.
    let (status, body) = get_list(&app, &jar, "?limit=2&offset=1").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 4);
    assert_eq!(body["limit"], 2);
    assert_eq!(body["offset"], 1);
    let page_ids: Vec<i64> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_i64().expect("id"))
        .collect();
    assert_eq!(page_ids, vec![row3, row2]);

    let (status, body) = get_list(&app, &jar, "?limit=999").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["limit"], 200, "limit is clamped to 200");

    let (status, body) = get_list(&app, &jar, "?limit=0").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["limit"], 1, "limit is clamped to at least 1");
    assert_eq!(body["items"].as_array().expect("items").len(), 1);

    // Invalid timestamps and reversed ranges return the standard 400 envelope.
    for query in [
        "?from=not-a-date",
        "?to=not-a-date",
        "?from=2026-01-03T00:00:00Z&to=2026-01-02T00:00:00Z",
    ] {
        let (status, body) = get_list(&app, &jar, query).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(body["error"]["code"], "bad_request", "{query}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_audit_route_requires_admin_and_auth(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());

    let anonymous = CookieJar::default();
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/audit",
            IP_USER,
            &anonymous,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    seed_user(
        &state.db,
        "audit-reader",
        "audit reader password",
        Role::User,
        true,
    )
    .await;
    let mut user = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut user,
        IP_USER,
        "audit-reader",
        "audit reader password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/audit",
            IP_USER,
            &user,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let (admin, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN,
        "audit-admin",
        "audit admin password",
    )
    .await;
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/audit",
            IP_ADMIN,
            &admin,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 0);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
    assert!(body["items"].as_array().expect("items").is_empty());
}

async fn insert_test_actor(mut request: Request, next: Next) -> Response {
    request.extensions_mut().insert(CurrentUser {
        id: Uuid::nil(),
        username: "audit-test".to_string(),
        role: Role::Admin,
    });
    next.run(request).await
}

async fn ok_handler() -> impl IntoResponse {
    StatusCode::CREATED
}

#[tokio::test]
async fn audit_insert_failure_does_not_fail_the_handler_response() {
    let mut state = AppState::for_test_unreachable();
    state.db = sqlx::postgres::PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(20))
        .connect_lazy("postgres://rf:bad@127.0.0.1:1/rf_platform")
        .expect("lazy unreachable pool");

    let app = Router::new()
        .route("/api/v1/admin/users", post(ok_handler))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            audit_admin_middleware,
        ))
        .layer(middleware::from_fn(insert_test_actor));

    let response = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/admin/users")
                .header("x-forwarded-for", IP_ADMIN)
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("oneshot response");
    assert_eq!(
        response.status(),
        StatusCode::CREATED,
        "an audit insert failure must not replace the handler response"
    );
}

#[tokio::test]
async fn record_failure_is_a_noop_without_panicking() {
    let mut state = AppState::for_test_unreachable();
    state.db = sqlx::postgres::PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(20))
        .connect_lazy("postgres://rf:bad@127.0.0.1:1/rf_platform")
        .expect("lazy unreachable pool");
    let actor = CurrentUser {
        id: Uuid::nil(),
        username: "audit-test".to_string(),
        role: Role::Admin,
    };
    let audit = AuditRecord {
        action: "POST /api/v1/admin/users".to_string(),
        target_type: "users".to_string(),
        target_id: None,
        outcome: AuditOutcome::Success,
        detail: json!({"method": "POST", "path": "/api/v1/admin/users"}),
        source_ip: Some("203.0.113.201".parse::<std::net::IpAddr>().expect("ip")),
    };

    record(&state.db, &actor, &audit).await;
}
