//! Airport station snapshot parser.
//!
//! The UKE BIP airport snapshot is a single PDF whose layout is one row per
//! licensed station: frequency in MHz, an optional offset and channel width,
//! an ITU emission designator, callsign, station type and purpose, packed DMS
//! coordinates, address, document number, decision type, and valid-to date.
//!
//! Two paths are supported. PDF archive entries are reconstructed from
//! `pdftotext -bbox` word boxes: words are grouped into visual rows, assigned
//! to the table columns by their x-position, and wrapped cell fragments above
//! and below a frequency row are joined back into that row. Plain-text entries
//! and fixtures keep the legacy `pdftotext -layout` line parser.

use std::cmp::Ordering;

use chrono::NaiveDate;
use core_models::coords::{Coordinate, parse_packed_coordinate};
use core_models::dates::parse_date;
use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, ModulationSource, SourceType, StationKind,
    StationStatus,
};
use core_models::frequency::{FrequencyUnit, parse_frequency_hz};
use core_models::itu::{EmissionCode, parse_emission_code};
use core_models::models::{ChannelDraft, SourceDraft, StationDraft};

use crate::archive::{RawArchive, RawFile};
use crate::bip::UkeBipClient;
use crate::dane::{DiscoveryOutcome, Snapshot};
use crate::drafts::{ParseContext, ParseIssue, ParseResult, ParsedData, ParsedStation};
use crate::error::{IngestError, Result};
use crate::pdf;
use crate::pipeline::IngestContext;

/// One-word decision types accepted before the valid-to date.
const DECISION_TYPES: [&str; 2] = ["Pozwolenie", "Zezwolenie"];

/// Two-word decision types, in the order their words appear.
const DECISION_PAIRS: [(&str, &str); 2] = [("Decyzja", "zmieniająca"), ("Zmiana", "operatora")];

/// Station-type phrases used to split the callsign from the purpose.
///
/// Longer phrases must win when they start at the same position
/// (`radiodalmierz DME` over `radiodalmierz`).
const STATION_TYPES: [&str; 21] = [
    "multilateracyjne systemy dozorowania obszarowego WAM",
    "system kontroli ruchu pojazdów na lotnisku",
    "radar kontroli powierzchni lotniska",
    "radiolatarnia ścieżki schodzenia ILS",
    "radiolatarnia kierunku ILS",
    "nadawczo-odbiorcza transmisja cyfrowa",
    "nadawczo-odbiorcza zdalnie sterowana",
    "radiolatarnia DVOR",
    "radiodalmierz DME",
    "radioodległościomierz DME",
    "radiolatarnia",
    "radiodalmierz",
    "nadawczo-odbiorcza",
    "nadawczo odbiorcza",
    "radiodalmierz VOR",
    "radiolatarnia NDB",
    "radiodalmierz TACAN",
    "radar pierwotny",
    "radar wtórny",
    "system MLAT/ADS-B",
    "nadawcza",
];

/// Discovers the UKE BIP airport snapshot (`BIP_AIRPORT`).
pub async fn discover(ctx: &IngestContext) -> Result<DiscoveryOutcome> {
    let client = bip_client(ctx);
    match client.discover_cached(&ctx.http, true).await? {
        DiscoveryOutcome::Snapshots(snapshots) => Ok(DiscoveryOutcome::Snapshots(
            snapshots
                .into_iter()
                .filter(|snapshot| snapshot.dataset_id == "BIP_AIRPORT")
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
        .filter(|snapshot| snapshot.dataset_id == "BIP_AIRPORT")
        .collect())
}

fn bip_client(ctx: &IngestContext) -> UkeBipClient {
    match &ctx.config.uke_bip_page_url {
        Some(url) => UkeBipClient::with_page_url(url.clone()),
        None => UkeBipClient::new(),
    }
}

/// Parses the airport PDF (or text) entry in a snapshot archive.
///
/// A `.pdf` entry is preferred and goes through the column-aware bbox path; a
/// plain-text entry is accepted so fixtures and manually extracted
/// `pdftotext` output can be parsed without Poppler.
pub fn parse(archive: &RawArchive, ctx: &ParseContext) -> Result<ParseResult> {
    let file = select_document(archive)?;
    if is_pdf(&file.name) {
        let words = pdf::extract_words(&file.bytes, &ctx.pdf_limits)?;
        return parse_words(&words, &file.name, ctx);
    }

    let text = decode_text(&file.bytes);
    Ok(parse_lines(&pdf::parse_text(&text), &file.name, ctx))
}

/// Parses extracted airport text. This is the pure test seam: it touches
/// neither the filesystem nor the network.
pub fn parse_text(text: &str, ctx: &ParseContext) -> ParseResult {
    parse_lines(&pdf::parse_text(text), &ctx.snapshot.filename, ctx)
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
                "archive {} contains no PDF or text airport document; entries: [{entries}]",
                archive.snapshot.filename
            ))
        })
}

/// Joins continuation lines into records and parses each record.
fn parse_lines(lines: &[String], file: &str, ctx: &ParseContext) -> ParseResult {
    let mut stations = Vec::new();
    let mut issues = Vec::new();
    let mut rows_read = 0;
    let mut rows_skipped = 0;

    for (index, record) in records(lines).iter().enumerate() {
        if reached_limit(rows_read, ctx.limit) {
            break;
        }
        rows_read += 1;

        match parse_record(record, file, index + 1, ctx) {
            Ok((parsed, warnings)) => {
                for message in warnings {
                    issues.push(ParseIssue::warning(file, index + 1, message));
                }
                stations.push(parsed);
            }
            Err(message) => {
                rows_skipped += 1;
                issues.push(ParseIssue::skipped(file, index + 1, message));
            }
        }
    }

    ParseResult {
        data: ParsedData::Stations(stations),
        rows_read,
        rows_skipped,
        issues,
    }
}

/// Table columns of the airport PDF, in left-to-right order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AirportColumn {
    Frequency = 0,
    Offset,
    Bandwidth,
    Emission,
    Callsign,
    StationType,
    Purpose,
    Longitude,
    Latitude,
    Address,
    Info,
    Document,
    Decision,
    ValidTo,
}

const AIRPORT_COLUMNS: [AirportColumn; 14] = [
    AirportColumn::Frequency,
    AirportColumn::Offset,
    AirportColumn::Bandwidth,
    AirportColumn::Emission,
    AirportColumn::Callsign,
    AirportColumn::StationType,
    AirportColumn::Purpose,
    AirportColumn::Longitude,
    AirportColumn::Latitude,
    AirportColumn::Address,
    AirportColumn::Info,
    AirportColumn::Document,
    AirportColumn::Decision,
    AirportColumn::ValidTo,
];

/// Header words that identify each column, in left-to-right order.
const COLUMN_LABELS: [&[&str]; 14] = [
    &["Częstotliwość", "[MHz]"],
    &["Offset"],
    &["Szerokość", "kanału", "[kHz]"],
    &["Klasa", "emisji"],
    &["Znak", "wywoławczy"],
    &["Rodzaj", "stacji"],
    &["Przeznaczenie", "stacji"],
    &["Długość", "geograficzna"],
    &["Szerokość", "geograficzna"],
    &["Adres", "stacji"],
    &["Informacje", "dodatkowe"],
    &["Znak", "dokumentu", "(decyzji)"],
    &["Rodzaj", "decyzji"],
    &["Ważna", "do"],
];

/// Maximum vertical distance of a header word from the `Częstotliwość` anchor.
const HEADER_Y_TOLERANCE: f64 = 20.0;
/// Maximum y-center distance between words of one visual line.
const ROW_Y_TOLERANCE: f64 = 2.0;

// Schema widths for the varchar columns the airport parser writes. PostgreSQL
// counts characters, not bytes, so the helpers below use `chars().count()`.
const CALLSIGN_MAX_CHARS: usize = 30;
const PERMIT_STATUS_MAX_CHARS: usize = 30;
const NETWORK_TYPE_MAX_CHARS: usize = 30;
const EMISSION_CODE_MAX_CHARS: usize = 20;
const STATION_NAME_MAX_CHARS: usize = 255;
const LOCATION_NAME_MAX_CHARS: usize = 255;
const PERMIT_NUMBER_MAX_CHARS: usize = 100;
const SOURCE_RECORD_ID_MAX_CHARS: usize = 100;
const SOURCE_DATASET_MAX_CHARS: usize = 100;
const SOURCE_FILE_MAX_CHARS: usize = 255;
const SOURCE_LICENSE_MAX_CHARS: usize = 50;

/// Column centers derived from one page's table header.
#[derive(Debug, Clone, Copy)]
struct ColumnLayout {
    centers: [f64; 14],
    header_bottom: Option<f64>,
}

