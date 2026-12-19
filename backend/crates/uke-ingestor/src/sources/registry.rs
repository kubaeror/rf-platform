//! UKE registry PDF parsers: ships, coast stations, aircraft, and
//! radiolocation/radionavigation stations.
//!
//! Each registry dataset is a single PDF whose `pdftotext -layout` output has
//! one record per licensed station. The four documents share provenance and
//! status rules but differ in their columns, so each has a small line parser
//! here. Records that cannot be parsed become non-fatal [`ParseIssue`]s and
//! never abort the snapshot.

use std::collections::HashSet;

use chrono::NaiveDate;
use core_models::dates::parse_date;
use core_models::enums::{RegistryType, SourceType, StationStatus};
use core_models::keys::registry_entry_business_key;
use core_models::models::RegistryEntryDraft;

use crate::archive::{RawArchive, RawFile};
use crate::bip::{UKE_BIP_LICENSE, UkeBipClient};
use crate::common::decode_text;
use crate::dane::{DiscoveryOutcome, Snapshot};
use crate::drafts::{ParseContext, ParseIssue, ParseResult, ParsedData};
use crate::error::{IngestError, Result};
use crate::pdf;
use crate::pipeline::IngestContext;

/// Ship registry dataset (`statkowe`).
const SHIP_DATASET: &str = "BIP_SHIP";
/// Coast-station registry dataset (`nadbrzeżne`).
const COAST_DATASET: &str = "BIP_COAST";
/// Aircraft registry dataset (`statkowe powietrzne`).
const AIRCRAFT_DATASET: &str = "BIP_AIRCRAFT";
/// Radiolocation/radionavigation registry dataset (`rlok`).
const RLOC_DATASET: &str = "BIP_RLOC";

/// Registry datasets accepted by this parser, in discovery order.
const REGISTRY_DATASETS: [&str; 4] = [SHIP_DATASET, COAST_DATASET, AIRCRAFT_DATASET, RLOC_DATASET];

/// Hertz per megahertz, the unit used by the registry frequency column.
const MHZ: i64 = 1_000_000;

/// Hertz per gigahertz. The rlok document occasionally quotes GHz ranges.
const GHZ: i64 = 1_000_000_000;

/// Discovers the four UKE registry snapshots on the BIP page.
pub async fn discover(ctx: &IngestContext) -> Result<DiscoveryOutcome> {
    let client = bip_client(ctx);
    match client.discover_cached(&ctx.http, true).await? {
        DiscoveryOutcome::Snapshots(snapshots) => Ok(DiscoveryOutcome::Snapshots(
            snapshots
                .into_iter()
                .filter(|snapshot| REGISTRY_DATASETS.contains(&snapshot.dataset_id.as_str()))
                .collect(),
        )),
        DiscoveryOutcome::NotModified => Ok(DiscoveryOutcome::NotModified),
    }
}

/// Unconditional discovery fallback after an unmapped 304.
pub async fn discover_fresh(ctx: &IngestContext) -> Result<Vec<Snapshot>> {
    Ok(bip_client(ctx)
        .discover_fresh(&ctx.http)
        .await?
        .into_iter()
        .filter(|snapshot| REGISTRY_DATASETS.contains(&snapshot.dataset_id.as_str()))
        .collect())
}

fn bip_client(ctx: &IngestContext) -> UkeBipClient {
    match &ctx.config.uke_bip_page_url {
        Some(url) => UkeBipClient::with_page_url(url.clone()),
        None => UkeBipClient::new(),
    }
}

/// Parses the registry PDF (or text) entry in a snapshot archive.
///
/// A `.pdf` entry is preferred; a plain-text entry is accepted so fixtures and
/// manually extracted `pdftotext` output can be parsed without Poppler.
pub fn parse(archive: &RawArchive, ctx: &ParseContext) -> Result<ParseResult> {
    ensure_known_dataset(&archive.snapshot.dataset_id)?;
    let file = select_document(archive)?;
    let text = if is_pdf(&file.name) {
        pdf::extract_text(&file.bytes, &ctx.pdf_limits)?
    } else {
        decode_text(&file.bytes)
    };

    parse_document(
        &pdf::parse_text(&text),
        &file.name,
        &archive.snapshot.dataset_id,
        ctx,
    )
}

/// Parses extracted registry text for one dataset.
///
/// This is the pure test seam: it touches neither the filesystem nor the
/// network. Unknown dataset ids produce an empty result with one document-level
/// issue; [`parse`] rejects them as an [`IngestError::Parse`] instead.
pub fn parse_text(text: &str, dataset_id: &str, ctx: &ParseContext) -> ParseResult {
    let lines = pdf::parse_text(text);
    parse_document(&lines, &ctx.snapshot.filename, dataset_id, ctx).unwrap_or_else(|error| {
        ParseResult {
            data: ParsedData::Registry(Vec::new()),
            rows_read: 0,
            rows_skipped: 0,
            issues: vec![ParseIssue::skipped(
                ctx.snapshot.filename.clone(),
                0,
                error.to_string(),
            )],
        }
    })
}

fn parse_document(
    lines: &[String],
    file: &str,
    dataset_id: &str,
    ctx: &ParseContext,
) -> Result<ParseResult> {
    let result = match dataset_id {
        SHIP_DATASET => parse_ship(lines, file, ctx),
        COAST_DATASET => parse_coast(lines, file, ctx),
        AIRCRAFT_DATASET => parse_aircraft(lines, file, ctx),
        RLOC_DATASET => parse_rlok(lines, file, ctx),
        other => return Err(unknown_dataset_error(other)),
    };

    Ok(deduplicate(result))
}

fn ensure_known_dataset(dataset_id: &str) -> Result<()> {
    if REGISTRY_DATASETS.contains(&dataset_id) {
        Ok(())
    } else {
        Err(unknown_dataset_error(dataset_id))
    }
}

fn unknown_dataset_error(dataset_id: &str) -> IngestError {
    IngestError::Parse(format!(
        "unknown registry dataset {dataset_id:?}; expected one of {}",
        REGISTRY_DATASETS.join(", ")
    ))
}

