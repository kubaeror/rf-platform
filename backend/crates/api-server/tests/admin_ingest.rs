//! Admin ingest-run status endpoint tests.
//!
//! Run with a local Postgres and Redis:
//! `DATABASE_URL=... REDIS_URL=redis://127.0.0.1:6379 cargo test -p api-server --test admin_ingest -- --ignored`

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use api_server::admin::city_centroids::backfill_city_centroids;
use api_server::{Role, app};

use common::{CookieJar, body_json, login_as_admin, login_ok, request, seed_user, send, state};

const IP_ADMIN_INGEST: &str = "203.0.113.30";
const IP_NON_ADMIN_INGEST: &str = "203.0.113.31";
const IP_UNAUTH_INGEST: &str = "203.0.113.32";
const IP_PROGRESS_INGEST: &str = "203.0.113.33";
const IP_LEGACY_INGEST: &str = "203.0.113.34";
const IP_NEW_FORMAT_INGEST: &str = "203.0.113.36";
const IP_SENSITIVE_INGEST: &str = "203.0.113.35";
const IP_SORT_FIELDS: &str = "203.0.113.37";
const IP_SORT_PAGES: &str = "203.0.113.38";
const IP_SORT_INVALID: &str = "203.0.113.39";

/// The `resource_url` and `file_sha256` written by [`seed_run`]. Both values are
/// distinctive so a leak into the response body is easy to detect.
const RESOURCE_URL: &str = "https://ingest.example.test/private/source.zip";
const FILE_SHA256: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

struct SeedRun<'a> {
    source_type: &'a str,
    dataset_id: &'a str,
    snapshot_date: &'a str,
    status: &'a str,
    phase: &'a str,
    rows_read: i64,
    rows_total: Option<i64>,
    rows_processed: i64,
    error: Option<&'a str>,
    started_at: &'a str,
}

async fn seed_run(pool: &PgPool, run: SeedRun<'_>) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "INSERT INTO ingest_runs
             (source_type, dataset_id, snapshot_date, resource_url, file_sha256, status,
              phase, rows_read, rows_total, rows_processed,
              rows_inserted, rows_updated, rows_expired, error,
              started_at, finished_at, last_progress_at)
         VALUES ($1, $2, $3::date, $4, $5, $6, $7, $8, $9, $10, 1, 2, 3, $11, $12::timestamptz,
                 CASE WHEN $6 = 'RUNNING' THEN NULL ELSE $12::timestamptz + interval '5 minutes' END,
                 $12::timestamptz)
         RETURNING id",
    )
    .bind(run.source_type)
    .bind(run.dataset_id)
    .bind(run.snapshot_date)
    .bind(RESOURCE_URL)
    .bind(FILE_SHA256)
    .bind(run.status)
    .bind(run.phase)
    .bind(run.rows_read)
    .bind(run.rows_total)
    .bind(run.rows_processed)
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

/// Seeds a run whose counters are enough for the sorting tests, without
/// repeating every [`SeedRun`] field at each call site.
async fn seed_sort_run(
    pool: &PgPool,
    source_type: &str,
    status: &str,
    rows_read: i64,
    started_at: &str,
) -> i64 {
    seed_run(
        pool,
        SeedRun {
            source_type,
            dataset_id: "sort-run",
            snapshot_date: "2026-04-01",
            status,
            phase: if status == "RUNNING" {
                "DOWNLOAD"
            } else {
                "DONE"
            },
            rows_read,
            rows_total: Some(rows_read),
            rows_processed: rows_read,
            error: None,
            started_at,
        },
    )
    .await
}

