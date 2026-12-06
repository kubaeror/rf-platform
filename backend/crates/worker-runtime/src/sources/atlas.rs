//! RIPE Atlas Poland probe directory (Phase C13a).
//!
//! The public `GET /api/v2/probes/?country_code=PL&page_size=500` endpoint is
//! fetched as page 1 and page 2, validated as a complete snapshot, and written
//! to `infra_atlas_probe`. Probe coordinates are approximate/obfuscated: a
//! missing `geometry` stays NULL and is never derived from another field.
//!
//! The worker writes only `infra_atlas_probe`. It never touches UKE
//! `stations`/`network_sites`, C11 `broadcast_*`, C8a `amateur_*`, or C12a
//! `external_*`/maritime tables.
//!
//! `infra_atlas_probe.description` is intentionally never populated. It is
//! owner-supplied free text and can contain a person's name, so the column is
//! retained only for schema compatibility and is cleared on every upsert.

use std::collections::HashSet;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use reqwest::header::{RETRY_AFTER, USER_AGENT};
use serde::Serialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;

pub const SOURCE: &str = "RIPE_ATLAS";
pub const DEFAULT_ENDPOINT: &str =
    "https://atlas.ripe.net/api/v2/probes/?country_code=PL&page_size=500";
pub const USER_AGENT_VALUE: &str = "rf-platform-atlas/0.1";
pub const LICENSE: &str = "RIPE Atlas Service Terms v3.5";
pub const ATTRIBUTION: &str = "RIPE Atlas, RIPE NCC";

/// The hard floor for one complete Poland snapshot. The researched snapshot
/// has 831 probes; anything below this is a truncated response or a filter
/// change, never a legitimate daily update.
pub const MIN_RESULTS: usize = 500;
pub const PAGE_SIZE: usize = 500;

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_BODY_BYTES: u64 = 8 * 1024 * 1024;
/// One initial request plus three retries for transient failures.
const MAX_ATTEMPTS: u32 = 4;
const BATCH_SIZE: usize = 500;
const BACKOFF_BASE: Duration = Duration::from_secs(1);
const BACKOFF_MAX: Duration = Duration::from_secs(30);
/// A short `Retry-After` is slept and retried; a longer one fails the request
/// immediately so the worker-level hourly retry is the outer safety.
const MAX_RETRY_AFTER_SLEEP: Duration = Duration::from_secs(5);

/// One Atlas tag. Only `name`/`slug` are retained; other members are ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AtlasTag {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
}

/// One probe normalized from a list row. `geometry` is `(longitude, latitude)`
/// only when the source returned a usable Point; it is never synthesized.
#[derive(Debug, Clone, PartialEq)]
pub struct AtlasProbe {
    pub probe_id: i64,
    pub status_id: Option<i16>,
    pub status_name: Option<String>,
    pub country_code: Option<String>,
    pub asn_v4: Option<i64>,
    pub asn_v6: Option<i64>,
    pub is_anchor: Option<bool>,
    pub is_public: Option<bool>,
    pub tags: Option<Vec<AtlasTag>>,
    pub prefix_v4: Option<String>,
    pub prefix_v6: Option<String>,
    pub first_connected: Option<DateTime<Utc>>,
    pub last_connected: Option<DateTime<Utc>>,
    pub total_uptime: Option<i64>,
    pub geometry: Option<(f64, f64)>,
}

/// One parsed list page plus its declared total count.
#[derive(Debug, Clone, PartialEq)]
pub struct ProbePage {
    pub count: u64,
    pub probes: Vec<AtlasProbe>,
}

