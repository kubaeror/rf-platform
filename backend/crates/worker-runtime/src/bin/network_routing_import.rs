//! Offline `network-routing-import` CLI.
//!
//! Reads a local RouteViews-style CSV or JSON export, validates it against the
//! source gate, and imports allowlisted ASN, prefix, peering edge, and BGP
//! observation rows through `worker_runtime`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow, bail};
use clap::Parser;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use worker_runtime::network_refs::{ImportSummary, SourceGate};
use worker_runtime::network_routing::{
    RoutingImportBatch, RoutingImportFormat, RoutingImportOptions, check_routing_source_gate,
    import_routing_with_bytes, parse_routing_csv, parse_routing_json, record_failed_routing_run,
};

#[derive(Debug, Parser)]
#[command(
    name = "network-routing-import",
    version,
    about = "Offline import for ASN, prefix, peering edge, and routing observations"
)]
struct Cli {
    #[arg(long)]
    source: String,
    #[arg(long, value_enum)]
    format: RoutingImportFormat,
    #[arg(long)]
    file: PathBuf,
    #[arg(long)]
    edges_file: Option<PathBuf>,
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

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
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

async fn run(cli: Cli) -> Result<ImportSummary> {
    let options = RoutingImportOptions {
        source_key: &cli.source,
        format: cli.format,
        dataset_name: &cli.dataset_name,
        dataset_version: cli.dataset_version.as_deref(),
        dry_run: cli.dry_run,
    };

    if cli.format == RoutingImportFormat::Json && cli.edges_file.is_some() {
        bail!("edges-file is only supported with csv format");
    }

    let pool = if cli.dry_run {
        None
    } else {
        let database_url = std::env::var("DATABASE_URL")
            .context("DATABASE_URL must be set for network-routing-import")?;
        let pool = connect(&database_url).await?;
        let gate = check_routing_source_gate(&pool, &cli.source).await?;
        if gate == SourceGate::NotFound {
            bail!("source not found: {}", cli.source);
        }
        if gate != SourceGate::Approved {
            bail!("source gate blocked: {}", cli.source);
        }
        Some(pool)
    };

    let bytes = read_file(&cli.file, "input file")?;
    let edges_bytes = match &cli.edges_file {
        Some(path) => Some(read_file(path, "edges file")?),
        None => None,
    };

    let parsed = match cli.format {
        RoutingImportFormat::Csv => parse_routing_csv(&bytes, edges_bytes.as_deref()),
        RoutingImportFormat::Json => parse_routing_json(&bytes),
    };
    let (batch, issues) = match parsed {
        Ok(parsed) => parsed,
        Err(error) => {
            if let Some(pool) = &pool {
                let sha = sha256_hex(&bytes);
                let _ =
                    record_failed_routing_run(pool, options, Some(&sha), &error.to_string()).await;
            }
            return Err(error);
        }
    };

    if !issues.is_empty() {
        if cli.dry_run {
            return Ok(ImportSummary {
                rejected: issues.len(),
                errors: issues,
                ..Default::default()
            });
        }
        let details = issues
            .iter()
            .map(|issue| format!("{}: {}", issue.code, issue.message))
            .collect::<Vec<_>>()
            .join("; ");
        let error = anyhow!("routing validation failed: {details}");
        if let Some(pool) = &pool {
            let sha = sha256_hex(&bytes);
            let _ = record_failed_routing_run(pool, options, Some(&sha), &error.to_string()).await;
        }
        return Err(error);
    }

    if cli.dry_run {
        return Ok(dry_run_summary(&batch));
    }
    let pool = pool.expect("non-dry run has a pool");
    import_routing_with_bytes(&pool, options, &batch, &bytes).await
}

fn dry_run_summary(batch: &RoutingImportBatch) -> ImportSummary {
    ImportSummary {
        accepted: batch.asns.len() + batch.observations.len() + batch.edges.len(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_parse_name_is_network_routing_import() {
        let command = Cli::command();
        assert_eq!(command.get_name(), "network-routing-import");
    }

    #[test]
    fn cli_parses_required_routing_import_flags() {
        let cli = Cli::try_parse_from([
            "network-routing-import",
            "--source",
            "ROUTEVIEWS",
            "--format",
            "csv",
            "--file",
            "/tmp/routeviews_observations.csv",
            "--dataset-name",
            "routeviews-synthetic",
        ])
        .expect("valid cli");
        assert_eq!(cli.source, "ROUTEVIEWS");
        assert_eq!(cli.format, RoutingImportFormat::Csv);
        assert_eq!(cli.file, PathBuf::from("/tmp/routeviews_observations.csv"));
        assert!(cli.edges_file.is_none());
        assert_eq!(cli.dataset_name, "routeviews-synthetic");
        assert!(cli.dataset_version.is_none());
        assert!(!cli.dry_run);
    }

    #[test]
    fn cli_parses_optional_edges_version_and_dry_run() {
        let cli = Cli::try_parse_from([
            "network-routing-import",
            "--source",
            "RIPE_RIS",
            "--format",
            "csv",
            "--file",
            "/tmp/observations.csv",
            "--edges-file",
            "/tmp/edges.csv",
            "--dataset-name",
            "ripe-ris-synthetic",
            "--dataset-version",
            "2026-12-18",
            "--dry-run",
        ])
        .expect("valid optional cli");
        assert_eq!(cli.format, RoutingImportFormat::Csv);
        assert_eq!(cli.edges_file, Some(PathBuf::from("/tmp/edges.csv")));
        assert_eq!(cli.dataset_version.as_deref(), Some("2026-12-18"));
        assert!(cli.dry_run);

        let json = Cli::try_parse_from([
            "network-routing-import",
            "--source",
            "RIPESTAT",
            "--format",
            "json",
            "--file",
            "/tmp/routing.json",
            "--dataset-name",
            "ripestat-synthetic",
        ])
        .expect("valid json cli");
        assert_eq!(json.format, RoutingImportFormat::Json);
        assert_eq!(json.source, "RIPESTAT");
    }

    #[test]
    fn cli_rejects_unknown_format_or_missing_required_flags() {
        assert!(
            Cli::try_parse_from([
                "network-routing-import",
                "--source",
                "ROUTEVIEWS",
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
                "network-routing-import",
                "--source",
                "ROUTEVIEWS",
                "--file",
                "/tmp/x",
                "--dataset-name",
                "x",
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from([
                "network-routing-import",
                "--source",
                "ROUTEVIEWS",
                "--format",
                "json",
                "--file",
                "/tmp/x",
            ])
            .is_err()
        );
    }
}
