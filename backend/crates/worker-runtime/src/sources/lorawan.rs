//! Packet Broker Mapper LoRaWAN gateways (Phase C7), behind a licence gate.
//!
//! The source has no explicit data-reuse licence; its OpenAPI metadata is
//! Apache-2.0 only. The catalog seeds it `enabled = false` and
//! `license_status = 'pending'`, so [`run`] refuses before any network request
//! until written permission is recorded. Tests never touch the live network.
//!
//! Source conventions handled here:
//! * the list response is a bare JSON array with `offset`/`limit` pagination;
//! * identity is `pb:{netID}:{tenantID}:{id}`, never the non-unique EUI;
//! * `updatedAt` is the source's registry update time, not a last-seen time;
//! * `administrativeContact` and `technicalContact` are dropped from `raw`
//!   unconditionally, even though public list rows usually omit them;
//! * the list endpoint has no frequency plan, so rows inside the Poland bbox
//!   are marked `EU_863_870`/`inferred_pl`.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use reqwest::header::{ACCEPT_ENCODING, USER_AGENT};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

const SOURCE: &str = "LORAWAN";
const DEFAULT_ENDPOINT: &str = "https://mapper.packetbroker.net/api/v2/gateways";
const ATTRIBUTION: &str = "Packet Broker Mapper API — The Things Network / The Things Industries and contributing network operators. Data shown as published by the operators.";
const USER_AGENT_VALUE: &str = "rf-platform-lorawan/0.1";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_BODY_BYTES: u64 = 8 * 1024 * 1024;
const PAGE_LIMIT: usize = 1_000;
const MAX_PAGES: usize = 10;
const MAX_SERVER_RETRIES: u32 = 3;

/// Explicit per-run request cap: ten pages times up to four attempts.
pub const MAX_REQUESTS_PER_RUN: usize = 40;
const BATCH_SIZE: usize = 500;

/// The geographic clip applied after the 500 km API circle.
pub const POLAND_BBOX: (f64, f64, f64, f64) = (49.0, 14.1, 54.9, 24.2);

