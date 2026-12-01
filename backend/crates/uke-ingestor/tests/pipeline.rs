//! Tests for the shared pipeline seam (`run_parsed`) and source error reporting.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use core_models::coords::Coordinate;
use core_models::enums::{DataQuality, LocationPrecision, SourceType, StationKind};
use core_models::models::StationDraft;
use sqlx::PgPool;
use tempfile::tempdir;
use uke_ingestor::config::Config;
use uke_ingestor::dane::Snapshot;
use uke_ingestor::db::DbWriter;
use uke_ingestor::drafts::{ParseIssue, ParseResult, ParsedData, ParsedStation};
use uke_ingestor::error::IngestError;
use uke_ingestor::pipeline::{
    BUNDLED_REFERENCE_CSV, IngestContext, RunOptions, load_fixture_snapshots, run_all, run_parsed,
    run_selected, run_snapshots, run_source,
};
use uke_ingestor::sources::Source;

const FIXTURE_MANIFEST: &str = r#"{
  "snapshots": [
    {
      "source": "RRL",
      "dataset_id": "1070",
      "snapshot_date": "2026-09-30",
      "resource_url": "fixture://rrl",
      "filename": "rrl.zip",
      "format": "zip",
      "title": "RRL fixture",
      "license": "CC BY 4.0"
    }
  ]
}"#;

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
}

fn snapshot() -> Snapshot {
    Snapshot {
        source: Source::Rrl,
        dataset_id: "1070".to_string(),
        snapshot_date: date(2026, 10, 1),
        resource_url: "https://example.test/rrl.zip".to_string(),
        filename: "rrl.zip".to_string(),
        format: "zip".to_string(),
        title: "RRL".to_string(),
        license: "CC BY 4.0".to_string(),
    }
}

fn rrl_snapshot(snapshot_date: NaiveDate, filename: &str) -> Snapshot {
    Snapshot {
        snapshot_date,
        filename: filename.to_string(),
        resource_url: format!("fixture://{filename}"),
        ..snapshot()
    }
}

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn context(options: RunOptions) -> IngestContext {
    let config = Config::from_lookup(|_| None).expect("config defaults");
    IngestContext::new(config, options, None, None).expect("context")
}

fn station(name: &str) -> ParsedStation {
    let mut station = StationDraft::new(SourceType::Rrl, StationKind::Fb);
    station.permit_number = Some(format!("RRL/{name}"));
    station.station_name = Some(name.to_string());
    station.data_quality = DataQuality::High;

    ParsedStation {
        station,
        sources: Vec::new(),
    }
}

fn stations() -> ParseResult {
    ParseResult {
        data: ParsedData::Stations(vec![station("Alpha"), station("Beta")]),
        rows_read: 2,
        rows_skipped: 0,
        issues: Vec::new(),
    }
}

#[tokio::test]
async fn dry_run_reports_counts_without_writing() {
    let ctx = context(RunOptions {
        dry_run: true,
        ..RunOptions::default()
    });

    let counts = run_parsed(&ctx, &snapshot(), stations()).await.unwrap();

    assert_eq!(counts.rows_read, 2);
    assert_eq!(counts.rows_skipped, 0);
    assert_eq!(counts.rows_deduplicated, 0);
    assert_eq!(counts.inserted, 0);
    assert_eq!(counts.updated, 0);
    assert_eq!(counts.expired, 0);
}

#[tokio::test]
async fn duplicate_rows_are_counted_as_deduplicated() {
    let ctx = context(RunOptions {
        dry_run: true,
        ..RunOptions::default()
    });
    let duplicate = ParseResult {
        data: ParsedData::Stations(vec![station("Alpha"), station("Alpha")]),
        rows_read: 2,
        rows_skipped: 0,
        issues: Vec::new(),
    };

    let counts = run_parsed(&ctx, &snapshot(), duplicate).await.unwrap();

    assert_eq!(counts.rows_read, 2);
    assert_eq!(counts.rows_skipped, 0);
    assert_eq!(counts.rows_deduplicated, 1);
}

#[tokio::test]
async fn skipped_rows_are_counted_and_do_not_become_deduplicated() {
    let ctx = context(RunOptions {
        dry_run: true,
        skip_invalid: true,
        ..RunOptions::default()
    });
    let parsed = ParseResult {
        data: ParsedData::Stations(vec![station("Alpha")]),
        rows_read: 2,
        rows_skipped: 1,
        issues: vec![ParseIssue::skipped("rrl.xlsx", 2, "bad row")],
    };

    let counts = run_parsed(&ctx, &snapshot(), parsed).await.unwrap();

    assert_eq!(counts.rows_read, 2);
    assert_eq!(counts.rows_skipped, 1);
    assert_eq!(counts.rows_deduplicated, 0);
}

