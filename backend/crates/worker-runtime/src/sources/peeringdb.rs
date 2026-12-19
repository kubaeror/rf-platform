//! PeeringDB daily snapshot worker (Wave 6 T7).
//!
//! The nine official daily snapshot objects (`fac`, `ix`, `org`, `net`,
//! `carrier`, `netfac`, `netixlan`, `carrierfac`, `ixfac`) are fetched from
//! `public.peeringdb.com/{object}-0.json` once per run under one run-level
//! budget reservation and an explicit 27-request per-run cap (9 objects x 3
//! attempts). Each object has a stable redacted cache key
//! `peeringdb:{object}:0`, conditional validators, and a content hash. Only
//! allowlisted public business fields are deserialized; contacts, addresses,
//! IP addresses, router-side IDs, notes, and raw payloads are ignored.
//!
//! The worker writes `network_operators`, `network_facilities`, `network_ixps`,
//! `network_facility_operators`, `network_ixp_members`,
//! `network_ixp_facilities`, and `network_import_runs` in one transaction,
//! filtered to `geo_countries.in_scope`. Soft deletes are scoped to
//! `PEERINGDB` rows absent from a complete successful snapshot. It never
//! writes UKE/C11/C8a/C12a tables.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use reqwest::header::USER_AGENT;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

pub const SOURCE: &str = "PEERINGDB";
pub const WORKER: &str = "c13-peeringdb";
pub const SNAPSHOT_BASE: &str = "https://public.peeringdb.com";
pub const USER_AGENT_VALUE: &str = "rf-platform-peeringdb/0.2";
pub const LICENSE: &str =
    "PeeringDB Acceptable Use Policy (Internet research and analysis, non-commercial)";
pub const ATTRIBUTION: &str = "PeeringDB";
pub const SNAPSHOT_OBJECTS: [&str; 9] = [
    "fac",
    "ix",
    "org",
    "net",
    "carrier",
    "netfac",
    "netixlan",
    "carrierfac",
    "ixfac",
];
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
pub const MAX_BODY_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_CONSECUTIVE_FAILURES: u32 = 2;
const MAX_ATTEMPTS: u32 = MAX_CONSECUTIVE_FAILURES + 1;
/// Explicit hard per-run cap: 9 snapshot objects times 3 attempts each.
pub const MAX_REQUESTS_PER_RUN: usize = 27;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const BACKOFF_BASE: Duration = Duration::from_secs(1);
const BACKOFF_MAX: Duration = Duration::from_secs(30);
const MAX_RETRY_AFTER_SLEEP: Duration = Duration::from_secs(5);
const BATCH_SIZE: usize = 500;

const INFO_TRAFFIC_ALLOWLIST: [&str; 18] = [
    "0-20Mbps",
    "20-100Mbps",
    "100-1000Mbps",
    "1-5Gbps",
    "5-10Gbps",
    "10-20Gbps",
    "20-50Gbps",
    "50-100Gbps",
    "100-200Gbps",
    "200-300Gbps",
    "300-500Gbps",
    "500-1000Gbps",
    "1-5Tbps",
    "5-10Tbps",
    "10-20Tbps",
    "20-50Tbps",
    "50-100Tbps",
    "100+Tbps",
];
const INFO_SCOPE_ALLOWLIST: [&str; 10] = [
    "Global",
    "Regional",
    "Europe",
    "Africa",
    "Asia Pacific",
    "Australia",
    "Middle East",
    "North America",
    "South America",
    "Not Disclosed",
];
const INFO_TYPES_ALLOWLIST: [&str; 10] = [
    "NSP",
    "Content",
    "Cable/DSL/ISP",
    "Enterprise",
    "Educational/Research",
    "Non-Profit",
    "Route Server",
    "Network Services",
    "Route Collector",
    "Government",
];

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SnapshotMeta {
    #[serde(default, deserialize_with = "deserialize_generated")]
    pub generated: Option<i64>,
}

fn deserialize_generated<'de, D>(deserializer: D) -> std::result::Result<Option<i64>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(Value::Number(number)) => number.as_i64().or_else(|| {
            number
                .as_f64()
                .filter(|value| value.is_finite() && value.fract() == 0.0)
                .map(|value| value as i64)
        }),
        Some(Value::String(value)) => value.trim().parse::<i64>().ok(),
        _ => None,
    })
}

fn deserialize_optional_string<'de, D>(
    deserializer: D,
) -> std::result::Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(Value::String(value)) => {
            let trimmed = value.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        Some(Value::Number(number)) => Some(number.to_string()),
        _ => None,
    })
}

