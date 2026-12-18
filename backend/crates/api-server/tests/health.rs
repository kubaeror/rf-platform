use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use api_server::{AppState, app};

#[tokio::test]
async fn health_returns_ok() {
    let response = app(AppState::for_test())
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&body[..], br#"{"status":"ok"}"#);
}

/// Readiness uses its own single-connection pool, so a saturated request pool
/// cannot turn `/ready` into a 503 and trigger a deploy rollback.
#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ready_uses_dedicated_pool_while_request_pool_is_saturated(pool: sqlx::PgPool) {
    let options = pool.connect_options().clone();
    let busy_pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(std::time::Duration::from_millis(100))
        .connect_with((*options).clone())
        .await
        .expect("busy request pool");
    let _held_connection = busy_pool
        .acquire()
        .await
        .expect("hold the only request-pool connection");

    let mut state = AppState::for_test_with_db(pool.clone());
    state.db = busy_pool;

    let response = app(state)
        .oneshot(
            Request::builder()
                .uri("/ready")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(
        response.status(),
        StatusCode::OK,
        "readiness must not depend on the request pool"
    );
}

#[tokio::test]
async fn ready_returns_503_when_dependencies_are_down() {
    let response = app(AppState::for_test_unreachable())
        .oneshot(
            Request::builder()
                .uri("/ready")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}

/// Readiness must fail when the database schema is behind the binary, even
/// though PostgreSQL and Redis are reachable.
///
/// `#[sqlx::test]` creates an isolated database, migrates it to the current
/// version, and drops it afterwards, so the deleted migration row never leaks
/// into another test or the shared development database.
#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ready_rejects_old_schema(pool: sqlx::PgPool) {
    let version: Option<i64> =
        sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations WHERE success")
            .fetch_one(&pool)
            .await
            .expect("read applied migration version");
    assert_eq!(
        version,
        Some(api_server::EXPECTED_SCHEMA_VERSION),
        "the test database must be migrated to the expected schema version"
    );

    // Positive control: with the migration row still present, readiness must
    // return 200. Without this, a broken test setup could fail the negative
    // case for an unrelated reason.
    let response = app(AppState::for_test_with_db(pool.clone()))
        .oneshot(
            Request::builder()
                .uri("/ready")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "a migrated database with reachable Redis must report ready before the delete"
    );

    sqlx::query("DELETE FROM _sqlx_migrations WHERE version = $1")
        .bind(api_server::EXPECTED_SCHEMA_VERSION)
        .execute(&pool)
        .await
        .expect("delete the latest migration row");

    let response = app(AppState::for_test_with_db(pool))
        .oneshot(
            Request::builder()
                .uri("/ready")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&body[..], br#"{"status":"not_ready"}"#);
}