fn select_document(archive: &RawArchive) -> Result<&RawFile> {
    archive
        .files
        .iter()
        .find(|file| is_pdf(&file.name))
        .or_else(|| archive.files.iter().find(|file| is_txt(&file.name)))
        .ok_or_else(|| {
            let entries = archive
                .files
                .iter()
                .map(|file| file.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            IngestError::Parse(format!(
                "archive {} contains no PDF or text registry document; entries: [{entries}]",
                archive.snapshot.filename
            ))
        })
}

/// Parses one record per non-empty line, as used by the ship, coast, and
/// aircraft documents.
fn parse_line_records<F>(
    lines: &[String],
    file: &str,
    ctx: &ParseContext,
    mut parse_line: F,
) -> ParseResult
where
    F: FnMut(&str) -> std::result::Result<RegistryEntryDraft, String>,
{
    let mut entries = Vec::new();
    let mut issues = Vec::new();
    let mut rows_read = 0;
    let mut rows_skipped = 0;

    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || is_page_or_header(trimmed) {
            continue;
        }
        if reached_limit(rows_read, ctx.limit) {
            break;
        }
        rows_read += 1;

        match parse_line(trimmed) {
            Ok(entry) => entries.push(entry),
            Err(message) => {
                rows_skipped += 1;
                issues.push(ParseIssue::skipped(file, index + 1, message));
            }
        }
    }

    ParseResult {
        data: ParsedData::Registry(entries),
        rows_read,
        rows_skipped,
        issues,
    }
}

/// Drops page-number footers and repeated registry table headers.
fn is_page_or_header(line: &str) -> bool {
    let lower = line.trim().to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    if let ["strona" | "page", number, "z" | "of", total] = words.as_slice()
        && is_page_number(number)
        && is_page_number(total)
    {
        return true;
    }

    if is_page_number(&lower) {
        return true;
    }

    const HEADER_KEYWORDS: &[&str] = &[
        "wykaz",
        "nazwa",
        "numer",
        "dokument",
        "rodzaj",
        "decyzja",
        "ważności",
        "użytkownik",
        "częstotliwość",
        "miejscowość",
        "statek",
        "samolot",
        "radiolokacja",
        "znak",
        "wywoławczy",
    ];
    HEADER_KEYWORDS
        .iter()
        .filter(|keyword| lower.contains(**keyword))
        .take(2)
        .count()
        >= 2
}

fn is_page_number(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn parse_ship(lines: &[String], file: &str, ctx: &ParseContext) -> ParseResult {
    let mut entries = Vec::new();
    let mut issues = Vec::new();
    let mut rows_read = 0;
    let mut rows_skipped = 0;
    let mut pending: Option<(usize, String)> = None;

    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || is_page_or_header(trimmed) {
            continue;
        }

        let first = trimmed.split_whitespace().next().unwrap_or_default();
        if !is_date_token(first) {
            // The ship PDF wraps a long vessel name onto the line before the
            // dated row; keep it and prepend it to the next date line.
            match pending.as_mut() {
                Some((_, prefix)) => {
                    prefix.push(' ');
                    prefix.push_str(trimmed);
                }
                None => pending = Some((index, trimmed.to_string())),
            }
            continue;
        }

        if reached_limit(rows_read, ctx.limit) {
            break;
        }
        rows_read += 1;

        let joined = match pending.take() {
            Some((_, prefix)) => match trimmed.split_once(char::is_whitespace) {
                Some((date, rest)) => format!("{date} {prefix} {rest}"),
                None => format!("{trimmed} {prefix}"),
            },
            None => trimmed.to_string(),
        };
        match parse_ship_line(&joined, file, ctx) {
            Ok(entry) => entries.push(entry),
            Err(message) => {
                rows_skipped += 1;
                issues.push(ParseIssue::skipped(file, index + 1, message));
            }
        }
    }

    if let Some((index, orphan)) = pending {
        // A trailing non-date line has no dated row to attach to; preserve the
        // old behavior and report it as a skipped malformed ship row.
        rows_read += 1;
        match parse_ship_line(&orphan, file, ctx) {
            Ok(entry) => entries.push(entry),
            Err(message) => {
                rows_skipped += 1;
                issues.push(ParseIssue::skipped(file, index + 1, message));
            }
        }
    }

    ParseResult {
        data: ParsedData::Registry(entries),
        rows_read,
        rows_skipped,
        issues,
    }
}

/// Parses one ship row: date, free-text name, callsign, optional MMSI, and
/// optional ATIS.
///
/// The two numeric identifiers sit at the end of the row, so they are stripped
/// from the right; the last remaining token is the callsign and everything
/// before it is the (possibly multi-word) name.
fn parse_ship_line(
    line: &str,
    file: &str,
    ctx: &ParseContext,
) -> std::result::Result<RegistryEntryDraft, String> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let Some(&date_token) = tokens.first() else {
        return Err("empty ship record".to_string());
    };
    let valid_to = parse_valid_to(date_token)?;

    let mut rest = &tokens[1..];
    let mut atis = None;
    if rest.last().is_some_and(|token| is_digits(token, 10)) {
        atis = rest.last().map(|token| (*token).to_string());
        rest = &rest[..rest.len() - 1];
    }

    let mut mmsi = None;
    if rest.last().is_some_and(|token| is_digits(token, 9)) {
        mmsi = rest.last().map(|token| (*token).to_string());
        rest = &rest[..rest.len() - 1];
    }

    if rest.len() < 2 {
        return Err(format!("ship record has too few tokens: {line:?}"));
    }
    let callsign = rest[rest.len() - 1].to_string();
    let name = rest[..rest.len() - 1].join(" ");

    let mut entry = RegistryEntryDraft::new(RegistryType::MaritimeShip, SourceType::Registry);
    entry.name = Some(name);
    entry.callsign = Some(callsign);
    entry.mmsi = mmsi;
    entry.atis = atis;
    entry.valid_to = Some(valid_to);
    entry.status = status_for(valid_to, ctx);
    apply_provenance(&mut entry, SHIP_DATASET, file, ctx);
    Ok(entry)
}

fn parse_coast(lines: &[String], file: &str, ctx: &ParseContext) -> ParseResult {
    parse_line_records(lines, file, ctx, |line| parse_coast_line(line, file, ctx))
}