fn deserialize_info_types<'de, D>(deserializer: D) -> std::result::Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Vec<Value>>::deserialize(deserializer)?;
    Ok(value
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| item.as_str().map(str::trim).map(str::to_string))
        .filter(|item| !item.is_empty())
        .collect())
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PeeringDbFacility {
    pub id: i64,
    #[serde(default)]
    pub org_id: Option<i64>,
    #[serde(default)]
    pub org_name: Option<String>,
    pub name: String,
    #[serde(default)]
    pub city: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub latitude: Option<f64>,
    #[serde(default)]
    pub longitude: Option<f64>,
    #[serde(default)]
    pub net_count: Option<i32>,
    #[serde(default)]
    pub ix_count: Option<i32>,
    #[serde(default)]
    pub carrier_count: Option<i32>,
    pub status: String,
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub updated: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PeeringDbIxp {
    pub id: i64,
    #[serde(default)]
    pub org_id: Option<i64>,
    pub name: String,
    #[serde(default)]
    pub city: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub net_count: Option<i32>,
    #[serde(default)]
    pub fac_count: Option<i32>,
    pub status: String,
    #[serde(default, deserialize_with = "deserialize_optional_string")]
    pub updated: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PeeringDbOrg {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub country: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PeeringDbNet {
    pub id: i64,
    #[serde(default)]
    pub asn: Option<i64>,
    pub name: String,
    #[serde(default)]
    pub org_id: Option<i64>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub info_traffic: Option<String>,
    #[serde(default)]
    pub info_scope: Option<String>,
    #[serde(default, deserialize_with = "deserialize_info_types")]
    pub info_types: Vec<String>,
    #[serde(default)]
    pub info_prefixes4: Option<i32>,
    #[serde(default)]
    pub info_prefixes6: Option<i32>,
    #[serde(default)]
    pub info_ratio: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PeeringDbCarrier {
    pub id: i64,
    #[serde(default)]
    pub org_id: Option<i64>,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PeeringDbNetFac {
    pub net_id: i64,
    pub fac_id: i64,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PeeringDbNetIxLan {
    pub net_id: i64,
    pub ix_id: i64,
    #[serde(default)]
    pub ixlan_id: Option<i64>,
    #[serde(default, rename = "speed", alias = "speed_mbps")]
    pub speed_mbps: Option<i64>,
    #[serde(default)]
    pub operational: Option<bool>,
    #[serde(default)]
    pub is_rs_peer: Option<bool>,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PeeringDbCarrierFac {
    pub carrier_id: i64,
    pub fac_id: i64,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PeeringDbIxFac {
    pub ix_id: i64,
    pub fac_id: i64,
    pub status: String,
}

#[derive(Debug, Clone, Default)]
pub struct SnapshotBatch {
    pub fac: Vec<PeeringDbFacility>,
    pub ix: Vec<PeeringDbIxp>,
    pub org: Vec<PeeringDbOrg>,
    pub net: Vec<PeeringDbNet>,
    pub carrier: Vec<PeeringDbCarrier>,
    pub netfac: Vec<PeeringDbNetFac>,
    pub netixlan: Vec<PeeringDbNetIxLan>,
    pub carrierfac: Vec<PeeringDbCarrierFac>,
    pub ixfac: Vec<PeeringDbIxFac>,
    pub generated: Option<i64>,
    pub digests: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default)]
pub struct SnapshotParts {
    pub fac: Vec<u8>,
    pub ix: Vec<u8>,
    pub org: Vec<u8>,
    pub net: Vec<u8>,
    pub carrier: Vec<u8>,
    pub netfac: Vec<u8>,
    pub netixlan: Vec<u8>,
    pub carrierfac: Vec<u8>,
    pub ixfac: Vec<u8>,
}

#[derive(Deserialize)]
struct SnapshotEnvelope<T> {
    data: Vec<T>,
    #[serde(default)]
    meta: Option<SnapshotMeta>,
}

/// Parses one `{"data":[...],"meta":{"generated":...}}` snapshot envelope.
/// All contact/IP/raw fields are ignored by the allowlisted structs.
pub fn parse_snapshot<T: DeserializeOwned>(
    object: &str,
    body: &[u8],
) -> Result<(Vec<T>, Option<i64>)> {
    let envelope: SnapshotEnvelope<T> = serde_json::from_slice(body)
        .with_context(|| format!("PeeringDB {object} snapshot is not valid JSON"))?;
    Ok((envelope.data, envelope.meta.and_then(|meta| meta.generated)))
}

/// Parses all nine snapshot files and records each file's SHA-256 digest.
pub fn parse_snapshot_batch(parts: &SnapshotParts) -> Result<SnapshotBatch> {
    let (fac, fac_generated) = parse_snapshot::<PeeringDbFacility>("fac", &parts.fac)?;
    let (ix, ix_generated) = parse_snapshot::<PeeringDbIxp>("ix", &parts.ix)?;
    let (org, org_generated) = parse_snapshot::<PeeringDbOrg>("org", &parts.org)?;
    let (net, net_generated) = parse_snapshot::<PeeringDbNet>("net", &parts.net)?;
    let (carrier, carrier_generated) =
        parse_snapshot::<PeeringDbCarrier>("carrier", &parts.carrier)?;
    let (netfac, netfac_generated) = parse_snapshot::<PeeringDbNetFac>("netfac", &parts.netfac)?;
    let (netixlan, netixlan_generated) =
        parse_snapshot::<PeeringDbNetIxLan>("netixlan", &parts.netixlan)?;
    let (carrierfac, carrierfac_generated) =
        parse_snapshot::<PeeringDbCarrierFac>("carrierfac", &parts.carrierfac)?;
    let (ixfac, ixfac_generated) = parse_snapshot::<PeeringDbIxFac>("ixfac", &parts.ixfac)?;
    let generated = [
        fac_generated,
        ix_generated,
        org_generated,
        net_generated,
        carrier_generated,
        netfac_generated,
        netixlan_generated,
        carrierfac_generated,
        ixfac_generated,
    ]
    .into_iter()
    .flatten()
    .next();
    let digests = vec![
        ("fac".to_string(), http_cache::sha256_hex(&parts.fac)),
        ("ix".to_string(), http_cache::sha256_hex(&parts.ix)),
        ("org".to_string(), http_cache::sha256_hex(&parts.org)),
        ("net".to_string(), http_cache::sha256_hex(&parts.net)),
        (
            "carrier".to_string(),
            http_cache::sha256_hex(&parts.carrier),
        ),
        ("netfac".to_string(), http_cache::sha256_hex(&parts.netfac)),
        (
            "netixlan".to_string(),
            http_cache::sha256_hex(&parts.netixlan),
        ),
        (
            "carrierfac".to_string(),
            http_cache::sha256_hex(&parts.carrierfac),
        ),
        ("ixfac".to_string(), http_cache::sha256_hex(&parts.ixfac)),
    ];
    Ok(SnapshotBatch {
        fac,
        ix,
        org,
        net,
        carrier,
        netfac,
        netixlan,
        carrierfac,
        ixfac,
        generated,
        digests,
    })
}

// ---------------------------------------------------------------------------
// Gate / HTTP
// ---------------------------------------------------------------------------

async fn source_gate_open(pool: &PgPool) -> Result<bool> {
    let row: Option<(bool, String, bool, bool)> = sqlx::query_as(
        "SELECT enabled, license_status, consent_required,
                (consent_reference IS NOT NULL AND btrim(consent_reference) <> ''
                 AND consent_date IS NOT NULL)
         FROM source_catalog WHERE key = $1",
    )
    .bind(SOURCE)
    .fetch_optional(pool)
    .await?;
    Ok(match row {
        Some((enabled, license_status, consent_required, consent_recorded)) => {
            enabled && license_status == "approved" && (!consent_required || consent_recorded)
        }
        None => false,
    })
}

pub fn build_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .user_agent(USER_AGENT_VALUE)
        .gzip(true)
        .http1_only()
        .build()
        .context("could not build the PeeringDB HTTP client")
}

fn object_request_key(object: &str) -> String {
    format!("peeringdb:{object}:0")
}

fn is_loopback_base(base_url: &str) -> bool {
    let Some(rest) = base_url
        .strip_prefix("http://")
        .or_else(|| base_url.strip_prefix("https://"))
    else {
        return false;
    };
    rest.starts_with("127.0.0.1:") || rest.starts_with("localhost:") || rest.starts_with("[::1]:")
}

fn retry_delay(base_url: &str, attempt: u32) -> Duration {
    if is_loopback_base(base_url) {
        return Duration::ZERO;
    }
    fetch_runtime::policy::backoff_delay(
        attempt,
        chrono::Duration::from_std(BACKOFF_BASE).unwrap_or_default(),
        chrono::Duration::from_std(BACKOFF_MAX).unwrap_or_default(),
    )
    .to_std()
    .unwrap_or(BACKOFF_MAX)
}

fn object_url(base_url: &str, object: &str) -> String {
    format!("{}/{object}-0.json", base_url.trim_end_matches('/'))
}

enum FetchResult {
    NotModified {
        key: String,
    },
    Unchanged {
        key: String,
        etag: Option<String>,
        last_modified: Option<String>,
        sha256: String,
    },
    Changed {
        key: String,
        etag: Option<String>,
        last_modified: Option<String>,
        sha256: String,
        body: Vec<u8>,
    },
}

async fn record_cache_error_awaited(
    pool: &PgPool,
    key: &str,
    now: DateTime<Utc>,
    status: http_cache::ErrorStatus,
    message: &str,
    next_allowed_at: Option<DateTime<Utc>>,
) {
    http_cache::log_record_error(pool, SOURCE, key, now, status, message, next_allowed_at).await;
}

fn transport_message(object: &str, error: reqwest::Error) -> String {
    format!(
        "PeeringDB {object} request failed: {}",
        http_cache::without_url_message(&anyhow::Error::new(error))
    )
}

async fn fetch_object(
    pool: &PgPool,
    client: &reqwest::Client,
    base_url: &str,
    object: &str,
    now: DateTime<Utc>,
    cap: &http_cache::RequestCap,
) -> Result<FetchResult> {
    let key = object_request_key(object);
    if http_cache::cache_backoff_active(pool, SOURCE, &key, now).await? {
        bail!("PeeringDB {object} request is in cache backoff");
    }
    let conditional = http_cache::conditional_headers(pool, SOURCE, &key).await?;
    let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, &key).await?;
    let url = object_url(base_url, object);
    let mut last_error = String::new();
    let mut last_rate_limited = false;
    let mut last_next_allowed: Option<DateTime<Utc>> = None;

    for attempt in 0..MAX_ATTEMPTS {
        http_cache::acquire_request_slot(cap, pool, SOURCE, &key, now).await?;
        let request = http_cache::apply_conditionals(
            client.get(&url).header(USER_AGENT, USER_AGENT_VALUE),
            &conditional,
        );
        let response = match request.send().await {
            Ok(response) => response,
            Err(error) => {
                last_error = transport_message(object, error);
                last_rate_limited = false;
                last_next_allowed = Some(now + chrono::Duration::seconds(300));
                if attempt + 1 >= MAX_ATTEMPTS {
                    break;
                }
                let delay = retry_delay(base_url, attempt);
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                continue;
            }
        };
        let status = response.status();
        if status == reqwest::StatusCode::NOT_MODIFIED {
            if previous_hash.is_none() {
                let message = format!(
                    "PeeringDB {object} returned 304 without a previous successful snapshot"
                );
                record_cache_error_awaited(
                    pool,
                    &key,
                    now,
                    http_cache::ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
                bail!("{message}");
            }
            return Ok(FetchResult::NotModified { key });
        }
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            let retry_at = fetch_runtime::policy::parse_retry_after(
                response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|value| value.to_str().ok()),
                now,
            );
            last_error = format!("PeeringDB {object} request failed: HTTP {status}");
            last_rate_limited = true;
            last_next_allowed = Some(retry_at.unwrap_or_else(|| now + chrono::Duration::hours(1)));
            if attempt + 1 >= MAX_ATTEMPTS {
                break;
            }
            if let Some(retry_at) = retry_at {
                let delay = (retry_at - now).to_std().unwrap_or(Duration::ZERO);
                if delay > MAX_RETRY_AFTER_SLEEP {
                    let message = format!("{last_error} (Retry-After {}s)", delay.as_secs());
                    record_cache_error_awaited(
                        pool,
                        &key,
                        now,
                        http_cache::ErrorStatus::RateLimited,
                        &message,
                        Some(retry_at),
                    )
                    .await;
                    bail!("{message}");
                }
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                } else {
                    let delay = retry_delay(base_url, attempt);
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                    }
                }
            } else {
                let delay = retry_delay(base_url, attempt);
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
            }
            continue;
        }
        if status.is_server_error() {
            let retry_at = fetch_runtime::policy::parse_retry_after(
                response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|value| value.to_str().ok()),
                now,
            );
            last_error = format!("PeeringDB {object} request failed: HTTP {status}");
            last_rate_limited = false;
            last_next_allowed =
                Some(retry_at.unwrap_or_else(|| now + chrono::Duration::seconds(300)));
            if attempt + 1 >= MAX_ATTEMPTS {
                break;
            }
            if let Some(retry_at) = retry_at {
                let delay = (retry_at - now).to_std().unwrap_or(Duration::ZERO);
                if delay > MAX_RETRY_AFTER_SLEEP {
                    let message = format!("{last_error} (Retry-After {}s)", delay.as_secs());
                    record_cache_error_awaited(
                        pool,
                        &key,
                        now,
                        http_cache::ErrorStatus::Error,
                        &message,
                        Some(retry_at),
                    )
                    .await;
                    bail!("{message}");
                }
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                } else {
                    let delay = retry_delay(base_url, attempt);
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                    }
                }
            } else {
                let delay = retry_delay(base_url, attempt);
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
            }
            continue;
        }
        if !status.is_success() {
            let message = format!("PeeringDB {object} request failed: HTTP {status}");
            record_cache_error_awaited(
                pool,
                &key,
                now,
                http_cache::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }

        let (etag, last_modified) = http_cache::response_validators(&response);
        if response
            .content_length()
            .is_some_and(|length| length > MAX_BODY_BYTES)
        {
            let message =
                format!("PeeringDB {object} response exceeds the {MAX_BODY_BYTES} byte limit");
            record_cache_error_awaited(
                pool,
                &key,
                now,
                http_cache::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }
        let body = match response.bytes().await {
            Ok(bytes) if bytes.len() as u64 <= MAX_BODY_BYTES => bytes.to_vec(),
            Ok(_) => {
                let message =
                    format!("PeeringDB {object} response exceeds the {MAX_BODY_BYTES} byte limit");
                record_cache_error_awaited(
                    pool,
                    &key,
                    now,
                    http_cache::ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
                bail!("{message}");
            }
            Err(error) => {
                last_error = format!(
                    "PeeringDB {object} body read failed: {}",
                    http_cache::without_url_message(&anyhow::Error::new(error))
                );
                last_rate_limited = false;
                last_next_allowed = Some(now + chrono::Duration::seconds(300));
                if attempt + 1 >= MAX_ATTEMPTS {
                    break;
                }
                let delay = retry_delay(base_url, attempt);
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                continue;
            }
        };
        let sha256 = http_cache::sha256_hex(&body);
        if previous_hash.as_deref() == Some(sha256.as_str()) {
            return Ok(FetchResult::Unchanged {
                key,
                etag,
                last_modified,
                sha256,
            });
        }
        return Ok(FetchResult::Changed {
            key,
            etag,
            last_modified,
            sha256,
            body,
        });
    }

    let message =
        format!("PeeringDB {object} request failed after {MAX_ATTEMPTS} attempts: {last_error}");
    let status = if last_rate_limited {
        http_cache::ErrorStatus::RateLimited
    } else {
        http_cache::ErrorStatus::Error
    };
    let next = last_next_allowed.unwrap_or_else(|| {
        now + chrono::Duration::seconds(if last_rate_limited { 3600 } else { 300 })
    });
    record_cache_error_awaited(pool, &key, now, status, &message, Some(next)).await;
    bail!("{message}")
}

#[derive(Clone)]
enum CacheWrite {
    Success {
        key: String,
        etag: Option<String>,
        last_modified: Option<String>,
        sha256: String,
    },
    NotModified {
        key: String,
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
                key,
                etag,
                last_modified,
                sha256,
            } => {
                http_cache::record_success(
                    pool,
                    SOURCE,
                    key,
                    now,
                    etag.as_deref(),
                    last_modified.as_deref(),
                    sha256,
                )
                .await?;
            }
            CacheWrite::NotModified { key } => {
                http_cache::record_not_modified(pool, SOURCE, key, now).await?;
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Database sync
// ---------------------------------------------------------------------------

fn nonempty(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn normalized_country(value: Option<&str>) -> Option<String> {
    let value = value?.trim().to_ascii_uppercase();
    (value.len() == 2 && value.bytes().all(|byte| byte.is_ascii_alphabetic())).then_some(value)
}

fn country_in_scope(value: Option<&str>, scope: &HashSet<String>) -> Option<String> {
    normalized_country(value).filter(|country| scope.contains(country))
}

fn parse_id(external_id: &str, prefix: &str) -> Option<i64> {
    external_id
        .strip_prefix(prefix)?
        .parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
}

fn status_ok(status: &str) -> bool {
    status.trim().eq_ignore_ascii_case("ok")
}

fn map_status(status: &str) -> &'static str {
    match status.trim().to_ascii_lowercase().as_str() {
        "ok" => "ACTIVE",
        "pending" => "PLANNED",
        "deleted" => "DECOMMISSIONED",
        _ => "UNKNOWN",
    }
}

fn valid_point(latitude: Option<f64>, longitude: Option<f64>) -> Option<(f64, f64)> {
    let latitude = latitude.filter(|value| value.is_finite() && (-90.0..=90.0).contains(value))?;
    let longitude =
        longitude.filter(|value| value.is_finite() && (-180.0..=180.0).contains(value))?;
    Some((longitude, latitude))
}

fn nonnegative_i32(value: Option<i32>) -> Option<i32> {
    value.filter(|value| *value >= 0)
}

fn allowed_text(value: Option<&str>, allowlist: &[&str]) -> Option<String> {
    let trimmed = value?.trim();
    allowlist.contains(&trimmed).then(|| trimmed.to_string())
}

fn allowed_info_types(values: &[String]) -> Vec<String> {
    let mut output = Vec::new();
    for value in values {
        let trimmed = value.trim();
        if INFO_TYPES_ALLOWLIST.contains(&trimmed)
            && !output.iter().any(|item: &String| item == trimmed)
            && output.len() < 10
        {
            output.push(trimmed.to_string());
        }
    }
    output
}

fn allowed_asn(asn: Option<i64>) -> Option<i64> {
    asn.filter(|value| (1..=4_294_967_295).contains(value))
}

fn filter_carriers(value: Option<i32>) -> Option<i32> {
    nonnegative_i32(value)
}

async fn load_in_scope_countries_tx(
    tx: &mut sqlx::Transaction<'_, Postgres>,
) -> Result<HashSet<String>> {
    let codes: Vec<String> = sqlx::query_scalar("SELECT code FROM geo_countries WHERE in_scope")
        .fetch_all(&mut **tx)
        .await?;
    Ok(codes
        .into_iter()
        .map(|code| code.trim().to_ascii_uppercase())
        .collect())
}

async fn match_city(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    country_code: &str,
    city: Option<&str>,
    point: Option<(f64, f64)>,
) -> Result<Option<i64>> {
    let Some(city) = city.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if let Some((longitude, latitude)) = point {
        let exact: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM network_cities
             WHERE country_code = $1 AND active
               AND normalized_name = rf_unaccent(lower($2))
               AND ST_DWithin(location,
                     ST_SetSRID(ST_MakePoint($3, $4), 4326)::geography, 100000)
             ORDER BY ST_Distance(location,
                     ST_SetSRID(ST_MakePoint($3, $4), 4326)::geography), id
             LIMIT 1",
        )
        .bind(country_code)
        .bind(city)
        .bind(longitude)
        .bind(latitude)
        .fetch_optional(&mut **tx)
        .await?;
        if exact.is_some() {
            return Ok(exact);
        }
        let nearest: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM network_cities
             WHERE country_code = $1 AND active
               AND ST_DWithin(location,
                     ST_SetSRID(ST_MakePoint($2, $3), 4326)::geography, 25000)
             ORDER BY ST_Distance(location,
                     ST_SetSRID(ST_MakePoint($2, $3), 4326)::geography), id
             LIMIT 1",
        )
        .bind(country_code)
        .bind(longitude)
        .bind(latitude)
        .fetch_optional(&mut **tx)
        .await?;
        return Ok(nearest);
    }
    let exact: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM network_cities
         WHERE country_code = $1 AND active
           AND normalized_name = rf_unaccent(lower($2))
         ORDER BY id
         LIMIT 1",
    )
    .bind(country_code)
    .bind(city)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(exact)
}

struct OperatorRow {
    external_id: String,
    name: String,
    operator_type: &'static str,
    asn: Option<i64>,
    country_code: Option<String>,
    info_traffic: Option<String>,
    info_scope: Option<String>,
    info_types: Vec<String>,
    info_prefixes4: Option<i32>,
    info_prefixes6: Option<i32>,
}

async fn upsert_operators(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    rows: &[OperatorRow],
    now: DateTime<Utc>,
) -> Result<()> {
    for chunk in rows.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO network_operators
                 (source_key, external_id, name, normalized_name, operator_type,
                  asn, country_code, info_traffic, info_scope, info_types,
                  info_prefixes4, info_prefixes6, fetched_at, active)
             ",
        );
        query.push_values(chunk, |mut row, operator| {
            row.push_bind(SOURCE)
                .push_bind(&operator.external_id)
                .push_bind(&operator.name)
                .push("rf_unaccent(lower(")
                .push_bind_unseparated(&operator.name)
                .push_unseparated("))")
                .push_bind(operator.operator_type)
                .push_bind(operator.asn)
                .push_bind(&operator.country_code)
                .push_bind(&operator.info_traffic)
                .push_bind(&operator.info_scope)
                .push_bind(&operator.info_types)
                .push_bind(operator.info_prefixes4)
                .push_bind(operator.info_prefixes6)
                .push_bind(now)
                .push_bind(true);
        });
        query.push(
            " ON CONFLICT (source_key, external_id) DO UPDATE SET
                 name = EXCLUDED.name,
                 normalized_name = EXCLUDED.normalized_name,
                 operator_type = EXCLUDED.operator_type,
                 asn = EXCLUDED.asn,
                 country_code = EXCLUDED.country_code,
                 info_traffic = EXCLUDED.info_traffic,
                 info_scope = EXCLUDED.info_scope,
                 info_types = EXCLUDED.info_types,
                 info_prefixes4 = EXCLUDED.info_prefixes4,
                 info_prefixes6 = EXCLUDED.info_prefixes6,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true",
        );
        query.build().execute(&mut **tx).await?;
    }
    Ok(())
}