/// One list row as published by Packet Broker Mapper.
#[derive(Debug, Clone, PartialEq)]
pub struct PacketBrokerGateway {
    pub net_id: String,
    pub tenant_id: String,
    pub gateway_id: String,
    pub eui: Option<String>,
    pub cluster_id: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
    pub location: Option<Location>,
    pub antenna_placement: Option<String>,
    pub antenna_count: Option<i16>,
    pub fine_timestamps: Option<bool>,
    pub online: Option<bool>,
    /// The row as received, minus contact objects.
    pub raw: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Location {
    pub latitude: f64,
    pub longitude: f64,
    pub altitude: Option<f64>,
    pub accuracy: Option<f64>,
}

/// A normalized row ready for the `lorawan_gateways` upsert.
#[derive(Debug, Clone, PartialEq)]
pub struct LorawanGateway {
    pub external_id: String,
    pub net_id: String,
    pub tenant_id: String,
    pub gateway_id: String,
    pub eui: Option<String>,
    pub cluster_id: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
    pub altitude_m: Option<f64>,
    pub accuracy_m: Option<f64>,
    pub online: Option<bool>,
    pub antenna_placement: Option<String>,
    pub antenna_count: Option<i16>,
    pub fine_timestamps: Option<bool>,
    pub frequency_plan: Option<String>,
    pub frequency_plan_source: String,
    pub source_updated_at: DateTime<Utc>,
    pub raw: Value,
    pub raw_hash: String,
}

fn text(object: &Map<String, Value>, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn number(object: &Map<String, Value>, key: &str) -> Option<f64> {
    object
        .get(key)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
}

fn is_hex(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn parse_location(value: Option<&Value>) -> Option<Location> {
    let object = value?.as_object()?;
    let latitude = number(object, "latitude")?;
    let longitude = number(object, "longitude")?;
    if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
        return None;
    }
    Some(Location {
        latitude,
        longitude,
        altitude: number(object, "altitude"),
        accuracy: number(object, "accuracy"),
    })
}

/// Parses one bare JSON-array page, skipping rows without a stable identity or
/// location. A malformed body is a page-level error and aborts the sync.
pub fn parse_gateways(body: &[u8]) -> Result<Vec<PacketBrokerGateway>> {
    let payload: Value =
        serde_json::from_slice(body).context("Packet Broker response is not valid JSON")?;
    let rows = payload
        .as_array()
        .ok_or_else(|| anyhow!("Packet Broker response is not a bare JSON array"))?;

    let mut gateways = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(object) = row.as_object() else {
            continue;
        };
        let Some(net_id) = text(object, "netID") else {
            continue;
        };
        let net_id = net_id.to_ascii_uppercase();
        if !is_hex(&net_id, 6) {
            continue;
        }
        let Some(tenant_id) = text(object, "tenantID") else {
            continue;
        };
        let Some(gateway_id) = text(object, "id") else {
            continue;
        };
        let Some(location) = parse_location(object.get("location")) else {
            continue;
        };

        let eui = text(object, "eui")
            .map(|value| value.to_ascii_uppercase())
            .filter(|value| is_hex(value, 16));
        let updated_at = text(object, "updatedAt")
            .and_then(|value| DateTime::parse_from_rfc3339(&value).ok())
            .map(|value| value.with_timezone(&Utc));
        let antenna_count = object
            .get("antennaCount")
            .and_then(Value::as_i64)
            .and_then(|value| i16::try_from(value).ok())
            .filter(|value| *value > 0);
        let antenna_placement =
            text(object, "antennaPlacement").map(|value| value.to_ascii_uppercase());

        let mut scrubbed = object.clone();
        scrubbed.remove("administrativeContact");
        scrubbed.remove("technicalContact");

        gateways.push(PacketBrokerGateway {
            net_id,
            tenant_id,
            gateway_id,
            eui,
            cluster_id: text(object, "clusterID"),
            updated_at,
            location: Some(location),
            antenna_placement,
            antenna_count,
            fine_timestamps: object.get("fineTimestamps").and_then(Value::as_bool),
            online: object.get("online").and_then(Value::as_bool),
            raw: Value::Object(scrubbed),
        });
    }
    Ok(gateways)
}

/// The stable row key: `pb:{netID}:{tenantID}:{id}`.
pub fn external_id(gateway: &PacketBrokerGateway) -> String {
    format!(
        "pb:{}:{}:{}",
        gateway.net_id, gateway.tenant_id, gateway.gateway_id
    )
}

/// True for the inclusive Poland-and-border-areas clip used after the API's
/// 500 km circle.
pub fn within_poland_bbox(latitude: f64, longitude: f64) -> bool {
    let (min_lat, min_lon, max_lat, max_lon) = POLAND_BBOX;
    (min_lat..=max_lat).contains(&latitude) && (min_lon..=max_lon).contains(&longitude)
}

fn canonical_raw_hash(raw: &Value) -> String {
    // `serde_json::Map` is backed by a sorted map in this workspace, so the
    // encoding is canonical without enabling `preserve_order`.
    let encoded = serde_json::to_vec(raw).unwrap_or_default();
    hex::encode(Sha256::digest(&encoded))
}

/// Normalizes one row, or returns `None` when a required database field is
/// missing. Rows outside the Poland bbox keep a null/unknown frequency plan.
pub fn normalize_gateway(raw: &PacketBrokerGateway, _now: DateTime<Utc>) -> Option<LorawanGateway> {
    let location = raw.location.as_ref()?;
    let source_updated_at = raw.updated_at?;
    let net_id = raw.net_id.trim().to_ascii_uppercase();
    let tenant_id = raw.tenant_id.trim();
    let gateway_id = raw.gateway_id.trim();
    if !is_hex(&net_id, 6)
        || tenant_id.is_empty()
        || gateway_id.is_empty()
        || !(-90.0..=90.0).contains(&location.latitude)
        || !(-180.0..=180.0).contains(&location.longitude)
    {
        return None;
    }

    let eui = raw
        .eui
        .as_deref()
        .map(str::trim)
        .map(str::to_ascii_uppercase)
        .filter(|value| is_hex(value, 16));
    let antenna_placement = raw
        .antenna_placement
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_uppercase);
    let antenna_count = raw.antenna_count.filter(|value| *value > 0);

