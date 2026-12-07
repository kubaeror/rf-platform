//! Binary entry point for the live feed workers.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use anyhow::bail;
use chrono::Utc;
use clap::Parser;
use live_workers::cli::{Cli, Command, ImportWebsdrArgs, RunArgs, SeedWebsdrArgs};
use live_workers::config::Config;
use live_workers::context::WorkerContext;
use live_workers::heartbeat::{
    HeartbeatStatus, record_worker_run, run_locked, run_maintenance_with_retention,
    upsert_heartbeat,
};
use live_workers::redact::short_error;
use live_workers::{RunStats, SourceKind, run_source};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tokio::task::JoinSet;
use tracing_subscriber::EnvFilter;

const POOL_MAX_CONNECTIONS: u32 = 10;
const MAINTENANCE_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const MAINTENANCE_RETRY_CAP: Duration = Duration::from_secs(15 * 60);
const MIN_BACKOFF: Duration = Duration::from_secs(60);

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    init_tracing();

    match Cli::parse().command {
        Command::Run(args) => {
            let config = Config::from_env()?;
            run(args, config).await
        }
        Command::SeedWebsdr(args) => {
            let config = Config::from_env()?;
            seed_websdr(args, config).await
        }
        Command::ImportWebsdr(args) => {
            let config = Config::from_env()?;
            import_websdr(args, config).await
        }
    }
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
}

async fn run(args: RunArgs, config: Config) -> anyhow::Result<()> {
    let kinds = selected_sources(&args, &config)?;
    let config = Arc::new(config);
    let pool = PgPoolOptions::new()
        .max_connections(POOL_MAX_CONNECTIONS)
        .acquire_timeout(Duration::from_secs(5))
        .connect(&config.database_url)
        .await?;
    let mut ctx = WorkerContext::new(pool, Arc::clone(&config))?;
    ctx.once = args.once;

    if args.once {
        return run_once(&kinds, &ctx).await;
    }

    tracing::info!(?kinds, "starting live workers");

    let mut tasks = JoinSet::new();
    for kind in kinds {
        let ctx = ctx.clone();
        tasks.spawn(async move { source_loop(kind, ctx).await });
    }
    let maintenance_hours = ctx.config.aprs_retention_hours;
    let mesh_position_days = ctx.config.mesh_position_retention_days;
    tasks.spawn(async move {
        maintenance_loop(ctx.pool.clone(), maintenance_hours, mesh_position_days).await
    });

    let outcome = tokio::select! {
        _ = shutdown_signal() => None,
        result = tasks.join_next() => Some(result),
    };

    match outcome {
        None => {
            tracing::info!("shutting down live workers");
            tasks.abort_all();
            while tasks.join_next().await.is_some() {}
            Ok(())
        }
        Some(Some(Ok(Ok(())))) => bail!("a live worker task exited unexpectedly"),
        Some(Some(Ok(Err(error)))) => Err(error),
        Some(Some(Err(error))) => Err(error.into()),
        Some(None) => bail!("no live worker tasks were started"),
    }
}

fn selected_sources(args: &RunArgs, config: &Config) -> anyhow::Result<Vec<SourceKind>> {
    let mut kinds = args.source.kinds();
    if !config.sondehub_enabled {
        kinds.retain(|kind| *kind != SourceKind::SondeHub);
    }
    if !config.aprs_enabled || config.aprs_callsign.trim().is_empty() {
        kinds.retain(|kind| *kind != SourceKind::Aprs);
    }
    if !config.meshtastic_enabled {
        kinds.retain(|kind| *kind != SourceKind::Meshtastic);
    }
    if !config.meshcore_enabled {
        kinds.retain(|kind| *kind != SourceKind::MeshCore);
    }
    if kinds.is_empty() {
        bail!(
            "no live sources are enabled; set SONDEHUB_ENABLED=true, \
             APRS_ENABLED=true with APRS_CALLSIGN, LIVE_MESHCORE_ENABLED=true, \
             or select another source"
        );
    }
    Ok(kinds)
}

async fn run_once(kinds: &[SourceKind], ctx: &WorkerContext) -> anyhow::Result<()> {
    let mut failed = false;

    for &kind in kinds {
        match run_locked_source(kind, ctx).await {
            Ok(Some(stats)) => println!(
                "{:<12} seen {:>6} changed {:>6}",
                kind.as_str(),
                stats.seen,
                stats.changed
            ),
            Ok(None) => println!(
                "{:<12} skipped (another replica holds the lock)",
                kind.as_str()
            ),
            Err(error) => {
                eprintln!("{}", failure_message(kind, &error));
                failed = true;
            }
        }
    }

    if failed {
        bail!("one or more live sources failed");
    }

    Ok(())
}