/// Parses one coast-station row: document number, date, applicant name.
fn parse_coast_line(
    line: &str,
    file: &str,
    ctx: &ParseContext,
) -> std::result::Result<RegistryEntryDraft, String> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 3 {
        return Err(format!("coast record has too few tokens: {line:?}"));
    }
    if is_date_token(tokens[0]) {
        return Err(format!(
            "coast record is missing its document number: {line:?}"
        ));
    }

    let permit_number = tokens[0].to_string();
    let valid_to = parse_valid_to(tokens[1])?;
    let name = tokens[2..].join(" ");

    let mut entry = RegistryEntryDraft::new(RegistryType::MaritimeCoast, SourceType::Registry);
    entry.permit_number = Some(permit_number);
    entry.name = Some(name);
    entry.valid_to = Some(valid_to);
    entry.status = status_for(valid_to, ctx);
    apply_provenance(&mut entry, COAST_DATASET, file, ctx);
    Ok(entry)
}

fn parse_aircraft(lines: &[String], file: &str, ctx: &ParseContext) -> ParseResult {
    let mut entries = Vec::new();
    let mut issues = Vec::new();
    let mut rows_read = 0;
    let mut rows_skipped = 0;
    let mut current: Option<(usize, String)> = None;

    let finish = |record: (usize, String),
                  entries: &mut Vec<RegistryEntryDraft>,
                  issues: &mut Vec<ParseIssue>,
                  rows_skipped: &mut usize| {
        match parse_aircraft_line(&record.1, file, ctx) {
            Ok(entry) => entries.push(entry),
            Err(message) => {
                *rows_skipped += 1;
                issues.push(ParseIssue::skipped(file, record.0 + 1, message));
            }
        }
    };

    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || is_page_or_header(trimmed) {
            continue;
        }

        let first = trimmed.split_whitespace().next().unwrap_or_default();
        if is_aircraft_document(first) {
            if let Some(record) = current.take() {
                finish(record, &mut entries, &mut issues, &mut rows_skipped);
            }
            if reached_limit(rows_read, ctx.limit) {
                break;
            }
            rows_read += 1;
            current = Some((index, trimmed.to_string()));
        } else if let Some((_, record)) = current.as_mut() {
            // `pdftotext -layout` wraps a long aircraft type and the callsign
            // onto separate lines; join them until the next document number.
            record.push(' ');
            record.push_str(trimmed);
        }
    }
    if let Some(record) = current {
        finish(record, &mut entries, &mut issues, &mut rows_skipped);
    }

    ParseResult {
        data: ParsedData::Registry(entries),
        rows_read,
        rows_skipped,
        issues,
    }
}

/// A UKE aircraft document number starts with `DC.`/`DZC.` and contains at
/// least three dotted components. Callsigns and aircraft-type words do not.
fn is_aircraft_document(token: &str) -> bool {
    let upper = token.to_ascii_uppercase();
    (upper.starts_with("DC.") || upper.starts_with("DZC.")) && upper.split('.').count() >= 4
}

/// Parses one aircraft row: document, date, aircraft type, callsign,
/// processing status, and decision type.
///
/// The processing status and decision type are read only to locate the
/// callsign; the registry schema has no columns for them.
fn parse_aircraft_line(
    line: &str,
    file: &str,
    ctx: &ParseContext,
) -> std::result::Result<RegistryEntryDraft, String> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 5 {
        return Err(format!("aircraft record has too few tokens: {line:?}"));
    }
    if is_date_token(tokens[0]) {
        return Err(format!(
            "aircraft record is missing its document number: {line:?}"
        ));
    }

    let permit_number = tokens[0].to_string();
    // The real aircraft PDF prints both the signature date and the validity
    // date. Use the last consecutive date token as `valid_to`; the older
    // single-date text fixtures keep working through the same loop.
    let mut date_end = 1;
    while date_end < tokens.len() && is_date_token(tokens[date_end]) {
        date_end += 1;
    }
    if date_end == 1 {
        return Err(format!("aircraft record is missing a date: {line:?}"));
    }
    let valid_to = parse_valid_to(tokens[date_end - 1])?;
    let callsign_index = tokens.len() - 3;
    let callsign = tokens[callsign_index].to_string();
    let aircraft_type = tokens[date_end..callsign_index].join(" ");
    let aircraft_type = (!aircraft_type.is_empty()).then_some(aircraft_type);

    let mut entry = RegistryEntryDraft::new(RegistryType::AviationAircraft, SourceType::Registry);
    entry.permit_number = Some(permit_number);
    entry.aircraft_type = aircraft_type;
    entry.callsign = Some(callsign);
    entry.valid_to = Some(valid_to);
    entry.status = status_for(valid_to, ctx);
    apply_provenance(&mut entry, AIRCRAFT_DATASET, file, ctx);
    Ok(entry)
}

fn parse_rlok(lines: &[String], file: &str, ctx: &ParseContext) -> ParseResult {
    let mut entries = Vec::new();
    let mut issues = Vec::new();
    let mut rows_read = 0;
    let mut rows_skipped = 0;

    for record in rlok_records(lines) {
        if reached_limit(rows_read, ctx.limit) {
            break;
        }
        rows_read += 1;
        let row = record.lines[0].0;

        match parse_rlok_record(&record, file, ctx) {
            Ok(parsed) => {
                if let Some(message) = parsed.warning {
                    issues.push(ParseIssue::warning(file, row, message));
                }
                entries.extend(parsed.entries);
            }
            Err(message) => {
                rows_skipped += 1;
                issues.push(ParseIssue::skipped(file, row, message));
            }
        }
    }

    ParseResult {
        data: ParsedData::Registry(entries),
        rows_read,
        rows_skipped,
        issues,
    }
}

/// One source record and any frequency fragments that wrapped around its date
/// line in the `pdftotext -layout` output.
struct RlokRecord<'a> {
    lines: Vec<(usize, &'a str)>,
    /// Frequency numbers printed above the date line, e.g. the first half of a
    /// wrapped list; these belong to the record whose date follows them.
    leading_frequency: Vec<FrequencyFragment<'a>>,
    /// A unit-only or continuation line printed directly below the date line,
    /// e.g. the `MHz` tail of a wrapped list.
    trailing_frequency: Option<FrequencyFragment<'a>>,
}

/// One frequency-only line that wrapped around its date line.
#[derive(Clone, Copy)]
struct FrequencyFragment<'a> {
    text: &'a str,
    /// The original line was indented as a layout column, which makes a bare
    /// sub-1000 MHz value plausible instead of a page footer.
    layout_column: bool,
}

