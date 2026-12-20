//! Offline `network-coverage-import` CLI for country coverage packs.
//!
//! Reads a local canonical CSV/JSON export and optional licensed LAU/municipality
//! boundary GeoJSON, validates the source gate, and imports aggregate coverage
//! rows through `worker_runtime::network_coverage`. No HTTP is performed.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::Parser;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use worker_runtime::network_coverage::{
    CoverageFormat, CoverageImportOptions, CoverageStatRow, check_coverage_import_source,
    import_coverage_with_source_bytes, parse_coverage_areas_geojson, parse_coverage_csv,
    parse_coverage_json,
};
use worker_runtime::network_refs::{ImportIssue, ImportSummary};

const PACK_SOURCES: [&str; 4] = [
    "ARCEP_COVERAGE",
    "OFCOM_CONNECTED_NATIONS",
    "RTR_BROADBAND_ATLAS",
    "ANACOM_COVERAGE",
];

fn parse_pack_source(raw: &str) -> std::result::Result<String, String> {
    let normalized = raw.trim().to_ascii_uppercase();
    if PACK_SOURCES.contains(&normalized.as_str()) {
        Ok(normalized)
    } else {
        Err(format!("source must be one of {}", PACK_SOURCES.join(", ")))
    }
}

#[derive(Debug, Parser)]
#[command(
    name = "network-coverage-import",
    version,
    about = "Offline import for country coverage packs (CSV/JSON + optional LAU GeoJSON)"
)]
struct Cli {
    #[arg(long, value_parser = parse_pack_source)]
    source: String,
    #[arg(long, value_enum)]
    format: CoverageFormat,
    #[arg(long)]
    file: PathBuf,
    #[arg(long)]
    areas: Option<PathBuf>,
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

fn read_file(path: &Path, label: &str) -> Result<Vec<u8>> {
    std::fs::read(path).with_context(|| format!("cannot read {label} {}", path.display()))
}

async fn connect(database_url: &str) -> Result<PgPool> {
    PgPoolOptions::new()
        .max_connections(2)
        .connect(database_url)
        .await
        .context("cannot connect to database")
}

fn validation_error(issues: &[ImportIssue]) -> anyhow::Error {
    let details = issues
        .iter()
        .map(|issue| format!("{}: {}", issue.code, issue.message))
        .collect::<Vec<_>>()
        .join("; ");
    anyhow::anyhow!("coverage validation failed: {details}")
}

fn dry_run_summary(rows: &[CoverageStatRow], issues: Vec<ImportIssue>) -> ImportSummary {
    let mut seen = HashSet::new();
    let mut accepted = 0_usize;
    let mut skipped = 0_usize;
    for row in rows {
        let key = (
            row.unit_code.as_str(),
            row.level.as_str(),
            row.technology.as_str(),
            row.metric.as_str(),
            row.period_date,
            row.geography_type.as_str(),
        );
        if seen.insert(key) {
            accepted += 1;
        } else {
            skipped += 1;
        }
    }
    ImportSummary {
        accepted,
        rejected: issues.len(),
        skipped,
        errors: issues,
        ..Default::default()
    }
}

async fn run(cli: Cli) -> Result<ImportSummary> {
    if cli.dataset_name.trim().is_empty() {
        bail!("dataset_name must not be empty");
    }
    let database_url = std::env::var("DATABASE_URL")
        .ok()
        .filter(|value| !value.trim().is_empty());
    if !cli.dry_run && database_url.is_none() {
        bail!("DATABASE_URL must be set for network-coverage-import");
    }
    let pool = match database_url.as_deref() {
        Some(url) => Some(connect(url).await?),
        None => None,
    };
    if let Some(pool) = &pool {
        check_coverage_import_source(pool, &cli.source, cli.dry_run).await?;
    }

    let bytes = read_file(&cli.file, "input file")?;
    let areas_bytes = match &cli.areas {
        Some(path) => Some(read_file(path, "areas file")?),
        None => None,
    };
    let (rows, issues) = match cli.format {
        CoverageFormat::Csv => parse_coverage_csv(&bytes)?,
        CoverageFormat::Json => parse_coverage_json(&bytes)?,
    };
    let areas = match areas_bytes {
        Some(bytes) => parse_coverage_areas_geojson(&bytes)?,
        None => Vec::new(),
    };

    if !issues.is_empty() {
        if cli.dry_run {
            return Ok(dry_run_summary(&rows, issues));
        }
        return Err(validation_error(&issues));
    }

    let options = CoverageImportOptions {
        source_key: &cli.source,
        format: cli.format,
        areas_geojson: cli.areas.as_deref(),
        dataset_name: &cli.dataset_name,
        dataset_version: cli.dataset_version.as_deref(),
        dry_run: cli.dry_run,
    };

    match pool {
        Some(pool) => {
            import_coverage_with_source_bytes(&pool, options, &rows, &areas, &bytes).await
        }
        None => {
            if rows.is_empty() {
                bail!("coverage import has no rows");
            }
            Ok(dry_run_summary(&rows, Vec::new()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_parse_name_is_network_coverage_import() {
        let command = Cli::command();
        assert_eq!(command.get_name(), "network-coverage-import");
    }

    #[test]
    fn cli_parses_required_coverage_import_flags() {
        let cli = Cli::try_parse_from([
            "network-coverage-import",
            "--source",
            "ARCEP_COVERAGE",
            "--format",
            "csv",
            "--file",
            "/tmp/fr_stats.csv",
            "--dataset-name",
            "arcep-synthetic",
        ])
        .expect("valid cli");
        assert_eq!(cli.source, "ARCEP_COVERAGE");
        assert_eq!(cli.format, CoverageFormat::Csv);
        assert_eq!(cli.file, PathBuf::from("/tmp/fr_stats.csv"));
        assert!(cli.areas.is_none());
        assert_eq!(cli.dataset_name, "arcep-synthetic");
        assert!(cli.dataset_version.is_none());
        assert!(!cli.dry_run);
    }

    #[test]
    fn cli_parses_areas_version_json_and_dry_run() {
        let cli = Cli::try_parse_from([
            "network-coverage-import",
            "--source",
            "OFCOM_CONNECTED_NATIONS",
            "--format",
            "json",
            "--file",
            "/tmp/uk_stats.json",
            "--areas",
            "/tmp/areas.geojson",
            "--dataset-name",
            "ofcom-synthetic",
            "--dataset-version",
            "2026-Q3",
            "--dry-run",
        ])
        .expect("valid optional cli");
        assert_eq!(cli.source, "OFCOM_CONNECTED_NATIONS");
        assert_eq!(cli.format, CoverageFormat::Json);
        assert_eq!(cli.file, PathBuf::from("/tmp/uk_stats.json"));
        assert_eq!(cli.areas, Some(PathBuf::from("/tmp/areas.geojson")));
        assert_eq!(cli.dataset_version.as_deref(), Some("2026-Q3"));
        assert!(cli.dry_run);
    }

    #[test]
    fn cli_normalizes_source_and_rejects_unsupported_sources() {
        let cli = Cli::try_parse_from([
            "network-coverage-import",
            "--source",
            " arcep_coverage ",
            "--format",
            "csv",
            "--file",
            "/tmp/fr_stats.csv",
            "--dataset-name",
            "arcep-synthetic",
        ])
        .expect("trimmed lowercase source normalizes");
        assert_eq!(cli.source, "ARCEP_COVERAGE");

        for bad in [
            "NO_SUCH_COVERAGE",
            "EU_BROADBAND_COVERAGE",
            "IT_AGCOM_COVERAGE",
            "",
        ] {
            let result = Cli::try_parse_from([
                "network-coverage-import",
                "--source",
                bad,
                "--format",
                "csv",
                "--file",
                "/tmp/fr_stats.csv",
                "--dataset-name",
                "arcep-synthetic",
            ]);
            let error = result.expect_err("unsupported source must be rejected at parse");
            let message = error.to_string();
            assert!(
                message.contains("source must be one of"),
                "{bad}: {message}"
            );
        }
    }

    #[test]
    fn cli_rejects_unknown_format_or_missing_required_flags() {
        for args in [
            vec![
                "network-coverage-import",
                "--source",
                "ARCEP_COVERAGE",
                "--format",
                "xml",
                "--file",
                "/tmp/x",
                "--dataset-name",
                "x",
            ],
            vec![
                "network-coverage-import",
                "--source",
                "ARCEP_COVERAGE",
                "--file",
                "/tmp/x",
                "--dataset-name",
                "x",
            ],
            vec![
                "network-coverage-import",
                "--source",
                "ARCEP_COVERAGE",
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
