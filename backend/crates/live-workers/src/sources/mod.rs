//! Live source identifiers, dispatch, and per-source modules.
//!
//! Each module owns one feed's fetch, parse, and write path.

use std::time::Duration;

use anyhow::bail;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use sha2::{Digest, Sha256};

use crate::RunStats;
use crate::config::Config;
use crate::context::WorkerContext;

pub mod aprs;
pub mod brandmeister;
pub mod fm_poland;
pub mod mesh;
pub mod sondehub;
pub mod web_sdr;

/// A live feed owned by one worker task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceKind {
    BrandMeister,
    FmPoland,
    SondeHub,
    WebSdr,
    Aprs,
    Meshtastic,
    MeshCore,
}

const ALL_SOURCES: &[SourceKind] = &[
    SourceKind::BrandMeister,
    SourceKind::FmPoland,
    SourceKind::SondeHub,
    SourceKind::WebSdr,
    SourceKind::Aprs,
    SourceKind::Meshtastic,
    SourceKind::MeshCore,
];

impl SourceKind {
    /// Every supported source, in run order.
    pub fn all() -> &'static [SourceKind] {
        ALL_SOURCES
    }

    /// Stable source name used in the CLI, heartbeat rows, and advisory locks.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BrandMeister => "brandmeister",
            Self::FmPoland => "fm-poland",
            Self::SondeHub => "sondehub",
            Self::WebSdr => "web-sdr",
            Self::Aprs => "aprs",
            Self::Meshtastic => "meshtastic",
            Self::MeshCore => "meshcore",
        }
    }

    /// Parse a source name. Underscore aliases are accepted for environment
    /// variables and older scripts.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> anyhow::Result<Self> {
        match value.trim() {
            "brandmeister" => Ok(Self::BrandMeister),
            "fm-poland" | "fm_poland" => Ok(Self::FmPoland),
            "sondehub" => Ok(Self::SondeHub),
            "web-sdr" | "web_sdr" | "websdr" => Ok(Self::WebSdr),
            "aprs" => Ok(Self::Aprs),
            "meshtastic" => Ok(Self::Meshtastic),
            "meshcore" => Ok(Self::MeshCore),
            other => bail!(
                "unknown live source {other:?}; expected one of: \
                 brandmeister, fm-poland, sondehub, web-sdr, aprs, meshtastic, meshcore"
            ),
        }
    }

    /// Poll or restart interval for this source.
    pub fn interval(self, config: &Config) -> Duration {
        match self {
            Self::BrandMeister => config.brandmeister_interval,
            Self::FmPoland => config.fm_poland_interval,
            Self::SondeHub => config.sondehub_max_reconnect,
            Self::WebSdr => config.web_sdr_interval,
            Self::Aprs => config.aprs_max_reconnect,
            Self::Meshtastic => config.meshtastic_interval,
            Self::MeshCore => config.meshcore_interval,
        }
    }

    /// Interval reported in `worker_heartbeats.expected_interval_secs`.
    ///
    /// SondeHub reports on a 120 s cadence even though reconnects are capped at
    /// 60 s, so a brief reconnect does not look like a stalled worker.
    pub fn expected_interval(self, config: &Config) -> Duration {
        match self {
            Self::SondeHub => Duration::from_secs(120),
            Self::Aprs => Duration::from_secs(60),
            _ => self.interval(config),
        }
    }

    /// Upper bound for error backoff.
    pub fn backoff_cap(self, config: &Config) -> Duration {
        match self {
            Self::SondeHub => config.sondehub_max_reconnect,
            Self::Aprs => config.aprs_max_reconnect,
            _ => Duration::from_secs(900),
        }
    }
}

/// Default backoff before a failed HTTP source is retried when the upstream
/// does not send a usable `Retry-After`.
pub(crate) const DEFAULT_ERROR_BACKOFF_SECS: i64 = 300;

/// Earliest allowed retry after an HTTP/parse/processing error.
pub(crate) fn next_allowed_at(
    now: DateTime<Utc>,
    retry_after: Option<&str>,
    fallback_secs: i64,
) -> DateTime<Utc> {
    fetch_runtime::policy::parse_retry_after(retry_after, now)
        .filter(|next| *next > now)
        .unwrap_or_else(|| now + ChronoDuration::seconds(fallback_secs))
}

/// Lower-case hex SHA-256 of raw response bytes for `fetch_cache`.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Dispatch a single run of `kind`.
pub async fn run_source(kind: SourceKind, ctx: &WorkerContext) -> anyhow::Result<RunStats> {
    match kind {
        SourceKind::BrandMeister => brandmeister::run_once(ctx).await,
        SourceKind::FmPoland => fm_poland::run_once(ctx).await,
        SourceKind::SondeHub => sondehub::run_once(ctx).await,
        SourceKind::WebSdr => web_sdr::run_once(ctx).await,
        SourceKind::Aprs => aprs::run_once(ctx).await,
        SourceKind::Meshtastic => mesh::run_meshtastic(ctx).await,
        SourceKind::MeshCore => mesh::run_meshcore(ctx).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_kind_round_trips_through_names() {
        for kind in SourceKind::all() {
            assert_eq!(
                SourceKind::from_str(kind.as_str()).expect("known source"),
                *kind
            );
        }
    }

    #[test]
    fn source_kind_accepts_underscore_aliases() {
        assert_eq!(
            SourceKind::from_str("fm_poland").expect("alias"),
            SourceKind::FmPoland
        );
        assert_eq!(
            SourceKind::from_str("web_sdr").expect("alias"),
            SourceKind::WebSdr
        );
    }

    #[test]
    fn source_kind_rejects_unknown_names() {
        let error = SourceKind::from_str("unknown").expect_err("unknown source");
        assert!(error.to_string().contains("unknown live source"));
    }

    #[test]
    fn all_sources_are_unique() {
        let mut names: Vec<&str> = SourceKind::all().iter().map(|kind| kind.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), SourceKind::all().len());
        assert_eq!(names.len(), 7);
    }
}
