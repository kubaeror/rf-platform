//! Binary entry point for the watchdog bot.

use std::time::Duration;

use anyhow::Context;
use clap::Parser;
use sqlx::postgres::PgPoolOptions;
use tracing_subscriber::EnvFilter;
use watchdog_bot::cli::{Cli, Command, RunArgs};
use watchdog_bot::config::Config;
use watchdog_bot::run_matcher;

const POOL_MAX_CONNECTIONS: u32 = 5;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    init_tracing();

    match Cli::parse().command {
        Command::Run(args) => {
            let config = Config::from_env()?;
            run(args, config).await
        }
    }
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
}

async fn run(args: RunArgs, config: Config) -> anyhow::Result<()> {
    let pool = PgPoolOptions::new()
        .max_connections(POOL_MAX_CONNECTIONS)
        .acquire_timeout(Duration::from_secs(5))
        .connect(&config.database_url)
        .await
        .context("connecting to PostgreSQL")?;

    if args.once {
        let inserted = run_matcher(&pool, &config).await?;
        println!("inserted {inserted} alert event(s)");
        return Ok(());
    }

    tracing::info!(
        poll_secs = config.poll_interval.as_secs(),
        "starting watchdog matcher"
    );

    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);

    loop {
        match run_matcher(&pool, &config).await {
            Ok(inserted) => {
                tracing::info!(inserted, "matcher pass complete");
            }
            Err(error) => {
                tracing::error!(error = %error, "matcher pass failed");
            }
        }

        tokio::select! {
            _ = &mut shutdown => {
                tracing::info!("shutting down watchdog bot");
                return Ok(());
            }
            _ = tokio::time::sleep(config.poll_interval) => {}
        }
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl-C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
