//! Manual import inbox and upload API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test manual_imports -- --ignored`

mod common;

use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn manual_import_schema_and_seed_exist(pool: PgPool) {
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name
         FROM information_schema.columns
         WHERE table_schema = 'public'
           AND table_name = 'source_catalog'
           AND column_name IN ('acquisition_mode', 'manual_file_types', 'manual_max_bytes')
         ORDER BY column_name",
    )
    .fetch_all(&pool)
    .await
    .expect("source acquisition columns");
    assert_eq!(
        columns,
        vec!["acquisition_mode", "manual_file_types", "manual_max_bytes"]
    );

    let license_confirmed: bool = sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1
             FROM information_schema.columns
             WHERE table_schema = 'public'
               AND table_name = 'manual_imports'
               AND column_name = 'license_confirmed'
         )",
    )
    .fetch_one(&pool)
    .await
    .expect("manual_imports license_confirmed");
    assert!(license_confirmed);

    let modes: Vec<(String, String)> = sqlx::query_as(
        "SELECT key, acquisition_mode
         FROM source_catalog
         WHERE key IN ('RRL', 'BRANDMEISTER', 'REPEATERBOOK', 'KRRIT')
         ORDER BY key",
    )
    .fetch_all(&pool)
    .await
    .expect("seeded acquisition modes");

    assert_eq!(
        modes,
        vec![
            ("BRANDMEISTER".to_string(), "AUTO_BULK".to_string()),
            ("KRRIT".to_string(), "MANUAL_ONLY".to_string()),
            ("REPEATERBOOK".to_string(), "SEMI_MANUAL".to_string()),
            ("RRL".to_string(), "AUTO_BULK".to_string()),
        ]
    );

    let freshness: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM source_freshness
         WHERE source_key IN ('REPEATERBOOK', 'KRRIT')",
    )
    .fetch_one(&pool)
    .await
    .expect("manual source freshness");
    assert_eq!(freshness, 2);
}

use axum::Router;
use axum::body::Body;
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE, COOKIE};
use axum::http::{Method, Request, StatusCode};
use axum::response::Response;
use bytes::Bytes;
use uuid::Uuid;

use api_server::{AppState, manual_store::ManualImportStore};
use common::{body_json, body_text, login_as_admin, send, state};

const IP_UPLOAD: &str = "203.0.113.201";
const IP_GATE: &str = "203.0.113.202";
const IP_HISTORY: &str = "203.0.113.203";
const IP_POLICY: &str = "203.0.113.204";
const IP_FILTER: &str = "203.0.113.205";
const IP_ANON: &str = "203.0.113.206";

fn state_with_store(pool: PgPool) -> AppState {
    let mut state = state(pool);
    state.manual_store = ManualImportStore::in_memory();
    state
}

fn multipart_body(
    boundary: &str,
    filename: &str,
    content_type: &str,
    bytes: &[u8],
    license_confirmed: Option<bool>,
) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n\
             Content-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(b"\r\n");

    if let Some(confirmed) = license_confirmed {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            b"Content-Disposition: form-data; name=\"license_confirmed\"\r\n\r\n",
        );
        body.extend_from_slice(if confirmed { b"true" } else { b"false" });
        body.extend_from_slice(b"\r\n");
    }

    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    body
}

fn multipart_request(
    uri: &str,
    ip: &str,
    jar: Option<&common::CookieJar>,
    body: Vec<u8>,
    boundary: &str,
) -> Request<Body> {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header("x-forwarded-for", ip)
        .header(
            CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        );

    if let Some(jar) = jar {
        if let Some(cookies) = jar.cookie_header() {
            builder = builder.header(COOKIE, cookies);
        }
        if let Some(csrf) = jar.csrf() {
            builder = builder.header("x-csrf-token", csrf);
        }
    }

    builder.body(Body::from(body)).expect("multipart request")
}

