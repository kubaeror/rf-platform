//! EMODnet Human Activities submarine cable WFS importer (Wave 7).
//!
//! Six national cable layers are fetched from the key-free
//! `ows.emodnet-humanactivities.eu` WFS (`count=100`, `startIndex` pagination)
//! with one run-level budget reservation and an explicit per-run request cap.
//! Every layer/page has a stable redacted cache key
//! `emodnet_ha_cables:{layer}:page:{start_index}`, conditional GET validators,
//! content-hash skipping, and per-request error records.
//!
//! Only allowlisted factual properties are read (`id`, `pipe_dtino`,
//! `inspireid`, `name`, `pipe_name`, `desc_`, `operator`, `status`, `fluid`,
//! `start_date`, `end_date`, `year`); contacts, people, free-text notes, and
//! raw feature payloads are ignored. Source attribution is CC BY 4.0 with the
//! originator listed per layer.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use reqwest::header::{ACCEPT, HeaderMap, RETRY_AFTER, USER_AGENT};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, Transaction};

use crate::heartbeat::RunStats;
use crate::network_geo::{line_length_km, validate_coordinates};
use crate::run::SourcePolicy;
use crate::sources::http_cache;

pub const SOURCE: &str = "EMODNET_HA";
pub const WORKER: &str = "emodnet-ha-cables";
pub const DEFAULT_ENDPOINT: &str = "https://ows.emodnet-humanactivities.eu/wfs";
pub const USER_AGENT_VALUE: &str = "rf-platform-emodnet-cables/0.1";
pub const LICENSE: &str = "CC BY 4.0 (EMODnet Human Activities)";
pub const ATTRIBUTION: &str = "This data was downloaded from the EMODnet Portal (https://emodnet.ec.europa.eu/en/). Data originator per layer (EMODnet Human Activities).";
pub const MAX_BODY_BYTES: u64 = 32 * 1024 * 1024;
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

/// Explicit per-run request cap: 6 layers x 20 pages x 3 attempts.
pub const MAX_REQUESTS_PER_RUN: usize = 360;
const MAX_PAGES_PER_LAYER: usize = 20;
const MAX_ATTEMPTS: u32 = 3;
const PAGE_SIZE: usize = 100;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const BACKOFF_BASE: Duration = Duration::from_secs(1);
const BACKOFF_MAX: Duration = Duration::from_secs(30);
const MAX_RETRY_AFTER_SLEEP: Duration = Duration::from_secs(5);
const CITY_SNAP_METERS: f64 = 15_000.0;
const CONFIDENCE: &str = "MEDIUM";
const DATASET_NAME: &str = "emodnet-ha-cables";

const PROPERTY_ALLOWLIST: [&str; 12] = [
    "id",
    "pipe_dtino",
    "inspireid",
    "name",
    "pipe_name",
    "desc_",
    "operator",
    "status",
    "fluid",
    "start_date",
    "end_date",
    "year",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CableLayer {
    pub layer: &'static str,
    pub originator: &'static str,
}

pub const CABLE_LAYERS: [CableLayer; 6] = [
    CableLayer {
        layer: "bshcontiscables",
        originator: "DE BSH-CONTIS",
    },
    CableLayer {
        layer: "cicacables",
        originator: "ES CICA",
    },
    CableLayer {
        layer: "shomcables",
        originator: "FR SHOM",
    },
    CableLayer {
        layer: "sigcables",
        originator: "FR SIGCables",
    },
    CableLayer {
        layer: "maltacables",
        originator: "MT IOI-MOC",
    },
    CableLayer {
        layer: "ukfibrecables",
        originator: "UK OGA",
    },
];

#[derive(Debug, Clone, PartialEq)]
pub struct EmodnetCableRoute {
    pub external_id: String,
    pub name: String,
    pub status: String,
    pub owners: Vec<String>,
    pub length_km: f64,
    pub segments: Vec<Vec<(f64, f64)>>,
}

/// Parser metadata that the public route shape intentionally does not expose.
/// It is keyed by the deterministic external ID and consumed by the writer to
/// populate `network_routes.rfs_year` when the upstream `year` is in range.
fn route_year_metadata() -> &'static Mutex<HashMap<String, i16>> {
    static METADATA: OnceLock<Mutex<HashMap<String, i16>>> = OnceLock::new();
    METADATA.get_or_init(|| Mutex::new(HashMap::new()))
}

fn remember_route_year(external_id: &str, year: Option<i16>) {
    let mut metadata = route_year_metadata()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match year {
        Some(year) => {
            metadata.insert(external_id.to_string(), year);
        }
        None => {
            metadata.remove(external_id);
        }
    }
}

fn route_year_for(external_id: &str) -> Option<i16> {
    route_year_metadata()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(external_id)
        .copied()
        .filter(|year| (1950..=2100).contains(year))
}

pub fn cache_request_key(layer: &str, start_index: usize) -> String {
    http_cache::redacted_key(
        "emodnet_ha_cables",
        &[layer, "page", &start_index.to_string()],
    )
}

/// Builds one WFS 2.0 GetFeature URL for a cable layer page.
pub fn layer_url(endpoint: &str, layer: &str, start_index: usize) -> Result<String> {
    let mut url = reqwest::Url::parse(endpoint)
        .with_context(|| format!("invalid EMODnet WFS endpoint {endpoint:?}"))?;
    url.query_pairs_mut()
        .append_pair("service", "WFS")
        .append_pair("version", "2.0.0")
        .append_pair("request", "GetFeature")
        .append_pair("typeNames", &format!("emodnet:{layer}"))
        .append_pair("count", &PAGE_SIZE.to_string())
        .append_pair("srsName", "EPSG:4326")
        .append_pair("outputFormat", "application/json")
        .append_pair("startIndex", &start_index.to_string());
    Ok(url.into())
}

fn valid_lon_lat(lon: f64, lat: f64) -> bool {
    lon.is_finite()
        && lat.is_finite()
        && (-180.0..=180.0).contains(&lon)
        && (-90.0..=90.0).contains(&lat)
}

fn allowed_property<'a>(properties: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    if !PROPERTY_ALLOWLIST.contains(&key) {
        return None;
    }
    properties.get(key)
}

fn value_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn property_text(properties: &Map<String, Value>, key: &str) -> Option<String> {
    allowed_property(properties, key).and_then(value_text)
}

fn feature_id_value(feature: &Value) -> Option<String> {
    feature.get("id").and_then(value_text)
}

fn map_status(status: Option<&str>) -> &'static str {
    match status.map(str::trim) {
        Some("ACTIVE" | "active" | "in use" | "in_service") => "ACTIVE",
        Some("PLANNED" | "planned" | "proposed") => "PLANNED",
        Some("UNDER_CONSTRUCTION" | "under construction" | "construction") => "UNDER_CONSTRUCTION",
        Some("DECOMMISSIONED" | "decommissioned" | "disused" | "abandoned") => "DECOMMISSIONED",
        _ => "UNKNOWN",
    }
}

fn parse_year(properties: &Map<String, Value>) -> Option<i16> {
    let value = allowed_property(properties, "year")?;
    let parsed = match value {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    }?;
    (1950..=2100)
        .contains(&parsed)
        .then(|| i16::try_from(parsed).ok())
        .flatten()
}

fn sanitize_owner_entries(raw: Option<String>) -> Vec<String> {
    let mut owners = Vec::new();
    let mut seen = HashSet::new();
    let Some(raw) = raw else {
        return owners;
    };
    for part in raw.split(';') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let char_count = trimmed.chars().count();
        if !(1..=200).contains(&char_count)
            || trimmed.contains('@')
            || trimmed.starts_with('+')
            || trimmed.chars().any(char::is_control)
        {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            owners.push(trimmed.to_string());
            if owners.len() == 20 {
                break;
            }
        }
    }
    owners
}

