//! UKE DVB-T/T2 permit adapter (Phase C11b).
//!
//! This is the DVB profile wrapper around the shared [`super::uke_broadcast`]
//! engine. The engine discovers the dataset 994 ZIP, parses the CP1250 `_r`
//! and `_h` CSVs, merges the decision timeline and upserts the broadcast
//! tables. MUX8 stays a 7 MHz VHF `DVB-T/T2` multiplex; 5G Broadcast is stored
//! with `standard = '5G_BROADCAST'` for the API/UI layer to exclude.

use anyhow::Result;
use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgPool;

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;

use super::uke_broadcast::{self, BroadcastProfile, DVB_PROFILE};

/// The shared engine profile pinned to the UKE DVB-T/T2 source.
pub const PROFILE: BroadcastProfile = DVB_PROFILE;

pub const SOURCE: &str = PROFILE.source_key;
pub const LICENSE: &str = PROFILE.license;
pub const ATTRIBUTION: &str = PROFILE.attribution;
pub const RESOURCES_URL: &str = PROFILE.resources_url;

pub use super::uke_broadcast::{
    MergedSnapshot, MultiplexDraft, NetworkDraft, ParseReport, PermitRow as DvbRow, SiteDraft,
    TransmitterDraft, UkeResource as DvbResource, normalize_voivodeship,
};

/// Parses one CP1250 UKE DVB CSV (`_r` or `_h`).
pub fn parse_csv(bytes: &[u8]) -> Result<ParseReport> {
    uke_broadcast::parse_csv(bytes, &PROFILE)
}

/// Parses the DVB ZIP and returns the merged snapshot.
pub fn parse_zip(bytes: &[u8], as_of: NaiveDate) -> Result<MergedSnapshot> {
    uke_broadcast::parse_zip(bytes, as_of, &PROFILE)
}

/// Selects the newest matching DVB ZIP resource from the dane.gov.pl body.
pub fn select_latest_resource(body: &[u8]) -> Result<DvbResource> {
    uke_broadcast::select_latest_resource(body, &PROFILE)
}

/// Merges parsed `_r` and `_h` rows into the current DVB view.
pub fn merge_reports(reports: &[ParseReport], as_of: NaiveDate) -> Result<MergedSnapshot> {
    uke_broadcast::merge_reports(reports, as_of, &PROFILE)
}

/// Discovers the latest DVB ZIP, parses it and syncs the broadcast tables.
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
