//! Offline `network-route-import` CLI.
//!
//! Reads a local JSON manifest, GeoJSON FeatureCollection, or CSV directory,
//! validates it against the source gate, and imports allowlisted network
//! routes and landing points through `worker_runtime`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::Parser;
use sqlx::postgres::PgPoolOptions;
use worker_runtime::network_refs::ImportSummary;
use worker_runtime::network_routes::RouteImportFormat;
use worker_runtime::network_routes_import::{
    RouteImportOptions, SourceGateState, check_route_source_gate, import_routes,
    record_failed_route_run,
};

#[derive(Debug, Parser)]
#[command(
    name = "network-route-import",
    version,
    about = "Offline import for network routes and landing points"
)]
struct Cli {
    #[arg(long)]
    source: String,
    #[arg(long, value_enum)]
    format: RouteImportFormat,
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
    let database_url = std::env::var("DATABASE_URL")
        .context("DATABASE_URL must be set for network-route-import")?;
    let bytes = if cli.format == RouteImportFormat::CsvDir {
        Vec::new()
    } else {
        std::fs::read(&cli.file)
            .with_context(|| format!("cannot read input file {}", cli.file.display()))?
    };
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect(&database_url)
        .await
        .context("cannot connect to database")?;

    let import_options = RouteImportOptions {
        source_key: &cli.source,
        format: cli.format,
        path: Path::new(&cli.file),
        dataset_name: &cli.dataset_name,
        dataset_version: cli.dataset_version.as_deref(),
        dry_run: cli.dry_run,
    };
    let result = import_routes(&pool, import_options, &bytes).await;

    match result {
        Ok(summary) => Ok(summary),
        Err(error) => {
            if !cli.dry_run
                && matches!(
                    check_route_source_gate(&pool, &cli.source).await,
                    Ok(SourceGateState::Approved)
                )
            {
                let _ = record_failed_route_run(&pool, import_options, &bytes, &error.to_string())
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
    fn cli_parses_required_route_import_flags() {
        let cli = Cli::try_parse_from([
            "network-route-import",
            "--source",
            "OSM",
            "--format",
            "json",
            "--file",
            "/tmp/routes.json",
            "--dataset-name",
            "osm-routes",
        ])
        .expect("valid cli");
        assert_eq!(cli.source, "OSM");
        assert_eq!(cli.format, RouteImportFormat::Json);
        assert_eq!(cli.file, PathBuf::from("/tmp/routes.json"));
        assert_eq!(cli.dataset_name, "osm-routes");
        assert!(cli.dataset_version.is_none());
        assert!(!cli.dry_run);
    }

    #[test]
    fn cli_parses_geojson_and_csv_dir_with_optional_flags() {
        let geojson = Cli::try_parse_from([
            "network-route-import",
            "--source",
            "HELCOM_CABLES",
            "--format",
            "geojson",
            "--file",
            "/tmp/cables.geojson",
            "--dataset-name",
            "helcom-holas3",
            "--dataset-version",
            "2023",
            "--dry-run",
        ])
        .expect("valid geojson cli");
        assert_eq!(geojson.format, RouteImportFormat::GeoJson);
        assert_eq!(geojson.dataset_version.as_deref(), Some("2023"));
        assert!(geojson.dry_run);

        let csv_dir = Cli::try_parse_from([
            "network-route-import",
            "--source",
            "OPEN_FIBRE_DATA",
            "--format",
            "csv-dir",
            "--file",
            "/tmp/routes-csv",
            "--dataset-name",
            "ofds",
        ])
        .expect("valid csv-dir cli");
        assert_eq!(csv_dir.format, RouteImportFormat::CsvDir);
    }

    #[test]
    fn cli_rejects_unknown_format_or_missing_required_flags() {
        assert!(
            Cli::try_parse_from([
                "network-route-import",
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
        assert!(
            Cli::try_parse_from([
                "network-route-import",
                "--source",
                "OSM",
                "--file",
                "/tmp/x",
                "--dataset-name",
                "x",
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from([
                "network-route-import",
                "--source",
                "OSM",
                "--format",
                "json",
                "--file",
                "/tmp/x",
            ])
            .is_err()
        );
    }
}
