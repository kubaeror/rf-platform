//! Cloudflare Radar worker for outage annotations, quality metrics, and HTTP
//! traffic timeseries.
//!
//! The worker is gated by `CLOUDFLARE_RADAR` (approved + enabled) and a token
//! read from `CLOUDFLARE_RADAR_API_TOKEN` by the worker entry point. A missing
//! token logs only the source key and returns `RunStats::default()` without
//! any HTTP or database domain write. Responses are parsed from an allowlist
//! of aggregate fields only: HTML is stripped from titles/descriptions,
//! contact markers (`@`) are rejected, and raw/IP/probe fields are ignored.
//! Bodies, URLs, and tokens are never stored in `fetch_cache` or logs.
//!
//! One run-level budget reservation covers all three endpoints; every HTTP
//! attempt consumes one slot of the explicit per-run `RequestCap`
//! (3 endpoints x 3 attempts). Endpoint cache keys are stable and redacted:
//! `cloudflare_radar:outages`, `cloudflare_radar:quality_iqi`, and
//! `cloudflare_radar:http_timeseries`.

use std::collections::HashSet;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache::{self, ErrorStatus, FetchOutcome};

pub const SOURCE: &str = "CLOUDFLARE_RADAR";
pub const WORKER: &str = "cloudflare-radar";
pub const DEFAULT_ENDPOINT: &str = "https://api.cloudflare.com/client/v4/radar";
pub const USER_AGENT_VALUE: &str = "rf-platform-radar/0.1";
pub const API_TOKEN_ENV: &str = "CLOUDFLARE_RADAR_API_TOKEN";
pub const MAX_BODY_BYTES: u64 = 4 * 1024 * 1024;
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// Per-run HTTP attempt cap: 3 endpoints x up to 3 attempts each.
pub const MAX_REQUESTS_PER_RUN: usize = 9;
pub const OUTAGES_PATH: &str = "/annotations/outages?format=json&dateRange=7d&limit=100";
pub const QUALITY_IQI_PATH: &str = "/quality/iqi/summary?format=json&dateRange=7d";
pub const HTTP_TIMESERIES_PATH: &str = "/http/timeseries?format=json&dateRange=7d&aggInterval=1d";
pub const CACHE_KEY_OUTAGES: &str = "cloudflare_radar:outages";
pub const CACHE_KEY_QUALITY_IQI: &str = "cloudflare_radar:quality_iqi";
pub const CACHE_KEY_HTTP_TIMESERIES: &str = "cloudflare_radar:http_timeseries";
pub const DATASET_NAME: &str = "cloudflare-radar-7d";
pub const DATASET_VERSION: &str = "7d";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_ATTEMPTS: u32 = 3;
const BACKOFF_BASE: Duration = Duration::from_secs(1);
const BACKOFF_MAX: Duration = Duration::from_secs(30);
const MAX_RETRY_AFTER_SLEEP: Duration = Duration::from_secs(5);
const MAX_TITLE_CHARS: usize = 300;
const MAX_ID_CHARS: usize = 200;
const MAX_URL_CHARS: usize = 500;

const QUALITY_METRICS: [&str; 5] = [
    "QUALITY_INDEX",
    "LATENCY_MS",
    "JITTER_MS",
    "PACKET_LOSS_PCT",
    "ANOMALY_INDEX",
];
const TIMESERIES_METRICS: [&str; 2] = ["TRAFFIC_INDEX", "OUTAGE_SIGNAL"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RadarEndpoint {
    Outages,
    QualityIqi,
    HttpTimeseries,
}

impl RadarEndpoint {
    pub const ALL: [RadarEndpoint; 3] = [
        RadarEndpoint::Outages,
        RadarEndpoint::QualityIqi,
        RadarEndpoint::HttpTimeseries,
    ];

    pub const fn cache_key(self) -> &'static str {
        match self {
            Self::Outages => CACHE_KEY_OUTAGES,
            Self::QualityIqi => CACHE_KEY_QUALITY_IQI,
            Self::HttpTimeseries => CACHE_KEY_HTTP_TIMESERIES,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Outages => "Cloudflare Radar outages",
            Self::QualityIqi => "Cloudflare Radar quality IQI",
            Self::HttpTimeseries => "Cloudflare Radar HTTP timeseries",
        }
    }

    pub const fn path(self) -> &'static str {
        match self {
            Self::Outages => OUTAGES_PATH,
            Self::QualityIqi => QUALITY_IQI_PATH,
            Self::HttpTimeseries => HTTP_TIMESERIES_PATH,
        }
    }

    pub fn url(self, base_url: &str) -> String {
        format!("{}{}", base_url.trim_end_matches('/'), self.path())
    }

    pub const fn allowed_metrics(self) -> &'static [&'static str] {
        match self {
            Self::Outages => &[],
            Self::QualityIqi => &QUALITY_METRICS,
            Self::HttpTimeseries => &TIMESERIES_METRICS,
        }
    }
}

pub fn cache_request_key(endpoint: RadarEndpoint) -> &'static str {
    endpoint.cache_key()
}

