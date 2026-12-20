//! Source identifiers shared by discovery, parsing, and reporting.

pub mod airport;
pub mod amateur;
pub mod broadcast;
pub mod gsm;
pub mod pkp;
pub mod pwp;
pub mod radiolink;
pub mod registry;
pub mod rrl;
pub mod tv;

use chrono::Utc;
use clap::ValueEnum;

use crate::archive::RawArchive;
use crate::dane::{DiscoveryOutcome, Snapshot};
use crate::drafts::{ParseContext, ParseResult};
use crate::error::Result;
use crate::pipeline::IngestContext;

/// Ingestor data sources.
///
/// `SourceArg` is the command-line spelling of a source; `Source` is the
/// domain value used by the pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    Rrl,
    Radiolink,
    Pwp,
    BroadcastRadio,
    BroadcastTv,
    Amateur,
    Airport,
    Gsm,
    Pkp,
    Registry,
}

/// Command-line value for a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, ValueEnum)]
pub enum SourceArg {
    Rrl,
    Radiolink,
    Pwp,
    Radio,
    Tv,
    Amateur,
    Airport,
    Gsm,
    Pkp,
    Registry,
}

impl Source {
    /// Stable source identifier used in the database and S3 layout.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rrl => "RRL",
            Self::Radiolink => "RADIOLINK",
            Self::Pwp => "PWP",
            Self::BroadcastRadio => "BROADCAST_RADIO",
            Self::BroadcastTv => "BROADCAST_TV",
            Self::Amateur => "AMATEUR",
            Self::Airport => "AIRPORT",
            Self::Gsm => "GSM",
            Self::Pkp => "PKP",
            Self::Registry => "REGISTRY",
        }
    }

    /// Reports whether raw snapshots may be persisted to the object archive.
    ///
    /// Amateur source ZIPs contain personal data and are intentionally not
    /// archived; their parsed, sanitized records and provenance are retained.
    pub fn archives_raw(self) -> bool {
        !matches!(self, Self::Amateur)
    }

    /// Map a command-line source value to its domain source.
    pub fn from_arg(arg: SourceArg) -> Self {
        match arg {
            SourceArg::Rrl => Self::Rrl,
            SourceArg::Radiolink => Self::Radiolink,
            SourceArg::Pwp => Self::Pwp,
            SourceArg::Radio => Self::BroadcastRadio,
            SourceArg::Tv => Self::BroadcastTv,
            SourceArg::Amateur => Self::Amateur,
            SourceArg::Airport => Self::Airport,
            SourceArg::Gsm => Self::Gsm,
            SourceArg::Pkp => Self::Pkp,
            SourceArg::Registry => Self::Registry,
        }
    }

    /// Every source in canonical order.
    pub fn all() -> &'static [Source] {
        &ALL
    }

    /// dane.gov.pl dataset identifier, if this source is published there.
    ///
    /// Airport and registry documents come from the UKE BIP pages and PKP
    /// data comes from PLK, so those sources return `None`.
    pub fn dane_dataset_id(self) -> Option<&'static str> {
        match self {
            Self::Rrl => Some("1070"),
            Self::Radiolink => Some("1066"),
            Self::Pwp => Some("940"),
            Self::BroadcastRadio => Some("723"),
            Self::BroadcastTv => Some("994"),
            Self::Amateur => Some("1051"),
            Self::Gsm => Some("1075"),
            Self::Airport | Self::Pkp | Self::Registry => None,
        }
    }

    /// File format published for this source.
    pub fn format(self) -> &'static str {
        match self {
            Self::Rrl
            | Self::Radiolink
            | Self::Pwp
            | Self::BroadcastRadio
            | Self::BroadcastTv
            | Self::Amateur
            | Self::Gsm => "zip",
            Self::Airport | Self::Registry => "pdf",
            Self::Pkp => "xlsx",
        }
    }

    /// Discovers the snapshots published for this source using `fetch_cache`.
    pub async fn discover(self, ctx: &IngestContext) -> Result<DiscoveryOutcome> {
        match self {
            Self::Rrl => rrl::discover(ctx).await,
            Self::Radiolink => radiolink::discover(ctx).await,
            Self::Pwp => pwp::discover(ctx).await,
            Self::BroadcastRadio => broadcast::discover(ctx).await,
            Self::BroadcastTv => tv::discover(ctx).await,
            Self::Amateur => amateur::discover(ctx).await,
            Self::Airport => airport::discover(ctx).await,
            Self::Gsm => gsm::discover(ctx).await,
            Self::Pkp => pkp::discover(ctx).await,
            Self::Registry => registry::discover(ctx).await,
        }
    }

    /// Unconditional discovery fallback when a 304 cannot be mapped back to a
    /// previously successful snapshot.
    pub async fn discover_fresh(self, ctx: &IngestContext) -> Result<Vec<Snapshot>> {
        match self {
            Self::Rrl => rrl::discover_fresh(ctx).await,
            Self::Radiolink => radiolink::discover_fresh(ctx).await,
            Self::Pwp => pwp::discover_fresh(ctx).await,
            Self::BroadcastRadio => broadcast::discover_fresh(ctx).await,
            Self::BroadcastTv => tv::discover_fresh(ctx).await,
            Self::Amateur => amateur::discover_fresh(ctx).await,
            Self::Airport => airport::discover_fresh(ctx).await,
            Self::Gsm => gsm::discover_fresh(ctx).await,
            Self::Pkp => pkp::discover_fresh(ctx).await,
            Self::Registry => registry::discover_fresh(ctx).await,
        }
    }

    /// Parses one downloaded snapshot with the source's parser.
    pub fn parse(self, archive: &RawArchive, ctx: &IngestContext) -> Result<ParseResult> {
        let parse_ctx = ParseContext {
            snapshot: archive.snapshot.clone(),
            now: Utc::now(),
            limit: ctx.options.limit,
            skip_invalid: ctx.options.skip_invalid,
            pdf_limits: ctx.config.pdf_limits(),
        };

        match self {
            Self::Rrl => rrl::parse(archive, &parse_ctx),
            Self::Radiolink => radiolink::parse(archive, &parse_ctx),
            Self::Pwp => pwp::parse(archive, &parse_ctx),
            Self::BroadcastRadio => broadcast::parse(archive, &parse_ctx),
            Self::BroadcastTv => tv::parse(archive, &parse_ctx),
            Self::Amateur => amateur::parse(archive, &parse_ctx),
            Self::Airport => airport::parse(archive, &parse_ctx),
            Self::Gsm => gsm::parse(archive, &parse_ctx),
            Self::Pkp => pkp::parse(archive, &parse_ctx),
            Self::Registry => registry::parse(archive, &parse_ctx),
        }
    }
}

const ALL: [Source; 10] = [
    Source::Rrl,
    Source::Radiolink,
    Source::Pwp,
    Source::BroadcastRadio,
    Source::BroadcastTv,
    Source::Amateur,
    Source::Gsm,
    Source::Airport,
    Source::Registry,
    Source::Pkp,
];
