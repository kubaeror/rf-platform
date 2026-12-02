//! One manual-worker run: source policy, single-flight lock, claim, record.

use std::future::Future;
use std::time::Duration;

use anyhow::{Result, bail};
use blob_store::ManualImportStore;
use chrono::Utc;
use sqlx::{PgPool, Postgres};

use crate::heartbeat::{HeartbeatStatus, RunStats, record_run, upsert_heartbeat};
use crate::manual::{claim_next, mark_failed};

pub const EXPECTED_INTERVAL: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerSource {
    RepeaterBook,
}

impl WorkerSource {
    pub fn worker_name(self) -> &'static str {
        match self {
            Self::RepeaterBook => "repeaterbook",
        }
    }

    pub fn source_key(self) -> &'static str {
        match self {
            Self::RepeaterBook => "REPEATERBOOK",
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
pub struct SourcePolicy {
    pub enabled: bool,
    pub license_status: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
}

pub async fn load_policy(pool: &PgPool, source_key: &str) -> Result<SourcePolicy> {
    sqlx::query_as::<_, SourcePolicy>(
        "SELECT enabled, license_status, license, attribution
         FROM source_catalog
         WHERE key = $1",
    )
    .bind(source_key)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| anyhow::anyhow!("unknown source {source_key}"))
}

/// Run one claim/process cycle. The adapter is filled in by the next task; until
/// then a claimed row is failed explicitly instead of being left PARSING.
pub async fn run_once(
    pool: &PgPool,
    store: &ManualImportStore,
    source: WorkerSource,
) -> Result<Option<RunStats>> {
    let started_at = Utc::now();
    let result = run_inner(pool, store, source).await;

    let (status, stats, error) = match &result {
        Ok(Some(stats)) => (HeartbeatStatus::Ok, *stats, None),
        Ok(None) => (HeartbeatStatus::Ok, RunStats::default(), None),
        Err(error) => (
            HeartbeatStatus::Failed,
            RunStats::default(),
            Some(error.to_string()),
        ),
    };

    upsert_heartbeat(
        pool,
        source.worker_name(),
        status,
        EXPECTED_INTERVAL,
        stats,
        error.as_deref(),
    )
    .await?;
    record_run(
        pool,
        source.worker_name(),
        started_at,
        Utc::now(),
        status,
        stats,
        error.as_deref(),
    )
    .await?;

    result
}

async fn run_inner(
    pool: &PgPool,
    _store: &ManualImportStore,
    source: WorkerSource,
) -> Result<Option<RunStats>> {
    let policy = load_policy(pool, source.source_key()).await?;
    if !policy.enabled {
        bail!("source {} is disabled", source.source_key());
    }
    if policy.license_status != "approved" {
        bail!(
            "source {} is not approved (license {})",
            source.source_key(),
            policy.license_status
        );
    }

    let outcome = with_source_lock(pool, source.source_key(), async {
        let Some(claimed) = claim_next(pool, source.source_key()).await? else {
            return Ok(None);
        };

        mark_failed(pool, claimed.id, "manual adapter is not implemented yet").await?;
        Ok(None)
    })
    .await?;

    Ok(outcome.flatten())
}

async fn with_source_lock<F, T>(pool: &PgPool, source_key: &str, operation: F) -> Result<Option<T>>
where
    F: Future<Output = Result<T>>,
{
    let mut tx = pool.begin().await?;
    let acquired: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(source_key)
            .fetch_one(&mut *tx)
            .await?;

    if !acquired {
        tx.rollback().await?;
        return Ok(None);
    }

    let value = operation.await?;
    tx.commit().await?;
    Ok(Some(value))
}
