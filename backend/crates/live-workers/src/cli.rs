//! Command-line interface for the live workers.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::sources::SourceKind;

/// Live feed workers for the RF platform.
#[derive(Debug, Parser)]
#[command(name = "live-workers", version, about)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

/// Worker subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Run one or more live source tasks.
    Run(RunArgs),
    /// Seed the curated WebSDR receiver list from a CSV file.
    SeedWebsdr(SeedWebsdrArgs),
    /// Import an approved KiwiSDR directory snapshot. Imported rows are staged
    /// inactive for admin review; this command never scrapes a directory.
    ImportWebsdr(ImportWebsdrArgs),
}

/// Arguments for `run`.
#[derive(Debug, Args)]
pub struct RunArgs {
    /// Source to run; defaults to every source.
    #[arg(long, value_enum, default_value_t = SourceSelection::All)]
    pub source: SourceSelection,

    /// Run each selected source once and exit.
    #[arg(long)]
    pub once: bool,
}

/// `--source` value, including the `all` convenience option.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SourceSelection {
    All,
    #[value(name = "brandmeister")]
    BrandMeister,
    #[value(name = "fm-poland")]
    FmPoland,
    #[value(name = "sondehub")]
    SondeHub,
    #[value(name = "web-sdr")]
    WebSdr,
    #[value(name = "aprs")]
    Aprs,
    #[value(name = "meshtastic")]
    Meshtastic,
    #[value(name = "meshcore")]
    MeshCore,
}

impl SourceSelection {
    /// Expand the selection to concrete sources.
    pub fn kinds(self) -> Vec<SourceKind> {
        match self {
            Self::All => SourceKind::all().to_vec(),
            Self::BrandMeister => vec![SourceKind::BrandMeister],
            Self::FmPoland => vec![SourceKind::FmPoland],
            Self::SondeHub => vec![SourceKind::SondeHub],
            Self::WebSdr => vec![SourceKind::WebSdr],
            Self::Aprs => vec![SourceKind::Aprs],
            Self::Meshtastic => vec![SourceKind::Meshtastic],
            Self::MeshCore => vec![SourceKind::MeshCore],
        }
    }
}

/// Arguments for `seed-websdr`.
#[derive(Debug, Args)]
pub struct SeedWebsdrArgs {
    /// CSV file with `name,url,lat,lon,location_name,bands`.
    #[arg(long)]
    pub file: PathBuf,
}

/// Arguments for `import-websdr`.
#[derive(Debug, Args)]
pub struct ImportWebsdrArgs {
    /// Approved/curated KiwiSDR directory snapshot (JSON).
    #[arg(long)]
    pub file: PathBuf,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_defaults_to_all_sources() {
        let cli = Cli::try_parse_from(["live-workers", "run"]).expect("parse");
        let Command::Run(args) = cli.command else {
            panic!("expected run");
        };
        assert_eq!(args.source, SourceSelection::All);
        assert_eq!(args.source.kinds(), SourceKind::all());
        assert!(!args.once);
    }

    #[test]
    fn run_parses_source_and_once() {
        let cli = Cli::try_parse_from(["live-workers", "run", "--source", "fm-poland", "--once"])
            .expect("parse");
        let Command::Run(args) = cli.command else {
            panic!("expected run");
        };
        assert_eq!(args.source, SourceSelection::FmPoland);
        assert_eq!(args.source.kinds(), vec![SourceKind::FmPoland]);
        assert!(args.once);
    }

    #[test]
    fn seed_websdr_requires_a_file() {
        let cli = Cli::try_parse_from(["live-workers", "seed-websdr", "--file", "receivers.csv"])
            .expect("parse");
        let Command::SeedWebsdr(args) = cli.command else {
            panic!("expected seed-websdr");
        };
        assert_eq!(args.file, PathBuf::from("receivers.csv"));
    }

    #[test]
    fn run_accepts_aprs_source() {
        let cli = Cli::try_parse_from(["live-workers", "run", "--source", "aprs"]).expect("parse");
        let Command::Run(args) = cli.command else {
            panic!("expected run");
        };
        assert_eq!(args.source, SourceSelection::Aprs);
        assert_eq!(args.source.kinds(), vec![SourceKind::Aprs]);
    }

    #[test]
    fn run_accepts_mesh_sources() {
        for (name, expected) in [
            ("meshtastic", SourceKind::Meshtastic),
            ("meshcore", SourceKind::MeshCore),
        ] {
            let cli =
                Cli::try_parse_from(["live-workers", "run", "--source", name]).expect("parse");
            let Command::Run(args) = cli.command else {
                panic!("expected run");
            };
            assert_eq!(args.source.kinds(), vec![expected]);
        }
    }

    #[test]
    fn rejects_unknown_sources() {
        assert!(Cli::try_parse_from(["live-workers", "run", "--source", "unknown"]).is_err());
    }
}