fn text(object: &Map<String, Value>, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn integer(object: &Map<String, Value>, key: &str) -> Option<i64> {
    object.get(key).and_then(Value::as_i64)
}

fn timestamp(object: &Map<String, Value>, key: &str) -> Option<DateTime<Utc>> {
    integer(object, key).and_then(|seconds| DateTime::from_timestamp(seconds, 0))
}

fn parse_id(object: &Map<String, Value>) -> Result<i64> {
    let value = object
        .get("id")
        .ok_or_else(|| anyhow!("Atlas probe row is missing id"))?;
    value
        .as_i64()
        .filter(|id| *id > 0)
        .ok_or_else(|| anyhow!("Atlas probe id {value} is not a positive integer"))
}

fn parse_status(object: &Map<String, Value>) -> Result<(Option<i16>, Option<String>)> {
    let status = match object.get("status") {
        None | Some(Value::Null) => return Ok((None, None)),
        Some(Value::Object(status)) => status,
        Some(_) => bail!("Atlas probe status is not an object"),
    };
    let status_id = match status.get("id").and_then(Value::as_i64) {
        Some(value) => Some(
            i16::try_from(value)
                .map_err(|_| anyhow!("Atlas probe status.id {value} does not fit smallint"))?,
        ),
        None => None,
    };
    Ok((status_id, text(status, "name")))
}

fn parse_tags(object: &Map<String, Value>) -> Result<Option<Vec<AtlasTag>>> {
    let tags = match object.get("tags") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Array(tags)) => tags,
        Some(_) => bail!("Atlas probe tags is not an array"),
    };
    let mut parsed = Vec::with_capacity(tags.len());
    for tag in tags {
        let Some(tag) = tag.as_object() else {
            continue;
        };
        let name = text(tag, "name");
        let slug = text(tag, "slug");
        if name.is_some() || slug.is_some() {
            parsed.push(AtlasTag { name, slug });
        }
    }
    Ok(Some(parsed))
}

fn parse_country(object: &Map<String, Value>) -> Result<Option<String>> {
    let Some(country) = text(object, "country_code") else {
        return Ok(None);
    };
    let country = country.to_ascii_uppercase();
    if country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        bail!("Atlas probe country_code {country:?} is not a two-letter code");
    }
    Ok(Some(country))
}

/// Parses the GeoJSON `geometry` member. `null` (or an absent member) is a
/// legitimate NULL location; any other shape must be a finite EPSG:4326 Point.
/// Malformed geometry is rejected so the worker never invents coordinates.
fn parse_geometry(object: &Map<String, Value>) -> Result<Option<(f64, f64)>> {
    let geometry = match object.get("geometry") {
        None | Some(Value::Null) => return Ok(None),
        Some(geometry) => geometry,
    };
    let geometry = geometry
        .as_object()
        .ok_or_else(|| anyhow!("Atlas probe geometry is not an object or null"))?;
    match geometry.get("type").and_then(Value::as_str) {
        Some("Point") => {}
        other => bail!("Atlas probe geometry type {other:?} is not a Point"),
    }
    let coordinates = geometry
        .get("coordinates")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("Atlas probe geometry has no coordinates array"))?;
    if coordinates.len() != 2 {
        bail!(
            "Atlas probe geometry coordinates must contain longitude and latitude, got {} values",
            coordinates.len()
        );
    }
    let longitude = coordinates[0]
        .as_f64()
        .filter(|value| value.is_finite())
        .ok_or_else(|| anyhow!("Atlas probe geometry longitude is not a finite number"))?;
    let latitude = coordinates[1]
        .as_f64()
        .filter(|value| value.is_finite())
        .ok_or_else(|| anyhow!("Atlas probe geometry latitude is not a finite number"))?;
    if !(-180.0..=180.0).contains(&longitude) || !(-90.0..=90.0).contains(&latitude) {
        bail!("Atlas probe geometry coordinates are outside EPSG:4326");
    }
    Ok(Some((longitude, latitude)))
}

fn parse_probe(row: &Value) -> Result<AtlasProbe> {
    let object = row
        .as_object()
        .ok_or_else(|| anyhow!("Atlas probe row is not an object"))?;
    let probe_id = parse_id(object)?;
    let (status_id, status_name) = parse_status(object)?;
    Ok(AtlasProbe {
        probe_id,
        status_id,
        status_name,
        country_code: parse_country(object)?,
        asn_v4: integer(object, "asn_v4"),
        asn_v6: integer(object, "asn_v6"),
        is_anchor: object.get("is_anchor").and_then(Value::as_bool),
        is_public: object.get("is_public").and_then(Value::as_bool),
        tags: parse_tags(object)?,
        prefix_v4: text(object, "prefix_v4"),
        prefix_v6: text(object, "prefix_v6"),
        first_connected: timestamp(object, "first_connected"),
        last_connected: timestamp(object, "last_connected"),
        total_uptime: integer(object, "total_uptime").filter(|uptime| *uptime >= 0),
        geometry: parse_geometry(object)?,
    })
}

