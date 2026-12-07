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

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn uploaded_repeaterbook_csv_is_parsed_and_upserted(pool: sqlx::PgPool) {
    let user = seed_user(&pool).await;
    let store = ManualImportStore::in_memory();
    let csv = b"callsign,frequency,input_frequency,ctcss,mode,name,latitude,longitude\nSQ1ABC,145.500,145.100,88.5,FM,SQ1ABC repeater,53.4285,14.5528\n";
    let storage_key = "manual/REPEATERBOOK/2026-12-02/hash/file.csv";
    store
        .put(storage_key, bytes::Bytes::from_static(csv))
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO manual_imports
             (source_key, filename, content_sha256, bytes, storage_key, uploaded_by, status, license_confirmed)
         VALUES ('REPEATERBOOK', 'repeaters.csv', repeat('a', 64), $1, $2, $3, 'UPLOADED', true)",
    )
    .bind(csv.len() as i64)
    .bind(storage_key)
    .bind(user)
    .execute(&pool)
    .await
    .unwrap();

    let stats = run_once(&pool, &store, WorkerSource::RepeaterBook)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.seen, 1);
    assert_eq!(stats.changed, 1);

    let status: String = sqlx::query_scalar("SELECT status FROM manual_imports")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "SUCCEEDED");
    let site: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_sites WHERE source = 'REPEATERBOOK'),
                (SELECT count(*) FROM external_site_channels)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(site, (1, 1));
    let heartbeat: String =
        sqlx::query_scalar("SELECT status FROM worker_heartbeats WHERE worker = 'repeaterbook'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(heartbeat, "OK");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn malformed_upload_fails_without_writing_external_rows(pool: sqlx::PgPool) {
    let user = seed_user(&pool).await;
    let store = ManualImportStore::in_memory();
    let storage_key = "manual/REPEATERBOOK/2026-12-02/hash/bad.csv";
    store
        .put(storage_key, bytes::Bytes::from_static(b"not,a,repeater\n"))
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO manual_imports
             (source_key, filename, content_sha256, bytes, storage_key, uploaded_by, status, license_confirmed)
         VALUES ('REPEATERBOOK', 'bad.csv', repeat('b', 64), 15, $1, $2, 'UPLOADED', true)",
    )
    .bind(storage_key)
    .bind(user)
    .execute(&pool)
    .await
    .unwrap();

    let error = run_once(&pool, &store, WorkerSource::RepeaterBook)
        .await
        .expect_err("malformed upload must fail");
    assert!(error.to_string().contains("callsign"));

    let (status, error): (String, Option<String>) =
        sqlx::query_as("SELECT status, error FROM manual_imports")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status, "FAILED");
    assert!(error.is_some());
    let sites: i64 = sqlx::query_scalar("SELECT count(*) FROM external_sites")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sites, 0);
    let heartbeat: String =
        sqlx::query_scalar("SELECT status FROM worker_heartbeats WHERE worker = 'repeaterbook'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(heartbeat, "FAILED");
}