    let (frequency_plan, frequency_plan_source) =
        if within_poland_bbox(location.latitude, location.longitude) {
            (Some("EU_863_870".to_string()), "inferred_pl")
        } else {
            (None, "unknown")
        };

    Some(LorawanGateway {
        external_id: format!("pb:{net_id}:{tenant_id}:{gateway_id}"),
        net_id,
        tenant_id: tenant_id.to_string(),
        gateway_id: gateway_id.to_string(),
        eui,
        cluster_id: raw.cluster_id.clone(),
        latitude: location.latitude,
        longitude: location.longitude,
        altitude_m: location.altitude,
        accuracy_m: location.accuracy,
        online: raw.online,
        antenna_placement,
        antenna_count,
        fine_timestamps: raw.fine_timestamps,
        frequency_plan,
        frequency_plan_source: frequency_plan_source.to_string(),
        source_updated_at,
        raw: raw.raw.clone(),
        raw_hash: canonical_raw_hash(&raw.raw),
    })
}

/// Fetches all pages once the licence gate allows a run.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    if !policy.enabled {
        bail!("source LORAWAN is disabled (licence status pending)");
    }
    if policy.license_status != "approved" {
        bail!(
            "source LORAWAN is not approved (licence status {})",
            policy.license_status
        );
    }

    let base = policy
        .bulk_source_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_ENDPOINT);

    let now = Utc::now();
    if !http_cache::reserve_run_budget(pool, SOURCE, now).await? {
        tracing::info!("LORAWAN budget exhausted; skipping fetch");
        return Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }));
    }
    let previous_last_success = http_cache::last_success_at(pool, SOURCE).await?;
    let cap = http_cache::RequestCap::new(MAX_REQUESTS_PER_RUN);

    let client = reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .user_agent(USER_AGENT_VALUE)
        .gzip(true)
        .build()?;

    let fetched = match fetch_all_gateways(pool, &client, base, now, &cap).await {
        Ok(fetched) => fetched,
        Err(error) => {
            let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
            return Err(error);
        }
    };

    if fetched.unchanged {
        let visible: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM lorawan_gateways
             WHERE hidden_at IS NULL AND retired_at IS NULL",
        )
        .fetch_one(pool)
        .await?;
        if let Err(error) = apply_cache_writes(pool, &fetched.writes, now).await {
            let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
            return Err(error);
        }
        tracing::info!(
            seen = visible,
            "LoRaWAN snapshot unchanged; skipping rewrite"
        );
        return Ok(Some(RunStats {
            seen: visible,
            changed: 0,
            skipped: false,
        }));
    }

    let writes = fetched.writes;
    let fetched_gateways = fetched.gateways;
    let fetched_count = fetched_gateways.len();
    let (filtered, duplicates) = filter_to_bbox(fetched_gateways);

    let mut by_id: BTreeMap<String, LorawanGateway> = BTreeMap::new();
    for gateway in &filtered {
        if let Some(normalized) = normalize_gateway(gateway, now) {
            by_id.insert(normalized.external_id.clone(), normalized);
        }
    }
    let invalid = filtered.len().saturating_sub(duplicates + by_id.len());
    let normalized: Vec<LorawanGateway> = by_id.into_values().collect();

    // A row that is present upstream but cannot be normalized (for example a
    // missing/malformed `updatedAt`) must not be treated as disappeared. Keep
    // every bbox row with identity + location out of the miss lifecycle so the
    // last good database row stays visible and untouched.
    let protected_ids: Vec<String> = filtered
        .iter()
        .map(external_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    tracing::info!(
        fetched = fetched_count,
        in_bbox = filtered.len(),
        duplicates,
        invalid,
        protected = protected_ids.len(),
        "LORAWAN pages parsed"
    );
    if invalid > 0 {
        let above_one_percent = (invalid as f64) > (protected_ids.len() as f64 * 0.01);
        if above_one_percent {
            tracing::error!(
                invalid,
                in_bbox = protected_ids.len(),
                "LORAWAN invalid row share exceeds 1%; keeping upstream-present rows visible"
            );
        } else {
            tracing::warn!(
                invalid,
                in_bbox = protected_ids.len(),
                "LORAWAN skipped invalid rows; keeping upstream-present rows visible"
            );
        }
    }

    if normalized.is_empty() {
        let message = "LoRaWAN response contains no gateways inside the Poland bbox";
        record_cache_error(
            pool,
            "lorawan:page:0",
            now,
            fetch_runtime::ErrorStatus::Error,
            message,
            Some(now + chrono::Duration::seconds(300)),
        )
        .await;
        let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
        bail!("{message}");
    }

    let previous_visible: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM lorawan_gateways
         WHERE hidden_at IS NULL AND retired_at IS NULL",
    )
    .fetch_one(pool)
    .await?;
    if previous_visible > 0 && (protected_ids.len() as i64) * 5 < previous_visible * 4 {
        let message = format!(
            "LoRaWAN row count dropped below 80% of the previous visible count \
             ({} < {})",
            protected_ids.len(),
            previous_visible
        );
        record_cache_error(
            pool,
            "lorawan:page:0",
            now,
            fetch_runtime::ErrorStatus::Error,
            &message,
            Some(now + chrono::Duration::seconds(300)),
        )
        .await;
        let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
        bail!("{message}");
    }

    let attribution = policy.attribution.as_deref().unwrap_or(ATTRIBUTION);
    let stats = match upsert(pool, &normalized, now, attribution, &protected_ids).await {
        Ok(stats) => stats,
        Err(error) => {
            record_cache_error(
                pool,
                "lorawan:page:0",
                now,
                fetch_runtime::ErrorStatus::Error,
                "LoRaWAN database write failed",
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
            return Err(error);
        }
    };

    if let Err(error) = apply_cache_writes(pool, &writes, now).await {
        let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
        return Err(error);
    }
    tracing::info!(
        seen = stats.seen,
        changed = stats.changed,
        "LoRaWAN snapshot upserted"
    );
    Ok(Some(stats))
}

