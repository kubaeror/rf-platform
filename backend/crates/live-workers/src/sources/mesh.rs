//! Meshtastic and MeshCore live node pollers.
//!
//! Both feeds are plain public REST snapshots of node metadata. The parser is
//! split from the fetch/write path so fixtures can be tested without a socket
//! or database. Only public metadata is stored: no message text, channel
//! payloads, PSKs, uploader contacts, or IP/User-Agent data.
//!
//! Meshtastic (`meshmap.net`) exposes int32 coordinates scaled by 1e7 and a
//! `seenBy` map; `last_seen_at` is `max(seenBy.values())`. The public snapshot
//! has no node-level SNR/RSSI/hops, so those columns stay `NULL`.
//!
//! MeshCore (`map.meshcore.io`) exposes `last_advert` as the signed advert
//! time. `updated_date` is a database touch and is never used as liveness. The
//! feed is disabled by default (`LIVE_MESHCORE_ENABLED=false`) until its
//! data-reuse review and poll budget are accepted.

use std::collections::HashSet;
use std::time::Duration;

use anyhow::{Context, bail};
use chrono::{DateTime, TimeDelta, Utc};
use reqwest::StatusCode;
use reqwest::header::{
    ACCEPT, ACCEPT_ENCODING, CONTENT_TYPE, ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED,
    RETRY_AFTER,
};
use reqwest::redirect::Policy;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::RunStats;
use crate::context::WorkerContext;
use crate::db::{self, MeshNodeDraft};
use crate::redact::short_error;

use super::{DEFAULT_ERROR_BACKOFF_SECS, cached_content_sha256, next_allowed_at, sha256_hex};

/// DB/API source labels (also `fetch_cache.source_key`).
pub const SOURCE_MESHTASTIC: &str = "MESHTASTIC";
pub const SOURCE_MESHCORE: &str = "MESHCORE";

/// Stable, redacted `fetch_cache.request_key` aliases.
pub const REQUEST_KEY_MESHTASTIC: &str = "meshtastic:nodes";
pub const REQUEST_KEY_MESHCORE: &str = "meshcore:nodes";

/// Licence labels stored on every row. The code licences (AGPL-3.0 / MIT) do
/// not grant a data licence; both datasets stay pending written permission.
pub const MESHTASTIC_LICENSE: &str =
    "Public MQTT; no explicit data licence; MeshMap.net code AGPL-3.0";
pub const MESHCORE_LICENSE: &str = "MeshCore Map code MIT; no explicit data licence";
pub const MESHTASTIC_ATTRIBUTION: &str = "Meshtastic MQTT via MeshMap.net";
pub const MESHCORE_ATTRIBUTION: &str = "MeshCore Map";

/// A normal Meshtastic snapshot is ~9.8k nodes; a MeshCore snapshot ~75k.
pub const MESHTASTIC_MIN_NODES: usize = 1_000;
pub const MESHCORE_MIN_NODES: usize = 10_000;

/// Upstream snapshots may not shrink by more than 30% in one accepted poll.
const MAX_SNAPSHOT_DROP_PERCENT: usize = 30;
/// Malformed-entry tolerances before a snapshot is rejected.
const MESHTASTIC_MAX_SKIPPED_PERCENT: usize = 5;
const MESHCORE_MAX_SKIPPED_PERCENT: usize = 1;

/// Meshtastic rows are visible for 8 h and physically pruned after 24 h.
pub const MESHTASTIC_VISIBLE_SECS: i64 = 8 * 60 * 60;
pub const MESHTASTIC_PRUNE_SECS: i64 = 24 * 60 * 60;
/// MeshCore rows are visible for 30 d and physically pruned after 90 d.
pub const MESHCORE_VISIBLE_SECS: i64 = 30 * 24 * 60 * 60;
pub const MESHCORE_PRUNE_SECS: i64 = 90 * 24 * 60 * 60;

/// Fetch attempts (connect/timeout/5xx/429) before a run fails.
const FETCH_ATTEMPTS: usize = 3;
const MESHTASTIC_TIMEOUT: Duration = Duration::from_secs(30);
const MESHCORE_TIMEOUT: Duration = Duration::from_secs(90);

/// Parsed snapshot plus the count of entries rejected by the per-node checks.
#[derive(Debug, Clone)]
pub struct ParsedMesh {
    pub source: &'static str,
    pub nodes: Vec<MeshNodeDraft>,
    pub skipped: usize,
}

impl ParsedMesh {
    fn total(&self) -> usize {
        self.nodes.len().saturating_add(self.skipped)
    }
}