#[derive(Debug, Clone, PartialEq)]
pub struct RadarOutage {
    pub external_id: String,
    pub title: String,
    pub scope: String,
    pub country_code: Option<String>,
    pub asn: Option<i64>,
    pub city_code: Option<String>,
    pub ixp_code: Option<String>,
    pub severity: Option<String>,
    pub started_at: Option<DateTime<Utc>>,
    pub ended_at: Option<DateTime<Utc>>,
    pub detected_at: DateTime<Utc>,
    pub source_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RadarMetric {
    pub scope: String,
    pub entity_code: String,
    pub metric: String,
    pub period_start: DateTime<Utc>,
    pub period_end: DateTime<Utc>,
    pub value: f64,
    pub unit: String,
}

/// Deterministic audit hash over the changed response bodies in endpoint
/// order, domain-separated by the redacted endpoint cache key.
pub fn snapshot_sha256(bodies: &[(RadarEndpoint, &[u8])]) -> String {
    let mut hasher = Sha256::new();
    for (endpoint, body) in bodies {
        hasher.update(endpoint.cache_key().as_bytes());
        hasher.update([0u8]);
        hasher.update(body);
        hasher.update([0u8]);
    }
    hex::encode(hasher.finalize())
}

fn parse_json(bytes: &[u8]) -> Result<Value> {
    serde_json::from_slice(bytes).map_err(|_| anyhow!("response is not valid JSON"))
}

fn radar_result(root: &Value) -> Result<&Value> {
    let object = root
        .as_object()
        .ok_or_else(|| anyhow!("response must be a JSON object"))?;
    if let Some(success) = object.get("success")
        && !success.as_bool().unwrap_or(false)
    {
        bail!("response reported an unsuccessful status");
    }
    if let Some(errors) = object.get("errors").and_then(Value::as_array)
        && !errors.is_empty()
    {
        bail!("response reported errors");
    }
    let result = object
        .get("result")
        .ok_or_else(|| anyhow!("response is missing result"))?;
    if result.is_null() {
        bail!("response result is empty");
    }
    Ok(result)
}

fn value_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.trim().to_string()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn extract_string(object: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| object.get(*key).and_then(value_string))
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn valid_code(raw: &str, max_chars: usize) -> bool {
    !raw.is_empty()
        && raw.chars().count() <= max_chars
        && raw
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'.' | b'_' | b'-'))
}

fn strip_script_blocks(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    loop {
        let lower = rest.to_ascii_lowercase();
        let Some(start) = lower.find("<script").or_else(|| lower.find("<style")) else {
            output.push_str(rest);
            break;
        };
        output.push_str(&rest[..start]);
        let after = &lower[start..];
        let closing = if after.starts_with("<script") {
            "</script"
        } else {
            "</style"
        };
        if let Some(end) = after.find(closing) {
            let after_close = &rest[start + end..];
            if let Some(tag_end) = after_close.find('>') {
                rest = &after_close[tag_end + 1..];
            } else {
                break;
            }
        } else {
            break;
        }
    }
    output
}

fn strip_tags(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut in_tag = false;
    for character in input.chars() {
        match character {
            '<' => {
                in_tag = true;
                output.push(' ');
            }
            '>' if in_tag => {
                in_tag = false;
                output.push(' ');
            }
            _ if !in_tag => output.push(character),
            _ => {}
        }
    }
    output
}

fn decode_entities(input: &str) -> String {
    input
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

/// Converts source text to a bounded plain-text string. HTML tags and
/// script/style blocks are removed, entities are decoded, whitespace/control
/// characters are collapsed, contact markers (`@`) are rejected, and the
/// result is truncated to `max_chars` characters. Error messages never echo
/// the input.
pub fn sanitize_plain_text(raw: &str, max_chars: usize) -> Result<String> {
    let without_blocks = strip_script_blocks(raw);
    let without_tags = strip_tags(&without_blocks);
    let decoded = decode_entities(&without_tags);
    let cleaned: String = decoded
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.contains('@') {
        bail!("text field contains a prohibited contact marker");
    }
    if collapsed.is_empty() {
        bail!("text field is empty");
    }
    if max_chars == 0 {
        bail!("text field limit is zero");
    }
    Ok(collapsed.chars().take(max_chars).collect())
}

fn sanitize_optional_text(
    object: &Map<String, Value>,
    keys: &[&str],
    max_chars: usize,
) -> Result<Option<String>> {
    let Some(raw) = keys
        .iter()
        .find_map(|key| object.get(*key).and_then(Value::as_str).map(str::to_string))
    else {
        return Ok(None);
    };
    if raw.trim().is_empty() {
        return Ok(None);
    }
    sanitize_plain_text(&raw, max_chars).map(Some)
}

fn extract_timestamp(object: &Map<String, Value>, keys: &[&str]) -> Result<Option<DateTime<Utc>>> {
    let Some(value) = keys.iter().find_map(|key| object.get(*key)) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let raw = value
        .as_str()
        .ok_or_else(|| anyhow!("timestamp field must be a string"))?
        .trim();
    if raw.is_empty() {
        return Ok(None);
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(raw) {
        return Ok(Some(parsed.with_timezone(&Utc)));
    }
    if let Ok(date) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        return Ok(Some(date.and_hms_opt(0, 0, 0).expect("midnight").and_utc()));
    }
    bail!("timestamp field is not a valid RFC3339 date or YYYY-MM-DD date")
}

fn parse_asn_value(value: &Value) -> Result<i64> {
    let raw = match value {
        Value::Number(number) => number
            .as_i64()
            .ok_or_else(|| anyhow!("ASN must be an integer"))?,
        Value::String(text) => {
            let trimmed = text.trim();
            let digits = trimmed
                .strip_prefix("AS")
                .or_else(|| trimmed.strip_prefix("as"))
                .unwrap_or(trimmed);
            if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
                bail!("ASN must contain digits");
            }
            digits
                .parse::<i64>()
                .map_err(|_| anyhow!("ASN is out of range"))?
        }
        _ => bail!("ASN has an invalid type"),
    };
    if !(1..=4_294_967_295).contains(&raw) {
        bail!("ASN must be between 1 and 4294967295");
    }
    Ok(raw)
}