fn page_url(base: &str, offset: usize) -> Result<String> {
    let mut url = reqwest::Url::parse(base)
        .with_context(|| format!("invalid Packet Broker endpoint {base:?}"))?;
    url.query_pairs_mut()
        .append_pair("distanceWithin[latitude]", "52.0")
        .append_pair("distanceWithin[longitude]", "19.2")
        .append_pair("distanceWithin[distance]", "500000")
        .append_pair("limit", &PAGE_LIMIT.to_string())
        .append_pair("offset", &offset.to_string());
    Ok(url.into())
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

async fn read_body(response: reqwest::Response) -> Result<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        bail!("LoRaWAN response exceeds the 8 MiB limit");
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|error| anyhow!("LoRaWAN body read failed: {}", error.without_url()))?;
    if bytes.len() as u64 > MAX_BODY_BYTES {
        bail!("LoRaWAN response exceeds the 8 MiB limit");
    }
    Ok(bytes.to_vec())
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

enum CacheWrite {
    Success {
        request_key: String,
        etag: Option<String>,
        last_modified: Option<String>,
        sha256: String,
    },
    NotModified {
        request_key: String,
    },
}

async fn apply_cache_writes(
    pool: &PgPool,
    writes: &[CacheWrite],
    now: DateTime<Utc>,
) -> Result<()> {
    for write in writes {
        match write {
            CacheWrite::Success {
                request_key,
                etag,
                last_modified,
                sha256,
            } => {
                http_cache::record_success(
                    pool,
                    SOURCE,
                    request_key,
                    now,
                    etag.as_deref(),
                    last_modified.as_deref(),
                    sha256,
                )
                .await?;
            }
            CacheWrite::NotModified { request_key } => {
                http_cache::record_not_modified(pool, SOURCE, request_key, now).await?;
            }
        }
    }
    Ok(())
}