#[tokio::test]
async fn validation_skips_are_added_to_parser_skips() {
    let mut invalid = station("Invalid");
    invalid.station.valid_from = Some(date(2027, 1, 1));
    invalid.station.valid_to = Some(date(2026, 1, 1));
    let parsed = ParseResult {
        data: ParsedData::Stations(vec![station("Alpha"), invalid]),
        rows_read: 3,
        rows_skipped: 1,
        issues: vec![ParseIssue::skipped("rrl.xlsx", 3, "bad parse")],
    };
    let ctx = context(RunOptions {
        dry_run: true,
        skip_invalid: true,
        ..RunOptions::default()
    });

    let counts = run_parsed(&ctx, &snapshot(), parsed).await.unwrap();

    assert_eq!(counts.rows_read, 3);
    assert_eq!(counts.rows_skipped, 2, "parser and validation skips add up");
    assert_eq!(counts.rows_deduplicated, 0);
}

#[tokio::test]
async fn validation_skips_count_a_grouped_stations_source_span() {
    let mut grouped = station("Grouped");
    grouped.station.occurrence_count = 3;
    grouped.station.valid_from = Some(date(2027, 1, 1));
    grouped.station.valid_to = Some(date(2026, 1, 1));
    let parsed = ParseResult {
        data: ParsedData::Stations(vec![grouped]),
        rows_read: 3,
        rows_skipped: 0,
        issues: Vec::new(),
    };
    let ctx = context(RunOptions {
        dry_run: true,
        skip_invalid: true,
        ..RunOptions::default()
    });

    let counts = run_parsed(&ctx, &snapshot(), parsed).await.unwrap();

    assert_eq!(counts.rows_read, 3);
    assert_eq!(
        counts.rows_skipped, 3,
        "one invalid group drops its whole source span"
    );
    assert_eq!(counts.rows_deduplicated, 0);
}

#[tokio::test]
async fn strict_skip_error_identifies_the_snapshot_and_first_skipped_row() {
    let parsed = ParseResult {
        data: ParsedData::Stations(Vec::new()),
        rows_read: 1,
        rows_skipped: 1,
        issues: vec![ParseIssue::skipped("rrl.xlsx", 7, "bad row")],
    };
    let ctx = context(RunOptions {
        dry_run: true,
        ..RunOptions::default()
    });

    let error = run_parsed(&ctx, &snapshot(), parsed).await.unwrap_err();
    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };

    assert!(message.contains("rrl.zip"), "message: {message}");
    assert!(message.contains("rrl.xlsx"), "message: {message}");
    assert!(message.contains("row 7"), "message: {message}");
    assert!(message.contains("bad row"), "message: {message}");
}

#[tokio::test]
async fn strict_skip_error_does_not_report_a_zero_counter() {
    let parsed = ParseResult {
        data: ParsedData::Stations(Vec::new()),
        rows_read: 1,
        rows_skipped: 0,
        issues: vec![ParseIssue::skipped("rrl.xlsx", 7, "bad row")],
    };
    let ctx = context(RunOptions {
        dry_run: true,
        ..RunOptions::default()
    });

    let error = run_parsed(&ctx, &snapshot(), parsed).await.unwrap_err();
    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };

    assert!(message.contains("rrl.zip"), "message: {message}");
    assert!(message.contains("rrl.xlsx"), "message: {message}");
    assert!(message.contains("row 7"), "message: {message}");
    assert!(
        !message.contains("0 source row(s)"),
        "a skipped row must not be reported as zero skips: {message}"
    );
}

#[tokio::test]
async fn strict_skip_fallback_identifies_the_snapshot() {
    let parsed = ParseResult {
        data: ParsedData::Stations(Vec::new()),
        rows_read: 1,
        rows_skipped: 1,
        issues: Vec::new(),
    };
    let ctx = context(RunOptions {
        dry_run: true,
        ..RunOptions::default()
    });

    let error = run_parsed(&ctx, &snapshot(), parsed).await.unwrap_err();
    let IngestError::Parse(message) = error else {
        panic!("expected parse error, got {error:?}");
    };

    assert!(message.contains("rrl.zip"), "message: {message}");
    assert!(
        message.contains("1 source row(s) were skipped"),
        "message: {message}"
    );
}

#[tokio::test]
async fn warning_issues_do_not_block_a_strict_dry_run() {
    let parsed = ParseResult {
        data: ParsedData::Stations(vec![station("Alpha")]),
        rows_read: 1,
        rows_skipped: 0,
        issues: vec![ParseIssue::warning("rrl.xlsx", 1, "bad coordinates")],
    };
    let ctx = context(RunOptions {
        dry_run: true,
        ..RunOptions::default()
    });

    let counts = run_parsed(&ctx, &snapshot(), parsed).await.unwrap();

    assert_eq!(counts.rows_read, 1);
    assert_eq!(counts.rows_skipped, 0);
}