fn normalize_owner_vec(values: &[String]) -> Vec<String> {
    let mut owners = Vec::new();
    let mut seen = HashSet::new();
    for raw in values {
        for part in raw.split(';') {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            let char_count = trimmed.chars().count();
            if !(1..=200).contains(&char_count)
                || trimmed.contains('@')
                || trimmed.starts_with('+')
                || trimmed.chars().any(char::is_control)
            {
                continue;
            }
            if seen.insert(trimmed.to_string()) {
                owners.push(trimmed.to_string());
                if owners.len() == 20 {
                    return owners;
                }
            }
        }
    }
    owners
}

fn parse_line(value: &Value) -> Option<Vec<(f64, f64)>> {
    let array = value.as_array()?;
    if array.len() < 2 {
        return None;
    }
    let mut points = Vec::with_capacity(array.len());
    for item in array {
        let position = item.as_array()?;
        if position.len() < 2 {
            return None;
        }
        let lon = position[0].as_f64()?;
        let lat = position[1].as_f64()?;
        if !valid_lon_lat(lon, lat) {
            return None;
        }
        points.push((lon, lat));
    }
    Some(points)
}

fn parse_geometry(geometry: Option<&Value>) -> Option<Vec<Vec<(f64, f64)>>> {
    let object = geometry?.as_object()?;
    let kind = object.get("type")?.as_str()?;
    let coordinates = object.get("coordinates")?;
    let lines = match kind {
        "LineString" => vec![parse_line(coordinates)?],
        "MultiLineString" => {
            let array = coordinates.as_array()?;
            if array.is_empty() {
                return None;
            }
            array.iter().map(parse_line).collect::<Option<Vec<_>>>()?
        }
        _ => return None,
    };
    (!lines.is_empty()).then_some(lines)
}

pub fn parse_layer(layer: &str, body: &serde_json::Value) -> Result<Vec<EmodnetCableRoute>> {
    let object = body
        .as_object()
        .context("EMODnet WFS layer must be a JSON object")?;
    if let Some(kind) = object.get("type").and_then(Value::as_str)
        && kind != "FeatureCollection"
    {
        bail!("EMODnet WFS layer type {kind:?} is not a FeatureCollection");
    }
    let features = object
        .get("features")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("EMODnet WFS layer is missing a features array"))?;

    let mut routes = Vec::new();
    let mut seen = HashSet::new();
    for feature in features {
        let Some(feature_object) = feature.as_object() else {
            continue;
        };
        let properties = feature_object.get("properties").and_then(Value::as_object);
        let Some(properties) = properties else {
            continue;
        };
        let id = property_text(properties, "id")
            .or_else(|| property_text(properties, "inspireid"))
            .or_else(|| property_text(properties, "pipe_dtino"))
            .or_else(|| feature_id_value(feature));
        let Some(id) = id else {
            continue;
        };
        let Some(segments) = parse_geometry(feature_object.get("geometry")) else {
            continue;
        };
        let external_id = format!("emodnet:{layer}:{id}");
        if !seen.insert(external_id.clone()) {
            continue;
        }
        let name = property_text(properties, "pipe_name")
            .or_else(|| property_text(properties, "name"))
            .or_else(|| property_text(properties, "desc_"))
            .unwrap_or_else(|| format!("EMODnet {layer} {id}"));
        let status = map_status(
            allowed_property(properties, "status")
                .and_then(value_text)
                .as_deref(),
        )
        .to_string();
        let owners = sanitize_owner_entries(property_text(properties, "operator"));
        let length_km = segments
            .iter()
            .map(|line| line_length_km(line))
            .sum::<f64>();
        let year = parse_year(properties);
        remember_route_year(&external_id, year);
        routes.push(EmodnetCableRoute {
            external_id,
            name,
            status,
            owners,
            length_km,
            segments,
        });
    }
    Ok(routes)
}

// ---------------------------------------------------------------------------
// HTTP fetch
// ---------------------------------------------------------------------------

#[derive(Clone)]
enum PendingWrite {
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

struct DatasetPart {
    body: Option<Vec<u8>>,
    sha256: String,
}

struct LayerFetch {
    unchanged: bool,
    features: Vec<Value>,
    request_keys: Vec<String>,
    pending: Vec<PendingWrite>,
    parts: Vec<DatasetPart>,
}

enum FetchFailure {
    Retryable {
        message: String,
        retry_after: Option<Duration>,
        rate_limited: bool,
    },
    Fatal(String),
}

enum RawPageOutcome {
    NotModified,
    Fetched {
        features: Vec<Value>,
        number_matched: u64,
        body: Vec<u8>,
        sha256: String,
        etag: Option<String>,
        last_modified: Option<String>,
    },
}

enum PageOutcome {
    Backoff,
    NotModified {
        request_key: String,
        previous_sha256: Option<String>,
    },
    Fetched {
        request_key: String,
        features: Vec<Value>,
        number_matched: u64,
        body: Vec<u8>,
        sha256: String,
        etag: Option<String>,
        last_modified: Option<String>,
        unchanged: bool,
    },
}

struct PageContext<'a> {
    pool: &'a PgPool,
    client: &'a reqwest::Client,
    endpoint: &'a str,
    layer: &'a str,
    now: DateTime<Utc>,
    cap: &'a http_cache::RequestCap,
}

fn retry_after_duration(headers: &HeaderMap, now: DateTime<Utc>) -> Option<Duration> {
    let raw = headers.get(RETRY_AFTER)?.to_str().ok()?;
    let retry_at = fetch_runtime::policy::parse_retry_after(Some(raw), now)?;
    (retry_at - now).to_std().ok()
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

fn validate_crs(crs: &Value) -> Result<()> {
    let name = match crs {
        Value::String(name) => Some(name.as_str()),
        Value::Object(object) => object
            .get("properties")
            .and_then(|properties| properties.get("name"))
            .and_then(Value::as_str)
            .or_else(|| object.get("name").and_then(Value::as_str)),
        _ => None,
    };
    let name = name.ok_or_else(|| anyhow::anyhow!("WFS FeatureCollection crs has no name"))?;
    let upper = name.trim().to_ascii_uppercase();
    let code = upper
        .rsplit([':', '/'])
        .next()
        .and_then(|code| code.trim().parse::<u32>().ok());
    if !upper.contains("EPSG") || code != Some(4326) {
        bail!("WFS CRS {name:?} is not EPSG:4326");
    }
    Ok(())
}

fn parse_wfs_page(bytes: &[u8]) -> Result<(Vec<Value>, u64)> {
    if bytes
        .iter()
        .find(|byte| !byte.is_ascii_whitespace())
        .is_some_and(|byte| *byte == b'<')
    {
        bail!("WFS response is not a GeoJSON FeatureCollection (HTML/XML response)");
    }
    let value: Value = serde_json::from_slice(bytes)
        .context("WFS response is not a GeoJSON FeatureCollection (invalid JSON)")?;
    let object = value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("WFS response is not a JSON object"))?;
    if object.get("type").and_then(Value::as_str) != Some("FeatureCollection") {
        bail!("WFS response type is not a GeoJSON FeatureCollection");
    }
    if let Some(crs) = object.get("crs") {
        validate_crs(crs)?;
    }
    let features = object
        .get("features")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("WFS FeatureCollection is missing features"))?;
    let number_returned = object
        .get("numberReturned")
        .and_then(Value::as_u64)
        .unwrap_or(features.len() as u64);
    if number_returned > features.len() as u64 {
        bail!(
            "WFS page declares numberReturned={number_returned} but contains {} features",
            features.len()
        );
    }
    let number_matched = object
        .get("numberMatched")
        .and_then(Value::as_u64)
        .unwrap_or(features.len() as u64);
    Ok((features.clone(), number_matched))
}

