//! UKE DAB+ permit adapter (Phase C11a).
//!
//! This is the DAB profile wrapper around the shared [`super::uke_broadcast`]
//! engine. The engine discovers the dataset 723 ZIP, parses the CP1250 `_r`
//! and `_h` CSVs, merges the decision timeline and upserts the broadcast
//! tables. The C11a public surface is kept unchanged for callers and tests.

use anyhow::Result;
use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgPool;

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;

use super::uke_broadcast::{self, BroadcastProfile, DAB_PROFILE};

/// The shared engine profile pinned to the UKE DAB+ source.
pub const PROFILE: BroadcastProfile = DAB_PROFILE;

/// C11a source constants kept for drop-in compatibility; the profile is the
/// source of truth.
pub const SOURCE: &str = PROFILE.source_key;
pub const LICENSE: &str = PROFILE.license;
pub const ATTRIBUTION: &str = PROFILE.attribution;
pub const RESOURCES_URL: &str = PROFILE.resources_url;

pub use super::uke_broadcast::{
    MergedSnapshot, MultiplexDraft, NetworkDraft, ParseReport, PermitRow as DabRow, SiteDraft,
    TransmitterDraft, UkeResource as DabResource, normalize_voivodeship,
};

/// Parses one CP1250 UKE DAB CSV (`_r` or `_h`).
pub fn parse_csv(bytes: &[u8]) -> Result<ParseReport> {
    uke_broadcast::parse_csv(bytes, &PROFILE)
}

/// Parses the DAB ZIP and returns the merged snapshot.
pub fn parse_zip(bytes: &[u8], as_of: NaiveDate) -> Result<MergedSnapshot> {
    uke_broadcast::parse_zip(bytes, as_of, &PROFILE)
}

/// Selects the newest matching DAB ZIP resource from the dane.gov.pl body.
pub fn select_latest_resource(body: &[u8]) -> Result<DabResource> {
    uke_broadcast::select_latest_resource(body, &PROFILE)
}

/// Merges parsed `_r` and `_h` rows into the current DAB view.
pub fn merge_reports(reports: &[ParseReport], as_of: NaiveDate) -> Result<MergedSnapshot> {
    uke_broadcast::merge_reports(reports, as_of, &PROFILE)
}

/// Discovers the latest DAB ZIP, parses it and syncs the broadcast tables.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    uke_broadcast::run(pool, policy, &PROFILE).await
}

/// Testable worker entry point with an injected clock.
pub async fn run_at(
    pool: &PgPool,
    policy: &SourcePolicy,
    now: DateTime<Utc>,
) -> Result<Option<RunStats>> {
    uke_broadcast::run_at(pool, policy, now, &PROFILE).await
}
