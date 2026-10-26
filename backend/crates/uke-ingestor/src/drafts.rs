//! Shared row and draft types passed between parsers and the database writer.
//!
//! Task 6 extends this module with the station accumulator. The types here stay
//! plain so parser modules and tests can build them directly.

use chrono::NaiveDate;
use core_models::models::{SourceDraft, StationDraft};

/// A station draft together with the source records that produced it.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedStation {
    pub station: StationDraft,
    pub sources: Vec<SourceDraft>,
}

/// A non-fatal problem found while parsing a source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseIssue {
    pub file: String,
    pub row: usize,
    pub message: String,
}

/// Row counters for one ingest run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunCounts {
    pub rows_read: usize,
    pub inserted: usize,
    pub updated: usize,
    pub expired: usize,
}

impl RunCounts {
    /// Adds another set of counts into this one.
    pub fn add(&mut self, other: Self) {
        self.rows_read += other.rows_read;
        self.inserted += other.inserted;
        self.updated += other.updated;
        self.expired += other.expired;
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