impl ColumnLayout {
    /// Assigns a word center to the nearest column.
    fn column_for(&self, x_center: f64) -> usize {
        let mut best = 0;
        let mut best_distance = f64::INFINITY;
        for (index, center) in self.centers.iter().enumerate() {
            let distance = (x_center - center).abs();
            if distance < best_distance {
                best = index;
                best_distance = distance;
            }
        }
        best
    }
}

/// One visual table line reconstructed from word boxes.
#[derive(Debug, Clone)]
struct VisualRow {
    y: f64,
    cells: [String; 14],
}

/// A station row plus every wrapped fragment assigned to it.
#[derive(Debug)]
struct PendingRecord {
    page: usize,
    main_y: f64,
    fragments: [Vec<(f64, String)>; 14],
}

impl PendingRecord {
    fn new(page: usize, main_y: f64, cells: &[String; 14]) -> Self {
        let mut record = Self {
            page,
            main_y,
            fragments: std::array::from_fn(|_| Vec::new()),
        };
        for (column, text) in cells.iter().enumerate() {
            if !text.is_empty() {
                record.fragments[column].push((main_y, text.clone()));
            }
        }
        record
    }

    fn push(&mut self, column: usize, y: f64, text: String) {
        if !text.is_empty() {
            self.fragments[column].push((y, text));
        }
    }

    /// Returns the row's own cell, ignoring wrapped fragments.
    fn main_cell(&self, column: usize) -> Option<&str> {
        self.fragments[column]
            .iter()
            .find(|(y, text)| (y - self.main_y).abs() < 0.5 && !text.is_empty())
            .map(|(_, text)| text.as_str())
    }

    /// Reports whether this record has any fragment (main or wrapped) in a
    /// column.
    fn has_fragments(&self, column: usize) -> bool {
        !self.fragments[column].is_empty()
    }
}

/// Parses a bbox word set with the column-aware airport table reconstruction.
///
/// Words are grouped per page. Each page's column centers come from its table
/// header; a page without a header reuses the previous page's layout. Visual
/// rows without a frequency are attached to the nearest frequency row, so a
/// callsign or station-type cell that wraps above/below the main line is
/// joined back into the record. Records that cannot be identified are reported
/// through [`ParseResult::rows_skipped`].
pub fn parse_words(words: &[pdf::PdfWord], file: &str, ctx: &ParseContext) -> Result<ParseResult> {
    if words.is_empty() {
        return Ok(empty_parse_result());
    }

    let max_page = words.iter().map(|word| word.page).max().unwrap_or(0);
    let mut previous_layout: Option<ColumnLayout> = None;
    let mut records = Vec::new();

    for page in 1..=max_page {
        let page_words: Vec<&pdf::PdfWord> =
            words.iter().filter(|word| word.page == page).collect();
        if page_words.is_empty() {
            continue;
        }

        let detected = column_layout(&page_words);
        let layout = match (detected, previous_layout) {
            (Some(layout), _) => layout,
            (None, Some(layout)) => layout,
            // Cover/title pages before the first table page have no layout to
            // reuse; skip them instead of failing the whole import.
            (None, None) => continue,
        };
        previous_layout = Some(layout);

        // A reused layout only supplies column centres. Without a header on
        // this page there is no title/header band to filter out.
        let data_words: Vec<&pdf::PdfWord> = if detected.is_some() {
            match layout.header_bottom {
                Some(bottom) => page_words
                    .iter()
                    .copied()
                    .filter(|word| word.y_min > bottom)
                    .collect(),
                None => page_words.clone(),
            }
        } else {
            page_words.clone()
        };

        let rows = visual_rows(&data_words, &layout);
        append_page_records(&mut records, page, &rows);
    }

    let mut stations = Vec::new();
    let mut issues = Vec::new();
    let mut rows_read = 0;
    let mut rows_skipped = 0;

    for (index, record) in records.iter().enumerate() {
        if reached_limit(rows_read, ctx.limit) {
            break;
        }
        rows_read += 1;

        let assembled = assemble_record(record);
        match parse_cell_record(
            &assembled.cells,
            &assembled.address_fragments,
            file,
            index + 1,
            ctx,
        ) {
            Ok((parsed, warnings)) => {
                for message in warnings {
                    issues.push(ParseIssue::warning(file, index + 1, message));
                }
                stations.push(parsed);
            }
            Err(message) => {
                rows_skipped += 1;
                issues.push(ParseIssue::skipped(file, index + 1, message));
            }
        }
    }

    Ok(ParseResult {
        data: ParsedData::Stations(stations),
        rows_read,
        rows_skipped,
        issues,
    })
}

fn empty_parse_result() -> ParseResult {
    ParseResult {
        data: ParsedData::Stations(Vec::new()),
        rows_read: 0,
        rows_skipped: 0,
        issues: Vec::new(),
    }
}

/// Derives column centers from one page's header words.
///
/// Header words are sorted by x and partitioned into the known label groups
/// ([`COLUMN_LABELS`]) rather than clustered by an arbitrary gap. Column
/// headers in the real PDF are contiguous in x even when individual labels are
/// spread apart vertically, and a gap threshold would merge or split the
/// narrow `Długość`/`Szerokość geograficzna` pair incorrectly. A missing or
/// malformed header returns `None` so the caller can reuse the previous page's
/// layout.
fn column_layout(words: &[&pdf::PdfWord]) -> Option<ColumnLayout> {
    let anchor = words.iter().find(|word| word.text == "Częstotliwość")?;
    let anchor_y = anchor.y_min;

    let mut candidates: Vec<&pdf::PdfWord> = words
        .iter()
        .copied()
        .filter(|word| (word.y_min - anchor_y).abs() <= HEADER_Y_TOLERANCE)
        .filter(|word| {
            COLUMN_LABELS
                .iter()
                .flat_map(|labels| labels.iter())
                .any(|label| *label == word.text.as_str())
        })
        .collect();

    let expected_count: usize = COLUMN_LABELS.iter().map(|labels| labels.len()).sum();
    if candidates.len() != expected_count {
        return None;
    }

    let header_bottom = candidates
        .iter()
        .map(|word| word.y_max)
        .fold(f64::NEG_INFINITY, f64::max);

    candidates.sort_by(|left, right| {
        left.x_min
            .total_cmp(&right.x_min)
            .then(left.x_max.total_cmp(&right.x_max))
    });

    let mut centers = [0.0; 14];
    let mut offset = 0;
    for (index, labels) in COLUMN_LABELS.iter().enumerate() {
        let group = &candidates[offset..offset + labels.len()];
        offset += labels.len();

        let mut got: Vec<&str> = group.iter().map(|word| word.text.as_str()).collect();
        got.sort_unstable();
        let mut expected = labels.to_vec();
        expected.sort_unstable();
        if got != expected {
            return None;
        }

        let left = group
            .iter()
            .map(|word| word.x_min)
            .fold(f64::INFINITY, f64::min);
        let right = group
            .iter()
            .map(|word| word.x_max)
            .fold(f64::NEG_INFINITY, f64::max);
        centers[index] = (left + right) / 2.0;
    }

    Some(ColumnLayout {
        centers,
        header_bottom: header_bottom.is_finite().then_some(header_bottom),
    })
}

/// Groups words into visual lines and assigns each word to a column.
fn visual_rows(words: &[&pdf::PdfWord], layout: &ColumnLayout) -> Vec<VisualRow> {
    let mut sorted = words.to_vec();
    sorted.sort_by(|left, right| {
        y_center(left)
            .total_cmp(&y_center(right))
            .then(left.x_min.total_cmp(&right.x_min))
    });

    let mut groups: Vec<Vec<&pdf::PdfWord>> = Vec::new();
    for word in sorted {
        let center = y_center(word);
        if let Some(group) = groups.last_mut()
            && (center - y_center(group[0])).abs() <= ROW_Y_TOLERANCE
        {
            group.push(word);
            continue;
        }
        groups.push(vec![word]);
    }

    groups
        .into_iter()
        .map(|group| {
            let y = group.iter().map(|word| y_center(word)).sum::<f64>() / group.len() as f64;
            let mut buckets: [Vec<&pdf::PdfWord>; 14] = std::array::from_fn(|_| Vec::new());
            for word in group {
                let center = (word.x_min + word.x_max) / 2.0;
                buckets[layout.column_for(center)].push(word);
            }
            let cells = std::array::from_fn(|index| {
                let mut bucket = buckets[index].clone();
                bucket.sort_by(|left, right| {
                    left.x_min
                        .total_cmp(&right.x_min)
                        .then(left.y_min.total_cmp(&right.y_min))
                });
                bucket
                    .iter()
                    .map(|word| word.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            });
            VisualRow { y, cells }
        })
        .collect()
}

/// Builds records for one page and attaches its wrapped visual rows.
fn append_page_records(records: &mut Vec<PendingRecord>, page: usize, rows: &[VisualRow]) {
    let main_indices: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| !is_ignored_row(row) && is_frequency_row(row))
        .map(|(index, _)| index)
        .collect();

    if main_indices.is_empty() {
        if let Some(previous) = records.last_mut() {
            for row in rows {
                if is_ignored_row(row) {
                    continue;
                }
                for (column, text) in row.cells.iter().enumerate() {
                    previous.push(column, row.y, text.clone());
                }
            }
        }
        return;
    }

    let start = records.len();
    for &index in &main_indices {
        records.push(PendingRecord::new(page, rows[index].y, &rows[index].cells));
    }

    let first_main = main_indices[0];
    let last_main = *main_indices.last().expect("main row list is non-empty");

    for (index, row) in rows.iter().enumerate() {
        if main_indices.binary_search(&index).is_ok() || is_ignored_row(row) {
            continue;
        }
        if index < first_main {
            append_leading_row(records, start, page, row);
        } else if index > last_main {
            let target = records.len() - 1;
            push_row(&mut records[target], row);
        } else {
            append_interstitial_row(records, start, &main_indices, rows, index);
        }
    }
}

