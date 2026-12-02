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