async fn upsert_presence(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    facility_id: i64,
    operator_id: i64,
    role: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO network_facility_operators
             (facility_id, operator_id, role, source_key, fetched_at, active)
         VALUES ($1, $2, $3, $4, $5, true)
         ON CONFLICT (facility_id, operator_id, role, source_key) DO UPDATE SET
             fetched_at = EXCLUDED.fetched_at,
             active = true",
    )
    .bind(facility_id)
    .bind(operator_id)
    .bind(role)
    .bind(SOURCE)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn upsert_ixp_facility(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    ixp_id: i64,
    facility_id: i64,
    now: DateTime<Utc>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO network_ixp_facilities
             (ixp_id, facility_id, source_key, fetched_at, active)
         VALUES ($1, $2, $3, $4, true)
         ON CONFLICT (ixp_id, facility_id, source_key) DO UPDATE SET
             fetched_at = EXCLUDED.fetched_at,
             active = true",
    )
    .bind(ixp_id)
    .bind(facility_id)
    .bind(SOURCE)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[derive(Default)]
struct MemberAggregate {
    port_count: i32,
    operational_port_count: i32,
    rs_peer_port_count: i32,
    declared_speed_mbps: i64,
    operational_speed_mbps: i64,
}

async fn existing_id_set(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    sql: &'static str,
    prefix: &str,
) -> Result<HashSet<i64>> {
    let rows: Vec<String> = sqlx::query_scalar(sql)
        .bind(SOURCE)
        .fetch_all(&mut **tx)
        .await?;
    Ok(rows
        .iter()
        .filter_map(|external_id| parse_id(external_id, prefix))
        .collect())
}

