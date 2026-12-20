use std::io::BufRead;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use api_server::auth::password::validate_password;
use api_server::request_log::{
    RequestLogHandle, WRITER_BATCH_SIZE, WRITER_FLUSH_INTERVAL, WRITER_SHUTDOWN_TIMEOUT,
    run_request_log_pruner, run_request_log_writer, shutdown_request_log_writer,
};
use api_server::{ApiConfig, AppState, app, hash_password};
use clap::{Parser, Subcommand};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(name = "api-server", version, about = "RF platform API server")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run the HTTP API server (default).
    Serve,
    /// Administrative commands.
    Admin {
        #[command(subcommand)]
        command: AdminCommand,
    },
}

#[derive(Debug, Subcommand)]
enum AdminCommand {
    /// Create an admin account, reading the password from stdin.
    Create {
        #[arg(long)]
        username: String,
        /// Read the password from stdin instead of an argument.
        #[arg(long)]
        password_stdin: bool,
    },
    /// Rebuild the derived state-history tables from station history.
    BackfillState,
    /// Apply pinned city centroids to existing city-only stations.
    BackfillCityCentroids {
        /// Report what would change without writing.
        #[arg(long)]
        dry_run: bool,
        /// Candidate rows read per transaction.
        #[arg(long, default_value_t = 500)]
        batch_size: i64,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();

    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    match Cli::parse().command.unwrap_or(Command::Serve) {
        Command::Serve => serve().await,
        Command::Admin {
            command:
                AdminCommand::Create {
                    username,
                    password_stdin,
                },
        } => create_admin(&username, password_stdin).await,
        Command::Admin {
            command: AdminCommand::BackfillState,
        } => backfill_state().await,
        Command::Admin {
            command:
                AdminCommand::BackfillCityCentroids {
                    dry_run,
                    batch_size,
                },
        } => backfill_city_centroids(dry_run, batch_size).await,
    }
}

async fn serve() -> anyhow::Result<()> {
    let config = Arc::new(ApiConfig::from_env()?);
    let bind = config.bind;

    let db = sqlx::postgres::PgPoolOptions::new()
        .acquire_timeout(Duration::from_secs(5))
        .connect_lazy(&config.database_url)?;
    // Keep readiness independent from the request pool: a map-tile burst can
    // occupy all request connections for seconds, and a 503 on /ready during a
    // deploy health check triggers a rollback.
    let ready_db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(2))
        .connect_lazy(&config.database_url)?;
    let redis = deadpool_redis::Config::from_url(&config.redis_url)
        .create_pool(Some(deadpool_redis::Runtime::Tokio1))?;

    // Request logging is enabled by default in the server. Test constructors
    // (`AppState::for_test*`) keep a disabled no-op handle instead. When
    // enabled, the bounded channel, batch writer, and retention pruner run for
    // the process lifetime; disabling the env flag skips all of them.
    let (request_log, request_log_writer, request_log_pruner) = if config.api_request_log_enabled {
        let (handle, rx) = RequestLogHandle::channel(config.api_request_log_queue_capacity);
        let writer = tokio::spawn(run_request_log_writer(
            db.clone(),
            rx,
            WRITER_BATCH_SIZE,
            WRITER_FLUSH_INTERVAL,
        ));
        let pruner = tokio::spawn(run_request_log_pruner(
            db.clone(),
            config.api_request_log_retention_days,
        ));
        (handle, Some(writer), Some(pruner))
    } else {
        tracing::info!("API request log is disabled");
        (RequestLogHandle::disabled(), None, None)
    };

    let metrics = if config.metrics_active() {
        let handle = api_server::metrics::install_recorder()?;
        Some(api_server::metrics::MetricsState::new(handle))
    } else {
        if config.metrics_enabled {
            tracing::info!("METRICS_BEARER_TOKEN is unset or empty; /metrics is disabled (404)");
        } else {
            tracing::info!("Prometheus metrics are disabled");
        }
        None
    };

