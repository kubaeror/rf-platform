//! Ingest progress reporting tests.
//!
//! The database tests need a live PostGIS database and are ignored by default:
//!
//! ```text
//! DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p uke-ingestor --test progress -- --ignored
//! ```

use std::time::Duration;

use chrono::{DateTime, NaiveDate, Utc};
use core_models::coords::Coordinate;
use core_models::enums::{DataQuality, LocationPrecision, SourceType, StationKind};
use core_models::models::StationDraft;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use uke_ingestor::dane::Snapshot;
use uke_ingestor::db::DbWriter;
use uke_ingestor::drafts::{ParsedStation, RunCounts};
use uke_ingestor::progress::{Phase, ProgressDelta, ProgressReporter};
use uke_ingestor::sources::Source;

fn date(value: &str) -> NaiveDate {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").expect("test date is valid")
}

fn snapshot() -> Snapshot {
    Snapshot {
        source: Source::Rrl,
        dataset_id: "1070".to_string(),
        snapshot_date: date("2026-10-01"),
        resource_url: "https://example.test/rrl.zip".to_string(),
        filename: "rrl.zip".to_string(),
        format: "zip".to_string(),
        title: "RRL".to_string(),
        license: "CC BY 4.0".to_string(),
    }
}

fn parsed_station(name: &str) -> ParsedStation {
    let mut station = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    station.source_record_id = Some(format!("RRL/{name}"));
    station.station_name = Some(name.to_string());
    station.location = Some(Coordinate::new(52.2297, 21.0122).expect("coordinate is valid"));
    station.location_name = Some("Warszawa".to_string());
    station.location_precision = LocationPrecision::Exact;
    station.data_quality = DataQuality::High;
    station.source_dataset = Some("1070".to_string());
    station.source_file = Some("rrl.xlsx".to_string());
    station.source_license = Some("CC BY 4.0".to_string());
    station.retrieved_at = Some(Utc::now());

    ParsedStation {
        station,
        sources: Vec::new(),
    }
}