/// Reject a snapshot that is too small, too malformed, or collapsed relative to
/// the last accepted poll. Callers must not prune on this error.
pub fn validate_snapshot(parsed: &ParsedMesh, previous_count: Option<i32>) -> anyhow::Result<()> {
    let (minimum, max_skipped) = if parsed.source == SOURCE_MESHCORE {
        (MESHCORE_MIN_NODES, MESHCORE_MAX_SKIPPED_PERCENT)
    } else {
        (MESHTASTIC_MIN_NODES, MESHTASTIC_MAX_SKIPPED_PERCENT)
    };

    if parsed.nodes.len() < minimum {
        bail!(
            "{} snapshot has {} valid nodes; expected at least {minimum}",
            parsed.source,
            parsed.nodes.len()
        );
    }

    let total = parsed.total().max(1);
    if parsed.skipped.saturating_mul(100) > total.saturating_mul(max_skipped) {
        bail!(
            "{} snapshot rejected {} of {} entries; more than {max_skipped}%",
            parsed.source,
            parsed.skipped,
            total
        );
    }

    if let Some(previous) = previous_count.filter(|count| *count > 0) {
        let previous = usize::try_from(previous).unwrap_or(usize::MAX);
        if parsed.nodes.len().saturating_mul(100)
            < previous.saturating_mul(100 - MAX_SNAPSHOT_DROP_PERCENT)
        {
            bail!(
                "{} snapshot dropped from {previous} to {} nodes (> {MAX_SNAPSHOT_DROP_PERCENT}%)",
                parsed.source,
                parsed.nodes.len()
            );
        }
    }

    Ok(())
}

/// Remove drafts whose `(source, node_id)` has an active opt-out.
pub fn filter_optouts(
    nodes: Vec<MeshNodeDraft>,
    optouts: &HashSet<(String, String)>,
) -> Vec<MeshNodeDraft> {
    nodes
        .into_iter()
        .filter(|node| !optouts.contains(&(node.source.clone(), node.node_id.clone())))
        .collect()
}

/// Stable hash of the typed metadata. `last_seen_at` is intentionally excluded:
/// a repeated snapshot only advances the clock and must not rewrite 10k rows.
/// Recency changes are already reflected in the quantized confidence.
pub fn mesh_row_hash(node: &MeshNodeDraft) -> String {
    let fields = [
        Some(node.source.clone()),
        Some(node.node_id.clone()),
        node.node_id_native.clone(),
        node.long_name.clone(),
        node.short_name.clone(),
        node.role.clone(),
        node.hardware.clone(),
        node.firmware.clone(),
        node.region.clone(),
        node.modem_preset.clone(),
        node.radio_params.as_ref().map(|value| value.to_string()),
        node.lat.map(|value| format!("{value:.7}")),
        node.lon.map(|value| format!("{value:.7}")),
        node.altitude_m.map(|value| value.to_string()),
        node.precision_bits.map(|value| value.to_string()),
        node.battery_pct.map(|value| value.to_string()),
        node.voltage_v.map(|value| format!("{value:.3}")),
        node.snr.map(|value| format!("{value:.1}")),
        node.rssi.map(|value| value.to_string()),
        node.hops.map(|value| value.to_string()),
        node.last_position_at
            .map(|value| value.timestamp().to_string()),
        Some(format!("{:.3}", node.confidence)),
    ];
    let bytes = serde_json::to_vec(&fields).expect("canonical mesh field arrays serialize");
    hex::encode(Sha256::digest(bytes))
}

/// Parse the Meshtastic `nodes.json` object.
pub fn parse_meshtastic(body: &str, seen_at: DateTime<Utc>) -> anyhow::Result<ParsedMesh> {
    let root: Value = serde_json::from_str(body).context("Meshtastic body is not valid JSON")?;
    let object = root
        .as_object()
        .context("Meshtastic body must be an object keyed by decimal node number")?;

    let mut nodes = Vec::with_capacity(object.len());
    let mut skipped = 0;
    for (key, value) in object {
        match parse_meshtastic_node(key, value, seen_at) {
            Some(node) => nodes.push(node),
            None => skipped += 1,
        }
    }

    if nodes.is_empty() {
        bail!("Meshtastic snapshot has no valid nodes");
    }

    Ok(ParsedMesh {
        source: SOURCE_MESHTASTIC,
        nodes,
        skipped,
    })
}