async fn send_page(
    ctx: &PageContext<'_>,
    start_index: usize,
    conditional: &fetch_runtime::ConditionalHeaders,
    unconditional: bool,
) -> std::result::Result<RawPageOutcome, FetchFailure> {
    let url = layer_url(ctx.endpoint, ctx.layer, start_index)
        .map_err(|error| FetchFailure::Fatal(http_cache::without_url_message(&error)))?;
    let mut builder = ctx
        .client
        .get(&url)
        .header(ACCEPT, "application/json")
        .header(USER_AGENT, USER_AGENT_VALUE)
        .timeout(REQUEST_TIMEOUT);
    if !unconditional {
        builder = http_cache::apply_conditionals(builder, conditional);
    }
    let response = builder
        .send()
        .await
        .map_err(|error| FetchFailure::Retryable {
            message: format!(
                "EMODnet WFS request failed: {}",
                http_cache::without_url_message(&anyhow::Error::new(error))
            ),
            retry_after: None,
            rate_limited: false,
        })?;

    let status = response.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        if unconditional {
            return Err(FetchFailure::Fatal(
                "EMODnet WFS unconditional request returned HTTP 304".to_string(),
            ));
        }
        return Ok(RawPageOutcome::NotModified);
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(FetchFailure::Retryable {
            message: "EMODnet WFS rate limited: HTTP 429 Too Many Requests".to_string(),
            retry_after: retry_after_duration(response.headers(), ctx.now),
            rate_limited: true,
        });
    }
    if status.is_server_error() {
        return Err(FetchFailure::Retryable {
            message: format!("EMODnet WFS request failed: HTTP {status}"),
            retry_after: retry_after_duration(response.headers(), ctx.now),
            rate_limited: false,
        });
    }
    if !status.is_success() {
        return Err(FetchFailure::Fatal(format!(
            "EMODnet WFS request failed: HTTP {status}"
        )));
    }
    let (etag, last_modified) = http_cache::response_validators(&response);
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        return Err(FetchFailure::Fatal(
            "EMODnet WFS response exceeds the 32 MiB page limit".to_string(),
        ));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|error| FetchFailure::Retryable {
            message: format!(
                "EMODnet WFS body read failed: {}",
                http_cache::without_url_message(&anyhow::Error::new(error))
            ),
            retry_after: None,
            rate_limited: false,
        })?;
    if bytes.len() as u64 > MAX_BODY_BYTES {
        return Err(FetchFailure::Fatal(
            "EMODnet WFS response exceeds the 32 MiB page limit".to_string(),
        ));
    }
    let body = bytes.to_vec();
    let sha256 = http_cache::sha256_hex(&body);
    let (features, number_matched) =
        parse_wfs_page(&body).map_err(|error| FetchFailure::Fatal(error.to_string()))?;
    Ok(RawPageOutcome::Fetched {
        features,
        number_matched,
        body,
        sha256,
        etag,
        last_modified,
    })
}

async fn fetch_page(
    ctx: &PageContext<'_>,
    start_index: usize,
    unconditional: bool,
) -> Result<PageOutcome> {
    let request_key = cache_request_key(ctx.layer, start_index);
    if http_cache::cache_backoff_active(ctx.pool, SOURCE, &request_key, ctx.now).await? {
        return Ok(PageOutcome::Backoff);
    }
    let conditional = if unconditional {
        fetch_runtime::ConditionalHeaders {
            etag: None,
            last_modified: None,
        }
    } else {
        http_cache::conditional_headers(ctx.pool, SOURCE, &request_key).await?
    };
    let previous_sha256 = http_cache::cached_content_sha256(ctx.pool, SOURCE, &request_key).await?;

    let mut last_error = String::new();
    let mut last_retry_after: Option<Duration> = None;
    let mut last_rate_limited = false;
    for attempt in 0..MAX_ATTEMPTS {
        http_cache::acquire_request_slot(ctx.cap, ctx.pool, SOURCE, &request_key, ctx.now).await?;
        match send_page(ctx, start_index, &conditional, unconditional).await {
            Ok(RawPageOutcome::NotModified) => {
                return Ok(PageOutcome::NotModified {
                    request_key,
                    previous_sha256,
                });
            }
            Ok(RawPageOutcome::Fetched {
                features,
                number_matched,
                body,
                sha256,
                etag,
                last_modified,
            }) => {
                let unchanged = previous_sha256.as_deref() == Some(sha256.as_str());
                return Ok(PageOutcome::Fetched {
                    request_key,
                    features,
                    number_matched,
                    body,
                    sha256,
                    etag,
                    last_modified,
                    unchanged,
                });
            }
            Err(FetchFailure::Fatal(message)) => {
                http_cache::log_record_error(
                    ctx.pool,
                    SOURCE,
                    &request_key,
                    ctx.now,
                    http_cache::ErrorStatus::Error,
                    &message,
                    Some(ctx.now + chrono::Duration::seconds(300)),
                )
                .await;
                bail!("{message}");
            }
            Err(FetchFailure::Retryable {
                message,
                retry_after,
                rate_limited,
            }) => {
                last_error = message;
                last_retry_after = retry_after;
                last_rate_limited = rate_limited;
                if attempt + 1 >= MAX_ATTEMPTS {
                    break;
                }
                let delay = if let Some(retry_after) = retry_after {
                    if retry_after > MAX_RETRY_AFTER_SLEEP {
                        let next = ctx.now
                            + chrono::Duration::from_std(retry_after)
                                .unwrap_or_else(|_| chrono::Duration::seconds(60));
                        let message = format!(
                            "{last_error} (Retry-After {}s; the worker retries hourly)",
                            retry_after.as_secs()
                        );
                        http_cache::log_record_error(
                            ctx.pool,
                            SOURCE,
                            &request_key,
                            ctx.now,
                            if rate_limited {
                                http_cache::ErrorStatus::RateLimited
                            } else {
                                http_cache::ErrorStatus::Error
                            },
                            &message,
                            Some(next),
                        )
                        .await;
                        bail!("{message}");
                    }
                    if is_loopback_endpoint(ctx.endpoint) {
                        Duration::ZERO
                    } else {
                        retry_after
                    }
                } else {
                    retry_delay(ctx.endpoint, attempt)
                };
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
            }
        }
    }
    let message = format!(
        "EMODnet WFS page {start_index} failed after {MAX_ATTEMPTS} attempts: {last_error}"
    );
    let next = ctx.now
        + last_retry_after
            .and_then(|delay| chrono::Duration::from_std(delay).ok())
            .unwrap_or_else(|| {
                if last_rate_limited {
                    chrono::Duration::seconds(60)
                } else {
                    chrono::Duration::seconds(300)
                }
            });
    http_cache::log_record_error(
        ctx.pool,
        SOURCE,
        &request_key,
        ctx.now,
        if last_rate_limited {
            http_cache::ErrorStatus::RateLimited
        } else {
            http_cache::ErrorStatus::Error
        },
        &message,
        Some(next),
    )
    .await;
    bail!("{message}")
}

async fn previous_page_starts(pool: &PgPool, layer: &str) -> Result<Vec<usize>> {
    let prefix = format!("emodnet_ha_cables:{layer}:page:");
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT request_key FROM fetch_cache
         WHERE source_key = $1 AND left(request_key, length($2)) = $2",
    )
    .bind(SOURCE)
    .bind(&prefix)
    .fetch_all(pool)
    .await?;
    let mut starts: Vec<usize> = keys
        .iter()
        .filter_map(|key| key.strip_prefix(&prefix)?.parse::<usize>().ok())
        .collect();
    starts.sort_unstable();
    starts.dedup();
    Ok(starts)
}