/// Attaches a row above the first frequency row on a page.
///
/// Such a row is normally the first record's wrapped cell. Cross-page carrying
/// is restricted to the address column and to records with no address
/// fragments at all: the info/purpose columns legitimately overflow into each
/// other and an apparently blank main cell does not mean the previous record
/// is missing that column (it may have wrapped fragments). Address is the one
/// column where a leading fragment is safe when the previous record has no
/// address fragment and the first record on this page does.
fn append_leading_row(records: &mut [PendingRecord], start: usize, page: usize, row: &VisualRow) {
    let first = start;
    let previous = if page > 1 && start > 0 && records[start - 1].page + 1 == page {
        Some(start - 1)
    } else {
        None
    };

    for (column, text) in row.cells.iter().enumerate() {
        if text.is_empty() {
            continue;
        }
        let target = match previous {
            Some(previous)
                if column == AirportColumn::Address as usize
                    && !records[previous].has_fragments(column)
                    && records[first].has_fragments(column) =>
            {
                previous
            }
            _ => first,
        };
        records[target].push(column, row.y, text.clone());
    }
}

/// Attaches a row between two frequency rows to the nearest record.
fn append_interstitial_row(
    records: &mut [PendingRecord],
    start: usize,
    main_indices: &[usize],
    rows: &[VisualRow],
    index: usize,
) {
    let row = &rows[index];
    let previous = main_indices.iter().rposition(|&main| main < index);
    let next = main_indices.iter().position(|&main| main > index);

    let (Some(previous), Some(next)) = (previous, next) else {
        let position = previous.or(next).expect("row lies between two main rows");
        let target = start + position;
        push_row(&mut records[target], row);
        return;
    };

    let previous_distance = (row.y - rows[main_indices[previous]].y).abs();
    let next_distance = (rows[main_indices[next]].y - row.y).abs();

    for (column, text) in row.cells.iter().enumerate() {
        if text.is_empty() {
            continue;
        }
        let target = match previous_distance.total_cmp(&next_distance) {
            Ordering::Less => start + previous,
            Ordering::Greater => start + next,
            Ordering::Equal => {
                // At an exact midpoint prefer the record with no fragment at
                // all in this column; otherwise keep the fragment with the
                // earlier row.
                let previous_record = &records[start + previous];
                let next_record = &records[start + next];
                if !previous_record.has_fragments(column) && next_record.has_fragments(column) {
                    start + previous
                } else {
                    start + next
                }
            }
        };
        records[target].push(column, row.y, text.clone());
    }
}

fn push_row(record: &mut PendingRecord, row: &VisualRow) {
    for (column, text) in row.cells.iter().enumerate() {
        record.push(column, row.y, text.clone());
    }
}

/// Final assembled cells plus the raw address fragments for auditability.
struct AssembledRecord {
    cells: [String; 14],
    address_fragments: Vec<String>,
}

