//! Admin SLO/data-health endpoint tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test slo -- --ignored`

mod common;

use api_server::db::backup_runs::{
    BACKUP_RPO_HOURS, BACKUP_STALE_AFTER_SECS, RECENT_BACKUP_RUNS_LIMIT,
};
use api_server::db::slo::{
    INGEST_WINDOW_HOURS, RECENT_FAILURES_LIMIT, SOURCE_STALE_AFTER_FALLBACK_SECS, load_slo,
};
use api_server::{Role, app as build_app};
use axum::Router;
use axum::http::header::CACHE_CONTROL;
use axum::http::{Method, StatusCode};
use chrono::{DateTime, Duration, TimeZone, Utc};
use serde_json::Value;
use sqlx::PgPool;

use common::{CookieJar, body_json, login_as_admin, login_ok, request, seed_user, send, state};

const IP_JSON: &str = "203.0.113.221";
const IP_USER: &str = "203.0.113.222";
const IP_UNAUTH: &str = "203.0.113.223";

fn fixed_now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 14, 12, 0, 0)
        .single()
        .expect("valid fixed timestamp")
}

async fn disable_all_sources(pool: &PgPool) {
    sqlx::query("UPDATE source_catalog SET enabled = false")
        .execute(pool)
        .await
        .expect("disable seeded sources");
}

async fn insert_source(
    pool: &PgPool,
    key: &str,
    name: &str,
    enabled: bool,
    license_status: &str,
    stale_after_secs: Option<i32>,
) {
    sqlx::query(
        "INSERT INTO source_catalog
             (key, name, category, enabled, license_status, data_freshness,
              stale_after_secs)
         VALUES ($1, $2, 'UKE_PL', $3, $4, 'DAILY', $5)",
    )
    .bind(key)
    .bind(name)
    .bind(enabled)
    .bind(license_status)
    .bind(stale_after_secs)
    .execute(pool)
    .await
    .expect("insert source catalog row");
}

async fn set_freshness(
    pool: &PgPool,
    source_key: &str,
    last_success_at: Option<DateTime<Utc>>,
    last_attempt_at: Option<DateTime<Utc>>,
    stale_after_secs: Option<i64>,
) {
    sqlx::query(
        "INSERT INTO source_freshness
             (source_key, last_success_at, last_attempt_at, stale_after_secs)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (source_key) DO UPDATE SET
             last_success_at = EXCLUDED.last_success_at,
             last_attempt_at = EXCLUDED.last_attempt_at,
             stale_after_secs = EXCLUDED.stale_after_secs",
    )
    .bind(source_key)
    .bind(last_success_at)
    .bind(last_attempt_at)
    .bind(stale_after_secs)
    .execute(pool)
    .await
    .expect("upsert source freshness row");
}

async fn clear_workers(pool: &PgPool) {
    sqlx::query("DELETE FROM worker_runs")
        .execute(pool)
        .await
        .expect("clear worker runs");
    sqlx::query("DELETE FROM worker_heartbeats")
        .execute(pool)
        .await
        .expect("clear worker heartbeats");
    sqlx::query("DELETE FROM worker_catalog")
        .execute(pool)
        .await
        .expect("clear worker catalog");
}

async fn insert_worker_catalog(pool: &PgPool, worker: &str) {
    sqlx::query(
        "INSERT INTO worker_catalog
             (worker, category, data_category, worker_kind, fetch_mode,
              deployment_kind, health_mode, priority, enabled)
         VALUES ($1, 'DERIVED', 'ANALYTICS', 'DERIVED', 'COMPUTE', 'service',
                 'interval', 10, true)",
    )
    .bind(worker)
    .execute(pool)
    .await
    .expect("insert worker catalog row");
}

#[allow(clippy::too_many_arguments)]
async fn insert_heartbeat(
    pool: &PgPool,
    worker: &str,
    status: &str,
    expected_interval_secs: Option<i32>,
    last_started_at: Option<DateTime<Utc>>,
    last_finished_at: Option<DateTime<Utc>>,
    last_success_at: Option<DateTime<Utc>>,
    last_error: Option<&str>,
) {
    sqlx::query(
        "INSERT INTO worker_heartbeats
             (worker, status, expected_interval_secs, last_started_at,
              last_finished_at, last_success_at, last_error, items_seen,
              items_changed)
         VALUES ($1, $2, $3, $4, $5, $6, $7, 0, 0)",
    )
    .bind(worker)
    .bind(status)
    .bind(expected_interval_secs)
    .bind(last_started_at)
    .bind(last_finished_at)
    .bind(last_success_at)
    .bind(last_error)
    .execute(pool)
    .await
    .expect("insert worker heartbeat");
}