fn extract_country(object: &Map<String, Value>) -> Result<Option<String>> {
    if let Some(raw) = extract_string(object, &["country_code", "countryCode", "country"]) {
        return normalize_country(raw).map(Some);
    }
    if let Some(locations) = object.get("locations").and_then(Value::as_array)
        && locations.len() == 1
        && let Some(raw) = locations[0].as_str()
    {
        return normalize_country(raw.trim().to_string()).map(Some);
    }
    Ok(None)
}

fn normalize_country(raw: String) -> Result<String> {
    if raw.len() != 2 || !raw.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        bail!("country code must be two letters");
    }
    Ok(raw.to_ascii_uppercase())
}

fn extract_asn(object: &Map<String, Value>) -> Result<Option<i64>> {
    if let Some(value) = object.get("asn")
        && !value.is_null()
    {
        return parse_asn_value(value).map(Some);
    }
    if let Some(asns) = object.get("asns").and_then(Value::as_array)
        && let Some(first) = asns.first()
        && !first.is_null()
    {
        return parse_asn_value(first).map(Some);
    }
    Ok(None)
}

fn extract_optional_code(object: &Map<String, Value>, keys: &[&str]) -> Result<Option<String>> {
    let Some(raw) = extract_string(object, keys) else {
        return Ok(None);
    };
    if raw.contains('@') || raw.chars().any(char::is_control) {
        bail!("reference code contains a prohibited character");
    }
    if !valid_code(&raw, 120) {
        bail!("reference code has an invalid format");
    }
    Ok(Some(raw))
}

fn validate_source_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_URL_CHARS
        || !(lower.starts_with("http://") || lower.starts_with("https://"))
        || trimmed.contains('@')
        || trimmed.chars().any(|character| {
            character.is_control()
                || character.is_whitespace()
                || matches!(character, '"' | '<' | '>')
        })
    {
        bail!("source_url is not an allowed public http(s) URL");
    }
    Ok(trimmed.to_string())
}

fn parse_outage_item(item: &Value) -> Result<RadarOutage> {
    let object = item
        .as_object()
        .ok_or_else(|| anyhow!("outage entry must be an object"))?;
    let external_id = extract_string(object, &["id", "external_id", "outage_id"])
        .ok_or_else(|| anyhow!("outage entry is missing id"))?;
    if !valid_code(&external_id, MAX_ID_CHARS) {
        bail!("outage id has an invalid format");
    }

    let mut title_raw = None;
    let mut description_raw = None;
    for key in ["title", "description", "name"] {
        if let Some(raw) = object.get(key).and_then(Value::as_str) {
            if key == "description" {
                description_raw = Some(raw.to_string());
            } else if title_raw.is_none() {
                title_raw = Some(raw.to_string());
            }
        }
    }
    if let Some(raw) = object.get("description").and_then(Value::as_str)
        && description_raw.is_none()
    {
        description_raw = Some(raw.to_string());
    }
    if let Some(raw) = &description_raw {
        let _ = sanitize_plain_text(raw, MAX_TITLE_CHARS)?;
    }
    let title = match title_raw.or(description_raw) {
        Some(raw) => sanitize_plain_text(&raw, MAX_TITLE_CHARS)?,
        None => bail!("outage entry is missing a title/description"),
    };

    let country_code = extract_country(object)?;
    let asn = extract_asn(object)?;
    let scope = match extract_string(object, &["scope"]).map(|value| value.to_ascii_uppercase()) {
        Some(scope) if matches!(scope.as_str(), "COUNTRY" | "ASN") => scope,
        Some(_) => bail!("outage scope must be COUNTRY or ASN"),
        None if asn.is_some() && country_code.is_none() => "ASN".to_string(),
        None if country_code.is_some() && asn.is_none() => "COUNTRY".to_string(),
        None => bail!("outage scope is missing"),
    };
    match scope.as_str() {
        "COUNTRY" => {
            if country_code.is_none() {
                bail!("COUNTRY outage is missing country_code");
            }
            if asn.is_some() {
                bail!("COUNTRY outage must not carry an ASN");
            }
        }
        "ASN" => {
            if asn.is_none() {
                bail!("ASN outage is missing asn");
            }
        }
        _ => unreachable!(),
    }

    let city_code = extract_optional_code(object, &["city_code", "cityCode", "city"])?;
    let ixp_code = extract_optional_code(object, &["ixp_code", "ixpCode", "ixp"])?;
    let severity =
        sanitize_optional_text(object, &["severity"], 64)?.map(|value| value.to_ascii_uppercase());
    let started_at = extract_timestamp(object, &["started_at", "startDate", "start_time"])?;
    let ended_at = extract_timestamp(object, &["ended_at", "endDate", "end_time"])?;
    if let (Some(started), Some(ended)) = (started_at, ended_at)
        && ended < started
    {
        bail!("outage ended_at is before started_at");
    }
    let detected_at = extract_timestamp(
        object,
        &[
            "detected_at",
            "detectedDate",
            "detected_time",
            "created_at",
            "createdAt",
        ],
    )?
    .or(started_at)
    .ok_or_else(|| anyhow!("outage entry is missing detected_at"))?;
    let source_url = match extract_string(object, &["source_url", "url", "link"]) {
        Some(raw) => Some(validate_source_url(&raw)?),
        None => None,
    };
    Ok(RadarOutage {
        external_id,
        title,
        scope,
        country_code,
        asn,
        city_code,
        ixp_code,
        severity,
        started_at,
        ended_at,
        detected_at,
        source_url,
    })
}

