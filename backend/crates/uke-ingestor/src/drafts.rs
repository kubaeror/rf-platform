//! Shared row and draft types passed between parsers and the database writer.
//!
//! Task 6 extends this module with the station accumulator. The types here stay
//! plain so parser modules and tests can build them directly.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use core_models::dedup::deduplicate_sources;
use core_models::keys::{business_key, channel_key, channel_row_hash, station_row_hash};
use core_models::models::{
    ChannelDraft, NetworkSiteDraft, RegistryEntryDraft, SourceDraft, StationDraft,
};

use crate::dane::Snapshot;
use crate::pdf::PdfLimits;

/// Run-scoped inputs a parser needs that are not part of the raw archive.
///
/// Parsers stay independent of the database and object store: tests and the
/// pipeline build a `ParseContext` directly from a snapshot plus the run
/// options.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseContext {
    /// Snapshot being parsed.
    pub snapshot: Snapshot,
    /// Timestamp recorded as `retrieved_at`/`last_confirmed_at`.
    pub now: DateTime<Utc>,
    /// Stop after this many source rows.
    pub limit: Option<usize>,
    /// Collect row problems as issues instead of failing the parse.
    pub skip_invalid: bool,
    /// Size and time limits used when a PDF entry must be extracted.
    pub pdf_limits: PdfLimits,
}

impl ParseContext {
    /// Builds an unlimited, strict context for one snapshot.
    pub fn new(snapshot: Snapshot, now: DateTime<Utc>) -> Self {
        Self {
            snapshot,
            now,
            limit: None,
            skip_invalid: false,
            pdf_limits: PdfLimits::default(),
        }
    }
}

/// A station draft together with the source records that produced it.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedStation {
    pub station: StationDraft,
    pub sources: Vec<SourceDraft>,
}

/// How a parse issue affects the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueSeverity {
    /// The row was retained; the issue is informational and never blocks.
    Warning,
    /// A skipped issue is expected to accompany a dropped row and a non-zero
    /// `rows_skipped`. The pipeline gates strict mode and expiration on the
    /// counter, not on this enum alone.
    Skipped,
}

/// A non-fatal problem found while parsing a source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseIssue {
    pub file: String,
    pub row: usize,
    pub message: String,
    pub severity: IssueSeverity,
}

impl ParseIssue {
    /// Builds a warning: the row was kept despite the problem.
    pub fn warning(file: impl Into<String>, row: usize, message: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            row,
            message: message.into(),
            severity: IssueSeverity::Warning,
        }
    }

    /// Builds a skipped-row issue: the row was dropped.
    pub fn skipped(file: impl Into<String>, row: usize, message: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            row,
            message: message.into(),
            severity: IssueSeverity::Skipped,
        }
    }
}

/// Row counters for one ingest run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunCounts {
    pub rows_read: usize,
    pub rows_skipped: usize,
    pub rows_deduplicated: usize,
    pub inserted: usize,
    pub updated: usize,
    pub expired: usize,
}

impl RunCounts {
    /// Adds another set of counts into this one.
    pub fn add(&mut self, other: Self) {
        self.rows_read += other.rows_read;
        self.rows_skipped += other.rows_skipped;
        self.rows_deduplicated += other.rows_deduplicated;
        self.inserted += other.inserted;
        self.updated += other.updated;
        self.expired += other.expired;
    }
}

/// Parsed rows for one snapshot.
///
/// Every parser returns exactly one variant; the pipeline dispatches on it to
/// the matching accumulator, deduplication, and database writer.
#[derive(Debug, Clone, PartialEq)]
pub enum ParsedData {
    /// Station rows (with their source records).
    Stations(Vec<ParsedStation>),
    /// Mobile network sites.
    NetworkSites(Vec<NetworkSiteDraft>),
    /// Registry entries from the UKE BIP PDFs.
    Registry(Vec<RegistryEntryDraft>),
    /// PKP railway line rows.
    PkpLines(Vec<PkpLineRow>),
    /// PKP GSM-R segment rows.
    PkpGsmR(Vec<PkpGsmRRow>),
    /// Curated reference channel rows.
    Reference(Vec<ReferenceChannelRow>),
}