async fn insert_ingest_run(
    pool: &PgPool,
    source_type: &str,
    status: &str,
    snapshot_date: Option<&str>,
    started_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
    error: Option<&str>,
) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "INSERT INTO ingest_runs
             (source_type, snapshot_date, status, error, started_at,
              finished_at, last_progress_at)
         VALUES ($1, $2::date, $3, $4, $5, $6, $5)
         RETURNING id",
    )
    .bind(source_type)
    .bind(snapshot_date)
    .bind(status)
    .bind(error)
    .bind(started_at)
    .bind(finished_at)
    .fetch_one(pool)
    .await
    .expect("insert ingest run")
}

#[allow(clippy::too_many_arguments)]
async fn insert_backup_run(
    pool: &PgPool,
    kind: &str,
    status: &str,
    started_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
    size_bytes: Option<i64>,
    error: Option<&str>,
) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "INSERT INTO backup_runs
             (backup_kind, status, started_at, finished_at, size_bytes, error)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id",
    )
    .bind(kind)
    .bind(status)
    .bind(started_at)
    .bind(finished_at)
    .bind(size_bytes)
    .bind(error)
    .fetch_one(pool)
    .await
    .expect("insert backup run")
}

fn row_by_key<'a>(rows: &'a [Value], field: &str, value: &str) -> &'a Value {
    rows.iter()
        .find(|row| row[field] == value)
        .unwrap_or_else(|| panic!("missing {field}={value} in {rows:?}"))
}

fn assert_close(actual: &Value, expected: f64) {
    let value = actual.as_f64().expect("numeric percentage");
    assert!(
        (value - expected).abs() < 1e-9,
        "expected {expected}, got {value}"
    );
}