async fn list_runs(app: &Router, jar: &CookieJar, ip: &str, query: &str) -> Value {
    let uri = if query.is_empty() {
        "/api/v1/admin/ingest-runs".to_string()
    } else {
        format!("/api/v1/admin/ingest-runs?{query}")
    };
    let response = send(app, request(Method::GET, &uri, ip, jar, false, None)).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    body_json(response).await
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
            phase: "DONE",
            rows_read: 100,
            rows_total: Some(100),
            rows_processed: 100,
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
            phase: "DONE",
            rows_read: 7,
            rows_total: Some(7),
            rows_processed: 7,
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
            phase: "DONE",
            rows_read: 42,
            rows_total: Some(42),
            rows_processed: 42,
            error: None,
            started_at: "2026-03-03T10:00:00Z",
        },
    )
    .await;

    sqlx::query("UPDATE ingest_runs SET rows_skipped = 9, rows_deduplicated = 4 WHERE id = $1")
        .bind(newest)
        .execute(&state.db)
        .await
        .expect("quality counters are seeded");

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
    assert_eq!(item["rows_skipped"], 9);
    assert_eq!(item["rows_deduplicated"], 4);
    assert_eq!(item["rows_inserted"], 1);
    assert_eq!(item["rows_updated"], 2);
    assert_eq!(item["rows_expired"], 3);
    assert_eq!(item["phase"], "DONE");
    assert_eq!(item["rows_total"], 42);
    assert_eq!(item["rows_processed"], 42);
    assert!(
        item["last_progress_at"]
            .as_str()
            .expect("last_progress_at")
            .starts_with("2026-03-03T10:00:00")
    );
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
async fn ingest_runs_expose_progress_fields(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_PROGRESS_INGEST,
        "progress-admin",
        "progress password",
    )
    .await;

    let running = seed_run(
        &state.db,
        SeedRun {
            source_type: "RRL",
            dataset_id: "rrl-2026-03-04",
            snapshot_date: "2026-03-04",
            status: "RUNNING",
            phase: "WRITE",
            rows_read: 150,
            rows_total: Some(100),
            rows_processed: 40,
            error: None,
            started_at: "2026-03-04T10:00:00Z",
        },
    )
    .await;

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/ingest-runs",
            IP_PROGRESS_INGEST,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(item_ids(&body), vec![running]);

    let item = &body["items"][0];
    assert_eq!(item["status"], "RUNNING");
    assert_eq!(item["phase"], "WRITE");
    assert_eq!(item["rows_read"], 150);
    assert_eq!(item["rows_total"], 100);
    assert_eq!(item["rows_processed"], 40);
    assert!(item["finished_at"].is_null());
    assert!(
        item["last_progress_at"]
            .as_str()
            .expect("last_progress_at")
            .starts_with("2026-03-04T10:00:00")
    );
    assert_no_sensitive_columns(&body);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn legacy_succeeded_run_is_normalized(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LEGACY_INGEST,
        "legacy-admin",
        "legacy password",
    )
    .await;

    let legacy = seed_run(
        &state.db,
        SeedRun {
            source_type: "PWP",
            dataset_id: "pwp-2026-03-05",
            snapshot_date: "2026-03-05",
            status: "SUCCEEDED",
            phase: "DOWNLOAD",
            rows_read: 25,
            rows_total: None,
            rows_processed: 0,
            error: None,
            started_at: "2026-03-05T10:00:00Z",
        },
    )
    .await;

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/ingest-runs",
            IP_LEGACY_INGEST,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(item_ids(&body), vec![legacy]);

    let item = &body["items"][0];
    assert_eq!(item["phase"], "DONE", "legacy DOWNLOAD success is DONE");
    assert_eq!(
        item["rows_processed"], 25,
        "legacy run without progress reports rows_read as processed"
    );
    assert!(item["rows_total"].is_null());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn new_format_succeeded_run_with_zero_total_is_not_normalized(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_NEW_FORMAT_INGEST,
        "new-format-admin",
        "new format password",
    )
    .await;

    let run = seed_run(
        &state.db,
        SeedRun {
            source_type: "PWP",
            dataset_id: "pwp-2026-03-07",
            snapshot_date: "2026-03-07",
            status: "SUCCEEDED",
            phase: "DONE",
            rows_read: 5,
            rows_total: Some(0),
            rows_processed: 0,
            error: None,
            started_at: "2026-03-07T10:00:00Z",
        },
    )
    .await;

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/ingest-runs",
            IP_NEW_FORMAT_INGEST,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(item_ids(&body), vec![run]);

    let item = &body["items"][0];
    assert_eq!(
        item["rows_total"], 0,
        "a recorded total marks a new-format run"
    );
    assert_eq!(
        item["rows_processed"], 0,
        "processing zero prepared rows must not be rewritten to rows_read"
    );
    assert_eq!(item["rows_read"], 5);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ingest_runs_never_expose_resource_url_or_sha(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SENSITIVE_INGEST,
        "sensitive-admin",
        "sensitive password",
    )
    .await;

    seed_run(
        &state.db,
        SeedRun {
            source_type: "RRL",
            dataset_id: "rrl-2026-03-06",
            snapshot_date: "2026-03-06",
            status: "SUCCEEDED",
            phase: "DONE",
            rows_read: 5,
            rows_total: Some(5),
            rows_processed: 5,
            error: None,
            started_at: "2026-03-06T10:00:00Z",
        },
    )
    .await;

    let response = send(
        &app,
        request(
            Method::GET,
            "/api/v1/admin/ingest-runs",
            IP_SENSITIVE_INGEST,
            &jar,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_no_sensitive_columns(&body);

    // The new progress fields must be present while the sensitive columns stay
    // absent from the serialized item.
    let item = &body["items"][0];
    for field in ["phase", "rows_total", "rows_processed", "last_progress_at"] {
        assert!(item.get(field).is_some(), "missing progress field {field}");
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

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ingest_runs_sort_by_each_field_and_direction(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SORT_FIELDS,
        "ingest-sort-admin",
        "ingest sort password",
    )
    .await;

    // Insert out of every sort order; ids are unique so the id tie-breaker is
    // deterministic for equal primary keys.
    let alpha = seed_sort_run(&state.db, "PWP", "FAILED", 10, "2026-04-01T10:00:00Z").await;
    let bravo = seed_sort_run(&state.db, "RRL", "SUCCEEDED", 300, "2026-04-02T10:00:00Z").await;
    let charlie = seed_sort_run(&state.db, "GSM", "RUNNING", 20, "2026-04-03T10:00:00Z").await;
    let delta = seed_sort_run(&state.db, "RRL", "SUCCEEDED", 100, "2026-04-04T10:00:00Z").await;

    let cases = [
        ("", vec![delta, charlie, bravo, alpha]),
        ("sort=started_at", vec![delta, charlie, bravo, alpha]),
        (
            "sort=started_at&order=desc",
            vec![delta, charlie, bravo, alpha],
        ),
        (
            "sort=started_at&order=asc",
            vec![alpha, bravo, charlie, delta],
        ),
        ("sort=", vec![delta, charlie, bravo, alpha]),
        ("sort=&order=", vec![delta, charlie, bravo, alpha]),
        // An order without a sort applies to the default started_at field.
        ("order=asc", vec![alpha, bravo, charlie, delta]),
        ("order=desc", vec![delta, charlie, bravo, alpha]),
        // Ties on the primary key break on id in the same direction.
        ("sort=source_type", vec![charlie, alpha, bravo, delta]),
        (
            "sort=source_type&order=desc",
            vec![delta, bravo, alpha, charlie],
        ),
        ("sort=status", vec![alpha, charlie, bravo, delta]),
        ("sort=status&order=desc", vec![delta, bravo, charlie, alpha]),
        ("sort=rows_read", vec![alpha, charlie, delta, bravo]),
        (
            "sort=rows_read&order=desc",
            vec![bravo, delta, charlie, alpha],
        ),
    ];

    for (query, expected) in cases {
        let body = list_runs(&app, &jar, IP_SORT_FIELDS, query).await;
        assert_eq!(body["total"], 4, "?{query}");
        assert_eq!(item_ids(&body), expected, "?{query}");
    }

    // Sorting composes with filters and pagination; total still counts every
    // matching row regardless of the page.
    let body = list_runs(
        &app,
        &jar,
        IP_SORT_FIELDS,
        "sort=rows_read&order=desc&status=SUCCEEDED",
    )
    .await;
    assert_eq!(body["total"], 2);
    assert_eq!(item_ids(&body), vec![bravo, delta]);

    let body = list_runs(
        &app,
        &jar,
        IP_SORT_FIELDS,
        "sort=rows_read&status=SUCCEEDED&limit=1&offset=1",
    )
    .await;
    assert_eq!(body["total"], 2);
    assert_eq!(body["limit"], 1);
    assert_eq!(body["offset"], 1);
    assert_eq!(item_ids(&body), vec![bravo]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ingest_runs_paginate_equal_started_at_without_gaps_or_repeats(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SORT_PAGES,
        "ingest-sort-pages-admin",
        "ingest sort pages password",
    )
    .await;

    // Every run shares a started_at, so the id tie-breaker alone defines the
    // order and pagination must not repeat or skip a row.
    let alpha = seed_sort_run(&state.db, "RRL", "SUCCEEDED", 50, "2026-05-01T10:00:00Z").await;
    let bravo = seed_sort_run(&state.db, "PWP", "SUCCEEDED", 10, "2026-05-01T10:00:00Z").await;
    let charlie = seed_sort_run(&state.db, "RRL", "FAILED", 30, "2026-05-01T10:00:00Z").await;
    let delta = seed_sort_run(&state.db, "GSM", "SUCCEEDED", 20, "2026-05-01T10:00:00Z").await;
    let echo = seed_sort_run(&state.db, "PWP", "SUCCEEDED", 40, "2026-05-01T10:00:00Z").await;

    let mut ascending = vec![alpha, bravo, charlie, delta, echo];
    ascending.sort_unstable();
    let mut descending = ascending.clone();
    descending.reverse();

    let cases: [(&str, &[i64]); 4] = [
        ("sort=started_at&order=asc", ascending.as_slice()),
        ("sort=started_at&order=desc", descending.as_slice()),
        (
            "sort=rows_read&order=asc",
            &[bravo, delta, charlie, echo, alpha],
        ),
        (
            "sort=rows_read&order=desc",
            &[alpha, echo, charlie, delta, bravo],
        ),
    ];

    for (query, expected) in cases {
        let mut paged = Vec::new();
        for offset in [0, 2, 4] {
            let body = list_runs(
                &app,
                &jar,
                IP_SORT_PAGES,
                &format!("{query}&limit=2&offset={offset}"),
            )
            .await;
            assert_eq!(body["total"], 5, "{query}");
            let page = item_ids(&body);
            assert_eq!(page.len(), if offset == 4 { 1 } else { 2 }, "{query}");
            paged.extend(page);
        }

        assert_eq!(
            paged.as_slice(),
            expected,
            "{query} must page every row exactly once"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ingest_runs_reject_unknown_sort_or_order(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SORT_INVALID,
        "ingest-sort-invalid-admin",
        "ingest sort invalid password",
    )
    .await;

    for sort in [
        "id",
        "started_at_desc",
        "ROWS_READ",
        "rows_read,status",
        "rows_read.asc",
    ] {
        let uri = format!("/api/v1/admin/ingest-runs?sort={sort}");
        let response = send(
            &app,
            request(Method::GET, &uri, IP_SORT_INVALID, &jar, false, None),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "bad_request", "{uri}");
        assert_eq!(
            body["error"]["message"],
            "sort must be one of started_at, source_type, status, rows_read",
            "{uri}"
        );
    }

    for order in ["ascending", "DESC", "0", "asc,desc"] {
        let uri = format!("/api/v1/admin/ingest-runs?sort=rows_read&order={order}");
        let response = send(
            &app,
            request(Method::GET, &uri, IP_SORT_INVALID, &jar, false, None),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "bad_request", "{uri}");
        assert_eq!(
            body["error"]["message"], "order must be one of asc, desc",
            "{uri}"
        );
    }
}

async fn seed_city_centroid(pool: &PgPool, name: &str, normalized_name: &str, lat: f64, lon: f64) {
    sqlx::query(
        "INSERT INTO city_centroids \
         (name, normalized_name, lat, lon, source_version, attribution) \
         VALUES ($1, $2, $3, $4, '2026-11-07', 'GeoNames, CC BY 4.0')",
    )
    .bind(name)
    .bind(normalized_name)
    .bind(lat)
    .bind(lon)
    .execute(pool)
    .await
    .expect("city centroid is seeded");
}

async fn seed_station(
    pool: &PgPool,
    station_name: &str,
    location_name: &str,
    location: Option<(f64, f64)>,
    precision: &str,
) -> Uuid {
    let business_key = Uuid::new_v4().simple().to_string();
    let row_hash = "a".repeat(64);
    sqlx::query_scalar(
        "INSERT INTO stations \
         (business_key, source_type, station_name, station_kind, location, \
          location_name, location_precision, row_hash) \
         VALUES ($1, 'RRL', $2, 'FB', \
                 CASE WHEN $3::float8 IS NULL THEN NULL \
                      ELSE ST_SetSRID(ST_MakePoint($4::float8, $3::float8), 4326)::geography END, \
                 $5, $6::location_precision, $7) \
         RETURNING id",
    )
    .bind(business_key)
    .bind(station_name)
    .bind(location.map(|(lat, _)| lat))
    .bind(location.map(|(_, lon)| lon))
    .bind(location_name)
    .bind(precision)
    .bind(row_hash)
    .fetch_one(pool)
    .await
    .expect("station is seeded")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn city_centroid_backfill_updates_only_city_only_rows(pool: PgPool) {
    seed_city_centroid(&pool, "Warszawa", "warszawa", 52.2297, 21.0122).await;
    seed_city_centroid(&pool, "Łódź", "lodz", 51.7706, 19.4740).await;
    seed_city_centroid(&pool, "Łódź", "lodz", 52.2545, 16.7423).await;

    let matching = seed_station(&pool, "Matching", "Warszawa", None, "UNKNOWN").await;
    let no_match = seed_station(&pool, "NoMatch", "Atlantyda", None, "UNKNOWN").await;
    let ambiguous = seed_station(&pool, "Ambiguous", "Łódź", None, "UNKNOWN").await;
    let exact = seed_station(&pool, "Exact", "Warszawa", Some((52.1, 21.1)), "EXACT").await;
    let unknown_with_location = seed_station(
        &pool,
        "UnknownWithLocation",
        "Warszawa",
        Some((52.2, 21.2)),
        "UNKNOWN",
    )
    .await;

    let counts = backfill_city_centroids(&pool, false, 2)
        .await
        .expect("backfill succeeds");
    assert_eq!(counts.candidates, 3);
    assert_eq!(counts.updated, 1);
    assert_eq!(counts.skipped, 2);

    let row: (Option<f64>, Option<f64>, String, String) = sqlx::query_as(
        "SELECT ST_Y(location::geometry)::float8, ST_X(location::geometry)::float8, \
                location_precision::text, row_hash \
         FROM stations WHERE id = $1",
    )
    .bind(matching)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.0, Some(52.2297));
    assert_eq!(row.1, Some(21.0122));
    assert_eq!(row.2, "CITY");
    assert_ne!(row.3, "a".repeat(64));

    let skipped: Vec<(Option<f64>, String)> = sqlx::query_as(
        "SELECT ST_Y(location::geometry)::float8, location_precision::text \
         FROM stations WHERE id = ANY($1) ORDER BY station_name",
    )
    .bind(vec![no_match, ambiguous])
    .fetch_all(&pool)
    .await
    .unwrap();
    for (latitude, precision) in skipped {
        assert_eq!(latitude, None);
        assert_eq!(precision, "UNKNOWN");
    }

    for untouched in [exact, unknown_with_location] {
        let (latitude, precision, row_hash): (Option<f64>, String, String) = sqlx::query_as(
            "SELECT ST_Y(location::geometry)::float8, location_precision::text, row_hash \
             FROM stations WHERE id = $1",
        )
        .bind(untouched)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(latitude.is_some());
        assert_ne!(precision, "CITY");
        assert_eq!(row_hash, "a".repeat(64));
    }

    let provenance: (Option<String>, Option<String>, Option<String>, Value) = sqlx::query_as(
        "SELECT source_record_id, source_dataset, source_license, raw \
         FROM station_sources WHERE station_id = $1",
    )
    .bind(matching)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(provenance.0, None);
    assert_eq!(provenance.1.as_deref(), Some("geonames-pl-cities"));
    assert_eq!(provenance.2.as_deref(), Some("CC BY 4.0"));
    assert_eq!(provenance.3["city_centroid"]["name"], "Warszawa");
    assert_eq!(provenance.3["city_centroid"]["version"], "2026-11-07");

    let second = backfill_city_centroids(&pool, false, 2)
        .await
        .expect("second backfill succeeds");
    // The two unmatched rows stay candidates by design; geocoding is
    // idempotent because no row is updated twice.
    assert_eq!(second.candidates, 2);
    assert_eq!(second.updated, 0);
    assert_eq!(second.skipped, 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn city_centroid_backfill_dry_run_does_not_write(pool: PgPool) {
    seed_city_centroid(&pool, "Kraków", "krakow", 50.0614, 19.9366).await;
    let station = seed_station(&pool, "DryRun", "Kraków", None, "UNKNOWN").await;

    let counts = backfill_city_centroids(&pool, true, 100)
        .await
        .expect("dry run succeeds");
    assert_eq!(counts.candidates, 1);
    assert_eq!(counts.updated, 1);
    assert_eq!(counts.skipped, 0);

    let (latitude, precision): (Option<f64>, String) = sqlx::query_as(
        "SELECT ST_Y(location::geometry)::float8, location_precision::text \
         FROM stations WHERE id = $1",
    )
    .bind(station)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(latitude, None);
    assert_eq!(precision, "UNKNOWN");
}
