//! One deployable manual worker, selected by `--source`/`WORKER_SOURCE`.

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};
use sqlx::postgres::PgPoolOptions;
use tracing_subscriber::EnvFilter;
use worker_runtime::{WorkerSource, run_once};

#[derive(Debug, Parser)]
#[command(name = "worker-runtime", version, about = "RF platform manual worker")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Run(RunArgs),
}

#[derive(Debug, Args)]
struct RunArgs {
    #[arg(long, env = "WORKER_SOURCE", default_value = "repeaterbook")]
    source: String,
    #[arg(long)]
    once: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    let Command::Run(args) = cli.command;
    let source = parse_source(&args.source)?;

    let database_url =
        std::env::var("DATABASE_URL").context("DATABASE_URL must be set for worker-runtime")?;
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&database_url)
        .await?;
    let store = blob_store::ManualImportStore::from_env()?;

    loop {
        let failed = match run_once(&pool, &store, source).await {
            Ok(Some(stats)) => {
                tracing::info!(
                    worker = source.worker_name(),
                    seen = stats.seen,
                    changed = stats.changed,
                    "manual worker run complete"
                );
                false
            }
            Ok(None) => {
                tracing::info!(worker = source.worker_name(), "manual worker inbox empty");
                false
            }
            Err(error) => {
                tracing::error!(worker = source.worker_name(), %error, "manual worker run failed");
                if args.once {
                    return Err(error);
                }
                true
            }
        };

        if args.once {
            return Ok(());
        }
        let delay = if failed {
            source.retry_interval()
        } else {
            source.interval()
        };
        tokio::time::sleep(delay).await;
    }
}

fn parse_source(raw: &str) -> Result<WorkerSource> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "repeaterbook" => Ok(WorkerSource::RepeaterBook),
        "radioid" => Ok(WorkerSource::RadioId),
        "uke-hotspots" => Ok(WorkerSource::UkeHotspots),
        "uke-siib-broadband" => Ok(WorkerSource::UkeSiibBroadband),
        "uke-telecom-operators" => Ok(WorkerSource::UkeTelecomOperators),
        "uke-unlicensed-equipment" => Ok(WorkerSource::UkeUnlicensedEquipment),
        "uke-numbering" => Ok(WorkerSource::UkeNumbering),
        other => anyhow::bail!("unsupported WORKER_SOURCE {other:?}"),
    }
}