fn parse_meshtastic_node(
    key: &str,
    value: &Value,
    seen_at: DateTime<Utc>,
) -> Option<MeshNodeDraft> {
    let object = value.as_object()?;
    let native: u32 = key.parse().ok()?;
    if native == 0 {
        return None;
    }

    let lat_raw = integer_field(object.get("latitude"))?;
    let lon_raw = integer_field(object.get("longitude"))?;
    if !(-900_000_000..=900_000_000).contains(&lat_raw)
        || !(-1_800_000_000..=1_800_000_000).contains(&lon_raw)
    {
        return None;
    }
    let lat = lat_raw as f64 / 10_000_000.0;
    let lon = lon_raw as f64 / 10_000_000.0;
    if lat == 0.0 && lon == 0.0 {
        return None;
    }

    let seen_by = object.get("seenBy")?.as_object()?;
    let last_seen_secs = seen_by
        .values()
        .filter_map(|value| integer_field(Some(value)))
        .max()
        .filter(|value| *value > 0)?;
    let last_seen_at = timestamp_secs(last_seen_secs)?;
    let last_position_at = object
        .get("lastMapReport")
        .and_then(|value| integer_field(Some(value)))
        .and_then(timestamp_secs);

    let precision = integer_field(object.get("precision"))
        .filter(|value| (0..=32).contains(value))
        .map(|value| value as i16);
    let altitude_m = integer_field(object.get("altitude"))
        .filter(|value| (-1000..=50_000).contains(value))
        .and_then(|value| i32::try_from(value).ok());
    let battery_pct = integer_field(object.get("batteryLevel"))
        .filter(|value| (0..=200).contains(value))
        .and_then(|value| i16::try_from(value).ok());
    let voltage_v = number_field(object.get("voltage"))
        .filter(|value| (0.0..=30.0).contains(value))
        .map(|value| round_to(value, 3));

    let mut confidence = 0.90_f32;
    if seen_at - last_seen_at > TimeDelta::hours(2) {
        confidence -= 0.20;
    }
    if last_position_at.is_none() {
        confidence -= 0.25;
    }
    if precision.is_none_or(|bits| bits < 13) {
        confidence -= 0.10;
    }
    let confidence = clamp_confidence(confidence);

    let mut node = MeshNodeDraft {
        source: SOURCE_MESHTASTIC.to_string(),
        node_id: format!("!{native:08x}"),
        node_id_native: Some(native.to_string()),
        long_name: text_field(object.get("longName"), 120),
        short_name: text_field(object.get("shortName"), 32),
        role: text_field(object.get("role"), 32),
        hardware: text_field(object.get("hwModel"), 64),
        firmware: text_field(object.get("fwVersion"), 64),
        region: text_field(object.get("region"), 32),
        modem_preset: text_field(object.get("modemPreset"), 32),
        radio_params: None,
        lat: Some(lat),
        lon: Some(lon),
        altitude_m,
        precision_bits: precision,
        battery_pct,
        voltage_v,
        snr: None,
        rssi: None,
        hops: None,
        last_seen_at,
        last_position_at,
        source_updated_at: None,
        first_seen_at: seen_at,
        raw: value.clone(),
        license: MESHTASTIC_LICENSE,
        attribution: MESHTASTIC_ATTRIBUTION,
        confidence,
        row_hash: String::new(),
    };
    node.row_hash = mesh_row_hash(&node);
    Some(node)
}

/// Parse the MeshCore `nodes` array.
pub fn parse_meshcore(body: &str, seen_at: DateTime<Utc>) -> anyhow::Result<ParsedMesh> {
    let root: Value = serde_json::from_str(body).context("MeshCore body is not valid JSON")?;
    let array = root
        .as_array()
        .context("MeshCore body must be a JSON array")?;

    let mut nodes = Vec::with_capacity(array.len());
    let mut skipped = 0;
    for value in array {
        match parse_meshcore_node(value, seen_at) {
            Ok(node) => nodes.push(node),
            Err(_) => skipped += 1,
        }
    }

    if nodes.is_empty() {
        bail!("MeshCore snapshot has no valid nodes");
    }

    Ok(ParsedMesh {
        source: SOURCE_MESHCORE,
        nodes,
        skipped,
    })
}

