//! PKP line-register and GSM-R parser tests.
//!
//! Fixtures are generated in memory with the real PLK workbook shape: the
//! `dane` worksheet carries five metadata rows before the header row. The
//! canonical rows come from the published network-statement attachments.

use bytes::Bytes;
use chrono::{NaiveDate, TimeZone, Utc};
use rust_xlsxwriter::Workbook;
use sqlx::PgPool;
use uke_ingestor::archive::{RawArchive, RawFile};
use uke_ingestor::dane::Snapshot;
use uke_ingestor::db::DbWriter;
use uke_ingestor::drafts::{ParseContext, ParseResult, ParsedData};
use uke_ingestor::sha256_hex;
use uke_ingestor::sources::pkp::{self, PKP_GSM_R, PKP_LINES};
use uke_ingestor::{IngestError, Source};

const METADATA_ROWS: u32 = 5;

const LINE_HEADERS: [&str; 7] = [
    "Nr linii",
    "Nazwa",
    "Nazwa początku linii",
    "Km początku",
    "Nazwa końca linii",
    "Km końca",
    "Uwagi",
];

const GSM_R_HEADERS: [&str; 6] = [
    "Zakład Linii Kolejowych",
    "Nr linii",
    "Wersja wzorca GSM-R",
    "Początek obszaru GSM-R",
    "Koniec obszaru GSM-R",
    "Uwagi",
];

fn snapshot_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 10, 26).expect("valid test date")
}

fn snapshot(dataset: &str) -> Snapshot {
    Snapshot {
        source: Source::Pkp,
        dataset_id: dataset.to_string(),
        snapshot_date: snapshot_date(),
        resource_url: "https://example.test/pkp.xlsx".to_string(),
        filename: "pkp.xlsx".to_string(),
        format: "xlsx".to_string(),
        title: "PKP network statement".to_string(),
        license: "PLK".to_string(),
    }
}

fn context(dataset: &str) -> ParseContext {
    ParseContext::new(
        snapshot(dataset),
        Utc.with_ymd_and_hms(2026, 10, 27, 12, 0, 0)
            .single()
            .expect("valid test timestamp"),
    )
}

/// Builds an archive the way the pipeline does for a downloaded snapshot.
fn archive_for(dataset: &str, bytes: Vec<u8>) -> RawArchive {
    RawArchive::from_bytes(&snapshot(dataset), Bytes::from(bytes), u64::MAX).expect("build archive")
}

/// Builds a single-file archive, as a bare XLSX snapshot may be stored.
fn single_file_archive(dataset: &str, bytes: Vec<u8>) -> RawArchive {
    let bytes = Bytes::from(bytes);
    let snapshot = snapshot(dataset);
    RawArchive {
        snapshot,
        sha256: sha256_hex(&bytes),
        files: vec![RawFile {
            name: "pkp.xlsx".to_string(),
            bytes: bytes.clone(),
        }],
        bytes,
    }
}

/// Builds a workbook with five metadata rows, then `headers`, then `rows`.
fn build_workbook(
    sheet_name: &str,
    headers: &[&str],
    english_headers: Option<&[&str]>,
    rows: &[Vec<&str>],
) -> Vec<u8> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name(sheet_name).expect("name worksheet");

    for row in 0..METADATA_ROWS {
        sheet
            .write_string(
                row,
                0,
                format!("REGULAMIN SIECI 2026/2027 — wiersz {}", row + 1),
            )
            .expect("write metadata row");
    }

    for (column, header) in headers.iter().enumerate() {
        sheet
            .write_string(METADATA_ROWS, column as u16, *header)
            .expect("write header");
    }

    let data_start = if let Some(english) = english_headers {
        for (column, header) in english.iter().enumerate() {
            sheet
                .write_string(METADATA_ROWS + 1, column as u16, *header)
                .expect("write English header");
        }
        METADATA_ROWS + 2
    } else {
        METADATA_ROWS + 1
    };

    for (offset, row) in rows.iter().enumerate() {
        let row_index = data_start + offset as u32;
        for (column, value) in row.iter().enumerate() {
            let column = column as u16;
            if value.is_empty() {
                continue;
            }
            if let Ok(number) = value.parse::<f64>() {
                sheet
                    .write_number(row_index, column, number)
                    .expect("write number");
            } else {
                sheet
                    .write_string(row_index, column, *value)
                    .expect("write text");
            }
        }
    }

    workbook.save_to_buffer().expect("serialize workbook")
}

