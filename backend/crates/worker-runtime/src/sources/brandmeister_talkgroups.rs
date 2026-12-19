//! BrandMeister DMR talkgroups (Phase C8a).
//!
//! `GET /v2/talkgroup` returns a bare JSON object map `{tgid: name}`, not an
//! array. Names are the only payload; devices, hotspots, and coordinates stay
//! in the existing live-worker layer and are never read here. A snapshot is
//! accepted only when it has at least 1,000 unique talkgroups and at least half
//! of the rows already stored; an incomplete response neither replaces nor
//! prunes the catalog.
//!
//! The worker writes `amateur_talkgroups`/`amateur_networks` only; it never
//! touches UKE `stations`/`network_sites` or C11 `broadcast_*`.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use reqwest::header::USER_AGENT;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

pub const SOURCE: &str = "BRANDMEISTER_TALKGROUPS";
const MAX_REQUESTS_PER_RUN: usize = 1;
pub const NETWORK_ID: &str = "BRANDMEISTER";
pub const ATTRIBUTION: &str = "Dane: BrandMeister";
pub const DEFAULT_ENDPOINT: &str = "https://api.brandmeister.network/v2/talkgroup";
pub const USER_AGENT_VALUE: &str = "rf-platform-brandmeister-talkgroups/0.1";

/// The smallest response treated as a complete BrandMeister talkgroup map.
/// The live snapshot has about 1,851 keys; anything below this floor is a
/// truncated fetch or a schema change, not a legitimate weekly update.
pub const MIN_TALKGROUPS: usize = 1_000;

const REQUEST_TIMEOUT_SECS: u64 = 20;
const MAX_BODY_BYTES: u64 = 256 * 1024;
const BATCH_SIZE: usize = 500;

/// One talkgroup parsed from the object map. `external_id` is the decimal tgid
/// so `amateur_talkgroups.external_id` and `tgid` always agree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrandmeisterTalkgroup {
    pub tgid: i32,
    pub name: String,
    pub external_id: String,
    pub raw: Value,
}

/// The unique talkgroups plus the number of map entries rejected by the
/// identity/name checks or collapsed as duplicate tgids.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrandmeisterSnapshot {
    pub talkgroups: Vec<BrandmeisterTalkgroup>,
    pub skipped: usize,
}

/// Parses the BrandMeister object map. Keys must be positive 32-bit tgids;
/// values must be non-blank strings. Blank names, invalid keys, and duplicate
/// tgids (for example `260` and `0260`) are counted in `skipped`; duplicates
/// collapse to the last parsed value. An empty object is structurally valid:
/// the completeness guard is applied by [`ensure_complete`] before any write.
pub fn parse(body: &[u8]) -> Result<BrandmeisterSnapshot> {
    let payload: Value = serde_json::from_slice(body)
        .context("BrandMeister talkgroup response is not valid JSON")?;
    let object = payload
        .as_object()
        .ok_or_else(|| anyhow!("BrandMeister talkgroup response is not a JSON object map"))?;

    let mut talkgroups: BTreeMap<i32, BrandmeisterTalkgroup> = BTreeMap::new();
    let mut skipped = 0_usize;
    for (key, value) in object {
        let Some(tgid) = key.trim().parse::<i32>().ok().filter(|tgid| *tgid > 0) else {
            skipped += 1;
            continue;
        };
        let Some(name) = value
            .as_str()
            .map(str::trim)
            .filter(|name| !name.is_empty())
        else {
            skipped += 1;
            continue;
        };

        let talkgroup = BrandmeisterTalkgroup {
            tgid,
            name: name.to_string(),
            external_id: tgid.to_string(),
            raw: json!({"name": name}),
        };
        if talkgroups.insert(tgid, talkgroup).is_some() {
            skipped += 1;
        }
    }

    Ok(BrandmeisterSnapshot {
        talkgroups: talkgroups.into_values().collect(),
        skipped,
    })
}

