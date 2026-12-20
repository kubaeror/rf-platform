//! PKP line-register and GSM-R parser, plus the curated reference seed.
//!
//! PLK publishes two XLSX attachments: the line register (`PKP_LINES`) and the
//! GSM-R coverage register (`PKP_GSM_R`). Both workbooks carry metadata rows
//! before the header, so the header is located by column name rather than by a
//! fixed row index. The curated PKP reference channels live in a CSV seed file
//! under `backend/data/reference`.

use std::collections::HashMap;
use std::path::Path;

use chrono::Utc;

use crate::archive::{RawArchive, RawFile};
use crate::bip::PlkClient;
use crate::common::{Cell, decode_text, read_xlsx_sheets};
use crate::dane::{DiscoveryOutcome, Snapshot};
use crate::db::DbWriter;
use crate::drafts::{
    ParseContext, ParseIssue, ParseResult, ParsedData, PkpGsmRRow, PkpLineRow, ReferenceChannelRow,
    RunCounts,
};
use crate::error::{IngestError, Result};
use crate::pipeline::IngestContext;
use crate::sources::Source;

/// Dataset identifier of the PLK line register.
pub const PKP_LINES: &str = "PKP_LINES";

/// Dataset identifier of the PLK GSM-R register.
pub const PKP_GSM_R: &str = "PKP_GSM_R";

/// Dataset identifier of the curated reference seed.
pub const PKP_REFERENCE: &str = "PKP_REFERENCE";

/// Source label recorded on parsed PKP rows.
const PKP_SOURCE: &str = "PLK";

/// Licence of the curated reference seed.
const REFERENCE_LICENSE: &str = "CC BY 4.0";

/// Normalized headers that identify the line-register header row.
const LINE_HEADER_MARKERS: [&str; 2] = ["nr linii", "nazwa"];

/// Normalized headers that identify the GSM-R header row.
const GSM_R_HEADER_MARKERS: [&str; 2] = ["nr linii", "wersja wzorca gsm-r"];

/// Discovers the PLK line and GSM-R snapshots.
pub async fn discover(ctx: &IngestContext) -> Result<DiscoveryOutcome> {
    let client = plk_client(ctx);
    match client.discover_cached(&ctx.http).await? {
        DiscoveryOutcome::Snapshots(snapshots) => Ok(DiscoveryOutcome::Snapshots(
            snapshots
                .into_iter()
                .filter(|snapshot| matches!(snapshot.dataset_id.as_str(), PKP_LINES | PKP_GSM_R))
                .collect(),
        )),
        DiscoveryOutcome::NotModified => Ok(DiscoveryOutcome::NotModified),
    }
}

/// Unconditional discovery fallback after an unmapped 304.
pub async fn discover_fresh(ctx: &IngestContext) -> Result<Vec<Snapshot>> {
    Ok(plk_client(ctx)
        .discover_fresh(&ctx.http)
        .await?
        .into_iter()
        .filter(|snapshot| matches!(snapshot.dataset_id.as_str(), PKP_LINES | PKP_GSM_R))
        .collect())
}

fn plk_client(ctx: &IngestContext) -> PlkClient {
    match &ctx.config.plk_page_url {
        Some(url) => PlkClient::with_page_url(url.clone()),
        None => PlkClient::new(),
    }
}

/// Parses a PKP snapshot by its dataset identifier.
///
/// Task 17 wires this into [`crate::sources::Source::parse`]; the parser is
/// exposed separately so tests and fixture runs can dispatch directly.
pub fn parse(archive: &RawArchive, ctx: &ParseContext) -> Result<ParseResult> {
    match archive.snapshot.dataset_id.as_str() {
        PKP_LINES => parse_lines(archive, ctx),
        PKP_GSM_R => parse_gsm_r(archive, ctx),
        other => Err(IngestError::Parse(format!(
            "archive {} has unknown PKP dataset {other:?}; expected {PKP_LINES} or {PKP_GSM_R}",
            archive.snapshot.filename
        ))),
    }
}

