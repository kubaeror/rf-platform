//! Phase C3 / C1 seed and migration regression tests.
//!
//! Run with a local PostGIS database:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p api-server --test phase_c_seeds -- --ignored`

use chrono::{Duration, Utc};
use sqlx::PgPool;

const MIGRATION: &str = include_str!("../../../migrations/0027_phase_c3_aviation.sql");
const C4_MIGRATION: &str = include_str!("../../../migrations/0028_phase_c4_satellites.sql");

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn osm_budget_migration_caps_a_legacy_week_long_retry(pool: PgPool) {
    assert!(
        MIGRATION.contains("UPDATE fetch_budget"),
        "0027 must update the existing OSM budget row"
    );
    assert!(
        MIGRATION.contains("LEAST(COALESCE(next_allowed_at, now()), now() + interval '1 hour')"),
        "0027 must cap a legacy next_allowed_at to one hour"
    );

    let (refresh_interval, daily_budget): (i32, i32) = sqlx::query_as(
        "SELECT refresh_interval_secs, daily_budget
         FROM source_catalog WHERE key = 'OSM'",
    )
    .fetch_one(&pool)
    .await
    .expect("OSM source policy");

    assert_eq!(refresh_interval, 3_600, "OSM retries hourly");
    assert_eq!(daily_budget, 50);

    // Recreate the production state: the worker had already inserted a budget
    // row with the old weekly interval and a next attempt roughly seven days
    // ahead. The migration statements must cap both values.
    sqlx::query(
        "INSERT INTO fetch_budget
             (source_key, daily_limit, used_today, window_started_at,
              min_interval_secs, last_request_at, next_allowed_at)
         VALUES ('OSM', 50, 1, now(), 604800, now(), now() + interval '7 days')
         ON CONFLICT (source_key) DO UPDATE SET
             daily_limit = EXCLUDED.daily_limit,
             min_interval_secs = EXCLUDED.min_interval_secs,
             last_request_at = EXCLUDED.last_request_at,
             next_allowed_at = EXCLUDED.next_allowed_at",
    )
    .execute(&pool)
    .await
    .expect("legacy budget row");

    let statements: Vec<&str> = MIGRATION
        .split(';')
        .filter(|statement| statement.contains("UPDATE fetch_budget"))
        .collect();
    assert_eq!(
        statements.len(),
        2,
        "the migration updates the interval and caps next_allowed_at"
    );
    for statement in statements {
        sqlx::raw_sql(sqlx::AssertSqlSafe(statement.trim().to_string()))
            .execute(&pool)
            .await
            .expect("migration budget statement");
    }

    let (min_interval, next_allowed): (i32, chrono::DateTime<Utc>) = sqlx::query_as(
        "SELECT min_interval_secs, next_allowed_at
         FROM fetch_budget WHERE source_key = 'OSM'",
    )
    .fetch_one(&pool)
    .await
    .expect("OSM budget after migration statements");

    assert_eq!(min_interval, 3_600);
    assert!(
        next_allowed <= Utc::now() + Duration::hours(1),
        "next_allowed_at must be at most one hour ahead, found {next_allowed}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn c4_satellite_catalog_sources_and_workers_are_seeded(pool: PgPool) {
    assert!(
        C4_MIGRATION.contains("CREATE TABLE satellites"),
        "0028 must create the satellite catalog"
    );
    assert!(
        C4_MIGRATION.contains("CREATE TABLE satellite_transponders"),
        "0028 must create the transponder catalog"
    );

    let schema: i64 =
        sqlx::query_scalar("SELECT COALESCE(max(version), 0) FROM _sqlx_migrations WHERE success")
            .fetch_one(&pool)
            .await
            .expect("schema version");
    assert!(schema >= 28, "the satellite migration must be applied");

    let celestrak: (String, String, bool, String, i32, i32, i32, String) = sqlx::query_as(
        "SELECT category, license, enabled, license_status,
                refresh_interval_secs, daily_budget, stale_after_secs, confidence
         FROM source_catalog WHERE key = 'CELESTRAK'",
    )
    .fetch_one(&pool)
    .await
    .expect("CELESTRAK source");
    assert_eq!(celestrak.0, "EXTERNAL_STATIC");
    assert_eq!(celestrak.1, "USSF GP public data; CelesTrak usage policy");
    assert!(celestrak.2);
    assert_eq!(celestrak.3, "approved");
    assert_eq!(celestrak.4, 21_600);
    assert_eq!(celestrak.5, 4);
    assert_eq!(celestrak.6, 43_200);
    assert_eq!(celestrak.7, "HIGH");

    let satnogs: (String, String, bool, String, i32, i32, i32, String) = sqlx::query_as(
        "SELECT category, license, enabled, license_status,
                refresh_interval_secs, daily_budget, stale_after_secs, confidence
         FROM source_catalog WHERE key = 'SATNOGS'",
    )
    .fetch_one(&pool)
    .await
    .expect("SATNOGS source");
    assert_eq!(satnogs.0, "EXTERNAL_STATIC");
    assert_eq!(satnogs.1, "CC BY-SA 4.0");
    assert!(satnogs.2);
    assert_eq!(satnogs.3, "approved");
    assert_eq!(satnogs.4, 86_400);
    assert_eq!(satnogs.5, 4);
    assert_eq!(satnogs.6, 129_600);
    assert_eq!(satnogs.7, "MEDIUM");

    let workers: Vec<(String, String, String, bool)> = sqlx::query_as(
        "SELECT worker, data_category, fetch_mode, enabled
         FROM worker_catalog
         WHERE worker IN ('celestrak-worker', 'satnogs-worker')
         ORDER BY worker",
    )
    .fetch_all(&pool)
    .await
    .expect("satellite workers");
    assert_eq!(
        workers,
        vec![
            (
                "celestrak-worker".to_string(),
                "SATELLITES".to_string(),
                "HTTP_CSV".to_string(),
                true
            ),
            (
                "satnogs-worker".to_string(),
                "SATELLITES".to_string(),
                "HTTP_JSON".to_string(),
                true
            ),
        ]
    );
}
