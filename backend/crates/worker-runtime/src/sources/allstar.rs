//! AllStarLink AllMon node directory (Phase C8a).
//!
//! `allmondb.php` is a pipe-delimited `node|callsign|description|location`
//! listing with no header. Only nodes with a Polish callsign are stored; the
//! free-text location is kept as text and is never geocoded. `gennodes.php`
//! contains connection data and IP addresses and is never fetched by this
//! worker. The worker writes `amateur_nodes`/`amateur_networks` only; it never
//! touches UKE `stations`/`network_sites` or C11 `broadcast_*`.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use reqwest::header::USER_AGENT;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

pub const SOURCE: &str = "ALLSTAR";
const MAX_REQUESTS_PER_RUN: usize = 1;
pub const NETWORK_ID: &str = "ALLSTAR";
pub const LICENSE: &str = "CC BY-SA 4.0";
pub const ATTRIBUTION: &str = "Dane: AllStarLink (CC BY-SA 4.0)";
pub const DEFAULT_ENDPOINT: &str = "https://allmondb.allstarlink.org/allmondb.php";
pub const USER_AGENT_VALUE: &str = "rf-platform-allstar/0.1";

/// The smallest Polish-node snapshot treated as complete. The live AllMon
/// sample has 76 case-insensitive two-letter prefix matches; ten are
/// non-callsign labels (`SPOTNIK-ASL`, `SouthWest Hub`, and eight `SPARE`
/// variants), leaving 66 valid Polish nodes. Anything below this floor is a
/// truncated fetch or a format change, not a legitimate six-hour update.
pub const MIN_POLISH_NODES: usize = 30;

const REQUEST_TIMEOUT_SECS: u64 = 30;
const MAX_BODY_BYTES: u64 = 4 * 1024 * 1024;
const BATCH_SIZE: usize = 500;
const POLISH_PREFIXES: [&str; 7] = ["SP", "SQ", "SR", "SN", "SO", "HF", "3Z"];

/// One AllStar node parsed from an AllMon line. Coordinates and radio fields
/// are deliberately absent: AllMon supplies none, and the free-text location
/// must not be turned into a point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllstarNode {
    pub external_id: String,
    pub callsign: String,
    pub name: Option<String>,
    pub location_text: Option<String>,
    pub raw: Value,
}

/// The parsed Polish nodes plus the number of AllMon data lines rejected by
/// the shape, identity, or callsign checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllstarSnapshot {
    pub nodes: Vec<AllstarNode>,
    pub source_rows: usize,
    pub skipped: usize,
}

fn optional(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// Splits an AllMon line into the four documented fields. Additional pipes
/// belong to the free-text location, which is allowed to contain `|`.
fn split_fields(line: &str) -> Option<(&str, &str, &str, &str)> {
    let mut parts = line.splitn(4, '|');
    let node = parts.next()?;
    let callsign = parts.next()?;
    let description = parts.next()?;
    let location = parts.next()?;
    Some((node, callsign, description, location))
}

/// A Polish callsign starts with one of the documented prefixes followed by a
/// district digit (`SP9TT`, `SQ5FBI`, `SR5P`, `HF4ALL`, `3Z9TEST`). Requiring
/// the digit rejects non-callsign labels such as `SPARE` and `SPOTNIK-ASL`
/// that happen to start with `SP`.
fn polish_callsign(callsign: &str) -> bool {
    let callsign = callsign.trim().to_ascii_uppercase();
    let mut chars = callsign.chars();
    let prefix: String = chars.by_ref().take(2).collect();
    POLISH_PREFIXES.contains(&prefix.as_str())
        && chars.next().is_some_and(|digit| digit.is_ascii_digit())
}

/// Parses the complete AllMon listing. Blank lines and the semicolon-prefixed
/// generated footer are ignored. Every other line must have at least four pipe
/// fields, a positive integer node number, and a Polish callsign; extra pipes
/// are kept as part of the free-text location. Invalid lines are counted in
/// `skipped` instead of failing the snapshot. Duplicate node numbers collapse
/// to the last line and also count as skipped.
pub fn parse(body: &[u8]) -> Result<AllstarSnapshot> {
    let text = std::str::from_utf8(body).context("AllStar AllMon response is not valid UTF-8")?;

    let mut nodes: BTreeMap<u64, AllstarNode> = BTreeMap::new();
    let mut source_rows = 0_usize;
    let mut skipped = 0_usize;

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        source_rows += 1;

        let Some((node, callsign, description, location)) = split_fields(line) else {
            skipped += 1;
            continue;
        };

        let Some(node_number) = node.trim().parse::<u64>().ok().filter(|number| *number > 0) else {
            skipped += 1;
            continue;
        };
        let callsign = callsign.trim();
        if !polish_callsign(callsign) {
            skipped += 1;
            continue;
        }

        let external_id = node_number.to_string();
        let callsign = callsign.to_ascii_uppercase();
        let name = optional(description);
        let location_text = optional(location);
        let raw = json!({
            "node": external_id,
            "callsign": callsign,
            "description": name,
            "location": location_text,
        });
        let node = AllstarNode {
            external_id: external_id.clone(),
            callsign,
            name,
            location_text,
            raw,
        };
        if nodes.insert(node_number, node).is_some() {
            skipped += 1;
        }
    }

    Ok(AllstarSnapshot {
        nodes: nodes.into_values().collect(),
        source_rows,
        skipped,
    })
}

