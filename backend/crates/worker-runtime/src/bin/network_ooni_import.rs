//! Offline `network-ooni-import` CLI for aggregated OONI anomaly indicators.
//!
//! Reads a local aggregated CSV/JSON export and writes through
//! `worker_runtime::network_ooni_import`. No HTTP is performed.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::Parser;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use worker_runtime::network_ooni_import::{
    OoniImportFormat, OoniImportOptions, SOURCE, ensure_ooni_rows_valid, import_ooni, parse_ooni,
};
use worker_runtime::network_refs::ImportSummary;

#[derive(Debug, Parser)]
#[command(
    name = "network-ooni-import",
    version,
    about = "Offline import for aggregated OONI ANOMALY_INDEX metrics"
)]
struct Cli {
    #[arg(long)]
    source: String,
    #[arg(long, value_enum)]
    format: OoniImportFormat,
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
    if !cli.source.trim().eq_ignore_ascii_case(SOURCE) {
        bail!("unsupported OONI source");
    }
    if cli.dataset_name.trim().is_empty() {
        bail!("dataset_name must not be empty");
    }
    let bytes = read_file(&cli.file)?;
    if cli.dry_run {
        match std::env::var("DATABASE_URL") {
            Ok(database_url) if !database_url.trim().is_empty() => {
                let pool = connect(&database_url).await?;
                return import_ooni(
                    &pool,
                    OoniImportOptions {
                        source_key: SOURCE,
                        format: cli.format,
                        dataset_name: &cli.dataset_name,
                        dataset_version: cli.dataset_version.as_deref(),
                        dry_run: true,
                    },
                    &bytes,
                )
                .await;
            }
            _ => {
                // DB-free dry run: validate and report parsed rows.
                let (rows, issues) = parse_ooni(cli.format, &bytes)?;
                ensure_ooni_rows_valid(&rows, &issues)?;
                return Ok(ImportSummary {
                    accepted: rows.len(),
                    ..Default::default()
                });
            }
        }
    }
    let database_url = std::env::var("DATABASE_URL")
        .context("DATABASE_URL must be set for network-ooni-import")?;
    let pool = connect(&database_url).await?;
    import_ooni(
        &pool,
        OoniImportOptions {
            source_key: SOURCE,
            format: cli.format,
            dataset_name: &cli.dataset_name,
            dataset_version: cli.dataset_version.as_deref(),
            dry_run: false,
        },
        &bytes,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_parse_name_is_network_ooni_import() {
        let command = Cli::command();
        assert_eq!(command.get_name(), "network-ooni-import");
    }

    #[test]
    fn cli_parses_required_ooni_import_flags() {
        let cli = Cli::try_parse_from([
            "network-ooni-import",
            "--source",
            "OONI",
            "--format",
            "csv",
            "--file",
            "/tmp/ooni_metrics.csv",
            "--dataset-name",
            "ooni-synthetic",
        ])
        .expect("valid cli");
        assert_eq!(cli.source, "OONI");
        assert_eq!(cli.format, OoniImportFormat::Csv);
        assert_eq!(cli.file, PathBuf::from("/tmp/ooni_metrics.csv"));
        assert_eq!(cli.dataset_name, "ooni-synthetic");
        assert!(cli.dataset_version.is_none());
        assert!(!cli.dry_run);
    }

    #[test]
    fn cli_parses_json_optional_version_and_dry_run() {
        let cli = Cli::try_parse_from([
            "network-ooni-import",
            "--source",
            "OONI",
            "--format",
            "json",
            "--file",
            "/tmp/ooni_metrics.json",
            "--dataset-name",
            "ooni-synthetic",
            "--dataset-version",
            "2026-12",
            "--dry-run",
        ])
        .expect("valid optional cli");
        assert_eq!(cli.format, OoniImportFormat::Json);
        assert_eq!(cli.dataset_version.as_deref(), Some("2026-12"));
        assert!(cli.dry_run);
    }

    #[test]
    fn cli_rejects_unknown_format_or_missing_required_flags() {
        assert!(
            Cli::try_parse_from([
                "network-ooni-import",
                "--source",
                "OONI",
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
                "network-ooni-import",
                "--source",
                "OONI",
                "--format",
                "csv",
                "--file",
                "/tmp/x",
            ])
            .is_err()
        );
    }
}