fn lines_workbook() -> Vec<u8> {
    let rows = vec![
        vec![
            " 1 ",
            "WARSZAWA ZACHODNIA - KATOWICE",
            "WARSZAWA ZACHODNIA",
            "2.405",
            "KATOWICE",
            "318.686",
            "line one note",
        ],
        vec![
            "2",
            "WARSZAWA ZACHODNIA - TERESPOL",
            "WARSZAWA ZACHODNIA",
            "-2.425",
            "GRANICA PAŃSTWA",
            "211.657",
            "line two note",
        ],
    ];
    build_workbook("dane", &LINE_HEADERS, None, &rows)
}

fn gsm_r_workbook() -> Vec<u8> {
    let rows = vec![vec![
        "IZ WARSZAWA",
        "9",
        "Baseline 1",
        "16.79",
        "70.55",
        "note",
    ]];
    build_workbook("dane", &GSM_R_HEADERS, None, &rows)
}

fn parse_lines() -> ParseResult {
    let archive = archive_for(PKP_LINES, lines_workbook());
    pkp::parse_lines(&archive, &context(PKP_LINES)).expect("parse PKP lines")
}

fn parse_gsm_r() -> ParseResult {
    let archive = archive_for(PKP_GSM_R, gsm_r_workbook());
    pkp::parse_gsm_r(&archive, &context(PKP_GSM_R)).expect("parse PKP GSM-R")
}

fn lines(result: ParseResult) -> Vec<uke_ingestor::drafts::PkpLineRow> {
    match result.data {
        ParsedData::PkpLines(lines) => lines,
        other => panic!("expected PKP lines, got {other:?}"),
    }
}

fn segments(result: ParseResult) -> Vec<uke_ingestor::drafts::PkpGsmRRow> {
    match result.data {
        ParsedData::PkpGsmR(segments) => segments,
        other => panic!("expected PKP GSM-R segments, got {other:?}"),
    }
}

#[test]
fn parses_pkp_lines_from_dane_sheet() {
    let result = parse_lines();

    assert_eq!(result.rows_read, 2);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let lines = lines(result);
    assert_eq!(lines.len(), 2);

    let first = &lines[0];
    assert_eq!(first.line_number, "1");
    assert_eq!(first.name, "WARSZAWA ZACHODNIA - KATOWICE");
    assert_eq!(first.start_point.as_deref(), Some("WARSZAWA ZACHODNIA"));
    assert_eq!(first.start_km, Some(2.405));
    assert_eq!(first.end_point.as_deref(), Some("KATOWICE"));
    assert_eq!(first.end_km, Some(318.686));
    assert_eq!(first.notes.as_deref(), Some("line one note"));
    assert_eq!(first.source.as_deref(), Some("PLK"));
    assert_eq!(
        first.source_url.as_deref(),
        Some("https://example.test/pkp.xlsx")
    );
    assert_eq!(first.valid_from, None);
    assert_eq!(first.valid_to, None);

    let second = &lines[1];
    assert_eq!(second.line_number, "2");
    assert_eq!(second.name, "WARSZAWA ZACHODNIA - TERESPOL");
    assert_eq!(second.start_km, Some(-2.425));
    assert_eq!(second.end_point.as_deref(), Some("GRANICA PAŃSTWA"));
    assert_eq!(second.end_km, Some(211.657));
    assert_eq!(second.notes.as_deref(), Some("line two note"));
}

#[test]
fn parses_single_file_xlsx_archive() {
    let archive = single_file_archive(PKP_LINES, lines_workbook());

    let result = pkp::parse_lines(&archive, &context(PKP_LINES)).expect("parse PKP lines");

    assert_eq!(result.rows_read, 2);
    assert_eq!(lines(result).len(), 2);
}

