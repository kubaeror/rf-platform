//! M17 Project host-file reflector directory (Phase C8a).
//!
//! `M17Hosts.json` is generated daily from DVRef/MREFD/URFD data. The worker
//! requires the Creative Commons Attribution 4.0 metadata and the DVRef
//! attribution before accepting a snapshot, stores public reflector metadata
//! only, and never derives coordinates. The worker writes
//! `amateur_reflectors`/`amateur_networks` only; it never touches UKE
//! `stations`/`network_sites` or C11 `broadcast_*`.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use reqwest::header::USER_AGENT;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

pub const SOURCE: &str = "M17";
const MAX_REQUESTS_PER_RUN: usize = 1;
pub const NETWORK_ID: &str = "M17";
pub const LICENSE: &str = "CC BY 4.0";
pub const ATTRIBUTION: &str = "M17 Project hostfiles (CC BY 4.0); data provided by DVRef";
pub const DEFAULT_ENDPOINT: &str =
    "https://raw.githubusercontent.com/M17-Project/hostfiles/main/M17Hosts.json";
pub const USER_AGENT_VALUE: &str = "rf-platform-m17/0.1";

/// The smallest host file treated as complete. The live snapshot has 234
/// reflectors; anything below this floor is a truncated fetch or a format
/// change, not a legitimate daily update.
pub const MIN_REFLECTORS: usize = 100;

const REQUEST_TIMEOUT_SECS: u64 = 30;
const MAX_BODY_BYTES: u64 = 1024 * 1024;
const BATCH_SIZE: usize = 500;