/// Parses the Radar outage annotations response and keeps only allowlisted
/// fields. Unknown/raw fields are ignored.
pub fn parse_outages_body(body: &[u8]) -> Result<Vec<RadarOutage>> {
    let root = parse_json(body)?;
    let result = radar_result(&root)?;
    let items = match result {
        Value::Array(items) => items,
        Value::Object(object) => object
            .get("annotations")
            .or_else(|| object.get("outages"))
            .or_else(|| object.get("events"))
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("outage response is missing the annotations array"))?,
        _ => bail!("outage response result has an invalid shape"),
    };
    let mut outages: Vec<RadarOutage> = Vec::with_capacity(items.len());
    for item in items {
        let outage = parse_outage_item(item)?;
        if let Some(existing) = outages
            .iter_mut()
            .find(|existing| existing.external_id == outage.external_id)
        {
            *existing = outage;
        } else {
            outages.push(outage);
        }
    }
    Ok(outages)
}

fn default_unit(metric: &str) -> &'static str {
    match metric {
        "QUALITY_INDEX" => "score",
        "LATENCY_MS" | "JITTER_MS" => "ms",
        "PACKET_LOSS_PCT" | "ANOMALY_INDEX" => "percent",
        "TRAFFIC_INDEX" | "OUTAGE_SIGNAL" => "index",
        _ => "unit",
    }
}

fn parse_metric_value(value: &Value) -> Result<f64> {
    let parsed = match value {
        Value::Number(number) => number
            .as_f64()
            .ok_or_else(|| anyhow!("metric value is not finite"))?,
        Value::String(text) => text
            .trim()
            .parse::<f64>()
            .map_err(|_| anyhow!("metric value is not a number"))?,
        _ => bail!("metric value has an invalid type"),
    };
    if !parsed.is_finite() || parsed < 0.0 {
        bail!("metric value must be finite and non-negative");
    }
    Ok(parsed)
}

fn parse_metric_item(item: &Value, allowed_metrics: &[&str]) -> Result<RadarMetric> {
    let object = item
        .as_object()
        .ok_or_else(|| anyhow!("metric entry must be an object"))?;
    let metric = extract_string(object, &["metric"])
        .ok_or_else(|| anyhow!("metric entry is missing metric"))?
        .to_ascii_uppercase();
    if !allowed_metrics.contains(&metric.as_str()) {
        bail!("metric is not allowed for this endpoint");
    }
    let scope = extract_string(object, &["scope"])
        .ok_or_else(|| anyhow!("metric entry is missing scope"))?
        .to_ascii_uppercase();
    if !matches!(scope.as_str(), "COUNTRY" | "ASN") {
        bail!("metric scope must be COUNTRY or ASN");
    }
    let entity_code = if scope == "COUNTRY" {
        let raw = extract_string(
            object,
            &["entity_code", "country_code", "country", "entity"],
        )
        .ok_or_else(|| anyhow!("COUNTRY metric is missing entity_code"))?;
        normalize_country(raw)?
    } else {
        let raw = object
            .get("entity_code")
            .or_else(|| object.get("asn"))
            .or_else(|| object.get("entity"))
            .ok_or_else(|| anyhow!("ASN metric is missing entity_code"))?;
        parse_asn_value(raw)?.to_string()
    };
    let period_start = extract_timestamp(object, &["period_start", "periodStart", "start"])?
        .ok_or_else(|| anyhow!("metric entry is missing period_start"))?;
    let period_end = extract_timestamp(object, &["period_end", "periodEnd", "end"])?
        .ok_or_else(|| anyhow!("metric entry is missing period_end"))?;
    if period_end <= period_start {
        bail!("metric period_end must be after period_start");
    }
    let value = parse_metric_value(
        object
            .get("value")
            .ok_or_else(|| anyhow!("metric entry is missing value"))?,
    )?;
    let unit = match object.get("unit") {
        None | Some(Value::Null) => default_unit(&metric).to_string(),
        Some(Value::String(raw)) if raw.trim().is_empty() => default_unit(&metric).to_string(),
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.chars().count() > 32
                || trimmed.contains('@')
                || trimmed.chars().any(|character| {
                    character.is_control()
                        || !(character.is_ascii_alphanumeric()
                            || matches!(character, '_' | '-' | '.' | '/' | '%'))
                })
            {
                bail!("metric unit has an invalid format");
            }
            trimmed.to_string()
        }
        Some(_) => bail!("metric unit must be a string"),
    };
    Ok(RadarMetric {
        scope,
        entity_code,
        metric,
        period_start,
        period_end,
        value,
        unit,
    })
}

fn parse_metrics_body(body: &[u8], allowed_metrics: &[&str]) -> Result<Vec<RadarMetric>> {
    let root = parse_json(body)?;
    let result = radar_result(&root)?;
    let items = match result {
        Value::Array(items) => items,
        Value::Object(object) => object
            .get("summary")
            .or_else(|| object.get("rows"))
            .or_else(|| object.get("series"))
            .or_else(|| object.get("metrics"))
            .or_else(|| object.get("data"))
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("metric response is missing a series/rows array"))?,
        _ => bail!("metric response result has an invalid shape"),
    };
    let mut metrics: Vec<RadarMetric> = Vec::with_capacity(items.len());
    for item in items {
        let metric = parse_metric_item(item, allowed_metrics)?;
        if let Some(existing) = metrics.iter_mut().find(|existing| {
            existing.scope == metric.scope
                && existing.entity_code == metric.entity_code
                && existing.metric == metric.metric
                && existing.period_start == metric.period_start
                && existing.period_end == metric.period_end
        }) {
            *existing = metric;
        } else {
            metrics.push(metric);
        }
    }
    Ok(metrics)
}