/// Joins a record's fragments into final cell strings.
fn assemble_record(record: &PendingRecord) -> AssembledRecord {
    let address_fragments = sorted_fragments(record, AirportColumn::Address as usize)
        .into_iter()
        .map(|(_, text)| text)
        .collect();

    let cells = std::array::from_fn(|column| {
        if AIRPORT_COLUMNS[column] == AirportColumn::Frequency {
            return record.main_cell(column).unwrap_or_default().to_string();
        }

        let fragments = sorted_fragments(record, column);

        if AIRPORT_COLUMNS[column] == AirportColumn::Address
            && let Some((_, main)) = fragments
                .iter()
                .find(|(y, text)| (y - record.main_y).abs() < 0.5 && !text.is_empty())
        {
            return main.clone();
        }

        collapse_whitespace(
            &fragments
                .iter()
                .map(|(_, text)| text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
        )
    });

    AssembledRecord {
        cells,
        address_fragments,
    }
}

fn sorted_fragments(record: &PendingRecord, column: usize) -> Vec<(f64, String)> {
    let mut fragments = record.fragments[column].clone();
    fragments.sort_by(|left, right| left.0.total_cmp(&right.0));
    fragments
}

fn y_center(word: &pdf::PdfWord) -> f64 {
    (word.y_min + word.y_max) / 2.0
}

/// Recognizes a frequency-starting row.
fn is_frequency_row(row: &VisualRow) -> bool {
    row.cells[AirportColumn::Frequency as usize]
        .split_whitespace()
        .next()
        .is_some_and(is_airport_frequency_token)
}

/// Frequency tokens in the airport table: `108,300`, `1001,000`, or a bare
/// four-digit UHF/SHF value such as `2740`.
fn is_airport_frequency_token(token: &str) -> bool {
    match token.split_once(',') {
        Some((integer, fraction)) => {
            (1..=4).contains(&integer.len())
                && integer.bytes().all(|byte| byte.is_ascii_digit())
                && !fraction.is_empty()
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        }
        None => token.len() == 4 && token.bytes().all(|byte| byte.is_ascii_digit()),
    }
}

/// Rows that never carry station data.
fn is_ignored_row(row: &VisualRow) -> bool {
    is_page_number_row(row) || is_header_or_title_row(row)
}

/// Drops repeated table headers and title rows when a page header could not be
/// detected and reused boundaries leave them in the data stream.
fn is_header_or_title_row(row: &VisualRow) -> bool {
    let text = row
        .cells
        .iter()
        .filter(|text| !text.is_empty())
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    text.contains("częstotliwość")
        || text.contains("wykaz pozwoleń")
        || text.contains("znak wywoławczy")
        || text.contains("rodzaj decyzji")
        || text.contains("adres stacji")
        || text.contains("kanału")
        || text.contains("geograficzna")
        || text.contains("dodatkowe")
        || text.contains("dokumentu")
}

/// Drops a bare page-number footer row.
fn is_page_number_row(row: &VisualRow) -> bool {
    let mut non_empty = row
        .cells
        .iter()
        .enumerate()
        .filter(|(_, text)| !text.is_empty());
    let Some((column, text)) = non_empty.next() else {
        return false;
    };
    if non_empty.next().is_some() {
        return false;
    }
    matches!(
        AIRPORT_COLUMNS[column],
        AirportColumn::Document | AirportColumn::Decision | AirportColumn::ValidTo
    ) && (1..=4).contains(&text.len())
        && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// Parses one reconstructed cell map into a station.
fn parse_cell_record(
    cells: &[String; 14],
    address_fragments: &[String],
    file: &str,
    row: usize,
    ctx: &ParseContext,
) -> std::result::Result<(ParsedStation, Vec<String>), String> {
    let mut warnings = Vec::new();

    let frequency_cell = normalize_cell(&cells[AirportColumn::Frequency as usize]);
    let freq_token = frequency_cell
        .split_whitespace()
        .next()
        .ok_or_else(|| "missing frequency".to_string())?;
    let freq_hz = parse_frequency_hz(freq_token, FrequencyUnit::MHz)
        .map_err(|error| format!("invalid frequency {freq_token:?}: {error}"))?;

    let mut callsign = normalize_cell(&cells[AirportColumn::Callsign as usize]);
    let mut station_type = normalize_cell(&cells[AirportColumn::StationType as usize]);
    split_glued_station_type(&mut callsign, &mut station_type);

    let mut purpose = normalize_cell(&cells[AirportColumn::Purpose as usize]);
    repair_station_type_and_purpose(&mut station_type, &mut purpose);

    let mut longitude = normalize_cell(&cells[AirportColumn::Longitude as usize]);
    let mut latitude = normalize_cell(&cells[AirportColumn::Latitude as usize]);
    move_coordinate_overflow(&mut longitude, &mut latitude, &mut purpose);

    let address = normalize_cell(&cells[AirportColumn::Address as usize]);
    let info = normalize_cell(&cells[AirportColumn::Info as usize]);

    let document = cells[AirportColumn::Document as usize]
        .split_whitespace()
        .find(|token| is_document_token(token))
        .map(str::to_string)
        .ok_or_else(|| "missing document number".to_string())?;

    let decision = parse_decision_cell(&cells[AirportColumn::Decision as usize]);
    if decision.is_none() {
        warnings.push("missing decision type; imported without a permit status".to_string());
    }

    let valid_to = match parse_valid_to_cell(&cells[AirportColumn::ValidTo as usize]) {
        Ok(Some((date, _))) => Some(date),
        Ok(None) => {
            warnings.push("missing valid-to date; imported as active".to_string());
            None
        }
        Err(message) => {
            warnings.push(message);
            None
        }
    };

    let longitude_token = longitude.split_whitespace().next();
    let latitude_token = latitude.split_whitespace().next();
    let (location, longitude_raw, latitude_raw) = match (longitude_token, latitude_token) {
        (Some(longitude_token), Some(latitude_token)) => {
            match parse_airport_coordinate(latitude_token, longitude_token) {
                Ok(location) => (
                    Some(location),
                    Some(longitude_token.to_string()),
                    Some(latitude_token.to_string()),
                ),
                Err(message) => {
                    warnings.push(format!(
                        "invalid packed coordinates (lon={longitude_token}, lat={latitude_token}): {message}"
                    ));
                    (
                        None,
                        Some(longitude_token.to_string()),
                        Some(latitude_token.to_string()),
                    )
                }
            }
        }
        _ => {
            warnings.push("missing packed DMS coordinates".to_string());
            (
                None,
                longitude_token.map(str::to_string),
                latitude_token.map(str::to_string),
            )
        }
    };

    let callsign = meaningful_text(&callsign);
    let station_type = meaningful_text(&station_type);
    let purpose = meaningful_text(&purpose);
    let address = meaningful_text(&address);
    let info = meaningful_text(&info);

    let station_name = callsign
        .clone()
        .or_else(|| station_type.clone())
        .or_else(|| address.clone())
        .or_else(|| purpose.clone())
        .ok_or_else(|| "missing callsign, station type, address and purpose".to_string())?;
    if callsign.is_none() {
        warnings.push(
            "missing callsign; using station type/address/purpose as station name".to_string(),
        );
    }
    if station_type.is_none() {
        warnings.push("missing station type; imported without a station type".to_string());
    }

    let bandwidth_hz = parse_bandwidth_cell(&cells[AirportColumn::Bandwidth as usize]);
    let emission = cells[AirportColumn::Emission as usize]
        .split_whitespace()
        .next()
        .and_then(|token| parse_emission_code(token).ok());

    let status = match valid_to {
        Some(valid_to) if valid_to < ctx.snapshot.snapshot_date => StationStatus::Expired,
        _ => StationStatus::Active,
    };

    let mut station = StationDraft::new(SourceType::Airport, StationKind::Airport);
    station.source_record_id = Some(document.clone());
    station.permit_number = Some(document.clone());
    station.permit_status = decision.clone();
    station.station_name = Some(station_name);
    station.callsign = callsign.clone();
    station.network_type = Some("LOTNICZA".to_string());
    station.location = location;
    station.location_name = address.clone();
    station.location_precision = if location.is_some() {
        LocationPrecision::PackedDms
    } else {
        LocationPrecision::Unknown
    };
    station.status = status;
    station.valid_to = valid_to;
    station.first_seen_snapshot = Some(ctx.snapshot.snapshot_date);
    station.last_seen_snapshot = Some(ctx.snapshot.snapshot_date);
    station.last_confirmed_at = Some(ctx.now);
    station.data_quality = DataQuality::High;
    station.occurrence_count = 1;
    station.source_dataset = Some(ctx.snapshot.dataset_id.clone());
    station.source_file = Some(file.to_string());
    station.source_url = Some(ctx.snapshot.resource_url.clone());
    station.source_license = Some(ctx.snapshot.license.clone());
    station.retrieved_at = Some(ctx.now);
    station.channels = vec![build_channel(
        freq_hz,
        bandwidth_hz,
        emission.as_ref(),
        status,
        valid_to,
        ctx,
    )];
    sanitize_station_limits(&mut station, &mut warnings);

    let emission_code = emission.as_ref().map(|code| code.raw.clone());
    let valid_to_raw = parse_valid_to_cell(&cells[AirportColumn::ValidTo as usize])
        .ok()
        .flatten()
        .map(|(_, raw)| raw);
    let mut cell_map = AIRPORT_COLUMNS
        .iter()
        .map(|column| {
            (
                column.key().to_string(),
                serde_json::Value::String(cells[*column as usize].clone()),
            )
        })
        .collect::<serde_json::Map<_, _>>();
    cell_map.insert(
        "address_fragments".to_string(),
        serde_json::Value::Array(
            address_fragments
                .iter()
                .map(|fragment| serde_json::Value::String(fragment.clone()))
                .collect(),
        ),
    );
    let reconstructed = AIRPORT_COLUMNS
        .iter()
        .map(|column| cells[*column as usize].as_str())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" ");

    let raw = serde_json::json!({
        "record": reconstructed,
        "source": "bbox",
        "cells": cell_map,
        "frequency_mhz": freq_token,
        "frequency_hz": freq_hz,
        "bandwidth_hz": bandwidth_hz,
        "emission_code": emission_code,
        "callsign": callsign,
        "station_type": station_type,
        "purpose": purpose,
        "longitude": longitude_raw,
        "latitude": latitude_raw,
        "address": address,
        "info": info,
        "document": document,
        "decision_type": decision,
        "valid_to": valid_to_raw,
        "row": row,
    });

    let mut source = SourceDraft::new(SourceType::Airport, raw);
    source.source_record_id = Some(document.clone());
    source.source_dataset = Some(ctx.snapshot.dataset_id.clone());
    source.source_file = Some(file.to_string());
    source.source_url = Some(ctx.snapshot.resource_url.clone());
    source.source_license = Some(ctx.snapshot.license.clone());
    source.retrieved_at = Some(ctx.now);
    sanitize_source_limits(&mut source, &mut warnings);

    Ok((
        ParsedStation {
            station,
            sources: vec![source],
        },
        warnings,
    ))
}

impl AirportColumn {
    fn key(self) -> &'static str {
        match self {
            Self::Frequency => "frequency",
            Self::Offset => "offset",
            Self::Bandwidth => "bandwidth",
            Self::Emission => "emission",
            Self::Callsign => "callsign",
            Self::StationType => "station_type",
            Self::Purpose => "purpose",
            Self::Longitude => "longitude",
            Self::Latitude => "latitude",
            Self::Address => "address",
            Self::Info => "info",
            Self::Document => "document",
            Self::Decision => "decision",
            Self::ValidTo => "valid_to",
        }
    }
}

/// Normalizes cell whitespace.
fn normalize_cell(text: &str) -> String {
    collapse_whitespace(text)
}

/// Splits a station-type phrase that Poppler glued to the callsign word.
fn split_glued_station_type(callsign: &mut String, station_type: &mut String) {
    let tokens: Vec<&str> = callsign.split_whitespace().collect();
    if tokens.is_empty() {
        return;
    }

    let mut kept = Vec::new();
    let mut moved = Vec::new();
    for token in tokens {
        let lower = token.to_lowercase();
        let phrase = STATION_TYPES
            .iter()
            .find(|phrase| lower.ends_with(&phrase.to_lowercase()) && lower.len() > phrase.len());
        match phrase {
            Some(phrase) => {
                let Some((prefix, suffix)) =
                    token
                        .len()
                        .checked_sub(phrase.len())
                        .and_then(|prefix_len| {
                            Some((token.get(..prefix_len)?, token.get(prefix_len..)?))
                        })
                else {
                    kept.push(token);
                    continue;
                };
                let prefix = prefix.trim();
                if !prefix.is_empty() {
                    kept.push(prefix);
                }
                moved.push(suffix);
            }
            None => kept.push(token),
        }
    }

    if moved.is_empty() {
        return;
    }

    let mut combined = moved;
    if !station_type.is_empty() {
        combined.push(station_type.as_str());
    }
    *station_type = collapse_whitespace(&combined.join(" "));
    *callsign = collapse_whitespace(&kept.join(" "));
}

