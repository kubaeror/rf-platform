//! Tests for the shared pipeline seam (`run_parsed`) and source error reporting.

use chrono::NaiveDate;
use core_models::enums::{DataQuality, SourceType, StationKind};
use core_models::models::StationDraft;
use uke_ingestor::config::Config;
use uke_ingestor::dane::Snapshot;
use uke_ingestor::drafts::{ParseResult, ParsedData, ParsedStation};
use uke_ingestor::error::IngestError;
use uke_ingestor::pipeline::{IngestContext, RunOptions, run_all, run_parsed};
use uke_ingestor::sources::Source;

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
    assert_eq!(counts.inserted, 0);
    assert_eq!(counts.updated, 0);
    assert_eq!(counts.expired, 0);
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
async fn validation_error_fails_unless_skip_invalid() {
    let mut invalid = station("Invalid");
    invalid.station.valid_from = Some(date(2027, 1, 1));
    invalid.station.valid_to = Some(date(2026, 1, 1));
    let parsed = ParseResult {
        data: ParsedData::Stations(vec![invalid]),
        rows_read: 1,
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
async fn run_all_reports_every_source_error() {
    let ctx = context(RunOptions {
        dry_run: true,
        ..RunOptions::default()
    });

    let reports = run_all(&ctx).await;

    assert_eq!(reports.len(), Source::all().len());
    assert!(reports.iter().all(|report| report.error.is_some()));
    assert!(
        reports
            .iter()
            .any(|report| report.error.as_deref().unwrap_or("").contains("discovery"))
    );
}

#[tokio::test]
async fn fail_fast_stops_after_the_first_source_error() {
    let ctx = context(RunOptions {
        dry_run: true,
        fail_fast: true,
        ..RunOptions::default()
    });

    let reports = run_all(&ctx).await;

    assert_eq!(reports.len(), 1);
    assert!(reports[0].error.is_some());
}