#[tokio::test]
async fn limit_reads_one_row_and_disables_expiration() {
    let ctx = context(RunOptions {
        dry_run: true,
        limit: Some(1),
        ..RunOptions::default()
    });

    let counts = run_parsed(&ctx, &snapshot(), stations()).await.unwrap();

    assert_eq!(counts.rows_read, 1);
    assert!(!ctx.options.should_expire());

    let unlimited = RunOptions {
        dry_run: false,
        ..RunOptions::default()
    };
    assert!(unlimited.should_expire());
    let limited = RunOptions {
        dry_run: false,
        limit: Some(1),
        ..RunOptions::default()
    };
    assert!(!limited.should_expire());
}

#[tokio::test]
async fn rows_read_stays_the_parser_reported_source_count() {
    // `rows_read` is the parser's source-row count, not the prepared data
    // length. Parsers are responsible for setting it explicitly.
    let zero_counter = ParseResult {
        data: ParsedData::Stations(vec![station("Alpha"), station("Beta")]),
        rows_read: 0,
        rows_skipped: 0,
        issues: Vec::new(),
    };
    let ctx = context(RunOptions {
        dry_run: true,
        ..RunOptions::default()
    });
    let counts = run_parsed(&ctx, &snapshot(), zero_counter).await.unwrap();
    assert_eq!(counts.rows_read, 0);

    let over_reported = ParseResult {
        data: ParsedData::Stations(vec![station("Alpha"), station("Beta")]),
        rows_read: 10,
        rows_skipped: 0,
        issues: Vec::new(),
    };
    let counts = run_parsed(&ctx, &snapshot(), over_reported).await.unwrap();
    assert_eq!(counts.rows_read, 10, "unlimited runs keep the source count");

    // A limited run never reports more source rows than the parser was asked
    // to read.
    let ctx = context(RunOptions {
        dry_run: true,
        limit: Some(1),
        ..RunOptions::default()
    });
    let over_reported = ParseResult {
        data: ParsedData::Stations(vec![station("Alpha"), station("Beta")]),
        rows_read: 10,
        rows_skipped: 0,
        issues: Vec::new(),
    };
    let counts = run_parsed(&ctx, &snapshot(), over_reported).await.unwrap();
    assert_eq!(counts.rows_read, 1);
}

#[tokio::test]
async fn validation_error_fails_unless_skip_invalid() {
    let mut invalid = station("Invalid");
    invalid.station.valid_from = Some(date(2027, 1, 1));
    invalid.station.valid_to = Some(date(2026, 1, 1));
    let parsed = ParseResult {
        data: ParsedData::Stations(vec![invalid]),
        rows_read: 1,
        rows_skipped: 0,
        issues: Vec::new(),
    };

    let ctx = context(RunOptions {
        dry_run: true,
        ..RunOptions::default()
    });
    let error = run_parsed(&ctx, &snapshot(), parsed.clone())
        .await
        .unwrap_err();
    assert!(matches!(error, IngestError::Validation(_)));

    let ctx = context(RunOptions {
        dry_run: true,
        skip_invalid: true,
        ..RunOptions::default()
    });
    let counts = run_parsed(&ctx, &snapshot(), parsed).await.unwrap();
    assert_eq!(counts.rows_read, 1);
    assert_eq!(counts.inserted, 0);
}

#[tokio::test]
async fn run_all_continues_after_a_source_error() {
    let directory = tempdir().unwrap();
    fs::write(directory.path().join("manifest.json"), FIXTURE_MANIFEST).unwrap();
    fs::write(directory.path().join("rrl.zip"), b"not a zip").unwrap();

    let ctx = context(RunOptions {
        dry_run: true,
        fixture_dir: Some(directory.path().to_path_buf()),
        ..RunOptions::default()
    });

    let reports = run_all(&ctx).await;

    assert_eq!(reports.len(), Source::all().len());
    let rrl = reports
        .iter()
        .find(|report| report.source == Source::Rrl)
        .expect("RRL report");
    assert!(rrl.error.is_some());
    assert!(
        reports
            .iter()
            .filter(|report| report.source != Source::Rrl)
            .all(|report| report.error.is_none()),
        "a failing source must not stop the others: {reports:?}"
    );
}

#[tokio::test]
async fn fail_fast_stops_after_the_first_source_error() {
    let directory = tempdir().unwrap();
    fs::write(directory.path().join("manifest.json"), FIXTURE_MANIFEST).unwrap();
    fs::write(directory.path().join("rrl.zip"), b"not a zip").unwrap();

    let ctx = context(RunOptions {
        dry_run: true,
        fail_fast: true,
        fixture_dir: Some(directory.path().to_path_buf()),
        ..RunOptions::default()
    });

    let reports = run_all(&ctx).await;

    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].source, Source::Rrl);
    assert!(reports[0].error.is_some());
}