async fn sync_batch(
    pool: &PgPool,
    batch: &SnapshotBatch,
    now: DateTime<Utc>,
    changed: &HashSet<String>,
) -> Result<RunStats> {
    let mut tx = pool.begin().await?;
    let scope = load_in_scope_countries_tx(&mut tx).await?;
    let is_changed = |object: &str| changed.contains(object);

    let existing_fac = existing_id_set(
        &mut tx,
        "SELECT external_id FROM network_facilities
         WHERE source_key = $1 AND active",
        "fac:",
    )
    .await?;
    let existing_ix = existing_id_set(
        &mut tx,
        "SELECT external_id FROM network_ixps
         WHERE source_key = $1 AND active",
        "ix:",
    )
    .await?;
    let existing_net = existing_id_set(
        &mut tx,
        "SELECT external_id FROM network_operators
         WHERE source_key = $1 AND active AND operator_type = 'NETWORK'",
        "net:",
    )
    .await?;
    let existing_org = existing_id_set(
        &mut tx,
        "SELECT external_id FROM network_operators
         WHERE source_key = $1 AND active AND operator_type = 'OTHER'
           AND external_id LIKE 'org:%'",
        "org:",
    )
    .await?;
    let existing_carrier = existing_id_set(
        &mut tx,
        "SELECT external_id FROM network_operators
         WHERE source_key = $1 AND active AND operator_type = 'CARRIER'",
        "carrier:",
    )
    .await?;

    let existing_fac_org_links: Vec<(String, String)> = sqlx::query_as(
        "SELECT f.external_id, o.external_id
         FROM network_facilities f
         JOIN network_operators o ON o.id = f.operator_id
         WHERE f.source_key = $1 AND f.active AND o.source_key = $1 AND o.active
           AND o.external_id LIKE 'org:%'",
    )
    .bind(SOURCE)
    .fetch_all(&mut *tx)
    .await?;
    let existing_ix_org_links: Vec<(String, String)> = sqlx::query_as(
        "SELECT i.external_id, o.external_id
         FROM network_ixps i
         JOIN network_operators o ON o.id = i.operator_id
         WHERE i.source_key = $1 AND i.active AND o.source_key = $1 AND o.active
           AND o.external_id LIKE 'org:%'",
    )
    .bind(SOURCE)
    .fetch_all(&mut *tx)
    .await?;
    let existing_netfac_links: Vec<(String, String)> = sqlx::query_as(
        "SELECT f.external_id, o.external_id
         FROM network_facility_operators fo
         JOIN network_facilities f ON f.id = fo.facility_id
         JOIN network_operators o ON o.id = fo.operator_id
         WHERE fo.source_key = $1 AND fo.active AND fo.role = 'NETWORK'
           AND f.source_key = $1 AND f.active AND o.source_key = $1 AND o.active",
    )
    .bind(SOURCE)
    .fetch_all(&mut *tx)
    .await?;
    let existing_carrierfac_links: Vec<(String, String)> = sqlx::query_as(
        "SELECT f.external_id, o.external_id
         FROM network_facility_operators fo
         JOIN network_facilities f ON f.id = fo.facility_id
         JOIN network_operators o ON o.id = fo.operator_id
         WHERE fo.source_key = $1 AND fo.active AND fo.role = 'CARRIER'
           AND f.source_key = $1 AND f.active AND o.source_key = $1 AND o.active",
    )
    .bind(SOURCE)
    .fetch_all(&mut *tx)
    .await?;
    let existing_member_links: Vec<(String, String)> = sqlx::query_as(
        "SELECT i.external_id, o.external_id
         FROM network_ixp_members m
         JOIN network_ixps i ON i.id = m.ixp_id
         JOIN network_operators o ON o.id = m.operator_id
         WHERE m.source_key = $1 AND m.active AND i.source_key = $1 AND i.active
           AND o.source_key = $1 AND o.active",
    )
    .bind(SOURCE)
    .fetch_all(&mut *tx)
    .await?;

    let existing_org_names: HashMap<i64, (String, Option<String>)> = {
        let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
            "SELECT external_id, name, country_code FROM network_operators
             WHERE source_key = $1 AND active AND operator_type = 'OTHER'
               AND external_id LIKE 'org:%'",
        )
        .bind(SOURCE)
        .fetch_all(&mut *tx)
        .await?;
        rows.into_iter()
            .filter_map(|(external_id, name, country)| {
                Some((parse_id(&external_id, "org:")?, (name, country)))
            })
            .collect()
    };

    let selected_fac: HashSet<i64> = if is_changed("fac") {
        batch
            .fac
            .iter()
            .filter(|fac| fac.id > 0 && country_in_scope(fac.country.as_deref(), &scope).is_some())
            .map(|fac| fac.id)
            .collect()
    } else {
        existing_fac
    };
    let selected_ix: HashSet<i64> = if is_changed("ix") {
        batch
            .ix
            .iter()
            .filter(|ix| ix.id > 0 && country_in_scope(ix.country.as_deref(), &scope).is_some())
            .map(|ix| ix.id)
            .collect()
    } else {
        existing_ix
    };

    let mut referenced_nets = HashSet::new();
    if is_changed("netfac") {
        for row in &batch.netfac {
            if selected_fac.contains(&row.fac_id) {
                referenced_nets.insert(row.net_id);
            }
        }
    } else {
        for (fac_external, operator_external) in &existing_netfac_links {
            if let (Some(fac_id), Some(net_id)) = (
                parse_id(fac_external, "fac:"),
                parse_id(operator_external, "net:"),
            ) && selected_fac.contains(&fac_id)
            {
                referenced_nets.insert(net_id);
            }
        }
    }
    if is_changed("netixlan") {
        for row in &batch.netixlan {
            if selected_ix.contains(&row.ix_id) {
                referenced_nets.insert(row.net_id);
            }
        }
    } else {
        for (ix_external, operator_external) in &existing_member_links {
            if let (Some(ix_id), Some(net_id)) = (
                parse_id(ix_external, "ix:"),
                parse_id(operator_external, "net:"),
            ) && selected_ix.contains(&ix_id)
            {
                referenced_nets.insert(net_id);
            }
        }
    }
    let selected_net: HashSet<i64> = if is_changed("net") {
        let mut selected = referenced_nets;
        for net in &batch.net {
            if net.id > 0 && country_in_scope(net.country.as_deref(), &scope).is_some() {
                selected.insert(net.id);
            }
        }
        selected
    } else {
        existing_net
    };

    let mut org_refs = HashSet::new();
    if is_changed("fac") {
        for fac in &batch.fac {
            if selected_fac.contains(&fac.id)
                && let Some(org_id) = fac.org_id
            {
                org_refs.insert(org_id);
            }
        }
    } else {
        for (fac_external, org_external) in &existing_fac_org_links {
            if let (Some(fac_id), Some(org_id)) = (
                parse_id(fac_external, "fac:"),
                parse_id(org_external, "org:"),
            ) && selected_fac.contains(&fac_id)
            {
                org_refs.insert(org_id);
            }
        }
    }
    if is_changed("ix") {
        for ix in &batch.ix {
            if selected_ix.contains(&ix.id)
                && let Some(org_id) = ix.org_id
            {
                org_refs.insert(org_id);
            }
        }
    } else {
        for (ix_external, org_external) in &existing_ix_org_links {
            if let (Some(ix_id), Some(org_id)) =
                (parse_id(ix_external, "ix:"), parse_id(org_external, "org:"))
                && selected_ix.contains(&ix_id)
            {
                org_refs.insert(org_id);
            }
        }
    }
    if is_changed("net") {
        for net in &batch.net {
            if selected_net.contains(&net.id)
                && let Some(org_id) = net.org_id
            {
                org_refs.insert(org_id);
            }
        }
    }

    let mut selected_org: HashSet<i64> = if is_changed("org") {
        let mut selected = org_refs.clone();
        for org in &batch.org {
            if org.id > 0 && country_in_scope(org.country.as_deref(), &scope).is_some() {
                selected.insert(org.id);
            }
        }
        if !is_changed("fac") || !is_changed("ix") || !is_changed("net") || !is_changed("carrier") {
            selected.extend(existing_org.iter().copied());
        }
        selected
    } else {
        existing_org.clone()
    };

    let carrierfac_refs: HashSet<i64> = if is_changed("carrierfac") {
        batch
            .carrierfac
            .iter()
            .filter(|row| selected_fac.contains(&row.fac_id))
            .map(|row| row.carrier_id)
            .collect()
    } else {
        existing_carrierfac_links
            .iter()
            .filter_map(|(fac_external, operator_external)| {
                let fac_id = parse_id(fac_external, "fac:")?;
                if !selected_fac.contains(&fac_id) {
                    return None;
                }
                parse_id(operator_external, "carrier:")
            })
            .collect()
    };
    let mut selected_carrier: HashSet<i64> = if is_changed("carrier") {
        carrierfac_refs.clone()
    } else {
        existing_carrier.clone()
    };
    if is_changed("carrier") {
        loop {
            let mut next_carriers = carrierfac_refs.clone();
            for carrier in &batch.carrier {
                if carrier.id > 0
                    && let Some(org_id) = carrier.org_id
                    && selected_org.contains(&org_id)
                {
                    next_carriers.insert(carrier.id);
                }
            }
            let mut next_orgs = selected_org.clone();
            for carrier in &batch.carrier {
                if next_carriers.contains(&carrier.id)
                    && let Some(org_id) = carrier.org_id
                {
                    next_orgs.insert(org_id);
                }
            }
            if next_carriers == selected_carrier && next_orgs == selected_org {
                break;
            }
            selected_carrier = next_carriers;
            selected_org = next_orgs;
        }
    }

    // Operators: org:<id> OTHER, net:<id> NETWORK, carrier:<id> CARRIER.
    let mut operator_rows: Vec<OperatorRow> = Vec::new();
    if is_changed("org") {
        let mut org_names: HashMap<i64, (String, Option<String>)> = HashMap::new();
        for org in &batch.org {
            if org.id > 0
                && selected_org.contains(&org.id)
                && let Some(name) = nonempty(&org.name)
            {
                org_names.insert(
                    org.id,
                    (
                        name.to_string(),
                        country_in_scope(org.country.as_deref(), &scope),
                    ),
                );
            }
        }
        for fac in &batch.fac {
            if selected_fac.contains(&fac.id)
                && let Some(org_id) = fac.org_id
                && selected_org.contains(&org_id)
                && !org_names.contains_key(&org_id)
                && let Some(name) = fac.org_name.as_deref().and_then(nonempty)
            {
                org_names.insert(org_id, (name.to_string(), None));
            }
        }
        for ix in &batch.ix {
            if selected_ix.contains(&ix.id)
                && let Some(org_id) = ix.org_id
                && selected_org.contains(&org_id)
                && !org_names.contains_key(&org_id)
                && let Some((name, country)) = existing_org_names.get(&org_id)
            {
                org_names.insert(org_id, (name.clone(), country.clone()));
            }
        }
        for org_id in &selected_org {
            if selected_org.contains(org_id)
                && !org_names.contains_key(org_id)
                && let Some((name, country)) = existing_org_names.get(org_id)
            {
                org_names.insert(*org_id, (name.clone(), country.clone()));
            }
        }
        for (org_id, (name, country_code)) in org_names {
            operator_rows.push(OperatorRow {
                external_id: format!("org:{org_id}"),
                name,
                operator_type: "OTHER",
                asn: None,
                country_code,
                info_traffic: None,
                info_scope: None,
                info_types: Vec::new(),
                info_prefixes4: None,
                info_prefixes6: None,
            });
        }
    }
    if is_changed("net") {
        for net in &batch.net {
            if !selected_net.contains(&net.id) || net.id <= 0 {
                continue;
            }
            let Some(name) = nonempty(&net.name) else {
                continue;
            };
            operator_rows.push(OperatorRow {
                external_id: format!("net:{}", net.id),
                name: name.to_string(),
                operator_type: "NETWORK",
                asn: allowed_asn(net.asn),
                country_code: country_in_scope(net.country.as_deref(), &scope),
                info_traffic: allowed_text(net.info_traffic.as_deref(), &INFO_TRAFFIC_ALLOWLIST),
                info_scope: allowed_text(net.info_scope.as_deref(), &INFO_SCOPE_ALLOWLIST),
                info_types: allowed_info_types(&net.info_types),
                info_prefixes4: net.info_prefixes4.filter(|value| *value >= 0),
                info_prefixes6: net.info_prefixes6.filter(|value| *value >= 0),
            });
        }
    }
    if is_changed("carrier") {
        for carrier in &batch.carrier {
            if !selected_carrier.contains(&carrier.id) || carrier.id <= 0 {
                continue;
            }
            let Some(name) = nonempty(&carrier.name) else {
                continue;
            };
            operator_rows.push(OperatorRow {
                external_id: format!("carrier:{}", carrier.id),
                name: name.to_string(),
                operator_type: "CARRIER",
                asn: None,
                country_code: None,
                info_traffic: None,
                info_scope: None,
                info_types: Vec::new(),
                info_prefixes4: None,
                info_prefixes6: None,
            });
        }
    }
    let org_written = operator_rows
        .iter()
        .filter(|row| row.operator_type == "OTHER")
        .count() as i64;
    let net_written = operator_rows
        .iter()
        .filter(|row| row.operator_type == "NETWORK")
        .count() as i64;
    let carrier_written = operator_rows
        .iter()
        .filter(|row| row.operator_type == "CARRIER")
        .count() as i64;
    if !operator_rows.is_empty() {
        upsert_operators(&mut tx, &operator_rows, now).await?;
    }
    if is_changed("org") {
        sqlx::query(
            "UPDATE network_operators SET active = false
             WHERE source_key = $1 AND active AND fetched_at < $2
               AND external_id LIKE 'org:%'",
        )
        .bind(SOURCE)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }
    if is_changed("net") {
        sqlx::query(
            "UPDATE network_operators SET active = false
             WHERE source_key = $1 AND active AND fetched_at < $2
               AND external_id LIKE 'net:%'",
        )
        .bind(SOURCE)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }
    if is_changed("carrier") {
        sqlx::query(
            "UPDATE network_operators SET active = false
             WHERE source_key = $1 AND active AND fetched_at < $2
               AND external_id LIKE 'carrier:%'",
        )
        .bind(SOURCE)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }

    let operator_map: HashMap<String, i64> = {
        let rows: Vec<(String, i64)> =
            sqlx::query_as("SELECT external_id, id FROM network_operators WHERE source_key = $1")
                .bind(SOURCE)
                .fetch_all(&mut *tx)
                .await?;
        rows.into_iter().collect()
    };

    let mut fac_written = 0_i64;
    if is_changed("fac") {
        for fac in &batch.fac {
            if !selected_fac.contains(&fac.id) || fac.id <= 0 {
                continue;
            }
            let Some(name) = nonempty(&fac.name) else {
                continue;
            };
            let Some(country) = country_in_scope(fac.country.as_deref(), &scope) else {
                continue;
            };
            let point = valid_point(fac.latitude, fac.longitude);
            let city = fac
                .city
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let city_id = match_city(&mut tx, &country, city, point).await?;
            let operator_id = fac
                .org_id
                .and_then(|org_id| operator_map.get(&format!("org:{org_id}")).copied());
            let precision = if point.is_some() {
                "EXACT_PUBLIC"
            } else {
                "UNKNOWN"
            };
            sqlx::query(
                "INSERT INTO network_facilities
                     (source_key, external_id, name, operator_id, city_id, city_name,
                      country_code, facility_type, location, location_precision,
                      status, net_count, ix_count, carrier_count, fetched_at, active)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, 'COLOCATION',
                         CASE WHEN $8::float8 IS NULL OR $9::float8 IS NULL
                              THEN NULL::geography
                              ELSE ST_SetSRID(ST_MakePoint($8::float8, $9::float8), 4326)::geography
                         END,
                         $10, $11, $12, $13, $14, $15, true)
                 ON CONFLICT (source_key, external_id) DO UPDATE SET
                     name = EXCLUDED.name,
                     operator_id = EXCLUDED.operator_id,
                     city_id = EXCLUDED.city_id,
                     city_name = EXCLUDED.city_name,
                     country_code = EXCLUDED.country_code,
                     facility_type = EXCLUDED.facility_type,
                     location = EXCLUDED.location,
                     location_precision = EXCLUDED.location_precision,
                     status = EXCLUDED.status,
                     net_count = EXCLUDED.net_count,
                     ix_count = EXCLUDED.ix_count,
                     carrier_count = EXCLUDED.carrier_count,
                     fetched_at = EXCLUDED.fetched_at,
                     active = true",
            )
            .bind(SOURCE)
            .bind(format!("fac:{}", fac.id))
            .bind(name)
            .bind(operator_id)
            .bind(city_id)
            .bind(city)
            .bind(&country)
            .bind(point.map(|(longitude, _)| longitude))
            .bind(point.map(|(_, latitude)| latitude))
            .bind(precision)
            .bind(map_status(&fac.status))
            .bind(nonnegative_i32(fac.net_count))
            .bind(nonnegative_i32(fac.ix_count))
            .bind(filter_carriers(fac.carrier_count))
            .bind(now)
            .execute(&mut *tx)
            .await?;
            fac_written += 1;
        }
        sqlx::query(
            "UPDATE network_facilities SET active = false
             WHERE source_key = $1 AND active AND fetched_at < $2",
        )
        .bind(SOURCE)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }

    let facility_map: HashMap<String, i64> = {
        let rows: Vec<(String, i64)> =
            sqlx::query_as("SELECT external_id, id FROM network_facilities WHERE source_key = $1")
                .bind(SOURCE)
                .fetch_all(&mut *tx)
                .await?;
        rows.into_iter().collect()
    };

    let mut ix_written = 0_i64;
    if is_changed("ix") {
        for ix in &batch.ix {
            if !selected_ix.contains(&ix.id) || ix.id <= 0 {
                continue;
            }
            let Some(name) = nonempty(&ix.name) else {
                continue;
            };
            let Some(country) = country_in_scope(ix.country.as_deref(), &scope) else {
                continue;
            };
            let city = ix
                .city
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let city_id = match_city(&mut tx, &country, city, None).await?;
            let operator_id = ix
                .org_id
                .and_then(|org_id| operator_map.get(&format!("org:{org_id}")).copied());
            let precision = if city_id.is_some() { "CITY" } else { "UNKNOWN" };
            sqlx::query(
                "INSERT INTO network_ixps
                     (source_key, external_id, name, operator_id, city_id, city_name,
                      country_code, location, location_precision, status,
                      net_count, fac_count, fetched_at, active)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, NULL::geography, $8, $9,
                         $10, $11, $12, true)
                 ON CONFLICT (source_key, external_id) DO UPDATE SET
                     name = EXCLUDED.name,
                     operator_id = EXCLUDED.operator_id,
                     city_id = EXCLUDED.city_id,
                     city_name = EXCLUDED.city_name,
                     country_code = EXCLUDED.country_code,
                     location = NULL::geography,
                     location_precision = EXCLUDED.location_precision,
                     status = EXCLUDED.status,
                     net_count = EXCLUDED.net_count,
                     fac_count = EXCLUDED.fac_count,
                     fetched_at = EXCLUDED.fetched_at,
                     active = true",
            )
            .bind(SOURCE)
            .bind(format!("ix:{}", ix.id))
            .bind(name)
            .bind(operator_id)
            .bind(city_id)
            .bind(city)
            .bind(&country)
            .bind(precision)
            .bind(map_status(&ix.status))
            .bind(nonnegative_i32(ix.net_count))
            .bind(nonnegative_i32(ix.fac_count))
            .bind(now)
            .execute(&mut *tx)
            .await?;
            ix_written += 1;
        }
        sqlx::query(
            "UPDATE network_ixps SET active = false
             WHERE source_key = $1 AND active AND fetched_at < $2",
        )
        .bind(SOURCE)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }

    let ixp_map: HashMap<String, (i64, Option<i64>)> = {
        let rows: Vec<(String, i64, Option<i64>)> = sqlx::query_as(
            "SELECT external_id, id, operator_id FROM network_ixps WHERE source_key = $1",
        )
        .bind(SOURCE)
        .fetch_all(&mut *tx)
        .await?;
        rows.into_iter()
            .map(|(external_id, id, operator_id)| (external_id, (id, operator_id)))
            .collect()
    };

    let mut netfac_written = 0_i64;
    if is_changed("netfac") {
        for row in &batch.netfac {
            if !status_ok(&row.status)
                || !selected_fac.contains(&row.fac_id)
                || !selected_net.contains(&row.net_id)
            {
                continue;
            }
            let Some(&facility_id) = facility_map.get(&format!("fac:{}", row.fac_id)) else {
                continue;
            };
            let Some(&operator_id) = operator_map.get(&format!("net:{}", row.net_id)) else {
                continue;
            };
            upsert_presence(&mut tx, facility_id, operator_id, "NETWORK", now).await?;
            netfac_written += 1;
        }
        sqlx::query(
            "UPDATE network_facility_operators SET active = false
             WHERE source_key = $1 AND active AND fetched_at < $2 AND role = 'NETWORK'",
        )
        .bind(SOURCE)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }

    let mut carrierfac_written = 0_i64;
    if is_changed("carrierfac") {
        for row in &batch.carrierfac {
            if !status_ok(&row.status)
                || !selected_fac.contains(&row.fac_id)
                || !selected_carrier.contains(&row.carrier_id)
            {
                continue;
            }
            let Some(&facility_id) = facility_map.get(&format!("fac:{}", row.fac_id)) else {
                continue;
            };
            let Some(&operator_id) = operator_map.get(&format!("carrier:{}", row.carrier_id))
            else {
                continue;
            };
            upsert_presence(&mut tx, facility_id, operator_id, "CARRIER", now).await?;
            carrierfac_written += 1;
        }
        sqlx::query(
            "UPDATE network_facility_operators SET active = false
             WHERE source_key = $1 AND active AND fetched_at < $2 AND role = 'CARRIER'",
        )
        .bind(SOURCE)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }

    let mut ixfac_rows = 0_i64;
    let mut ixp_facilities_written = 0_i64;
    if is_changed("ixfac") {
        for row in &batch.ixfac {
            if !status_ok(&row.status)
                || !selected_ix.contains(&row.ix_id)
                || !selected_fac.contains(&row.fac_id)
            {
                continue;
            }
            let Some(&facility_id) = facility_map.get(&format!("fac:{}", row.fac_id)) else {
                continue;
            };
            let Some(&(ixp_id, ix_operator_id)) = ixp_map.get(&format!("ix:{}", row.ix_id)) else {
                continue;
            };
            ixfac_rows += 1;
            if let Some(operator_id) = ix_operator_id
                && operator_map.values().any(|id| *id == operator_id)
            {
                upsert_presence(&mut tx, facility_id, operator_id, "IXP", now).await?;
            }
            upsert_ixp_facility(&mut tx, ixp_id, facility_id, now).await?;
            ixp_facilities_written += 1;
        }
        sqlx::query(
            "UPDATE network_facility_operators SET active = false
             WHERE source_key = $1 AND active AND fetched_at < $2 AND role = 'IXP'",
        )
        .bind(SOURCE)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE network_ixp_facilities SET active = false
             WHERE source_key = $1 AND active AND fetched_at < $2",
        )
        .bind(SOURCE)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }

    let mut netixlan_rows = 0_i64;
    let mut members_written = 0_i64;
    if is_changed("netixlan") {
        let mut aggregates: BTreeMap<(i64, i64), MemberAggregate> = BTreeMap::new();
        for row in &batch.netixlan {
            if !status_ok(&row.status)
                || !selected_ix.contains(&row.ix_id)
                || !selected_net.contains(&row.net_id)
            {
                continue;
            }
            netixlan_rows += 1;
            let aggregate = aggregates.entry((row.ix_id, row.net_id)).or_default();
            let speed = row.speed_mbps.unwrap_or(0).max(0);
            aggregate.port_count = aggregate.port_count.saturating_add(1);
            if row.operational == Some(true) {
                aggregate.operational_port_count =
                    aggregate.operational_port_count.saturating_add(1);
                aggregate.operational_speed_mbps =
                    aggregate.operational_speed_mbps.saturating_add(speed);
            }
            if row.is_rs_peer == Some(true) {
                aggregate.rs_peer_port_count = aggregate.rs_peer_port_count.saturating_add(1);
            }
            aggregate.declared_speed_mbps = aggregate.declared_speed_mbps.saturating_add(speed);
        }
        for ((ix_id, net_id), mut aggregate) in aggregates {
            let Some(&(ixp_id, _)) = ixp_map.get(&format!("ix:{ix_id}")) else {
                continue;
            };
            let Some(&operator_id) = operator_map.get(&format!("net:{net_id}")) else {
                continue;
            };
            aggregate.declared_speed_mbps = aggregate
                .declared_speed_mbps
                .max(aggregate.operational_speed_mbps);
            sqlx::query(
                "INSERT INTO network_ixp_members
                     (ixp_id, operator_id, source_key, port_count,
                      operational_port_count, rs_peer_port_count,
                      declared_speed_mbps, operational_speed_mbps, fetched_at, active)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, true)
                 ON CONFLICT (ixp_id, operator_id, source_key) DO UPDATE SET
                     port_count = EXCLUDED.port_count,
                     operational_port_count = EXCLUDED.operational_port_count,
                     rs_peer_port_count = EXCLUDED.rs_peer_port_count,
                     declared_speed_mbps = EXCLUDED.declared_speed_mbps,
                     operational_speed_mbps = EXCLUDED.operational_speed_mbps,
                     fetched_at = EXCLUDED.fetched_at,
                     active = true",
            )
            .bind(ixp_id)
            .bind(operator_id)
            .bind(SOURCE)
            .bind(aggregate.port_count)
            .bind(aggregate.operational_port_count)
            .bind(aggregate.rs_peer_port_count)
            .bind(aggregate.declared_speed_mbps)
            .bind(aggregate.operational_speed_mbps)
            .bind(now)
            .execute(&mut *tx)
            .await?;
            members_written += 1;
        }
        sqlx::query(
            "UPDATE network_ixp_members SET active = false
             WHERE source_key = $1 AND active AND fetched_at < $2",
        )
        .bind(SOURCE)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }

    let record_counts = json!({
        "fac": fac_written,
        "ix": ix_written,
        "org": org_written,
        "net": net_written,
        "carrier": carrier_written,
        "netfac": netfac_written,
        "netixlan": netixlan_rows,
        "carrierfac": carrierfac_written,
        "ixfac": ixfac_rows,
        "ixp_facilities": ixp_facilities_written,
        "ixp_member_aggregates": members_written,
    });
    let mut sorted_digests = batch.digests.clone();
    sorted_digests.sort_by(|left, right| left.0.cmp(&right.0));
    let mut digest_text = String::new();
    for (object, sha256) in &sorted_digests {
        digest_text.push_str(&format!("{object}:{sha256}\n"));
    }
    let file_sha256 = http_cache::sha256_hex(digest_text.as_bytes());
    let dataset_version = batch.generated.map(|generated| generated.to_string());
    sqlx::query(
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, dataset_version,
              file_sha256, record_counts, status, started_at, finished_at)
         VALUES ($1, 'FACILITIES', 'peeringdb-daily-snapshot', $2, $3, $4,
                 'SUCCEEDED', $5, $5)",
    )
    .bind(SOURCE)
    .bind(dataset_version)
    .bind(file_sha256)
    .bind(&record_counts)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO source_freshness
             (source_key, last_success_at, last_attempt_at, last_error, stale)
         SELECT key, $2, $2, NULL, false FROM source_catalog WHERE key = $1
         ON CONFLICT (source_key) DO UPDATE SET
             last_success_at = EXCLUDED.last_success_at,
             last_attempt_at = EXCLUDED.last_attempt_at,
             last_error = NULL,
             stale = false",
    )
    .bind(SOURCE)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    let seen = (batch.fac.len()
        + batch.ix.len()
        + batch.org.len()
        + batch.net.len()
        + batch.carrier.len()
        + batch.netfac.len()
        + batch.netixlan.len()
        + batch.carrierfac.len()
        + batch.ixfac.len()) as i64;
    let changed_count = fac_written
        + ix_written
        + org_written
        + net_written
        + carrier_written
        + netfac_written
        + netixlan_rows
        + carrierfac_written
        + ixfac_rows
        + ixp_facilities_written
        + members_written;

    Ok(RunStats {
        seen,
        changed: changed_count,
        skipped: false,
    })
}

