//! Offline `network-ixp-traffic-import` CLI for gated IXP traffic samples and
//! the PCH IXP Directory catalog.
//!
//! Reads local CSV/JSON exports only and writes through
//! `worker_runtime::network_ixp_traffic_import`. No HTTP is performed.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::Parser;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use worker_runtime::network_ixp_traffic_import::{
    IxpTrafficImportFormat, IxpTrafficImportOptions, SOURCE_IXP_OPTIONAL, SOURCE_PCH,
    import_ixp_traffic, parse_ixp_traffic_csv, parse_ixp_traffic_json, parse_pch_directory_csv,
    parse_pch_directory_json, validate_ixp_traffic_for_source,
};
use worker_runtime::network_refs::ImportSummary;

#[derive(Debug, Parser)]
#[command(
    name = "network-ixp-traffic-import",
    version,
    about = "Offline import for IXP traffic samples and PCH IXP Directory catalog"
)]
struct Cli {
    #[arg(long)]
    source: String,
    #[arg(long, value_enum)]
    format: IxpTrafficImportFormat,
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

fn validation_error(
    prefix: &str,
    issues: &[worker_runtime::network_refs::ImportIssue],
) -> anyhow::Error {
    let details = issues
        .iter()
        .map(|issue| format!("{}: {}", issue.code, issue.message))
        .collect::<Vec<_>>()
        .join("; ");
    anyhow::anyhow!("{prefix}: {details}")
}

async fn db_free_dry_run(cli: &Cli, source: &str, bytes: &[u8]) -> Result<ImportSummary> {
    if cli.format.is_directory() {
        if source != SOURCE_PCH {
            bail!("directory mode requires PCH_IXP_DIRECTORY");
        }
        let (rows, issues) = match cli.format {
            IxpTrafficImportFormat::DirectoryCsv => parse_pch_directory_csv(bytes)?,
            IxpTrafficImportFormat::DirectoryJson => parse_pch_directory_json(bytes)?,
            _ => unreachable!("directory format checked above"),
        };
        if !issues.is_empty() {
            return Err(validation_error("PCH directory validation failed", &issues));
        }
        if rows.is_empty() {
            bail!("PCH directory import has no rows");
        }
        return Ok(ImportSummary {
            accepted: rows.len(),
            ..Default::default()
        });
    }
    let (rows, issues) = match cli.format {
        IxpTrafficImportFormat::Csv => parse_ixp_traffic_csv(bytes)?,
        IxpTrafficImportFormat::Json => parse_ixp_traffic_json(bytes)?,
        _ => unreachable!("directory format checked above"),
    };
    if !issues.is_empty() {
        return Err(validation_error("IXP traffic validation failed", &issues));
    }
    let source_issues = validate_ixp_traffic_for_source(source, &rows);
    if !source_issues.is_empty() {
        return Err(validation_error(
            "IXP traffic validation failed",
            &source_issues,
        ));
    }
    if rows.is_empty() {
        bail!("IXP traffic import has no rows");
    }
    Ok(ImportSummary {
        accepted: rows.len(),
        ..Default::default()
    })
}

async fn run(cli: Cli) -> Result<ImportSummary> {
    let source = cli.source.trim().to_ascii_uppercase();
    if !(source == SOURCE_IXP_OPTIONAL || source == SOURCE_PCH || source.starts_with("TEST_")) {
        bail!("unsupported traffic source");
    }
    if cli.dataset_name.trim().is_empty() {
        bail!("dataset_name must not be empty");
    }
    if cli.format.is_directory() && source != SOURCE_PCH {
        bail!("directory mode requires PCH_IXP_DIRECTORY");
    }
    let bytes = read_file(&cli.file)?;
    if cli.dry_run {
        match std::env::var("DATABASE_URL") {
            Ok(database_url) if !database_url.trim().is_empty() => {
                let pool = connect(&database_url).await?;
                return import_ixp_traffic(
                    &pool,
                    IxpTrafficImportOptions {
                        source_key: &source,
                        format: cli.format,
                        dataset_name: &cli.dataset_name,
                        dataset_version: cli.dataset_version.as_deref(),
                        dry_run: true,
                    },
                    &bytes,
                )
                .await;
            }
            _ => return db_free_dry_run(&cli, &source, &bytes).await,
        }
    }
    let database_url = std::env::var("DATABASE_URL")
        .context("DATABASE_URL must be set for network-ixp-traffic-import")?;
    let pool = connect(&database_url).await?;
    import_ixp_traffic(
        &pool,
        IxpTrafficImportOptions {
            source_key: &source,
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
    fn cli_parse_name_is_network_ixp_traffic_import() {
        let command = Cli::command();
        assert_eq!(command.get_name(), "network-ixp-traffic-import");
    }

    #[test]
    fn cli_parses_traffic_flags() {
        let cli = Cli::try_parse_from([
            "network-ixp-traffic-import",
            "--source",
            "IXP_TRAFFIC_OPTIONAL",
            "--format",
            "csv",
            "--file",
            "/tmp/ixp.csv",
            "--dataset-name",
            "ixp-synthetic",
        ])
        .expect("valid cli");
        assert_eq!(cli.source, "IXP_TRAFFIC_OPTIONAL");
        assert_eq!(cli.format, IxpTrafficImportFormat::Csv);
        assert_eq!(cli.file, PathBuf::from("/tmp/ixp.csv"));
        assert_eq!(cli.dataset_name, "ixp-synthetic");
        assert!(cli.dataset_version.is_none());
        assert!(!cli.dry_run);
    }

    #[test]
    fn cli_parses_directory_formats_optional_version_and_dry_run() {
        for (format, expected) in [
            ("directory-csv", IxpTrafficImportFormat::DirectoryCsv),
            ("directory-json", IxpTrafficImportFormat::DirectoryJson),
        ] {
            let cli = Cli::try_parse_from([
                "network-ixp-traffic-import",
                "--source",
                "PCH_IXP_DIRECTORY",
                "--format",
                format,
                "--file",
                "/tmp/pch_directory.csv",
                "--dataset-name",
                "pch-synthetic",
                "--dataset-version",
                "2026-12-18",
                "--dry-run",
            ])
            .expect("valid directory cli");
            assert_eq!(cli.format, expected);
            assert_eq!(cli.dataset_version.as_deref(), Some("2026-12-18"));
            assert!(cli.dry_run);
        }
    }

    #[test]
    fn cli_rejects_unknown_format_or_missing_required_flags() {
        for args in [
            vec![
                "network-ixp-traffic-import",
                "--source",
                "PCH_IXP_DIRECTORY",
                "--format",
                "xml",
                "--file",
                "/tmp/x",
                "--dataset-name",
                "x",
            ],
            vec![
                "network-ixp-traffic-import",
                "--source",
                "PCH_IXP_DIRECTORY",
                "--format",
                "csv",
                "--dataset-name",
                "x",
            ],
            vec![
                "network-ixp-traffic-import",
                "--source",
                "PCH_IXP_DIRECTORY",
                "--format",
                "csv",
                "--file",
                "/tmp/x",
            ],
        ] {
            assert!(Cli::try_parse_from(args).is_err());
        }
    }
}