async fn record_page_validation_error(
    pool: &PgPool,
    request_key: &str,
    now: DateTime<Utc>,
    message: &str,
) {
    http_cache::log_record_error(
        pool,
        SOURCE,
        request_key,
        now,
        http_cache::ErrorStatus::Error,
        message,
        Some(now + chrono::Duration::seconds(300)),
    )
    .await;
}

async fn record_layer_error(
    pool: &PgPool,
    request_keys: &[String],
    now: DateTime<Utc>,
    message: &str,
) {
    for key in request_keys {
        record_page_validation_error(pool, key, now, message).await;
    }
}

async fn commit_pending(
    pool: &PgPool,
    source_now: DateTime<Utc>,
    pending: &[PendingWrite],
) -> Result<()> {
    for write in pending {
        match write {
            PendingWrite::Success {
                request_key,
                etag,
                last_modified,
                sha256,
            } => {
                http_cache::record_success(
                    pool,
                    SOURCE,
                    request_key,
                    source_now,
                    etag.as_deref(),
                    last_modified.as_deref(),
                    sha256,
                )
                .await?;
            }
            PendingWrite::NotModified { request_key } => {
                http_cache::record_not_modified(pool, SOURCE, request_key, source_now).await?;
            }
        }
    }
    Ok(())
}

async fn probe_unchanged_layer(
    ctx: &PageContext<'_>,
    known_starts: &[usize],
    mut fetch: LayerFetch,
) -> Result<Option<LayerFetch>> {
    for start in known_starts.iter().copied().filter(|start| *start > 0) {
        let outcome = fetch_page(ctx, start, false).await?;
        match outcome {
            PageOutcome::Backoff => {
                bail!("EMODnet WFS page {start} is in cache backoff");
            }
            PageOutcome::NotModified {
                request_key,
                previous_sha256,
            } => {
                fetch.request_keys.push(request_key.clone());
                fetch
                    .pending
                    .push(PendingWrite::NotModified { request_key });
                fetch.parts.push(DatasetPart {
                    body: None,
                    sha256: previous_sha256.unwrap_or_default(),
                });
            }
            PageOutcome::Fetched {
                request_key,
                body,
                sha256,
                etag,
                last_modified,
                unchanged,
                ..
            } => {
                fetch.request_keys.push(request_key.clone());
                if unchanged {
                    fetch.pending.push(PendingWrite::Success {
                        request_key,
                        etag,
                        last_modified,
                        sha256: sha256.clone(),
                    });
                    fetch.parts.push(DatasetPart {
                        body: Some(body),
                        sha256,
                    });
                } else {
                    return Ok(None);
                }
            }
        }
    }
    Ok(Some(fetch))
}

async fn fetch_layer_unconditional(ctx: &PageContext<'_>) -> Result<LayerFetch> {
    let mut fetch = LayerFetch {
        unchanged: false,
        features: Vec::new(),
        request_keys: Vec::new(),
        pending: Vec::new(),
        parts: Vec::new(),
    };
    let mut start_index = 0_usize;
    let mut number_matched: Option<u64> = None;
    for page_index in 0..MAX_PAGES_PER_LAYER {
        let outcome = fetch_page(ctx, start_index, true).await?;
        match outcome {
            PageOutcome::Backoff => {
                bail!("EMODnet WFS page {start_index} is in cache backoff");
            }
            PageOutcome::NotModified { .. } => {
                bail!("EMODnet WFS unconditional fetch did not return page data");
            }
            PageOutcome::Fetched {
                request_key,
                features,
                number_matched: page_matched,
                body,
                sha256,
                etag,
                last_modified,
                unchanged: _,
            } => {
                if let Some(matched) = number_matched {
                    if matched != page_matched {
                        let message = format!(
                            "WFS numberMatched changed during pagination ({matched} -> {page_matched})"
                        );
                        record_page_validation_error(ctx.pool, &request_key, ctx.now, &message)
                            .await;
                        bail!("{message}");
                    }
                } else {
                    number_matched = Some(page_matched);
                }
                let returned = features.len();
                fetch.request_keys.push(request_key.clone());
                fetch.pending.push(PendingWrite::Success {
                    request_key,
                    etag,
                    last_modified,
                    sha256: sha256.clone(),
                });
                fetch.parts.push(DatasetPart {
                    body: Some(body),
                    sha256,
                });
                fetch.features.extend(features);
                let matched = number_matched.unwrap_or(fetch.features.len() as u64);
                if fetch.features.len() as u64 >= matched {
                    break;
                }
                if returned == 0 {
                    let message = format!(
                        "WFS pagination returned no features before numberMatched ({matched})"
                    );
                    let key = fetch.request_keys.last().cloned().unwrap_or_default();
                    record_page_validation_error(ctx.pool, &key, ctx.now, &message).await;
                    bail!("{message}");
                }
                start_index = start_index.saturating_add(returned);
                if page_index + 1 == MAX_PAGES_PER_LAYER {
                    let message = format!("WFS pagination exceeded {MAX_PAGES_PER_LAYER} pages");
                    let key = fetch.request_keys.last().cloned().unwrap_or_default();
                    record_page_validation_error(ctx.pool, &key, ctx.now, &message).await;
                    bail!("{message}");
                }
            }
        }
    }
    if let Some(matched) = number_matched
        && (fetch.features.len() as u64) < matched
    {
        let message = format!(
            "WFS pagination exceeded {MAX_PAGES_PER_LAYER} pages before numberMatched ({matched})"
        );
        let key = fetch.request_keys.last().cloned().unwrap_or_default();
        record_page_validation_error(ctx.pool, &key, ctx.now, &message).await;
        bail!("{message}");
    }
    Ok(fetch)
}

