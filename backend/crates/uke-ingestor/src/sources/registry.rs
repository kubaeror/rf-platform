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
use crate::dane::Snapshot;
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

/// Discovers the four UKE registry snapshots on the BIP page.
pub async fn discover(ctx: &IngestContext) -> Result<Vec<Snapshot>> {
    Ok(UkeBipClient::new()
        .discover(&ctx.http)
        .await?
        .into_iter()
        .filter(|snapshot| REGISTRY_DATASETS.contains(&snapshot.dataset_id.as_str()))
        .collect())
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
    parse_line_records(lines, file, ctx, |line| parse_ship_line(line, file, ctx))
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
    parse_line_records(lines, file, ctx, |line| {
        parse_aircraft_line(line, file, ctx)
    })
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
    let valid_to = parse_valid_to(tokens[1])?;
    let callsign_index = tokens.len() - 3;
    let callsign = tokens[callsign_index].to_string();
    let aircraft_type = tokens[2..callsign_index].join(" ");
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

        match parse_rlok_record(&record, file, ctx) {
            Ok(entry) => entries.push(entry),
            Err(message) => {
                rows_skipped += 1;
                issues.push(ParseIssue::skipped(file, record[0].0, message));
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

/// Groups rlok lines into records.
///
/// A record starts on a date-prefixed line and continues until the next such
/// line. Preamble lines before the first record are ignored.
fn rlok_records(lines: &[String]) -> Vec<Vec<(usize, &str)>> {
    let mut records = Vec::new();
    let mut current: Vec<(usize, &str)> = Vec::new();

    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if is_date_token(first_token(trimmed)) {
            if !current.is_empty() {
                records.push(std::mem::take(&mut current));
            }
            current.push((index + 1, trimmed));
        } else if !current.is_empty() {
            current.push((index + 1, trimmed));
        }
    }

    if !current.is_empty() {
        records.push(current);
    }

    records
}

/// Parses one rlok record: date, permit, user, purpose, and a frequency line
/// with an optional location.
fn parse_rlok_record(
    record: &[(usize, &str)],
    file: &str,
    ctx: &ParseContext,
) -> std::result::Result<RegistryEntryDraft, String> {
    let first = record[0].1;
    let tokens: Vec<&str> = first.split_whitespace().collect();
    if tokens.len() < 3 {
        return Err(format!("rlok record has too few tokens: {first:?}"));
    }

    let valid_to = parse_valid_to(tokens[0])?;
    let permit_number = tokens[1].to_string();
    let name = tokens[2..].join(" ");

    let mut purpose = Vec::new();
    let mut frequency = None;
    let mut trailing = Vec::new();

    for (_, line) in &record[1..] {
        if frequency.is_some() {
            trailing.push(*line);
            continue;
        }
        if let Some((min_hz, max_hz, location)) = parse_frequency_line(line) {
            frequency = Some((min_hz, max_hz, location));
        } else {
            purpose.push(*line);
        }
    }

    let Some((frequency_min_hz, frequency_max_hz, location)) = frequency else {
        return Err(format!("rlok record has no frequency: {first:?}"));
    };

    let purpose_text = purpose.join(" ");
    let registry_type = if contains_radionavigation(&purpose_text) {
        RegistryType::Radionavigation
    } else {
        RegistryType::Radiolocation
    };

    let location_name = location.or_else(|| {
        let joined = trailing.join(" ").trim().to_string();
        (!joined.is_empty()).then_some(joined)
    });

    let mut entry = RegistryEntryDraft::new(registry_type, SourceType::Registry);
    entry.permit_number = Some(permit_number);
    entry.name = Some(name);
    entry.frequency_min_hz = Some(frequency_min_hz);
    entry.frequency_max_hz = Some(frequency_max_hz);
    entry.location_name = location_name;
    entry.valid_to = Some(valid_to);
    entry.status = status_for(valid_to, ctx);
    apply_provenance(&mut entry, RLOC_DATASET, file, ctx);
    Ok(entry)
}

/// Parses a frequency line such as `9700-10000 Mhz Warszawa`.
///
/// Returns the inclusive range in hertz and the text after the unit as the
/// location. A single frequency yields equal minimum and maximum bounds.
fn parse_frequency_line(line: &str) -> Option<(i64, i64, Option<String>)> {
    let tokens: Vec<&str> = line.split_whitespace().collect();

    for (index, token) in tokens.iter().enumerate() {
        let (raw, location_start) = if let Some(raw) = strip_mhz_unit(token) {
            (raw, index + 1)
        } else if tokens
            .get(index + 1)
            .is_some_and(|next| next.eq_ignore_ascii_case("mhz"))
        {
            (*token, index + 2)
        } else {
            continue;
        };

        let Some((min_hz, max_hz)) = parse_frequency_value(raw) else {
            continue;
        };
        let location = tokens[location_start..].join(" ");
        let location = (!location.is_empty()).then_some(location);
        return Some((min_hz, max_hz, location));
    }

    None
}

fn parse_frequency_value(raw: &str) -> Option<(i64, i64)> {
    let (min, max) = match raw.split_once('-') {
        Some((min, max)) => (min, max),
        None => (raw, raw),
    };
    let min: i64 = min.parse().ok()?;
    let max: i64 = max.parse().ok()?;
    if min < 0 || max < 0 {
        return None;
    }

    let min_hz = min.checked_mul(MHZ)?;
    let max_hz = max.checked_mul(MHZ)?;
    (min_hz <= max_hz).then_some((min_hz, max_hz))
}

/// Strips a case-insensitive `MHz` suffix from a token.
fn strip_mhz_unit(token: &str) -> Option<&str> {
    let lower = token.to_ascii_lowercase();
    let suffix = "mhz";
    if lower.len() > suffix.len() && lower.ends_with(suffix) {
        Some(&token[..token.len() - suffix.len()])
    } else {
        None
    }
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
