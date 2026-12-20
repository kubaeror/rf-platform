//! Offline `network-performance-import` CLI for M-Lab NDT and Ookla Open Data.
//!
//! Reads aggregate CSV/JSON rows from a local file and writes them through
//! `worker_runtime::network_perf`. No HTTP is performed.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::Parser;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use worker_runtime::network_perf::{PerfImportFormat, PerfImportOptions, import_performance};
use worker_runtime::network_refs::ImportSummary;

#[derive(Debug, Parser)]
#[command(
    name = "network-performance-import",
    version,
    about = "Offline import for aggregate M-Lab/Ookla network performance samples"
)]
struct Cli {
    #[arg(long)]
    source: String,
    #[arg(long, value_enum)]
    format: PerfImportFormat,
    #[arg(long)]
    file: PathBuf,
    #[arg(long)]
    dataset_name: String,
    #[arg(long)]
    dataset_version: Option<String>,
    #[arg(long)]
    dry_run: bool,
}

#[tokio::main]
async fn main() -> ExitCode {
    let _ = dotenvy::dotenv();

    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let code = error.exit_code();
            let _ = error.print();
            return if code == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            };
        }
    };

    match run(cli).await {
        Ok(summary) => match serde_json::to_string(&summary) {
            Ok(json) => {
                println!("{json}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("cannot serialize import summary: {error}");
                ExitCode::from(1)
            }
        },
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::from(1)
        }
    }
}

fn read_file(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).with_context(|| format!("cannot read input file {}", path.display()))
}

async fn connect(database_url: &str) -> Result<PgPool> {
    PgPoolOptions::new()
        .max_connections(2)
        .connect(database_url)
        .await
        .context("cannot connect to database")
}

async fn run(cli: Cli) -> Result<ImportSummary> {
    let source = cli.source.trim().to_ascii_uppercase();
    if !matches!(source.as_str(), "MLAB_NDT" | "OOKLA_OPEN") {
        bail!("unsupported performance source");
    }
    let database_url = std::env::var("DATABASE_URL")
        .context("DATABASE_URL must be set for network-performance-import")?;
    let bytes = read_file(&cli.file)?;
    let pool = connect(&database_url).await?;
    let options = PerfImportOptions {
        source_key: &source,
        format: cli.format,
        dataset_name: &cli.dataset_name,
        dataset_version: cli.dataset_version.as_deref(),
        dry_run: cli.dry_run,
    };
    import_performance(&pool, options, &bytes).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_parse_name_is_network_performance_import() {
        let command = Cli::command();
        assert_eq!(command.get_name(), "network-performance-import");
    }

    #[test]
    fn cli_parses_required_performance_import_flags() {
        let cli = Cli::try_parse_from([
            "network-performance-import",
            "--source",
            "MLAB_NDT",
            "--format",
            "csv",
            "--file",
            "/tmp/mlab_samples.csv",
            "--dataset-name",
            "mlab-synthetic",
        ])
        .expect("valid cli");
        assert_eq!(cli.source, "MLAB_NDT");
        assert_eq!(cli.format, PerfImportFormat::Csv);
        assert_eq!(cli.file, PathBuf::from("/tmp/mlab_samples.csv"));
        assert_eq!(cli.dataset_name, "mlab-synthetic");
        assert!(cli.dataset_version.is_none());
        assert!(!cli.dry_run);
    }

    #[test]
    fn cli_parses_optional_version_and_dry_run() {
        let cli = Cli::try_parse_from([
            "network-performance-import",
            "--source",
            "OOKLA_OPEN",
            "--format",
            "json",
            "--file",
            "/tmp/ookla_mobile.json",
            "--dataset-name",
            "ookla-synthetic",
            "--dataset-version",
            "2026-Q1",
            "--dry-run",
        ])
        .expect("valid optional cli");
        assert_eq!(cli.format, PerfImportFormat::Json);
        assert_eq!(cli.dataset_version.as_deref(), Some("2026-Q1"));
        assert!(cli.dry_run);
    }

    #[test]
    fn cli_rejects_unknown_format_or_missing_required_flags() {
        assert!(
            Cli::try_parse_from([
                "network-performance-import",
                "--source",
                "MLAB_NDT",
                "--format",
                "xml",
                "--file",
                "/tmp/x",
                "--dataset-name",
                "x",
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from([
                "network-performance-import",
                "--source",
                "MLAB_NDT",
                "--file",
                "/tmp/x",
                "--dataset-name",
                "x",
            ])
            .is_err()
        );
    }
}