/// Attempt both success writes in order, recording the run before the OK
/// heartbeat so a heartbeat failure cannot lose the history row.
async fn record_success<FR, FH>(source: &str, record_run: FR, heartbeat: FH) -> anyhow::Result<()>
where
    FR: Future<Output = anyhow::Result<bool>>,
    FH: Future<Output = anyhow::Result<()>>,
{
    if let Err(error) = record_run.await {
        tracing::warn!(
            source = source,
            %error,
            "could not record successful worker run"
        );
    }

    heartbeat.await
}

/// Take the source lock, record `RUNNING`, run the source, then record
/// `OK` or `FAILED` while still holding the lock.
async fn run_locked_source(
    kind: SourceKind,
    ctx: &WorkerContext,
) -> anyhow::Result<Option<RunStats>> {
    let name = kind.as_str();
    let expected_interval = kind.expected_interval(&ctx.config);

    run_locked(&ctx.pool, name, async {
        let started_at = Utc::now();

        upsert_heartbeat(
            &ctx.pool,
            name,
            HeartbeatStatus::Running,
            expected_interval,
            RunStats::default(),
            None,
        )
        .await?;

        match run_source(kind, ctx).await {
            Ok(stats) => {
                record_success(
                    name,
                    record_worker_run(
                        &ctx.pool,
                        name,
                        started_at,
                        Utc::now(),
                        HeartbeatStatus::Ok,
                        stats,
                        None,
                    ),
                    upsert_heartbeat(
                        &ctx.pool,
                        name,
                        HeartbeatStatus::Ok,
                        expected_interval,
                        stats,
                        None,
                    ),
                )
                .await?;

                Ok(stats)
            }
            Err(error) => {
                let message = short_error(&error);

                // Prefer recording the failed run even when the heartbeat write
                // also fails, so the history still shows the attempt.
                if let Err(heartbeat_error) = upsert_heartbeat(
                    &ctx.pool,
                    name,
                    HeartbeatStatus::Failed,
                    expected_interval,
                    RunStats::default(),
                    Some(&message),
                )
                .await
                {
                    tracing::warn!(
                        source = name,
                        %heartbeat_error,
                        "could not record failed heartbeat"
                    );
                }

                if let Err(run_error) = record_worker_run(
                    &ctx.pool,
                    name,
                    started_at,
                    Utc::now(),
                    HeartbeatStatus::Failed,
                    RunStats::default(),
                    Some(&message),
                )
                .await
                {
                    tracing::warn!(
                        source = name,
                        %run_error,
                        "could not record failed worker run"
                    );
                }

                Err(error)
            }
        }
    })
    .await
}

async fn source_loop(kind: SourceKind, ctx: WorkerContext) -> anyhow::Result<()> {
    let interval = kind.interval(&ctx.config);
    let backoff_base = MIN_BACKOFF.min(interval);
    let backoff_cap = kind.backoff_cap(&ctx.config);
    let mut failures = 0_u32;

    loop {
        match run_locked_source(kind, &ctx).await {
            Ok(Some(stats)) => {
                failures = 0;
                tracing::info!(
                    source = kind.as_str(),
                    seen = stats.seen,
                    changed = stats.changed,
                    "source run complete"
                );
                tokio::time::sleep(interval).await;
            }
            Ok(None) => {
                tracing::debug!(
                    source = kind.as_str(),
                    "another replica holds the advisory lock"
                );
                tokio::time::sleep(interval).await;
            }
            Err(error) => {
                // A rejected APRS-IS login is a configuration problem, not a
                // transient network failure; retrying cannot fix a bad
                // sponsor callsign and would hot-loop the server.
                if kind == SourceKind::Aprs && error.to_string().contains("login rejected") {
                    return Err(error);
                }
                failures = failures.saturating_add(1);
                let delay = backoff_delay(backoff_base, failures, backoff_cap);
                tracing::warn!(
                    source = kind.as_str(),
                    %error,
                    ?delay,
                    "source run failed; backing off"
                );
                tokio::time::sleep(delay).await;
            }
        }
    }
}