#[test]
fn parses_pkp_gsm_r_from_dane_sheet() {
    let result = parse_gsm_r();

    assert_eq!(result.rows_read, 1);
    assert!(
        result.issues.is_empty(),
        "unexpected issues: {:?}",
        result.issues
    );

    let segments = segments(result);
    assert_eq!(segments.len(), 1);
    let segment = &segments[0];
    assert_eq!(segment.line_number, "9");
    assert_eq!(segment.region.as_deref(), Some("IZ WARSZAWA"));
    assert_eq!(segment.gsm_r_baseline.as_deref(), Some("Baseline 1"));
    assert_eq!(segment.start_km, Some(16.79));
    assert_eq!(segment.end_km, Some(70.55));
    assert_eq!(segment.notes.as_deref(), Some("note"));
    assert_eq!(segment.source.as_deref(), Some("PLK"));
    assert_eq!(
        segment.source_url.as_deref(),
        Some("https://example.test/pkp.xlsx")
    );
}

#[test]
fn dispatches_on_pkp_dataset_id() {
    let lines_archive = archive_for(PKP_LINES, lines_workbook());
    let result = pkp::parse(&lines_archive, &context(PKP_LINES)).expect("dispatch PKP lines");
    assert!(matches!(result.data, ParsedData::PkpLines(rows) if rows.len() == 2));

    let gsm_r_archive = archive_for(PKP_GSM_R, gsm_r_workbook());
    let result = pkp::parse(&gsm_r_archive, &context(PKP_GSM_R)).expect("dispatch PKP GSM-R");
    assert!(matches!(result.data, ParsedData::PkpGsmR(rows) if rows.len() == 1));

    let unknown = archive_for("PKP_UNKNOWN", lines_workbook());
    let error = pkp::parse(&unknown, &context("PKP_UNKNOWN")).expect_err("unknown dataset");
    assert!(
        matches!(error, IngestError::Parse(ref message) if message.contains("PKP_UNKNOWN")),
        "unexpected error: {error}"
    );
}

#[test]
fn skips_malformed_rows_as_issues() {
    let rows = vec![
        vec![
            "1",
            "WARSZAWA ZACHODNIA - KATOWICE",
            "WARSZAWA ZACHODNIA",
            "2.405",
            "KATOWICE",
            "318.686",
            "ok",
        ],
        vec!["2", "BROKEN LINE", "", "not-a-number", "", "", "broken"],
    ];
    let archive = archive_for(
        PKP_LINES,
        build_workbook("dane", &LINE_HEADERS, None, &rows),
    );
    let result = pkp::parse_lines(&archive, &context(PKP_LINES)).expect("parse PKP lines");

    assert_eq!(result.rows_read, 2);
    assert_eq!(result.rows_skipped, 1, "one malformed source row");
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].row, 8);
    assert!(result.issues[0].message.contains("km początku"));
    assert_eq!(lines(result).len(), 1);
}

#[test]
fn skips_the_repeated_english_header_row() {
    let rows = vec![vec![
        "1",
        "WARSZAWA ZACHODNIA - KATOWICE",
        "WARSZAWA ZACHODNIA",
        "2.405",
        "KATOWICE",
        "318.686",
        "ok",
    ]];
    let english = [
        "Line No.",
        "Line name",
        "Name of line starting point",
        "Km of starting point",
        "Name of line end point",
        "Km of end point",
        "Notes",
    ];
    let archive = archive_for(
        PKP_LINES,
        build_workbook("dane", &LINE_HEADERS, Some(&english), &rows),
    );
    let result = pkp::parse_lines(&archive, &context(PKP_LINES)).expect("parse PKP lines");

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    assert!(result.issues.is_empty(), "issue: {:?}", result.issues);
    assert_eq!(lines(result).len(), 1);
}

