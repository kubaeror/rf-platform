//! Live source identifiers, dispatch, and per-source stubs.
//!
//! Tasks 3–6 replace each inline `run_once` stub with a real module.

use std::time::Duration;

use anyhow::bail;

use crate::RunStats;
use crate::config::Config;
use crate::context::WorkerContext;

/// A live feed owned by one worker task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceKind {
    BrandMeister,
    FmPoland,
    SondeHub,
    WebSdr,
}

const ALL_SOURCES: &[SourceKind] = &[
    SourceKind::BrandMeister,
    SourceKind::FmPoland,
    SourceKind::SondeHub,
    SourceKind::WebSdr,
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
            other => bail!(
                "unknown live source {other:?}; expected one of: \
                 brandmeister, fm-poland, sondehub, web-sdr"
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
        }
    }

    /// Interval reported in `worker_heartbeats.expected_interval_secs`.
    ///
    /// SondeHub reports on a 120 s cadence even though reconnects are capped at
    /// 60 s, so a brief reconnect does not look like a stalled worker.
    pub fn expected_interval(self, config: &Config) -> Duration {
        match self {
            Self::SondeHub => Duration::from_secs(120),
            _ => self.interval(config),
        }
    }

    /// Upper bound for error backoff.
    pub fn backoff_cap(self, config: &Config) -> Duration {
        match self {
            Self::SondeHub => config.sondehub_max_reconnect,
            _ => Duration::from_secs(900),
        }
    }
}

/// Dispatch a single run of `kind`.
pub async fn run_source(kind: SourceKind, ctx: &WorkerContext) -> anyhow::Result<RunStats> {
    match kind {
        SourceKind::BrandMeister => brandmeister::run_once(ctx).await,
        SourceKind::FmPoland => fm_poland::run_once(ctx).await,
        SourceKind::SondeHub => sondehub::run_once(ctx).await,
        SourceKind::WebSdr => web_sdr::run_once(ctx).await,
    }
}

/// Placeholder until the BrandMeister source lands.
pub mod brandmeister {
    use crate::RunStats;
    use crate::context::WorkerContext;

    pub async fn run_once(_ctx: &WorkerContext) -> anyhow::Result<RunStats> {
        Ok(RunStats::default())
    }
}

/// Placeholder until the FM Poland source lands.
pub mod fm_poland {
    use crate::RunStats;
    use crate::context::WorkerContext;

    pub async fn run_once(_ctx: &WorkerContext) -> anyhow::Result<RunStats> {
        Ok(RunStats::default())
    }
}

/// Placeholder until the SondeHub source lands.
pub mod sondehub {
    use crate::RunStats;
    use crate::context::WorkerContext;

    pub async fn run_once(_ctx: &WorkerContext) -> anyhow::Result<RunStats> {
        Ok(RunStats::default())
    }
}

/// Placeholder until the WebSDR source lands.
pub mod web_sdr {
    use crate::RunStats;
    use crate::context::WorkerContext;

    pub async fn run_once(_ctx: &WorkerContext) -> anyhow::Result<RunStats> {
        Ok(RunStats::default())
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
        let error = SourceKind::from_str("aprs").expect_err("unknown source");
        assert!(error.to_string().contains("unknown live source"));
    }

    #[test]
    fn all_sources_are_unique() {
        let mut names: Vec<&str> = SourceKind::all().iter().map(|kind| kind.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), SourceKind::all().len());
        assert_eq!(names.len(), 4);
    }
}