/// Parses the PLK line register.
pub fn parse_lines(archive: &RawArchive, ctx: &ParseContext) -> Result<ParseResult> {
    let (rows, rows_read, rows_skipped, issues) =
        parse_rows(archive, ctx, &LINE_HEADER_MARKERS, parse_line_row)?;
    Ok(ParseResult {
        data: ParsedData::PkpLines(rows),
        rows_read,
        rows_skipped,
        issues,
    })
}

/// Parses the PLK GSM-R coverage register.
pub fn parse_gsm_r(archive: &RawArchive, ctx: &ParseContext) -> Result<ParseResult> {
    let (rows, rows_read, rows_skipped, issues) =
        parse_rows(archive, ctx, &GSM_R_HEADER_MARKERS, parse_gsm_r_row)?;
    Ok(ParseResult {
        data: ParsedData::PkpGsmR(rows),
        rows_read,
        rows_skipped,
        issues,
    })
}

/// The worksheets of one workbook together with the sheet names.
struct DaneSheet {
    names: Vec<String>,
    rows: Vec<Vec<Cell>>,
}

/// Parses every XLSX workbook in `archive` through `parse_row`.
///
/// The `dane` sheet and its header row are required; malformed data rows become
/// issues and are skipped. `ctx.limit` counts data rows, including skipped ones.
fn parse_rows<T>(
    archive: &RawArchive,
    ctx: &ParseContext,
    required_headers: &[&str],
    parse_row: impl Fn(
        &[Cell],
        &HashMap<String, usize>,
        &ParseContext,
    ) -> std::result::Result<T, String>,
) -> Result<(Vec<T>, usize, usize, Vec<ParseIssue>)> {
    let mut parsed = Vec::new();
    let mut issues = Vec::new();
    let mut rows_read = 0;
    let mut rows_skipped = 0;

    for (file, bytes) in select_workbooks(archive)? {
        let sheet = read_dane_sheet(archive, file, bytes)?;
        let header = find_header_row(&sheet.rows, required_headers).ok_or_else(|| {
            IngestError::Parse(format!(
                "archive {} file {} has no header row with {}; sheets: [{}]",
                archive.snapshot.filename,
                file,
                required_headers
                    .iter()
                    .map(|header| format!("{header:?}"))
                    .collect::<Vec<_>>()
                    .join(" and "),
                sheet.names.join(", ")
            ))
        })?;
        let columns = header_columns(&sheet.rows[header]);

        for (offset, row) in sheet.rows[header + 1..].iter().enumerate() {
            if row.iter().all(Cell::is_blank) || is_repeated_english_header(row) {
                continue;
            }
            if reached_limit(rows_read, ctx.limit) {
                break;
            }
            rows_read += 1;

            match parse_row(row, &columns, ctx) {
                Ok(value) => parsed.push(value),
                Err(message) => {
                    rows_skipped += 1;
                    issues.push(ParseIssue::skipped(file, header + offset + 2, message));
                }
            }
        }

        if reached_limit(rows_read, ctx.limit) {
            break;
        }
    }

    Ok((parsed, rows_read, rows_skipped, issues))
}

/// Selects the XLSX workbooks in `archive`.
///
/// A bare XLSX download is one ZIP-magic file named after the snapshot, so it
/// is accepted even when its name lacks the extension. If the archive
/// extractor split a bare XLSX into its package parts, the original snapshot
/// bytes are used instead.
fn select_workbooks(archive: &RawArchive) -> Result<Vec<(&str, &[u8])>> {
    let entries = || {
        archive
            .files
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };

    let workbooks = archive
        .files
        .iter()
        .filter(|file| is_xlsx(&file.name))
        .map(|file| (file.name.as_str(), file.bytes.as_ref()))
        .collect::<Vec<_>>();
    if !workbooks.is_empty() {
        return Ok(workbooks);
    }

    if let Some(file) = bare_xlsx(archive) {
        return Ok(vec![(file.name.as_str(), file.bytes.as_ref())]);
    }
    if read_xlsx_sheets(&archive.bytes).is_ok() {
        return Ok(vec![(
            archive.snapshot.filename.as_str(),
            archive.bytes.as_ref(),
        )]);
    }

    Err(IngestError::Parse(format!(
        "archive {} contains no XLSX files; entries: [{}]",
        archive.snapshot.filename,
        entries()
    )))
}