/// Moves a purpose-leading `do` fragment out of the station-type cell.
fn repair_station_type_and_purpose(station_type: &mut String, purpose: &mut String) {
    let mut station_tokens: Vec<&str> = station_type.split_whitespace().collect();
    let Some(position) = station_tokens
        .iter()
        .position(|token| eq_ignore_case(token, "do"))
    else {
        return;
    };
    station_tokens.remove(position);
    *station_type = station_tokens.join(" ");

    if !purpose.to_lowercase().starts_with("do ") && !eq_ignore_case(purpose, "do") {
        *purpose = if purpose.is_empty() {
            "do".to_string()
        } else {
            format!("do {purpose}")
        };
    }
}

/// Moves non-coordinate words that overflowed into the coordinate columns
/// back into the purpose cell.
fn move_coordinate_overflow(longitude: &mut String, latitude: &mut String, purpose: &mut String) {
    let mut moved = Vec::new();

    for cell in [longitude, latitude] {
        let tokens: Vec<&str> = cell.split_whitespace().collect();
        let Some(coordinate) = tokens
            .iter()
            .copied()
            .find(|token| is_coordinate_token(token))
        else {
            if !tokens.is_empty() && tokens.iter().all(|token| is_no_data(token)) {
                *cell = String::new();
            }
            continue;
        };
        for token in tokens {
            if token != coordinate && !is_no_data(token) {
                moved.push(token.to_string());
            }
        }
        *cell = coordinate.to_string();
    }

    if moved.is_empty() {
        return;
    }
    let suffix = moved.join(" ");
    *purpose = if purpose.is_empty() {
        suffix
    } else {
        format!("{purpose} {suffix}")
    };
}

fn is_no_data(token: &str) -> bool {
    matches!(token.to_lowercase().as_str(), "n/d" | "nd" | "n.d." | "-")
}

fn is_coordinate_token(token: &str) -> bool {
    (token.len() == 6 || token.len() == 7) && token.bytes().all(|byte| byte.is_ascii_digit())
        || is_hemisphere_packed(token)
}

fn is_hemisphere_packed(token: &str) -> bool {
    let Some(letter_index) = token.find(|character: char| character.is_ascii_alphabetic()) else {
        return false;
    };
    let (degrees, rest) = token.split_at(letter_index);
    let mut rest = rest.chars();
    let Some(hemisphere) = rest.next() else {
        return false;
    };
    if !matches!(hemisphere, 'N' | 'S' | 'E' | 'W') {
        return false;
    }
    let minutes_seconds = rest.as_str();
    !degrees.is_empty()
        && degrees.len() <= 3
        && degrees.bytes().all(|byte| byte.is_ascii_digit())
        && minutes_seconds.len() == 4
        && minutes_seconds.bytes().all(|byte| byte.is_ascii_digit())
}

fn parse_hemisphere_coordinate(value: &str, latitude: bool) -> Option<f64> {
    let letter_index = value.find(|character: char| character.is_ascii_alphabetic())?;
    let degrees = &value[..letter_index];
    let mut rest = value[letter_index..].chars();
    let hemisphere = rest.next()?.to_ascii_uppercase();
    if latitude && !matches!(hemisphere, 'N' | 'S') || !latitude && !matches!(hemisphere, 'E' | 'W')
    {
        return None;
    }
    let minutes_seconds = rest.as_str();
    if degrees.is_empty()
        || degrees.len() > 3
        || !degrees.bytes().all(|byte| byte.is_ascii_digit())
        || minutes_seconds.len() != 4
        || !minutes_seconds.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }

    // Some rows publish overflowing seconds (`52N2672` is 52°26′72″), so add
    // the components arithmetically instead of requiring seconds below 60.
    let degrees: u32 = degrees.parse().ok()?;
    let minutes: u32 = minutes_seconds[..2].parse().ok()?;
    let seconds: u32 = minutes_seconds[2..].parse().ok()?;
    let magnitude = f64::from(degrees) + f64::from(minutes) / 60.0 + f64::from(seconds) / 3600.0;
    Some(if matches!(hemisphere, 'S' | 'W') {
        -magnitude
    } else {
        magnitude
    })
}

fn parse_airport_coordinate(
    latitude: &str,
    longitude: &str,
) -> std::result::Result<Coordinate, String> {
    match parse_packed_coordinate(latitude, longitude) {
        Ok(location) => Ok(location),
        Err(packed_error) => match (
            parse_hemisphere_coordinate(latitude, true),
            parse_hemisphere_coordinate(longitude, false),
        ) {
            (Some(latitude), Some(longitude)) => {
                Coordinate::new(latitude, longitude).map_err(|error| error.to_string())
            }
            _ => Err(packed_error.to_string()),
        },
    }
}

fn parse_decision_cell(text: &str) -> Option<String> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.is_empty() {
        return None;
    }

    for (first, second) in DECISION_PAIRS {
        if tokens
            .windows(2)
            .any(|window| eq_ignore_case(window[0], first) && eq_ignore_case(window[1], second))
        {
            return Some(format!("{first} {second}"));
        }
    }

    DECISION_TYPES
        .iter()
        .find(|decision| tokens.iter().any(|token| eq_ignore_case(token, decision)))
        .map(|decision| (*decision).to_string())
}

fn parse_valid_to_cell(text: &str) -> std::result::Result<Option<(NaiveDate, String)>, String> {
    let Some(token) = text
        .split_whitespace()
        .rev()
        .find(|token| looks_like_date_token(token))
    else {
        return Ok(None);
    };
    let date = parse_date(token)
        .map_err(|error| format!("invalid valid-to date {token:?}; imported as active: {error}"))?;
    Ok(Some((date, token.to_string())))
}

fn parse_bandwidth_cell(text: &str) -> Option<i32> {
    let token = text
        .split_whitespace()
        .rev()
        .find(|token| is_integer_token(token))?;
    khz_to_hz(token).ok()
}

/// Normalizes a cell and treats the published no-data markers as absent.
fn meaningful_text(text: &str) -> Option<String> {
    let normalized = normalize_cell(text);
    if normalized.is_empty() || normalized.split_whitespace().all(is_no_data) {
        None
    } else {
        Some(normalized)
    }
}

/// Keeps the airport station draft inside the foundation schema's varchar
/// widths before the writer binds it.
///
/// A callsign over 30 characters is dropped rather than truncated because a
/// clipped call sign is misleading; the full value is retained in
/// `station_name` and in the raw `cells` payload. Other oversized values are
/// either dropped (decision) or truncated on a character boundary with a
/// warning.
fn sanitize_station_limits(station: &mut StationDraft, warnings: &mut Vec<String>) {
    if let Some(callsign) = station.callsign.take() {
        let length = callsign.chars().count();
        if length > CALLSIGN_MAX_CHARS {
            warnings.push(format!(
                "callsign {callsign:?} is {length} characters, over the \
                 {CALLSIGN_MAX_CHARS} character schema limit; imported without a \
                 callsign and kept in station_name"
            ));
            if station.station_name.is_none()
                || station.station_name.as_deref() == Some(callsign.as_str())
            {
                station.station_name = Some(callsign);
            }
        } else {
            station.callsign = Some(callsign);
        }
    }

    if let Some(decision) = station.permit_status.take() {
        let length = decision.chars().count();
        if length > PERMIT_STATUS_MAX_CHARS {
            warnings.push(format!(
                "decision type {decision:?} is {length} characters, over the \
                 {PERMIT_STATUS_MAX_CHARS} character schema limit; imported \
                 without a permit status"
            ));
        } else {
            station.permit_status = Some(decision);
        }
    }

    truncate_optional(
        &mut station.station_name,
        STATION_NAME_MAX_CHARS,
        "station name",
        warnings,
    );
    truncate_optional(
        &mut station.location_name,
        LOCATION_NAME_MAX_CHARS,
        "location name",
        warnings,
    );
    truncate_optional(
        &mut station.permit_number,
        PERMIT_NUMBER_MAX_CHARS,
        "permit number",
        warnings,
    );
    truncate_optional(
        &mut station.source_record_id,
        SOURCE_RECORD_ID_MAX_CHARS,
        "source record id",
        warnings,
    );
    truncate_optional(
        &mut station.network_type,
        NETWORK_TYPE_MAX_CHARS,
        "network type",
        warnings,
    );
    truncate_optional(
        &mut station.source_dataset,
        SOURCE_DATASET_MAX_CHARS,
        "source dataset",
        warnings,
    );
    truncate_optional(
        &mut station.source_file,
        SOURCE_FILE_MAX_CHARS,
        "source file",
        warnings,
    );
    truncate_optional(
        &mut station.source_license,
        SOURCE_LICENSE_MAX_CHARS,
        "source license",
        warnings,
    );
    for channel in &mut station.channels {
        truncate_optional(
            &mut channel.emission_code,
            EMISSION_CODE_MAX_CHARS,
            "emission code",
            warnings,
        );
    }
}

