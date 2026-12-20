//! Offline `network-facility-context-import` CLI for facility energy and
//! contextual layers (EED/public disclosures, Aqueduct water risk, Global
//! Solar/Wind Atlas, OSM grid proximity, WRI GPPD power-plant proximity).
//!
//! Reads a local CSV/JSON file, validates the source gate and strict
//! contracts, and writes through `worker_runtime::network_facility_context`.
//! No HTTP is performed.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::Parser;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use worker_runtime::network_facility_context::{
    FacilityContextFormat, FacilityContextImportOptions, FacilityContextKind,
    ParsedFacilityContextRows, import_facility_context, parse_facility_context_input,
    validate_kind_source,
};
use worker_runtime::network_refs::{ImportIssue, ImportSummary};

#[derive(Debug, Parser)]
#[command(
    name = "network-facility-context-import",
    version,
    about = "Offline import for facility energy disclosures and contextual layers"
)]
struct Cli {
    #[arg(long, value_enum)]
    kind: FacilityContextKind,
    #[arg(long)]
    source: String,
    #[arg(long, value_enum)]
    format: FacilityContextFormat,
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

fn validation_details(issues: &[ImportIssue]) -> String {
    if issues.is_empty() {
        return "no rows".to_string();
    }
    issues
        .iter()
        .map(|issue| format!("{}: {}", issue.code, issue.message))
        .collect::<Vec<_>>()
        .join("; ")
}

async fn run(cli: Cli) -> Result<ImportSummary> {
    if cli.dataset_name.trim().is_empty() {
        bail!("dataset_name must not be empty");
    }
    let source_key = cli.source.trim().to_ascii_uppercase();
    let database_url = std::env::var("DATABASE_URL")
        .ok()
        .filter(|value| !value.trim().is_empty());
    if !cli.dry_run && database_url.is_none() {
        bail!("DATABASE_URL must be set for network-facility-context-import");
    }

    if let Some(database_url) = database_url {
        let pool = connect(&database_url).await?;
        let bytes = read_file(&cli.file)?;
        let options = FacilityContextImportOptions {
            source_key: &source_key,
            kind: cli.kind,
            format: cli.format,
            dataset_name: &cli.dataset_name,
            dataset_version: cli.dataset_version.as_deref(),
            dry_run: cli.dry_run,
        };
        return import_facility_context(&pool, options, &bytes).await;
    }

    // Database-free dry run: validate the CLI contract and parse rows only.
    validate_kind_source(cli.kind, &source_key)?;
    let bytes = read_file(&cli.file)?;
    let parsed = parse_facility_context_input(cli.kind, cli.format, &bytes)?;
    let (label, accepted, issues) = match parsed {
        ParsedFacilityContextRows::Energy(rows, issues) => ("energy", rows.len(), issues),
        ParsedFacilityContextRows::Context(rows, issues) => ("context", rows.len(), issues),
    };
    if accepted == 0 {
        bail!(
            "{label} import has no accepted rows: {}",
            validation_details(&issues)
        );
    }
    let mut summary = ImportSummary {
        accepted,
        rejected: issues.len(),
        ..Default::default()
    };
    summary.errors = issues;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_parse_name_is_network_facility_context_import() {
        let command = Cli::command();
        assert_eq!(command.get_name(), "network-facility-context-import");
    }

    #[test]
    fn cli_parses_required_energy_flags() {
        let cli = Cli::try_parse_from([
            "network-facility-context-import",
            "--kind",
            "energy",
            "--source",
            "TEST_ENERGY_DISCLOSURE",
            "--format",
            "csv",
            "--file",
            "/tmp/energy.csv",
            "--dataset-name",
            "energy-synthetic",
        ])
        .expect("valid energy cli");
        assert_eq!(cli.kind, FacilityContextKind::Energy);
        assert_eq!(cli.source, "TEST_ENERGY_DISCLOSURE");
        assert_eq!(cli.format, FacilityContextFormat::Csv);
        assert_eq!(cli.file, PathBuf::from("/tmp/energy.csv"));
        assert_eq!(cli.dataset_name, "energy-synthetic");
        assert!(cli.dataset_version.is_none());
        assert!(!cli.dry_run);
    }

    #[test]
    fn cli_parses_context_kinds_json_version_and_dry_run() {
        for (kind_arg, expected) in [
            ("water-risk", FacilityContextKind::WaterRisk),
            ("solar", FacilityContextKind::Solar),
            ("wind", FacilityContextKind::Wind),
            ("grid", FacilityContextKind::Grid),
            ("power-plant", FacilityContextKind::PowerPlant),
        ] {
            let cli = Cli::try_parse_from([
                "network-facility-context-import",
                "--kind",
                kind_arg,
                "--source",
                "WRI_AQUEDUCT",
                "--format",
                "json",
                "--file",
                "/tmp/context.json",
                "--dataset-name",
                "context-synthetic",
                "--dataset-version",
                "2026.12",
                "--dry-run",
            ])
            .expect("valid context cli");
            assert_eq!(cli.kind, expected);
            assert_eq!(cli.source, "WRI_AQUEDUCT");
            assert_eq!(cli.format, FacilityContextFormat::Json);
            assert_eq!(cli.file, PathBuf::from("/tmp/context.json"));
            assert_eq!(cli.dataset_version.as_deref(), Some("2026.12"));
            assert!(cli.dry_run);
        }
    }

    #[test]
    fn cli_rejects_unknown_kind_format_or_missing_flags() {
        for args in [
            vec![
                "network-facility-context-import",
                "--kind",
                "unknown",
                "--source",
                "OSM",
                "--format",
                "csv",
                "--file",
                "/tmp/x",
                "--dataset-name",
                "x",
            ],
            vec![
                "network-facility-context-import",
                "--kind",
                "grid",
                "--source",
                "OSM",
                "--format",
                "xml",
                "--file",
                "/tmp/x",
                "--dataset-name",
                "x",
            ],
            vec![
                "network-facility-context-import",
                "--kind",
                "grid",
                "--source",
                "OSM",
                "--format",
                "csv",
                "--file",
                "/tmp/x",
            ],
            vec![
                "network-facility-context-import",
                "--kind",
                "grid",
                "--source",
                "OSM",
                "--format",
                "csv",
                "--dataset-name",
                "x",
            ],
        ] {
            assert!(Cli::try_parse_from(&args).is_err(), "{args:?}");
        }
    }
}