fn parse_timestamp(value: &Value) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(value.as_str().expect("timestamp string"))
        .expect("valid RFC3339 timestamp")
        .with_timezone(&Utc)
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn slo_load_classifies_sources_workers_and_ingest_from_injected_now(pool: PgPool) {
    let now = fixed_now();

    // Sources: 8 monitored enabled+approved rows (2 fresh, 4 stale, 2 untried).
    disable_all_sources(&pool).await;

    insert_source(
        &pool,
        "SLO_FRESH_RUNTIME",
        "Fresh runtime threshold",
        true,
        "approved",
        Some(1800),
    )
    .await;
    set_freshness(
        &pool,
        "SLO_FRESH_RUNTIME",
        Some(now - Duration::seconds(1800)),
        Some(now - Duration::seconds(1800)),
        Some(3600),
    )
    .await;

    insert_source(
        &pool,
        "SLO_FRESH_CATALOG",
        "Fresh catalog threshold",
        true,
        "approved",
        Some(1800),
    )
    .await;
    set_freshness(
        &pool,
        "SLO_FRESH_CATALOG",
        Some(now - Duration::seconds(600)),
        Some(now - Duration::seconds(600)),
        None,
    )
    .await;

    insert_source(
        &pool,
        "SLO_STALE_RUNTIME",
        "Stale runtime threshold",
        true,
        "approved",
        None,
    )
    .await;
    set_freshness(
        &pool,
        "SLO_STALE_RUNTIME",
        Some(now - Duration::seconds(3601)),
        Some(now - Duration::seconds(3601)),
        Some(3600),
    )
    .await;

    insert_source(
        &pool,
        "SLO_STALE_CATALOG",
        "Stale catalog threshold",
        true,
        "approved",
        Some(1800),
    )
    .await;
    set_freshness(
        &pool,
        "SLO_STALE_CATALOG",
        Some(now - Duration::seconds(1801)),
        Some(now - Duration::seconds(1801)),
        None,
    )
    .await;

    insert_source(
        &pool,
        "SLO_STALE_FALLBACK",
        "Stale fallback threshold",
        true,
        "approved",
        None,
    )
    .await;
    set_freshness(
        &pool,
        "SLO_STALE_FALLBACK",
        Some(now - Duration::seconds(SOURCE_STALE_AFTER_FALLBACK_SECS + 1)),
        Some(now - Duration::seconds(SOURCE_STALE_AFTER_FALLBACK_SECS + 1)),
        None,
    )
    .await;

    insert_source(
        &pool,
        "SLO_STALE_NO_SUCCESS",
        "Stale without success",
        true,
        "approved",
        None,
    )
    .await;
    set_freshness(
        &pool,
        "SLO_STALE_NO_SUCCESS",
        None,
        Some(now - Duration::seconds(60)),
        Some(3600),
    )
    .await;

    insert_source(
        &pool,
        "SLO_UNTRIED_ROW",
        "Untried freshness row",
        true,
        "approved",
        None,
    )
    .await;
    set_freshness(&pool, "SLO_UNTRIED_ROW", None, None, None).await;

    insert_source(
        &pool,
        "SLO_UNTRIED_NO_ROW",
        "Untried without freshness row",
        true,
        "approved",
        None,
    )
    .await;

    insert_source(
        &pool,
        "SLO_DISABLED",
        "Disabled source",
        false,
        "approved",
        Some(3600),
    )
    .await;
    set_freshness(
        &pool,
        "SLO_DISABLED",
        Some(now - Duration::seconds(30)),
        Some(now - Duration::seconds(30)),
        None,
    )
    .await;

    insert_source(
        &pool,
        "SLO_PENDING",
        "Pending license source",
        true,
        "pending",
        Some(3600),
    )
    .await;
    set_freshness(
        &pool,
        "SLO_PENDING",
        Some(now - Duration::seconds(30)),
        Some(now - Duration::seconds(30)),
        None,
    )
    .await;

    // Workers: same catalog+heartbeat set/health evaluation as /admin/workers.
    clear_workers(&pool).await;

    insert_worker_catalog(&pool, "slo-healthy-ok").await;
    insert_heartbeat(
        &pool,
        "slo-healthy-ok",
        "OK",
        Some(60),
        Some(now - Duration::seconds(31)),
        Some(now - Duration::seconds(30)),
        Some(now - Duration::seconds(30)),
        None,
    )
    .await;

    insert_worker_catalog(&pool, "slo-healthy-boundary").await;
    insert_heartbeat(
        &pool,
        "slo-healthy-boundary",
        "OK",
        Some(120),
        Some(now - Duration::seconds(310)),
        Some(now - Duration::seconds(300)),
        Some(now - Duration::seconds(300)),
        None,
    )
    .await;

    insert_worker_catalog(&pool, "slo-unhealthy-stale").await;
    insert_heartbeat(
        &pool,
        "slo-unhealthy-stale",
        "OK",
        Some(60),
        Some(now - Duration::seconds(200)),
        Some(now - Duration::seconds(181)),
        Some(now - Duration::seconds(181)),
        None,
    )
    .await;

    insert_worker_catalog(&pool, "slo-unhealthy-failed-first").await;
    insert_heartbeat(
        &pool,
        "slo-unhealthy-failed-first",
        "FAILED",
        Some(60),
        Some(now - Duration::seconds(120)),
        Some(now - Duration::seconds(60)),
        None,
        Some("invalid token"),
    )
    .await;

    insert_worker_catalog(&pool, "slo-never-run").await;

    insert_worker_catalog(&pool, "slo-unknown-running-first").await;
    insert_heartbeat(
        &pool,
        "slo-unknown-running-first",
        "RUNNING",
        Some(60),
        Some(now - Duration::seconds(60)),
        None,
        None,
        None,
    )
    .await;

    // Heartbeat-only worker with no declared cadence and no catalog row.
    insert_heartbeat(
        &pool,
        "slo-unknown-no-interval",
        "OK",
        None,
        Some(now - Duration::seconds(31)),
        Some(now - Duration::seconds(30)),
        Some(now - Duration::seconds(30)),
        None,
    )
    .await;

    // Ingest: 9 runs inside the 24 h window and 1 outside it.
    sqlx::query("DELETE FROM ingest_runs")
        .execute(&pool)
        .await
        .expect("clear ingest runs");

    insert_ingest_run(
        &pool,
        "RRL",
        "SUCCEEDED",
        Some("2026-12-14"),
        now - Duration::hours(1),
        Some(now - Duration::minutes(50)),
        None,
    )
    .await;
    insert_ingest_run(
        &pool,
        "PWP",
        "SUCCEEDED",
        Some("2026-12-13"),
        now - Duration::hours(INGEST_WINDOW_HOURS),
        Some(now - Duration::hours(INGEST_WINDOW_HOURS) + Duration::minutes(5)),
        None,
    )
    .await;

    let oldest_failure = insert_ingest_run(
        &pool,
        "OLDEST",
        "FAILED",
        Some("2026-12-12"),
        now - Duration::hours(23),
        Some(now - Duration::hours(22)),
        Some("oldest failure"),
    )
    .await;
    let failure_2 = insert_ingest_run(
        &pool,
        "FAIL2",
        "FAILED",
        None,
        now - Duration::hours(20),
        Some(now - Duration::hours(19)),
        Some("failure 2"),
    )
    .await;
    let failure_3 = insert_ingest_run(
        &pool,
        "FAIL3",
        "FAILED",
        Some("2026-12-10"),
        now - Duration::hours(15),
        Some(now - Duration::hours(14)),
        Some("failure 3"),
    )
    .await;
    let failure_4 = insert_ingest_run(
        &pool,
        "FAIL4",
        "FAILED",
        Some("2026-12-11"),
        now - Duration::hours(10),
        Some(now - Duration::hours(9)),
        Some("failure 4"),
    )
    .await;
    let failure_5 = insert_ingest_run(
        &pool,
        "FAIL5",
        "FAILED",
        Some("2026-12-12"),
        now - Duration::hours(5),
        Some(now - Duration::hours(4)),
        None,
    )
    .await;
    let failure_6 = insert_ingest_run(
        &pool,
        "FAIL6",
        "FAILED",
        Some("2026-12-13"),
        now - Duration::hours(2),
        Some(now - Duration::hours(1)),
        Some("failure 6"),
    )
    .await;
    insert_ingest_run(
        &pool,
        "RUNNING_SOURCE",
        "RUNNING",
        Some("2026-12-14"),
        now - Duration::minutes(30),
        None,
        None,
    )
    .await;

    // Outside the 24 h window: neither counted nor listed as recent failure.
    insert_ingest_run(
        &pool,
        "OUTSIDE",
        "FAILED",
        Some("2026-12-01"),
        now - Duration::hours(INGEST_WINDOW_HOURS + 1),
        Some(now - Duration::hours(INGEST_WINDOW_HOURS) + Duration::minutes(10)),
        Some("outside window"),
    )
    .await;

    let snapshot = load_slo(&pool, now).await.expect("load slo");
    let value = serde_json::to_value(&snapshot).expect("serialize slo");

    assert_eq!(parse_timestamp(&value["generated_at"]), now);
    assert_eq!(value["generated_at"], "2026-12-14T12:00:00Z");

    // --- sources ------------------------------------------------------------
    let sources = &value["sources"];
    assert_eq!(sources["total"], 8);
    assert_eq!(sources["fresh"], 2);
    assert_eq!(sources["stale"], 4);
    assert_eq!(sources["untried"], 2);
    assert_close(&sources["fresh_percent"], 25.0);

    let source_rows = sources["rows"].as_array().expect("source rows");
    assert_eq!(source_rows.len(), 8);

    let fresh_runtime = row_by_key(source_rows, "source_key", "SLO_FRESH_RUNTIME");
    assert_eq!(fresh_runtime["name"], "Fresh runtime threshold");
    assert_eq!(fresh_runtime["state"], "FRESH");
    assert_eq!(fresh_runtime["stale_after_secs"], 3600);
    assert_eq!(fresh_runtime["age_seconds"], 1800);
    assert_eq!(
        parse_timestamp(&fresh_runtime["last_success_at"]),
        now - Duration::seconds(1800)
    );

    let fresh_catalog = row_by_key(source_rows, "source_key", "SLO_FRESH_CATALOG");
    assert_eq!(fresh_catalog["state"], "FRESH");
    assert_eq!(fresh_catalog["stale_after_secs"], 1800);
    assert_eq!(fresh_catalog["age_seconds"], 600);

    let stale_runtime = row_by_key(source_rows, "source_key", "SLO_STALE_RUNTIME");
    assert_eq!(stale_runtime["state"], "STALE");
    assert_eq!(stale_runtime["stale_after_secs"], 3600);
    assert_eq!(stale_runtime["age_seconds"], 3601);

    let stale_catalog = row_by_key(source_rows, "source_key", "SLO_STALE_CATALOG");
    assert_eq!(stale_catalog["state"], "STALE");
    assert_eq!(stale_catalog["stale_after_secs"], 1800);
    assert_eq!(stale_catalog["age_seconds"], 1801);

    let stale_fallback = row_by_key(source_rows, "source_key", "SLO_STALE_FALLBACK");
    assert_eq!(stale_fallback["state"], "STALE");
    assert_eq!(
        stale_fallback["stale_after_secs"],
        SOURCE_STALE_AFTER_FALLBACK_SECS
    );
    assert_eq!(stale_fallback["stale_after_secs"], 2_592_000);

    let stale_no_success = row_by_key(source_rows, "source_key", "SLO_STALE_NO_SUCCESS");
    assert_eq!(stale_no_success["state"], "STALE");
    assert!(stale_no_success["last_success_at"].is_null());
    assert!(stale_no_success["age_seconds"].is_null());
    assert_eq!(stale_no_success["stale_after_secs"], 3600);

    let untried_row = row_by_key(source_rows, "source_key", "SLO_UNTRIED_ROW");
    assert_eq!(untried_row["state"], "UNTRIED");
    assert!(untried_row["last_success_at"].is_null());
    assert!(untried_row["age_seconds"].is_null());
    assert_eq!(untried_row["stale_after_secs"], 2_592_000);

    let untried_no_row = row_by_key(source_rows, "source_key", "SLO_UNTRIED_NO_ROW");
    assert_eq!(untried_no_row["state"], "UNTRIED");
    assert!(untried_no_row["last_success_at"].is_null());
    assert!(untried_no_row["age_seconds"].is_null());

    assert!(
        source_rows
            .iter()
            .all(|row| row["source_key"] != "SLO_DISABLED" && row["source_key"] != "SLO_PENDING"),
        "disabled and pending sources must be excluded"
    );

    // --- workers ------------------------------------------------------------
    let workers = &value["workers"];
    assert_eq!(workers["total"], 7);
    assert_eq!(workers["healthy"], 2);
    assert_eq!(workers["unhealthy"], 2);
    assert_eq!(workers["unknown"], 3);
    assert_close(&workers["healthy_percent"], 2.0 / 7.0 * 100.0);

    let worker_rows = workers["rows"].as_array().expect("worker rows");
    assert_eq!(worker_rows.len(), 7);

    let healthy_ok = row_by_key(worker_rows, "worker", "slo-healthy-ok");
    assert_eq!(healthy_ok["state"], "HEALTHY");
    assert_eq!(healthy_ok["healthy"], true);
    assert_eq!(healthy_ok["expected_interval_secs"], 60);
    assert_eq!(healthy_ok["age_seconds"], 30);

    let healthy_boundary = row_by_key(worker_rows, "worker", "slo-healthy-boundary");
    assert_eq!(healthy_boundary["state"], "HEALTHY");
    assert_eq!(healthy_boundary["healthy"], true);
    assert_eq!(healthy_boundary["expected_interval_secs"], 120);
    assert_eq!(healthy_boundary["age_seconds"], 300);

    let unhealthy_stale = row_by_key(worker_rows, "worker", "slo-unhealthy-stale");
    assert_eq!(unhealthy_stale["state"], "UNHEALTHY");
    assert_eq!(unhealthy_stale["healthy"], false);
    assert_eq!(unhealthy_stale["age_seconds"], 181);

    let unhealthy_failed = row_by_key(worker_rows, "worker", "slo-unhealthy-failed-first");
    assert_eq!(unhealthy_failed["state"], "UNHEALTHY");
    assert_eq!(unhealthy_failed["healthy"], false);
    assert!(unhealthy_failed["last_success_at"].is_null());
    assert!(unhealthy_failed["age_seconds"].is_null());

    let never_run = row_by_key(worker_rows, "worker", "slo-never-run");
    assert_eq!(never_run["state"], "NEVER_RUN");
    assert!(never_run["healthy"].is_null());
    assert!(never_run["last_success_at"].is_null());
    assert!(never_run["age_seconds"].is_null());
    assert_eq!(never_run["expected_interval_secs"], 0);

    let running_first = row_by_key(worker_rows, "worker", "slo-unknown-running-first");
    assert_eq!(running_first["state"], "UNKNOWN");
    assert!(running_first["healthy"].is_null());

    let no_interval = row_by_key(worker_rows, "worker", "slo-unknown-no-interval");
    assert_eq!(no_interval["state"], "UNKNOWN");
    assert!(no_interval["healthy"].is_null());
    assert_eq!(no_interval["expected_interval_secs"], 0);
    assert_eq!(no_interval["age_seconds"], 30);

    // --- ingest -------------------------------------------------------------
    let ingest = &value["ingest"];
    assert_eq!(ingest["window_hours"], 24);
    assert_eq!(ingest["total_runs"], 9);
    assert_eq!(ingest["succeeded"], 2);
    assert_eq!(ingest["failed"], 6);
    assert_eq!(ingest["running"], 1);
    assert_close(&ingest["success_percent"], 25.0);

    let failures = ingest["recent_failures"]
        .as_array()
        .expect("recent failures");
    assert_eq!(failures.len(), RECENT_FAILURES_LIMIT as usize);
    let failure_ids: Vec<i64> = failures
        .iter()
        .map(|failure| failure["id"].as_i64().expect("failure id"))
        .collect();
    assert_eq!(
        failure_ids,
        vec![failure_6, failure_5, failure_4, failure_3, failure_2],
        "five newest FAILED runs in the window, newest first"
    );
    assert!(!failure_ids.contains(&oldest_failure));
    assert!(
        failures
            .iter()
            .all(|failure| failure["source_type"] != "OUTSIDE"),
        "failures outside the 24 h window must not be listed"
    );

    let newest = &failures[0];
    assert_eq!(newest["source_type"], "FAIL6");
    assert_eq!(newest["snapshot_date"], "2026-12-13");
    assert_eq!(
        parse_timestamp(&newest["finished_at"]),
        now - Duration::hours(1)
    );
    assert_eq!(newest["error"], "failure 6");
    assert!(failures[4]["snapshot_date"].is_null());
    assert!(failures[1]["error"].is_null());

    // Only safe admin-model fields are exposed on failures.
    let mut keys: Vec<&str> = newest
        .as_object()
        .expect("failure object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec!["error", "finished_at", "id", "snapshot_date", "source_type"]
    );

    // The response never exposes ingest resource metadata or raw payloads.
    let serialized = value.to_string();
    for forbidden in ["resource_url", "file_sha256", "last_error", "raw"] {
        assert!(
            !serialized.contains(forbidden),
            "SLO response must not expose {forbidden}: {serialized}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn slo_empty_data_returns_zero_counts_and_null_percentages(pool: PgPool) {
    let now = fixed_now();

    disable_all_sources(&pool).await;
    clear_workers(&pool).await;
    sqlx::query("DELETE FROM ingest_runs")
        .execute(&pool)
        .await
        .expect("clear ingest runs");

    let snapshot = load_slo(&pool, now).await.expect("load slo");
    let value = serde_json::to_value(&snapshot).expect("serialize slo");

    assert_eq!(value["sources"]["total"], 0);
    assert_eq!(value["sources"]["fresh"], 0);
    assert_eq!(value["sources"]["stale"], 0);
    assert_eq!(value["sources"]["untried"], 0);
    assert!(value["sources"]["fresh_percent"].is_null());
    assert_eq!(value["sources"]["rows"], Value::Array(vec![]));

    assert_eq!(value["workers"]["total"], 0);
    assert_eq!(value["workers"]["healthy"], 0);
    assert_eq!(value["workers"]["unhealthy"], 0);
    assert_eq!(value["workers"]["unknown"], 0);
    assert!(value["workers"]["healthy_percent"].is_null());
    assert_eq!(value["workers"]["rows"], Value::Array(vec![]));

    assert_eq!(value["ingest"]["window_hours"], 24);
    assert_eq!(value["ingest"]["total_runs"], 0);
    assert_eq!(value["ingest"]["succeeded"], 0);
    assert_eq!(value["ingest"]["failed"], 0);
    assert_eq!(value["ingest"]["running"], 0);
    assert!(value["ingest"]["success_percent"].is_null());
    assert_eq!(value["ingest"]["recent_failures"], Value::Array(vec![]));

    let backups = &value["backups"];
    assert_eq!(backups["rpo_hours"], BACKUP_RPO_HOURS);
    assert_eq!(backups["stale_after_secs"], BACKUP_STALE_AFTER_SECS);
    assert!(backups["postgis"].is_null());
    assert!(backups["seaweedfs"].is_null());
    assert_eq!(backups["recent_runs"], Value::Array(vec![]));
}

async fn get(app: &Router, jar: &CookieJar, ip: &str) -> axum::response::Response {
    send(
        app,
        request(Method::GET, "/api/v1/admin/slo", ip, jar, false, None),
    )
    .await
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn slo_endpoint_requires_admin_and_returns_backend_shape(pool: PgPool) {
    let state = state(pool.clone());
    let app = build_app(state.clone());

    // Unauthenticated: 401.
    let response = get(&app, &CookieJar::default(), IP_UNAUTH).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // Regular user: 403.
    seed_user(&state.db, "slo-user", "slo user password", Role::User, true).await;
    let mut user_jar = CookieJar::default();
    let response = login_ok(
        &state,
        &app,
        &mut user_jar,
        IP_USER,
        "slo-user",
        "slo user password",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = get(&app, &user_jar, IP_USER).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // Admin: 200 JSON with no-store cache header and the exact top-level shape.
    let (admin_jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_JSON,
        "slo-admin",
        "slo admin password",
    )
    .await;
    let response = get(&app, &admin_jar, IP_JSON).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let body = body_json(response).await;

    let mut top_level: Vec<&str> = body
        .as_object()
        .expect("top-level object")
        .keys()
        .map(String::as_str)
        .collect();
    top_level.sort_unstable();
    assert_eq!(
        top_level,
        vec!["backups", "generated_at", "ingest", "sources", "workers"]
    );

    let mut sources_keys: Vec<&str> = body["sources"]
        .as_object()
        .expect("sources object")
        .keys()
        .map(String::as_str)
        .collect();
    sources_keys.sort_unstable();
    assert_eq!(
        sources_keys,
        vec![
            "fresh",
            "fresh_percent",
            "rows",
            "stale",
            "total",
            "untried"
        ]
    );

    let mut workers_keys: Vec<&str> = body["workers"]
        .as_object()
        .expect("workers object")
        .keys()
        .map(String::as_str)
        .collect();
    workers_keys.sort_unstable();
    assert_eq!(
        workers_keys,
        vec![
            "healthy",
            "healthy_percent",
            "rows",
            "total",
            "unhealthy",
            "unknown"
        ]
    );

    let mut ingest_keys: Vec<&str> = body["ingest"]
        .as_object()
        .expect("ingest object")
        .keys()
        .map(String::as_str)
        .collect();
    ingest_keys.sort_unstable();
    assert_eq!(
        ingest_keys,
        vec![
            "failed",
            "recent_failures",
            "running",
            "succeeded",
            "success_percent",
            "total_runs",
            "window_hours"
        ]
    );
    assert_eq!(body["ingest"]["window_hours"], 24);

    let mut backups_keys: Vec<&str> = body["backups"]
        .as_object()
        .expect("backups object")
        .keys()
        .map(String::as_str)
        .collect();
    backups_keys.sort_unstable();
    assert_eq!(
        backups_keys,
        vec![
            "postgis",
            "recent_runs",
            "rpo_hours",
            "seaweedfs",
            "stale_after_secs"
        ]
    );
    assert_eq!(body["backups"]["rpo_hours"], 24);
    assert_eq!(body["backups"]["stale_after_secs"], 93_600);
    assert!(body["backups"]["postgis"].is_null());
    assert!(body["backups"]["seaweedfs"].is_null());
    assert_eq!(body["backups"]["recent_runs"], Value::Array(vec![]));

    // Read-only GET must not create audit rows.
    let audit_count: i64 = sqlx::query_scalar("SELECT count(*) FROM admin_audit_log")
        .fetch_one(&pool)
        .await
        .expect("audit count");
    assert_eq!(audit_count, 0);

    // Basic consistency of the seeded database snapshot.
    let sources_total = body["sources"]["total"].as_i64().expect("sources total");
    assert_eq!(
        sources_total,
        body["sources"]["fresh"].as_i64().unwrap()
            + body["sources"]["stale"].as_i64().unwrap()
            + body["sources"]["untried"].as_i64().unwrap()
    );
    let workers_total = body["workers"]["total"].as_i64().expect("workers total");
    assert_eq!(
        workers_total,
        body["workers"]["healthy"].as_i64().unwrap()
            + body["workers"]["unhealthy"].as_i64().unwrap()
            + body["workers"]["unknown"].as_i64().unwrap()
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn slo_load_uses_injected_now_for_deterministic_worker_ages(pool: PgPool) {
    // A regression guard that `load_slo(pool, now)` does not depend on `Utc::now()`.
    let now = fixed_now();
    clear_workers(&pool).await;
    insert_worker_catalog(&pool, "slo-fixed-age").await;
    insert_heartbeat(
        &pool,
        "slo-fixed-age",
        "OK",
        Some(60),
        Some(now - Duration::seconds(10)),
        Some(now - Duration::seconds(5)),
        Some(now - Duration::seconds(5)),
        None,
    )
    .await;

    let snapshot = load_slo(&pool, now).await.expect("load slo");
    let value = serde_json::to_value(&snapshot).expect("serialize slo");
    let rows = value["workers"]["rows"].as_array().expect("worker rows");
    let row = row_by_key(rows, "worker", "slo-fixed-age");
    assert_eq!(row["age_seconds"], 5);
    assert_eq!(row["healthy"], true);
    assert_eq!(row["state"], "HEALTHY");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn slo_backups_report_latest_success_staleness_and_recent_runs(pool: PgPool) {
    let now = fixed_now();
    sqlx::query("DELETE FROM backup_runs")
        .execute(&pool)
        .await
        .expect("clear backup runs");

    // Latest successful run per kind drives the backup cards. A newer FAILED
    // POSTGIS run must not replace the last success; it appears in recent_runs.
    let postgis_success = insert_backup_run(
        &pool,
        "POSTGIS",
        "SUCCESS",
        now - Duration::hours(2),
        Some(now - Duration::hours(1)),
        Some(123_456),
        None,
    )
    .await;
    let postgis_failure = insert_backup_run(
        &pool,
        "POSTGIS",
        "FAILED",
        now - Duration::minutes(20),
        Some(now - Duration::minutes(19)),
        None,
        Some("upload failed"),
    )
    .await;
    let seaweedfs_success = insert_backup_run(
        &pool,
        "SEAWEEDFS",
        "SUCCESS",
        now - Duration::hours(31),
        Some(now - Duration::hours(30)),
        Some(654_321),
        None,
    )
    .await;

    // The recent-runs list is capped at ten and ordered newest first.
    let mut older_ids = Vec::new();
    for index in 0..9 {
        let started = now - Duration::hours(40 + index);
        let id = insert_backup_run(
            &pool,
            if index % 2 == 0 {
                "POSTGIS"
            } else {
                "SEAWEEDFS"
            },
            "FAILED",
            started,
            Some(started + Duration::minutes(1)),
            None,
            Some("older failure"),
        )
        .await;
        older_ids.push(id);
    }

    let snapshot = load_slo(&pool, now).await.expect("load slo");
    let value = serde_json::to_value(&snapshot).expect("serialize slo");
    let backups = &value["backups"];

    assert_eq!(backups["rpo_hours"], 24);
    assert_eq!(backups["stale_after_secs"], 93_600);

    let postgis = &backups["postgis"];
    assert_eq!(postgis["kind"], "POSTGIS");
    assert_eq!(postgis["status"], "SUCCESS");
    assert_eq!(
        parse_timestamp(&postgis["finished_at"]),
        now - Duration::hours(1)
    );
    assert_eq!(postgis["age_seconds"], 3600);
    assert_eq!(postgis["size_bytes"], 123_456);
    assert_eq!(postgis["stale"], false);
    assert!(postgis["error"].is_null());

    let seaweedfs = &backups["seaweedfs"];
    assert_eq!(seaweedfs["kind"], "SEAWEEDFS");
    assert_eq!(seaweedfs["status"], "SUCCESS");
    assert_eq!(
        parse_timestamp(&seaweedfs["finished_at"]),
        now - Duration::hours(30)
    );
    assert_eq!(seaweedfs["age_seconds"], 108_000);
    assert_eq!(seaweedfs["size_bytes"], 654_321);
    assert_eq!(seaweedfs["stale"], true);
    assert!(seaweedfs["error"].is_null());

    let recent = backups["recent_runs"]
        .as_array()
        .expect("recent backup runs");
    assert_eq!(recent.len(), RECENT_BACKUP_RUNS_LIMIT as usize);
    let recent_ids: Vec<i64> = recent
        .iter()
        .map(|run| run["id"].as_i64().expect("run id"))
        .collect();
    assert_eq!(
        &recent_ids[..3],
        &[postgis_failure, postgis_success, seaweedfs_success][..],
        "newest backup runs first regardless of status"
    );
    assert_eq!(
        &recent_ids[3..],
        &older_ids[..7],
        "only the ten newest runs are returned"
    );
    assert_eq!(recent[0]["kind"], "POSTGIS");
    assert_eq!(recent[0]["status"], "FAILED");
    assert_eq!(recent[0]["error"], "upload failed");
    assert!(recent[0]["size_bytes"].is_null());

    let mut row_keys: Vec<&str> = postgis
        .as_object()
        .expect("postgis backup row")
        .keys()
        .map(String::as_str)
        .collect();
    row_keys.sort_unstable();
    assert_eq!(
        row_keys,
        vec![
            "age_seconds",
            "error",
            "finished_at",
            "kind",
            "size_bytes",
            "stale",
            "started_at",
            "status"
        ]
    );

    let mut run_keys: Vec<&str> = recent[0]
        .as_object()
        .expect("backup run summary")
        .keys()
        .map(String::as_str)
        .collect();
    run_keys.sort_unstable();
    assert_eq!(
        run_keys,
        vec![
            "error",
            "finished_at",
            "id",
            "kind",
            "size_bytes",
            "started_at",
            "status"
        ]
    );

    let serialized = value.to_string();
    assert!(!serialized.contains("backup_kind"));
}