#[tokio::test]
async fn run_snapshots_respects_cutoff() {
    let ctx = context(RunOptions {
        dry_run: true,
        fixture_dir: Some(fixtures_dir()),
        ..RunOptions::default()
    });

    // This one would fail if it were fetched: its file does not exist.
    let before_cutoff = rrl_snapshot(date(2025, 12, 1), "missing-before-cutoff.zip");
    let selected = rrl_snapshot(date(2026, 10, 1), "rrl.zip");

    let reports = run_snapshots(&ctx, vec![before_cutoff.clone(), selected])
        .await
        .expect("run supplied snapshots");

    assert_eq!(
        reports.len(),
        1,
        "only the post-cutoff snapshot is eligible"
    );
    let report = &reports[0];
    assert_eq!(report.source, Source::Rrl);
    assert_eq!(
        report.snapshots, 1,
        "the cutoff is applied before grouping and without --snapshot"
    );
    assert!(report.error.is_none(), "{report:?}");
    assert!(
        report.rows_read > 0,
        "the post-cutoff snapshot must be processed: {report:?}"
    );

    // With only pre-cutoff snapshots there is no group and no work.
    let reports = run_snapshots(&ctx, vec![before_cutoff])
        .await
        .expect("run filtered snapshots");
    assert!(reports.is_empty(), "{reports:?}");
}

#[tokio::test]
async fn run_snapshots_respects_snapshot_filter() {
    let ctx = context(RunOptions {
        dry_run: true,
        snapshot: Some(date(2026, 10, 1)),
        fixture_dir: Some(fixtures_dir()),
        ..RunOptions::default()
    });

    // This one is after the cutoff but on another date and its file does not
    // exist, so it must be filtered out before fetching.
    let other_date = rrl_snapshot(date(2026, 9, 30), "missing-other-date.zip");
    let selected = rrl_snapshot(date(2026, 10, 1), "rrl.zip");

    let reports = run_snapshots(&ctx, vec![other_date.clone(), selected])
        .await
        .expect("run supplied snapshots");

    assert_eq!(reports.len(), 1, "only the matching date is eligible");
    let report = &reports[0];
    assert_eq!(report.source, Source::Rrl);
    assert_eq!(
        report.snapshots, 1,
        "--snapshot filtering happens before grouping"
    );
    assert!(report.error.is_none(), "{report:?}");
    assert!(
        report.rows_read > 0,
        "the matching snapshot must be processed: {report:?}"
    );

    // With only other dates there is no group and no work.
    let reports = run_snapshots(&ctx, vec![other_date])
        .await
        .expect("run filtered snapshots");
    assert!(reports.is_empty(), "{reports:?}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn run_snapshots_keeps_partial_counts_when_a_later_snapshot_fails(pool: PgPool) {
    let ctx = db_context(
        &pool,
        RunOptions {
            dry_run: false,
            fixture_dir: Some(fixtures_dir()),
            ..RunOptions::default()
        },
    );

    let first = rrl_snapshot(date(2026, 10, 1), "rrl.zip");
    let second = rrl_snapshot(date(2026, 10, 2), "missing-after-success.zip");

    let reports = run_snapshots(&ctx, vec![first, second])
        .await
        .expect("source failures are reported, not returned as Err");

    assert_eq!(reports.len(), 1);
    let report = &reports[0];
    assert_eq!(report.source, Source::Rrl);
    assert_eq!(report.snapshots, 2);
    assert!(report.error.is_some(), "{report:?}");
    assert!(
        report.rows_read > 0,
        "the first snapshot must be parsed: {report:?}"
    );
    assert!(
        report.inserted > 0,
        "real insert counts from the snapshot that succeeded must survive the failure: {report:?}"
    );
    assert_eq!(report.updated, 0);
    assert_eq!(report.expired, 0);

    let station_count: i64 = sqlx::query_scalar("SELECT count(*) FROM stations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(station_count as usize, report.inserted);

    let runs: Vec<(String, i64)> = sqlx::query_as(
        "SELECT status::text, count(*) FROM ingest_runs GROUP BY status ORDER BY status",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        runs,
        vec![("FAILED".to_string(), 1), ("SUCCEEDED".to_string(), 1)],
        "the successful snapshot and the failed fetch must both be recorded"
    );
}

#[tokio::test]
async fn run_snapshots_fail_fast_stops_after_the_first_failing_source() {
    let ctx = context(RunOptions {
        dry_run: true,
        fail_fast: true,
        fixture_dir: Some(fixtures_dir()),
        ..RunOptions::default()
    });

    let successful = rrl_snapshot(date(2026, 10, 1), "rrl.zip");
    let failing = rrl_snapshot(date(2026, 10, 2), "missing-after-success.zip");
    let later_source = Snapshot {
        source: Source::Radiolink,
        dataset_id: "1066".to_string(),
        ..rrl_snapshot(date(2026, 10, 1), "radiolink.zip")
    };

    let reports = run_snapshots(&ctx, vec![successful, failing, later_source])
        .await
        .expect("run supplied snapshots");

    assert_eq!(
        reports.len(),
        1,
        "fail_fast must stop before the second source"
    );
    let report = &reports[0];
    assert_eq!(report.source, Source::Rrl);
    assert_eq!(report.snapshots, 2);
    assert!(report.error.is_some(), "{report:?}");
    assert!(
        report.rows_read > 0,
        "the partial report keeps the rows read before the failure: {report:?}"
    );
    assert!(
        reports
            .iter()
            .all(|report| report.source != Source::Radiolink),
        "the second source must not be processed: {reports:?}"
    );
}

#[tokio::test]
async fn run_selected_keeps_partial_counts_when_a_source_fails() {
    let directory = tempdir().unwrap();
    fs::copy(
        fixtures_dir().join("rrl.zip"),
        directory.path().join("first.zip"),
    )
    .unwrap();
    fs::write(
        directory.path().join("manifest.json"),
        r#"{
          "snapshots": [
            {
              "source": "RRL",
              "dataset_id": "1070",
              "snapshot_date": "2026-09-30",
              "resource_url": "fixture://first.zip",
              "filename": "first.zip",
              "format": "zip",
              "title": "RRL first",
              "license": "CC BY 4.0"
            },
            {
              "source": "RRL",
              "dataset_id": "1070",
              "snapshot_date": "2026-10-01",
              "resource_url": "fixture://missing.zip",
              "filename": "missing.zip",
              "format": "zip",
              "title": "RRL missing",
              "license": "CC BY 4.0"
            }
          ]
        }"#,
    )
    .unwrap();

    let ctx = context(RunOptions {
        dry_run: true,
        fixture_dir: Some(directory.path().to_path_buf()),
        ..RunOptions::default()
    });

    let reports = run_selected(&ctx, &[Source::Rrl]).await;

    assert_eq!(reports.len(), 1);
    let report = &reports[0];
    assert!(report.error.is_some(), "{report:?}");
    assert_eq!(report.snapshots, 2);
    assert!(
        report.rows_read > 0,
        "counts from the successful snapshot must survive: {report:?}"
    );
}

#[test]
fn source_order_and_formats() {
    let expected = [
        Source::Rrl,
        Source::Radiolink,
        Source::Pwp,
        Source::BroadcastRadio,
        Source::BroadcastTv,
        Source::Amateur,
        Source::Gsm,
        Source::Airport,
        Source::Registry,
        Source::Pkp,
    ];
    assert_eq!(Source::all(), expected);
    assert_eq!(Source::all().last(), Some(&Source::Pkp));

    for source in [
        Source::Rrl,
        Source::Radiolink,
        Source::Pwp,
        Source::BroadcastRadio,
        Source::BroadcastTv,
        Source::Amateur,
        Source::Gsm,
    ] {
        assert_eq!(source.format(), "zip", "{}", source.as_str());
    }
    assert_eq!(Source::Airport.format(), "pdf");
    assert_eq!(Source::Registry.format(), "pdf");
    assert_eq!(Source::Pkp.format(), "xlsx");
}

#[test]
fn bundled_reference_csv_parses_to_the_seed_rows() {
    let rows = uke_ingestor::sources::pkp::parse_reference_csv_bytes(BUNDLED_REFERENCE_CSV)
        .expect("parse the embedded reference CSV");

    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row.channel_group == "PKP"));
}