fn parse_meshcore_node(value: &Value, seen_at: DateTime<Utc>) -> anyhow::Result<MeshNodeDraft> {
    let object = value
        .as_object()
        .context("MeshCore node must be an object")?;
    let public_key = object
        .get("public_key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| value.len() == 64 && value.chars().all(|c| c.is_ascii_hexdigit()))
        .context("MeshCore public_key must be 64 hex characters")?
        .to_ascii_lowercase();

    let node_type = integer_field(object.get("type")).context("MeshCore type is required")?;
    let role = match node_type {
        1 => "CLIENT",
        2 => "REPEATER",
        3 => "ROOM_SERVER",
        4 => "SENSOR",
        _ => bail!("unknown MeshCore node type {node_type}"),
    };

    let long_name = object
        .get("adv_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .context("MeshCore adv_name is required")?;
    if long_name.chars().count() > 120 {
        bail!("MeshCore adv_name is longer than 120 characters");
    }

    let last_seen_at =
        parse_rfc3339(object.get("last_advert")).context("MeshCore last_advert is required")?;
    let source_updated_at = parse_rfc3339(object.get("updated_date"));

    let lat = number_field(object.get("adv_lat")).context("MeshCore adv_lat is required")?;
    let lon = number_field(object.get("adv_lon")).context("MeshCore adv_lon is required")?;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        bail!("MeshCore position is out of range");
    }
    if lat == 0.0 && lon == 0.0 {
        bail!("MeshCore position is 0,0");
    }

    let radio_params = match object.get("params") {
        None | Some(Value::Null) => None,
        Some(value) => Some(parse_radio_params(value)?),
    };

    let source = object
        .get("source")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let mut confidence = match source {
        "app" => 0.95_f32,
        "uploader" => 0.85,
        _ => 0.60,
    };
    let age = seen_at - last_seen_at;
    if age > TimeDelta::days(7) {
        confidence -= 0.20;
    }
    if age > TimeDelta::days(30) {
        confidence -= 0.40;
    }
    if age > TimeDelta::days(365) {
        confidence -= 0.20;
    }
    let confidence = clamp_confidence(confidence);

    let mut node = MeshNodeDraft {
        source: SOURCE_MESHCORE.to_string(),
        node_id: public_key.clone(),
        node_id_native: Some(public_key),
        long_name: Some(long_name.to_string()),
        short_name: None,
        role: Some(role.to_string()),
        hardware: None,
        firmware: None,
        region: None,
        modem_preset: None,
        radio_params,
        lat: Some(lat),
        lon: Some(lon),
        altitude_m: None,
        precision_bits: None,
        battery_pct: None,
        voltage_v: None,
        snr: None,
        rssi: None,
        hops: None,
        last_seen_at,
        last_position_at: Some(last_seen_at),
        source_updated_at,
        first_seen_at: seen_at,
        raw: value.clone(),
        license: MESHCORE_LICENSE,
        attribution: MESHCORE_ATTRIBUTION,
        confidence,
        row_hash: String::new(),
    };
    node.row_hash = mesh_row_hash(&node);
    Ok(node)
}

fn parse_radio_params(value: &Value) -> anyhow::Result<Value> {
    let object = value
        .as_object()
        .context("MeshCore params must be an object")?;
    let freq = number_field(object.get("freq")).context("MeshCore params.freq is required")?;
    let bw = number_field(object.get("bw")).context("MeshCore params.bw is required")?;
    let sf = integer_field(object.get("sf")).context("MeshCore params.sf is required")?;
    let cr = integer_field(object.get("cr")).context("MeshCore params.cr is required")?;

    if !(100.0..=1000.0).contains(&freq) {
        bail!("MeshCore params.freq is out of range");
    }
    if !(7.0..=500.0).contains(&bw) {
        bail!("MeshCore params.bw is out of range");
    }
    if !(5..=12).contains(&sf) {
        bail!("MeshCore params.sf is out of range");
    }
    if !(5..=8).contains(&cr) {
        bail!("MeshCore params.cr is out of range");
    }

    Ok(json!({
        "freq_mhz": freq,
        "bw_khz": bw,
        "sf": sf,
        "cr": cr,
    }))
}

fn integer_field(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    if let Some(value) = value.as_i64() {
        return Some(value);
    }
    value
        .as_f64()
        .filter(|value| value.is_finite() && value.fract() == 0.0)
        .map(|value| value as i64)
}

fn number_field(value: Option<&Value>) -> Option<f64> {
    value
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
}

fn text_field(value: Option<&Value>, max_chars: usize) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.chars().take(max_chars).collect())
}

fn timestamp_secs(value: i64) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp(value, 0)
}

fn parse_rfc3339(value: Option<&Value>) -> Option<DateTime<Utc>> {
    value
        .and_then(Value::as_str)
        .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .map(|value| value.with_timezone(&Utc))
}

fn round_to(value: f64, places: u32) -> f64 {
    let factor = 10_f64.powi(places as i32);
    (value * factor).round() / factor
}

fn clamp_confidence(value: f32) -> f32 {
    value.clamp(0.05, 1.0)
}

#[derive(Debug)]
struct FetchedMesh {
    body: Vec<u8>,
    etag: Option<String>,
    last_modified: Option<String>,
}

enum FetchOutcome {
    NotModified,
    Body(FetchedMesh),
}

#[derive(Debug)]
struct MeshFetchError {
    message: String,
    rate_limited: bool,
    retry_after: Option<String>,
}

impl MeshFetchError {
    fn plain(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            rate_limited: false,
            retry_after: None,
        }
    }
}

impl std::fmt::Display for MeshFetchError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for MeshFetchError {}

/// Build a mesh-only client that follows redirects only to the two pinned
/// public hosts. The initial URL is fixed; this guards against an upstream
/// redirect to an unrelated origin.
fn mesh_http_client(ctx: &WorkerContext) -> anyhow::Result<reqwest::Client> {
    let policy = Policy::custom(|attempt| {
        if attempt.previous().len() >= 3 {
            return attempt.stop();
        }
        let host = attempt.url().host_str();
        let allowed = host.is_some_and(|host| {
            matches!(
                host.to_ascii_lowercase().as_str(),
                "meshmap.net" | "map.meshcore.io"
            )
        });
        let secure = attempt.url().scheme() == "https";
        if allowed && secure {
            attempt.follow()
        } else {
            attempt.stop()
        }
    });

    reqwest::Client::builder()
        .user_agent(ctx.config.user_agent.as_str())
        .timeout(ctx.config.http_timeout)
        .redirect(policy)
        .build()
        .context("building the mesh HTTP client")
}

