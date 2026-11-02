//! Shared runtime context passed to every source task.

use std::sync::Arc;

use sqlx::PgPool;

use crate::config::Config;

/// Database pool, configuration, and HTTP client shared by source tasks.
#[derive(Clone)]
pub struct WorkerContext {
    pub pool: PgPool,
    pub config: Arc<Config>,
    pub http: reqwest::Client,
    /// True when the binary runs with `--once`; long-lived stream sources stop
    /// after their configured once window instead of reconnecting forever.
    pub once: bool,
}

impl WorkerContext {
    /// Build a context with an HTTP client that carries the configured
    /// User-Agent and timeout.
    pub fn new(pool: PgPool, config: Arc<Config>) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(config.user_agent.as_str())
            .timeout(config.http_timeout)
            .build()?;

        Ok(Self {
            pool,
            config,
            http,
            once: false,
        })
    }
}