impl ParsedData {
    /// Number of parsed rows in this variant.
    pub fn len(&self) -> usize {
        match self {
            Self::Stations(rows) => rows.len(),
            Self::NetworkSites(rows) => rows.len(),
            Self::Registry(rows) => rows.len(),
            Self::PkpLines(rows) => rows.len(),
            Self::PkpGsmR(rows) => rows.len(),
            Self::Reference(rows) => rows.len(),
        }
    }

    /// Reports whether this variant contains no rows.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The result of parsing one snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseResult {
    /// Parsed rows.
    pub data: ParsedData,
    /// Number of source rows read, including skipped rows.
    pub rows_read: usize,
    /// Source rows dropped by the parser.
    pub rows_skipped: usize,
    /// Non-fatal problems found while parsing.
    pub issues: Vec<ParseIssue>,
}

impl ParseResult {
    /// Builds a result with no skipped rows or issues.
    pub fn new(data: ParsedData, rows_read: usize) -> Self {
        Self {
            data,
            rows_read,
            rows_skipped: 0,
            issues: Vec::new(),
        }
    }
}

/// One PKP railway line row from the PLK line register.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PkpLineRow {
    pub line_number: String,
    pub name: String,
    pub start_point: Option<String>,
    pub start_km: Option<f64>,
    pub end_point: Option<String>,
    pub end_km: Option<f64>,
    pub notes: Option<String>,
    pub source: Option<String>,
    pub source_url: Option<String>,
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
}

/// One GSM-R segment row from the PLK GSM-R register.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PkpGsmRRow {
    pub line_number: String,
    pub region: Option<String>,
    pub gsm_r_baseline: Option<String>,
    pub start_km: Option<f64>,
    pub end_km: Option<f64>,
    pub notes: Option<String>,
    pub source: Option<String>,
    pub source_url: Option<String>,
}

/// One curated reference channel row.
#[derive(Debug, Clone, PartialEq)]
pub struct ReferenceChannelRow {
    pub channel_group: String,
    pub channel_name: String,
    pub freq_hz: i64,
    pub bandwidth_hz: Option<i32>,
    pub mode: Option<String>,
    pub description: Option<String>,
    /// Optional WKT geometry in EPSG:4326, e.g. `MULTILINESTRING((...))`.
    pub geometry: Option<String>,
    pub line_ids: Vec<String>,
    pub source: Option<String>,
    pub source_url: Option<String>,
    pub license: Option<String>,
    pub confidence: String,
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
}

impl Default for ReferenceChannelRow {
    fn default() -> Self {
        Self {
            channel_group: String::new(),
            channel_name: String::new(),
            freq_hz: 0,
            bandwidth_hz: None,
            mode: None,
            description: None,
            geometry: None,
            line_ids: Vec::new(),
            source: None,
            source_url: None,
            license: None,
            confidence: "MEDIUM".to_string(),
            valid_from: None,
            valid_to: None,
        }
    }
}

/// Accumulates station rows by business key.
///
/// Rows with the same business key are one station. Exact duplicate row hashes
/// only increase `occurrence_count`; differing rows merge their channels. When
/// two channels share a `channel_key` but have different row hashes, the one
/// with the later `valid_to`/`last_seen_snapshot` wins and a conflict is
/// counted. Station metadata comes from the latest row, and the output
/// `occurrence_count` is that selected row's exact-duplicate count (at least
/// 1), not a sum or maximum across different variants.
#[derive(Debug, Default)]
pub struct StationAccumulator {
    groups: Vec<StationGroup>,
    index: HashMap<String, usize>,
    conflict_count: usize,
}

