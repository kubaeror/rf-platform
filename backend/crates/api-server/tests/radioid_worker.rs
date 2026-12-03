mod common;

use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn radioid_source_and_worker_are_seeded(pool: PgPool) {
    let source: (bool, String, String, Option<String>) = sqlx::query_as(
        "SELECT enabled, license_status, acquisition_mode, bulk_source_url
         FROM source_catalog WHERE key = 'RADIOID'",
    )
    .fetch_one(&pool)
    .await
    .expect("radio source");
    assert!(source.0);
    assert_eq!(source.1, "approved");
    assert_eq!(source.2, "AUTO_BULK");
    assert_eq!(
        source.3.as_deref(),
        Some("https://database.radioid.net/static/user.csv")
    );

    let worker: (bool, String, String) = sqlx::query_as(
        "SELECT enabled, fetch_mode, data_category
         FROM worker_catalog WHERE worker = 'radioid'",
    )
    .fetch_one(&pool)
    .await
    .expect("radio worker");
    assert!(worker.0);
    assert_eq!(worker.1, "HTTP_CSV");
    assert_eq!(worker.2, "CALLSIGNS");
}