enum PageFetch {
    NotModified {
        cache: CacheWrite,
    },
    Backoff,
    Fetched {
        rows: Vec<PacketBrokerGateway>,
        unchanged: bool,
        cache: CacheWrite,
    },
}

async fn fetch_page(
    pool: &PgPool,
    client: &reqwest::Client,
    base: &str,
    offset: usize,
    now: DateTime<Utc>,
    cap: &http_cache::RequestCap,
    unconditional: bool,
) -> Result<PageFetch> {
    let url = page_url(base, offset)?;
    let request_key = http_cache::redacted_key("lorawan", &["page", &offset.to_string()]);
    if !unconditional && http_cache::cache_backoff_active(pool, SOURCE, &request_key, now).await? {
        tracing::info!(offset, "LoRaWAN page is in cache backoff; skipping");
        return Ok(PageFetch::Backoff);
    }
    let conditional = if unconditional {
        fetch_runtime::ConditionalHeaders {
            etag: None,
            last_modified: None,
        }
    } else {
        fetch_runtime::conditional_headers(pool, SOURCE, &request_key).await?
    };
    let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, &request_key).await?;
    let mut retries = 0u32;

    loop {
        http_cache::acquire_request_slot(cap, pool, SOURCE, &request_key, now).await?;
        let request = http_cache::apply_conditionals(
            client
                .get(&url)
                .header(USER_AGENT, USER_AGENT_VALUE)
                .header(ACCEPT_ENCODING, "gzip"),
            &conditional,
        );
        let response = request.send().await;

        match response {
            Ok(response) => {
                let status = response.status();
                if status == reqwest::StatusCode::NOT_MODIFIED {
                    if unconditional {
                        bail!(
                            "LoRaWAN page at offset {offset} returned 304 on an unconditional fetch"
                        );
                    }
                    return Ok(PageFetch::NotModified {
                        cache: CacheWrite::NotModified {
                            request_key: request_key.clone(),
                        },
                    });
                }
                if status.is_success() {
                    let (etag, last_modified) = http_cache::response_validators(&response);
                    let bytes = match read_body(response).await {
                        Ok(bytes) => bytes,
                        Err(error) => {
                            record_cache_error(
                                pool,
                                &request_key,
                                now,
                                fetch_runtime::ErrorStatus::Error,
                                &error.to_string(),
                                Some(now + chrono::Duration::seconds(300)),
                            )
                            .await;
                            return Err(error);
                        }
                    };
                    let sha256 = http_cache::sha256_hex(&bytes);
                    let rows = match parse_gateways(&bytes) {
                        Ok(rows) => rows,
                        Err(error) => {
                            record_cache_error(
                                pool,
                                &request_key,
                                now,
                                fetch_runtime::ErrorStatus::Error,
                                &format!("LoRaWAN response rejected at offset {offset}: {error}"),
                                Some(now + chrono::Duration::seconds(300)),
                            )
                            .await;
                            return Err(error);
                        }
                    };
                    let unchanged =
                        !unconditional && previous_hash.as_deref() == Some(sha256.as_str());
                    return Ok(PageFetch::Fetched {
                        rows,
                        unchanged,
                        cache: CacheWrite::Success {
                            request_key: request_key.clone(),
                            etag,
                            last_modified,
                            sha256,
                        },
                    });
                }

                if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                    let next = http_cache::retry_after_at(response.headers(), now, 60);
                    record_cache_error(
                        pool,
                        &request_key,
                        now,
                        fetch_runtime::ErrorStatus::RateLimited,
                        &format!("LoRaWAN HTTP {status} at offset {offset}"),
                        Some(next),
                    )
                    .await;
                    bail!("LoRaWAN rate limited at offset {offset}: HTTP {status}");
                }

                if status.is_server_error() {
                    if retries < MAX_SERVER_RETRIES {
                        retries += 1;
                        let delay = if is_loopback_endpoint(base) {
                            chrono::Duration::zero()
                        } else {
                            fetch_runtime::policy::backoff_delay(
                                retries,
                                chrono::Duration::seconds(1),
                                chrono::Duration::seconds(10),
                            )
                        };
                        if !delay.is_zero() {
                            tokio::time::sleep(delay.to_std().unwrap_or_default()).await;
                        }
                        continue;
                    }
                    record_cache_error(
                        pool,
                        &request_key,
                        now,
                        fetch_runtime::ErrorStatus::Error,
                        &format!("LoRaWAN HTTP {status} at offset {offset}"),
                        Some(now + chrono::Duration::seconds(300)),
                    )
                    .await;
                    bail!(
                        "LoRaWAN fetch failed after {MAX_SERVER_RETRIES} retries: \
                         HTTP {status} at offset {offset}"
                    );
                }

                record_cache_error(
                    pool,
                    &request_key,
                    now,
                    fetch_runtime::ErrorStatus::Error,
                    &format!("LoRaWAN HTTP {status} at offset {offset}"),
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
                bail!("LoRaWAN fetch failed: HTTP {status} at offset {offset}");
            }
            Err(error) => {
                let message = format!(
                    "LoRaWAN request failed: {}",
                    http_cache::without_url_message(&anyhow::Error::new(error))
                );
                record_cache_error(
                    pool,
                    &request_key,
                    now,
                    fetch_runtime::ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
                bail!("{message}");
            }
        }
    }
}