/// Returns the sole file when it is a bare XLSX download named after the
/// snapshot.
fn bare_xlsx(archive: &RawArchive) -> Option<&RawFile> {
    if archive.files.len() != 1 {
        return None;
    }
    let file = &archive.files[0];
    if file.name != archive.snapshot.filename {
        return None;
    }
    let magic = file.bytes.get(..4)?;
    (magic == b"PK\x03\x04" || magic == b"PK\x05\x06" || magic == b"PK\x07\x08").then_some(file)
}

/// Reads the sheet whose name contains `dane` (case-insensitive).
fn read_dane_sheet(archive: &RawArchive, file: &str, bytes: &[u8]) -> Result<DaneSheet> {
    let sheets =
        read_xlsx_sheets(bytes).map_err(|error| IngestError::Parse(format!("{file}: {error}")))?;
    let names = sheets
        .iter()
        .map(|(name, _)| name.clone())
        .collect::<Vec<_>>();

    let Some((_, rows)) = sheets
        .into_iter()
        .find(|(name, _)| name.to_lowercase().contains("dane"))
    else {
        return Err(IngestError::Parse(format!(
            "archive {} file {} has no sheet containing \"dane\"; sheets: [{}]",
            archive.snapshot.filename,
            file,
            names.join(", ")
        )));
    };

    Ok(DaneSheet { names, rows })
}

/// Finds the first row whose normalized cells contain every marker.
/// The PLK workbooks repeat the header in English on the row after the
/// Polish header. It is table chrome, not a data row.
fn is_repeated_english_header(row: &[Cell]) -> bool {
    const LABELS: [&str; 8] = [
        "line no.",
        "line name",
        "km of starting point",
        "km of end point",
        "plk railway line department",
        "gsm-r baseline",
        "gsm-r area starting point",
        "gsm-r area final point",
    ];
    row.iter()
        .map(normalized_cell)
        .any(|cell| LABELS.contains(&cell.as_str()))
}

fn find_header_row(rows: &[Vec<Cell>], required: &[&str]) -> Option<usize> {
    rows.iter().position(|row| {
        let headers = row.iter().map(normalized_cell).collect::<Vec<_>>();
        required
            .iter()
            .all(|required| headers.iter().any(|header| header == required))
    })
}

/// Maps normalized header names to their first column index.
fn header_columns(row: &[Cell]) -> HashMap<String, usize> {
    let mut columns = HashMap::new();
    for (index, cell) in row.iter().enumerate() {
        let header = normalized_cell(cell);
        if !header.is_empty() {
            columns.entry(header).or_insert(index);
        }
    }
    columns
}

