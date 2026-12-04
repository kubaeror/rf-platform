//! Phase C3 / C1 seed and migration regression tests.
//!
//! Run with a local PostGIS database:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p api-server --test phase_c_seeds -- --ignored`

use chrono::{Duration, Utc};
use sqlx::PgPool;

const MIGRATION: &str = include_str!("../../../migrations/0027_phase_c3_aviation.sql");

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
