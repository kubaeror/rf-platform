use blob_store::ManualImportStore;
use worker_runtime::{WorkerSource, run_once};

async fn seed_user(pool: &sqlx::PgPool) -> uuid::Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (username, password_hash, role)
         VALUES ('run-user', 'x', 'admin') RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disabled_source_refuses_before_claiming(pool: sqlx::PgPool) {
    let user = seed_user(&pool).await;
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'REPEATERBOOK'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO manual_imports
             (source_key, filename, content_sha256, bytes, storage_key, uploaded_by, status, license_confirmed)
         VALUES ('REPEATERBOOK', 'a.csv', repeat('a', 64), 4, 'manual/a.csv', $1, 'UPLOADED', true)",
    )
    .bind(user)
    .execute(&pool)
    .await
    .unwrap();

    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::RepeaterBook)
        .await
        .expect_err("disabled source must fail");
    assert!(error.to_string().contains("disabled"));

    let status: String = sqlx::query_scalar("SELECT status FROM manual_imports")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "UPLOADED", "disallowed runs never claim");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn empty_inbox_records_a_successful_heartbeat_and_run(pool: sqlx::PgPool) {
    let store = ManualImportStore::in_memory();
    let result = run_once(&pool, &store, WorkerSource::RepeaterBook)
        .await
        .unwrap();
    assert!(result.is_none());

    let (status, seen): (String, i64) = sqlx::query_as(
        "SELECT status, items_seen FROM worker_heartbeats WHERE worker = 'repeaterbook'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "OK");
    assert_eq!(seen, 0);
    let runs: i64 =
        sqlx::query_scalar("SELECT count(*) FROM worker_runs WHERE worker = 'repeaterbook'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(runs, 1);
}