/// Groups rlok lines into records.
///
/// A record starts on a date-prefixed line and continues until the next such
/// line. Preamble lines and repeated table headers before or between records
/// are ignored. Frequency-only fragments that `pdftotext` placed immediately
/// above a date line become that record's leading frequency text; a unit
/// fragment immediately below a date line that carries no frequency becomes
/// its trailing text.
fn rlok_records(lines: &[String]) -> Vec<RlokRecord<'_>> {
    let mut records = Vec::new();
    let mut current: Option<RlokRecord<'_>> = None;
    let mut pending_frequency: Vec<FrequencyFragment<'_>> = Vec::new();

    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            // Keep a wrapped fragment when the next content line is the date
            // it belongs to; otherwise the blank ends any dangling fragment.
            if !next_content_line(lines, index).is_some_and(|next| is_date_token(first_token(next)))
            {
                pending_frequency.clear();
            }
            continue;
        }

        // A page-number-shaped line is normally chrome, but directly above a
        // date line a plausible frequency value is a wrapped bare cell. Small
        // numbers stay footers unless layout indentation marks the column.
        if is_page_number(trimmed) {
            let fragment = FrequencyFragment {
                text: trimmed,
                layout_column: has_layout_indent(line),
            };
            let plausible = fragment.layout_column || bare_number_is_frequency(trimmed);
            if plausible && is_bare_frequency_above_date(lines, index) {
                pending_frequency.push(fragment);
            } else {
                pending_frequency.clear();
            }
            continue;
        }

        if is_date_token(first_token(trimmed)) {
            if let Some(record) = current.take() {
                records.push(record);
            }
            current = Some(RlokRecord {
                lines: vec![(index + 1, trimmed)],
                leading_frequency: std::mem::take(&mut pending_frequency),
                trailing_frequency: None,
            });
            continue;
        }

        if is_page_or_header(trimmed) {
            pending_frequency.clear();
            continue;
        }

        if is_frequency_fragment(trimmed) {
            let attach_trailing = current.as_ref().is_some_and(|record| {
                record.trailing_frequency.is_none()
                    && !record_date_line_has_frequency(record)
                    && frequency_fragment_has_unit(trimmed)
            });
            if attach_trailing {
                if let Some(record) = current.as_mut() {
                    record.trailing_frequency = Some(FrequencyFragment {
                        text: trimmed,
                        layout_column: has_layout_indent(line),
                    });
                    // A wrapped leading list uses the combined fragment text
                    // and layout metadata. A trailing-only fragment stays in
                    // the body so the normal location logic can follow it.
                    if record.leading_frequency.is_empty() {
                        record.lines.push((index + 1, trimmed));
                    }
                }
            } else {
                pending_frequency.push(FrequencyFragment {
                    text: trimmed,
                    layout_column: has_layout_indent(line),
                });
            }
        } else if let Some(record) = current.as_mut() {
            pending_frequency.clear();
            record.lines.push((index + 1, trimmed));
        }
    }

    if let Some(record) = current {
        records.push(record);
    }
    records
}

/// Reports whether a number-only line is directly above the next record's
/// date line, ignoring extractor blank lines.
fn is_bare_frequency_above_date(lines: &[String], index: usize) -> bool {
    next_content_line(lines, index).is_some_and(|line| is_date_token(first_token(line)))
}

/// Returns the next non-empty trimmed line after `index`.
fn next_content_line(lines: &[String], index: usize) -> Option<&str> {
    lines[index + 1..]
        .iter()
        .map(|line| line.trim())
        .find(|line| !line.is_empty())
}

/// Reports whether a layout line starts in a column, which is the
/// frequency-column signal used for sub-1000 MHz bare values.
fn has_layout_indent(line: &str) -> bool {
    line.chars().take_while(|ch| ch.is_whitespace()).count() >= 2
}

/// Reports whether a bare number is large enough to be a frequency without
/// layout-column context. `pdftotext` layout values default to MHz.
fn bare_number_is_frequency(text: &str) -> bool {
    text.parse::<i64>().is_ok_and(|value| value >= 1_000)
}

/// Reports whether a frequency fragment consists only of numbers, list/range
/// separators, and MHz/GHz units. Purpose and location lines contain words.
fn is_frequency_fragment(line: &str) -> bool {
    let tokens = frequency_tokens(line);
    !tokens.is_empty()
        && tokens.iter().all(|token| {
            matches!(
                token.kind,
                FrequencyTokenKind::Number
                    | FrequencyTokenKind::RangeSeparator
                    | FrequencyTokenKind::ListSeparator
                    | FrequencyTokenKind::Unit(_)
            )
        })
}

fn frequency_fragment_has_unit(line: &str) -> bool {
    frequency_tokens(line)
        .iter()
        .any(|token| matches!(token.kind, FrequencyTokenKind::Unit(_)))
}

fn record_date_line_has_frequency(record: &RlokRecord<'_>) -> bool {
    let first = record.lines[0].1;
    let Some((_, permit_end)) = token_span(first, 1) else {
        return false;
    };
    find_frequency_match(&first[permit_end..]).is_some()
}

/// One parsed rlok record: one entry per frequency, or one entry with no
/// frequency bounds when the record carries none.
struct ParsedRlokRecord {
    entries: Vec<RegistryEntryDraft>,
    warning: Option<String>,
}

/// One frequency range in hertz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FrequencyRange {
    min_hz: i64,
    max_hz: i64,
}

/// A frequency expression located in a record body.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FrequencyMatch {
    ranges: Vec<FrequencyRange>,
    start: usize,
    end: usize,
    has_unit: bool,
    /// True when the expression is glued to following letters, e.g. `3Bird`.
    glued: bool,
}

impl FrequencyMatch {
    /// True when the expression is a real list or range rather than one bare
    /// number.
    fn is_list_or_range(&self) -> bool {
        self.ranges.len() > 1 || self.ranges.iter().any(|range| range.min_hz != range.max_hz)
    }
}