fn truncate_optional(
    value: &mut Option<String>,
    max: usize,
    label: &str,
    warnings: &mut Vec<String>,
) {
    let Some(text) = value else {
        return;
    };
    let length = text.chars().count();
    if length > max {
        *text = text.chars().take(max).collect();
        warnings.push(format!(
            "{label} is {length} characters, over the {max} character schema \
             limit; truncated"
        ));
    }
}

/// Applies the same varchar widths to a station's source provenance row.
fn sanitize_source_limits(source: &mut SourceDraft, warnings: &mut Vec<String>) {
    truncate_optional(
        &mut source.source_record_id,
        SOURCE_RECORD_ID_MAX_CHARS,
        "source record id",
        warnings,
    );
    truncate_optional(
        &mut source.source_dataset,
        SOURCE_DATASET_MAX_CHARS,
        "source dataset",
        warnings,
    );
    truncate_optional(
        &mut source.source_file,
        SOURCE_FILE_MAX_CHARS,
        "source file",
        warnings,
    );
    truncate_optional(
        &mut source.source_license,
        SOURCE_LICENSE_MAX_CHARS,
        "source license",
        warnings,
    );
}

/// A frequency row split from the layout.
///
/// `pdftotext -layout` can put wrapped fragments before or after the
/// frequency-starting line, so an interstitial line is shared between the
/// previous record's [`trailing`](Self::trailing) lines and the next record's
/// [`leading`](Self::leading) lines.
struct Record {
    /// Non-frequency lines before the main line.
    leading: Vec<String>,
    /// The frequency-starting line.
    main: String,
    /// Non-frequency lines after the main line.
    trailing: Vec<String>,
}

impl Record {
    /// Joins the main line with the lines after it, main line first.
    ///
    /// This is the legacy wrapped layout, where a row's remaining fields
    /// (including document/decision/date) can continue below the frequency.
    fn main_and_trailing(&self) -> String {
        let mut text = self.main.clone();
        for line in &self.trailing {
            text.push(' ');
            text.push_str(line);
        }
        collapse_whitespace(&text)
    }

    /// Returns every continuation token in reading order.
    fn continuation_tokens(&self) -> impl Iterator<Item = &str> {
        self.leading
            .iter()
            .chain(&self.trailing)
            .flat_map(|line| line.split_whitespace())
    }
}

/// Groups layout lines into one record per frequency-starting line.
fn records(lines: &[String]) -> Vec<Record> {
    let mut records = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    let mut current: Option<(Vec<String>, String)> = None;

    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() || is_page_or_header(trimmed) {
            continue;
        }
        if is_page_number_line(
            trimmed,
            current.as_ref().map(|(_, main)| main.as_str()),
            &pending,
        ) {
            continue;
        }

        let starts_record = trimmed
            .split_whitespace()
            .next()
            .is_some_and(is_frequency_token);

        if starts_record {
            // Lines between two frequency rows may be the previous row's
            // trailing text or the next row's leading text; keep both.
            let leading = if current.is_some() {
                pending.clone()
            } else {
                Vec::new()
            };
            if let Some((leading, main)) = current.take() {
                records.push(Record {
                    leading,
                    main,
                    trailing: pending.clone(),
                });
            }
            pending.clear();
            current = Some((leading, trimmed.to_string()));
        } else if current.is_some() {
            pending.push(trimmed.to_string());
        }
    }

    if let Some((leading, main)) = current {
        records.push(Record {
            leading,
            main,
            trailing: pending,
        });
    }

    records
}

fn parse_record(
    record: &Record,
    file: &str,
    row: usize,
    ctx: &ParseContext,
) -> std::result::Result<(ParsedStation, Vec<String>), String> {
    let main_tokens: Vec<&str> = record.main.split_whitespace().collect();
    let Some(freq_token) = main_tokens.first().copied() else {
        return Err("empty record".to_string());
    };
    let freq_hz = parse_frequency_hz(freq_token, FrequencyUnit::MHz)
        .map_err(|error| format!("invalid frequency {freq_token:?}: {error}"))?;

    // The real PDF puts the complete document/decision/date tail on the main
    // line. Wrapped fixtures put it below the frequency instead, so only fall
    // back to joining the continuation lines when the main line is incomplete.
    let wrapped_decision = find_wrapped_decision(record);
    let main_has_tail = main_tokens.iter().any(|token| is_document_token(token))
        && (main_tokens
            .last()
            .is_some_and(|token| is_dotted_date(token) || is_decision_token(token))
            || wrapped_decision.is_some());

    let joined = record.main_and_trailing();
    let joined_tokens: Vec<&str> = joined.split_whitespace().collect();
    let (tokens, mut trailing) = if main_has_tail {
        let trailing = parse_trailing_fields(&main_tokens, wrapped_decision.as_deref())?;
        (&main_tokens, trailing)
    } else {
        let trailing = parse_trailing_fields(&joined_tokens, wrapped_decision.as_deref())?;
        (&joined_tokens, trailing)
    };

    // The real PDF sometimes leaves the valid-to date on a continuation line
    // in the date column (`do 29.08.2026`). The main line is still
    // authoritative for the document/decision, so recover only the date.
    if trailing.valid_to.is_none()
        && let Some((raw, date)) = find_trailing_date(record)
    {
        trailing.valid_to = Some(date);
        trailing.valid_to_raw = Some(raw);
    }

    let mut warnings = Vec::new();
    let TrailingFields {
        valid_to,
        valid_to_raw,
        decision,
        document,
        document_index,
    } = trailing;
    if valid_to.is_none() {
        warnings.push("missing valid-to date; imported as active".to_string());
    }
    let (emission, bandwidth_hz, left_end) = parse_leading_fields(tokens, document_index)?;

    let middle = &tokens[left_end..document_index];
    let Some((phrase_start, phrase_end, phrase)) = find_station_phrase(middle) else {
        return Err("missing station type".to_string());
    };

    let callsign = middle[..phrase_start].join(" ");
    if callsign.is_empty() {
        return Err("missing callsign".to_string());
    }

    let (location, purpose, address, longitude, latitude) =
        match find_packed_coordinates(&middle[phrase_end..]) {
            Some(offset) => {
                let coordinates_index = phrase_end + offset;
                let longitude = middle[coordinates_index];
                let latitude = middle[coordinates_index + 1];
                let location = match parse_packed_coordinate(latitude, longitude) {
                    Ok(location) => Some(location),
                    Err(error) => {
                        warnings.push(format!(
                            "invalid packed coordinates (lon={longitude}, lat={latitude}): {error}"
                        ));
                        None
                    }
                };
                let purpose = middle[phrase_end..coordinates_index].join(" ");
                let address = middle[coordinates_index + 2..].join(" ");
                let address = (!address.is_empty()).then_some(address);
                (location, purpose, address, Some(longitude), Some(latitude))
            }
            None => {
                warnings.push("missing packed DMS coordinates".to_string());
                let purpose = middle[phrase_end..].join(" ");
                // Without a coordinate pair there is no column boundary
                // between the purpose and the address. Keeping the same tail
                // in both fields preserves `location_name` for geocoding.
                let address = (!purpose.is_empty()).then(|| purpose.clone());
                (None, purpose, address, None, None)
            }
        };

    let status = match valid_to {
        Some(valid_to) if valid_to < ctx.snapshot.snapshot_date => StationStatus::Expired,
        _ => StationStatus::Active,
    };

    let mut station = StationDraft::new(SourceType::Airport, StationKind::Airport);
    station.source_record_id = Some(document.clone());
    station.permit_number = Some(document.clone());
    station.permit_status = Some(decision.clone());
    station.station_name = Some(callsign.clone());
    station.callsign = Some(callsign.clone());
    station.network_type = Some("LOTNICZA".to_string());
    station.location = location;
    station.location_name = address.clone();
    station.location_precision = if location.is_some() {
        LocationPrecision::PackedDms
    } else {
        LocationPrecision::Unknown
    };
    station.status = status;
    station.valid_to = valid_to;
    station.first_seen_snapshot = Some(ctx.snapshot.snapshot_date);
    station.last_seen_snapshot = Some(ctx.snapshot.snapshot_date);
    station.last_confirmed_at = Some(ctx.now);
    station.data_quality = DataQuality::High;
    station.occurrence_count = 1;
    station.source_dataset = Some(ctx.snapshot.dataset_id.clone());
    station.source_file = Some(file.to_string());
    station.source_url = Some(ctx.snapshot.resource_url.clone());
    station.source_license = Some(ctx.snapshot.license.clone());
    station.retrieved_at = Some(ctx.now);
    station.channels = vec![build_channel(
        freq_hz,
        bandwidth_hz,
        emission.as_ref(),
        status,
        valid_to,
        ctx,
    )];
    sanitize_station_limits(&mut station, &mut warnings);

    let emission_code = emission.as_ref().map(|code| code.raw.clone());
    let raw = serde_json::json!({
        "record": joined,
        "frequency_mhz": freq_token,
        "frequency_hz": freq_hz,
        "bandwidth_hz": bandwidth_hz,
        "emission_code": emission_code,
        "callsign": callsign,
        "station_type": phrase,
        "purpose": purpose,
        "longitude": longitude,
        "latitude": latitude,
        "address": address,
        "document": document,
        "decision_type": decision,
        "valid_to": valid_to_raw,
        "row": row,
    });

    let mut source = SourceDraft::new(SourceType::Airport, raw);
    source.source_record_id = Some(document);
    source.source_dataset = Some(ctx.snapshot.dataset_id.clone());
    source.source_file = Some(file.to_string());
    source.source_url = Some(ctx.snapshot.resource_url.clone());
    source.source_license = Some(ctx.snapshot.license.clone());
    source.retrieved_at = Some(ctx.now);
    sanitize_source_limits(&mut source, &mut warnings);

    Ok((
        ParsedStation {
            station,
            sources: vec![source],
        },
        warnings,
    ))
}