/// Parses and validates one Atlas probe-list page. Every result must carry a
/// positive integer `id`; duplicate IDs inside a page are schema drift.
pub fn parse_page(body: &[u8]) -> Result<ProbePage> {
    let payload: Value =
        serde_json::from_slice(body).context("Atlas probe page is not valid JSON")?;
    let object = payload
        .as_object()
        .ok_or_else(|| anyhow!("Atlas probe page is not a JSON object"))?;
    let count = object
        .get("count")
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow!("Atlas probe page is missing a numeric count"))?;
    let results = object
        .get("results")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("Atlas probe page is missing a results array"))?;
    if results.len() as u64 > count {
        bail!(
            "Atlas probe page declares count {count} but contains {} results",
            results.len()
        );
    }

    let mut probes = Vec::with_capacity(results.len());
    let mut ids = HashSet::with_capacity(results.len());
    for row in results {
        let probe = parse_probe(row)?;
        if !ids.insert(probe.probe_id) {
            bail!("Atlas probe page contains duplicate id {}", probe.probe_id);
        }
        probes.push(probe);
    }

    Ok(ProbePage { count, probes })
}

/// Rejects a short or collapsed snapshot before it can touch the catalog. The
/// hard floor protects the first ingest; the half-of-current guard protects a
/// previously complete catalog from a still-above-floor truncation.
pub fn ensure_complete(total: usize, current: i64) -> Result<()> {
    if total < MIN_RESULTS {
        bail!("Atlas snapshot has {total} probes, below the {MIN_RESULTS}-probe minimum");
    }
    if current > 0 && (total as i64) * 2 < current {
        bail!("Atlas snapshot has {total} probes, below half of the current {current}");
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------

/// Builds one page URL from the configured endpoint. `page_size=500` is part
/// of the contract and is forced even if the catalog row is stale.
fn page_url(endpoint: &str, page: u32) -> Result<String> {
    let mut url = reqwest::Url::parse(endpoint)
        .with_context(|| format!("invalid RIPE Atlas endpoint {endpoint:?}"))?;
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    {
        let mut query = url.query_pairs_mut();
        query.clear();
        for (key, value) in pairs {
            if key == "page" || key == "page_size" {
                continue;
            }
            query.append_pair(&key, &value);
        }
        query
            .append_pair("page_size", &PAGE_SIZE.to_string())
            .append_pair("page", &page.to_string());
    }
    Ok(url.into())
}

struct FetchedPage {
    count: u64,
    probes: Vec<AtlasProbe>,
    body: Vec<u8>,
}

enum FetchFailure {
    Retryable {
        message: String,
        retry_after: Option<Duration>,
    },
    Fatal(String),
}

async fn fetch_page(client: &reqwest::Client, url: &str, label: &str) -> Result<FetchedPage> {
    let mut last_error = String::new();

    for attempt in 0..MAX_ATTEMPTS {
        match fetch_page_once(client, url).await {
            Ok(page) => return Ok(page),
            Err(FetchFailure::Fatal(message)) => return Err(anyhow!("{message}")),
            Err(FetchFailure::Retryable {
                message,
                retry_after,
            }) => {
                last_error = message;
                if attempt + 1 >= MAX_ATTEMPTS {
                    break;
                }
                let delay = if let Some(retry_after) = retry_after {
                    if retry_after > MAX_RETRY_AFTER_SLEEP {
                        bail!(
                            "{last_error} (Retry-After {}s; the worker retries hourly)",
                            retry_after.as_secs()
                        );
                    }
                    retry_after
                } else {
                    retry_delay(url, attempt)
                };
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
            }
        }
    }

    bail!("Atlas {label} request failed after {MAX_ATTEMPTS} attempts: {last_error}")
}

async fn fetch_page_once(
    client: &reqwest::Client,
    url: &str,
) -> std::result::Result<FetchedPage, FetchFailure> {
    let response = client
        .get(url)
        .header(USER_AGENT, USER_AGENT_VALUE)
        .send()
        .await
        .map_err(|error| FetchFailure::Retryable {
            message: format!("Atlas request failed: {}", error_chain(&error)),
            retry_after: None,
        })?;

    let status = response.status();
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| fetch_runtime::policy::parse_retry_after(Some(value), Utc::now()))
            .and_then(|at| (at - Utc::now()).to_std().ok());
        return Err(FetchFailure::Retryable {
            message: format!("Atlas request failed: HTTP {status}"),
            retry_after,
        });
    }
    if status.is_server_error() {
        return Err(FetchFailure::Retryable {
            message: format!("Atlas request failed: HTTP {status}"),
            retry_after: None,
        });
    }
    if !status.is_success() {
        return Err(FetchFailure::Fatal(format!(
            "Atlas request failed: HTTP {status}"
        )));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        return Err(FetchFailure::Fatal(
            "Atlas response exceeds the 8 MiB page limit".to_string(),
        ));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|error| FetchFailure::Retryable {
            message: format!("Atlas body read failed: {}", error.without_url()),
            retry_after: None,
        })?;
    if bytes.len() as u64 > MAX_BODY_BYTES {
        return Err(FetchFailure::Fatal(
            "Atlas response exceeds the 8 MiB page limit".to_string(),
        ));
    }
    let body = bytes.to_vec();
    let page = parse_page(&body).map_err(|error| FetchFailure::Fatal(error.to_string()))?;
    Ok(FetchedPage {
        count: page.count,
        probes: page.probes,
        body,
    })
}