async fn fetch_mesh(
    ctx: &WorkerContext,
    url: &str,
    accept: &str,
    etag: Option<&str>,
    last_modified: Option<&str>,
    max_bytes: u64,
    timeout: Duration,
) -> anyhow::Result<FetchOutcome> {
    let client = mesh_http_client(ctx)?;
    let mut last_error = None;
    let mut last_rate_limited = false;
    let mut last_retry_after = None;

    for attempt in 1..=FETCH_ATTEMPTS {
        let mut request = client
            .get(url)
            .header(ACCEPT, accept)
            .header(ACCEPT_ENCODING, "gzip")
            .timeout(timeout);

        if let Some(etag) = etag {
            request = request.header(IF_NONE_MATCH, etag);
        }
        if let Some(last_modified) = last_modified {
            request = request.header(IF_MODIFIED_SINCE, last_modified);
        }

        match request.send().await {
            Ok(response) => {
                let status = response.status();
                if status == StatusCode::NOT_MODIFIED {
                    return Ok(FetchOutcome::NotModified);
                }

                let retry_after_header = response
                    .headers()
                    .get(RETRY_AFTER)
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_string);
                if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                    let retry_after = retry_after_header
                        .as_deref()
                        .and_then(|value| value.trim().parse::<u64>().ok());
                    let message = format!("mesh fetch returned HTTP {status}");
                    last_rate_limited = status == StatusCode::TOO_MANY_REQUESTS;
                    last_retry_after = retry_after_header;
                    last_error = Some(message);
                    if attempt < FETCH_ATTEMPTS {
                        tokio::time::sleep(retry_delay(attempt, retry_after)).await;
                    }
                    continue;
                }

                if !status.is_success() {
                    return Err(anyhow::Error::new(MeshFetchError {
                        message: format!("mesh fetch returned HTTP {status}"),
                        rate_limited: status == StatusCode::TOO_MANY_REQUESTS,
                        retry_after: retry_after_header,
                    }));
                }

                if let Some(content_type) = response
                    .headers()
                    .get(CONTENT_TYPE)
                    .and_then(|value| value.to_str().ok())
                {
                    let content_type = content_type.to_ascii_lowercase();
                    if !(content_type.starts_with("application/json")
                        || content_type.starts_with("application/msgpack"))
                    {
                        return Err(anyhow::Error::new(MeshFetchError::plain(format!(
                            "mesh fetch returned an unexpected content type {content_type:?}"
                        ))));
                    }
                }

                let etag = response
                    .headers()
                    .get(ETAG)
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_string);
                let last_modified = response
                    .headers()
                    .get(LAST_MODIFIED)
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_string);
                let body = match read_capped_body(response, max_bytes).await {
                    Ok(body) => body,
                    Err(error) => {
                        return Err(anyhow::Error::new(MeshFetchError::plain(short_error(
                            &error,
                        ))));
                    }
                };

                return Ok(FetchOutcome::Body(FetchedMesh {
                    body,
                    etag,
                    last_modified,
                }));
            }
            Err(error) => {
                last_error = Some(short_error(&anyhow::Error::new(error)));
                last_rate_limited = false;
                last_retry_after = None;
                if attempt < FETCH_ATTEMPTS {
                    tokio::time::sleep(retry_delay(attempt, None)).await;
                }
            }
        }
    }

    Err(anyhow::Error::new(MeshFetchError {
        message: format!(
            "mesh fetch failed after {FETCH_ATTEMPTS} attempts: {}",
            last_error.unwrap_or_else(|| "unknown error".to_string())
        ),
        rate_limited: last_rate_limited,
        retry_after: last_retry_after,
    }))
}

async fn read_capped_body(
    mut response: reqwest::Response,
    max_bytes: u64,
) -> anyhow::Result<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        let next_len = body.len().saturating_add(chunk.len());
        if u64::try_from(next_len).unwrap_or(u64::MAX) > max_bytes {
            bail!("mesh response exceeded the {max_bytes} byte cap");
        }
        body.extend_from_slice(&chunk);
    }
    if body.is_empty() {
        bail!("mesh response body is empty");
    }
    Ok(body)
}

fn retry_delay(attempt: usize, retry_after: Option<u64>) -> Duration {
    if let Some(seconds) = retry_after {
        return Duration::from_secs(seconds.min(30));
    }
    let seconds = 2_u64.pow(u32::try_from(attempt.saturating_sub(1)).unwrap_or(0) * 2 + 1);
    Duration::from_secs(seconds.min(30))
}