async fn fetch_layer(ctx: &PageContext<'_>) -> Result<LayerFetch> {
    let known_starts = previous_page_starts(ctx.pool, ctx.layer).await?;
    let first = fetch_page(ctx, 0, false).await?;
    let (first_fetch, first_is_unchanged) = match first {
        PageOutcome::Backoff => bail!("EMODnet WFS page 0 is in cache backoff"),
        PageOutcome::NotModified {
            request_key,
            previous_sha256,
        } => (
            LayerFetch {
                unchanged: true,
                features: Vec::new(),
                request_keys: vec![request_key.clone()],
                pending: vec![PendingWrite::NotModified { request_key }],
                parts: vec![DatasetPart {
                    body: None,
                    sha256: previous_sha256.unwrap_or_default(),
                }],
            },
            true,
        ),
        PageOutcome::Fetched {
            request_key,
            body,
            sha256,
            etag,
            last_modified,
            unchanged: true,
            ..
        } => (
            LayerFetch {
                unchanged: true,
                features: Vec::new(),
                request_keys: vec![request_key.clone()],
                pending: vec![PendingWrite::Success {
                    request_key,
                    etag,
                    last_modified,
                    sha256: sha256.clone(),
                }],
                parts: vec![DatasetPart {
                    body: Some(body),
                    sha256,
                }],
            },
            true,
        ),
        PageOutcome::Fetched {
            request_key,
            features,
            number_matched,
            body,
            sha256,
            etag,
            last_modified,
            ..
        } => {
            let mut fetch = LayerFetch {
                unchanged: false,
                features,
                request_keys: vec![request_key.clone()],
                pending: vec![PendingWrite::Success {
                    request_key,
                    etag,
                    last_modified,
                    sha256: sha256.clone(),
                }],
                parts: vec![DatasetPart {
                    body: Some(body),
                    sha256,
                }],
            };
            let mut start_index = fetch.features.len();
            let matched = number_matched;
            for _ in 1..MAX_PAGES_PER_LAYER {
                if fetch.features.len() as u64 >= matched {
                    break;
                }
                let outcome = fetch_page(ctx, start_index, false).await?;
                match outcome {
                    PageOutcome::Backoff => {
                        bail!("EMODnet WFS page {start_index} is in cache backoff");
                    }
                    PageOutcome::NotModified { .. } => {
                        return fetch_layer_unconditional(ctx).await;
                    }
                    PageOutcome::Fetched {
                        request_key,
                        features,
                        number_matched: page_matched,
                        body,
                        sha256,
                        etag,
                        last_modified,
                        ..
                    } => {
                        if matched != page_matched {
                            let message = format!(
                                "WFS numberMatched changed during pagination ({matched} -> {page_matched})"
                            );
                            record_page_validation_error(ctx.pool, &request_key, ctx.now, &message)
                                .await;
                            bail!("{message}");
                        }
                        let returned = features.len();
                        fetch.request_keys.push(request_key.clone());
                        fetch.pending.push(PendingWrite::Success {
                            request_key,
                            etag,
                            last_modified,
                            sha256: sha256.clone(),
                        });
                        fetch.parts.push(DatasetPart {
                            body: Some(body),
                            sha256,
                        });
                        fetch.features.extend(features);
                        if fetch.features.len() as u64 >= matched {
                            break;
                        }
                        if returned == 0 {
                            let message = format!(
                                "WFS pagination returned no features before numberMatched ({matched})"
                            );
                            let key = fetch.request_keys.last().cloned().unwrap_or_default();
                            record_page_validation_error(ctx.pool, &key, ctx.now, &message).await;
                            bail!("{message}");
                        }
                        start_index = start_index.saturating_add(returned);
                    }
                }
            }
            if (fetch.features.len() as u64) < matched {
                let message = format!(
                    "WFS pagination exceeded {MAX_PAGES_PER_LAYER} pages before numberMatched ({matched})"
                );
                let key = fetch.request_keys.last().cloned().unwrap_or_default();
                record_page_validation_error(ctx.pool, &key, ctx.now, &message).await;
                bail!("{message}");
            }
            return Ok(fetch);
        }
    };
    if first_is_unchanged {
        if let Some(fetch) = probe_unchanged_layer(ctx, &known_starts, first_fetch).await? {
            return Ok(fetch);
        }
        return fetch_layer_unconditional(ctx).await;
    }
    Ok(first_fetch)
}

fn combined_dataset_hash(parts: &[DatasetPart]) -> String {
    if !parts.is_empty() && parts.iter().all(|part| part.body.is_some()) {
        let mut hasher = Sha256::new();
        for part in parts {
            if let Some(body) = &part.body {
                hasher.update(body);
            }
        }
        return hex::encode(hasher.finalize());
    }
    let mut text = String::new();
    for part in parts {
        text.push_str(&part.sha256);
        text.push('\n');
    }
    http_cache::sha256_hex(text.as_bytes())
}

fn snapshot_sha256(layers: &[(CableLayer, Vec<EmodnetCableRoute>)]) -> String {
    let mut hasher = Sha256::new();
    for (layer, routes) in layers {
        hasher.update(layer.layer.as_bytes());
        hasher.update([0xff]);
        for route in routes {
            hasher.update(route.external_id.as_bytes());
            hasher.update([0xfe]);
            hasher.update(route.name.as_bytes());
            hasher.update([0xfe]);
            hasher.update(route.status.as_bytes());
            hasher.update([0xfe]);
            for segment in &route.segments {
                for (lon, lat) in segment {
                    hasher.update(lon.to_le_bytes());
                    hasher.update(lat.to_le_bytes());
                }
                hasher.update([0xfd]);
            }
            hasher.update([0xfc]);
        }
    }
    hex::encode(hasher.finalize())
}

// ---------------------------------------------------------------------------
// Database writes
// ---------------------------------------------------------------------------

async fn nearest_city(
    conn: &mut sqlx::PgConnection,
    point: (f64, f64),
) -> Result<Option<(i64, String)>> {
    let (lon, lat) = point;
    let row: Option<(i64, String)> = sqlx::query_as(
        "SELECT c.id, c.country_code::text
         FROM network_cities c
         WHERE c.active
           AND ST_DWithin(
               c.location,
               ST_SetSRID(ST_MakePoint($1, $2), 4326)::geography,
               $3
           )
         ORDER BY ST_Distance(
             c.location,
             ST_SetSRID(ST_MakePoint($1, $2), 4326)::geography
         )
         LIMIT 1",
    )
    .bind(lon)
    .bind(lat)
    .bind(CITY_SNAP_METERS)
    .fetch_optional(conn)
    .await?;
    Ok(row)
}

async fn nearest_landing(
    conn: &mut sqlx::PgConnection,
    point: (f64, f64),
) -> Result<Option<(i64, Option<String>)>> {
    let (lon, lat) = point;
    let row: Option<(i64, Option<String>)> = sqlx::query_as(
        "SELECT lp.id, lp.country_code::text
         FROM network_landing_points lp
         WHERE lp.active
           AND lp.location IS NOT NULL
           AND ST_DWithin(
               lp.location,
               ST_SetSRID(ST_MakePoint($1, $2), 4326)::geography,
               $3
           )
         ORDER BY ST_Distance(
             lp.location,
             ST_SetSRID(ST_MakePoint($1, $2), 4326)::geography
         )
         LIMIT 1",
    )
    .bind(lon)
    .bind(lat)
    .bind(CITY_SNAP_METERS)
    .fetch_optional(conn)
    .await?;
    Ok(row)
}

struct LayerWriteSummary {
    route_count: usize,
    segment_count: usize,
    route_ids: Vec<String>,
    segment_ids: Vec<String>,
}

struct ChangedLayer {
    layer: String,
    route_ids: Vec<String>,
    segment_ids: Vec<String>,
}