#[allow(clippy::too_many_arguments)]
async fn upload(
    app: &Router,
    source: &str,
    jar: &common::CookieJar,
    ip: &str,
    filename: &str,
    content_type: &str,
    bytes: &[u8],
    license_confirmed: Option<bool>,
) -> Response {
    let boundary = "rf-test-boundary";
    let body = multipart_body(boundary, filename, content_type, bytes, license_confirmed);
    send(
        app,
        multipart_request(
            &format!("/api/v1/admin/manual-imports/{source}/upload"),
            ip,
            Some(jar),
            body,
            boundary,
        ),
    )
    .await
}

async fn get(app: &Router, uri: &str, jar: &common::CookieJar, ip: &str) -> Response {
    send(app, common::request(Method::GET, uri, ip, jar, false, None)).await
}

async fn insert_import(
    pool: &PgPool,
    source_key: &str,
    filename: &str,
    status: &str,
    storage_key: &str,
    uploaded_by: Uuid,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO manual_imports
             (source_key, filename, content_sha256, bytes, content_type,
              storage_key, uploaded_by, status, license_confirmed)
         VALUES ($1, $2, $3, 4, 'text/csv', $4, $5, $6, true)
         RETURNING id",
    )
    .bind(source_key)
    .bind(filename)
    .bind("a".repeat(64))
    .bind(storage_key)
    .bind(uploaded_by)
    .bind(status)
    .fetch_one(pool)
    .await
    .expect("insert manual import")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn upload_requires_admin_and_license_confirmation(pool: PgPool) {
    let state = state_with_store(pool);
    let app = api_server::app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_UPLOAD,
        "manual-upload",
        "manual upload password",
    )
    .await;

    let anonymous = send(
        &app,
        multipart_request(
            "/api/v1/admin/manual-imports/REPEATERBOOK/upload",
            IP_ANON,
            None,
            multipart_body(
                "rf-test-boundary",
                "a.csv",
                "text/csv",
                b"a,b\n",
                Some(true),
            ),
            "rf-test-boundary",
        ),
    )
    .await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

    let missing = upload(
        &app,
        "REPEATERBOOK",
        &jar,
        IP_UPLOAD,
        "a.csv",
        "text/csv",
        b"a,b\n",
        None,
    )
    .await;
    assert_eq!(missing.status(), StatusCode::BAD_REQUEST);

    let refused = upload(
        &app,
        "REPEATERBOOK",
        &jar,
        IP_UPLOAD,
        "a.csv",
        "text/csv",
        b"a,b\n",
        Some(false),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);

    let empty = upload(
        &app,
        "REPEATERBOOK",
        &jar,
        IP_UPLOAD,
        "a.csv",
        "text/csv",
        b"",
        Some(true),
    )
    .await;
    assert_eq!(empty.status(), StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn upload_rejects_non_manual_source_and_bad_extension(pool: PgPool) {
    let state = state_with_store(pool);
    let app = api_server::app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_GATE,
        "manual-gate",
        "manual gate password",
    )
    .await;

    let non_manual = upload(
        &app,
        "RRL",
        &jar,
        IP_GATE,
        "a.csv",
        "text/csv",
        b"a,b\n",
        Some(true),
    )
    .await;
    assert_eq!(non_manual.status(), StatusCode::CONFLICT);

    let bad_extension = upload(
        &app,
        "REPEATERBOOK",
        &jar,
        IP_GATE,
        "a.exe",
        "application/octet-stream",
        b"MZ",
        Some(true),
    )
    .await;
    assert_eq!(bad_extension.status(), StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn upload_creates_object_and_inbox_row_then_lists_and_downloads(pool: PgPool) {
    let state = state_with_store(pool.clone());
    let app = api_server::app(state.clone());
    let (jar, admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_HISTORY,
        "manual-history",
        "manual history password",
    )
    .await;

    let bytes = b"callsign,frequency\nSQ1ABC,145.500\n";
    let response = upload(
        &app,
        "REPEATERBOOK",
        &jar,
        IP_HISTORY,
        "repeaters.csv",
        "text/csv",
        bytes,
        Some(true),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = body_json(response).await;
    assert_eq!(body["status"], "UPLOADED");
    assert_eq!(body["source_key"], "REPEATERBOOK");
    assert_eq!(body["filename"], "repeaters.csv");
    assert_eq!(body["license_confirmed"], true);
    assert_eq!(body["uploaded_by"], admin_id.to_string());

    let storage_key: String =
        sqlx::query_scalar("SELECT storage_key FROM manual_imports WHERE id = $1")
            .bind(body["id"].as_i64().unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(storage_key.starts_with("manual/REPEATERBOOK/"));
    assert_eq!(
        state.manual_store.get(&storage_key).await.unwrap(),
        Bytes::copy_from_slice(bytes)
    );

    let list = get(
        &app,
        "/api/v1/admin/manual-imports?source=REPEATERBOOK",
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(list.status(), StatusCode::OK);
    let list = body_json(list).await;
    assert_eq!(list["total"], 1);
    assert_eq!(list["imports"][0]["filename"], "repeaters.csv");

    let download = get(
        &app,
        &format!(
            "/api/v1/admin/manual-imports/{}/download",
            body["id"].as_i64().unwrap()
        ),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(download.status(), StatusCode::OK);
    assert_eq!(
        download.headers().get(CONTENT_DISPOSITION).unwrap(),
        "attachment; filename=\"repeaters.csv\""
    );
    assert_eq!(body_text(download).await.as_bytes(), bytes);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn retry_accepts_only_failed_and_delete_removes_failed_object(pool: PgPool) {
    let state = state_with_store(pool.clone());
    let app = api_server::app(state.clone());
    let (jar, admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_HISTORY,
        "manual-retry",
        "manual retry password",
    )
    .await;

    let storage_key = "manual/REPEATERBOOK/2026-12-02/hash/repeaters.csv";
    state
        .manual_store
        .put(storage_key, Bytes::from_static(b"a,b\n"))
        .await
        .unwrap();
    let failed_id = insert_import(
        &pool,
        "REPEATERBOOK",
        "repeaters.csv",
        "FAILED",
        storage_key,
        admin_id,
    )
    .await;

    let retry = send(
        &app,
        common::request(
            Method::POST,
            &format!("/api/v1/admin/manual-imports/{failed_id}/retry"),
            IP_HISTORY,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(retry.status(), StatusCode::OK);
    assert_eq!(body_json(retry).await["status"], "UPLOADED");

    sqlx::query("UPDATE manual_imports SET status = 'FAILED' WHERE id = $1")
        .bind(failed_id)
        .execute(&pool)
        .await
        .unwrap();

    let delete = send(
        &app,
        common::request(
            Method::DELETE,
            &format!("/api/v1/admin/manual-imports/{failed_id}"),
            IP_HISTORY,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(delete.status(), StatusCode::NO_CONTENT);
    assert!(state.manual_store.get(storage_key).await.is_err());

    let succeeded_id = insert_import(
        &pool,
        "REPEATERBOOK",
        "ok.csv",
        "SUCCEEDED",
        "manual/REPEATERBOOK/2026-12-02/hash/ok.csv",
        admin_id,
    )
    .await;
    for method in [Method::POST, Method::DELETE] {
        let uri = if method == Method::POST {
            format!("/api/v1/admin/manual-imports/{succeeded_id}/retry")
        } else {
            format!("/api/v1/admin/manual-imports/{succeeded_id}")
        };
        let response = send(
            &app,
            common::request(method, &uri, IP_HISTORY, &jar, true, None),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn upload_rejects_oversized_file_using_source_policy(pool: PgPool) {
    let state = state_with_store(pool.clone());
    let app = api_server::app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_POLICY,
        "manual-policy",
        "manual policy password",
    )
    .await;

    sqlx::query(
        "INSERT INTO source_catalog
             (key, name, category, license_status, auth_mode, key_free,
              acquisition_mode, manual_file_types, manual_max_bytes)
         VALUES ('SMALL_MANUAL', 'Small manual', 'EXTERNAL_STATIC',
                 'approved', 'FREE_NO_KEY', true, 'SEMI_MANUAL',
                 ARRAY['csv'], 8)",
    )
    .execute(&pool)
    .await
    .unwrap();

    let response = upload(
        &app,
        "SMALL_MANUAL",
        &jar,
        IP_POLICY,
        "a.csv",
        "text/csv",
        b"123456789",
        Some(true),
    )
    .await;
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn manual_import_list_filters_by_source_status_and_filename(pool: PgPool) {
    let state = state_with_store(pool.clone());
    let app = api_server::app(state.clone());
    let (jar, admin_id) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_FILTER,
        "manual-filter",
        "manual filter password",
    )
    .await;

    insert_import(
        &pool,
        "REPEATERBOOK",
        "alpha.csv",
        "FAILED",
        "manual/REPEATERBOOK/2026-12-02/hash/alpha.csv",
        admin_id,
    )
    .await;
    insert_import(
        &pool,
        "KRRIT",
        "beta.pdf",
        "UPLOADED",
        "manual/KRRIT/2026-12-02/hash/beta.pdf",
        admin_id,
    )
    .await;

    let by_source = get(
        &app,
        "/api/v1/admin/manual-imports?source=KRRIT",
        &jar,
        IP_FILTER,
    )
    .await;
    assert_eq!(body_json(by_source).await["total"], 1);

    let by_status = get(
        &app,
        "/api/v1/admin/manual-imports?status=FAILED",
        &jar,
        IP_FILTER,
    )
    .await;
    let by_status = body_json(by_status).await;
    assert_eq!(by_status["total"], 1);
    assert_eq!(by_status["imports"][0]["filename"], "alpha.csv");

    let by_filename = get(&app, "/api/v1/admin/manual-imports?q=beta", &jar, IP_FILTER).await;
    let by_filename = body_json(by_filename).await;
    assert_eq!(by_filename["total"], 1);
    assert_eq!(by_filename["imports"][0]["source_key"], "KRRIT");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn duplicate_uploads_keep_independent_objects(pool: PgPool) {
    let state = state_with_store(pool.clone());
    let app = api_server::app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_HISTORY,
        "manual-duplicate",
        "manual duplicate password",
    )
    .await;

    let bytes = b"callsign,frequency\nSQ1ABC,145.500\n";
    let first = upload(
        &app,
        "REPEATERBOOK",
        &jar,
        IP_HISTORY,
        "repeaters.csv",
        "text/csv",
        bytes,
        Some(true),
    )
    .await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let first_id = body_json(first).await["id"].as_i64().unwrap();

    let second = upload(
        &app,
        "REPEATERBOOK",
        &jar,
        IP_HISTORY,
        "repeaters.csv",
        "text/csv",
        bytes,
        Some(true),
    )
    .await;
    assert_eq!(second.status(), StatusCode::CREATED);
    let second_id = body_json(second).await["id"].as_i64().unwrap();

    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT storage_key FROM manual_imports
         WHERE id IN ($1, $2) ORDER BY id",
    )
    .bind(first_id)
    .bind(second_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_ne!(
        keys[0], keys[1],
        "identical uploads must not share one mutable object"
    );

    sqlx::query("UPDATE manual_imports SET status = 'FAILED' WHERE id = $1")
        .bind(first_id)
        .execute(&pool)
        .await
        .unwrap();
    let delete = send(
        &app,
        common::request(
            Method::DELETE,
            &format!("/api/v1/admin/manual-imports/{first_id}"),
            IP_HISTORY,
            &jar,
            true,
            None,
        ),
    )
    .await;
    assert_eq!(delete.status(), StatusCode::NO_CONTENT);

    assert!(state.manual_store.get(&keys[0]).await.is_err());
    assert_eq!(
        state.manual_store.get(&keys[1]).await.unwrap(),
        Bytes::copy_from_slice(bytes)
    );
    let download = get(
        &app,
        &format!("/api/v1/admin/manual-imports/{second_id}/download"),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(download.status(), StatusCode::OK);
    assert_eq!(body_text(download).await.as_bytes(), bytes);
}