fn unreachable_pool() -> PgPool {
    PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(100))
        .connect_lazy("postgres://rf:rf@127.0.0.1:1/rf_platform")
        .expect("lazy pool")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn progress_is_visible_from_another_connection_before_commit(pool: PgPool) {
    let writer = DbWriter::new(pool.clone());
    let run_id = writer.start_run(&snapshot()).await.expect("run starts");
    let started_at: DateTime<Utc> =
        sqlx::query_scalar("SELECT started_at FROM ingest_runs WHERE id = $1")
            .bind(run_id)
            .fetch_one(&pool)
            .await
            .expect("run start time");

    // Hold an open transaction while reading progress through the pool. A
    // progress row updated inside this transaction would stay invisible.
    let transaction = pool.begin().await.expect("transaction starts");

    let progress = ProgressReporter::new(pool.clone(), run_id, "RRL")
        .with_thresholds(1, Duration::from_secs(3600));
    progress.set_phase(Phase::Write).await;
    progress.set_total(10).await;
    progress
        .record(ProgressDelta {
            processed: 4,
            inserted: 3,
            updated: 1,
            expired: 0,
        })
        .await;
    progress.flush().await;

    let row: (String, Option<i64>, i64, i64, i64, i64, DateTime<Utc>) = sqlx::query_as(
        "SELECT phase, rows_total, rows_processed, rows_inserted, rows_updated, \
                rows_expired, last_progress_at \
         FROM ingest_runs WHERE id = $1",
    )
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .expect("progress row is readable");
    assert_eq!(row.0, "WRITE");
    assert_eq!(row.1, Some(10));
    assert_eq!(row.2, 4);
    assert_eq!(row.3, 3);
    assert_eq!(row.4, 1);
    assert_eq!(row.5, 0);
    assert!(
        row.6 >= started_at,
        "last_progress_at must not predate the run start"
    );

    transaction
        .rollback()
        .await
        .expect("transaction rolls back");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn finish_run_sets_done_phase_and_final_counts(pool: PgPool) {
    let writer = DbWriter::new(pool.clone());

    // A prepared total smaller than the source rows: processing stops at the
    // prepared total and rows_read keeps the larger source count.
    let run_id = writer.start_run(&snapshot()).await.expect("run starts");
    let progress = ProgressReporter::new(pool.clone(), run_id, "RRL")
        .with_thresholds(1, Duration::from_secs(3600));
    progress.set_total(7).await;
    writer
        .finish_run(
            run_id,
            RunCounts {
                rows_read: 10,
                rows_skipped: 3,
                rows_deduplicated: 2,
                inserted: 5,
                updated: 2,
                expired: 1,
            },
        )
        .await
        .expect("run finishes");

    let row: (String, String, i64, Option<i64>, i64, i64, i64, i64, bool) = sqlx::query_as(
        "SELECT status, phase, rows_read, rows_total, rows_processed, \
                rows_inserted, rows_updated, rows_expired, finished_at IS NOT NULL \
         FROM ingest_runs WHERE id = $1",
    )
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .expect("finished run is readable");
    assert_eq!(row.0, "SUCCEEDED");
    assert_eq!(row.1, "DONE");
    assert_eq!(row.2, 10);
    assert_eq!(row.3, Some(7));
    assert_eq!(row.4, 7);
    assert_eq!(row.5, 5);
    assert_eq!(row.6, 2);
    assert_eq!(row.7, 1);
    assert!(row.8);

    // A late flush must not overwrite the finished phase or final counters.
    progress.flush().await;
    let late: (String, Option<i64>, i64, i64) = sqlx::query_as(
        "SELECT phase, rows_total, rows_processed, rows_inserted \
         FROM ingest_runs WHERE id = $1",
    )
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .expect("finished run is readable after a late flush");
    assert_eq!(late.0, "DONE");
    assert_eq!(late.1, Some(7));
    assert_eq!(late.2, 7);
    assert_eq!(late.3, 5);

    // Without a progress total, rows_read becomes both total and processed.
    let run_id = writer.start_run(&snapshot()).await.expect("run starts");
    writer
        .finish_run(
            run_id,
            RunCounts {
                rows_read: 3,
                ..RunCounts::default()
            },
        )
        .await
        .expect("run finishes");

    let (total, processed): (Option<i64>, i64) =
        sqlx::query_as("SELECT rows_total, rows_processed FROM ingest_runs WHERE id = $1")
            .bind(run_id)
            .fetch_one(&pool)
            .await
            .expect("finished run is readable");
    assert_eq!(total, Some(3));
    assert_eq!(processed, 3);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn finish_run_writes_quality_counters_and_leaves_historical_runs_null(pool: PgPool) {
    let writer = DbWriter::new(pool.clone());

    // A run from before migration 0018 has NULL quality counters.
    let historical: i64 = sqlx::query_scalar(
        "INSERT INTO ingest_runs (source_type, status, phase) \
         VALUES ('RRL', 'SUCCEEDED', 'DONE') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("historical run is inserted");

    // A new run with skipped and deduplicated rows writes both counters.
    let run_id = writer.start_run(&snapshot()).await.expect("run starts");
    writer
        .finish_run(
            run_id,
            RunCounts {
                rows_read: 10,
                rows_skipped: 4,
                rows_deduplicated: 2,
                ..RunCounts::default()
            },
        )
        .await
        .expect("run finishes with quality counters");
    let counters: (Option<i64>, Option<i64>) =
        sqlx::query_as("SELECT rows_skipped, rows_deduplicated FROM ingest_runs WHERE id = $1")
            .bind(run_id)
            .fetch_one(&pool)
            .await
            .expect("counters are readable");
    assert_eq!(counters, (Some(4), Some(2)));

    // A new run with nothing to report writes zeros, not NULL.
    let zero_run = writer.start_run(&snapshot()).await.expect("run starts");
    writer
        .finish_run(zero_run, RunCounts::default())
        .await
        .expect("zero-counter run finishes");
    let counters: (Option<i64>, Option<i64>) =
        sqlx::query_as("SELECT rows_skipped, rows_deduplicated FROM ingest_runs WHERE id = $1")
            .bind(zero_run)
            .fetch_one(&pool)
            .await
            .expect("zero counters are readable");
    assert_eq!(counters, (Some(0), Some(0)));

    let historical_counters: (Option<i64>, Option<i64>) =
        sqlx::query_as("SELECT rows_skipped, rows_deduplicated FROM ingest_runs WHERE id = $1")
            .bind(historical)
            .fetch_one(&pool)
            .await
            .expect("historical counters are readable");
    assert_eq!(
        historical_counters,
        (None, None),
        "finish_run must not rewrite other runs"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn progress_clamps_processed_when_total_is_lowered(pool: PgPool) {
    let writer = DbWriter::new(pool.clone());
    let run_id = writer.start_run(&snapshot()).await.expect("run starts");
    let progress = ProgressReporter::new(pool.clone(), run_id, "RRL")
        .with_thresholds(1000, Duration::from_secs(3600));

    // Record rows before any total is known, then set a lower total.
    progress
        .record(ProgressDelta {
            processed: 4,
            inserted: 1,
            updated: 0,
            expired: 0,
        })
        .await;
    progress.set_total(2).await;

    // A later flush must still write counters even though processed is clamped.
    progress
        .record(ProgressDelta {
            processed: 1,
            inserted: 5,
            updated: 0,
            expired: 0,
        })
        .await;
    progress.flush().await;

    let row: (Option<i64>, i64, i64) = sqlx::query_as(
        "SELECT rows_total, rows_processed, rows_inserted \
         FROM ingest_runs WHERE id = $1",
    )
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .expect("progress row is readable");
    assert_eq!(row.0, Some(2));
    assert_eq!(row.1, 2, "rows_processed must be clamped to rows_total");
    assert!(
        row.1 <= row.0.expect("total is set"),
        "progress bounds must hold"
    );
    assert_eq!(row.2, 6, "the later flush must not be silently dropped");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn fail_run_keeps_last_phase_and_records_error(pool: PgPool) {
    let writer = DbWriter::new(pool.clone());
    let run_id = writer.start_run(&snapshot()).await.expect("run starts");
    let progress = ProgressReporter::new(pool.clone(), run_id, "RRL")
        .with_thresholds(1, Duration::from_secs(3600));
    progress.set_phase(Phase::Write).await;
    progress.set_total(10).await;
    progress
        .record(ProgressDelta {
            processed: 4,
            inserted: 3,
            updated: 1,
            expired: 0,
        })
        .await;
    progress.flush().await;

    writer
        .fail_run(run_id, "database exploded")
        .await
        .expect("run failure is recorded");

    let row: (String, String, String, Option<i64>, i64, bool, bool) = sqlx::query_as(
        "SELECT status, phase, error, rows_total, rows_processed, \
                last_progress_at IS NOT NULL, finished_at IS NOT NULL \
         FROM ingest_runs WHERE id = $1",
    )
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .expect("failed run is readable");
    assert_eq!(row.0, "FAILED");
    assert_eq!(row.1, "WRITE", "fail_run must keep the last phase");
    assert_eq!(row.2, "database exploded");
    assert_eq!(row.3, Some(10));
    assert_eq!(row.4, 4);
    assert!(row.5);
    assert!(row.6);
}

#[tokio::test]
async fn flush_errors_are_swallowed() {
    let progress = ProgressReporter::new(unreachable_pool(), 1, "RRL")
        .with_thresholds(1, Duration::from_secs(3600));

    progress.set_phase(Phase::Write).await;
    progress.set_total(10).await;
    progress
        .record(ProgressDelta {
            processed: 1,
            inserted: 1,
            updated: 0,
            expired: 0,
        })
        .await;
    progress.flush().await;
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ingest_continues_when_progress_store_fails(pool: PgPool) {
    let writer = DbWriter::new(pool.clone());
    let snapshot = snapshot();
    let run_id = writer.start_run(&snapshot).await.expect("run starts");
    let progress = ProgressReporter::new(unreachable_pool(), run_id, "RRL")
        .with_thresholds(1, Duration::from_secs(3600));
    let writer = writer.with_batch_size(500).with_progress(progress.clone());

    let counts = writer
        .write_stations(&snapshot, run_id, vec![parsed_station("Progress")], true)
        .await
        .expect("write succeeds despite the broken progress store");
    progress.flush().await;
    writer
        .finish_run(run_id, counts)
        .await
        .expect("run finishes");

    let (status, stations): (String, i64) = sqlx::query_as(
        "SELECT r.status, (SELECT count(*) FROM stations WHERE station_name = 'Progress') \
         FROM ingest_runs r WHERE r.id = $1",
    )
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .expect("run and station are readable");
    assert_eq!(status, "SUCCEEDED");
    assert_eq!(stations, 1);
}