#[test]
fn loads_fixture_manifest_without_discovery() {
    let directory = tempdir().unwrap();
    fs::write(directory.path().join("manifest.json"), FIXTURE_MANIFEST).unwrap();

    let snapshots = load_fixture_snapshots(directory.path()).unwrap();

    assert_eq!(snapshots.len(), 1);
    let snapshot = &snapshots[0];
    assert_eq!(snapshot.source, Source::Rrl);
    assert_eq!(snapshot.dataset_id, "1070");
    assert_eq!(snapshot.snapshot_date, date(2026, 9, 30));
    assert_eq!(snapshot.resource_url, "fixture://rrl");
    assert_eq!(snapshot.filename, "rrl.zip");
    assert_eq!(snapshot.format, "zip");
    assert_eq!(snapshot.title, "RRL fixture");
    assert_eq!(snapshot.license, "CC BY 4.0");
}

#[test]
fn rejects_unknown_fixture_source() {
    let directory = tempdir().unwrap();
    fs::write(
        directory.path().join("manifest.json"),
        FIXTURE_MANIFEST.replace("\"RRL\"", "\"UNKNOWN\""),
    )
    .unwrap();

    let error = load_fixture_snapshots(directory.path()).unwrap_err();

    assert!(matches!(error, IngestError::Config(message) if message.contains("UNKNOWN")));
}

#[tokio::test]
async fn fixture_mode_skips_discovery() {
    let directory = tempdir().unwrap();
    fs::write(directory.path().join("manifest.json"), FIXTURE_MANIFEST).unwrap();
    fs::write(directory.path().join("rrl.zip"), b"fixture bytes").unwrap();

    let ctx = context(RunOptions {
        dry_run: true,
        fixture_dir: Some(directory.path().to_path_buf()),
        ..RunOptions::default()
    });

    let error = run_source(&ctx, Source::Rrl).await.unwrap_err();
    let message = error.to_string();

    // The fixture manifest replaces discovery, and the wired RRL parser now
    // rejects the non-XLSX payload instead of reporting a stub.
    assert!(matches!(error, IngestError::Parse(_)), "{message}");
    assert!(message.contains("rrl.zip"), "{message}");
    assert!(!message.contains("discovery"), "{message}");
    assert!(!message.contains("parser not implemented yet"), "{message}");
}