/// Trailing fields of an airport record.
struct TrailingFields<'a> {
    /// Valid-to date; `None` when the record has no date token.
    valid_to: Option<NaiveDate>,
    /// Raw valid-to token, when present.
    valid_to_raw: Option<&'a str>,
    /// Decision type.
    decision: String,
    /// Document number.
    document: String,
    /// Token index of the document number.
    document_index: usize,
}

/// Parses the optional valid-to date, decision type, and document number from
/// the end of a record.
///
/// The date is optional; when it is absent the decision and document are read
/// from the last tokens and the caller imports the station as active. When the
/// decision wrapped away from the main line, `wrapped_decision` supplies it and
/// the document is the last token before the optional date.
fn parse_trailing_fields<'a>(
    tokens: &[&'a str],
    wrapped_decision: Option<&str>,
) -> std::result::Result<TrailingFields<'a>, String> {
    let (valid_to, valid_to_raw, before_date) = match tokens.last() {
        Some(&last) if is_dotted_date(last) => {
            let valid_to = parse_date(last)
                .map_err(|error| format!("invalid valid-to date {last:?}: {error}"))?;
            (Some(valid_to), Some(last), &tokens[..tokens.len() - 1])
        }
        _ => (None, None, tokens),
    };

    let (decision_start, decision) = match split_decision(before_date) {
        Ok((start, decision)) => (start, decision),
        Err(message) => match wrapped_decision {
            Some(decision) => (before_date.len(), decision.to_string()),
            None => return Err(message),
        },
    };
    let document_index = before_date[..decision_start]
        .iter()
        .rposition(|token| is_document_token(token))
        .ok_or_else(|| "missing document number".to_string())?;
    let document = before_date[document_index].to_string();

    Ok(TrailingFields {
        valid_to,
        valid_to_raw,
        decision,
        document,
        document_index,
    })
}

/// Recovers a valid-to date that wrapped into the date column.
///
/// Only dotted dates are considered, so a `do` label split from its date is
/// ignored until the date fragment appears. The last date in the continuation
/// lines wins, matching the reading order of a wrapped date cell.
fn find_trailing_date(record: &Record) -> Option<(&str, NaiveDate)> {
    let mut found = None;
    for line in &record.trailing {
        for token in line.split_whitespace() {
            if !is_dotted_date(token) {
                continue;
            }
            let Ok(date) = parse_date(token) else {
                continue;
            };
            found = Some((token, date));
        }
    }
    found
}

/// Recovers a decision that is present in the row but not at the tail of the
/// main line.
///
/// A one-word decision on the main line can be followed by a wrapped `do`
/// label; a two-word decision can have its words split above and below the
/// main line. A decision already present on the main line wins over a wrapped
/// pair.
fn find_wrapped_decision(record: &Record) -> Option<String> {
    let main_tokens: Vec<&str> = record.main.split_whitespace().collect();
    if let Some(decision) = DECISION_TYPES.iter().find(|decision| {
        main_tokens
            .iter()
            .any(|token| eq_ignore_case(token, decision))
    }) {
        return Some((*decision).to_string());
    }

    let tokens: Vec<&str> = main_tokens
        .iter()
        .copied()
        .chain(record.continuation_tokens())
        .collect();

    for (first, second) in DECISION_PAIRS {
        let has_first = tokens.iter().any(|token| eq_ignore_case(token, first));
        let has_second = tokens.iter().any(|token| eq_ignore_case(token, second));
        if has_first && has_second {
            return Some(format!("{first} {second}"));
        }
    }

    DECISION_TYPES
        .iter()
        .find(|decision| tokens.iter().any(|token| eq_ignore_case(token, decision)))
        .map(|decision| (*decision).to_string())
}

fn split_decision(tokens: &[&str]) -> std::result::Result<(usize, String), String> {
    if tokens.len() >= 2 {
        let pair = &tokens[tokens.len() - 2..];
        if let Some((first, second)) = DECISION_PAIRS.iter().find(|(first, second)| {
            eq_ignore_case(pair[0], first) && eq_ignore_case(pair[1], second)
        }) {
            return Ok((tokens.len() - 2, format!("{first} {second}")));
        }
    }

    if let Some(last) = tokens.last()
        && DECISION_TYPES
            .iter()
            .any(|decision| eq_ignore_case(last, decision))
    {
        return Ok((tokens.len() - 1, last.to_string()));
    }

    Err("missing decision type".to_string())
}

/// Parses the frequency-side numeric tokens and the emission designator.
///
/// Returns the emission code (if any), the channel width in hertz (if any),
/// and the index where the callsign/station text starts.
fn parse_leading_fields(
    tokens: &[&str],
    document_index: usize,
) -> std::result::Result<(Option<EmissionCode>, Option<i32>, usize), String> {
    let mut numeric: Vec<&str> = Vec::new();
    let mut index = 1;
    let mut emission = None;

    while index < document_index {
        let token = tokens[index];
        if is_numeric_token(token) {
            if numeric.len() == 2 {
                break;
            }
            numeric.push(token);
            index += 1;
            continue;
        }
        if is_emission_token(token) {
            emission = parse_emission_code(token).ok();
            index += 1;
        }
        break;
    }

    // Two numerics: offset then channel width. One comma decimal: an offset.
    // One integer: the channel width.
    let bandwidth_hz = match numeric.as_slice() {
        [only] if is_integer_token(only) => Some(khz_to_hz(only)?),
        [_, second] if is_integer_token(second) => Some(khz_to_hz(second)?),
        _ => None,
    };

    Ok((emission, bandwidth_hz, index))
}

fn build_channel(
    freq_hz: i64,
    bandwidth_hz: Option<i32>,
    emission: Option<&EmissionCode>,
    status: StationStatus,
    valid_to: Option<NaiveDate>,
    ctx: &ParseContext,
) -> ChannelDraft {
    let mut channel = ChannelDraft::new(freq_hz);
    channel.bandwidth_hz = bandwidth_hz;
    channel.emission_code = emission.map(|code| code.raw.clone());
    if let Some(code) = emission {
        channel.modulation = code.modulation;
        channel.is_digital = code.is_digital;
        channel.modulation_source = ModulationSource::Itu;
    }
    channel.channel_role = ChannelRole::Tx;
    channel.status = status;
    channel.valid_to = valid_to;
    channel.last_seen_snapshot = Some(ctx.snapshot.snapshot_date);
    channel
}

