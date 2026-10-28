//! Admin ingest-run status endpoint tests.
//!
//! Run with a local Postgres and Redis:
//! `DATABASE_URL=... REDIS_URL=redis://127.0.0.1:6379 cargo test -p api-server --test admin_ingest -- --ignored`

mod common;

use axum::http::{Method, StatusCode};
use serde_json::Value;
use sqlx::PgPool;

use api_server::{Role, app};

use common::{CookieJar, body_json, login_as_admin, login_ok, request, seed_user, send, state};

const IP_ADMIN_INGEST: &str = "203.0.113.30";
const IP_NON_ADMIN_INGEST: &str = "203.0.113.31";
const IP_UNAUTH_INGEST: &str = "203.0.113.32";

/// The `resource_url` and `file_sha256` written by [`seed_run`]. Both values are
/// distinctive so a leak into the response body is easy to detect.
const RESOURCE_URL: &str = "https://ingest.example.test/private/source.zip";
const FILE_SHA256: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

struct SeedRun<'a> {
    source_type: &'a str,
    dataset_id: &'a str,
    snapshot_date: &'a str,
    status: &'a str,
    rows_read: i64,
    error: Option<&'a str>,
    started_at: &'a str,
}

async fn seed_run(pool: &PgPool, run: SeedRun<'_>) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "INSERT INTO ingest_runs
             (source_type, dataset_id, snapshot_date, resource_url, file_sha256, status,
              rows_read, rows_inserted, rows_updated, rows_expired, error, started_at, finished_at)
         VALUES ($1, $2, $3::date, $4, $5, $6, $7, 1, 2, 3, $8, $9::timestamptz,
                 CASE WHEN $6 = 'RUNNING' THEN NULL ELSE $9::timestamptz + interval '5 minutes' END)
         RETURNING id",
    )
    .bind(run.source_type)
    .bind(run.dataset_id)
    .bind(run.snapshot_date)
    .bind(RESOURCE_URL)
    .bind(FILE_SHA256)
    .bind(run.status)
    .bind(run.rows_read)
    .bind(run.error)
    .bind(run.started_at)
    .fetch_one(pool)
    .await
    .expect("insert ingest run")
}

fn item_ids(body: &Value) -> Vec<i64> {
    body["items"]
        .as_array()
        .expect("items array")
        .iter()
        .map(|item| item["id"].as_i64().expect("id"))
        .collect()
}

fn assert_no_sensitive_columns(body: &Value) {
    let raw = body.to_string();
    for needle in ["resource_url", "file_sha256", RESOURCE_URL, FILE_SHA256] {
        assert!(
            !raw.contains(needle),
            "response must not expose {needle}: {raw}"
        );
    }

    for item in body["items"].as_array().expect("items array") {
        assert!(item.get("resource_url").is_none());
        assert!(item.get("file_sha256").is_none());
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn admin_lists_ingest_runs_with_filters_pagination_and_no_sensitive_columns(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_ADMIN_INGEST,
        "root",
        "root password",
    )
    .await;

    let older = seed_run(
        &state.db,
        SeedRun {
            source_type: "wykaz",
            dataset_id: "wykaz-2026-03-01",
            snapshot_date: "2026-03-01",
            status: "SUCCEEDED",
            rows_read: 100,
            error: None,
            started_at: "2026-03-01T10:00:00Z",
        },
    )
    .await;
    let failed = seed_run(
        &state.db,
        SeedRun {
            source_type: "wykaz",
            dataset_id: "wykaz-2026-03-02",
            snapshot_date: "2026-03-02",
            status: "FAILED",
            rows_read: 7,
            error: Some("download failed"),
            started_at: "2026-03-02T10:00:00Z",
        },
    )
    .await;
    let newest = seed_run(
        &state.db,
        SeedRun {
            source_type: "osm",
            dataset_id: "osm-poland",
            snapshot_date: "2026-03-03",
            status: "SUCCEEDED",
            rows_read: 42,
            error: None,
            started_at: "2026-03-03T10:00:00Z",
        },
    )
    .await;

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/ingest-runs",
            IP_ADMIN_INGEST,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 3);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
    assert_eq!(
        item_ids(&body),
        vec![newest, failed, older],
        "runs must be ordered by started_at descending"
    );

    let item = &body["items"][0];
    assert_eq!(item["source_type"], "osm");
    assert_eq!(item["dataset_id"], "osm-poland");
    assert_eq!(item["snapshot_date"], "2026-03-03");
    assert_eq!(item["status"], "SUCCEEDED");
    assert_eq!(item["rows_read"], 42);
    assert_eq!(item["rows_inserted"], 1);
    assert_eq!(item["rows_updated"], 2);
    assert_eq!(item["rows_expired"], 3);
    assert!(item["error"].is_null());
    assert!(
        item["started_at"]
            .as_str()
            .expect("started_at")
            .starts_with("2026-03-03T10:00:00")
    );
    assert!(
        item["finished_at"]
            .as_str()
            .expect("finished_at")
            .starts_with("2026-03-03T10:05:00")
    );

    let failed_item = &body["items"][1];
    assert_eq!(failed_item["status"], "FAILED");
    assert_eq!(failed_item["error"], "download failed");

    assert_no_sensitive_columns(&body);

    // Pagination keeps the same total and applies limit/offset.
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/ingest-runs?limit=2&offset=1",
            IP_ADMIN_INGEST,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 3);
    assert_eq!(body["limit"], 2);
    assert_eq!(body["offset"], 1);
    assert_eq!(item_ids(&body), vec![failed, older]);

    // Status filter.
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/ingest-runs?status=SUCCEEDED",
            IP_ADMIN_INGEST,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 2);
    assert_eq!(item_ids(&body), vec![newest, older]);
    assert_no_sensitive_columns(&body);

    // Source-type filter.
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/ingest-runs?source_type=wykaz",
            IP_ADMIN_INGEST,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 2);
    assert_eq!(item_ids(&body), vec![failed, older]);

    // Both filters combine.
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/ingest-runs?status=SUCCEEDED&source_type=wykaz",
            IP_ADMIN_INGEST,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 1);
    assert_eq!(item_ids(&body), vec![older]);

    // A filter combination with no matches is an empty page, not an error.
    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/ingest-runs?status=FAILED&source_type=osm",
            IP_ADMIN_INGEST,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 0);
    assert!(item_ids(&body).is_empty());

    // Unknown status values are rejected rather than silently ignored.
    for query in ["status=done", "status=succeeded"] {
        let response = send(
            &app,
            request(
                Method::GET,
                &format!("/api/v1/admin/ingest-runs?{query}"),
                IP_ADMIN_INGEST,
                &jar,
                false,
                None,
            ),
        )
        .await;
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "query {query} must be rejected"
        );
        assert_eq!(body_json(response).await["error"]["code"], "bad_request");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ingest_runs_require_admin_and_authentication(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    seed_user(&state.db, "alice", "alice password", Role::User, true).await;

    let mut jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut jar,
        IP_NON_ADMIN_INGEST,
        "alice",
        "alice password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/ingest-runs",
            IP_NON_ADMIN_INGEST,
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
            Method::GET,
            "/api/v1/admin/ingest-runs",
            IP_UNAUTH_INGEST,
            &CookieJar::default(),
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}