/// Parses one rlok record.
///
/// The record can span several lines and the first line may already contain the
/// purpose, frequency, and location inline. Every line is searched for a
/// frequency expression, because the `pdftotext -layout` column order varies
/// between rows. A record with several discrete frequencies or ranges becomes
/// several entries sharing permit, name, validity, and location.
fn parse_rlok_record(
    record: &RlokRecord<'_>,
    file: &str,
    ctx: &ParseContext,
) -> std::result::Result<ParsedRlokRecord, String> {
    let first = record.lines[0].1;
    let tokens: Vec<&str> = first.split_whitespace().collect();
    if tokens.len() < 2 {
        return Err(format!("rlok record has too few tokens: {first:?}"));
    }

    let valid_to = parse_valid_to(tokens[0])?;
    let permit_number = tokens[1].to_string();
    let (_, permit_end) = token_span(first, 1)
        .ok_or_else(|| format!("rlok record is missing its permit number: {first:?}"))?;
    let first_rest = first[permit_end..].trim_start();

    let mut body = String::new();
    let mut segments = Vec::new();
    push_segment(&mut body, &mut segments, first_rest);
    for (_, line) in &record.lines[1..] {
        push_segment(&mut body, &mut segments, line);
    }

    let first_segment_end = segments.first().map_or(0, |segment| segment.end);
    let body_frequency = find_frequency_match_preferring(&body, Some(first_segment_end));
    let wrapped_frequency = wrapped_frequency_match(record);
    let ignored_leading = !record.leading_frequency.is_empty() && body_frequency.is_some();
    let use_wrapped = wrapped_frequency.is_some()
        && !record.leading_frequency.is_empty()
        && body_frequency.is_none();
    let frequency = if use_wrapped {
        wrapped_frequency
    } else {
        body_frequency
    };

    let (name, purpose, location_name) = if use_wrapped {
        layout_metadata(first_rest)
    } else {
        let meta_end = frequency.as_ref().map_or(body.len(), |found| found.start);
        let (name, purpose) = if frequency.is_some() && meta_end <= first_segment_end {
            split_name_and_purpose(&body[..meta_end])
        } else {
            let name = non_empty_string(&body[..first_segment_end]);
            let purpose = body[first_segment_end..meta_end].trim().to_string();
            (name, purpose)
        };
        let location_name = frequency
            .as_ref()
            .and_then(|found| location_for_match(&body, &segments, found));
        (name, purpose, location_name)
    };

    let registry_type = if contains_radionavigation(&purpose) {
        RegistryType::Radionavigation
    } else {
        RegistryType::Radiolocation
    };

    let mut warning = ignored_leading.then(|| {
        "rlok record already has a frequency; ignored a frequency fragment above the date line"
            .to_string()
    });
    let mut entries = Vec::new();
    match frequency {
        Some(found) => {
            for range in &found.ranges {
                entries.push(build_rlok_entry(
                    registry_type,
                    &permit_number,
                    &name,
                    Some(*range),
                    &location_name,
                    valid_to,
                    file,
                    ctx,
                ));
            }
        }
        None => {
            warning = Some(
                "rlok record has no frequency; imported with empty frequency bounds".to_string(),
            );
            entries.push(build_rlok_entry(
                registry_type,
                &permit_number,
                &name,
                None,
                &location_name,
                valid_to,
                file,
                ctx,
            ));
        }
    }

    Ok(ParsedRlokRecord { entries, warning })
}

#[allow(clippy::too_many_arguments)]
fn build_rlok_entry(
    registry_type: RegistryType,
    permit_number: &str,
    name: &Option<String>,
    frequency: Option<FrequencyRange>,
    location_name: &Option<String>,
    valid_to: NaiveDate,
    file: &str,
    ctx: &ParseContext,
) -> RegistryEntryDraft {
    let mut entry = RegistryEntryDraft::new(registry_type, SourceType::Registry);
    entry.permit_number = Some(permit_number.to_string());
    entry.name = name.clone();
    entry.frequency_min_hz = frequency.map(|range| range.min_hz);
    entry.frequency_max_hz = frequency.map(|range| range.max_hz);
    entry.location_name = location_name.clone();
    entry.valid_to = Some(valid_to);
    entry.status = status_for(valid_to, ctx);
    apply_provenance(&mut entry, RLOC_DATASET, file, ctx);
    entry
}

/// Appends a trimmed segment to the record body and remembers its byte span.
fn push_segment(body: &mut String, segments: &mut Vec<Segment>, text: &str) {
    let text = text.trim();
    if !body.is_empty() && !text.is_empty() {
        body.push(' ');
    }
    let start = body.len();
    body.push_str(text);
    segments.push(Segment {
        start,
        end: body.len(),
    });
}

#[derive(Debug, Clone, Copy)]
struct Segment {
    start: usize,
    end: usize,
}

/// Returns the location text following a frequency expression.
///
/// The remainder of the expression's own line wins; when it is empty the lines
/// below it are joined, which covers records whose frequency and location were
/// split across lines by `pdftotext`.
fn location_for_match(body: &str, segments: &[Segment], found: &FrequencyMatch) -> Option<String> {
    let index = segments
        .iter()
        .position(|segment| found.start >= segment.start && found.end <= segment.end)?;
    let inline = body[found.end..segments[index].end].trim();
    if !inline.is_empty() {
        return Some(inline.to_string());
    }

    let trailing = segments[index + 1..]
        .iter()
        .map(|segment| body[segment.start..segment.end].trim())
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!trailing.is_empty()).then_some(trailing)
}

/// Joins frequency fragments that wrapped above and below the date line.
fn wrapped_frequency_match(record: &RlokRecord<'_>) -> Option<FrequencyMatch> {
    if record.leading_frequency.is_empty() && record.trailing_frequency.is_none() {
        return None;
    }

    let layout_column = record
        .leading_frequency
        .iter()
        .any(|fragment| fragment.layout_column)
        || record
            .trailing_frequency
            .is_some_and(|fragment| fragment.layout_column);
    let mut text = record
        .leading_frequency
        .iter()
        .map(|fragment| fragment.text)
        .collect::<Vec<_>>()
        .join(" ");
    if let Some(trailing) = record.trailing_frequency {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(trailing.text);
    }
    find_frequency_match(&text).or_else(|| find_standalone_frequency(&text, layout_column))
}

/// Parses a frequency-only fragment that has no location text after it.
///
/// `find_frequency_match` rejects a bare value without a following location so
/// a body number like `Nr 2` is not mistaken for a frequency. A wrapped
/// fragment is already restricted to numbers, separators, and units, so its
/// position above or below the date line is enough context. Without a unit or
/// layout column, a bare value below 1000 MHz is still treated as a page
/// footer rather than a frequency.
fn find_standalone_frequency(text: &str, layout_column: bool) -> Option<FrequencyMatch> {
    let tokens = frequency_tokens(text);
    let first = tokens.first()?;
    if first.kind != FrequencyTokenKind::Number {
        return None;
    }
    let found = parse_frequency_list(&tokens, 0)?;
    if found.end != text.trim_end().len() {
        return None;
    }
    let below_floor =
        !found.has_unit && found.ranges.iter().all(|range| range.max_hz < 1_000 * MHZ);
    (!below_floor || layout_column).then_some(found)
}