fn retry_delay(url: &str, attempt: u32) -> Duration {
    if is_loopback_endpoint(url) {
        return Duration::ZERO;
    }
    let delay = fetch_runtime::policy::backoff_delay(
        attempt,
        chrono::Duration::from_std(BACKOFF_BASE).unwrap_or_default(),
        chrono::Duration::from_std(BACKOFF_MAX).unwrap_or_default(),
    );
    delay.to_std().unwrap_or(BACKOFF_MAX)
}

fn is_loopback_endpoint(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
    else {
        return false;
    };
    rest.starts_with("127.0.0.1:") || rest.starts_with("localhost:") || rest.starts_with("[::1]:")
}

fn error_chain(error: &reqwest::Error) -> String {
    let mut message = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        source = cause.source();
    }
    message
}

// ---------------------------------------------------------------------------
// Database writes
// ---------------------------------------------------------------------------

async fn current_active_count(pool: &PgPool) -> Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM infra_atlas_probe WHERE active")
            .fetch_one(pool)
            .await?,
    )
}

/// Upserts a complete snapshot in one transaction and marks probes missing
/// from the snapshot inactive. Rows are never deleted: `last_seen_at` records
/// the last time the source actually listed the probe.
async fn sync_snapshot(
    pool: &PgPool,
    probes: &[AtlasProbe],
    now: DateTime<Utc>,
) -> Result<RunStats> {
    let mut tx = pool.begin().await?;

    for chunk in probes.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO infra_atlas_probe
                 (probe_id, status_id, status_name, country_code, asn_v4, asn_v6,
                  is_anchor, is_public, tags_json, prefix_v4, prefix_v6,
                  first_connected, last_connected, total_uptime, geom, precision,
                  fetched_at, last_seen_at, active)
             ",
        );
        query.push_values(chunk, |mut row, probe| {
            row.push_bind(probe.probe_id)
                .push_bind(probe.status_id)
                .push_bind(&probe.status_name)
                .push_bind(&probe.country_code)
                .push_bind(probe.asn_v4)
                .push_bind(probe.asn_v6)
                .push_bind(probe.is_anchor)
                .push_bind(probe.is_public)
                .push_bind(
                    probe
                        .tags
                        .as_ref()
                        .map(|tags| serde_json::to_value(tags).expect("AtlasTag serializes")),
                )
                .push_bind(&probe.prefix_v4)
                .push_bind(&probe.prefix_v6)
                .push_bind(probe.first_connected)
                .push_bind(probe.last_connected)
                .push_bind(probe.total_uptime);
            match probe.geometry {
                Some((longitude, latitude)) => {
                    row.push("ST_SetSRID(ST_MakePoint(")
                        .push_bind_unseparated(longitude)
                        .push_unseparated(", ")
                        .push_bind_unseparated(latitude)
                        .push_unseparated("), 4326)");
                }
                None => {
                    row.push("NULL::geometry");
                }
            }
            row.push_bind("obfuscated")
                .push_bind(now)
                .push_bind(now)
                .push_bind(true);
        });
        query.push(
            " ON CONFLICT (probe_id) DO UPDATE SET
                 status_id = EXCLUDED.status_id,
                 status_name = EXCLUDED.status_name,
                 country_code = EXCLUDED.country_code,
                 asn_v4 = EXCLUDED.asn_v4,
                 asn_v6 = EXCLUDED.asn_v6,
                 is_anchor = EXCLUDED.is_anchor,
                 is_public = EXCLUDED.is_public,
                 description = NULL,
                 tags_json = EXCLUDED.tags_json,
                 prefix_v4 = EXCLUDED.prefix_v4,
                 prefix_v6 = EXCLUDED.prefix_v6,
                 first_connected = EXCLUDED.first_connected,
                 last_connected = EXCLUDED.last_connected,
                 total_uptime = EXCLUDED.total_uptime,
                 geom = EXCLUDED.geom,
                 precision = EXCLUDED.precision,
                 fetched_at = EXCLUDED.fetched_at,
                 last_seen_at = EXCLUDED.last_seen_at,
                 active = true",
        );
        query.build().execute(&mut *tx).await?;
    }

    let present: Vec<i64> = probes.iter().map(|probe| probe.probe_id).collect();
    sqlx::query(
        "UPDATE infra_atlas_probe
         SET active = false
         WHERE active AND NOT (probe_id = ANY($1))",
    )
    .bind(&present)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(RunStats {
        seen: probes.len() as i64,
        changed: probes.len() as i64,
        skipped: false,
    })
}

