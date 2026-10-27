//! dane.gov.pl resource discovery tests.
//!
//! These tests exercise the pure JSON selection logic so they never touch the
//! network. The fixture mirrors the JSON:API payload returned by
//! `api.dane.gov.pl/1.4/datasets/{id}/resources`.

use chrono::NaiveDate;
use uke_ingestor::dane::discover_from_json;
use uke_ingestor::{IngestError, Source};

const RESOURCES: &str = include_str!("fixtures/dane/resources.json");

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
}

#[test]
fn cutoff_selects_latest_resource() {
    let snapshots =
        discover_from_json(Source::Rrl, date(2026, 1, 1), None, RESOURCES).expect("discovery");

    assert_eq!(snapshots.len(), 1);
    let snapshot = &snapshots[0];
    assert_eq!(snapshot.source, Source::Rrl);
    assert_eq!(snapshot.dataset_id, "1070");
    assert_eq!(snapshot.snapshot_date, date(2026, 9, 30));
    assert_eq!(
        snapshot.resource_url,
        "https://api.dane.gov.pl/resources/300,wykaz-pozwolen-wrzesien-2026/file"
    );
    assert_eq!(snapshot.filename, "1070-300.zip");
    assert_eq!(snapshot.format, "zip");
    assert_eq!(snapshot.title, "Wykaz pozwolen radiowych - wrzesien 2026");
    assert_eq!(snapshot.license, "CC BY 4.0");
}

#[test]
fn snapshot_filter_selects_exact_date() {
    let snapshots = discover_from_json(
        Source::Rrl,
        date(2026, 1, 1),
        Some(date(2026, 1, 15)),
        RESOURCES,
    )
    .expect("discovery");

    assert_eq!(snapshots.len(), 1);
    let snapshot = &snapshots[0];
    assert_eq!(snapshot.snapshot_date, date(2026, 1, 15));
    assert_eq!(snapshot.filename, "1070-200.zip");
    assert_eq!(
        snapshot.resource_url,
        "https://api.dane.gov.pl/resources/200,wykaz-pozwolen-styczen-2026/file"
    );
}

#[test]
fn pre_cutoff_only_input_returns_empty() {
    let resources = r#"
    {
      "data": [
        {
          "id": "100",
          "type": "resource",
          "attributes": {
            "title": "Grudzien 2025",
            "data_date": "2025-12-30",
            "format": "zip",
            "files": [
              {
                "format": "zip",
                "download_url": "https://api.dane.gov.pl/resources/100/file"
              }
            ]
          }
        }
      ]
    }
    "#;

    let snapshots =
        discover_from_json(Source::Rrl, date(2026, 1, 1), None, resources).expect("discovery");

    assert!(snapshots.is_empty());
}

#[test]
fn skips_files_without_download_url() {
    let snapshots =
        discover_from_json(Source::Rrl, date(2026, 1, 1), None, RESOURCES).expect("discovery");

    assert_eq!(snapshots.len(), 1);
    assert_eq!(
        snapshots[0].resource_url,
        "https://api.dane.gov.pl/resources/300,wykaz-pozwolen-wrzesien-2026/file"
    );
}

#[test]
fn newest_resource_without_any_download_url_is_rejected() {
    let resources = r#"
    {
      "data": [
        {
          "id": "300",
          "type": "resource",
          "attributes": {
            "title": "Wrzesien 2026",
            "data_date": "2026-09-30",
            "format": "zip",
            "files": [
              {
                "format": "zip",
                "download_url": null
              }
            ]
          }
        },
        {
          "id": "200",
          "type": "resource",
          "attributes": {
            "title": "Styczen 2026",
            "data_date": "2026-01-15",
            "format": "zip",
            "files": [
              {
                "format": "zip",
                "download_url": "https://api.dane.gov.pl/resources/200/file"
              }
            ]
          }
        }
      ]
    }
    "#;

    let error = discover_from_json(Source::Rrl, date(2026, 1, 1), None, resources)
        .expect_err("newest resource has no downloadable file");

    assert!(
        matches!(error, IngestError::Parse(message) if message.contains("1070") && message.contains("300"))
    );
}