/// Normalizes an XLSX header: strips a BOM, collapses whitespace, lowercases.
fn normalize_header(raw: &str) -> String {
    raw.replace('\u{feff}', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn normalized_cell(cell: &Cell) -> String {
    cell.as_string()
        .map(|value| normalize_header(&value))
        .unwrap_or_default()
}

/// Returns a trimmed, non-empty text cell; `-` means absent.
fn text(row: &[Cell], columns: &HashMap<String, usize>, header: &str) -> Option<String> {
    let index = *columns.get(header)?;
    let cell = row.get(index)?;
    if cell.is_blank() {
        return None;
    }
    let value = cell.as_string()?;
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed == "-" {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn required_text(
    row: &[Cell],
    columns: &HashMap<String, usize>,
    header: &str,
) -> std::result::Result<String, String> {
    text(row, columns, header).ok_or_else(|| format!("missing {header:?}"))
}

/// Parses an optional numeric cell, accepting comma or dot decimals.
fn number(
    row: &[Cell],
    columns: &HashMap<String, usize>,
    header: &str,
) -> std::result::Result<Option<f64>, String> {
    let Some(index) = columns.get(header) else {
        return Ok(None);
    };
    let Some(cell) = row.get(*index) else {
        return Ok(None);
    };
    if cell.is_blank() {
        return Ok(None);
    }
    if let Some(value) = cell.as_string() {
        let trimmed = value.trim();
        if trimmed.is_empty() || trimmed == "-" {
            return Ok(None);
        }
    }

    cell.as_f64()
        .map(Some)
        .ok_or_else(|| format!("invalid number in {header:?}"))
}

fn parse_line_row(
    row: &[Cell],
    columns: &HashMap<String, usize>,
    ctx: &ParseContext,
) -> std::result::Result<PkpLineRow, String> {
    Ok(PkpLineRow {
        line_number: required_text(row, columns, "nr linii")?,
        name: required_text(row, columns, "nazwa")?,
        start_point: text(row, columns, "nazwa początku linii"),
        start_km: number(row, columns, "km początku")?,
        end_point: text(row, columns, "nazwa końca linii"),
        end_km: number(row, columns, "km końca")?,
        notes: text(row, columns, "uwagi"),
        source: Some(PKP_SOURCE.to_string()),
        source_url: Some(ctx.snapshot.resource_url.clone()),
        valid_from: None,
        valid_to: None,
    })
}

fn parse_gsm_r_row(
    row: &[Cell],
    columns: &HashMap<String, usize>,
    ctx: &ParseContext,
) -> std::result::Result<PkpGsmRRow, String> {
    Ok(PkpGsmRRow {
        line_number: required_text(row, columns, "nr linii")?,
        region: text(row, columns, "zakład linii kolejowych"),
        gsm_r_baseline: text(row, columns, "wersja wzorca gsm-r"),
        start_km: number(row, columns, "początek obszaru gsm-r")?,
        end_km: number(row, columns, "koniec obszaru gsm-r")?,
        notes: text(row, columns, "uwagi"),
        source: Some(PKP_SOURCE.to_string()),
        source_url: Some(ctx.snapshot.resource_url.clone()),
    })
}

/// Parses the curated reference CSV at `path`.
pub fn parse_reference_csv(path: &Path) -> Result<Vec<ReferenceChannelRow>> {
    let bytes = std::fs::read(path)?;
    parse_reference_csv_bytes(&bytes)
}

/// Parses curated reference CSV bytes.
pub fn parse_reference_csv_bytes(bytes: &[u8]) -> Result<Vec<ReferenceChannelRow>> {
    let text = decode_text(bytes);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes());

    let headers = reader
        .headers()
        .map_err(|error| IngestError::Parse(format!("invalid reference CSV header: {error}")))?
        .iter()
        .map(normalize_header)
        .collect::<Vec<_>>();
    let columns = headers
        .iter()
        .enumerate()
        .map(|(index, header)| (header.clone(), index))
        .collect::<HashMap<_, _>>();

    for required in ["channel_group", "channel_name", "freq_hz", "confidence"] {
        if !columns.contains_key(required) {
            return Err(IngestError::Parse(format!(
                "reference CSV is missing required column {required:?}"
            )));
        }
    }

    let mut rows = Vec::new();
    for (index, record) in reader.records().enumerate() {
        let record = record.map_err(|error| {
            IngestError::Parse(format!("invalid reference CSV row {}: {error}", index + 2))
        })?;
        rows.push(parse_reference_row(&record, &columns, index + 2)?);
    }

    Ok(rows)
}

fn parse_reference_row(
    record: &csv::StringRecord,
    columns: &HashMap<String, usize>,
    row: usize,
) -> Result<ReferenceChannelRow> {
    let field = |name: &str| record_value(record, columns, name);

    let channel_group =
        field("channel_group").ok_or_else(|| reference_error(row, "missing channel_group"))?;
    let channel_name =
        field("channel_name").ok_or_else(|| reference_error(row, "missing channel_name"))?;
    let freq_raw = field("freq_hz").ok_or_else(|| reference_error(row, "missing freq_hz"))?;
    let freq_hz = freq_raw
        .parse::<i64>()
        .map_err(|error| reference_error(row, &format!("invalid freq_hz {freq_raw:?}: {error}")))?;

    let bandwidth_hz = match field("bandwidth_hz") {
        Some(raw) => Some(raw.parse::<i32>().map_err(|error| {
            reference_error(row, &format!("invalid bandwidth_hz {raw:?}: {error}"))
        })?),
        None => None,
    };

    let confidence_raw =
        field("confidence").ok_or_else(|| reference_error(row, "missing confidence"))?;
    let confidence = confidence_raw.to_uppercase();
    if !matches!(confidence.as_str(), "HIGH" | "MEDIUM" | "LOW") {
        return Err(reference_error(
            row,
            &format!("invalid confidence {confidence_raw:?}; expected HIGH, MEDIUM, or LOW"),
        ));
    }

    Ok(ReferenceChannelRow {
        channel_group,
        channel_name,
        freq_hz,
        bandwidth_hz,
        mode: field("mode"),
        description: field("description"),
        geometry: field("geometry").filter(|value| value != "-"),
        line_ids: field("line_ids")
            .map(|value| {
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|part| !part.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        source: field("source"),
        source_url: field("source_url"),
        license: field("license"),
        confidence,
        valid_from: None,
        valid_to: None,
    })
}

fn record_value(
    record: &csv::StringRecord,
    columns: &HashMap<String, usize>,
    name: &str,
) -> Option<String> {
    let index = *columns.get(name)?;
    let value = record.get(index)?.trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn reference_error(row: usize, message: &str) -> IngestError {
    IngestError::Parse(format!("reference CSV row {row}: {message}"))
}

/// Seeds the curated reference channels from a CSV file, returning the upsert
/// counts.
pub async fn seed_reference(writer: &DbWriter, path: &Path) -> Result<RunCounts> {
    let bytes = std::fs::read(path)?;
    let snapshot = reference_snapshot(
        path.to_string_lossy().into_owned(),
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("pkp_channels.csv")
            .to_string(),
    );
    seed_reference_snapshot(writer, &snapshot, &bytes).await
}

/// Seeds the curated reference channels embedded in the binary.
///
/// `run --all` uses this instead of reading a file, so the runtime image does
/// not need the source tree layout.
pub async fn seed_reference_bytes(writer: &DbWriter, bytes: &[u8]) -> Result<RunCounts> {
    let snapshot = reference_snapshot(
        "embedded://data/reference/pkp_channels.csv".to_string(),
        "pkp_channels.csv".to_string(),
    );
    seed_reference_snapshot(writer, &snapshot, bytes).await
}

/// Builds the synthetic snapshot recorded for curated reference rows.
fn reference_snapshot(resource_url: String, filename: String) -> Snapshot {
    Snapshot {
        source: Source::Pkp,
        dataset_id: PKP_REFERENCE.to_string(),
        snapshot_date: Utc::now().date_naive(),
        resource_url,
        filename,
        format: "csv".to_string(),
        title: "PKP reference channels".to_string(),
        license: REFERENCE_LICENSE.to_string(),
    }
}

async fn seed_reference_snapshot(
    writer: &DbWriter,
    snapshot: &Snapshot,
    bytes: &[u8],
) -> Result<RunCounts> {
    let rows = parse_reference_csv_bytes(bytes)?;
    writer.write_reference_channels(snapshot, 0, rows).await
}

fn is_xlsx(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".xlsx")
}

fn reached_limit(rows_read: usize, limit: Option<usize>) -> bool {
    limit.is_some_and(|limit| rows_read >= limit)
}