struct SnapshotFetch {
    gateways: Vec<PacketBrokerGateway>,
    unchanged: bool,
    writes: Vec<CacheWrite>,
}

async fn known_page_offsets(pool: &PgPool) -> Result<Vec<usize>> {
    let prefix = "lorawan:page:";
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT request_key FROM fetch_cache
         WHERE source_key = $1 AND left(request_key, length($2)) = $2",
    )
    .bind(SOURCE)
    .bind(prefix)
    .fetch_all(pool)
    .await?;
    let mut offsets: Vec<usize> = keys
        .iter()
        .filter_map(|key| key.strip_prefix(prefix)?.parse::<usize>().ok())
        .collect();
    offsets.sort_unstable();
    offsets.dedup();
    Ok(offsets)
}

async fn fetch_whole_snapshot_unconditional(
    pool: &PgPool,
    client: &reqwest::Client,
    base: &str,
    now: DateTime<Utc>,
    cap: &http_cache::RequestCap,
) -> Result<SnapshotFetch> {
    let mut gateways = Vec::new();
    let mut writes = Vec::new();
    for page in 0..MAX_PAGES {
        let offset = page * PAGE_LIMIT;
        let fetched = fetch_page(pool, client, base, offset, now, cap, true).await?;
        let (rows, cache) = match fetched {
            PageFetch::Fetched { rows, cache, .. } => (rows, cache),
            PageFetch::NotModified { .. } | PageFetch::Backoff => {
                bail!("LoRaWAN unconditional refetch at offset {offset} did not return data")
            }
        };
        writes.push(cache);
        if rows.is_empty() {
            if page == 0 {
                bail!("LoRaWAN returned an empty first page");
            }
            return Ok(SnapshotFetch {
                gateways,
                unchanged: false,
                writes,
            });
        }
        gateways.extend(rows);
        if page + 1 == MAX_PAGES {
            bail!("LoRaWAN pagination exceeded {MAX_PAGES} pages");
        }
    }
    unreachable!("the full-fetch pagination loop always returns or bails")
}

