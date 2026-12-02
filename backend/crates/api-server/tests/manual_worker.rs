//! Manual worker schema and seed tests.

mod common;

use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn manual_worker_schema_and_seed_exist(pool: PgPool) {
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name
         FROM information_schema.columns
         WHERE table_schema = 'public'
           AND table_name = 'manual_imports'
           AND column_name IN ('attempts', 'claimed_at')
         ORDER BY column_name",
    )
    .fetch_all(&pool)
    .await
    .expect("manual import claim columns");
    assert_eq!(columns, vec!["attempts", "claimed_at"]);

    let (enabled, license, worker_enabled): (bool, String, bool) = sqlx::query_as(
        "SELECT s.enabled, s.license_status, w.enabled
         FROM source_catalog s
         JOIN worker_catalog w ON w.source_key = s.key
         WHERE s.key = 'REPEATERBOOK' AND w.worker = 'repeaterbook'",
    )
    .fetch_one(&pool)
    .await
    .expect("repeaterbook source/worker");
    assert!(enabled);
    assert_eq!(license, "approved");
    assert!(worker_enabled);

    let index: bool = sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM pg_class WHERE relname = 'manual_imports_claim_idx'
         )",
    )
    .fetch_one(&pool)
    .await
    .expect("claim index");
    assert!(index);
}
