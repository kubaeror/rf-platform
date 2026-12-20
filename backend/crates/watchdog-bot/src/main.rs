//! Binary entry point for the watchdog bot.

use std::time::Duration;

use anyhow::Context;
use chrono::Utc;
use clap::Parser;
use reqwest::Client;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tokio::sync::watch;
use tokio::time::MissedTickBehavior;
use tracing_subscriber::EnvFilter;
use watchdog_bot::cli::{Cli, Command, RunArgs};
use watchdog_bot::config::{Config, DEFAULT_PUBLIC_BASE_URL};
use watchdog_bot::{
    HealthState, delivery_client, run_digest, run_digest_with_shutdown, run_dispatcher,
    run_dispatcher_with_shutdown, run_health, run_maintenance, run_matcher, run_pass_reminders,
    run_pass_reminders_with_shutdown,
};

const POOL_MAX_CONNECTIONS: u32 = 5;
/// Maximum time to wait for the loops to observe shutdown before aborting them.
/// A dispatcher request can take ten seconds, and a health transition is sent
/// to Discord and Telegram sequentially, so it can take twenty. Thirty seconds
/// leaves margin for the current row or alert to finish before the fallback
/// abort.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(30);
/// Alert retention runs once a day; the first tick is immediate.
const MAINTENANCE_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const WATCHDOG_USER_AGENT: &str = "rf-platform-watchdog/0.1";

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
    if config.uses_default_public_base_url() {
        tracing::warn!(
            public_base_url = %config.public_base_url,
            default_public_base_url = DEFAULT_PUBLIC_BASE_URL,
            "PUBLIC_BASE_URL is still the localhost default; alert deep links will not work for recipients"
        );
    }

    let pool = PgPoolOptions::new()
        .max_connections(POOL_MAX_CONNECTIONS)
        .acquire_timeout(Duration::from_secs(5))
        .connect(&config.database_url)
        .await
        .context("connecting to PostgreSQL")?;

    let health_client = Client::builder()
        .user_agent(WATCHDOG_USER_AGENT)
        .build()
        .context("building health HTTP client")?;
    let dispatcher_client = delivery_client()?;

    if args.once {
        let inserted = run_matcher(&pool, &config).await?;
        println!("inserted {inserted} alert event(s)");
        let reminders = run_pass_reminders(&pool, &config, Utc::now()).await?;
        println!("inserted {reminders} pass reminder(s)");
        let processed = run_dispatcher(&pool, &config).await?;
        println!("processed {processed} alert event(s)");
        let digests = run_digest(&pool, &config, &dispatcher_client, Utc::now()).await?;
        println!("processed {digests} daily digest(s)");

        let mut health = HealthState::default();
        run_health(&pool, &health_client, &config, &mut health).await?;
        println!("health check complete");

        run_maintenance(&pool).await?;
        println!("maintenance pass complete");
        return Ok(());
    }

    tracing::info!(
        poll_secs = config.poll_interval.as_secs(),
        dispatch_secs = config.dispatch_interval.as_secs(),
        health_secs = config.health_interval.as_secs(),
        pass_reminder_secs = config.pass_reminder_interval.as_secs(),
        "starting watchdog matcher, dispatcher, pass reminder, health, and maintenance loops"
    );

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let mut tasks = tokio::task::JoinSet::new();
    tasks.spawn(matcher_loop(
        pool.clone(),
        config.clone(),
        shutdown_rx.clone(),
    ));
    tasks.spawn(dispatcher_loop(
        pool.clone(),
        config.clone(),
        dispatcher_client,
        shutdown_rx.clone(),
    ));
    tasks.spawn(pass_reminder_loop(
        pool.clone(),
        config.clone(),
        shutdown_rx.clone(),
    ));
    tasks.spawn(health_loop(
        pool.clone(),
        health_client,
        config,
        shutdown_rx.clone(),
        HealthState::default(),
    ));
    tasks.spawn(maintenance_loop(pool, shutdown_rx));

    let mut loop_failure = None;
    tokio::select! {
        _ = shutdown_signal() => {
            tracing::info!("shutting down watchdog bot");
        }
        result = tasks.join_next() => {
            let error = match result {
                Some(Ok(())) => anyhow::anyhow!("a watchdog loop stopped unexpectedly"),
                Some(Err(error)) => anyhow::anyhow!("a watchdog loop failed: {error}"),
                None => anyhow::anyhow!("all watchdog loops stopped unexpectedly"),
            };
            tracing::error!(%error, "watchdog loop failure");
            loop_failure = Some(error);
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
                    Some(Err(error)) => {
                        tracing::warn!(%error, "watchdog loop join error");
                        loop_failure.get_or_insert_with(|| {
                            anyhow::anyhow!("a watchdog loop failed: {error}")
                        });
                    }
                    None => break,
                }
            }
        }
    }
    while tasks.join_next().await.is_some() {}

    if let Some(error) = loop_failure {
        return Err(error);
    }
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

async fn dispatcher_loop(
    pool: PgPool,
    config: Config,
    client: Client,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut tick = tokio::time::interval(config.dispatch_interval);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let pass_shutdown = shutdown.clone();

    loop {
        tokio::select! {
            _ = shutdown.changed() => return,
            _ = tick.tick() => {
                match run_dispatcher_with_shutdown(&pool, &config, &client, &pass_shutdown).await {
                    Ok(processed) => {
                        tracing::info!(processed, "dispatcher pass complete");
                    }
                    Err(error) => {
                        tracing::error!(error = %error, "dispatcher pass failed");
                    }
                }
                match run_digest_with_shutdown(&pool, &config, &client, &pass_shutdown, Utc::now()).await {
                    Ok(processed) => {
                        tracing::info!(processed, "digest pass complete");
                    }
                    Err(error) => {
                        tracing::error!(error = %error, "digest pass failed");
                    }
                }
            }
        }
    }
}

async fn pass_reminder_loop(pool: PgPool, config: Config, mut shutdown: watch::Receiver<bool>) {
    let mut tick = tokio::time::interval(config.pass_reminder_interval);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            _ = shutdown.changed() => return,
            _ = tick.tick() => {
                match run_pass_reminders_with_shutdown(&pool, &config, Utc::now(), &shutdown).await {
                    Ok(inserted) => {
                        tracing::info!(inserted, "pass reminder pass complete");
                    }
                    Err(error) => {
                        tracing::error!(error = %error, "pass reminder pass failed");
                    }
                }
            }
        }
    }
}

async fn health_loop(
    pool: PgPool,
    client: Client,
    config: Config,
    mut shutdown: watch::Receiver<bool>,
    mut state: HealthState,
) {
    let mut tick = tokio::time::interval(config.health_interval);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            _ = shutdown.changed() => return,
            _ = tick.tick() => {
                match run_health(&pool, &client, &config, &mut state).await {
                    Ok(()) => {
                        tracing::info!(
                            api_ok = state.api_ok,
                            workers = state.workers.len(),
                            "health pass complete"
                        );
                    }
                    Err(error) => {
                        tracing::error!(error = %error, "health pass failed");
                    }
                }
            }
        }
    }
}

async fn maintenance_loop(pool: PgPool, mut shutdown: watch::Receiver<bool>) {
    let mut tick = tokio::time::interval(MAINTENANCE_INTERVAL);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            _ = shutdown.changed() => return,
            _ = tick.tick() => {
                match run_maintenance(&pool).await {
                    Ok(()) => tracing::info!("watchdog retention pass complete"),
                    Err(error) => tracing::error!(error = %error, "watchdog retention pass failed"),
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