pub fn parse_quality_body(body: &[u8]) -> Result<Vec<RadarMetric>> {
    parse_metrics_body(body, &QUALITY_METRICS)
}

pub fn parse_http_timeseries_body(body: &[u8]) -> Result<Vec<RadarMetric>> {
    parse_metrics_body(body, &TIMESERIES_METRICS)
}

fn redact_secret(message: &str, token: &str) -> String {
    let trimmed = token.trim();
    let replaced = if trimmed.is_empty() {
        message.to_string()
    } else {
        message.replace(trimmed, "[redacted]")
    };
    let cleaned: String = replaced
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .take(1000)
        .collect();
    cleaned
}

fn redact_error(error: &anyhow::Error, token: &str) -> String {
    redact_secret(&http_cache::without_url_message(error), token)
}

async fn record_error_key(
    pool: &PgPool,
    key: &str,
    now: DateTime<Utc>,
    status: ErrorStatus,
    message: &str,
    next_allowed_at: Option<DateTime<Utc>>,
    token: &str,
) {
    let safe = redact_secret(message, token);
    if let Err(error) =
        http_cache::record_error(pool, SOURCE, key, now, status, &safe, next_allowed_at).await
    {
        tracing::error!(%error, key, "Cloudflare Radar cache error write failed");
    }
}

async fn resolve_city(conn: &mut PgConnection, code: &str) -> Result<Option<i64>> {
    let matches: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM network_cities
         WHERE city_key = $1 AND active
         ORDER BY id LIMIT 2",
    )
    .bind(code)
    .fetch_all(&mut *conn)
    .await?;
    if let [id] = matches.as_slice() {
        return Ok(Some(*id));
    }
    if !matches.is_empty() {
        return Ok(None);
    }
    let matches: Vec<i64> = sqlx::query_scalar(
        "SELECT c.id
         FROM network_city_external_refs r
         JOIN network_cities c ON c.id = r.city_id AND c.active
         WHERE r.external_id = $1 AND r.ref_type = 'CITY' AND r.active
         ORDER BY c.id LIMIT 2",
    )
    .bind(code)
    .fetch_all(&mut *conn)
    .await?;
    Ok(match matches.as_slice() {
        [id] => Some(*id),
        _ => None,
    })
}

async fn resolve_ixp(conn: &mut PgConnection, code: &str) -> Result<Option<i64>> {
    let matches: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM network_ixps
         WHERE external_id = $1 AND active
         ORDER BY id LIMIT 2",
    )
    .bind(code)
    .fetch_all(&mut *conn)
    .await?;
    Ok(match matches.as_slice() {
        [id] => Some(*id),
        _ => None,
    })
}

async fn resolve_asn_country(
    conn: &mut PgConnection,
    asn: i64,
    in_scope: &HashSet<String>,
) -> Result<Option<String>> {
    let country: Option<String> = sqlx::query_scalar(
        "SELECT COALESCE(
             (SELECT a.country_code::text FROM network_asns a
              WHERE a.asn = $1 AND a.active AND a.country_code IS NOT NULL
              ORDER BY a.id LIMIT 1),
             (SELECT o.country_code::text FROM network_operators o
              WHERE o.asn = $1 AND o.active AND o.country_code IS NOT NULL
              ORDER BY o.id LIMIT 1)
         )",
    )
    .bind(asn)
    .fetch_one(&mut *conn)
    .await?;
    Ok(country.filter(|code| in_scope.contains(code)))
}

async fn has_prior_rows(pool: &PgPool, endpoint: RadarEndpoint) -> Result<bool> {
    let exists: bool = match endpoint {
        RadarEndpoint::Outages => {
            sqlx::query_scalar(
                "SELECT EXISTS(
                     SELECT 1 FROM network_outage_events
                     WHERE source_key = $1 AND active
                 )",
            )
            .bind(SOURCE)
            .fetch_one(pool)
            .await?
        }
        RadarEndpoint::QualityIqi => {
            sqlx::query_scalar(
                "SELECT EXISTS(
                     SELECT 1 FROM network_network_metrics
                     WHERE source_key = $1 AND active AND metric = ANY($2::text[])
                 )",
            )
            .bind(SOURCE)
            .bind(QUALITY_METRICS.as_slice())
            .fetch_one(pool)
            .await?
        }
        RadarEndpoint::HttpTimeseries => {
            sqlx::query_scalar(
                "SELECT EXISTS(
                     SELECT 1 FROM network_network_metrics
                     WHERE source_key = $1 AND active AND metric = ANY($2::text[])
                 )",
            )
            .bind(SOURCE)
            .bind(TIMESERIES_METRICS.as_slice())
            .fetch_one(pool)
            .await?
        }
    };
    Ok(exists)
}

struct ParsedRadar {
    outages: Option<Vec<RadarOutage>>,
    quality: Option<Vec<RadarMetric>>,
    timeseries: Option<Vec<RadarMetric>>,
}

struct PreparedOutage {
    external_id: String,
    title: String,
    scope: String,
    country_code: Option<String>,
    asn: Option<i64>,
    city_id: Option<i64>,
    ixp_id: Option<i64>,
    severity: Option<String>,
    started_at: Option<DateTime<Utc>>,
    ended_at: Option<DateTime<Utc>>,
    detected_at: DateTime<Utc>,
    source_url: Option<String>,
}