// ---------------------------------------------------------------------------
// Run entry points
// ---------------------------------------------------------------------------

/// Applies a complete nine-object snapshot (all objects changed) in one
/// transaction. The source gate is checked before any write.
pub async fn run_peeringdb_with_batch(pool: &PgPool, batch: &SnapshotBatch) -> Result<RunStats> {
    if !source_gate_open(pool).await? {
        tracing::info!(source = SOURCE, "source gate blocked");
        return Ok(RunStats::default());
    }
    let changed: HashSet<String> = SNAPSHOT_OBJECTS
        .iter()
        .map(|object| object.to_string())
        .collect();
    sync_batch(pool, batch, Utc::now(), &changed).await
}

/// Offline snapshot-directory import (explicit fallback after `peeringdb-py`
/// mirror export). Reads `{object}-0.json` files only; never falls back to the
/// PeeringDB API.
pub async fn run_peeringdb_from_dir(pool: &PgPool, snapshot_dir: &Path) -> Result<RunStats> {
    if !source_gate_open(pool).await? {
        tracing::info!(source = SOURCE, "source gate blocked");
        return Ok(RunStats::default());
    }
    let read = |object: &str| -> Result<Vec<u8>> {
        let path = snapshot_dir.join(format!("{object}-0.json"));
        std::fs::read(&path)
            .with_context(|| format!("PeeringDB snapshot file {path:?} could not be read"))
    };
    let parts = SnapshotParts {
        fac: read("fac")?,
        ix: read("ix")?,
        org: read("org")?,
        net: read("net")?,
        carrier: read("carrier")?,
        netfac: read("netfac")?,
        netixlan: read("netixlan")?,
        carrierfac: read("carrierfac")?,
        ixfac: read("ixfac")?,
    };
    let batch = parse_snapshot_batch(&parts)?;
    run_peeringdb_with_batch(pool, &batch).await
}

