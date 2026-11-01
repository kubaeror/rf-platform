//! Binary entry point for the watchdog bot.

use std::time::Duration;

use anyhow::Context;
use clap::Parser;
use sqlx::postgres::PgPoolOptions;
use tokio::time::MissedTickBehavior;
use tracing_subscriber::EnvFilter;
use watchdog_bot::cli::{Cli, Command, RunArgs};
use watchdog_bot::config::Config;
use watchdog_bot::{run_dispatcher, run_matcher};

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
        let processed = run_dispatcher(&pool, &config).await?;
        println!("processed {processed} alert event(s)");
        return Ok(());
    }

    tracing::info!(
        poll_secs = config.poll_interval.as_secs(),
        dispatch_secs = config.dispatch_interval.as_secs(),
        "starting watchdog matcher and dispatcher"
    );

    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);

    let mut matcher_tick = tokio::time::interval(config.poll_interval);
    matcher_tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut dispatch_tick = tokio::time::interval(config.dispatch_interval);
    dispatch_tick.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            _ = &mut shutdown => {
                tracing::info!("shutting down watchdog bot");
                return Ok(());
            }
            _ = matcher_tick.tick() => {
                match run_matcher(&pool, &config).await {
                    Ok(inserted) => {
                        tracing::info!(inserted, "matcher pass complete");
                    }
                    Err(error) => {
                        tracing::error!(error = %error, "matcher pass failed");
                    }
                }
            }
            _ = dispatch_tick.tick() => {
                match run_dispatcher(&pool, &config).await {
                    Ok(processed) => {
                        tracing::info!(processed, "dispatcher pass complete");
                    }
                    Err(error) => {
                        tracing::error!(error = %error, "dispatcher pass failed");
                    }
                }
            }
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