/// Technical fields persisted in `amateur_reflectors.raw`. IPv6 addresses,
/// DNS-cache timestamps, and encrypted-module details are not needed and are
/// left out; the selected public host is stored in its own column.
const RAW_KEYS: &[&str] = &[
    "designator",
    "name",
    "slug",
    "modules",
    "port",
    "country",
    "sponsor",
    "last_verified_at",
    "network_type",
    "source",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct M17Metadata {
    pub generated: String,
    pub license: String,
    pub attribution: String,
    pub source_url: Option<String>,
}

/// One reflector parsed from the host file. `host` stores only the public DNS
/// name; raw IPv4 addresses are never stored or served. Coordinates are never
/// part of the payload.
#[derive(Debug, Clone, PartialEq)]
pub struct M17Reflector {
    pub external_id: String,
    pub designator: String,
    pub name: Option<String>,
    pub modules: Vec<String>,
    pub host: Option<String>,
    pub port: Option<i32>,
    pub country_code: Option<String>,
    pub sponsor: Option<String>,
    pub last_verified_at: Option<DateTime<Utc>>,
    pub raw: Value,
}

/// The parsed host file plus the number of reflector rows rejected by the
/// identity checks or collapsed as duplicate designators.
#[derive(Debug, Clone, PartialEq)]
pub struct M17Snapshot {
    pub metadata: M17Metadata,
    pub reflectors: Vec<M17Reflector>,
    pub source_rows: usize,
    pub skipped: usize,
}

fn text(object: &Map<String, Value>, key: &str) -> Option<String> {
    let value = object.get(key)?.as_str()?.trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// Exact licence forms accepted from `_metadata.license`. The live host file
/// publishes the Creative Commons URL; the literal forms are accepted for
/// fixtures/documentation. Substrings, negations, and SA/NC variants are not.
const CC_BY_4_LICENSES: &[&str] = &[
    "cc by 4.0",
    "cc-by-4.0",
    "https://creativecommons.org/licenses/by/4.0",
    "https://creativecommons.org/licenses/by/4.0/",
    "http://creativecommons.org/licenses/by/4.0",
    "http://creativecommons.org/licenses/by/4.0/",
];

/// Exact attribution forms accepted from `_metadata.attribution`. The live
/// file uses the em-dash form; a hyphen and two short forms cover the same
/// DVRef credit without accepting negations or arbitrary extra URLs.
const DVREF_ATTRIBUTIONS: &[&str] = &[
    "reflector data provided by dvref — https://dvref.com/",
    "reflector data provided by dvref - https://dvref.com/",
    "reflector data provided by dvref",
    "data provided by dvref",
];

fn is_cc_by_4(license: &str) -> bool {
    let license = license.trim().to_ascii_lowercase();
    CC_BY_4_LICENSES.contains(&license.as_str())
}

fn is_dvref_attribution(attribution: &str) -> bool {
    let attribution = attribution.trim().to_ascii_lowercase();
    DVREF_ATTRIBUTIONS.contains(&attribution.as_str())
}

fn modules(value: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };

    let mut modules = Vec::new();
    for item in items {
        let module = match item {
            Value::String(value) => value.trim(),
            Value::Object(object) => object
                .get("module")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or(""),
            _ => "",
        };
        if module.is_empty() {
            continue;
        }
        let module = module.to_string();
        if !modules.contains(&module) {
            modules.push(module);
        }
    }
    modules
}

fn port(value: Option<&Value>) -> Option<i32> {
    let value = match value? {
        Value::Number(number) => number.as_i64()?,
        Value::String(value) => value.trim().parse::<i64>().ok()?,
        _ => return None,
    };
    (1..=65_535).contains(&value).then_some(value as i32)
}

fn timestamp(object: &Map<String, Value>, key: &str) -> Option<DateTime<Utc>> {
    let value = text(object, key)?;
    DateTime::parse_from_rfc3339(&value)
        .ok()
        .map(|value| value.with_timezone(&Utc))
}

fn technical_raw(object: &Map<String, Value>) -> Value {
    let mut raw = Map::new();
    for key in RAW_KEYS {
        if let Some(value) = object.get(*key) {
            raw.insert((*key).to_string(), value.clone());
        }
    }
    Value::Object(raw)
}

fn parse_reflector(object: &Map<String, Value>) -> Option<M17Reflector> {
    let designator = text(object, "designator")?;
    let host = text(object, "dns");
    let country_code = text(object, "country").map(|country| country.to_ascii_uppercase());

    Some(M17Reflector {
        external_id: designator.clone(),
        designator,
        name: text(object, "name"),
        modules: modules(object.get("modules")),
        host,
        port: port(object.get("port")),
        country_code,
        sponsor: text(object, "sponsor"),
        last_verified_at: timestamp(object, "last_verified_at"),
        raw: technical_raw(object),
    })
}

/// Parses the complete host file. `_metadata.generated` is the complete-snapshot
/// marker; the licence must be CC BY 4.0 and the attribution must credit DVRef.
/// Reflector rows without a designator are counted in `skipped`; duplicate
/// designators collapse to the last row.
pub fn parse(body: &[u8]) -> Result<M17Snapshot> {
    let payload: Value = serde_json::from_slice(body).context("M17 host file is not valid JSON")?;
    let object = payload
        .as_object()
        .ok_or_else(|| anyhow!("M17 host file is not a JSON object"))?;

    let metadata = object
        .get("_metadata")
        .and_then(Value::as_object)
        .ok_or_else(|| anyhow!("M17 host file has no _metadata object"))?;
    let generated = text(metadata, "generated")
        .ok_or_else(|| anyhow!("M17 host file has no _metadata.generated marker"))?;
    let license = text(metadata, "license")
        .ok_or_else(|| anyhow!("M17 host file has no _metadata.license (CC BY 4.0 required)"))?;
    if !is_cc_by_4(&license) {
        bail!("M17 host file licence {license:?} is not CC BY 4.0");
    }
    let attribution = text(metadata, "attribution").ok_or_else(|| {
        anyhow!("M17 host file has no _metadata.attribution (DVRef attribution required)")
    })?;
    if !is_dvref_attribution(&attribution) {
        bail!("M17 host file attribution is not the expected DVRef attribution: {attribution:?}");
    }

    let rows = object
        .get("reflectors")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("M17 host file has no reflectors array"))?;

    let mut reflectors: BTreeMap<String, M17Reflector> = BTreeMap::new();
    let mut skipped = 0_usize;
    for row in rows {
        match row.as_object().and_then(parse_reflector) {
            Some(reflector) => {
                if reflectors
                    .insert(reflector.external_id.clone(), reflector)
                    .is_some()
                {
                    skipped += 1;
                }
            }
            None => skipped += 1,
        }
    }

    let metadata = M17Metadata {
        generated,
        license,
        attribution,
        source_url: text(metadata, "source_url"),
    };
    Ok(M17Snapshot {
        metadata,
        reflectors: reflectors.into_values().collect(),
        source_rows: rows.len(),
        skipped,
    })
}

/// Rejects a truncated or partial host file before it can touch the catalog.
/// The hard floor protects the first ingest; the half-of-current guard protects
/// a previously complete catalog from a still-above-floor but truncated file.
pub fn ensure_complete(snapshot: &M17Snapshot, current: i64) -> Result<()> {
    let count = snapshot.reflectors.len();
    if count < MIN_REFLECTORS {
        bail!("snapshot has {count} reflectors, below the {MIN_REFLECTORS}-reflector minimum");
    }
    if current > 0 && (count as i64) * 2 < current {
        bail!("snapshot has {count} reflectors, below half of the current {current}");
    }
    Ok(())
}

fn metadata(snapshot: &M17Snapshot) -> Value {
    json!({
        "generated": snapshot.metadata.generated,
        "reflectors": snapshot.reflectors.len(),
        "poland_rows": snapshot
            .reflectors
            .iter()
            .filter(|reflector| reflector.country_code.as_deref() == Some("PL"))
            .count(),
        "source_rows": snapshot.source_rows,
        "skipped_rows": snapshot.skipped,
    })
}

async fn current_count(pool: &PgPool) -> Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM amateur_reflectors WHERE network_id = $1")
            .bind(NETWORK_ID)
            .fetch_one(pool)
            .await?,
    )
}