// ---------------------------------------------------------------------------
// Run
// ---------------------------------------------------------------------------

/// Fetches page 1 and page 2, validates the complete snapshot, and syncs it.
/// No database write happens until both pages have been fetched, parsed, and
/// checked against the minimum/current-catalog guards.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    if !policy.enabled {
        bail!("source RIPE_ATLAS is disabled");
    }
    if policy.license_status != "approved" {
        bail!(
            "source RIPE_ATLAS is not approved (licence status {})",
            policy.license_status
        );
    }

    let endpoint = policy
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
            "RIPE Atlas budget exhausted; skipping fetch"
        );
        return Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }));
    }

    let client = reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .user_agent(USER_AGENT_VALUE)
        .gzip(true)
        .http1_only()
        .build()?;

    let page1_url = page_url(endpoint, 1)?;
    let page2_url = page_url(endpoint, 2)?;
    let page1 = fetch_page(&client, &page1_url, "page 1").await?;
    let two_page_capacity = (2 * PAGE_SIZE) as u64;
    if page1.count > two_page_capacity {
        bail!(
            "Atlas count {} exceeds the two-page capacity of {two_page_capacity}; \
             a third page is not supported",
            page1.count
        );
    }
    let page2 = fetch_page(&client, &page2_url, "page 2").await?;

    if page1.count != page2.count {
        bail!(
            "Atlas count changed during pagination ({} -> {})",
            page1.count,
            page2.count
        );
    }
    let total = page1.probes.len() + page2.probes.len();
    if total as u64 != page1.count {
        bail!(
            "Atlas snapshot has {total} probes but the API declares {} (two-page snapshot is incomplete)",
            page1.count
        );
    }
    let mut seen = HashSet::with_capacity(total);
    for probe in page1.probes.iter().chain(page2.probes.iter()) {
        if !seen.insert(probe.probe_id) {
            bail!(
                "Atlas snapshot contains duplicate probe id {} across pages",
                probe.probe_id
            );
        }
    }

    let current = current_active_count(pool).await?;
    ensure_complete(total, current)?;

    let probes: Vec<AtlasProbe> = page1.probes.into_iter().chain(page2.probes).collect();
    let stats = sync_snapshot(pool, &probes, now).await?;

    let mut hasher = Sha256::new();
    hasher.update(&page1.body);
    hasher.update(&page2.body);
    let sha256 = hex::encode(hasher.finalize());
    fetch_runtime::record_success(pool, SOURCE, &page1_url, now, None, None, &sha256).await?;

    tracing::info!(
        seen = stats.seen,
        changed = stats.changed,
        previous_active = current,
        "RIPE Atlas probe snapshot upserted"
    );
    Ok(Some(stats))
}