/// Splits a layout-preserved date line into name, purpose, and location cells.
///
/// Wrapped-frequency rows keep these cells on the date line, separated by the
/// wide whitespace runs produced by `pdftotext -layout`.
fn layout_metadata(text: &str) -> (Option<String>, String, Option<String>) {
    let cells = layout_cells(text);
    match cells.len() {
        0 => (None, String::new(), None),
        1 => (non_empty_string(cells[0]), String::new(), None),
        2 => (non_empty_string(cells[0]), cells[1].to_string(), None),
        count => (
            non_empty_string(cells[0]),
            cells[1..count - 1].join(" "),
            non_empty_string(cells[count - 1]),
        ),
    }
}

/// Splits text on runs of two or more whitespace characters.
fn layout_cells(text: &str) -> Vec<&str> {
    let mut cells = Vec::new();
    let mut start = None;
    let mut spaces = 0;

    for (index, ch) in text.char_indices() {
        if ch.is_whitespace() {
            spaces += 1;
            if spaces >= 2
                && let Some(cell_start) = start.take()
            {
                cells.push(text[cell_start..index].trim());
            }
        } else {
            spaces = 0;
            if start.is_none() {
                start = Some(index);
            }
        }
    }

    if let Some(cell_start) = start {
        cells.push(text[cell_start..].trim());
    }
    cells.into_iter().filter(|cell| !cell.is_empty()).collect()
}

/// Splits an inline `name purpose` prefix at the first purpose keyword.
///
/// The PDF has no delimiter between the user name and the purpose column, so a
/// small keyword set is the only signal available. When nothing matches, the
/// whole prefix stays the name, preserving the multi-line record behaviour.
fn split_name_and_purpose(text: &str) -> (Option<String>, String) {
    let text = text.trim();
    if text.is_empty() {
        return (None, String::new());
    }

    let Some(start) = purpose_start(text) else {
        return (Some(text.to_string()), String::new());
    };

    let name = non_empty_string(&text[..start]);
    let purpose = text[start..].trim().to_string();
    (name, purpose)
}

const PURPOSE_MARKERS: &[&str] = &[
    "badania",
    "badanie",
    "detekcja",
    "do",
    "dokonuję",
    "dokonuje",
    "eksploatacja",
    "kalibracja",
    "kontrola",
    "meteo",
    "monitoring",
    "monitorowanie",
    "obserwacja",
    "obserwacje",
    "prace",
    "praca",
    "prowadzenie",
    "przeznaczona",
    "przeznaczone",
    "radar",
    "radary",
    "stacja",
    "stacje",
    "system",
    "systemu",
    "test",
    "testy",
    "urządzenie",
    "urządzenia",
    "używanie",
    "wsparcie",
    "wykorzystanie",
    "wykrywanie",
    "zezwolenie",
];

/// Returns the byte offset where the purpose column starts, if recognizable.
fn purpose_start(text: &str) -> Option<usize> {
    let mut index = 0;
    while index < text.len() {
        let ch = text[index..].chars().next()?;
        if ch.is_whitespace() {
            index += ch.len_utf8();
            continue;
        }

        let start = index;
        while index < text.len() {
            let ch = text[index..].chars().next()?;
            if ch.is_whitespace() {
                break;
            }
            index += ch.len_utf8();
        }

        let word = text[start..index].trim_matches(|ch: char| !ch.is_alphanumeric());
        if PURPOSE_MARKERS.contains(&word.to_lowercase().as_str()) {
            return Some(start);
        }
    }
    None
}

fn non_empty_string(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// Finds the most likely frequency expression in a record body.
///
/// Expressions carrying `MHz`/`GHz` win over bare numeric lists. Within each
/// group an expression in the preferred first segment wins; otherwise the
/// expression that ends last wins. On an equal end offset the longest list wins
/// so `9170 MHz, 9438 MHz` stays one expression.
fn find_frequency_match(text: &str) -> Option<FrequencyMatch> {
    find_frequency_match_preferring(text, None)
}

fn find_frequency_match_preferring(
    text: &str,
    preferred_end: Option<usize>,
) -> Option<FrequencyMatch> {
    let tokens = frequency_tokens(text);
    let mut matches = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if token.kind == FrequencyTokenKind::Number
            && let Some(found) = parse_frequency_list(&tokens, index)
        {
            matches.push(found);
        }
    }

    let valid: Vec<&FrequencyMatch> = matches
        .iter()
        .filter(|found| found.has_unit || bare_frequency_candidate(text, found))
        .collect();

    // The date-line segment is the frequency column. Any valid expression in
    // it wins over later unit-bearing text, which is often a purpose mention.
    if let Some(end) = preferred_end
        && let Some(found) = best_match(
            valid
                .iter()
                .copied()
                .filter(|candidate| candidate.start < end),
        )
    {
        return Some(found);
    }

    let with_unit: Vec<&FrequencyMatch> = matches.iter().filter(|found| found.has_unit).collect();
    if let Some(found) = best_match(with_unit.into_iter()) {
        return Some(found);
    }

    let bare: Vec<&FrequencyMatch> = matches
        .iter()
        .filter(|found| !found.has_unit && bare_frequency_candidate(text, found))
        .collect();
    best_match(bare.into_iter())
}

fn best_match<'a>(matches: impl Iterator<Item = &'a FrequencyMatch>) -> Option<FrequencyMatch> {
    let mut best: Option<&FrequencyMatch> = None;
    for candidate in matches {
        let replace = match best {
            None => true,
            Some(current) => {
                candidate.end > current.end
                    || (candidate.end == current.end && candidate.start < current.start)
            }
        };
        if replace {
            best = Some(candidate);
        }
    }
    best.cloned()
}