/// Fetches all nine official daily snapshot objects with conditional caching,
/// one run-level budget reservation, and the explicit per-run request cap.
/// Any object failure aborts atomically before any domain write, soft delete,
/// or validator advance for uncommitted objects.
pub async fn run_peeringdb(
    pool: &PgPool,
    client: &reqwest::Client,
    base_url: &str,
) -> Result<RunStats> {
    if !source_gate_open(pool).await? {
        tracing::info!(source = SOURCE, "source gate blocked");
        return Ok(RunStats::default());
    }
    let now = Utc::now();
    if !http_cache::reserve_run_budget(pool, SOURCE, now).await? {
        tracing::info!("PeeringDB budget exhausted; skipping fetch");
        return Ok(RunStats::default());
    }
    let cap = http_cache::RequestCap::new(MAX_REQUESTS_PER_RUN);
    let mut batch = SnapshotBatch::default();
    let mut changed_objects: HashSet<String> = HashSet::new();
    let mut cache_writes: Vec<CacheWrite> = Vec::new();
    let mut last_parsed_object: Option<String> = None;

    for object in SNAPSHOT_OBJECTS {
        let fetched = fetch_object(pool, client, base_url, object, now, &cap).await?;
        match fetched {
            FetchResult::NotModified { key } => {
                cache_writes.push(CacheWrite::NotModified { key });
            }
            FetchResult::Unchanged {
                key,
                etag,
                last_modified,
                sha256,
            } => {
                cache_writes.push(CacheWrite::Success {
                    key,
                    etag,
                    last_modified,
                    sha256,
                });
            }
            FetchResult::Changed {
                key,
                etag,
                last_modified,
                sha256,
                body,
            } => {
                let generated = match object {
                    "fac" => {
                        let (data, generated) =
                            parse_or_record::<PeeringDbFacility>(pool, object, &key, now, &body)
                                .await?;
                        batch.fac = data;
                        generated
                    }
                    "ix" => {
                        let (data, generated) =
                            parse_or_record::<PeeringDbIxp>(pool, object, &key, now, &body).await?;
                        batch.ix = data;
                        generated
                    }
                    "org" => {
                        let (data, generated) =
                            parse_or_record::<PeeringDbOrg>(pool, object, &key, now, &body).await?;
                        batch.org = data;
                        generated
                    }
                    "net" => {
                        let (data, generated) =
                            parse_or_record::<PeeringDbNet>(pool, object, &key, now, &body).await?;
                        batch.net = data;
                        generated
                    }
                    "carrier" => {
                        let (data, generated) =
                            parse_or_record::<PeeringDbCarrier>(pool, object, &key, now, &body)
                                .await?;
                        batch.carrier = data;
                        generated
                    }
                    "netfac" => {
                        let (data, generated) =
                            parse_or_record::<PeeringDbNetFac>(pool, object, &key, now, &body)
                                .await?;
                        batch.netfac = data;
                        generated
                    }
                    "netixlan" => {
                        let (data, generated) =
                            parse_or_record::<PeeringDbNetIxLan>(pool, object, &key, now, &body)
                                .await?;
                        batch.netixlan = data;
                        generated
                    }
                    "carrierfac" => {
                        let (data, generated) =
                            parse_or_record::<PeeringDbCarrierFac>(pool, object, &key, now, &body)
                                .await?;
                        batch.carrierfac = data;
                        generated
                    }
                    "ixfac" => {
                        let (data, generated) =
                            parse_or_record::<PeeringDbIxFac>(pool, object, &key, now, &body)
                                .await?;
                        batch.ixfac = data;
                        generated
                    }
                    _ => return Err(anyhow::anyhow!("unknown PeeringDB snapshot object")),
                };
                if batch.generated.is_none() {
                    batch.generated = generated;
                }
                batch.digests.push((object.to_string(), sha256.clone()));
                changed_objects.insert(object.to_string());
                last_parsed_object = Some(object.to_string());
                cache_writes.push(CacheWrite::Success {
                    key,
                    etag,
                    last_modified,
                    sha256,
                });
            }
        }
    }

    if changed_objects.is_empty() {
        apply_cache_writes(pool, &cache_writes, now).await?;
        return Ok(RunStats::default());
    }

    let stats = match sync_batch(pool, &batch, now, &changed_objects).await {
        Ok(stats) => stats,
        Err(error) => {
            let failing_object = SNAPSHOT_OBJECTS
                .iter()
                .copied()
                .find(|object| changed_objects.contains(*object))
                .or(last_parsed_object.as_deref())
                .unwrap_or("fac");
            let key = object_request_key(failing_object);
            let message = format!(
                "PeeringDB {failing_object} snapshot sync failed: {}",
                http_cache::without_url_message(&error)
            );
            record_cache_error_awaited(
                pool,
                &key,
                now,
                http_cache::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            return Err(error);
        }
    };
    apply_cache_writes(pool, &cache_writes, now).await?;
    tracing::info!(
        seen = stats.seen,
        changed = stats.changed,
        "PeeringDB daily snapshot processed"
    );
    Ok(stats)
}

async fn parse_or_record<T: DeserializeOwned>(
    pool: &PgPool,
    object: &str,
    key: &str,
    now: DateTime<Utc>,
    body: &[u8],
) -> Result<(Vec<T>, Option<i64>)> {
    match parse_snapshot::<T>(object, body) {
        Ok(parsed) => Ok(parsed),
        Err(error) => {
            let message = format!(
                "PeeringDB {object} snapshot rejected: {}",
                http_cache::without_url_message(&error)
            );
            record_cache_error_awaited(
                pool,
                key,
                now,
                http_cache::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            Err(anyhow::anyhow!(message))
        }
    }
}

/// Worker entry point. Uses `PEERINGDB_SNAPSHOT_DIR` as the explicit offline
/// snapshot directory when set, otherwise fetches the official snapshot host.
/// There is no automatic fallback to the PeeringDB API on failure.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    if !source_gate_open(pool).await? {
        tracing::info!(source = SOURCE, "source gate blocked");
        return Ok(Some(RunStats::default()));
    }
    if !policy.enabled {
        bail!("source PEERINGDB is disabled");
    }
    if policy.license_status != "approved" {
        bail!(
            "source PEERINGDB is not approved (licence status {})",
            policy.license_status
        );
    }
    if let Ok(directory) = std::env::var("PEERINGDB_SNAPSHOT_DIR") {
        let directory = directory.trim();
        if !directory.is_empty() {
            return run_peeringdb_from_dir(pool, Path::new(directory))
                .await
                .map(Some);
        }
    }
    let base_url = policy
        .bulk_source_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(SNAPSHOT_BASE);
    let client = build_client()?;
    run_peeringdb(pool, &client, base_url).await.map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts() -> SnapshotParts {
        SnapshotParts {
            fac: include_bytes!("../../tests/fixtures/peeringdb/fac-0.json").to_vec(),
            ix: include_bytes!("../../tests/fixtures/peeringdb/ix-0.json").to_vec(),
            org: include_bytes!("../../tests/fixtures/peeringdb/org-0.json").to_vec(),
            net: include_bytes!("../../tests/fixtures/peeringdb/net-0.json").to_vec(),
            carrier: include_bytes!("../../tests/fixtures/peeringdb/carrier-0.json").to_vec(),
            netfac: include_bytes!("../../tests/fixtures/peeringdb/netfac-0.json").to_vec(),
            netixlan: include_bytes!("../../tests/fixtures/peeringdb/netixlan-0.json").to_vec(),
            carrierfac: include_bytes!("../../tests/fixtures/peeringdb/carrierfac-0.json").to_vec(),
            ixfac: include_bytes!("../../tests/fixtures/peeringdb/ixfac-0.json").to_vec(),
        }
    }

    #[test]
    fn constants_match_the_wave6_contract() {
        assert_eq!(SOURCE, "PEERINGDB");
        assert_eq!(WORKER, "c13-peeringdb");
        assert_eq!(SNAPSHOT_BASE, "https://public.peeringdb.com");
        assert_eq!(USER_AGENT_VALUE, "rf-platform-peeringdb/0.2");
        assert_eq!(
            LICENSE,
            "PeeringDB Acceptable Use Policy (Internet research and analysis, non-commercial)"
        );
        assert_eq!(ATTRIBUTION, "PeeringDB");
        assert_eq!(
            SNAPSHOT_OBJECTS,
            [
                "fac",
                "ix",
                "org",
                "net",
                "carrier",
                "netfac",
                "netixlan",
                "carrierfac",
                "ixfac"
            ]
        );
        assert_eq!(REQUEST_TIMEOUT, Duration::from_secs(60));
        assert_eq!(MAX_BODY_BYTES, 64 * 1024 * 1024);
        assert_eq!(MAX_CONSECUTIVE_FAILURES, 2);
        assert_eq!(MAX_REQUESTS_PER_RUN, 27);
    }

    #[test]
    fn fixtures_parse_all_nine_objects_and_ignore_forbidden_fields() {
        let parts = parts();
        let batch = parse_snapshot_batch(&parts).unwrap();
        assert_eq!(batch.generated, Some(1_766_000_000));
        assert_eq!(batch.digests.len(), 9);
        assert!(batch.digests.iter().all(|(_, hash)| hash.len() == 64));
        assert_eq!(batch.fac.len(), 5);
        assert_eq!(batch.ix.len(), 3);
        assert_eq!(batch.org.len(), 4);
        assert_eq!(batch.net.len(), 3);
        assert_eq!(batch.carrier.len(), 2);
        assert_eq!(batch.netfac.len(), 4);
        assert_eq!(batch.netixlan.len(), 4);
        assert_eq!(batch.carrierfac.len(), 2);
        assert_eq!(batch.ixfac.len(), 3);

        let net100 = batch.net.iter().find(|net| net.id == 100).unwrap();
        assert_eq!(net100.asn, Some(64500));
        assert_eq!(net100.org_id, Some(1));
        assert_eq!(net100.info_traffic.as_deref(), Some("1-5Gbps"));
        assert_eq!(net100.info_scope.as_deref(), Some("Europe"));
        assert_eq!(net100.info_types, ["NSP", "Content", "BogusType"]);
        assert_eq!(net100.info_prefixes4, Some(100));
        assert_eq!(net100.info_prefixes6, Some(20));
        assert_eq!(net100.info_ratio.as_deref(), Some("Balanced"));

        let netixlan = batch
            .netixlan
            .iter()
            .find(|row| row.ixlan_id == Some(500))
            .unwrap();
        assert_eq!(netixlan.speed_mbps, Some(100000));
        assert_eq!(netixlan.operational, Some(true));
        assert_eq!(netixlan.is_rs_peer, Some(true));
        let pending = batch
            .netixlan
            .iter()
            .find(|row| row.status == "pending")
            .unwrap();
        assert_eq!(pending.speed_mbps, Some(999999));

        let debug = format!("{batch:?}");
        for forbidden in [
            "secret@example.test",
            "+48000",
            "21715 Filigree Ct",
            "192.0.2.10",
            "2001:db8::10",
            "raw-secret",
            "private notes",
        ] {
            assert!(!debug.contains(forbidden), "fixture leaked {forbidden:?}");
        }
    }

    #[test]
    fn bad_json_and_missing_id_are_rejected() {
        let error = parse_snapshot::<PeeringDbFacility>("fac", b"not json").unwrap_err();
        assert!(format!("{error:#}").to_lowercase().contains("json"));
        let missing_id = br#"{"data":[{"name":"No Id","status":"ok"}],"meta":{"generated":1}}"#;
        let error = parse_snapshot::<PeeringDbFacility>("fac", missing_id).unwrap_err();
        assert!(format!("{error:#}").contains("id"), "unexpected: {error:#}");
        let missing_data = br#"{"meta":{"generated":1}}"#;
        assert!(parse_snapshot::<PeeringDbFacility>("fac", missing_data).is_err());
    }

    #[test]
    fn snapshot_meta_accepts_numeric_or_string_generated() {
        let numeric = br#"{"data":[],"meta":{"generated":1766000000}}"#;
        assert_eq!(
            parse_snapshot::<PeeringDbOrg>("org", numeric).unwrap().1,
            Some(1_766_000_000)
        );
        let string = br#"{"data":[],"meta":{"generated":"1766000000"}}"#;
        assert_eq!(
            parse_snapshot::<PeeringDbOrg>("org", string).unwrap().1,
            Some(1_766_000_000)
        );
        let absent = br#"{"data":[]}"#;
        assert_eq!(
            parse_snapshot::<PeeringDbOrg>("org", absent).unwrap().1,
            None
        );
    }

    #[test]
    fn allowlist_helpers_filter_unknown_values() {
        assert_eq!(
            allowed_text(Some(" Europe "), &INFO_SCOPE_ALLOWLIST).as_deref(),
            Some("Europe")
        );
        assert_eq!(allowed_text(Some("Mars"), &INFO_SCOPE_ALLOWLIST), None);
        assert_eq!(allowed_asn(Some(0)), None);
        assert_eq!(allowed_asn(Some(4_294_967_296)), None);
        assert_eq!(allowed_asn(Some(64500)), Some(64500));
        assert_eq!(
            allowed_info_types(&[
                "NSP".to_string(),
                "Bogus".to_string(),
                "NSP".to_string(),
                "Content".to_string()
            ]),
            vec!["NSP".to_string(), "Content".to_string()]
        );
    }
}