#[test]
fn skips_the_repeated_english_gsm_r_header_row() {
    let rows = vec![vec![
        "IZ WARSZAWA",
        "9",
        "Baseline 1",
        "16.79",
        "70.55",
        "note",
    ]];
    let english = [
        "PLK Railway Line department",
        "Line No.",
        "GSM-R baseline",
        "GSM-R area starting point",
        "GSM-R area final point",
        "Comments",
    ];
    let archive = archive_for(
        PKP_GSM_R,
        build_workbook("dane", &GSM_R_HEADERS, Some(&english), &rows),
    );
    let result = pkp::parse_gsm_r(&archive, &context(PKP_GSM_R)).expect("parse PKP GSM-R");

    assert_eq!(result.rows_read, 1);
    assert_eq!(result.rows_skipped, 0);
    assert!(result.issues.is_empty(), "issue: {:?}", result.issues);
    assert_eq!(segments(result).len(), 1);
}

#[test]
fn limit_counts_data_rows() {
    let archive = archive_for(PKP_LINES, lines_workbook());
    let mut ctx = context(PKP_LINES);
    ctx.limit = Some(1);

    let result = pkp::parse_lines(&archive, &ctx).expect("parse PKP lines");

    assert_eq!(result.rows_read, 1);
    assert_eq!(lines(result).len(), 1);
}

#[test]
fn requires_a_dane_sheet() {
    let archive = archive_for(
        PKP_LINES,
        build_workbook(
            "Arkusz1",
            &LINE_HEADERS,
            None,
            &[vec!["1", "LINE", "", "", "", "", ""]],
        ),
    );
    let error = pkp::parse_lines(&archive, &context(PKP_LINES)).expect_err("missing dane sheet");

    assert!(
        matches!(error, IngestError::Parse(ref message) if message.contains("dane")),
        "unexpected error: {error}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pkp_lines_and_segments_upsert(pool: PgPool) {
    let parsed_lines = lines(parse_lines());
    let mut parsed_segments = segments(parse_gsm_r());
    assert_eq!(parsed_lines.len(), 2);
    assert_eq!(parsed_segments.len(), 1);

    // The two-line fixture has no line 9, so retarget the segment to line 1 to
    // exercise the foreign key and the idempotent update path.
    parsed_segments[0].line_number = "1".to_string();

    let snap = snapshot(PKP_LINES);
    let writer = DbWriter::new(pool.clone());

    let first_lines = writer
        .write_pkp_lines(&snap, 0, parsed_lines.clone())
        .await
        .expect("lines are written");
    let first_segments = writer
        .write_pkp_gsm_r(&snap, 0, parsed_segments.clone())
        .await
        .expect("segments are written");

    assert_eq!(first_lines.inserted, 2);
    assert_eq!(first_segments.inserted, 1);

    let second_lines = writer
        .write_pkp_lines(&snap, 0, parsed_lines)
        .await
        .expect("lines are written");
    let second_segments = writer
        .write_pkp_gsm_r(&snap, 0, parsed_segments)
        .await
        .expect("segments are written");

    assert_eq!(second_lines.inserted, 0);
    assert_eq!(second_lines.updated, 2);
    assert_eq!(second_segments.inserted, 0);
    assert_eq!(second_segments.updated, 1);

    let (line_count, segment_count): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM pkp_lines), \
                (SELECT count(*) FROM pkp_gsm_r_segments)",
    )
    .fetch_one(&pool)
    .await
    .expect("PKP tables are readable");
    assert_eq!(line_count, 2);
    assert_eq!(segment_count, 1);

    let (name, region, start_km): (String, Option<String>, Option<f64>) = sqlx::query_as(
        "SELECT l.name, s.region, s.start_km::float8 \
         FROM pkp_lines l JOIN pkp_gsm_r_segments s USING (line_number) \
         WHERE s.line_number = '1'",
    )
    .fetch_one(&pool)
    .await
    .expect("segment joins its line");
    assert_eq!(name, "WARSZAWA ZACHODNIA - KATOWICE");
    assert_eq!(region.as_deref(), Some("IZ WARSZAWA"));
    assert_eq!(start_km, Some(16.79));
}