async fn write_radar_snapshot(
    pool: &PgPool,
    parsed: &ParsedRadar,
    changed: &HashSet<RadarEndpoint>,
    snapshot_hash: &str,
) -> Result<RunStats> {
    let mut tx = pool.begin().await?;
    let audit_started_at: DateTime<Utc> = sqlx::query_scalar("SELECT now()")
        .fetch_one(&mut *tx)
        .await?;
    let run_started_at: DateTime<Utc> = sqlx::query_scalar(
        "SELECT GREATEST(
             now(),
             COALESCE(
                 (SELECT max(fetched_at) FROM network_outage_events
                  WHERE source_key = $1),
                 now()
             ),
             COALESCE(
                 (SELECT max(fetched_at) FROM network_network_metrics
                  WHERE source_key = $1),
                 now()
             )
         ) + interval '1 microsecond'",
    )
    .bind(SOURCE)
    .fetch_one(&mut *tx)
    .await?;
    let in_scope: HashSet<String> =
        sqlx::query_scalar("SELECT code::text FROM geo_countries WHERE in_scope")
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .collect();

    let mut prepared_outages: Vec<PreparedOutage> = Vec::new();
    if let Some(outages) = &parsed.outages {
        let mut seen = HashSet::new();
        for outage in outages {
            if !seen.insert(outage.external_id.clone()) {
                continue;
            }
            let (country_code, asn) = match outage.scope.as_str() {
                "COUNTRY" => {
                    let Some(country) = outage.country_code.as_deref() else {
                        bail!("COUNTRY outage is missing country_code");
                    };
                    if !in_scope.contains(country) {
                        continue;
                    }
                    (Some(country.to_string()), None)
                }
                "ASN" => {
                    let Some(asn) = outage.asn else {
                        bail!("ASN outage is missing asn");
                    };
                    let country = match outage.country_code.as_deref() {
                        Some(country) if in_scope.contains(country) => Some(country.to_string()),
                        Some(_) => None,
                        None => resolve_asn_country(&mut tx, asn, &in_scope).await?,
                    };
                    (country, Some(asn))
                }
                _ => bail!("outage scope is invalid"),
            };
            let city_id = match outage.city_code.as_deref() {
                Some(code) => resolve_city(&mut tx, code).await?,
                None => None,
            };
            let ixp_id = match outage.ixp_code.as_deref() {
                Some(code) => resolve_ixp(&mut tx, code).await?,
                None => None,
            };
            prepared_outages.push(PreparedOutage {
                external_id: outage.external_id.clone(),
                title: outage.title.clone(),
                scope: outage.scope.clone(),
                country_code,
                asn,
                city_id,
                ixp_id,
                severity: outage.severity.clone(),
                started_at: outage.started_at,
                ended_at: outage.ended_at,
                detected_at: outage.detected_at,
                source_url: outage.source_url.clone(),
            });
        }
    }
    for outage in &prepared_outages {
        sqlx::query(
            "INSERT INTO network_outage_events
                 (source_key, external_id, title, scope, country_code, asn,
                  city_id, ixp_id, severity, started_at, ended_at, detected_at,
                  source_url, fetched_at, active)
             VALUES ($1, $2, $3, $4, $5::char(2), $6, $7, $8, $9, $10, $11,
                     $12, $13, $14, true)
             ON CONFLICT (source_key, external_id) DO UPDATE SET
                 title = EXCLUDED.title,
                 scope = EXCLUDED.scope,
                 country_code = EXCLUDED.country_code,
                 asn = EXCLUDED.asn,
                 city_id = EXCLUDED.city_id,
                 ixp_id = EXCLUDED.ixp_id,
                 severity = EXCLUDED.severity,
                 started_at = EXCLUDED.started_at,
                 ended_at = EXCLUDED.ended_at,
                 detected_at = EXCLUDED.detected_at,
                 source_url = EXCLUDED.source_url,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true,
                 updated_at = now()",
        )
        .bind(SOURCE)
        .bind(&outage.external_id)
        .bind(&outage.title)
        .bind(&outage.scope)
        .bind(outage.country_code.as_deref())
        .bind(outage.asn)
        .bind(outage.city_id)
        .bind(outage.ixp_id)
        .bind(outage.severity.as_deref())
        .bind(outage.started_at)
        .bind(outage.ended_at)
        .bind(outage.detected_at)
        .bind(outage.source_url.as_deref())
        .bind(run_started_at)
        .execute(&mut *tx)
        .await?;
    }

    let mut prepared_metrics: Vec<&RadarMetric> = Vec::new();
    for metrics in [&parsed.quality, &parsed.timeseries].into_iter().flatten() {
        let mut seen = HashSet::new();
        for metric in metrics {
            if metric.scope == "COUNTRY" && !in_scope.contains(&metric.entity_code) {
                continue;
            }
            if metric.scope == "ASN" {
                let asn: i64 = metric
                    .entity_code
                    .parse()
                    .map_err(|_| anyhow!("ASN metric entity_code is invalid"))?;
                if !(1..=4_294_967_295).contains(&asn) {
                    bail!("ASN metric entity_code is out of range");
                }
            }
            if !metric.value.is_finite() || metric.value < 0.0 {
                bail!("metric value must be finite and non-negative");
            }
            if metric.period_end <= metric.period_start {
                bail!("metric period_end must be after period_start");
            }
            let key = (
                metric.scope.clone(),
                metric.entity_code.clone(),
                metric.metric.clone(),
                metric.period_start,
                metric.period_end,
            );
            if seen.insert(key) {
                prepared_metrics.push(metric);
            }
        }
    }
    for metric in &prepared_metrics {
        sqlx::query(
            "INSERT INTO network_network_metrics
                 (source_key, scope, entity_code, metric, period_start, period_end,
                  value, unit, fetched_at, active)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, true)
             ON CONFLICT (source_key, scope, entity_code, metric, period_start, period_end)
             DO UPDATE SET
                 value = EXCLUDED.value,
                 unit = EXCLUDED.unit,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true,
                 updated_at = now()",
        )
        .bind(SOURCE)
        .bind(&metric.scope)
        .bind(&metric.entity_code)
        .bind(&metric.metric)
        .bind(metric.period_start)
        .bind(metric.period_end)
        .bind(metric.value)
        .bind(&metric.unit)
        .bind(run_started_at)
        .execute(&mut *tx)
        .await?;
    }

    if changed.contains(&RadarEndpoint::Outages) {
        sqlx::query(
            "UPDATE network_outage_events
             SET active = false
             WHERE source_key = $1 AND active AND fetched_at < $2",
        )
        .bind(SOURCE)
        .bind(run_started_at)
        .execute(&mut *tx)
        .await?;
    }
    if changed.contains(&RadarEndpoint::QualityIqi) {
        sqlx::query(
            "UPDATE network_network_metrics
             SET active = false
             WHERE source_key = $1 AND active AND fetched_at < $2
               AND metric = ANY($3::text[])",
        )
        .bind(SOURCE)
        .bind(run_started_at)
        .bind(QUALITY_METRICS.as_slice())
        .execute(&mut *tx)
        .await?;
    }
    if changed.contains(&RadarEndpoint::HttpTimeseries) {
        sqlx::query(
            "UPDATE network_network_metrics
             SET active = false
             WHERE source_key = $1 AND active AND fetched_at < $2
               AND metric = ANY($3::text[])",
        )
        .bind(SOURCE)
        .bind(run_started_at)
        .bind(TIMESERIES_METRICS.as_slice())
        .execute(&mut *tx)
        .await?;
    }

    let outage_count = prepared_outages.len() as i64;
    let metric_count = prepared_metrics.len() as i64;
    let record_counts = json!({
        "outage_events": outage_count,
        "metric_points": metric_count,
    });
    sqlx::query(
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, dataset_version,
              file_sha256, record_counts, status, started_at, finished_at)
         VALUES ($1, 'METRICS', $2, $3, $4, $5, 'SUCCEEDED', $6,
                 GREATEST(clock_timestamp(), $6))",
    )
    .bind(SOURCE)
    .bind(DATASET_NAME)
    .bind(DATASET_VERSION)
    .bind(snapshot_hash)
    .bind(record_counts)
    .bind(audit_started_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(RunStats {
        seen: outage_count + metric_count,
        changed: outage_count + metric_count,
        skipped: false,
    })
}