#[tokio::test]
async fn dry_run_does_not_seed_reference_channels() {
    let directory = tempdir().unwrap();
    fs::write(directory.path().join("manifest.json"), FIXTURE_MANIFEST).unwrap();
    fs::write(directory.path().join("rrl.zip"), b"not a zip").unwrap();

    let ctx = context(RunOptions {
        dry_run: true,
        fixture_dir: Some(directory.path().to_path_buf()),
        ..RunOptions::default()
    });

    let reports = run_all(&ctx).await;
    let pkp = reports
        .iter()
        .find(|report| report.source == Source::Pkp)
        .expect("PKP report");

    // Seeding requires a database writer; a dry run must not attempt it.
    assert!(pkp.error.is_none(), "{pkp:?}");
    assert_eq!(pkp.rows_read, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn run_all_seeds_the_bundled_reference_channels(pool: PgPool) {
    let directory = tempdir().unwrap();
    fs::write(
        directory.path().join("manifest.json"),
        r#"{"snapshots": []}"#,
    )
    .unwrap();

    let ctx = db_context(
        &pool,
        RunOptions {
            dry_run: false,
            fixture_dir: Some(directory.path().to_path_buf()),
            ..RunOptions::default()
        },
    );

    // The empty manifest exercises the embedded-CSV seed path that `run --all`
    // uses in the runtime image, where no source tree is present.
    let reports = run_all(&ctx).await;

    assert_eq!(reports.len(), Source::all().len());
    let pkp = reports
        .iter()
        .find(|report| report.source == Source::Pkp)
        .expect("PKP report");
    assert!(pkp.error.is_none(), "{pkp:?}");
    assert_eq!(pkp.rows_read, 2);
    assert_eq!(pkp.inserted, 2);

    let channels: i64 = sqlx::query_scalar("SELECT count(*) FROM reference_channels")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(channels, 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn run_parsed_writes_through_the_shared_seam(pool: PgPool) {
    let ctx = db_context(
        &pool,
        RunOptions {
            dry_run: false,
            ..RunOptions::default()
        },
    );

    let counts = run_parsed(&ctx, &snapshot(), stations()).await.unwrap();

    assert_eq!(counts.rows_read, 2);
    assert_eq!(counts.inserted, 2);

    let station_count: i64 = sqlx::query_scalar("SELECT count(*) FROM stations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(station_count, 2);

    let succeeded_runs: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE status = 'SUCCEEDED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(succeeded_runs, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn empty_or_limited_run_does_not_expire(pool: PgPool) {
    let ctx = db_context(
        &pool,
        RunOptions {
            dry_run: false,
            ..RunOptions::default()
        },
    );

    let first = snapshot();
    let counts = run_parsed(&ctx, &first, stations()).await.unwrap();
    assert_eq!(counts.inserted, 2);

    let mut later = snapshot();
    later.snapshot_date = date(2026, 11, 1);
    later.resource_url = "https://example.test/rrl-empty.zip".to_string();
    let empty = ParseResult {
        data: ParsedData::Stations(Vec::new()),
        rows_read: 0,
        rows_skipped: 0,
        issues: Vec::new(),
    };
    let counts = run_parsed(&ctx, &later, empty).await.unwrap();
    assert_eq!(counts.expired, 0, "an empty snapshot never expires");

    let limited_ctx = db_context(
        &pool,
        RunOptions {
            dry_run: false,
            limit: Some(1),
            ..RunOptions::default()
        },
    );
    let mut limited_snapshot = snapshot();
    limited_snapshot.snapshot_date = date(2026, 12, 1);
    limited_snapshot.resource_url = "https://example.test/rrl-limited.zip".to_string();
    let counts = run_parsed(&limited_ctx, &limited_snapshot, stations())
        .await
        .unwrap();
    assert_eq!(counts.expired, 0, "a limited run never expires");

    let active: i64 = sqlx::query_scalar("SELECT count(*) FROM stations WHERE status = 'ACTIVE'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(active, 2, "the omitted station stays active");
    let expired_history: i64 =
        sqlx::query_scalar("SELECT count(*) FROM station_history WHERE action = 'EXPIRED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(expired_history, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn expiry_gate_blocks_empty_and_limited_runs(pool: PgPool) {
    let ctx = db_context(
        &pool,
        RunOptions {
            dry_run: false,
            ..RunOptions::default()
        },
    );

    let first = snapshot();
    let counts = run_parsed(&ctx, &first, stations()).await.unwrap();
    assert_eq!(counts.inserted, 2);

    let mut later = snapshot();
    later.snapshot_date = date(2026, 11, 1);
    later.resource_url = "https://example.test/rrl-gate-empty.zip".to_string();
    let empty = ParseResult {
        data: ParsedData::Stations(Vec::new()),
        rows_read: 0,
        rows_skipped: 0,
        issues: Vec::new(),
    };
    let counts = run_parsed(&ctx, &later, empty).await.unwrap();
    assert_eq!(counts.expired, 0);

    let limited_ctx = db_context(
        &pool,
        RunOptions {
            dry_run: false,
            limit: Some(1),
            ..RunOptions::default()
        },
    );
    let mut limited_snapshot = snapshot();
    limited_snapshot.snapshot_date = date(2026, 12, 1);
    limited_snapshot.resource_url = "https://example.test/rrl-gate-limited.zip".to_string();
    let counts = run_parsed(&limited_ctx, &limited_snapshot, stations())
        .await
        .unwrap();
    assert_eq!(counts.expired, 0);

    let active: i64 = sqlx::query_scalar("SELECT count(*) FROM stations WHERE status = 'ACTIVE'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(active, 2);
    let runs_with_expiry: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ingest_runs WHERE rows_expired > 0")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(runs_with_expiry, 0, "neither gated run records an expiry");
    let expired_history: i64 =
        sqlx::query_scalar("SELECT count(*) FROM station_history WHERE action = 'EXPIRED'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(expired_history, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn warnings_do_not_block_expiration(pool: PgPool) {
    let ctx = db_context(
        &pool,
        RunOptions {
            dry_run: false,
            ..RunOptions::default()
        },
    );

    let counts = run_parsed(&ctx, &snapshot(), stations()).await.unwrap();
    assert_eq!(counts.inserted, 2);

    let mut later = snapshot();
    later.snapshot_date = date(2026, 11, 1);
    later.resource_url = "https://example.test/rrl-warning.zip".to_string();
    let parsed = ParseResult {
        data: ParsedData::Stations(vec![station("Alpha")]),
        rows_read: 1,
        rows_skipped: 0,
        issues: vec![ParseIssue::warning("rrl.xlsx", 1, "invalid coordinates")],
    };

    let counts = run_parsed(&ctx, &later, parsed)
        .await
        .expect("warnings do not block a strict writing run");

    assert_eq!(counts.expired, 1, "warnings do not gate expiration");
    let active: i64 = sqlx::query_scalar("SELECT count(*) FROM stations WHERE status = 'ACTIVE'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(active, 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn empty_and_invalid_parses_do_not_expire_stations(pool: PgPool) {
    let ctx = db_context(
        &pool,
        RunOptions {
            dry_run: false,
            ..RunOptions::default()
        },
    );

    let first = snapshot();
    let counts = run_parsed(&ctx, &first, stations()).await.unwrap();
    assert_eq!(counts.inserted, 2);

    let mut later = snapshot();
    later.snapshot_date = date(2026, 11, 1);
    later.resource_url = "https://example.test/rrl-later.zip".to_string();

    let empty = ParseResult {
        data: ParsedData::Stations(Vec::new()),
        rows_read: 0,
        rows_skipped: 0,
        issues: Vec::new(),
    };
    let counts = run_parsed(&ctx, &later, empty).await.unwrap();
    assert_eq!(counts.expired, 0);

    let mut invalid = station("Invalid");
    invalid.station.valid_from = Some(date(2027, 1, 1));
    invalid.station.valid_to = Some(date(2026, 1, 1));
    let skipped = ParseResult {
        data: ParsedData::Stations(vec![invalid]),
        rows_read: 1,
        rows_skipped: 0,
        issues: Vec::new(),
    };
    let skip_ctx = db_context(
        &pool,
        RunOptions {
            dry_run: false,
            skip_invalid: true,
            ..RunOptions::default()
        },
    );
    let counts = run_parsed(&skip_ctx, &later, skipped).await.unwrap();
    assert_eq!(counts.expired, 0);

    let active: i64 = sqlx::query_scalar("SELECT count(*) FROM stations WHERE status = 'ACTIVE'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(active, 2);
}

fn city_station(name: &str, city: &str) -> ParsedStation {
    let mut parsed = station(name);
    parsed.station.location_name = Some(city.to_string());
    parsed.station.location_precision = LocationPrecision::Unknown;
    parsed
}

async fn seed_city_centroid(pool: &PgPool, name: &str, normalized_name: &str, lat: f64, lon: f64) {
    sqlx::query(
        "INSERT INTO city_centroids \
         (name, normalized_name, lat, lon, source_version, attribution) \
         VALUES ($1, $2, $3, $4, '2026-11-07', 'GeoNames, CC BY 4.0')",
    )
    .bind(name)
    .bind(normalized_name)
    .bind(lat)
    .bind(lon)
    .execute(pool)
    .await
    .expect("city centroid is seeded");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn city_only_station_gets_a_city_centroid(pool: PgPool) {
    let ctx = db_context(
        &pool,
        RunOptions {
            dry_run: false,
            ..RunOptions::default()
        },
    );

    let city = city_station("City", "Warszawa");
    let city_two = city_station("CityTwo", "Warszawa");
    let mut exact = station("Exact");
    exact.station.location = Some(Coordinate::new(52.1, 21.1).unwrap());
    exact.station.location_precision = LocationPrecision::Exact;
    exact.station.location_name = Some("Warszawa".to_string());
    let no_match = city_station("NoMatch", "Atlantyda");
    let ambiguous = city_station("Ambiguous", "Łódź");

    let parsed = || ParseResult {
        data: ParsedData::Stations(vec![
            city.clone(),
            city_two.clone(),
            exact.clone(),
            no_match.clone(),
            ambiguous.clone(),
        ]),
        rows_read: 5,
        rows_skipped: 0,
        issues: Vec::new(),
    };

    // The first ingest has no reference rows yet, so the city-only stations are
    // stored as UNKNOWN. Seeding afterwards proves the one-time MODIFIED path.
    let first = run_parsed(&ctx, &snapshot(), parsed()).await.unwrap();
    assert_eq!(first.inserted, 5);

    seed_city_centroid(&pool, "Warszawa", "warszawa", 52.2297, 21.0122).await;
    seed_city_centroid(&pool, "Łódź", "lodz", 51.7706, 19.4740).await;
    seed_city_centroid(&pool, "Łódź", "lodz", 52.2545, 16.7423).await;

    let second = run_parsed(&ctx, &snapshot(), parsed()).await.unwrap();
    assert_eq!(second.updated, 2, "only the two city-only stations change");

    let city_row: (Option<f64>, Option<f64>, String) = sqlx::query_as(
        "SELECT ST_Y(location::geometry)::float8, ST_X(location::geometry)::float8, \
                location_precision::text \
         FROM stations WHERE station_name = 'City'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(city_row.2, "CITY");
    assert_eq!(city_row.0, Some(52.2297));
    assert_eq!(city_row.1, Some(21.0122));

    let exact_row: (Option<f64>, String) = sqlx::query_as(
        "SELECT ST_Y(location::geometry)::float8, location_precision::text \
         FROM stations WHERE station_name = 'Exact'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(exact_row.0, Some(52.1));
    assert_eq!(exact_row.1, "EXACT");

    let unmatched: Vec<(Option<f64>, String)> = sqlx::query_as(
        "SELECT ST_Y(location::geometry)::float8, location_precision::text \
         FROM stations WHERE station_name IN ('NoMatch', 'Ambiguous') ORDER BY station_name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(unmatched.len(), 2);
    for (latitude, precision) in unmatched {
        assert_eq!(latitude, None);
        assert_eq!(precision, "UNKNOWN");
    }

    let provenance: (
        Option<String>,
        Option<String>,
        Option<String>,
        serde_json::Value,
    ) = sqlx::query_as(
        "SELECT ss.source_record_id, ss.source_dataset, ss.source_license, ss.raw \
             FROM station_sources ss \
             JOIN stations s ON s.id = ss.station_id \
             WHERE s.station_name = 'City' AND ss.source_dataset = 'geonames-pl-cities'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(provenance.0, None);
    assert_eq!(provenance.1.as_deref(), Some("geonames-pl-cities"));
    assert_eq!(provenance.2.as_deref(), Some("CC BY 4.0"));
    assert_eq!(provenance.3["city_centroid"]["name"], "Warszawa");
    assert_eq!(provenance.3["city_centroid"]["version"], "2026-11-07");

    // Both stations in the same city/source must get their own provenance row;
    // the identity index is scoped by station_id.
    let shared_city_provenance: Vec<(String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT s.station_name, ss.source_dataset, ss.source_license \
         FROM station_sources ss \
         JOIN stations s ON s.id = ss.station_id \
         WHERE s.station_name IN ('City', 'CityTwo') \
           AND ss.source_dataset = 'geonames-pl-cities' \
         ORDER BY s.station_name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(shared_city_provenance.len(), 2);
    assert_eq!(shared_city_provenance[0].0, "City");
    assert_eq!(shared_city_provenance[1].0, "CityTwo");
    for (_, dataset, license) in shared_city_provenance {
        assert_eq!(dataset.as_deref(), Some("geonames-pl-cities"));
        assert_eq!(license.as_deref(), Some("CC BY 4.0"));
    }

    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT h.action::text FROM station_history h \
         JOIN stations s ON s.id = h.station_id \
         WHERE s.station_name = 'City' ORDER BY h.id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(actions, vec!["CREATED", "MODIFIED"]);

    let third = run_parsed(&ctx, &snapshot(), parsed()).await.unwrap();
    assert_eq!(
        third.updated, 0,
        "geocoding is idempotent after the first run"
    );
}

fn db_context(pool: &PgPool, options: RunOptions) -> IngestContext {
    let config = Config::from_lookup(|_| None).expect("config defaults");
    IngestContext::new(config, options, Some(DbWriter::new(pool.clone())), None).expect("context")
}