/// Run one Meshtastic poll.
pub async fn run_meshtastic(ctx: &WorkerContext) -> anyhow::Result<RunStats> {
    if !ctx.config.meshtastic_enabled {
        bail!("LIVE_MESHTASTIC_ENABLED is false; refusing to poll MeshMap.net");
    }

    let source = SOURCE_MESHTASTIC;
    let request_key = REQUEST_KEY_MESHTASTIC;
    let now = Utc::now();
    let budget = fetch_runtime::reserve_budget(&ctx.pool, source, now).await?;
    if !budget.allowed {
        tracing::info!(
            source,
            next_allowed_at = ?budget.next_allowed_at,
            "mesh budget exhausted; skipping poll"
        );
        return Ok(RunStats::default());
    }

    let optouts = load_optouts(ctx).await?;
    let state = db::load_mesh_source_state(&ctx.pool, source).await?;
    let cached = fetch_runtime::conditional_headers(&ctx.pool, source, request_key).await?;
    let etag = cached.etag.as_deref().or(state.etag.as_deref());
    let last_modified = cached
        .last_modified
        .as_deref()
        .or(state.last_modified.as_deref());

    let outcome = fetch_mesh(
        ctx,
        &ctx.config.meshtastic_url,
        "application/json",
        etag,
        last_modified,
        ctx.config.meshtastic_max_bytes,
        MESHTASTIC_TIMEOUT,
    )
    .await;

    let fetched = match outcome {
        Ok(FetchOutcome::NotModified) => {
            fetch_runtime::record_not_modified(&ctx.pool, source, request_key, now).await?;
            let previous_hash = cached_content_sha256(&ctx.pool, source, request_key)
                .await?
                .or_else(|| state.body_sha256.clone());
            db::record_mesh_source_success(
                &ctx.pool,
                source,
                cached.etag.as_deref().or(state.etag.as_deref()),
                cached
                    .last_modified
                    .as_deref()
                    .or(state.last_modified.as_deref()),
                previous_hash.as_deref(),
                state.last_item_count,
            )
            .await?;
            return Ok(RunStats::default());
        }
        Ok(FetchOutcome::Body(fetched)) => fetched,
        Err(error) => {
            record_fetch_error(ctx, source, request_key, now, &error).await;
            return Err(error);
        }
    };

    let body_sha256 = sha256_hex(&fetched.body);
    let previous_hash = cached_content_sha256(&ctx.pool, source, request_key)
        .await?
        .or_else(|| state.body_sha256.clone());
    if previous_hash.as_deref() == Some(body_sha256.as_str()) {
        // The body is unchanged but the upstream may still rotate validators.
        // Persist the freshly fetched ETag/Last-Modified through record_success
        // so fetch_cache and mesh_source_state stay aligned and the next poll
        // sends the current validators.
        let etag = fetched
            .etag
            .as_deref()
            .or(cached.etag.as_deref())
            .or(state.etag.as_deref());
        let last_modified = fetched
            .last_modified
            .as_deref()
            .or(cached.last_modified.as_deref())
            .or(state.last_modified.as_deref());
        fetch_runtime::record_success(
            &ctx.pool,
            source,
            request_key,
            now,
            etag,
            last_modified,
            &body_sha256,
        )
        .await?;
        db::record_mesh_source_success(
            &ctx.pool,
            source,
            etag,
            last_modified,
            Some(&body_sha256),
            state.last_item_count,
        )
        .await?;
        return Ok(RunStats::default());
    }

    let body = match std::str::from_utf8(&fetched.body) {
        Ok(body) => body,
        Err(error) => {
            let error = anyhow::Error::new(error).context("Meshtastic body is not UTF-8");
            record_processing_error(ctx, source, request_key, now, &error).await;
            return Err(error);
        }
    };
    let parsed = match parse_meshtastic(body, Utc::now()) {
        Ok(parsed) => parsed,
        Err(error) => {
            record_processing_error(ctx, source, request_key, now, &error).await;
            return Err(error);
        }
    };
    if let Err(error) = validate_snapshot(&parsed, state.last_item_count) {
        record_processing_error(ctx, source, request_key, now, &error).await;
        return Err(error);
    }

    let item_count = i32::try_from(parsed.total()).unwrap_or(i32::MAX);
    let drafts = filter_optouts(parsed.nodes, &optouts);
    let stats = match db::upsert_mesh_nodes(&ctx.pool, &drafts).await {
        Ok(stats) => stats,
        Err(error) => {
            record_processing_error(ctx, source, request_key, now, &error).await;
            return Err(error);
        }
    };
    if let Err(error) = prune_mesh_rows(ctx, source, MESHTASTIC_PRUNE_SECS).await {
        record_processing_error(ctx, source, request_key, now, &error).await;
        return Err(error);
    }

    if let Err(error) = db::record_mesh_source_success(
        &ctx.pool,
        source,
        fetched.etag.as_deref(),
        fetched.last_modified.as_deref(),
        Some(&body_sha256),
        Some(item_count),
    )
    .await
    {
        record_processing_error(ctx, source, request_key, now, &error).await;
        return Err(error);
    }
    fetch_runtime::record_success(
        &ctx.pool,
        source,
        request_key,
        now,
        fetched.etag.as_deref(),
        fetched.last_modified.as_deref(),
        &body_sha256,
    )
    .await?;

    Ok(stats)
}