/// Guards bare numbers against names and purpose text.
///
/// A bare number glued to letters (`3Bird`, `5G`) is never a frequency. Lists
/// and ranges are accepted as such. A single bare value needs a location after
/// it and either a real frequency-column gap in layout text or, when the text
/// has no column information, a frequency-scale value. Real single values such
/// as `9410` therefore survive while `Nr 2 S.A.` does not.
fn bare_frequency_candidate(text: &str, found: &FrequencyMatch) -> bool {
    if found.glued || !starts_with_location(text, found.end) {
        return false;
    }
    if found.is_list_or_range() {
        return true;
    }

    // A layout frequency cell is separated by wide whitespace runs. The cell
    // may be first in the body when the user-name column is blank. Layout
    // context is strong enough to accept a low-band single value.
    let gap_before = found.start == 0 || has_wide_gap_before(text, found.start);
    if gap_before && (has_wide_gap_after(text, found.end) || found.end == text.len()) {
        return true;
    }

    // Compact text carries no column information, so require a frequency-scale
    // value there. This rejects `Nr 2 S.A.` without losing real 9410 cells.
    let value_mhz = found.ranges[0].min_hz / MHZ;
    value_mhz >= 1_000 && !text.contains("  ")
}

fn starts_with_location(text: &str, end: usize) -> bool {
    text.get(end..)
        .and_then(|rest| rest.trim_start().chars().next())
        .is_some_and(|ch| ch.is_alphabetic())
}

fn has_wide_gap_before(text: &str, start: usize) -> bool {
    whitespace_run_before(&text[..start]) >= 2
}

fn has_wide_gap_after(text: &str, end: usize) -> bool {
    whitespace_run_after(&text[end..]) >= 2
}

fn whitespace_run_before(text: &str) -> usize {
    text.chars()
        .rev()
        .take_while(|ch| ch.is_whitespace())
        .count()
}

fn whitespace_run_after(text: &str) -> usize {
    text.chars().take_while(|ch| ch.is_whitespace()).count()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FrequencyTokenKind {
    Number,
    RangeSeparator,
    ListSeparator,
    Unit(i64),
    Other,
}

#[derive(Debug, Clone, Copy)]
struct FrequencyToken<'a> {
    kind: FrequencyTokenKind,
    text: &'a str,
    start: usize,
    end: usize,
}

/// Tokenizes a record body for frequency-list parsing.
///
/// Numbers keep internal thousands spaces (`10 000`) and decimal commas
/// (`1327,5`). En and em dashes are range separators, commas/semicolons are
/// list separators, and `MHz`/`GHz` become unit tokens.
fn frequency_tokens(text: &str) -> Vec<FrequencyToken<'_>> {
    let mut tokens = Vec::new();
    let mut index = 0;

    while index < text.len() {
        let Some(ch) = text[index..].chars().next() else {
            break;
        };
        if ch.is_whitespace() {
            index += ch.len_utf8();
            continue;
        }

        let start = index;
        if ch.is_ascii_digit() {
            index = consume_frequency_number(text, index);
            tokens.push(FrequencyToken {
                kind: FrequencyTokenKind::Number,
                text: &text[start..index],
                start,
                end: index,
            });
        } else if matches!(ch, '-' | '–' | '—' | '−') {
            index += ch.len_utf8();
            tokens.push(FrequencyToken {
                kind: FrequencyTokenKind::RangeSeparator,
                text: &text[start..index],
                start,
                end: index,
            });
        } else if matches!(ch, ',' | ';') {
            index += ch.len_utf8();
            tokens.push(FrequencyToken {
                kind: FrequencyTokenKind::ListSeparator,
                text: &text[start..index],
                start,
                end: index,
            });
        } else if let Some((unit, end)) = frequency_unit_at(text, index) {
            index = end;
            tokens.push(FrequencyToken {
                kind: FrequencyTokenKind::Unit(unit),
                text: &text[start..index],
                start,
                end: index,
            });
        } else {
            while index < text.len() {
                let Some(ch) = text[index..].chars().next() else {
                    break;
                };
                if ch.is_whitespace() {
                    break;
                }
                index += ch.len_utf8();
            }
            tokens.push(FrequencyToken {
                kind: FrequencyTokenKind::Other,
                text: &text[start..index],
                start,
                end: index,
            });
        }
    }

    tokens
}

/// Consumes a number, including decimal commas and space thousands separators.
fn consume_frequency_number(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let mut index = start;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }

    loop {
        if index < bytes.len()
            && bytes[index] == b','
            && bytes
                .get(index + 1)
                .is_some_and(|byte| byte.is_ascii_digit())
        {
            index += 1;
            while index < bytes.len() && bytes[index].is_ascii_digit() {
                index += 1;
            }
            continue;
        }

        if index < bytes.len() && bytes[index] == b' ' {
            let mut look = index;
            while look < bytes.len() && bytes[look] == b' ' {
                look += 1;
            }
            let digits_start = look;
            while look < bytes.len() && bytes[look].is_ascii_digit() {
                look += 1;
            }
            let digits = look - digits_start;
            if (1..=3).contains(&digits) {
                index = look;
                continue;
            }
        }
        break;
    }

    index
}

/// Returns the hertz-per-unit and end offset for a `MHz`/`GHz` token.
fn frequency_unit_at(text: &str, index: usize) -> Option<(i64, usize)> {
    let rest = &text[index..];
    for (suffix, hertz) in [("mhz", MHZ), ("ghz", GHZ)] {
        if rest
            .get(..suffix.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(suffix))
        {
            let after = rest.as_bytes().get(suffix.len()).copied();
            if after.is_none_or(|byte| !byte.is_ascii_alphabetic()) {
                return Some((hertz, index + suffix.len()));
            }
        }
    }
    None
}

#[derive(Debug, Clone, Copy)]
struct RawFrequencyAtom<'a> {
    min: &'a str,
    max: Option<&'a str>,
    unit: Option<i64>,
}