#[test]
fn id_tie_break_selects_highest_numeric_id() {
    let resources = r#"
    {
      "data": [
        {
          "id": "300",
          "type": "resource",
          "attributes": {
            "title": "Wrzesien 2026 - starszy",
            "data_date": "2026-09-30",
            "format": "zip",
            "files": [
              {
                "format": "zip",
                "download_url": "https://api.dane.gov.pl/resources/300/file"
              }
            ]
          }
        },
        {
          "id": "400",
          "type": "resource",
          "attributes": {
            "title": "Wrzesien 2026 - nowszy",
            "data_date": "2026-09-30",
            "format": "zip",
            "files": [
              {
                "format": "zip",
                "download_url": "https://api.dane.gov.pl/resources/400/file"
              }
            ]
          }
        }
      ]
    }
    "#;

    let snapshots =
        discover_from_json(Source::Rrl, date(2026, 1, 1), None, resources).expect("discovery");

    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].filename, "1070-400.zip");
    assert_eq!(
        snapshots[0].resource_url,
        "https://api.dane.gov.pl/resources/400/file"
    );
}

#[test]
fn cutoff_boundary_includes_the_cutoff_date() {
    let resources = r#"
    {
      "data": [
        {
          "id": "150",
          "type": "resource",
          "attributes": {
            "title": "Styczen 2026",
            "data_date": "2026-01-01",
            "format": "zip",
            "files": [
              {
                "format": "zip",
                "download_url": "https://api.dane.gov.pl/resources/150/file"
              }
            ]
          }
        }
      ]
    }
    "#;

    let snapshots =
        discover_from_json(Source::Rrl, date(2026, 1, 1), None, resources).expect("discovery");

    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].snapshot_date, date(2026, 1, 1));
}

#[test]
fn unknown_snapshot_date_returns_empty() {
    let snapshots = discover_from_json(
        Source::Rrl,
        date(2026, 1, 1),
        Some(date(2026, 2, 1)),
        RESOURCES,
    )
    .expect("discovery");

    assert!(snapshots.is_empty());
}

#[test]
fn source_without_dane_dataset_is_rejected() {
    let error = discover_from_json(Source::Pkp, date(2026, 1, 1), None, RESOURCES)
        .expect_err("PKP is not published on dane.gov.pl");

    assert!(matches!(error, IngestError::Config(message) if message.contains("PKP")));
}

#[test]
fn malformed_json_is_rejected() {
    let error = discover_from_json(Source::Rrl, date(2026, 1, 1), None, "not json")
        .expect_err("malformed payload");

    assert!(matches!(error, IngestError::Http(_)));
}

#[test]
fn missing_data_field_is_rejected() {
    let error = discover_from_json(Source::Rrl, date(2026, 1, 1), None, "{}")
        .expect_err("missing data must not look like an empty resource list");

    assert!(matches!(error, IngestError::Http(_)));
}

#[test]
fn malformed_data_date_names_resource_and_value() {
    let resources = r#"{"data":[{"id":"bad-date","attributes":{"data_date":"yesterday"}}]}"#;

    let error = discover_from_json(Source::Rrl, date(2026, 1, 1), None, resources)
        .expect_err("malformed dates must fail discovery");

    assert!(
        matches!(error, IngestError::Parse(message) if message.contains("bad-date") && message.contains("yesterday"))
    );
}

#[test]
fn rfc3339_offset_data_date_is_accepted() {
    let resources = r#"{"data":[{"id":"offset","attributes":{"data_date":"2026-09-30T12:00:00+02:00","files":[{"download_url":"https://example.test/resource.zip"}]}}]}"#;

    let snapshots = discover_from_json(Source::Rrl, date(2026, 1, 1), None, resources)
        .expect("RFC3339 date should parse");

    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].snapshot_date, date(2026, 9, 30));
}

#[test]
fn null_data_date_is_skipped() {
    let resources = r#"{"data":[{"id":"undated","attributes":{"data_date":null,"files":[{"download_url":"https://example.test/resource.zip"}]}}]}"#;

    let snapshots = discover_from_json(Source::Rrl, date(2026, 1, 1), None, resources)
        .expect("null data date should be skipped");

    assert!(snapshots.is_empty());
}
