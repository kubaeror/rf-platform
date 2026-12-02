//! Source catalog, freshness, and admin source API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test sources -- --ignored`

mod common;

use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn fetch_runtime_tables_and_freshness_seed_exist(pool: PgPool) {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name
         FROM information_schema.tables
         WHERE table_schema = 'public'
           AND table_name IN ('fetch_cache', 'fetch_budget', 'source_freshness')
         ORDER BY table_name",
    )
    .fetch_all(&pool)
    .await
    .expect("fetch runtime tables");

    assert_eq!(
        tables,
        vec!["fetch_budget", "fetch_cache", "source_freshness"]
    );

    let catalog_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM source_catalog")
        .fetch_one(&pool)
        .await
        .expect("source catalog count");
    let freshness_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM source_freshness")
        .fetch_one(&pool)
        .await
        .expect("source freshness count");

    assert_eq!(
        freshness_rows, catalog_rows,
        "every catalog source gets a freshness row"
    );

    let freshness: String =
        sqlx::query_scalar("SELECT data_freshness FROM source_freshness WHERE source_key = 'RRL'")
            .fetch_one(&pool)
            .await
            .expect("RRL freshness");
    assert_eq!(freshness, "DAILY");
}