async fn maintenance_loop(
    pool: PgPool,
    aprs_retention_hours: i64,
    mesh_position_retention_days: i64,
) -> anyhow::Result<()> {
    let mut failures = 0_u32;
    loop {
        match run_maintenance_with_retention(
            &pool,
            aprs_retention_hours,
            mesh_position_retention_days,
        )
        .await
        {
            Ok(()) => {
                failures = 0;
                tokio::time::sleep(MAINTENANCE_INTERVAL).await;
            }
            Err(error) => {
                failures = failures.saturating_add(1);
                let delay = maintenance_retry_delay(failures);
                tracing::warn!(%error, ?delay, "live retention failed; retrying sooner");
                tokio::time::sleep(delay).await;
            }
        }
    }
}

/// Short exponential retry after a failed maintenance run, capped well below
/// the daily success cadence so a transient database error does not skip
/// retention for a whole day.
fn maintenance_retry_delay(failures: u32) -> Duration {
    backoff_delay(MIN_BACKOFF, failures, MAINTENANCE_RETRY_CAP)
}

fn backoff_delay(base: Duration, failures: u32, cap: Duration) -> Duration {
    let exponent = failures.saturating_sub(1).min(16);
    let factor = 1_u32 << exponent;
    base.saturating_mul(factor).min(cap)
}

/// The redacted stderr line printed for a failed source in `--once` mode.
fn failure_message(kind: SourceKind, error: &anyhow::Error) -> String {
    format!("{:<12} FAILED  {}", kind.as_str(), short_error(error))
}

async fn seed_websdr(args: SeedWebsdrArgs, config: Config) -> anyhow::Result<()> {
    let pool = PgPoolOptions::new()
        .max_connections(POOL_MAX_CONNECTIONS)
        .acquire_timeout(Duration::from_secs(5))
        .connect(&config.database_url)
        .await?;

    let stats = live_workers::sources::web_sdr::seed_websdr_with_options(
        &pool,
        &args.file,
        config.websdr_allow_private,
    )
    .await?;

    println!(
        "{:<12} seen {:>6} changed {:>6}",
        "web-sdr", stats.seen, stats.changed
    );
    Ok(())
}