/// Runs one Cloudflare Radar refresh. Gate denial, missing token, and budget
/// denial return a skipped `RunStats` with zero HTTP and zero domain writes.
/// Any transport/HTTP/parse/processing failure records a redacted
/// per-endpoint cache error and returns `Err` without partial domain writes
/// or soft-deletes.
pub async fn run_cloudflare_radar(
    pool: &PgPool,
    client: &reqwest::Client,
    base_url: &str,
    token: &str,
) -> Result<RunStats> {
    if !http_cache::source_gate_open(pool, SOURCE).await? {
        tracing::info!(source = SOURCE, "source gate blocked");
        return Ok(RunStats {
            skipped: true,
            ..RunStats::default()
        });
    }
    let token = token.trim();
    if token.is_empty() {
        tracing::info!(
            source = SOURCE,
            "Cloudflare Radar API token is not configured; skipping"
        );
        return Ok(RunStats {
            skipped: true,
            ..RunStats::default()
        });
    }
    let now = Utc::now();
    for endpoint in RadarEndpoint::ALL {
        if http_cache::cache_backoff_active(pool, SOURCE, endpoint.cache_key(), now).await? {
            bail!(
                "Cloudflare Radar {} request is in cache backoff",
                endpoint.cache_key()
            );
        }
    }
    if !http_cache::reserve_run_budget(pool, SOURCE, now).await? {
        tracing::info!(
            source = SOURCE,
            "Cloudflare Radar budget exhausted; skipping fetch"
        );
        return Ok(RunStats {
            skipped: true,
            ..RunStats::default()
        });
    }

    let cap = http_cache::RequestCap::new(MAX_REQUESTS_PER_RUN);
    let authorization = format!("Bearer {token}");
    let headers = [("authorization", authorization.as_str())];
    let mut fetched: Vec<(RadarEndpoint, FetchOutcome)> = Vec::with_capacity(3);
    for endpoint in RadarEndpoint::ALL {
        let label = endpoint.label();
        let key = endpoint.cache_key();
        let url = endpoint.url(base_url);
        let outcome = http_cache::fetch_conditional_with_headers(
            pool,
            client,
            &cap,
            now,
            http_cache::ConditionalFetch {
                source_key: SOURCE,
                label,
                request_key: key,
                url: &url,
                user_agent: USER_AGENT_VALUE,
                max_body_bytes: MAX_BODY_BYTES,
                max_attempts: MAX_ATTEMPTS,
                backoff_base: BACKOFF_BASE,
                backoff_max: BACKOFF_MAX,
                max_retry_after_sleep: MAX_RETRY_AFTER_SLEEP,
                require_prior_for_304: true,
            },
            &headers,
        )
        .await?;
        fetched.push((endpoint, outcome));
    }

    let mut parsed = ParsedRadar {
        outages: None,
        quality: None,
        timeseries: None,
    };
    for (endpoint, outcome) in &fetched {
        let FetchOutcome::Fetched { body, .. } = outcome else {
            continue;
        };
        let result = match endpoint {
            RadarEndpoint::Outages => parse_outages_body(body).map(|outages| {
                parsed.outages = Some(outages);
            }),
            RadarEndpoint::QualityIqi => parse_quality_body(body).map(|metrics| {
                parsed.quality = Some(metrics);
            }),
            RadarEndpoint::HttpTimeseries => parse_http_timeseries_body(body).map(|metrics| {
                parsed.timeseries = Some(metrics);
            }),
        };
        if let Err(error) = result {
            let message = format!(
                "{} response rejected: {}",
                endpoint.label(),
                redact_error(&error, token)
            );
            record_error_key(
                pool,
                endpoint.cache_key(),
                now,
                ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
                token,
            )
            .await;
            bail!("{message}");
        }
    }

    let mut changed: HashSet<RadarEndpoint> = HashSet::new();
    for (endpoint, outcome) in &fetched {
        match outcome {
            FetchOutcome::Fetched { .. } => {
                changed.insert(*endpoint);
            }
            FetchOutcome::NotModified { .. } | FetchOutcome::Unchanged { .. } => {
                if !has_prior_rows(pool, *endpoint).await? {
                    let message = format!(
                        "{} returned 304/unchanged without prior rows",
                        endpoint.label()
                    );
                    record_error_key(
                        pool,
                        endpoint.cache_key(),
                        now,
                        ErrorStatus::Error,
                        &message,
                        Some(now + chrono::Duration::seconds(300)),
                        token,
                    )
                    .await;
                    bail!("{message}");
                }
            }
        }
    }

    if changed.is_empty() {
        for (endpoint, _) in &fetched {
            http_cache::record_not_modified(pool, SOURCE, endpoint.cache_key(), now).await?;
        }
        return Ok(RunStats::default());
    }

    let changed_bodies: Vec<(RadarEndpoint, &[u8])> = RadarEndpoint::ALL
        .iter()
        .filter_map(|endpoint| {
            fetched.iter().find_map(|(candidate, outcome)| {
                if candidate != endpoint {
                    return None;
                }
                match outcome {
                    FetchOutcome::Fetched { body, .. } => Some((*endpoint, body.as_slice())),
                    _ => None,
                }
            })
        })
        .collect();
    let snapshot_hash = snapshot_sha256(&changed_bodies);

    let stats = match write_radar_snapshot(pool, &parsed, &changed, &snapshot_hash).await {
        Ok(stats) => stats,
        Err(error) => {
            let message = format!(
                "Cloudflare Radar snapshot sync failed: {}",
                redact_error(&error, token)
            );
            for endpoint in &changed {
                record_error_key(
                    pool,
                    endpoint.cache_key(),
                    now,
                    ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
                    token,
                )
                .await;
            }
            return Err(anyhow!("{message}"));
        }
    };

    for (endpoint, outcome) in &fetched {
        let key = endpoint.cache_key();
        match outcome {
            FetchOutcome::Fetched {
                sha256,
                etag,
                last_modified,
                ..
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
            FetchOutcome::NotModified { .. } | FetchOutcome::Unchanged { .. } => {
                http_cache::record_not_modified(pool, SOURCE, key, now).await?;
            }
        }
    }
    Ok(stats)
}

/// Worker registration entry point. Reads the token from
/// `CLOUDFLARE_RADAR_API_TOKEN`; a missing token is logged safely (source
/// only) and returns a skipped run without HTTP.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    let base_url = policy
        .bulk_source_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_ENDPOINT);
    let token = match std::env::var(API_TOKEN_ENV) {
        Ok(value) => value,
        Err(_) => {
            tracing::info!(
                source = SOURCE,
                "Cloudflare Radar API token is not configured; skipping"
            );
            return Ok(Some(RunStats {
                skipped: true,
                ..RunStats::default()
            }));
        }
    };
    if token.trim().is_empty() {
        tracing::info!(
            source = SOURCE,
            "Cloudflare Radar API token is not configured; skipping"
        );
        return Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }));
    }
    let client = http_cache::build_http_client(USER_AGENT_VALUE, CONNECT_TIMEOUT, REQUEST_TIMEOUT)
        .context("could not build the Cloudflare Radar HTTP client")?;
    run_cloudflare_radar(pool, &client, base_url, &token)
        .await
        .map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_html_entities_and_rejects_contacts() {
        assert_eq!(
            sanitize_plain_text("<b>Hello</b> &amp; <i>world</i>", 300).unwrap(),
            "Hello & world"
        );
        assert_eq!(
            sanitize_plain_text("<script>alert(1)</script>Visible", 300).unwrap(),
            "Visible"
        );
        assert!(sanitize_plain_text("contact ops@example.invalid", 300).is_err());
        assert!(sanitize_plain_text("   ", 300).is_err());
        assert_eq!(sanitize_plain_text("abcdef", 3).unwrap(), "abc");
    }

    #[test]
    fn unit_defaults_and_snapshot_hash_are_stable() {
        assert_eq!(default_unit("LATENCY_MS"), "ms");
        assert_eq!(default_unit("ANOMALY_INDEX"), "percent");
        let first = snapshot_sha256(&[(RadarEndpoint::Outages, b"a")]);
        let second = snapshot_sha256(&[(RadarEndpoint::Outages, b"a")]);
        assert_eq!(first, second);
        assert_ne!(first, snapshot_sha256(&[(RadarEndpoint::Outages, b"b")]));
    }
}
