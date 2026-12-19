//! Admin request log list/export API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@127.0.0.1:5432/rf_platform \
//!  REDIS_URL=redis://127.0.0.1:6379 \
//!  cargo test -p api-server --test request_log_api -- --ignored`

mod common;

use api_server::app;
use api_server::models::Role;
use axum::Router;
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderName, Method, StatusCode};
use axum::response::Response;
use chrono::{DateTime, TimeZone, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::{
    CookieJar, body_json, body_text, login_as_admin, login_ok, request, seed_user, send, state,
};

const IP_ADMIN: &str = "203.0.113.220";
const IP_USER: &str = "203.0.113.221";
const IP_ANON: &str = "203.0.113.222";

const CSV_HEADER: &str = "id,created_at,username,method,route,query,query_keys,status,\
duration_ms,response_bytes,source_ip,user_agent";

const X_CONTENT_TYPE_OPTIONS: HeaderName = HeaderName::from_static("x-content-type-options");
const X_EXPORT_TRUNCATED: HeaderName = HeaderName::from_static("x-export-truncated");

struct RequestLogSeed<'a> {
    created_at: DateTime<Utc>,
    user_id: Option<Uuid>,
    username: Option<&'a str>,
    method: &'a str,
    route: &'a str,
    query: Option<&'a str>,
    query_keys: &'a [&'a str],
    status: i16,
    duration_ms: i32,
    response_bytes: Option<i64>,
    source_ip: Option<&'a str>,
    user_agent: Option<&'a str>,
}

async fn insert_request_log_row(pool: &PgPool, seed: RequestLogSeed<'_>) -> i64 {
    let query_keys: Vec<String> = seed
        .query_keys
        .iter()
        .map(|key| (*key).to_string())
        .collect();
    sqlx::query_scalar(
        "INSERT INTO api_request_log
             (created_at, user_id, username, method, route, query, query_keys,
              status, duration_ms, response_bytes, source_ip, user_agent)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, ($11::text)::inet, $12)
         RETURNING id",
    )
    .bind(seed.created_at)
    .bind(seed.user_id)
    .bind(seed.username)
    .bind(seed.method)
    .bind(seed.route)
    .bind(seed.query)
    .bind(query_keys)
    .bind(seed.status)
    .bind(seed.duration_ms)
    .bind(seed.response_bytes)
    .bind(seed.source_ip)
    .bind(seed.user_agent)
    .fetch_one(pool)
    .await
    .expect("insert request log row")
}

async fn get(app: &Router, jar: &CookieJar, uri: &str) -> Response {
    send(app, request(Method::GET, uri, IP_ADMIN, jar, false, None)).await
}

async fn get_list(app: &Router, jar: &CookieJar, query: &str) -> (StatusCode, Value) {
    let response = get(app, jar, &format!("/api/v1/admin/request-log{query}")).await;
    let status = response.status();
    assert_eq!(
        response
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store"),
        "request-log list response must be no-store"
    );
    (status, body_json(response).await)
}

async fn assert_no_audit_rows(pool: &PgPool) {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM admin_audit_log")
        .fetch_one(pool)
        .await
        .expect("count admin audit rows");
    assert_eq!(count, 0, "admin GET reads must not be audited");
}

