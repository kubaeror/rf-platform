//! Policy tests for the disabled OpenAIP worker.
//!
//! OpenAIP is CC BY-NC 4.0 and pending legal review. The worker must refuse
//! cleanly, without opening a network connection or writing any external rows.

use blob_store::ManualImportStore;
use sqlx::PgPool;
use worker_runtime::{WorkerSource, run_once};

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn openaip_is_seeded_disabled_and_pending(pool: PgPool) {
    let source: (bool, String, String) = sqlx::query_as(
        "SELECT enabled, license_status, license FROM source_catalog WHERE key = 'OPENAIP'",
    )
    .fetch_one(&pool)
    .await
    .expect("OPENAIP source row");

    assert!(!source.0, "OPENAIP must stay disabled");
    assert_eq!(source.1, "pending");
    assert_eq!(source.2, "CC BY-NC 4.0");

    let worker: (bool, String) = sqlx::query_as(
        "SELECT enabled, fetch_mode FROM worker_catalog WHERE worker = 'openaip-worker'",
    )
    .fetch_one(&pool)
    .await
    .expect("openaip worker row");
    assert!(!worker.0);
    assert_eq!(worker.1, "HTTP_JSON");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn openaip_run_fails_policy_without_touching_the_database(pool: PgPool) {
    let store = ManualImportStore::in_memory();

    let error = run_once(&pool, &store, WorkerSource::OpenAip)
        .await
        .expect_err("a disabled source must fail");
    assert!(
        error.to_string().contains("disabled"),
        "unexpected error: {error}"
    );

    let budget_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fetch_budget WHERE source_key = 'OPENAIP'")
            .fetch_one(&pool)
            .await
            .expect("budget count");
    assert_eq!(budget_rows, 0, "no request may be attempted");

    let cache_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fetch_cache WHERE source_key = 'OPENAIP'")
            .fetch_one(&pool)
            .await
            .expect("cache count");
    assert_eq!(cache_rows, 0);

    let data_rows: (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_airports WHERE source = 'OPENAIP'),
                (SELECT count(*) FROM external_runways WHERE source = 'OPENAIP'),
                (SELECT count(*) FROM external_navaids WHERE source = 'OPENAIP'),
                (SELECT count(*) FROM external_airport_frequencies WHERE source = 'OPENAIP'),
                (SELECT count(*) FROM external_airspaces WHERE source = 'OPENAIP')",
    )
    .fetch_one(&pool)
    .await
    .expect("external row counts");
    assert_eq!(data_rows, (0, 0, 0, 0, 0));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn openaip_enabled_but_pending_still_fails_the_licence_gate(pool: PgPool) {
    sqlx::query("UPDATE source_catalog SET enabled = true WHERE key = 'OPENAIP'")
        .execute(&pool)
        .await
        .expect("enable source for the test");

    let store = ManualImportStore::in_memory();
    let error = run_once(&pool, &store, WorkerSource::OpenAip)
        .await
        .expect_err("pending licence must not run");
    assert!(
        error.to_string().contains("not approved"),
        "unexpected error: {error}"
    );

    let budget_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM fetch_budget WHERE source_key = 'OPENAIP'")
            .fetch_one(&pool)
            .await
            .expect("budget count");
    assert_eq!(budget_rows, 0);
}