/// Parses one comma/semicolon-separated frequency list starting at `start`.
fn parse_frequency_list(tokens: &[FrequencyToken<'_>], start: usize) -> Option<FrequencyMatch> {
    let mut atoms = Vec::new();
    let mut index = start;
    let mut has_unit = false;

    loop {
        let (atom, next) = parse_frequency_atom(tokens, index)?;
        has_unit |= atom.unit.is_some();
        atoms.push(atom);
        index = next;

        if tokens
            .get(index)
            .is_some_and(|token| token.kind == FrequencyTokenKind::ListSeparator)
            && tokens
                .get(index + 1)
                .is_some_and(|token| token.kind == FrequencyTokenKind::Number)
        {
            index += 1;
            continue;
        }
        break;
    }

    let last = tokens.get(index - 1)?;
    let glued = tokens
        .get(index)
        .is_some_and(|next| next.start == last.end && is_glued_word(next));
    let end = last.end;
    let default_unit = atoms.iter().find_map(|atom| atom.unit).unwrap_or(MHZ);
    let mut ranges = Vec::new();
    for atom in &atoms {
        let unit = atom.unit.unwrap_or(default_unit);
        let min_hz = parse_hertz(atom.min, unit)?;
        let max_hz = match atom.max {
            Some(raw) => parse_hertz(raw, unit)?,
            None => min_hz,
        };
        if min_hz > max_hz {
            return None;
        }
        ranges.push(FrequencyRange { min_hz, max_hz });
    }

    Some(FrequencyMatch {
        ranges,
        start: tokens.get(start)?.start,
        end,
        has_unit,
        glued,
    })
}

fn is_glued_word(token: &FrequencyToken<'_>) -> bool {
    token.kind == FrequencyTokenKind::Other
        && token
            .text
            .chars()
            .next()
            .is_some_and(|ch| ch.is_alphanumeric())
}

fn parse_frequency_atom<'a>(
    tokens: &[FrequencyToken<'a>],
    index: usize,
) -> Option<(RawFrequencyAtom<'a>, usize)> {
    let token = tokens.get(index)?;
    if token.kind != FrequencyTokenKind::Number {
        return None;
    }

    let mut index = index + 1;
    let mut max = None;
    if tokens
        .get(index)
        .is_some_and(|token| token.kind == FrequencyTokenKind::RangeSeparator)
    {
        let next = tokens.get(index + 1)?;
        if next.kind != FrequencyTokenKind::Number {
            return None;
        }
        max = Some(next.text);
        index += 2;
    }

    let mut unit = None;
    if let Some(token) = tokens.get(index)
        && let FrequencyTokenKind::Unit(hertz) = token.kind
    {
        unit = Some(hertz);
        index += 1;
    }

    Some((
        RawFrequencyAtom {
            min: token.text,
            max,
            unit,
        },
        index,
    ))
}

/// Converts a decimal frequency value to exact hertz.
fn parse_hertz(raw: &str, unit_hz: i64) -> Option<i64> {
    let cleaned = raw.replace(' ', "");
    let (whole, fraction) = match cleaned.split_once(',') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (cleaned.as_str(), None),
    };

    let whole: i64 = whole.parse().ok()?;
    let mut value = whole.checked_mul(unit_hz)?;
    if let Some(fraction) = fraction {
        let digits = u32::try_from(fraction.len()).ok()?;
        let fraction: i64 = fraction.parse().ok()?;
        let scale = 10_i64.checked_pow(digits)?;
        value = value.checked_add(fraction.checked_mul(unit_hz)? / scale)?;
    }

    (value >= 0).then_some(value)
}

/// Returns the byte span of the `wanted`th whitespace-separated token.
fn token_span(text: &str, wanted: usize) -> Option<(usize, usize)> {
    let mut index = 0;
    let mut token = 0;
    let mut start = None;

    while index < text.len() {
        let ch = text[index..].chars().next()?;
        if ch.is_whitespace() {
            if let Some(start) = start.take() {
                if token == wanted {
                    return Some((start, index));
                }
                token += 1;
            }
        } else if start.is_none() {
            start = Some(index);
        }
        index += ch.len_utf8();
    }

    if let Some(start) = start
        && token == wanted
    {
        return Some((start, text.len()));
    }
    None
}

fn contains_radionavigation(text: &str) -> bool {
    text.to_lowercase().contains("radionawig")
}

fn apply_provenance(
    entry: &mut RegistryEntryDraft,
    dataset_id: &str,
    file: &str,
    ctx: &ParseContext,
) {
    entry.source_dataset = Some(dataset_id.to_string());
    entry.source_file = Some(file.to_string());
    entry.source_url = Some(ctx.snapshot.resource_url.clone());
    entry.source_license = Some(UKE_BIP_LICENSE.to_string());
    entry.retrieved_at = Some(ctx.now);
}

fn status_for(valid_to: NaiveDate, ctx: &ParseContext) -> StationStatus {
    if valid_to < ctx.snapshot.snapshot_date {
        StationStatus::Expired
    } else {
        StationStatus::Active
    }
}

/// Keeps the first entry for each registry business key.
fn deduplicate(mut result: ParseResult) -> ParseResult {
    let ParsedData::Registry(entries) = result.data else {
        return result;
    };

    let mut seen = HashSet::new();
    let entries = entries
        .into_iter()
        .filter(|entry| seen.insert(registry_entry_business_key(entry)))
        .collect();

    result.data = ParsedData::Registry(entries);
    result
}

fn parse_valid_to(token: &str) -> std::result::Result<NaiveDate, String> {
    if !is_date_token(token) {
        return Err(format!("missing valid-to date in {token:?}"));
    }
    parse_date(token).map_err(|error| format!("invalid valid-to date {token:?}: {error}"))
}

fn first_token(line: &str) -> &str {
    line.split_whitespace().next().unwrap_or("")
}

/// Recognizes a `DD.MM.YYYY` date token without validating the calendar date.
fn is_date_token(token: &str) -> bool {
    let parts: Vec<&str> = token.split('.').collect();
    matches!(
        parts.as_slice(),
        [day, month, year]
            if (1..=2).contains(&day.len())
                && day.bytes().all(|byte| byte.is_ascii_digit())
                && (1..=2).contains(&month.len())
                && month.bytes().all(|byte| byte.is_ascii_digit())
                && year.len() == 4
                && year.bytes().all(|byte| byte.is_ascii_digit())
    )
}

fn is_digits(token: &str, length: usize) -> bool {
    token.len() == length && token.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_pdf(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".pdf")
}

fn is_txt(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".txt")
}

fn reached_limit(rows_read: usize, limit: Option<usize>) -> bool {
    limit.is_some_and(|limit| rows_read >= limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_frequency_survives_a_blank_line_before_its_date() {
        let lines: Vec<String> = [
            "                                                                                                         9410",
            "",
            "31.10.2026 DC.WML.5101.7254.2025.3    Advanced Protection Systems S.A.   stacja radarowa do detekcji           Gdynia",
        ]
        .map(str::to_string)
        .to_vec();

        let records = rlok_records(&lines);

        assert_eq!(records.len(), 1);
        assert_eq!(records[0].leading_frequency.len(), 1);
        assert_eq!(records[0].leading_frequency[0].text, "9410");
        let found = wrapped_frequency_match(&records[0]).expect("wrapped frequency");
        assert_eq!(found.ranges[0].min_hz, 9_410_000_000);
    }
}