async fn upsert_layer_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    layer: &str,
    routes: &[EmodnetCableRoute],
    fetched_at: DateTime<Utc>,
) -> Result<LayerWriteSummary> {
    let mut seen_routes = HashSet::new();
    let unique_routes: Vec<&EmodnetCableRoute> = routes
        .iter()
        .filter(|route| {
            !route.external_id.trim().is_empty() && seen_routes.insert(route.external_id.clone())
        })
        .collect();
    let mut summary = LayerWriteSummary {
        route_count: 0,
        segment_count: 0,
        route_ids: Vec::new(),
        segment_ids: Vec::new(),
    };
    let layer_prefix = format!("emodnet:{layer}:");
    for route in unique_routes {
        let name = {
            let trimmed = route.name.trim();
            if trimmed.is_empty() {
                format!("EMODnet {layer} route")
            } else {
                trimmed.to_string()
            }
        };
        let status = match route.status.as_str() {
            "ACTIVE" | "PLANNED" | "UNDER_CONSTRUCTION" | "DECOMMISSIONED" | "UNKNOWN" => {
                route.status.as_str()
            }
            _ => "UNKNOWN",
        };
        let owners = normalize_owner_vec(&route.owners);
        let length_km = if route.length_km.is_finite() && route.length_km >= 0.0 {
            route.length_km
        } else {
            route
                .segments
                .iter()
                .map(|line| line_length_km(line))
                .sum::<f64>()
        };
        let rfs_year =
            route_year_for(&route.external_id).filter(|year| (1950..=2100).contains(year));
        let route_id: i64 = sqlx::query_scalar(
            "INSERT INTO network_routes
                 (source_key, external_id, name, normalized_name, route_type, status,
                  cross_border, owners, length_km, capacity_gbps, fiber_pairs, rfs_year,
                  confidence, fetched_at, active)
             VALUES ($1, $2, $3, rf_unaccent(lower($3)), 'SUBMARINE_CABLE', $4,
                     false, $5, $6, NULL, NULL, $7, $8, $9, true)
             ON CONFLICT (source_key, external_id) DO UPDATE SET
                 name = EXCLUDED.name,
                 normalized_name = EXCLUDED.normalized_name,
                 route_type = EXCLUDED.route_type,
                 status = EXCLUDED.status,
                 owners = EXCLUDED.owners,
                 length_km = EXCLUDED.length_km,
                 capacity_gbps = NULL,
                 fiber_pairs = NULL,
                 rfs_year = EXCLUDED.rfs_year,
                 confidence = EXCLUDED.confidence,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true
             RETURNING id",
        )
        .bind(SOURCE)
        .bind(&route.external_id)
        .bind(&name)
        .bind(status)
        .bind(&owners)
        .bind(length_km)
        .bind(rfs_year)
        .bind(CONFIDENCE)
        .bind(fetched_at)
        .fetch_one(&mut **tx)
        .await?;
        summary.route_count += 1;
        summary.route_ids.push(route.external_id.clone());

        for (index, coordinates) in route.segments.iter().enumerate() {
            if validate_coordinates(coordinates).is_err() {
                continue;
            }
            let first = coordinates[0];
            let last = *coordinates.last().expect("validated line has an end");
            let from_city = nearest_city(tx, first).await?;
            let to_city = nearest_city(tx, last).await?;
            let from_landing = nearest_landing(tx, first).await?;
            let to_landing = nearest_landing(tx, last).await?;
            if from_city.is_none()
                && to_city.is_none()
                && from_landing.is_none()
                && to_landing.is_none()
            {
                continue;
            }
            let from_country_code = from_landing
                .as_ref()
                .and_then(|(_, country)| country.clone())
                .or_else(|| from_city.as_ref().map(|(_, country)| country.clone()));
            let to_country_code = to_landing
                .as_ref()
                .and_then(|(_, country)| country.clone())
                .or_else(|| to_city.as_ref().map(|(_, country)| country.clone()));
            let segment_base = if route.external_id.starts_with(&layer_prefix) {
                route.external_id.clone()
            } else {
                format!("emodnet:{layer}:{}", route.external_id)
            };
            let segment_external_id = format!("{segment_base}:{index}");
            let geojson_coordinates: Vec<Value> = coordinates
                .iter()
                .map(|(lon, lat)| json!([lon, lat]))
                .collect();
            let geometry = serde_json::to_string(&json!({
                "type": "LineString",
                "coordinates": geojson_coordinates,
            }))?;
            sqlx::query(
                "INSERT INTO network_route_segments
                     (route_id, source_key, external_id, from_city_id, to_city_id,
                      from_landing_id, to_landing_id, from_country_code,
                      to_country_code, geometry_kind, is_approximate, geom,
                      confidence, fetched_at, active)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8::char(2), $9::char(2),
                         'SOURCE_GEOMETRY', false,
                         ST_SetSRID(ST_GeomFromGeoJSON($10), 4326), $11, $12, true)
                 ON CONFLICT (route_id, source_key, external_id) DO UPDATE SET
                     from_city_id = EXCLUDED.from_city_id,
                     to_city_id = EXCLUDED.to_city_id,
                     from_landing_id = EXCLUDED.from_landing_id,
                     to_landing_id = EXCLUDED.to_landing_id,
                     from_country_code = EXCLUDED.from_country_code,
                     to_country_code = EXCLUDED.to_country_code,
                     geometry_kind = EXCLUDED.geometry_kind,
                     is_approximate = EXCLUDED.is_approximate,
                     geom = EXCLUDED.geom,
                     confidence = EXCLUDED.confidence,
                     fetched_at = EXCLUDED.fetched_at,
                     active = true",
            )
            .bind(route_id)
            .bind(SOURCE)
            .bind(&segment_external_id)
            .bind(from_city.as_ref().map(|(id, _)| *id))
            .bind(to_city.as_ref().map(|(id, _)| *id))
            .bind(from_landing.as_ref().map(|(id, _)| *id))
            .bind(to_landing.as_ref().map(|(id, _)| *id))
            .bind(&from_country_code)
            .bind(&to_country_code)
            .bind(&geometry)
            .bind(CONFIDENCE)
            .bind(fetched_at)
            .execute(&mut **tx)
            .await?;
            summary.segment_count += 1;
            summary.segment_ids.push(segment_external_id);
        }
        sqlx::query(
            "UPDATE network_routes
             SET cross_border = EXISTS (
                 SELECT 1 FROM network_route_segments s
                 WHERE s.route_id = network_routes.id
                   AND s.active
                   AND s.from_country_code IS NOT NULL
                   AND s.to_country_code IS NOT NULL
                   AND s.from_country_code <> s.to_country_code
             )
             WHERE id = $1",
        )
        .bind(route_id)
        .execute(&mut **tx)
        .await?;
    }
    Ok(summary)
}

async fn finalize_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    now: DateTime<Utc>,
    changed_layers: &[ChangedLayer],
    dataset_sha256: &str,
    changed_count: i64,
) -> Result<RunStats> {
    if !changed_layers.is_empty() {
        for changed in changed_layers {
            let prefix = format!("emodnet:{}:", changed.layer);
            sqlx::query(
                "UPDATE network_routes
                 SET active = false
                 WHERE source_key = $1
                   AND active
                   AND left(external_id, length($2)) = $2
                   AND NOT (external_id = ANY($3::text[]))",
            )
            .bind(SOURCE)
            .bind(&prefix)
            .bind(&changed.route_ids)
            .execute(&mut **tx)
            .await?;
            sqlx::query(
                "UPDATE network_route_segments
                 SET active = false
                 WHERE source_key = $1
                   AND active
                   AND left(external_id, length($2)) = $2
                   AND NOT (external_id = ANY($3::text[]))",
            )
            .bind(SOURCE)
            .bind(&prefix)
            .bind(&changed.segment_ids)
            .execute(&mut **tx)
            .await?;
        }
        sqlx::query(
            "UPDATE network_route_segments s
             SET active = false
             FROM network_routes r
             WHERE s.route_id = r.id
               AND s.source_key = $1
               AND r.source_key = $1
               AND NOT r.active
               AND s.active",
        )
        .bind(SOURCE)
        .execute(&mut **tx)
        .await?;
        sqlx::query(
            "UPDATE network_routes
             SET cross_border = EXISTS (
                 SELECT 1 FROM network_route_segments s
                 WHERE s.route_id = network_routes.id
                   AND s.active
                   AND s.from_country_code IS NOT NULL
                   AND s.to_country_code IS NOT NULL
                   AND s.from_country_code <> s.to_country_code
             )
             WHERE source_key = $1",
        )
        .bind(SOURCE)
        .execute(&mut **tx)
        .await?;
    }
    let routes_active: i64 =
        sqlx::query_scalar("SELECT count(*) FROM network_routes WHERE source_key = $1 AND active")
            .bind(SOURCE)
            .fetch_one(&mut **tx)
            .await?;
    let segments_active: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_route_segments WHERE source_key = $1 AND active",
    )
    .bind(SOURCE)
    .fetch_one(&mut **tx)
    .await?;
    let record_counts = json!({
        "routes": routes_active,
        "segments": segments_active,
    });
    let dataset_version = now.to_rfc3339();
    sqlx::query(
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, dataset_version,
              file_sha256, record_counts, status, started_at, finished_at)
         VALUES ($1, 'ROUTES', $2, $3, $4, $5, 'SUCCEEDED', $6, $6)",
    )
    .bind(SOURCE)
    .bind(DATASET_NAME)
    .bind(&dataset_version)
    .bind(dataset_sha256)
    .bind(&record_counts)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO source_freshness
             (source_key, last_success_at, last_attempt_at, last_error, stale)
         SELECT key, $2, $2, NULL, false FROM source_catalog WHERE key = $1
         ON CONFLICT (source_key) DO UPDATE SET
             last_success_at = GREATEST(
                 COALESCE(source_freshness.last_success_at, EXCLUDED.last_success_at),
                 EXCLUDED.last_success_at
             ),
             last_attempt_at = EXCLUDED.last_attempt_at,
             last_error = NULL,
             stale = false",
    )
    .bind(SOURCE)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(RunStats {
        seen: routes_active,
        changed: changed_count,
        skipped: false,
    })
}