/// Rejects any configured endpoint whose path is `gennodes.php`. AllStar's
/// `gennodes.php` exposes connection data and IP addresses; only `allmondb.php`
/// may ever be fetched.
fn is_gennodes_url(url: &str) -> bool {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .trim_end_matches('/')
        .to_ascii_lowercase();
    path.ends_with("gennodes.php")
}

/// Rejects a truncated or partial Polish snapshot before it can touch the
/// catalog. The hard floor protects the first ingest; the half-of-current guard
/// protects a previously complete catalog from a still-above-floor but
/// truncated listing.
pub fn ensure_complete(snapshot: &AllstarSnapshot, current: i64) -> Result<()> {
    let count = snapshot.nodes.len();
    if count < MIN_POLISH_NODES {
        bail!("snapshot has {count} Polish nodes, below the {MIN_POLISH_NODES}-node minimum");
    }
    if current > 0 && (count as i64) * 2 < current {
        bail!("snapshot has {count} Polish nodes, below half of the current {current}");
    }
    Ok(())
}

fn metadata(snapshot: &AllstarSnapshot) -> Value {
    json!({
        "nodes": snapshot.nodes.len(),
        "poland_nodes": snapshot.nodes.len(),
        "source_rows": snapshot.source_rows,
        "skipped_rows": snapshot.skipped,
    })
}

async fn current_count(pool: &PgPool) -> Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = $1")
            .bind(NETWORK_ID)
            .fetch_one(pool)
            .await?,
    )
}

async fn touch_network(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    now: DateTime<Utc>,
    snapshot: &AllstarSnapshot,
    license: &str,
    attribution: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO amateur_networks
             (network_id, name, mode, operator, homepage, source_key, license,
              attribution, auth_mode, enabled, metadata, first_seen, last_seen,
              fetched_at)
         VALUES
             ('ALLSTAR', 'AllStarLink', 'AllStar', 'AllStarLink',
              'https://allstarlink.org/', 'ALLSTAR', $1, $2, 'FREE_NO_KEY', true,
              $3, now(), $4, $4)
         ON CONFLICT (network_id) DO UPDATE SET
             last_seen = EXCLUDED.last_seen,
             fetched_at = EXCLUDED.fetched_at,
             metadata = EXCLUDED.metadata",
    )
    .bind(license)
    .bind(attribution)
    .bind(metadata(snapshot))
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn upsert_nodes(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    rows: &[&AllstarNode],
    now: DateTime<Utc>,
    license: &str,
    attribution: &str,
) -> Result<()> {
    for chunk in rows.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO amateur_nodes
                 (network_id, external_id, callsign, name, modes, location_text,
                  country_code, source_key, license, attribution, confidence,
                  fetched_at, raw)
             ",
        );
        query.push_values(chunk, |mut row, node| {
            row.push_bind(NETWORK_ID)
                .push_bind(&node.external_id)
                .push_bind(&node.callsign)
                .push_bind(&node.name)
                .push_bind(vec!["AllStar".to_string()])
                .push_bind(&node.location_text)
                .push_bind("PL")
                .push_bind(SOURCE)
                .push_bind(license)
                .push_bind(attribution)
                .push_bind("UNKNOWN")
                .push_bind(now)
                .push_bind(&node.raw);
        });
        query.push(
            " ON CONFLICT (network_id, external_id) DO UPDATE SET
                 callsign = EXCLUDED.callsign,
                 name = EXCLUDED.name,
                 modes = EXCLUDED.modes,
                 location_text = EXCLUDED.location_text,
                 country_code = EXCLUDED.country_code,
                 license = EXCLUDED.license,
                 attribution = EXCLUDED.attribution,
                 confidence = EXCLUDED.confidence,
                 fetched_at = EXCLUDED.fetched_at,
                 raw = EXCLUDED.raw",
        );
        query.build().execute(&mut **tx).await?;
    }
    Ok(())
}

