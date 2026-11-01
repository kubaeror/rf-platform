//! Binary entry point for the watchdog bot.

use std::time::Duration;

use anyhow::Context;
use clap::Parser;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tokio::sync::watch;
use tokio::time::MissedTickBehavior;
use tracing_subscriber::EnvFilter;
use watchdog_bot::cli::{Cli, Command, RunArgs};
use watchdog_bot::config::Config;
use watchdog_bot::{run_dispatcher, run_dispatcher_with_shutdown, run_matcher};

const POOL_MAX_CONNECTIONS: u32 = 5;
/// Maximum time to wait for the loops to observe shutdown before aborting them.
/// One dispatcher request can take up to `DELIVERY_TIMEOUT`; the extra margin
/// lets the current row commit before the fallback abort.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(15);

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

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let mut tasks = tokio::task::JoinSet::new();
    tasks.spawn(matcher_loop(
        pool.clone(),
        config.clone(),
        shutdown_rx.clone(),
    ));
    tasks.spawn(dispatcher_loop(pool, config, shutdown_rx));

    tokio::select! {
        _ = shutdown_signal() => {
            tracing::info!("shutting down watchdog bot");
        }
        result = tasks.join_next() => {
            match result {
                Some(Ok(())) => tracing::error!("a watchdog loop stopped unexpectedly"),
                Some(Err(error)) => tracing::error!(%error, "a watchdog loop panicked"),
                None => {}
            }
        }
    }

    let _ = shutdown_tx.send(true);

    let grace = tokio::time::sleep(SHUTDOWN_GRACE);
    tokio::pin!(grace);
    loop {
        tokio::select! {
            _ = &mut grace => {
                tracing::warn!("watchdog loops did not stop in time; aborting");
                tasks.abort_all();
                break;
            }
            result = tasks.join_next() => {
                match result {
                    Some(Ok(())) => {}
                    Some(Err(error)) => tracing::warn!(%error, "watchdog loop join error"),
                    None => break,
                }
            }
        }
    }
    while tasks.join_next().await.is_some() {}

    Ok(())
}

async fn matcher_loop(pool: PgPool, config: Config, mut shutdown: watch::Receiver<bool>) {
    let mut tick = tokio::time::interval(config.poll_interval);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            _ = shutdown.changed() => return,
            _ = tick.tick() => {
                match run_matcher(&pool, &config).await {
                    Ok(inserted) => {
                        tracing::info!(inserted, "matcher pass complete");
                    }
                    Err(error) => {
                        tracing::error!(error = %error, "matcher pass failed");
                    }
                }
            }
        }
    }
}

async fn dispatcher_loop(pool: PgPool, config: Config, mut shutdown: watch::Receiver<bool>) {
    let mut tick = tokio::time::interval(config.dispatch_interval);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let pass_shutdown = shutdown.clone();

    loop {
        tokio::select! {
            _ = shutdown.changed() => return,
            _ = tick.tick() => {
                match run_dispatcher_with_shutdown(&pool, &config, &pass_shutdown).await {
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