/// Fetch every page conditionally, proving the full snapshot before skipping a
/// rewrite. A 304 on an earlier page is cross-checked against the known page
/// offsets; if any later page changed, the full snapshot is fetched without
/// conditionals so no update is ever missed from a 304 body-less page.
async fn fetch_all_gateways(
    pool: &PgPool,
    client: &reqwest::Client,
    base: &str,
    now: DateTime<Utc>,
    cap: &http_cache::RequestCap,
) -> Result<SnapshotFetch> {
    let known_offsets = known_page_offsets(pool).await?;
    let last_known = known_offsets.last().copied();
    let mut gateways = Vec::new();
    let mut writes: Vec<CacheWrite> = Vec::new();
    let mut unchanged = true;
    let mut saw_not_modified = false;

    for page in 0..MAX_PAGES {
        let offset = page * PAGE_LIMIT;
        let fetched = fetch_page(pool, client, base, offset, now, cap, false).await?;
        match fetched {
            PageFetch::Backoff => {
                bail!("LoRaWAN page at offset {offset} is in cache backoff")
            }
            PageFetch::NotModified { cache } => {
                saw_not_modified = true;
                if !unchanged {
                    return fetch_whole_snapshot_unconditional(pool, client, base, now, cap).await;
                }
                writes.push(cache);
                if last_known.is_none_or(|last| offset >= last) {
                    return Ok(SnapshotFetch {
                        gateways,
                        unchanged,
                        writes,
                    });
                }
                continue;
            }
            PageFetch::Fetched {
                rows,
                unchanged: page_unchanged,
                cache,
            } => {
                if !page_unchanged {
                    unchanged = false;
                }
                writes.push(cache);
                if rows.is_empty() {
                    if page == 0 {
                        let message = "LoRaWAN returned an empty first page";
                        record_cache_error(
                            pool,
                            "lorawan:page:0",
                            now,
                            fetch_runtime::ErrorStatus::Error,
                            message,
                            Some(now + chrono::Duration::seconds(300)),
                        )
                        .await;
                        bail!("{message}");
                    }
                    if saw_not_modified && !unchanged {
                        return fetch_whole_snapshot_unconditional(pool, client, base, now, cap)
                            .await;
                    }
                    return Ok(SnapshotFetch {
                        gateways,
                        unchanged,
                        writes,
                    });
                }
                gateways.extend(rows);
                if saw_not_modified && !unchanged {
                    return fetch_whole_snapshot_unconditional(pool, client, base, now, cap).await;
                }
                if let Some(last) = last_known
                    && offset >= last
                {
                    return Ok(SnapshotFetch {
                        gateways,
                        unchanged,
                        writes,
                    });
                }
                if page + 1 == MAX_PAGES {
                    let message = format!("LoRaWAN pagination exceeded {MAX_PAGES} pages");
                    let key = http_cache::redacted_key("lorawan", &["page", &offset.to_string()]);
                    record_cache_error(
                        pool,
                        &key,
                        now,
                        fetch_runtime::ErrorStatus::Error,
                        &message,
                        Some(now + chrono::Duration::seconds(300)),
                    )
                    .await;
                    bail!("{message}");
                }
            }
        }
    }

    unreachable!("the pagination loop always returns or bails")
}

fn filter_to_bbox(gateways: Vec<PacketBrokerGateway>) -> (Vec<PacketBrokerGateway>, usize) {
    let inside: Vec<PacketBrokerGateway> = gateways
        .into_iter()
        .filter(|gateway| {
            gateway
                .location
                .as_ref()
                .is_some_and(|location| within_poland_bbox(location.latitude, location.longitude))
        })
        .collect();
    let unique: BTreeSet<String> = inside.iter().map(external_id).collect();
    let duplicates = inside.len().saturating_sub(unique.len());
    (inside, duplicates)
}