/// Finds the earliest known station-type phrase in the middle tokens.
///
/// Ties at the same start position go to the phrase with more words, so
/// `radiodalmierz DME` beats `radiodalmierz`.
fn find_station_phrase(tokens: &[&str]) -> Option<(usize, usize, &'static str)> {
    let mut best: Option<(usize, usize, &'static str)> = None;

    for phrase in STATION_TYPES {
        let words: Vec<&str> = phrase.split_whitespace().collect();
        if words.len() > tokens.len() {
            continue;
        }

        for start in 0..=tokens.len() - words.len() {
            let matches = tokens[start..start + words.len()]
                .iter()
                .zip(&words)
                .all(|(token, word)| eq_ignore_case(token, word));
            if !matches {
                continue;
            }

            let candidate = (start, start + words.len(), phrase);
            best = match best {
                None => Some(candidate),
                Some(current)
                    if start < current.0
                        || (start == current.0 && words.len() > current.1 - current.0) =>
                {
                    Some(candidate)
                }
                other => other,
            };
            break;
        }
    }

    best
}

/// Returns the index of the first pair of consecutive packed DMS tokens.
fn find_packed_coordinates(tokens: &[&str]) -> Option<usize> {
    tokens
        .windows(2)
        .position(|pair| is_packed_token(pair[0]) && is_packed_token(pair[1]))
}

fn khz_to_hz(khz: &str) -> std::result::Result<i32, String> {
    let khz: i64 = khz
        .parse()
        .map_err(|_| format!("invalid channel width {khz:?}"))?;
    let hz = khz
        .checked_mul(1000)
        .ok_or_else(|| format!("channel width {khz} kHz is out of range"))?;
    i32::try_from(hz).map_err(|_| format!("channel width {khz} kHz is out of range"))
}

/// Drops `Strona N z M`/`Page N of M` footers and repeated table headers.
///
/// Bare numeric lines are handled by [`is_page_number_line`] because the same
/// shape can be a wrapped continuation token.
fn is_page_or_header(line: &str) -> bool {
    let trimmed = line.trim();

    let lower = trimmed.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    if let ["strona" | "page", number, "z" | "of", total] = words.as_slice()
        && is_integer_token(number)
        && is_integer_token(total)
    {
        return true;
    }

    lower.contains("częstotliwość")
        || lower.contains("nr dokumentu")
        || lower.contains("rodzaj decyzji")
}

/// Recognizes a bare page-number footer without discarding wrapped data.
///
/// A bare numeric line is only a page number when it is short (page numbers
/// are 1-4 digits) and either no record is active or the active record is
/// already complete: it ends with a valid-to date or a decision type. Otherwise
/// it is a wrapped channel width (`25`) or packed coordinate (`212744`/`501920`)
/// and must stay in the record.
fn is_page_number_line(line: &str, main: Option<&str>, pending: &[String]) -> bool {
    if !is_integer_token(line) || line.len() > 4 {
        return false;
    }

    main.is_none_or(|main| record_is_complete(main, pending))
}

/// Reports whether the accumulated record already ends with its valid-to date
/// or its decision type.
///
/// A date-less record ends with `Pozwolenie`, `Zezwolenie`, or the
/// `Decyzja zmieniająca` pair, so a following bare page number must not be
/// appended to it.
fn record_is_complete(main: &str, pending: &[String]) -> bool {
    let tokens: Vec<&str> = main
        .split_whitespace()
        .chain(pending.iter().flat_map(|line| line.split_whitespace()))
        .collect();
    let Some(&last) = tokens.last() else {
        return false;
    };
    if is_dotted_date(last) || is_decision_token(last) {
        return true;
    }
    tokens.len() >= 2
        && DECISION_PAIRS.iter().any(|(first, second)| {
            eq_ignore_case(tokens[tokens.len() - 2], first) && eq_ignore_case(last, second)
        })
}

/// Reports whether a token is a one-word decision type.
fn is_decision_token(token: &str) -> bool {
    DECISION_TYPES
        .iter()
        .any(|decision| eq_ignore_case(token, decision))
}

/// Frequency token shared by the legacy layout parser and the bbox path.
fn is_frequency_token(token: &str) -> bool {
    is_airport_frequency_token(token)
}

fn is_numeric_token(token: &str) -> bool {
    match token.split_once(',') {
        Some((integer, fraction)) => {
            !integer.is_empty()
                && integer.bytes().all(|byte| byte.is_ascii_digit())
                && !fraction.is_empty()
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        }
        None => is_integer_token(token),
    }
}

fn is_integer_token(token: &str) -> bool {
    !token.is_empty() && token.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_dotted_date(token: &str) -> bool {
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

/// Recognizes date-shaped tokens even when the year is malformed, so the
/// parser can report an invalid date instead of treating the cell as empty.
fn looks_like_date_token(token: &str) -> bool {
    let parts: Vec<&str> = token.split('.').collect();
    matches!(
        parts.as_slice(),
        [day, month, year]
            if (1..=2).contains(&day.len())
                && day.bytes().all(|byte| byte.is_ascii_digit())
                && (1..=2).contains(&month.len())
                && month.bytes().all(|byte| byte.is_ascii_digit())
                && (4..=5).contains(&year.len())
                && year.bytes().all(|byte| byte.is_ascii_digit())
    )
}

fn is_document_token(token: &str) -> bool {
    let Some(rest) = token
        .strip_prefix("DC.")
        .or_else(|| token.strip_prefix("DZC."))
    else {
        return false;
    };

    !rest.is_empty()
        && rest
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '.')
        && rest
            .chars()
            .any(|character| character.is_ascii_alphanumeric())
}

/// Matches an ITU designator token: `[A-Z0-9]{2,10}` with a digit and a letter.
fn is_emission_token(token: &str) -> bool {
    let length = token.chars().count();
    (2..=10).contains(&length)
        && token
            .chars()
            .all(|character| character.is_ascii_uppercase() || character.is_ascii_digit())
        && token.chars().any(|character| character.is_ascii_digit())
        && token
            .chars()
            .any(|character| character.is_ascii_uppercase())
}

fn is_packed_token(token: &str) -> bool {
    token.len() == 6 && token.bytes().all(|byte| byte.is_ascii_digit())
}

fn eq_ignore_case(left: &str, right: &str) -> bool {
    left.to_lowercase() == right.to_lowercase()
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Decodes a plain-text entry as UTF-8 or, for legacy exports, Windows-1250.
fn decode_text(bytes: &[u8]) -> String {
    if let Some((encoding, bom_len)) = encoding_rs::Encoding::for_bom(bytes) {
        let (text, _, _) = encoding.decode(&bytes[bom_len..]);
        return text.into_owned();
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    let (text, _, _) = encoding_rs::WINDOWS_1250.decode(bytes);
    text.into_owned()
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
    fn sanitizes_fields_to_foundation_schema_widths() {
        let mut station = StationDraft::new(SourceType::Airport, StationKind::Airport);
        station.callsign = Some("C".repeat(40));
        station.station_name = Some("S".repeat(300));
        station.permit_status = Some("D".repeat(40));
        station.permit_number = Some("P".repeat(150));
        station.source_record_id = Some("R".repeat(150));
        station.network_type = Some("N".repeat(40));
        station.location_name = Some("L".repeat(300));
        station.source_dataset = Some("A".repeat(150));
        station.source_file = Some("F".repeat(300));
        station.source_license = Some("L".repeat(80));
        let mut channel = ChannelDraft::new(100_000_000);
        channel.emission_code = Some("E".repeat(25));
        station.channels = vec![channel];
        let mut source = SourceDraft::new(SourceType::Airport, serde_json::json!({}));
        source.source_record_id = Some("R".repeat(150));
        source.source_dataset = Some("A".repeat(150));
        source.source_file = Some("F".repeat(300));
        source.source_license = Some("L".repeat(80));

        let mut warnings = Vec::new();
        sanitize_station_limits(&mut station, &mut warnings);
        sanitize_source_limits(&mut source, &mut warnings);

        assert!(station.callsign.is_none());
        assert!(station.permit_status.is_none());
        assert!(station.station_name.as_ref().unwrap().chars().count() <= STATION_NAME_MAX_CHARS);
        assert!(station.location_name.as_ref().unwrap().chars().count() <= LOCATION_NAME_MAX_CHARS);
        assert!(station.permit_number.as_ref().unwrap().chars().count() <= PERMIT_NUMBER_MAX_CHARS);
        assert!(
            station.source_record_id.as_ref().unwrap().chars().count()
                <= SOURCE_RECORD_ID_MAX_CHARS
        );
        assert!(station.network_type.as_ref().unwrap().chars().count() <= NETWORK_TYPE_MAX_CHARS);
        assert!(
            station.channels[0]
                .emission_code
                .as_ref()
                .unwrap()
                .chars()
                .count()
                <= EMISSION_CODE_MAX_CHARS
        );
        assert!(
            station.source_dataset.as_ref().unwrap().chars().count() <= SOURCE_DATASET_MAX_CHARS
        );
        assert!(station.source_file.as_ref().unwrap().chars().count() <= SOURCE_FILE_MAX_CHARS);
        assert!(
            station.source_license.as_ref().unwrap().chars().count() <= SOURCE_LICENSE_MAX_CHARS
        );
        assert!(
            source.source_record_id.as_ref().unwrap().chars().count() <= SOURCE_RECORD_ID_MAX_CHARS
        );
        assert!(
            source.source_dataset.as_ref().unwrap().chars().count() <= SOURCE_DATASET_MAX_CHARS
        );
        assert!(source.source_file.as_ref().unwrap().chars().count() <= SOURCE_FILE_MAX_CHARS);
        assert!(
            source.source_license.as_ref().unwrap().chars().count() <= SOURCE_LICENSE_MAX_CHARS
        );
        assert!(warnings.iter().any(|warning| warning.contains("callsign")));
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains("decision type"))
        );
        assert!(warnings.len() >= 8, "warnings: {warnings:?}");
    }
}