async fn finalize_snapshot(
    pool: &PgPool,
    now: DateTime<Utc>,
    changed_layers: &[ChangedLayer],
    dataset_sha256: &str,
    changed_count: i64,
) -> Result<RunStats> {
    let mut tx = pool.begin().await?;
    let stats = finalize_in_tx(&mut tx, now, changed_layers, dataset_sha256, changed_count).await?;
    tx.commit().await?;
    Ok(stats)
}

pub async fn run_emodnet_cables(
    pool: &PgPool,
    client: &reqwest::Client,
    endpoint: &str,
) -> Result<RunStats> {
    if !http_cache::source_gate_open(pool, SOURCE).await? {
        tracing::info!(source = SOURCE, "source gate blocked");
        return Ok(RunStats::default());
    }
    let now = Utc::now();
    if !http_cache::reserve_run_budget(pool, SOURCE, now).await? {
        tracing::info!(
            source = SOURCE,
            "EMODNET_HA cable budget exhausted; skipping run"
        );
        return Ok(RunStats::default());
    }
    let previous_last_success = http_cache::last_success_at(pool, SOURCE).await?;
    let cap = http_cache::RequestCap::new(MAX_REQUESTS_PER_RUN);
    let mut changed_layers: Vec<ChangedLayer> = Vec::new();
    let mut dataset_parts: Vec<DatasetPart> = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    let mut changed_count = 0_i64;

    for layer in CABLE_LAYERS {
        let ctx = PageContext {
            pool,
            client,
            endpoint,
            layer: layer.layer,
            now,
            cap: &cap,
        };
        let fetch = match fetch_layer(&ctx).await {
            Ok(fetch) => fetch,
            Err(error) => {
                tracing::error!(
                    layer = layer.layer,
                    %error,
                    "EMODNET_HA cable layer fetch failed; keeping its previous rows"
                );
                let cap_exceeded = http_cache::is_request_cap_exceeded(&error).is_some();
                failures.push(format!("{}: {error:#}", layer.layer));
                if cap_exceeded {
                    break;
                }
                continue;
            }
        };
        if fetch.unchanged {
            if let Err(error) = commit_pending(pool, now, &fetch.pending).await {
                tracing::error!(layer = layer.layer, %error, "EMODNET_HA cache update failed");
                failures.push(format!("{}: {error:#}", layer.layer));
                continue;
            }
            dataset_parts.extend(fetch.parts);
            tracing::info!(layer = layer.layer, "EMODNET_HA cable layer unchanged");
            continue;
        }
        let combined = json!({
            "type": "FeatureCollection",
            "features": fetch.features,
        });
        let routes = match parse_layer(layer.layer, &combined) {
            Ok(routes) => routes,
            Err(error) => {
                let message = format!(
                    "EMODNET_HA layer {} rejected: {}",
                    layer.layer,
                    http_cache::without_url_message(&error)
                );
                record_layer_error(pool, &fetch.request_keys, now, &message).await;
                failures.push(format!("{}: {error:#}", layer.layer));
                continue;
            }
        };
        let mut tx = match pool.begin().await {
            Ok(tx) => tx,
            Err(error) => {
                let message = format!(
                    "EMODNET_HA layer {} transaction failed: {}",
                    layer.layer,
                    http_cache::without_url_message(&anyhow::Error::new(error))
                );
                record_layer_error(pool, &fetch.request_keys, now, &message).await;
                failures.push(format!("{}: {message}", layer.layer));
                continue;
            }
        };
        let summary = match upsert_layer_in_tx(&mut tx, layer.layer, &routes, now).await {
            Ok(summary) => summary,
            Err(error) => {
                let _ = tx.rollback().await;
                let message = format!(
                    "EMODNET_HA layer {} sync failed: {}",
                    layer.layer,
                    http_cache::without_url_message(&error)
                );
                record_layer_error(pool, &fetch.request_keys, now, &message).await;
                failures.push(format!("{}: {error:#}", layer.layer));
                continue;
            }
        };
        if let Err(error) = tx.commit().await {
            let message = format!(
                "EMODNET_HA layer {} commit failed: {}",
                layer.layer,
                http_cache::without_url_message(&anyhow::Error::new(error))
            );
            record_layer_error(pool, &fetch.request_keys, now, &message).await;
            failures.push(format!("{}: {message}", layer.layer));
            continue;
        }
        if let Err(error) = commit_pending(pool, now, &fetch.pending).await {
            tracing::error!(layer = layer.layer, %error, "EMODNET_HA cache update failed");
            failures.push(format!("{}: {error:#}", layer.layer));
            continue;
        }
        dataset_parts.extend(fetch.parts);
        changed_count += summary.route_count as i64;
        tracing::info!(
            layer = layer.layer,
            routes = summary.route_count,
            segments = summary.segment_count,
            "EMODNET_HA cable layer synced"
        );
        changed_layers.push(ChangedLayer {
            layer: layer.layer.to_string(),
            route_ids: summary.route_ids,
            segment_ids: summary.segment_ids,
        });
    }

    if !failures.is_empty() {
        let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
        bail!(
            "EMODNET_HA cable partial sync: {} layer(s) failed: {}",
            failures.len(),
            failures.join("; ")
        );
    }
    let dataset_sha256 = combined_dataset_hash(&dataset_parts);
    finalize_snapshot(pool, now, &changed_layers, &dataset_sha256, changed_count).await
}

pub async fn run_emodnet_cables_with_layers(
    pool: &PgPool,
    layers: &[(CableLayer, Vec<EmodnetCableRoute>)],
) -> Result<RunStats> {
    if !http_cache::source_gate_open(pool, SOURCE).await? {
        tracing::info!(source = SOURCE, "source gate blocked");
        return Ok(RunStats::default());
    }
    let now = Utc::now();
    let dataset_sha256 = snapshot_sha256(layers);
    let mut changed_layers = Vec::with_capacity(layers.len());
    let mut changed_count = 0_i64;
    let mut tx = pool.begin().await?;
    for (layer, routes) in layers {
        let summary = upsert_layer_in_tx(&mut tx, layer.layer, routes, now).await?;
        changed_count += summary.route_count as i64;
        changed_layers.push(ChangedLayer {
            layer: layer.layer.to_string(),
            route_ids: summary.route_ids,
            segment_ids: summary.segment_ids,
        });
    }
    let stats = finalize_in_tx(
        &mut tx,
        now,
        &changed_layers,
        &dataset_sha256,
        changed_count,
    )
    .await?;
    tx.commit().await?;
    Ok(stats)
}

pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    let endpoint = policy
        .bulk_source_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_ENDPOINT);
    let client = http_cache::build_http_client(USER_AGENT_VALUE, CONNECT_TIMEOUT, REQUEST_TIMEOUT)?;
    run_emodnet_cables(pool, &client, endpoint).await.map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(layer: &str) -> serde_json::Value {
        let raw = match layer {
            "bshcontiscables" => {
                include_str!("../../tests/fixtures/emodnet_cables/bshcontiscables.geojson")
            }
            "cicacables" => include_str!("../../tests/fixtures/emodnet_cables/cicacables.geojson"),
            "shomcables" => include_str!("../../tests/fixtures/emodnet_cables/shomcables.geojson"),
            "sigcables" => include_str!("../../tests/fixtures/emodnet_cables/sigcables.geojson"),
            "maltacables" => {
                include_str!("../../tests/fixtures/emodnet_cables/maltacables.geojson")
            }
            "ukfibrecables" => {
                include_str!("../../tests/fixtures/emodnet_cables/ukfibrecables.geojson")
            }
            other => panic!("unexpected layer {other}"),
        };
        serde_json::from_str(raw).unwrap()
    }

    #[test]
    fn all_six_fixture_layers_parse_without_contacts() {
        let expected_status = [
            ("bshcontiscables", "ACTIVE", 1, 2),
            ("cicacables", "ACTIVE", 1, 1),
            ("shomcables", "PLANNED", 1, 1),
            ("sigcables", "UNKNOWN", 1, 1),
            ("maltacables", "UNDER_CONSTRUCTION", 1, 1),
            ("ukfibrecables", "DECOMMISSIONED", 1, 1),
        ];
        for (layer, status, route_count, segment_count) in expected_status {
            let routes = parse_layer(layer, &fixture(layer)).unwrap();
            assert_eq!(routes.len(), route_count, "{layer}");
            assert_eq!(routes[0].status, status, "{layer}");
            assert_eq!(routes[0].segments.len(), segment_count, "{layer}");
            assert!(routes[0].length_km > 0.0, "{layer}");
            assert!(
                routes[0]
                    .external_id
                    .starts_with(&format!("emodnet:{layer}:"))
            );
            let debug = format!("{routes:?}");
            for forbidden in [
                "secret@example.test",
                "+48000",
                "secret.example.test",
                "contact_email",
                "phone",
            ] {
                assert!(!debug.contains(forbidden), "{layer} leaked {forbidden}");
            }
        }
        assert_eq!(
            parse_layer("bshcontiscables", &fixture("bshcontiscables")).unwrap()[0]
                .owners
                .len(),
            1
        );
    }

    #[test]
    fn status_mapping_is_explicit_and_unknown_is_not_guessed() {
        let cases = [
            ("ACTIVE", "ACTIVE"),
            ("active", "ACTIVE"),
            ("in use", "ACTIVE"),
            ("in_service", "ACTIVE"),
            ("PLANNED", "PLANNED"),
            ("planned", "PLANNED"),
            ("proposed", "PLANNED"),
            ("UNDER_CONSTRUCTION", "UNDER_CONSTRUCTION"),
            ("under construction", "UNDER_CONSTRUCTION"),
            ("construction", "UNDER_CONSTRUCTION"),
            ("DECOMMISSIONED", "DECOMMISSIONED"),
            ("decommissioned", "DECOMMISSIONED"),
            ("disused", "DECOMMISSIONED"),
            ("abandoned", "DECOMMISSIONED"),
            ("4", "UNKNOWN"),
            ("unknown", "UNKNOWN"),
            ("", "UNKNOWN"),
        ];
        for (input, expected) in cases {
            let body = serde_json::json!({
                "type": "FeatureCollection",
                "features": [{
                    "type": "Feature",
                    "id": "x.1",
                    "geometry": {"type":"MultiLineString","coordinates":[[[18.0,54.0],[18.1,54.1]]]},
                    "properties": {"id":"x1","status":input,"operator":"Owner"}
                }]
            });
            let routes = parse_layer("cicacables", &body).unwrap();
            assert_eq!(routes[0].status, expected, "status {input:?}");
        }
    }

    #[test]
    fn geometry_id_name_and_year_rules_are_applied() {
        let body = serde_json::json!({
            "type": "FeatureCollection",
            "features": [
                {
                    "type":"Feature",
                    "id":"fallback-id",
                    "geometry": {"type":"LineString","coordinates":[[18.0,54.0],[18.1,54.1]]},
                    "properties": {
                        "pipe_dtino":"DT-1","name":"Name Field","pipe_name":"Pipe Name",
                        "desc_":"Desc","operator":"A; b@example.test; B; A; ",
                        "status":"active","fluid":"FIBRE","year":"2024",
                        "contact_email":"secret@example.test","phone":"+48000"
                    }
                },
                {
                    "type":"Feature",
                    "id":"fallback-only",
                    "geometry": {"type":"MultiLineString","coordinates":[[[18.0,54.0],[18.1,54.1]],[[18.1,54.1],[18.2,54.2]]]},
                    "properties": {"status":"proposed","operator":"C","year":1800}
                },
                {
                    "type":"Feature",
                    "id":"bad-geo",
                    "geometry": {"type":"MultiLineString","coordinates":[[[181.0,54.0],[18.1,54.1]]]},
                    "properties": {"id":"bad","status":"active"}
                },
                {
                    "type":"Feature",
                    "id":"bad-type",
                    "geometry": {"type":"Point","coordinates":[18.0,54.0]},
                    "properties": {"id":"point","status":"active"}
                }
            ]
        });
        let routes = parse_layer("shomcables", &body).unwrap();
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[0].external_id, "emodnet:shomcables:DT-1");
        assert_eq!(routes[0].name, "Pipe Name");
        assert_eq!(routes[0].owners, vec!["A", "B"]);
        assert_eq!(routes[0].segments.len(), 1);
        assert_eq!(routes[1].external_id, "emodnet:shomcables:fallback-only");
        assert_eq!(routes[1].name, "EMODnet shomcables fallback-only");
        assert_eq!(routes[1].segments.len(), 2);
        let debug = format!("{routes:?}");
        assert!(!debug.contains("secret@example.test") && !debug.contains("+48000"));
    }

    #[test]
    fn cache_keys_layers_and_constants_match_contract() {
        assert_eq!(
            cache_request_key("bshcontiscables", 0),
            "emodnet_ha_cables:bshcontiscables:page:0"
        );
        assert_eq!(
            cache_request_key("ukfibrecables", 200),
            "emodnet_ha_cables:ukfibrecables:page:200"
        );
        assert_eq!(SOURCE, "EMODNET_HA");
        assert_eq!(WORKER, "emodnet-ha-cables");
        assert_eq!(
            DEFAULT_ENDPOINT,
            "https://ows.emodnet-humanactivities.eu/wfs"
        );
        assert_eq!(USER_AGENT_VALUE, "rf-platform-emodnet-cables/0.1");
        assert_eq!(LICENSE, "CC BY 4.0 (EMODnet Human Activities)");
        assert!(ATTRIBUTION.contains("EMODnet Portal") && ATTRIBUTION.contains("originator"));
        assert_eq!(MAX_BODY_BYTES, 32 * 1024 * 1024);
        assert_eq!(REQUEST_TIMEOUT, Duration::from_secs(120));
        assert_eq!(
            CABLE_LAYERS.map(|layer| layer.layer),
            [
                "bshcontiscables",
                "cicacables",
                "shomcables",
                "sigcables",
                "maltacables",
                "ukfibrecables"
            ]
        );
        assert_eq!(
            CABLE_LAYERS.map(|layer| layer.originator),
            [
                "DE BSH-CONTIS",
                "ES CICA",
                "FR SHOM",
                "FR SIGCables",
                "MT IOI-MOC",
                "UK OGA"
            ]
        );
    }
}