/// Run one MeshCore poll. Refuses unless explicitly enabled.
pub async fn run_meshcore(ctx: &WorkerContext) -> anyhow::Result<RunStats> {
    if !ctx.config.meshcore_enabled {
        bail!("LIVE_MESHCORE_ENABLED is false; refusing to poll MeshCore Map");
    }

    let source = SOURCE_MESHCORE;
    let request_key = REQUEST_KEY_MESHCORE;
    let now = Utc::now();
    let budget = fetch_runtime::reserve_budget(&ctx.pool, source, now).await?;
    if !budget.allowed {
        tracing::info!(
            source,
            next_allowed_at = ?budget.next_allowed_at,
            "mesh budget exhausted; skipping poll"
        );
        return Ok(RunStats::default());
    }

    let optouts = load_optouts(ctx).await?;
    let state = db::load_mesh_source_state(&ctx.pool, source).await?;
    let cached = fetch_runtime::conditional_headers(&ctx.pool, source, request_key).await?;
    let etag = cached.etag.as_deref().or(state.etag.as_deref());
    let last_modified = cached
        .last_modified
        .as_deref()
        .or(state.last_modified.as_deref());

    let fetched = match fetch_mesh(
        ctx,
        &ctx.config.meshcore_url,
        "application/json",
        etag,
        last_modified,
        ctx.config.meshcore_max_bytes,
        MESHCORE_TIMEOUT,
    )
    .await
    {
        Ok(FetchOutcome::NotModified) => {
            fetch_runtime::record_not_modified(&ctx.pool, source, request_key, now).await?;
            let previous_hash = cached_content_sha256(&ctx.pool, source, request_key)
                .await?
                .or_else(|| state.body_sha256.clone());
            db::record_mesh_source_success(
                &ctx.pool,
                source,
                cached.etag.as_deref().or(state.etag.as_deref()),
                cached
                    .last_modified
                    .as_deref()
                    .or(state.last_modified.as_deref()),
                previous_hash.as_deref(),
                state.last_item_count,
            )
            .await?;
            return Ok(RunStats::default());
        }
        Ok(FetchOutcome::Body(fetched)) => fetched,
        Err(error) => {
            record_fetch_error(ctx, source, request_key, now, &error).await;
            return Err(error);
        }
    };

    let body_sha256 = sha256_hex(&fetched.body);
    let previous_hash = cached_content_sha256(&ctx.pool, source, request_key)
        .await?
        .or_else(|| state.body_sha256.clone());
    if previous_hash.as_deref() == Some(body_sha256.as_str()) {
        // The body is unchanged but the upstream may still rotate validators.
        // Persist the freshly fetched ETag/Last-Modified through record_success
        // so fetch_cache and mesh_source_state stay aligned and the next poll
        // sends the current validators.
        let etag = fetched
            .etag
            .as_deref()
            .or(cached.etag.as_deref())
            .or(state.etag.as_deref());
        let last_modified = fetched
            .last_modified
            .as_deref()
            .or(cached.last_modified.as_deref())
            .or(state.last_modified.as_deref());
        fetch_runtime::record_success(
            &ctx.pool,
            source,
            request_key,
            now,
            etag,
            last_modified,
            &body_sha256,
        )
        .await?;
        db::record_mesh_source_success(
            &ctx.pool,
            source,
            etag,
            last_modified,
            Some(&body_sha256),
            state.last_item_count,
        )
        .await?;
        return Ok(RunStats::default());
    }

    let body = match std::str::from_utf8(&fetched.body) {
        Ok(body) => body,
        Err(error) => {
            let error = anyhow::Error::new(error).context("MeshCore body is not UTF-8");
            record_processing_error(ctx, source, request_key, now, &error).await;
            return Err(error);
        }
    };
    let parsed = match parse_meshcore(body, Utc::now()) {
        Ok(parsed) => parsed,
        Err(error) => {
            record_processing_error(ctx, source, request_key, now, &error).await;
            return Err(error);
        }
    };
    if let Err(error) = validate_snapshot(&parsed, state.last_item_count) {
        record_processing_error(ctx, source, request_key, now, &error).await;
        return Err(error);
    }

    let item_count = i32::try_from(parsed.total()).unwrap_or(i32::MAX);
    let drafts = filter_optouts(parsed.nodes, &optouts);
    let stats = match db::upsert_mesh_nodes(&ctx.pool, &drafts).await {
        Ok(stats) => stats,
        Err(error) => {
            record_processing_error(ctx, source, request_key, now, &error).await;
            return Err(error);
        }
    };
    if let Err(error) = prune_mesh_rows(ctx, source, MESHCORE_PRUNE_SECS).await {
        record_processing_error(ctx, source, request_key, now, &error).await;
        return Err(error);
    }

    if let Err(error) = db::record_mesh_source_success(
        &ctx.pool,
        source,
        fetched.etag.as_deref(),
        fetched.last_modified.as_deref(),
        Some(&body_sha256),
        Some(item_count),
    )
    .await
    {
        record_processing_error(ctx, source, request_key, now, &error).await;
        return Err(error);
    }
    fetch_runtime::record_success(
        &ctx.pool,
        source,
        request_key,
        now,
        fetched.etag.as_deref(),
        fetched.last_modified.as_deref(),
        &body_sha256,
    )
    .await?;

    Ok(stats)
}

