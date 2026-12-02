use worker_runtime::manual::{claim_next, mark_failed, mark_succeeded};

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn claim_skips_non_uploaded_rows_and_increments_attempts(pool: sqlx::PgPool) {
    let user_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO users (username, password_hash, role)
         VALUES ('claim-user', 'x', 'admin') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("claim user");

    let uploaded: i64 = sqlx::query_scalar(
        "INSERT INTO manual_imports
             (source_key, filename, content_sha256, bytes, storage_key, uploaded_by, status, license_confirmed)
         VALUES ('REPEATERBOOK', 'a.csv', repeat('a', 64), 4, 'manual/a.csv', $1, 'UPLOADED', true)
         RETURNING id",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("uploaded row");

    let claimed = claim_next(&pool, "REPEATERBOOK").await.unwrap().unwrap();
    assert_eq!(claimed.id, uploaded);
    assert_eq!(claimed.attempts, 1);

    let second = claim_next(&pool, "REPEATERBOOK").await.unwrap();
    assert!(second.is_none(), "PARSING rows are not reclaimed");

    mark_failed(&pool, uploaded, "parse failed").await.unwrap();
    let status: String = sqlx::query_scalar("SELECT status FROM manual_imports WHERE id = $1")
        .bind(uploaded)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "FAILED");

    sqlx::query("UPDATE manual_imports SET status = 'UPLOADED' WHERE id = $1")
        .bind(uploaded)
        .execute(&pool)
        .await
        .unwrap();
    let again = claim_next(&pool, "REPEATERBOOK").await.unwrap().unwrap();
    assert_eq!(again.attempts, 2);
    mark_succeeded(&pool, uploaded).await.unwrap();
}
