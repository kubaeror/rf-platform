//! Offline `network-bandwidth-import` fallback CLI for World Bank/ITU bandwidth.
//!
//! Reads an offline CSV/JSON export from a local file and writes through
//! `worker_runtime::sources::worldbank_bandwidth`. No HTTP is performed.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Parser, ValueEnum};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use worker_runtime::network_refs::ImportSummary;
use worker_runtime::sources::itu_datahub_bandwidth::{
    SOURCE as ITU_SOURCE, import_itu_datahub_export, parse_itu_datahub_csv,
};
use worker_runtime::sources::worldbank_bandwidth::{
    SOURCE as WORLD_BANK_SOURCE, WorldBankExportFormat, import_worldbank_export,
    parse_worldbank_export_csv, parse_worldbank_export_json,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ImportFormat {
    Csv,
    Json,
    ItuCsv,
}

#[derive(Debug, Parser)]
#[command(
    name = "network-bandwidth-import",
    version,
    about = "Offline import for World Bank/ITU country bandwidth indicators"
)]
struct Cli {
    #[arg(long)]
    source: String,
    #[arg(long, value_enum)]
    format: ImportFormat,
    #[arg(long)]
    file: PathBuf,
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
    let bytes = read_file(&cli.file)?;
    match source.as_str() {
        WORLD_BANK_SOURCE => {
            let format = match cli.format {
                ImportFormat::Csv => WorldBankExportFormat::Csv,
                ImportFormat::Json => WorldBankExportFormat::Json,
                ImportFormat::ItuCsv => {
                    bail!("WORLD_BANK_BANDWIDTH supports only --format csv|json")
                }
            };
            if cli.dry_run {
                if let Ok(database_url) = std::env::var("DATABASE_URL")
                    && !database_url.trim().is_empty()
                {
                    let pool = connect(&database_url).await?;
                    return import_worldbank_export(&pool, format, &bytes, true).await;
                }
                // DB-free dry run: validate/parse the export and report parsed rows.
                let points = match format {
                    WorldBankExportFormat::Csv => parse_worldbank_export_csv(&bytes)?,
                    WorldBankExportFormat::Json => parse_worldbank_export_json(&bytes)?,
                };
                return Ok(ImportSummary {
                    accepted: points.len(),
                    ..Default::default()
                });
            }
            let database_url = std::env::var("DATABASE_URL")
                .context("DATABASE_URL must be set for network-bandwidth-import")?;
            let pool = connect(&database_url).await?;
            import_worldbank_export(&pool, format, &bytes, false).await
        }
        ITU_SOURCE => {
            if cli.format != ImportFormat::ItuCsv {
                bail!("ITU_DATAHUB_BANDWIDTH supports only --format itu-csv")
            }
            if cli.dry_run {
                if let Ok(database_url) = std::env::var("DATABASE_URL")
                    && !database_url.trim().is_empty()
                {
                    let pool = connect(&database_url).await?;
                    return import_itu_datahub_export(&pool, &bytes, true).await;
                }
                let points = parse_itu_datahub_csv(&bytes)?;
                return Ok(ImportSummary {
                    accepted: points.len(),
                    ..Default::default()
                });
            }
            let database_url = std::env::var("DATABASE_URL")
                .context("DATABASE_URL must be set for network-bandwidth-import")?;
            let pool = connect(&database_url).await?;
            import_itu_datahub_export(&pool, &bytes, false).await
        }
        _ => bail!("unsupported bandwidth source"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_parse_name_is_network_bandwidth_import() {
        let command = Cli::command();
        assert_eq!(command.get_name(), "network-bandwidth-import");
    }

    #[test]
    fn cli_parses_required_bandwidth_import_flags() {
        let cli = Cli::try_parse_from([
            "network-bandwidth-import",
            "--source",
            "WORLD_BANK_BANDWIDTH",
            "--format",
            "csv",
            "--file",
            "/tmp/offline_bandwidth.csv",
        ])
        .expect("valid cli");
        assert_eq!(cli.source, "WORLD_BANK_BANDWIDTH");
        assert_eq!(cli.format, ImportFormat::Csv);
        assert_eq!(cli.file, PathBuf::from("/tmp/offline_bandwidth.csv"));
        assert!(!cli.dry_run);
    }

    #[test]
    fn cli_parses_json_and_dry_run() {
        let cli = Cli::try_parse_from([
            "network-bandwidth-import",
            "--source",
            "WORLD_BANK_BANDWIDTH",
            "--format",
            "json",
            "--file",
            "/tmp/offline_bandwidth.json",
            "--dry-run",
        ])
        .expect("valid optional cli");
        assert_eq!(cli.format, ImportFormat::Json);
        assert!(cli.dry_run);
    }

    #[test]
    fn cli_parses_itu_datahub_csv_export() {
        let cli = Cli::try_parse_from([
            "network-bandwidth-import",
            "--source",
            "ITU_DATAHUB_BANDWIDTH",
            "--format",
            "itu-csv",
            "--file",
            "/tmp/itu.csv",
            "--dry-run",
        ])
        .expect("valid ITU cli");
        assert_eq!(cli.source, "ITU_DATAHUB_BANDWIDTH");
        assert_eq!(cli.format, ImportFormat::ItuCsv);
        assert!(cli.dry_run);
    }

    #[test]
    fn cli_rejects_unknown_format_or_missing_flags() {
        assert!(
            Cli::try_parse_from([
                "network-bandwidth-import",
                "--source",
                "WORLD_BANK_BANDWIDTH",
                "--format",
                "xml",
                "--file",
                "/tmp/x",
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from([
                "network-bandwidth-import",
                "--source",
                "WORLD_BANK_BANDWIDTH",
                "--format",
                "csv",
            ])
            .is_err()
        );
    }
}