/// Upserts a complete Polish snapshot, excludes opted-out nodes, and prunes
/// rows missing from the listing. The caller applies [`ensure_complete`] before
/// this function, so every snapshot here is allowed to prune.
async fn sync_snapshot(
    pool: &PgPool,
    snapshot: &AllstarSnapshot,
    now: DateTime<Utc>,
    license: &str,
    attribution: &str,
) -> Result<RunStats> {
    let seen = snapshot.nodes.len() as i64;
    let mut tx = pool.begin().await?;

    touch_network(&mut tx, now, snapshot, license, attribution).await?;

    let optouts: Vec<String> =
        sqlx::query_scalar("SELECT external_id FROM amateur_optouts WHERE network_id = $1")
            .bind(NETWORK_ID)
            .fetch_all(&mut *tx)
            .await?;
    if !optouts.is_empty() {
        sqlx::query(
            "DELETE FROM amateur_nodes
             WHERE network_id = $1 AND external_id = ANY($2::text[])",
        )
        .bind(NETWORK_ID)
        .bind(&optouts)
        .execute(&mut *tx)
        .await?;
    }
    let opted_out: HashSet<&str> = optouts.iter().map(String::as_str).collect();
    let rows: Vec<&AllstarNode> = snapshot
        .nodes
        .iter()
        .filter(|node| !opted_out.contains(node.external_id.as_str()))
        .collect();
    upsert_nodes(&mut tx, &rows, now, license, attribution).await?;
    let written = rows.len() as i64;

    let pruned = sqlx::query(
        "DELETE FROM amateur_nodes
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
            "AllStar removed nodes missing from the snapshot"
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
            let message = format!("AllStar request failed: {}", error.without_url());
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
        let message = format!("AllStar rate limited: HTTP {status}");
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
        let message = format!("AllStar fetch failed: HTTP {status}");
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
        let message = "AllStar response exceeds the 4 MiB limit";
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
            let message = "AllStar response exceeds the 4 MiB limit";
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
            let message = format!("AllStar body read failed: {}", error.without_url());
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

/// Fetches and imports the Polish subset of the complete AllMon listing. A
/// snapshot below [`MIN_POLISH_NODES`] or below half of the stored catalog is
/// rejected before any write, so a truncated response cannot shrink the
/// catalog.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    if !policy.enabled {
        bail!("source ALLSTAR is disabled");
    }
    if policy.license_status != "approved" {
        bail!(
            "source ALLSTAR is not approved (licence status {})",
            policy.license_status
        );
    }

    let url = policy
        .bulk_source_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_ENDPOINT);
    if is_gennodes_url(url) {
        bail!("AllStar gennodes.php is never fetched; configure allmondb.php");
    }

    let now = Utc::now();
    let budget = fetch_runtime::reserve_budget(pool, SOURCE, now).await?;
    if !budget.allowed {
        tracing::info!(
            next_allowed_at = ?budget.next_allowed_at,
            "AllStar budget exhausted; skipping fetch"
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

    let request_key = http_cache::redacted_key("allstar", &["snapshot"]);
    if http_cache::cache_backoff_active(pool, SOURCE, &request_key, now).await? {
        tracing::info!("AllStar request is in cache backoff; skipping fetch");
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
            let message = format!("AllStar snapshot rejected: {error}");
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
        let message = format!("AllStar snapshot rejected: {error}");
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

    let license = policy.license.as_deref().unwrap_or(LICENSE);
    let attribution = policy.attribution.as_deref().unwrap_or(ATTRIBUTION);
    let stats = match sync_snapshot(pool, &snapshot, now, license, attribution).await {
        Ok(stats) => stats,
        Err(error) => {
            let message = format!(
                "AllStar snapshot sync failed: {}",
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
        "AllStar Polish node snapshot upserted"
    );

    Ok(Some(stats))
}