/// Rejects a truncated or partial map before it can touch the catalog. The
/// hard floor protects the first ingest; the half-of-current guard protects a
/// previously complete catalog from a still-above-floor but truncated response.
pub fn ensure_complete(snapshot: &BrandmeisterSnapshot, current: i64) -> Result<()> {
    let count = snapshot.talkgroups.len();
    if count < MIN_TALKGROUPS {
        bail!("snapshot has {count} talkgroups, below the {MIN_TALKGROUPS}-row minimum");
    }
    if current > 0 && (count as i64) * 2 < current {
        bail!("snapshot has {count} talkgroups, below half of the current {current}");
    }
    Ok(())
}

fn metadata(snapshot: &BrandmeisterSnapshot) -> Value {
    json!({
        "talkgroups": snapshot.talkgroups.len(),
        "source_rows": snapshot.talkgroups.len() + snapshot.skipped,
        "skipped_rows": snapshot.skipped,
    })
}

async fn current_count(pool: &PgPool) -> Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM amateur_talkgroups WHERE network_id = $1")
            .bind(NETWORK_ID)
            .fetch_one(pool)
            .await?,
    )
}

async fn touch_network(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    now: DateTime<Utc>,
    snapshot: &BrandmeisterSnapshot,
    attribution: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO amateur_networks
             (network_id, name, mode, operator, homepage, source_key, attribution,
              auth_mode, enabled, metadata, first_seen, last_seen, fetched_at)
         VALUES
             ('BRANDMEISTER', 'BrandMeister', 'DMR', 'BrandMeister',
              'https://brandmeister.network/', $1, $2, 'FREE_NO_KEY', true,
              $3, now(), $4, $4)
         ON CONFLICT (network_id) DO UPDATE SET
             last_seen = EXCLUDED.last_seen,
             fetched_at = EXCLUDED.fetched_at,
             metadata = EXCLUDED.metadata",
    )
    .bind(SOURCE)
    .bind(attribution)
    .bind(metadata(snapshot))
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn upsert_talkgroups(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    rows: &[&BrandmeisterTalkgroup],
    now: DateTime<Utc>,
) -> Result<()> {
    for chunk in rows.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO amateur_talkgroups
                 (network_id, tgid, name, country_code, source_key, external_id,
                  fetched_at, raw)
             ",
        );
        query.push_values(chunk, |mut row, talkgroup| {
            row.push_bind(NETWORK_ID)
                .push_bind(talkgroup.tgid)
                .push_bind(&talkgroup.name)
                .push("NULL")
                .push_bind(SOURCE)
                .push_bind(&talkgroup.external_id)
                .push_bind(now)
                .push_bind(&talkgroup.raw);
        });
        query.push(
            " ON CONFLICT (network_id, tgid) DO UPDATE SET
                 name = EXCLUDED.name,
                 country_code = EXCLUDED.country_code,
                 source_key = EXCLUDED.source_key,
                 external_id = EXCLUDED.external_id,
                 fetched_at = EXCLUDED.fetched_at,
                 raw = EXCLUDED.raw",
        );
        query.build().execute(&mut **tx).await?;
    }
    Ok(())
}