impl StationAccumulator {
    /// Creates an empty accumulator.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds one parsed station row.
    pub fn add(&mut self, parsed: ParsedStation) {
        let ParsedStation { station, sources } = parsed;
        let key = business_key(&station);
        let row_hash = station_row_hash(&station);
        let rank = station_rank(&station);

        let position = match self.index.get(&key) {
            Some(position) => *position,
            None => {
                let position = self.groups.len();
                self.groups
                    .push(StationGroup::new(station.clone(), rank, row_hash.clone()));
                self.index.insert(key, position);
                position
            }
        };

        let group = &mut self.groups[position];
        let occurrence = group
            .occurrence_by_row_hash
            .entry(row_hash.clone())
            .or_insert(0);
        *occurrence = occurrence.saturating_add(station.occurrence_count.max(1));

        if is_later(rank, group.rank) {
            group.rank = rank;
            group.selected_row_hash = row_hash;
            group.station = station.clone();
            group.station.channels.clear();
        }

        self.conflict_count += merge_channels(group, station.channels);
        group.sources.extend(sources);
    }

    /// Returns the number of channel conflicts observed so far.
    pub fn conflict_count(&self) -> usize {
        self.conflict_count
    }

    /// Finishes accumulation and returns one station per business key.
    pub fn finish(self) -> Vec<ParsedStation> {
        self.groups
            .into_iter()
            .map(|group| {
                let mut station = group.station;
                let mut channels: Vec<(String, ChannelDraft)> = group
                    .channels
                    .into_iter()
                    .map(|(key, channel)| (key, channel.channel))
                    .collect();
                channels.sort_by(|left, right| left.0.cmp(&right.0));
                station.channels = channels.into_iter().map(|(_, channel)| channel).collect();

                let occurrence_count = group
                    .occurrence_by_row_hash
                    .get(&group.selected_row_hash)
                    .copied()
                    .unwrap_or(1);
                station.occurrence_count = occurrence_count;

                ParsedStation {
                    station,
                    sources: deduplicate_sources(group.sources),
                }
            })
            .collect()
    }
}

#[derive(Debug)]
struct StationGroup {
    station: StationDraft,
    rank: MetadataRank,
    selected_row_hash: String,
    occurrence_by_row_hash: HashMap<String, u32>,
    channels: HashMap<String, MergedChannel>,
    sources: Vec<SourceDraft>,
}

impl StationGroup {
    fn new(station: StationDraft, rank: MetadataRank, selected_row_hash: String) -> Self {
        Self {
            station,
            rank,
            selected_row_hash,
            occurrence_by_row_hash: HashMap::new(),
            channels: HashMap::new(),
            sources: Vec::new(),
        }
    }
}

#[derive(Debug)]
struct MergedChannel {
    channel: ChannelDraft,
    row_hash: String,
}

type MetadataRank = (Option<NaiveDate>, Option<NaiveDate>);

fn station_rank(station: &StationDraft) -> MetadataRank {
    (station.valid_to, station.last_seen_snapshot)
}

fn channel_rank(channel: &ChannelDraft) -> MetadataRank {
    (channel.valid_to, channel.last_seen_snapshot)
}

/// Returns true when `candidate` is newer than `current`.
///
/// An open-ended `valid_to` is the latest possible date; an unknown
/// `last_seen_snapshot` is the earliest. Ties keep the later input row.
fn is_later(candidate: MetadataRank, current: MetadataRank) -> bool {
    let candidate_valid_to = candidate.0.unwrap_or(NaiveDate::MAX);
    let current_valid_to = current.0.unwrap_or(NaiveDate::MAX);
    if candidate_valid_to != current_valid_to {
        return candidate_valid_to > current_valid_to;
    }

    let candidate_seen = candidate.1.unwrap_or(NaiveDate::MIN);
    let current_seen = current.1.unwrap_or(NaiveDate::MIN);
    candidate_seen >= current_seen
}

/// Merges `channels` into the group, returning the number of conflicts.
fn merge_channels(group: &mut StationGroup, channels: Vec<ChannelDraft>) -> usize {
    let mut conflicts = 0;

    for channel in channels {
        let key = channel_key(&channel);
        let row_hash = channel_row_hash(&channel);
        let rank = channel_rank(&channel);

        let replace = match group.channels.get(&key) {
            None => true,
            Some(existing) => {
                if existing.row_hash != row_hash {
                    conflicts += 1;
                }
                is_later(rank, channel_rank(&existing.channel))
            }
        };

        if replace {
            group
                .channels
                .insert(key, MergedChannel { channel, row_hash });
        }
    }

    conflicts
}