    let state = AppState {
        db,
        ready_db,
        redis,
        manual_store: api_server::manual_store::ManualImportStore::from_env_for(
            config.environment.is_production(),
        )?,
        config,
        events: api_server::events::EventHub::default(),
        request_log,
        metrics,
        flags: api_server::feature_flags::FlagStore::new(),
    };

    // The SSE stream is fed by one process-lifetime PostgreSQL listener. It
    // reconnects with backoff on database errors; tests construct app() without
    // spawning it so they never touch the shared database.
    let alert_listener = api_server::events::spawn_alert_listener(
        state.config.database_url.clone(),
        state.events.clone(),
    );
    let mut request_log_writer = request_log_writer;
    let mut request_log_pruner = request_log_pruner;
    let metrics_gauges = state
        .metrics
        .as_ref()
        .map(|_| api_server::metrics::spawn_gauge_updater(state.clone()));

    let listener = tokio::net::TcpListener::bind(bind).await?;
    tracing::info!(
        api_request_log_enabled = state.request_log.enabled(),
        metrics_enabled = state.metrics.is_some(),
        "api-server listening on {bind}"
    );

    let router = app(state.clone());
    // Once the signal arrives, close open SSE streams before waiting for
    // graceful shutdown to finish; the hub's broadcast sender never ends on
    // its own. Cleanup below runs unconditionally after `serve` returns.
    let graceful_shutdown = graceful_shutdown_with_events(shutdown_signal(), state.events.clone());
    let serve_result = axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(graceful_shutdown)
    .await;

    // Shutdown order matters for the final request-log flush: stop the gauge
    // updater (which holds an AppState clone) and drop the local state/router
    // sender clones so the writer's channel closes and it flushes its final
    // batch. The writer join is bounded; the pruner is aborted. The alert
    // listener is also stopped before the process exits.
    if let Some(gauges) = metrics_gauges {
        gauges.abort();
        let _ = gauges.await;
    }
    drop(state);
    let _ = shutdown_request_log_writer(&mut request_log_writer, WRITER_SHUTDOWN_TIMEOUT).await;
    if let Some(pruner) = request_log_pruner.take() {
        pruner.abort();
        let _ = pruner.await;
    }
    if !alert_listener.is_finished() {
        alert_listener.abort();
        let _ = alert_listener.await;
    }

    serve_result?;
    Ok(())
}

async fn create_admin(username: &str, password_stdin: bool) -> anyhow::Result<()> {
    if !password_stdin {
        anyhow::bail!("admin create requires --password-stdin");
    }

    let username = username.trim();
    if username.is_empty() {
        anyhow::bail!("username must not be empty");
    }

    let password = read_password_stdin()?;
    validate_admin_credentials(username, &password)?;

    // Account creation only needs Postgres; do not require Redis or bind
    // settings for a DB-only seed job.
    let database_url =
        std::env::var("DATABASE_URL").map_err(|_| anyhow::anyhow!("DATABASE_URL must be set"))?;
    let password_hash = hash_password(&password).map_err(|error| anyhow::anyhow!("{error}"))?;

    let pool = sqlx::postgres::PgPoolOptions::new()
        .acquire_timeout(Duration::from_secs(5))
        .connect(&database_url)
        .await?;

    let result = sqlx::query(
        "INSERT INTO users (username, password_hash, role)
         VALUES ($1, $2, 'admin')",
    )
    .bind(username)
    .bind(password_hash)
    .execute(&pool)
    .await;

    match result {
        Ok(_) => Ok(()),
        Err(error)
            if error
                .as_database_error()
                .is_some_and(|database_error| database_error.is_unique_violation()) =>
        {
            anyhow::bail!("user {username:?} already exists")
        }
        Err(error) => Err(error.into()),
    }
}