/// Upserts a complete snapshot, excludes opted-out talkgroups, and prunes rows
/// missing from the snapshot. The caller applies [`ensure_complete`] before
/// this function, so every snapshot here is allowed to prune.
async fn sync_snapshot(
    pool: &PgPool,
    snapshot: &BrandmeisterSnapshot,
    now: DateTime<Utc>,
    attribution: &str,
) -> Result<RunStats> {
    let seen = snapshot.talkgroups.len() as i64;
    let mut tx = pool.begin().await?;

    touch_network(&mut tx, now, snapshot, attribution).await?;

    let optouts: Vec<String> =
        sqlx::query_scalar("SELECT external_id FROM amateur_optouts WHERE network_id = $1")
            .bind(NETWORK_ID)
            .fetch_all(&mut *tx)
            .await?;
    if !optouts.is_empty() {
        sqlx::query(
            "DELETE FROM amateur_talkgroups
             WHERE network_id = $1 AND external_id = ANY($2::text[])",
        )
        .bind(NETWORK_ID)
        .bind(&optouts)
        .execute(&mut *tx)
        .await?;
    }
    let opted_out: HashSet<&str> = optouts.iter().map(String::as_str).collect();
    let rows: Vec<&BrandmeisterTalkgroup> = snapshot
        .talkgroups
        .iter()
        .filter(|talkgroup| !opted_out.contains(talkgroup.external_id.as_str()))
        .collect();
    upsert_talkgroups(&mut tx, &rows, now).await?;
    let written = rows.len() as i64;

    let pruned = sqlx::query(
        "DELETE FROM amateur_talkgroups
         WHERE network_id = $1 AND fetched_at < $2",
    )
    .bind(NETWORK_ID)
    .bind(now)
    .execute(&mut *tx)
    .await?
    .rows_affected() as i64;
    if pruned > 0 {
        tracing::info!(
            pruned,
            written,
            "BrandMeister removed talkgroups missing from the snapshot"
        );
    }

    tx.commit().await?;

    Ok(RunStats {
        seen,
        changed: written,
        skipped: false,
    })
}

struct FetchedSnapshot {
    request_key: String,
    etag: Option<String>,
    last_modified: Option<String>,
    sha256: String,
    body: Vec<u8>,
}

async fn record_cache_error(
    pool: &PgPool,
    request_key: &str,
    now: DateTime<Utc>,
    status: fetch_runtime::ErrorStatus,
    message: &str,
    next_allowed_at: Option<DateTime<Utc>>,
) {
    http_cache::log_record_error(
        pool,
        SOURCE,
        request_key,
        now,
        status,
        message,
        next_allowed_at,
    )
    .await;
}