async fn import_websdr(args: ImportWebsdrArgs, config: Config) -> anyhow::Result<()> {
    let pool = PgPoolOptions::new()
        .max_connections(POOL_MAX_CONNECTIONS)
        .acquire_timeout(Duration::from_secs(5))
        .connect(&config.database_url)
        .await?;

    let stats = live_workers::sources::web_sdr::import_kiwi_directory(
        &pool,
        &args.file,
        config.websdr_import_bbox,
    )
    .await?;

    println!(
        "{:<12} seen {:>6} changed {:>6}",
        "websdr-import", stats.seen, stats.changed
    );
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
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
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_and_caps() {
        let base = Duration::from_secs(60);
        let cap = Duration::from_secs(900);

        assert_eq!(backoff_delay(base, 1, cap), Duration::from_secs(60));
        assert_eq!(backoff_delay(base, 2, cap), Duration::from_secs(120));
        assert_eq!(backoff_delay(base, 3, cap), Duration::from_secs(240));
        assert_eq!(backoff_delay(base, 5, cap), Duration::from_secs(900));
        assert_eq!(backoff_delay(base, 100, cap), Duration::from_secs(900));
    }

    #[test]
    fn backoff_respects_a_smaller_cap() {
        let delay = backoff_delay(Duration::from_secs(60), 4, Duration::from_secs(60));
        assert_eq!(delay, Duration::from_secs(60));
    }

    #[test]
    fn maintenance_retries_sooner_than_the_daily_cadence() {
        assert_eq!(maintenance_retry_delay(1), Duration::from_secs(60));
        assert_eq!(maintenance_retry_delay(2), Duration::from_secs(120));
        assert_eq!(maintenance_retry_delay(3), Duration::from_secs(240));
        assert_eq!(maintenance_retry_delay(4), Duration::from_secs(480));
        assert_eq!(maintenance_retry_delay(5), MAINTENANCE_RETRY_CAP);
        assert_eq!(maintenance_retry_delay(100), MAINTENANCE_RETRY_CAP);
        assert!(MAINTENANCE_RETRY_CAP < MAINTENANCE_INTERVAL);
    }

    #[test]
    fn sondehub_is_skipped_when_disabled() {
        let config =
            Config::from_lookup(|key| (key == "SONDEHUB_ENABLED").then(|| "false".to_string()))
                .expect("config");
        let args = RunArgs {
            source: live_workers::cli::SourceSelection::All,
            once: false,
        };

        let kinds = selected_sources(&args, &config).expect("sources");
        assert_eq!(kinds.len(), 4);
        assert!(!kinds.contains(&SourceKind::SondeHub));
    }

    #[test]
    fn selecting_only_a_disabled_sondehub_is_an_error() {
        let config =
            Config::from_lookup(|key| (key == "SONDEHUB_ENABLED").then(|| "false".to_string()))
                .expect("config");
        let args = RunArgs {
            source: live_workers::cli::SourceSelection::SondeHub,
            once: false,
        };

        let error = selected_sources(&args, &config).expect_err("no enabled source");
        assert!(error.to_string().contains("no live sources are enabled"));
    }

    #[test]
    fn aprs_is_skipped_until_enabled_and_configured() {
        let disabled = Config::from_lookup(|_| None).expect("config");
        let args = RunArgs {
            source: live_workers::cli::SourceSelection::All,
            once: false,
        };
        assert!(
            !selected_sources(&args, &disabled)
                .expect("sources")
                .contains(&SourceKind::Aprs)
        );

        let enabled = Config::from_lookup(|key| match key {
            "APRS_ENABLED" => Some("true".to_string()),
            "APRS_CALLSIGN" => Some("SP5ABC".to_string()),
            _ => None,
        })
        .expect("config");
        assert!(
            selected_sources(&args, &enabled)
                .expect("sources")
                .contains(&SourceKind::Aprs)
        );
    }

    #[test]
    fn meshcore_is_skipped_until_explicitly_enabled() {
        let disabled = Config::from_lookup(|_| None).expect("config");
        let args = RunArgs {
            source: live_workers::cli::SourceSelection::All,
            once: false,
        };
        let kinds = selected_sources(&args, &disabled).expect("sources");
        assert!(kinds.contains(&SourceKind::Meshtastic));
        assert!(!kinds.contains(&SourceKind::MeshCore));

        let enabled = Config::from_lookup(|key| match key {
            "LIVE_MESHCORE_ENABLED" => Some("true".to_string()),
            "LIVE_MESHTASTIC_ENABLED" => Some("false".to_string()),
            _ => None,
        })
        .expect("config");
        let kinds = selected_sources(&args, &enabled).expect("sources");
        assert!(!kinds.contains(&SourceKind::Meshtastic));
        assert!(kinds.contains(&SourceKind::MeshCore));
    }

    #[tokio::test]
    async fn successful_run_is_recorded_before_the_heartbeat() {
        let order = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let run_order = std::sync::Arc::clone(&order);
        let heartbeat_order = std::sync::Arc::clone(&order);

        record_success(
            "test-source",
            async move {
                run_order.lock().expect("order").push("run");
                Ok(true)
            },
            async move {
                heartbeat_order.lock().expect("order").push("heartbeat");
                Ok(())
            },
        )
        .await
        .expect("both writes");

        assert_eq!(*order.lock().expect("order"), vec!["run", "heartbeat"]);
    }

    #[tokio::test]
    async fn heartbeat_is_attempted_after_a_failed_run_write() {
        let order = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let run_order = std::sync::Arc::clone(&order);
        let heartbeat_order = std::sync::Arc::clone(&order);

        record_success(
            "test-source",
            async move {
                run_order.lock().expect("order").push("run");
                Err(anyhow::anyhow!("run history unavailable"))
            },
            async move {
                heartbeat_order.lock().expect("order").push("heartbeat");
                Ok(())
            },
        )
        .await
        .expect("the heartbeat write still runs");

        assert_eq!(*order.lock().expect("order"), vec!["run", "heartbeat"]);
    }

    #[test]
    fn presigned_urls_are_redacted_in_heartbeat_and_cli_errors() {
        let error = anyhow::anyhow!("websocket closed").context(
            "polling the SondeHub stream \
             wss://ws-reader.v2.sondehub.org/mqtt?token=super-secret",
        );

        // This is the exact string `run_locked_source` persists in
        // `worker_heartbeats.last_error`.
        let heartbeat = short_error(&error);
        assert!(!heartbeat.contains("super-secret"), "{heartbeat}");
        assert!(
            heartbeat.contains("wss://ws-reader.v2.sondehub.org/mqtt"),
            "{heartbeat}"
        );

        // This is the exact line `run_once` prints to stderr.
        let cli = failure_message(SourceKind::SondeHub, &error);
        assert!(!cli.contains("super-secret"), "{cli}");
        assert!(cli.contains("sondehub"), "{cli}");
        assert!(cli.contains("FAILED"), "{cli}");
        assert!(
            cli.contains("wss://ws-reader.v2.sondehub.org/mqtt"),
            "{cli}"
        );
    }
}