async fn upsert(
    pool: &PgPool,
    gateways: &[LorawanGateway],
    now: DateTime<Utc>,
    attribution: &str,
    protected_ids: &[String],
) -> Result<RunStats> {
    let mut tx = pool.begin().await?;

    for chunk in gateways.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO lorawan_gateways
                 (external_id, net_id, tenant_id, gateway_id, eui, cluster_id,
                  latitude, longitude, geom, altitude_m, accuracy_m, online,
                  antenna_placement, antenna_count, fine_timestamps,
                  frequency_plan, frequency_plan_source, source_updated_at,
                  first_seen_at, last_synced_at, raw, raw_hash, attribution)
             ",
        );
        query.push_values(chunk, |mut row, gateway| {
            row.push_bind(&gateway.external_id)
                .push_bind(&gateway.net_id)
                .push_bind(&gateway.tenant_id)
                .push_bind(&gateway.gateway_id)
                .push_bind(&gateway.eui)
                .push_bind(&gateway.cluster_id)
                .push_bind(gateway.latitude)
                .push_bind(gateway.longitude)
                .push("ST_SetSRID(ST_MakePoint(")
                .push_bind_unseparated(gateway.longitude)
                .push_unseparated(", ")
                .push_bind_unseparated(gateway.latitude)
                .push_unseparated("), 4326)::geography")
                .push_bind(gateway.altitude_m)
                .push_bind(gateway.accuracy_m)
                .push_bind(gateway.online)
                .push_bind(&gateway.antenna_placement)
                .push_bind(gateway.antenna_count)
                .push_bind(gateway.fine_timestamps)
                .push_bind(&gateway.frequency_plan)
                .push_bind(&gateway.frequency_plan_source)
                .push_bind(gateway.source_updated_at)
                .push_bind(now)
                .push_bind(now)
                .push_bind(&gateway.raw)
                .push_bind(&gateway.raw_hash)
                .push_bind(attribution);
        });
        query.push(
            " ON CONFLICT (external_id) DO UPDATE SET \
                 net_id = EXCLUDED.net_id, tenant_id = EXCLUDED.tenant_id, \
                 gateway_id = EXCLUDED.gateway_id, eui = EXCLUDED.eui, \
                 cluster_id = EXCLUDED.cluster_id, latitude = EXCLUDED.latitude, \
                 longitude = EXCLUDED.longitude, geom = EXCLUDED.geom, \
                 altitude_m = EXCLUDED.altitude_m, accuracy_m = EXCLUDED.accuracy_m, \
                 online = EXCLUDED.online, \
                 antenna_placement = EXCLUDED.antenna_placement, \
                 antenna_count = EXCLUDED.antenna_count, \
                 fine_timestamps = EXCLUDED.fine_timestamps, \
                 frequency_plan = EXCLUDED.frequency_plan, \
                 frequency_plan_source = EXCLUDED.frequency_plan_source, \
                 source_updated_at = EXCLUDED.source_updated_at, \
                 last_synced_at = EXCLUDED.last_synced_at, \
                 hidden_at = NULL, retired_at = NULL, missing_count = 0, \
                 raw = EXCLUDED.raw, raw_hash = EXCLUDED.raw_hash, \
                 attribution = EXCLUDED.attribution",
        );
        query.build().execute(&mut *tx).await?;
    }

    let missed = sqlx::query(
        "UPDATE lorawan_gateways
         SET missing_count = missing_count + 1,
             hidden_at = COALESCE(hidden_at, $1),
             retired_at = CASE
                 WHEN missing_count + 1 >= 2 THEN COALESCE(retired_at, $1)
                 ELSE retired_at
             END
         WHERE retired_at IS NULL AND external_id <> ALL($2)",
    )
    .bind(now)
    .bind(protected_ids)
    .execute(&mut *tx)
    .await?
    .rows_affected();

    tx.commit().await?;

    let seen = gateways.len() as i64;
    tracing::info!(seen, missed, "LoRaWAN visibility lifecycle applied");
    Ok(RunStats {
        seen,
        changed: seen,
        skipped: false,
    })
}