fn assert_export_headers(
    response: &Response,
    extension: &str,
    content_type: &str,
    truncated: &str,
) {
    let headers = response.headers();
    assert_eq!(
        headers
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some(content_type)
    );
    let disposition = headers
        .get(CONTENT_DISPOSITION)
        .and_then(|value| value.to_str().ok())
        .expect("content disposition");
    let prefix = "attachment; filename=\"rf-request-log-";
    let suffix = format!(".{extension}\"");
    assert!(disposition.starts_with(prefix), "{disposition}");
    assert!(disposition.ends_with(&suffix), "{disposition}");
    let date = &disposition[prefix.len()..disposition.len() - suffix.len()];
    assert_eq!(date.len(), 8, "{disposition}");
    assert!(date.chars().all(|character| character.is_ascii_digit()));
    assert_eq!(
        headers
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    assert_eq!(
        headers
            .get(&X_CONTENT_TYPE_OPTIONS)
            .and_then(|value| value.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        headers
            .get(&X_EXPORT_TRUNCATED)
            .and_then(|value| value.to_str().ok()),
        Some(truncated)
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn request_log_endpoints_require_auth_and_admin(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());

    let anonymous = CookieJar::default();
    for uri in [
        "/api/v1/admin/request-log",
        "/api/v1/admin/request-log/export?format=csv",
        "/api/v1/admin/request-log/export?format=json",
    ] {
        let response = send(
            &app,
            request(Method::GET, uri, IP_ANON, &anonymous, false, None),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }

    seed_user(
        &state.db,
        "request-log-reader",
        "request log reader password",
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
        "request-log-reader",
        "request log reader password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    for uri in [
        "/api/v1/admin/request-log",
        "/api/v1/admin/request-log/export?format=csv",
        "/api/v1/admin/request-log/export?format=json",
    ] {
        let response = send(&app, request(Method::GET, uri, IP_USER, &user, false, None)).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{uri}");
    }

    let (admin, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN,
        "request-log-admin",
        "request log admin password",
    )
    .await;

    let (status, body) = get_list(&app, &admin, "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 0);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
    assert!(body["items"].as_array().expect("items").is_empty());

    let response = get(&app, &admin, "/api/v1/admin/request-log/export?format=csv").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_export_headers(&response, "csv", "text/csv; charset=utf-8", "false");
    assert_eq!(body_text(response).await, format!("{CSV_HEADER}\n"));

    let response = get(&app, &admin, "/api/v1/admin/request-log/export?format=json").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_export_headers(&response, "json", "application/json", "false");
    let body = body_json(response).await;
    assert!(
        body["generated_at"]
            .as_str()
            .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
            .is_some()
    );
    assert_eq!(
        body["filters"],
        json!({
            "username": null,
            "method": null,
            "route": null,
            "status": null,
            "from": null,
            "to": null,
        })
    );
    assert_eq!(body["row_count"], 0);
    assert_eq!(body["limit"], 10000);
    assert_eq!(body["truncated"], false);
    assert_eq!(body["items"], json!([]));

    assert_no_audit_rows(&pool).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn request_log_list_filters_orders_and_paginates(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (admin, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN,
        "request-log-list-admin",
        "request log list password",
    )
    .await;

    let day1 = Utc.with_ymd_and_hms(2026, 1, 1, 10, 0, 0).unwrap();
    let day2 = Utc.with_ymd_and_hms(2026, 1, 2, 10, 0, 0).unwrap();
    let day3 = Utc.with_ymd_and_hms(2026, 1, 3, 10, 0, 0).unwrap();
    let day4 = Utc.with_ymd_and_hms(2026, 1, 4, 10, 0, 0).unwrap();

    let row1 = insert_request_log_row(
        &pool,
        RequestLogSeed {
            created_at: day1,
            user_id: None,
            username: Some("alice"),
            method: "GET",
            route: "/api/v1/files/100%_done",
            query: None,
            query_keys: &[],
            status: 200,
            duration_ms: 5,
            response_bytes: None,
            source_ip: None,
            user_agent: None,
        },
    )
    .await;
    let row2 = insert_request_log_row(
        &pool,
        RequestLogSeed {
            created_at: day2,
            user_id: None,
            username: Some("Anna"),
            method: "PATCH",
            route: "/api/v1/files/100ABdone",
            query: Some("q=hello"),
            query_keys: &["q"],
            status: 403,
            duration_ms: 9,
            response_bytes: Some(87),
            source_ip: Some("198.51.100.7"),
            user_agent: Some("ua/1.0"),
        },
    )
    .await;
    let row3 = insert_request_log_row(
        &pool,
        RequestLogSeed {
            created_at: day3,
            user_id: None,
            username: Some("annabelle"),
            method: "POST",
            route: "/api/v1/files/a\\b",
            query: Some("token=[redacted]"),
            query_keys: &["token"],
            status: 500,
            duration_ms: 12,
            response_bytes: Some(321),
            source_ip: Some("2001:db8::1"),
            user_agent: None,
        },
    )
    .await;
    let row4 = insert_request_log_row(
        &pool,
        RequestLogSeed {
            created_at: day3,
            user_id: None,
            username: Some("Anna"),
            method: "GET",
            route: "/api/v1/files/ab",
            query: None,
            query_keys: &[],
            status: 302,
            duration_ms: 1,
            response_bytes: None,
            source_ip: Some("203.0.113.50"),
            user_agent: Some("ua/2.0"),
        },
    )
    .await;
    let row5 = insert_request_log_row(
        &pool,
        RequestLogSeed {
            created_at: day4,
            user_id: None,
            username: None,
            method: "GET",
            route: "/api/v1/bts/list",
            query: None,
            query_keys: &[],
            status: 404,
            duration_ms: 3,
            response_bytes: Some(42),
            source_ip: Some("203.0.113.51"),
            user_agent: None,
        },
    )
    .await;

    // Default order: created_at DESC, id DESC; ties resolve by id DESC.
    let (status, body) = get_list(&app, &admin, "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 5);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
    let ids: Vec<i64> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_i64().expect("id"))
        .collect();
    assert_eq!(ids, vec![row5, row4, row3, row2, row1]);

    let first = &body["items"][0];
    let first_keys: Vec<String> = first.as_object().expect("object").keys().cloned().collect();
    assert_eq!(
        first_keys,
        vec![
            "created_at",
            "duration_ms",
            "id",
            "method",
            "query",
            "query_keys",
            "response_bytes",
            "route",
            "source_ip",
            "status",
            "user_agent",
            "user_id",
            "username",
        ]
    );
    assert_eq!(first["username"], Value::Null);
    assert_eq!(first["method"], "GET");
    assert_eq!(first["route"], "/api/v1/bts/list");
    assert_eq!(first["query"], Value::Null);
    assert_eq!(first["query_keys"], json!([]));
    assert_eq!(first["status"], 404);
    assert_eq!(first["duration_ms"], 3);
    assert_eq!(first["response_bytes"], 42);
    assert_eq!(first["source_ip"], "203.0.113.51");
    assert_eq!(first["user_agent"], Value::Null);
    assert!(first["created_at"].as_str().is_some());
    assert!(first["user_id"].is_null());
    assert_eq!(body["items"][2]["source_ip"], "2001:db8::1");
    assert_eq!(body["items"][2]["query_keys"], json!(["token"]));

    // Username is an exact, case-insensitive match (never a substring match).
    for query in ["?username=anna", "?username=ANNA", "?username=%20Anna%20"] {
        let (status, body) = get_list(&app, &admin, query).await;
        assert_eq!(status, StatusCode::OK, "{query}");
        assert_eq!(body["total"], 2, "{query}");
        let got: Vec<i64> = body["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|item| item["id"].as_i64().expect("id"))
            .collect();
        assert_eq!(got, vec![row4, row2], "{query}");
    }
    let (status, body) = get_list(&app, &admin, "?username=anna").await;
    assert_eq!(status, StatusCode::OK);
    let names: Vec<&str> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["username"].as_str().expect("username"))
        .collect();
    assert_eq!(names, vec!["Anna", "Anna"]);

    // Method allowlist is exact uppercase.
    let (status, body) = get_list(&app, &admin, "?method=GET").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 3);
    let got: Vec<i64> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_i64().expect("id"))
        .collect();
    assert_eq!(got, vec![row5, row4, row1]);

    let (status, body) = get_list(&app, &admin, "?method=PATCH").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 1);
    assert_eq!(body["items"][0]["id"], row2);

    // Route is a case-insensitive literal substring match with escaped
    // wildcard characters (`%`, `_`, and backslash).
    let (status, body) = get_list(&app, &admin, "?route=BTS").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 1);
    assert_eq!(body["items"][0]["id"], row5);

    let (status, body) = get_list(&app, &admin, "?route=100%25_").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 1, "wildcards must match literally");
    assert_eq!(body["items"][0]["id"], row1);

    let (status, body) = get_list(&app, &admin, "?route=100AB").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 1);
    assert_eq!(body["items"][0]["id"], row2);

    let (status, body) = get_list(&app, &admin, "?route=a%5Cb").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 1, "backslash must match literally");
    assert_eq!(body["items"][0]["id"], row3);

    // Status filter and bounds.
    let (status, body) = get_list(&app, &admin, "?status=403").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 1);
    assert_eq!(body["items"][0]["id"], row2);

    let (status, body) = get_list(&app, &admin, "?status=404").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 1);
    assert_eq!(body["items"][0]["id"], row5);

    for query in ["?status=100", "?status=599"] {
        let (status, body) = get_list(&app, &admin, query).await;
        assert_eq!(status, StatusCode::OK, "{query}");
        assert_eq!(body["total"], 0, "{query}");
    }

    // from/to inclusive bounds, same instant, timezone offsets.
    let (status, body) = get_list(
        &app,
        &admin,
        "?from=2026-01-02T11:00:00%2B01:00&to=2026-01-02T11:00:00%2B01:00",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 1);
    assert_eq!(body["items"][0]["id"], row2);

    let (status, body) = get_list(
        &app,
        &admin,
        "?from=2026-01-03T10:00:00Z&to=2026-01-03T10:00:00Z",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 2, "same-timestamp rows are inclusive");
    let got: Vec<i64> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_i64().expect("id"))
        .collect();
    assert_eq!(got, vec![row4, row3]);

    let (status, body) = get_list(
        &app,
        &admin,
        "?from=2026-01-03T11:00:00%2B01:00&to=2026-01-04T10:00:00Z",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let got: Vec<i64> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_i64().expect("id"))
        .collect();
    assert_eq!(got, vec![row5, row4, row3]);

    // Combined filters are ANDed.
    let (status, body) = get_list(
        &app,
        &admin,
        "?username=anna&method=GET&status=302&route=files",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 1);
    assert_eq!(body["items"][0]["id"], row4);

    // Blank filters are absent.
    let (status, body) = get_list(
        &app,
        &admin,
        "?username=%20&method=&route=&status=&from=&to=",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 5);

    // Pagination and clamping.
    let (status, body) = get_list(&app, &admin, "?limit=2&offset=1").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 5);
    assert_eq!(body["limit"], 2);
    assert_eq!(body["offset"], 1);
    let got: Vec<i64> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_i64().expect("id"))
        .collect();
    assert_eq!(got, vec![row4, row3]);

    let (status, body) = get_list(&app, &admin, "?limit=999").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["limit"], 200, "limit is clamped to 200");

    let (status, body) = get_list(&app, &admin, "?limit=0").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["limit"], 1, "limit is clamped to at least 1");
    assert_eq!(body["items"].as_array().expect("items").len(), 1);

    let (status, body) = get_list(&app, &admin, "?offset=10").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 5);
    assert!(body["items"].as_array().expect("items").is_empty());

    // Length limits accept exactly 128/120 chars and reject one more.
    let max_username = "a".repeat(128);
    let (status, body) = get_list(&app, &admin, &format!("?username={max_username}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 0);

    let max_route = "r".repeat(120);
    let (status, body) = get_list(&app, &admin, &format!("?route={max_route}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"], 0);

    // Invalid filters return the standard 400 envelope.
    let too_long_username = "a".repeat(129);
    let too_long_route = "r".repeat(121);
    for query in [
        "?method=get".to_string(),
        "?method=TRACE".to_string(),
        "?status=99".to_string(),
        "?status=600".to_string(),
        "?status=abc".to_string(),
        "?from=not-a-date".to_string(),
        "?to=not-a-date".to_string(),
        "?from=2026-01-03T00:00:00Z&to=2026-01-02T00:00:00Z".to_string(),
        format!("?username={too_long_username}"),
        format!("?route={too_long_route}"),
    ] {
        let (status, body) = get_list(&app, &admin, &query).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(body["error"]["code"], "bad_request", "{query}");
    }

    assert_no_audit_rows(&pool).await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn request_log_export_csv_json_filters_headers_and_truncation(pool: PgPool) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (admin, admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN,
        "request-log-export-admin",
        "request log export password",
    )
    .await;

    let day1 = Utc.with_ymd_and_hms(2026, 1, 1, 10, 0, 0).unwrap();
    let day2 = Utc.with_ymd_and_hms(2026, 1, 2, 10, 0, 0).unwrap();
    let day3 = Utc.with_ymd_and_hms(2026, 1, 3, 10, 0, 0).unwrap();

    let row1 = insert_request_log_row(
        &pool,
        RequestLogSeed {
            created_at: day1,
            user_id: None,
            username: Some("alice"),
            method: "GET",
            route: "/api/v1/bts",
            query: None,
            query_keys: &[],
            status: 200,
            duration_ms: 5,
            response_bytes: None,
            source_ip: None,
            user_agent: None,
        },
    )
    .await;
    let row2 = insert_request_log_row(
        &pool,
        RequestLogSeed {
            created_at: day2,
            user_id: Some(admin_id),
            username: Some("Anna"),
            method: "PATCH",
            route: "/api/v1/search,\"quoted\"",
            query: Some("q=Warszawa, \"Centrum\"\nnext"),
            query_keys: &["q", "token"],
            status: 403,
            duration_ms: 17,
            response_bytes: Some(1234),
            source_ip: Some("203.0.113.50"),
            user_agent: Some("agent/1.0 (comma, \"quote\")"),
        },
    )
    .await;
    let row3 = insert_request_log_row(
        &pool,
        RequestLogSeed {
            created_at: day3,
            user_id: Some(admin_id),
            username: Some("Anna"),
            method: "GET",
            route: "/api/v1/files/100%_done",
            query: Some("token=[redacted]"),
            query_keys: &["token"],
            status: 500,
            duration_ms: 9,
            response_bytes: Some(321),
            source_ip: Some("2001:db8::1"),
            user_agent: None,
        },
    )
    .await;

    // CSV export: exact header, RFC4180 quoting, query_keys joined with `|`,
    // nulls as empty fields, and all required headers.
    let response = get(&app, &admin, "/api/v1/admin/request-log/export?format=csv").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_export_headers(&response, "csv", "text/csv; charset=utf-8", "false");
    let body = body_text(response).await;
    assert!(body.starts_with(&format!("{CSV_HEADER}\n")));
    assert!(body.contains("\"/api/v1/search,\"\"quoted\"\"\""));
    assert!(body.contains("\"q=Warszawa, \"\"Centrum\"\"\nnext\""));
    assert!(body.contains("q|token"));
    assert!(body.contains("agent/1.0 (comma, \"\"quote\"\")"));
    assert!(body.contains("2001:db8::1"));
    let expected_row1 = [
        row1.to_string(),
        "2026-01-01T10:00:00Z".to_string(),
        "alice".to_string(),
        "GET".to_string(),
        "/api/v1/bts".to_string(),
        String::new(),
        String::new(),
        "200".to_string(),
        "5".to_string(),
        String::new(),
        String::new(),
        String::new(),
    ]
    .join(",");
    assert!(
        body.ends_with(&format!("{expected_row1}\n")),
        "simple row must render nulls as empty fields: {body}"
    );
    assert!(!body.contains("raw"));
    assert!(body.matches(&row1.to_string()).count() >= 1);
    assert!(body.contains(&row2.to_string()));
    assert!(body.contains(&row3.to_string()));

    // Same filters apply to CSV export.
    let response = get(
        &app,
        &admin,
        "/api/v1/admin/request-log/export?format=csv&username=anna&method=GET&status=500",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_export_headers(&response, "csv", "text/csv; charset=utf-8", "false");
    let filtered_csv = body_text(response).await;
    assert_eq!(
        filtered_csv,
        format!(
            "{CSV_HEADER}\n{row3},2026-01-03T10:00:00Z,Anna,GET,/api/v1/files/100%_done,token=[redacted],token,500,9,321,2001:db8::1,\n"
        )
    );

    // JSON export with combined filters, explicit max limit, and exact item
    // shape (no raw/body/cookie/header fields).
    let response = get(
        &app,
        &admin,
        "/api/v1/admin/request-log/export?format=json&username=ANNA&method=GET&route=files&status=500&from=2026-01-03T00:00:00Z&to=2026-01-03T23:59:59Z&limit=50000",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_export_headers(&response, "json", "application/json", "false");
    let body = body_json(response).await;
    assert!(
        body["generated_at"]
            .as_str()
            .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
            .is_some()
    );
    assert_eq!(
        body["filters"],
        json!({
            "username": "ANNA",
            "method": "GET",
            "route": "files",
            "status": 500,
            "from": "2026-01-03T00:00:00Z",
            "to": "2026-01-03T23:59:59Z",
        })
    );
    assert_eq!(body["row_count"], 1);
    assert_eq!(body["limit"], 50000);
    assert_eq!(body["truncated"], false);
    let items = body["items"].as_array().expect("items");
    assert_eq!(items.len(), 1);
    let item = &items[0];
    let keys: Vec<String> = item.as_object().expect("object").keys().cloned().collect();
    assert_eq!(
        keys,
        vec![
            "created_at",
            "duration_ms",
            "id",
            "method",
            "query",
            "query_keys",
            "response_bytes",
            "route",
            "source_ip",
            "status",
            "user_agent",
            "user_id",
            "username",
        ]
    );
    assert_eq!(item["id"], row3);
    assert_eq!(item["created_at"], "2026-01-03T10:00:00Z");
    assert_eq!(item["user_id"], admin_id.to_string());
    assert_eq!(item["username"], "Anna");
    assert_eq!(item["method"], "GET");
    assert_eq!(item["route"], "/api/v1/files/100%_done");
    assert_eq!(item["query"], "token=[redacted]");
    assert_eq!(item["query_keys"], json!(["token"]));
    assert_eq!(item["status"], 500);
    assert_eq!(item["duration_ms"], 9);
    assert_eq!(item["response_bytes"], 321);
    assert_eq!(item["source_ip"], "2001:db8::1");
    assert_eq!(item["user_agent"], Value::Null);

    // Default export limit is 10 000 and absent filters serialize as nulls.
    let response = get(&app, &admin, "/api/v1/admin/request-log/export?format=json").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_export_headers(&response, "json", "application/json", "false");
    let body = body_json(response).await;
    assert_eq!(body["limit"], 10000);
    assert_eq!(body["row_count"], 3);
    assert_eq!(body["truncated"], false);
    assert_eq!(
        body["filters"],
        json!({
            "username": null,
            "method": null,
            "route": null,
            "status": null,
            "from": null,
            "to": null,
        })
    );
    let ids: Vec<i64> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_i64().expect("id"))
        .collect();
    assert_eq!(ids, vec![row3, row2, row1]);

    // limit+1 detection truncates JSON and CSV and sets X-Export-Truncated.
    let response = get(
        &app,
        &admin,
        "/api/v1/admin/request-log/export?format=json&limit=2",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_export_headers(&response, "json", "application/json", "true");
    let body = body_json(response).await;
    assert_eq!(body["row_count"], 2);
    assert_eq!(body["limit"], 2);
    assert_eq!(body["truncated"], true);
    let ids: Vec<i64> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_i64().expect("id"))
        .collect();
    assert_eq!(ids, vec![row3, row2]);

    let response = get(
        &app,
        &admin,
        "/api/v1/admin/request-log/export?format=csv&limit=2",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_export_headers(&response, "csv", "text/csv; charset=utf-8", "true");
    let body = body_text(response).await;
    assert!(body.contains(&row3.to_string()));
    assert!(body.contains(&row2.to_string()));
    assert!(!body.contains(&format!(
        "{row1},2026-01-01T10:00:00Z,alice,GET,/api/v1/bts"
    )));

    // Empty results still return headers and valid empty bodies.
    let response = get(
        &app,
        &admin,
        "/api/v1/admin/request-log/export?format=json&username=nobody",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_export_headers(&response, "json", "application/json", "false");
    let body = body_json(response).await;
    assert_eq!(body["row_count"], 0);
    assert_eq!(body["items"], json!([]));
    assert_eq!(body["truncated"], false);
    assert_eq!(body["filters"]["username"], "nobody");
    assert_eq!(body["filters"]["method"], Value::Null);

    let response = get(
        &app,
        &admin,
        "/api/v1/admin/request-log/export?format=csv&username=nobody",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_export_headers(&response, "csv", "text/csv; charset=utf-8", "false");
    assert_eq!(body_text(response).await, format!("{CSV_HEADER}\n"));

    // Invalid format/limit/filters return the standard 400 envelope.
    let too_long_username = "a".repeat(129);
    let too_long_route = "r".repeat(121);
    let invalid_queries = [
        String::new(),
        "?format=xml".to_string(),
        "?format=JSON".to_string(),
        "?format=csv&limit=0".to_string(),
        "?format=csv&limit=50001".to_string(),
        "?format=csv&limit=abc".to_string(),
        "?format=csv&limit=-5".to_string(),
        "?format=json&from=bad".to_string(),
        "?format=json&to=bad".to_string(),
        "?format=json&from=2026-01-03T00:00:00Z&to=2026-01-02T00:00:00Z".to_string(),
        "?format=json&method=get".to_string(),
        "?format=json&method=TRACE".to_string(),
        "?format=json&status=99".to_string(),
        "?format=json&status=600".to_string(),
        "?format=json&status=abc".to_string(),
        format!("?format=csv&username={too_long_username}"),
        format!("?format=csv&route={too_long_route}"),
    ];
    for query in invalid_queries {
        let response = get(
            &app,
            &admin,
            &format!("/api/v1/admin/request-log/export{query}"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "bad_request", "{query}");
    }

    assert_no_audit_rows(&pool).await;
}
