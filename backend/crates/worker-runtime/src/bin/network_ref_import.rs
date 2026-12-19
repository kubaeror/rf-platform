//! Offline `network-ref-import` CLI.
//!
//! Reads a local GeoJSON or CSV file, validates it against the source gate,
//! and imports allowlisted network reference rows through `worker_runtime`.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::Parser;
use sqlx::postgres::PgPoolOptions;
use worker_runtime::network_refs::{
    ImportSummary, RefImportFormat, RefImportKind, SourceGate, check_source_gate, import_refs,
    record_failed_run,
};

#[derive(Debug, Parser)]
#[command(
    name = "network-ref-import",
    version,
    about = "Offline import for network cities, boundaries, and facilities"
)]
struct Cli {
    #[arg(long, value_enum)]
    kind: RefImportKind,
    #[arg(long)]
    source: String,
    #[arg(long, value_enum)]
    format: RefImportFormat,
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

async fn run(cli: Cli) -> Result<ImportSummary> {
    let database_url =
        std::env::var("DATABASE_URL").context("DATABASE_URL must be set for network-ref-import")?;
    let bytes = std::fs::read(&cli.file)
        .with_context(|| format!("cannot read input file {}", cli.file.display()))?;
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect(&database_url)
        .await
        .context("cannot connect to database")?;

    let result = import_refs(
        &pool,
        &cli.source,
        cli.kind,
        cli.format,
        &bytes,
        &cli.dataset_name,
        cli.dataset_version.as_deref(),
        cli.dry_run,
    )
    .await;

    match result {
        Ok(summary) => Ok(summary),
        Err(error) => {
            if !cli.dry_run
                && matches!(
                    check_source_gate(&pool, &cli.source).await,
                    Ok(SourceGate::Approved)
                )
            {
                let message = error.to_string();
                let _ = record_failed_run(
                    &pool,
                    &cli.source,
                    cli.kind,
                    &bytes,
                    &cli.dataset_name,
                    cli.dataset_version.as_deref(),
                    &message,
                )
                .await;
            }
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_required_boundaries_flags() {
        let cli = Cli::try_parse_from([
            "network-ref-import",
            "--kind",
            "boundaries",
            "--source",
            "OSM",
            "--format",
            "geojson",
            "--file",
            "/tmp/boundaries.geojson",
            "--dataset-name",
            "osm-boundaries",
        ])
        .expect("valid cli");
        assert_eq!(cli.kind, RefImportKind::Boundaries);
        assert_eq!(cli.source, "OSM");
        assert_eq!(cli.format, RefImportFormat::GeoJson);
        assert_eq!(cli.file, PathBuf::from("/tmp/boundaries.geojson"));
        assert_eq!(cli.dataset_name, "osm-boundaries");
        assert!(cli.dataset_version.is_none());
        assert!(!cli.dry_run);
    }

    #[test]
    fn cli_parses_cities_csv_with_optional_flags() {
        let cli = Cli::try_parse_from([
            "network-ref-import",
            "--kind",
            "cities",
            "--source",
            "WIKIDATA",
            "--format",
            "csv",
            "--file",
            "/tmp/cities.csv",
            "--dataset-name",
            "wikidata-cities",
            "--dataset-version",
            "2026-12-18",
            "--dry-run",
        ])
        .expect("valid cli");
        assert_eq!(cli.kind, RefImportKind::Cities);
        assert_eq!(cli.format, RefImportFormat::Csv);
        assert_eq!(cli.dataset_version.as_deref(), Some("2026-12-18"));
        assert!(cli.dry_run);
    }

    #[test]
    fn cli_rejects_unknown_kind_or_format() {
        assert!(
            Cli::try_parse_from([
                "network-ref-import",
                "--kind",
                "routes",
                "--source",
                "OSM",
                "--format",
                "geojson",
                "--file",
                "/tmp/x",
                "--dataset-name",
                "x",
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from([
                "network-ref-import",
                "--kind",
                "cities",
                "--source",
                "OSM",
                "--format",
                "xml",
                "--file",
                "/tmp/x",
                "--dataset-name",
                "x",
            ])
            .is_err()
        );
    }
}