async fn touch_network(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    now: DateTime<Utc>,
    snapshot: &M17Snapshot,
    license: &str,
    attribution: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO amateur_networks
             (network_id, name, mode, operator, homepage, source_key, license,
              attribution, auth_mode, enabled, metadata, first_seen, last_seen,
              fetched_at)
         VALUES
             ('M17', 'M17 Project', 'M17', 'M17 Project',
              'https://m17project.org/', 'M17', $1, $2, 'FREE_NO_KEY', true,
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

async fn upsert_reflectors(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    rows: &[&M17Reflector],
    now: DateTime<Utc>,
    license: &str,
    attribution: &str,
) -> Result<()> {
    for chunk in rows.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO amateur_reflectors
                 (network_id, external_id, designator, name, modules, host, port,
                  country_code, sponsor, last_verified_at, source_key, license,
                  attribution, fetched_at, raw)
             ",
        );
        query.push_values(chunk, |mut row, reflector| {
            row.push_bind(NETWORK_ID)
                .push_bind(&reflector.external_id)
                .push_bind(&reflector.designator)
                .push_bind(&reflector.name)
                .push_bind(&reflector.modules)
                .push_bind(&reflector.host)
                .push_bind(reflector.port)
                .push_bind(&reflector.country_code)
                .push_bind(&reflector.sponsor)
                .push_bind(reflector.last_verified_at)
                .push_bind(SOURCE)
                .push_bind(license)
                .push_bind(attribution)
                .push_bind(now)
                .push_bind(&reflector.raw);
        });
        query.push(
            " ON CONFLICT (network_id, external_id) DO UPDATE SET
                 designator = EXCLUDED.designator,
                 name = EXCLUDED.name,
                 modules = EXCLUDED.modules,
                 host = EXCLUDED.host,
                 port = EXCLUDED.port,
                 country_code = EXCLUDED.country_code,
                 sponsor = EXCLUDED.sponsor,
                 last_verified_at = EXCLUDED.last_verified_at,
                 license = EXCLUDED.license,
                 attribution = EXCLUDED.attribution,
                 fetched_at = EXCLUDED.fetched_at,
                 raw = EXCLUDED.raw",
        );
        query.build().execute(&mut **tx).await?;
    }
    Ok(())
}

/// Upserts a complete snapshot, excludes opted-out reflectors, and prunes rows
/// missing from the host file. The caller applies [`ensure_complete`] before
/// this function, so every snapshot here is allowed to prune.
async fn sync_snapshot(
    pool: &PgPool,
    snapshot: &M17Snapshot,
    now: DateTime<Utc>,
    license: &str,
    attribution: &str,
) -> Result<RunStats> {
    let seen = snapshot.reflectors.len() as i64;
    let mut tx = pool.begin().await?;

    touch_network(&mut tx, now, snapshot, license, attribution).await?;

    let optouts: Vec<String> =
        sqlx::query_scalar("SELECT external_id FROM amateur_optouts WHERE network_id = $1")
            .bind(NETWORK_ID)
            .fetch_all(&mut *tx)
            .await?;
    if !optouts.is_empty() {
        sqlx::query(
            "DELETE FROM amateur_reflectors
             WHERE network_id = $1 AND external_id = ANY($2::text[])",
        )
        .bind(NETWORK_ID)
        .bind(&optouts)
        .execute(&mut *tx)
        .await?;
    }
    let opted_out: HashSet<&str> = optouts.iter().map(String::as_str).collect();
    let rows: Vec<&M17Reflector> = snapshot
        .reflectors
        .iter()
        .filter(|reflector| !opted_out.contains(reflector.external_id.as_str()))
        .collect();
    upsert_reflectors(&mut tx, &rows, now, license, attribution).await?;
    let written = rows.len() as i64;

    let pruned = sqlx::query(
        "DELETE FROM amateur_reflectors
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
            "M17 removed reflectors missing from the host file"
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
            let message = format!("M17 request failed: {}", error.without_url());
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
        let message = format!("M17 rate limited: HTTP {status}");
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
        let message = format!("M17 fetch failed: HTTP {status}");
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
        let message = "M17 response exceeds the 1 MiB limit";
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
            let message = "M17 response exceeds the 1 MiB limit";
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
            let message = format!("M17 body read failed: {}", error.without_url());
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

/// Fetches and imports the complete M17 host file. A snapshot below
/// [`MIN_REFLECTORS`] or below half of the stored catalog is rejected before
/// any write, so a truncated response cannot retire the catalog.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    if !policy.enabled {
        bail!("source M17 is disabled");
    }
    if policy.license_status != "approved" {
        bail!(
            "source M17 is not approved (licence status {})",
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
            "M17 budget exhausted; skipping fetch"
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

    let request_key = http_cache::redacted_key("m17", &["snapshot"]);
    if http_cache::cache_backoff_active(pool, SOURCE, &request_key, now).await? {
        tracing::info!("M17 request is in cache backoff; skipping fetch");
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
            let message = format!("M17 snapshot rejected: {error}");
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
        let message = format!("M17 snapshot rejected: {error}");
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
                "M17 snapshot sync failed: {}",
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
        "M17 reflector snapshot upserted"
    );

    Ok(Some(stats))
}
