//! Command-line interface.

use std::path::PathBuf;

use chrono::NaiveDate;
use clap::{Args, Parser, Subcommand};

use crate::progress::{DEFAULT_BATCH_SIZE, MAX_BATCH_SIZE};
use crate::sources::SourceArg;

/// UKE data ingestor.
#[derive(Debug, Parser)]
#[command(name = "uke-ingestor", version, about)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

/// Ingestor subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Discover, fetch, parse, and write source snapshots.
    Run(RunArgs),
    /// Print the supported sources and their dataset identifiers.
    Sources,
    /// Seed the PKP reference channel list.
    SeedReference(SeedReferenceArgs),
}

/// Arguments for `run`.
#[derive(Debug, Args)]
pub struct RunArgs {
    /// Source to ingest; may be repeated or comma-separated.
    #[arg(long, value_delimiter = ',', conflicts_with = "all")]
    pub source: Vec<SourceArg>,

    /// Ingest every source.
    #[arg(long, conflicts_with = "source")]
    pub all: bool,

    /// Ingest a single snapshot date (YYYY-MM-DD).
    #[arg(long)]
    pub snapshot: Option<NaiveDate>,

    /// Fetch, parse, and validate without writing to the database or archive.
    #[arg(long)]
    pub dry_run: bool,

    /// Re-ingest snapshots that already succeeded.
    #[arg(long)]
    pub force: bool,

    /// Stop after this many source rows.
    #[arg(long)]
    pub limit: Option<usize>,

    /// Read snapshots from this directory instead of downloading them.
    #[arg(long)]
    pub fixture_dir: Option<PathBuf>,

    /// Continue after validation and parse issues.
    #[arg(long)]
    pub skip_invalid: bool,

    /// Stop at the first source failure.
    #[arg(long)]
    pub fail_fast: bool,

    /// Maksymalna liczba wierszy w jednym batchu zapisu.
    #[arg(
        long,
        default_value_t = DEFAULT_BATCH_SIZE as u16,
        value_parser = clap::value_parser!(u16).range(1..=(MAX_BATCH_SIZE as i64))
    )]
    pub batch_size: u16,
}

/// Arguments for `seed-reference`.
#[derive(Debug, Args)]
pub struct SeedReferenceArgs {
    /// Reference CSV file to load.
    #[arg(long)]
    pub file: PathBuf,
}