async fn load_optouts(ctx: &WorkerContext) -> anyhow::Result<HashSet<(String, String)>> {
    // Purge any opt-out recorded outside the admin API before loading the set.
    db::purge_active_mesh_optouts(&ctx.pool).await?;
    db::active_mesh_optouts(&ctx.pool)
        .await
        .context("loading active mesh opt-outs (fail closed)")
}

async fn prune_mesh_rows(ctx: &WorkerContext, source: &str, seconds: i64) -> anyhow::Result<()> {
    sqlx::query(
        "DELETE FROM live_mesh_nodes
         WHERE source = $1
           AND last_seen_at < now() - make_interval(secs => $2::int)",
    )
    .bind(source)
    .bind(i32::try_from(seconds).unwrap_or(i32::MAX))
    .execute(&ctx.pool)
    .await?;
    Ok(())
}

async fn record_fetch_error(
    ctx: &WorkerContext,
    source: &str,
    request_key: &str,
    now: DateTime<Utc>,
    error: &anyhow::Error,
) {
    let (message, rate_limited, retry_after) = match error.downcast_ref::<MeshFetchError>() {
        Some(fetch_error) => (
            short_error(&anyhow::anyhow!("{}", fetch_error.message)),
            fetch_error.rate_limited,
            fetch_error.retry_after.clone(),
        ),
        None => (short_error(error), false, None),
    };
    let status = if rate_limited {
        fetch_runtime::ErrorStatus::RateLimited
    } else {
        fetch_runtime::ErrorStatus::Error
    };
    let next = next_allowed_at(now, retry_after.as_deref(), DEFAULT_ERROR_BACKOFF_SECS);
    if let Err(write_error) = fetch_runtime::record_error(
        &ctx.pool,
        source,
        request_key,
        now,
        status,
        &message,
        Some(next),
    )
    .await
    {
        tracing::warn!(%write_error, source, "could not record the mesh fetch cache error");
    }
    if let Err(write_error) = db::record_mesh_source_error(&ctx.pool, source, &message).await {
        tracing::warn!(%write_error, source, "could not record the mesh source error");
    }
}

async fn record_processing_error(
    ctx: &WorkerContext,
    source: &str,
    request_key: &str,
    now: DateTime<Utc>,
    error: &anyhow::Error,
) {
    let message = short_error(error);
    let next = next_allowed_at(now, None, DEFAULT_ERROR_BACKOFF_SECS);
    if let Err(write_error) = fetch_runtime::record_error(
        &ctx.pool,
        source,
        request_key,
        now,
        fetch_runtime::ErrorStatus::Error,
        &message,
        Some(next),
    )
    .await
    {
        tracing::warn!(%write_error, source, "could not record the mesh fetch cache error");
    }
    if let Err(write_error) = db::record_mesh_source_error(&ctx.pool, source, &message).await {
        tracing::warn!(%write_error, source, "could not record the mesh source error");
    }
}

/// Hard-coded visibility windows used by the API/MVT SQL and documentation.
pub fn visible_seconds(source: &str) -> Option<i64> {
    match source {
        SOURCE_MESHTASTIC => Some(MESHTASTIC_VISIBLE_SECS),
        SOURCE_MESHCORE => Some(MESHCORE_VISIBLE_SECS),
        _ => None,
    }
}

/// The source-specific pruning window in seconds.
pub fn prune_seconds(source: &str) -> Option<i64> {
    match source {
        SOURCE_MESHTASTIC => Some(MESHTASTIC_PRUNE_SECS),
        SOURCE_MESHCORE => Some(MESHCORE_PRUNE_SECS),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility_and_prune_windows_match_the_contract() {
        assert_eq!(visible_seconds(SOURCE_MESHTASTIC), Some(28_800));
        assert_eq!(visible_seconds(SOURCE_MESHCORE), Some(2_592_000));
        assert_eq!(prune_seconds(SOURCE_MESHTASTIC), Some(86_400));
        assert_eq!(prune_seconds(SOURCE_MESHCORE), Some(7_776_000));
        assert_eq!(visible_seconds("NOPE"), None);
    }

    #[test]
    fn retry_delay_grows_and_honours_retry_after() {
        assert_eq!(retry_delay(1, None), Duration::from_secs(2));
        assert_eq!(retry_delay(2, None), Duration::from_secs(8));
        assert_eq!(retry_delay(3, None), Duration::from_secs(30));
        assert_eq!(retry_delay(1, Some(0)), Duration::from_secs(0));
        assert_eq!(retry_delay(1, Some(5)), Duration::from_secs(5));
        assert_eq!(retry_delay(1, Some(600)), Duration::from_secs(30));
    }
}