async fn fetch_snapshot(
    pool: &PgPool,
    client: &reqwest::Client,
    url: &str,
    request_key: &str,
    now: DateTime<Utc>,
) -> Result<Option<FetchedSnapshot>> {
    let conditional = fetch_runtime::conditional_headers(pool, SOURCE, request_key).await?;
    let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, request_key).await?;
    let request = http_cache::apply_conditionals(
        client.get(url).header(USER_AGENT, USER_AGENT_VALUE),
        &conditional,
    );
    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            let message = format!("BrandMeister request failed: {}", error.without_url());
            record_cache_error(
                pool,
                request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }
    };

    let status = response.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        fetch_runtime::record_not_modified(pool, SOURCE, request_key, now).await?;
        return Ok(None);
    }
    let (etag, last_modified) = http_cache::response_validators(&response);
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        let next = http_cache::retry_after_at(response.headers(), now, 3600);
        let message = format!("BrandMeister rate limited: HTTP {status}");
        record_cache_error(
            pool,
            request_key,
            now,
            fetch_runtime::ErrorStatus::RateLimited,
            &message,
            Some(next),
        )
        .await;
        bail!("{message}");
    }
    if !status.is_success() {
        let message = format!("BrandMeister fetch failed: HTTP {status}");
        record_cache_error(
            pool,
            request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &message,
            Some(now + chrono::Duration::hours(1)),
        )
        .await;
        bail!("{message}");
    }

    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        let message = "BrandMeister response exceeds the 256 KiB limit";
        record_cache_error(
            pool,
            request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            message,
            Some(now + chrono::Duration::seconds(300)),
        )
        .await;
        bail!("{message}");
    }
    let body = match response.bytes().await {
        Ok(bytes) if bytes.len() as u64 <= MAX_BODY_BYTES => bytes.to_vec(),
        Ok(_) => {
            let message = "BrandMeister response exceeds the 256 KiB limit";
            record_cache_error(
                pool,
                request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }
        Err(error) => {
            let message = format!("BrandMeister body read failed: {}", error.without_url());
            record_cache_error(
                pool,
                request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }
    };
    let sha256 = hex::encode(Sha256::digest(&body));
    if previous_hash.as_deref() == Some(sha256.as_str()) {
        fetch_runtime::record_success(
            pool,
            SOURCE,
            request_key,
            now,
            etag.as_deref(),
            last_modified.as_deref(),
            &sha256,
        )
        .await?;
        return Ok(None);
    }

    Ok(Some(FetchedSnapshot {
        request_key: request_key.to_string(),
        etag,
        last_modified,
        sha256,
        body,
    }))
}

/// Fetches and imports the complete BrandMeister talkgroup map. A map below
/// [`MIN_TALKGROUPS`] or below half of the stored catalog is rejected before
/// any write, so a truncated response cannot shrink the catalog.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    if !policy.enabled {
        bail!("source BRANDMEISTER_TALKGROUPS is disabled");
    }
    if policy.license_status != "approved" {
        bail!(
            "source BRANDMEISTER_TALKGROUPS is not approved (licence status {})",
            policy.license_status
        );
    }

    let url = policy
        .bulk_source_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_ENDPOINT);

    let now = Utc::now();
    let budget = fetch_runtime::reserve_budget(pool, SOURCE, now).await?;
    if !budget.allowed {
        tracing::info!(
            next_allowed_at = ?budget.next_allowed_at,
            "BrandMeister budget exhausted; skipping fetch"
        );
        return Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }));
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
        .user_agent(USER_AGENT_VALUE)
        .gzip(true)
        .build()?;

    let request_key = http_cache::redacted_key("brandmeister_talkgroups", &["snapshot"]);
    if http_cache::cache_backoff_active(pool, SOURCE, &request_key, now).await? {
        tracing::info!("BrandMeister request is in cache backoff; skipping fetch");
        return Ok(Some(RunStats::default()));
    }
    let cap = http_cache::RequestCap::new(MAX_REQUESTS_PER_RUN);
    http_cache::acquire_request_slot(&cap, pool, SOURCE, &request_key, now).await?;
    let fetched = match fetch_snapshot(pool, &client, url, &request_key, now).await? {
        Some(fetched) => fetched,
        None => return Ok(Some(RunStats::default())),
    };
    let snapshot = match parse(&fetched.body) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            let message = format!("BrandMeister talkgroup snapshot rejected: {error}");
            record_cache_error(
                pool,
                &fetched.request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }
    };

    let current = current_count(pool).await?;
    if let Err(error) = ensure_complete(&snapshot, current) {
        let message = format!("BrandMeister talkgroup snapshot rejected: {error}");
        record_cache_error(
            pool,
            &fetched.request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &message,
            Some(now + chrono::Duration::seconds(300)),
        )
        .await;
        bail!("{message}");
    }

    let attribution = policy.attribution.as_deref().unwrap_or(ATTRIBUTION);
    let stats = match sync_snapshot(pool, &snapshot, now, attribution).await {
        Ok(stats) => stats,
        Err(error) => {
            let message = format!(
                "BrandMeister snapshot sync failed: {}",
                http_cache::without_url_message(&error)
            );
            http_cache::log_record_error(
                pool,
                SOURCE,
                &fetched.request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            return Err(error);
        }
    };

    fetch_runtime::record_success(
        pool,
        SOURCE,
        &fetched.request_key,
        now,
        fetched.etag.as_deref(),
        fetched.last_modified.as_deref(),
        &fetched.sha256,
    )
    .await?;

    tracing::info!(
        seen = stats.seen,
        changed = stats.changed,
        skipped_rows = snapshot.skipped,
        "BrandMeister talkgroup snapshot upserted"
    );

    Ok(Some(stats))
}
