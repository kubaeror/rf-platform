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

use clap::ValueEnum;

use crate::archive::RawArchive;
use crate::dane::Snapshot;
use crate::drafts::ParseResult;
use crate::error::{IngestError, Result};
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

    /// Discovers the snapshots published for this source.
    ///
    /// Task 17 wires each source's discovery module; until then every source
    /// reports that discovery is not implemented.
    pub async fn discover(self, _ctx: &IngestContext) -> Result<Vec<Snapshot>> {
        Err(IngestError::Config(format!(
            "discovery for {} is not implemented yet",
            self.as_str()
        )))
    }

    /// Parses one downloaded snapshot.
    ///
    /// Task 17 wires each source's parser module; until then every source
    /// reports that parsing is not implemented.
    pub fn parse(self, _archive: &RawArchive, _ctx: &IngestContext) -> Result<ParseResult> {
        Err(IngestError::Config(
            "parser not implemented yet".to_string(),
        ))
    }
}

const ALL: [Source; 10] = [
    Source::Rrl,
    Source::Radiolink,
    Source::Pwp,
    Source::BroadcastRadio,
    Source::BroadcastTv,
    Source::Amateur,
    Source::Airport,
    Source::Gsm,
    Source::Pkp,
    Source::Registry,
];