async fn backfill_state() -> anyhow::Result<()> {
    // The backfill only needs Postgres; do not require Redis or bind settings
    // for a DB-only maintenance job.
    let database_url =
        std::env::var("DATABASE_URL").map_err(|_| anyhow::anyhow!("DATABASE_URL must be set"))?;

    let pool = sqlx::postgres::PgPoolOptions::new()
        .acquire_timeout(Duration::from_secs(5))
        .connect(&database_url)
        .await?;

    let counts = api_server::admin::backfill::backfill_state_history(&pool)
        .await
        .map_err(|error| anyhow::anyhow!("{error}"))?;

    println!(
        "backfilled state history: {} station rows, {} channel rows, {} network-site rows",
        counts.stations, counts.channels, counts.network_sites
    );

    Ok(())
}

async fn backfill_city_centroids(dry_run: bool, batch_size: i64) -> anyhow::Result<()> {
    // The backfill only needs Postgres; do not require Redis or bind settings
    // for a DB-only maintenance job.
    let database_url =
        std::env::var("DATABASE_URL").map_err(|_| anyhow::anyhow!("DATABASE_URL must be set"))?;

    let pool = sqlx::postgres::PgPoolOptions::new()
        .acquire_timeout(Duration::from_secs(5))
        .connect(&database_url)
        .await?;

    let counts =
        api_server::admin::city_centroids::backfill_city_centroids(&pool, dry_run, batch_size)
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;

    println!(
        "city centroid backfill{}: {} candidates, {} updated, {} skipped",
        if dry_run { " (dry run)" } else { "" },
        counts.candidates,
        counts.updated,
        counts.skipped
    );
    tracing::info!(
        dry_run,
        candidates = counts.candidates,
        updated = counts.updated,
        skipped = counts.skipped,
        "city centroid backfill finished"
    );

    Ok(())
}

fn read_password_stdin() -> anyhow::Result<String> {
    let mut password = String::new();
    std::io::stdin().lock().read_line(&mut password)?;
    Ok(password.trim_end_matches(['\n', '\r']).to_string())
}

/// Validate bootstrap credentials with the same policy as every API path.
///
/// Keeping this separate from the stdin/database plumbing makes the bootstrap
/// CLI's blank-password behavior testable without a live database.
fn validate_admin_credentials(username: &str, password: &str) -> anyhow::Result<()> {
    if username.is_empty() {
        anyhow::bail!("username must not be empty");
    }
    validate_password(username, password).map_err(|error| anyhow::anyhow!("{error}"))
}

/// Wait for the shutdown signal, then close SSE streams before axum waits for
/// graceful shutdown to drain active connections.
async fn graceful_shutdown_with_events<F>(signal: F, events: api_server::events::EventHub)
where
    F: std::future::Future<Output = ()>,
{
    signal.await;
    events.shutdown();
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
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    tracing::info!("shutdown signal received");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bootstrap_admin_credentials_use_the_shared_password_policy() {
        for blank in ["", " ", "            "] {
            let error = validate_admin_credentials("admin", blank)
                .expect_err("a blank bootstrap password must be rejected");
            assert_eq!(
                error.to_string(),
                "password must not be blank",
                "the bootstrap CLI must share the API's blank-password message"
            );
        }

        let error = validate_admin_credentials("admin", "elevenchars")
            .expect_err("an 11-character bootstrap password must be rejected");
        assert_eq!(
            error.to_string(),
            format!(
                "password must be {} to {} characters",
                api_server::auth::password::MIN_PASSWORD_CHARS,
                api_server::auth::password::MAX_PASSWORD_CHARS
            )
        );

        validate_admin_credentials("admin", "twelve chars")
            .expect("a valid bootstrap password must be accepted");
    }

    #[tokio::test]
    async fn graceful_shutdown_signals_the_event_hub_after_the_signal() {
        let hub = api_server::events::EventHub::default();
        let (signal_tx, signal_rx) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(graceful_shutdown_with_events(
            async move {
                let _ = signal_rx.await;
            },
            hub.clone(),
        ));
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert!(!hub.is_shutdown(), "hub must stay open before the signal");
        signal_tx.send(()).expect("send shutdown signal");
        task.await.expect("shutdown task");
        assert!(hub.is_shutdown(), "shutdown must close the event hub");
    }
}
