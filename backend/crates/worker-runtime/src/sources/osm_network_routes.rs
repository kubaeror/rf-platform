//! OpenStreetMap/Overpass submarine and terrestrial route importer (Wave 7).
//!
//! The worker runs one Europe-wide Overpass query, maps allowlisted OSM tags to
//! `network_landing_points`, `network_routes`, `network_route_segments`, and
//! `network_route_landings`, and soft-deletes only its own `OSM` rows absent
//! from a complete successful snapshot. Contact tags (`contact:*`, `phone`,
//! `email`, `website`), descriptions, notes, and people are never read or
//! stored. Source data is ODbL 1.0 with © OpenStreetMap contributors
//! attribution.
//!
//! Overpass POST is the explicit conditional-cache exception: requests never
//! send `If-None-Match`/`If-Modified-Since`; instead the response body hash is
//! stored per endpoint/query key and an identical body skips parse/upsert.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use reqwest::header::{ACCEPT_ENCODING, HeaderMap, RETRY_AFTER, USER_AGENT};
use serde_json::{Map, Value, json};
use sqlx::PgPool;

use crate::heartbeat::RunStats;
use crate::network_geo::{haversine_km, line_length_km, validate_coordinates};
use crate::run::SourcePolicy;
use crate::sources::http_cache;

pub const SOURCE: &str = "OSM";
pub const WORKER: &str = "osm-network-routes";
pub const DEFAULT_ENDPOINT: &str = "https://overpass-api.de/api/interpreter";
pub const USER_AGENT_VALUE: &str = "rf-platform-osm-network/0.1";
pub const LICENSE: &str = "ODbL-1.0";
pub const ATTRIBUTION: &str = "© OpenStreetMap contributors";
pub const EUROPE_BBOX: &str = "34.0,-25.0,72.0,45.0";
pub const OVERPASS_QUERY: &str = r#"[out:json][timeout:180];(
    way["communication"="line"](34.0,-25.0,72.0,45.0);
    relation["communication"="line"](34.0,-25.0,72.0,45.0);
    node["telecom"="cable_landing_station"](34.0,-25.0,72.0,45.0);
    way["telecom"="cable_landing_station"](34.0,-25.0,72.0,45.0);
    relation["telecom"="cable_landing_station"](34.0,-25.0,72.0,45.0);
);out body geom;"#;
pub const LANDING_SNAP_METERS: f64 = 5000.0;
pub const CITY_SNAP_METERS: f64 = 15000.0;
pub const MAX_BODY_BYTES: u64 = 32 * 1024 * 1024;
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(180);

/// Explicit per-run request cap: at most three Overpass POST attempts.
pub const MAX_REQUESTS_PER_RUN: usize = 3;
const MAX_ATTEMPTS: u32 = 3;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const BACKOFF_BASE: Duration = Duration::from_secs(1);
const BACKOFF_MAX: Duration = Duration::from_secs(30);
const MAX_RETRY_AFTER_SLEEP: Duration = Duration::from_secs(5);
const QUERY_KEY: &str = "europe";
const CONFIDENCE: &str = "MEDIUM";

/// The only OSM tags this module may read. Everything else, including
/// `contact:*`, `phone`, `email`, `website`, `description`, and `note`, is
/// ignored and can never reach a stored row.
const ALLOWED_TAGS: [&str; 14] = [
    "name",
    "ref",
    "operator",
    "communication",
    "location",
    "submarine",
    "seamark:type",
    "seamark:cable_submarine:category",
    "telecom",
    "telecom:medium",
    "capacity",
    "construction",
    "proposed",
    "disused",
];

#[derive(Debug, Clone, PartialEq)]
pub struct OsmLanding {
    pub external_id: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OsmRoute {
    pub external_id: String,
    pub name: String,
    pub route_type: String,
    pub status: String,
    pub owners: Vec<String>,
    pub length_km: Option<f64>,
    pub landings: Vec<String>,
    pub segments: Vec<OsmSegment>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OsmSegment {
    pub external_id: String,
    pub coordinates: Vec<(f64, f64)>,
    pub from_landing: Option<String>,
    pub to_landing: Option<String>,
}

/// Stable redacted endpoint alias; raw URLs/query strings never reach cache.
pub fn endpoint_alias(endpoint: &str) -> String {
    let lower = endpoint.to_ascii_lowercase();
    if lower.contains("overpass-api.de") {
        return "overpass-api-de".to_string();
    }
    if lower.contains("ovp.dresel.systems") {
        return "dresel".to_string();
    }
    if lower.contains("maps.vk.com") {
        return "vk-maps".to_string();
    }
    if lower.contains("overpass.private.coffee") {
        return "private-coffee".to_string();
    }
    let hash = http_cache::sha256_hex(endpoint.as_bytes());
    let prefix = if is_loopback_endpoint(endpoint) {
        "mock"
    } else {
        "endpoint"
    };
    format!("{prefix}-{}", &hash[..8])
}

/// Stable per-query/per-endpoint redacted cache key:
/// `osm-network-routes:overpass:europe:{endpoint_alias}`.
pub fn cache_request_key(endpoint: &str) -> String {
    http_cache::redacted_key(
        "osm-network-routes",
        &["overpass", QUERY_KEY, &endpoint_alias(endpoint)],
    )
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

fn valid_lon_lat(lon: f64, lat: f64) -> bool {
    lon.is_finite()
        && lat.is_finite()
        && (-180.0..=180.0).contains(&lon)
        && (-90.0..=90.0).contains(&lat)
}

fn json_number(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64)
}

fn element_identity(element: &Value) -> Option<(&str, i64)> {
    let object = element.as_object()?;
    let kind = object.get("type").and_then(Value::as_str)?;
    if !matches!(kind, "node" | "way" | "relation") {
        return None;
    }
    let id = match object.get("id")? {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().and_then(|value| i64::try_from(value).ok()))?,
        Value::String(text) => text.trim().parse::<i64>().ok()?,
        _ => return None,
    };
    Some((kind, id))
}

fn tag_value(tags: Option<&Map<String, Value>>, key: &str) -> Option<String> {
    if !ALLOWED_TAGS.contains(&key) {
        return None;
    }
    let value = tags?.get(key)?;
    match value {
        Value::String(text) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(value) => Some(value.to_string()),
        _ => None,
    }
}

fn overpass_point(value: &Value) -> Option<(f64, f64)> {
    let object = value.as_object()?;
    let lat = object.get("lat").and_then(Value::as_f64)?;
    let lon = object.get("lon").and_then(Value::as_f64)?;
    valid_lon_lat(lon, lat).then_some((lon, lat))
}

fn parse_geometry_line(value: &Value) -> Option<Vec<(f64, f64)>> {
    let array = value.as_array()?;
    if array.len() < 2 {
        return None;
    }
    let mut points = Vec::with_capacity(array.len());
    for item in array {
        points.push(overpass_point(item)?);
    }
    Some(points)
}

fn collect_member_geometries(element: &Value, points: &mut Vec<(f64, f64)>) -> bool {
    let Some(members) = element.get("members").and_then(Value::as_array) else {
        return true;
    };
    for member in members {
        let Some(geometry) = member.get("geometry") else {
            continue;
        };
        if geometry.is_null() {
            continue;
        }
        let Some(array) = geometry.as_array() else {
            return false;
        };
        for item in array {
            let Some(point) = overpass_point(item) else {
                return false;
            };
            points.push(point);
        }
    }
    true
}

fn element_landing_point(element: &Value) -> Option<(f64, f64)> {
    if let (Some(lat), Some(lon)) = (
        json_number(element.get("lat")),
        json_number(element.get("lon")),
    ) {
        return valid_lon_lat(lon, lat).then_some((lon, lat));
    }
    if let Some(center) = element.get("center")
        && let Some(point) = overpass_point(center)
    {
        return Some(point);
    }
    let mut points = Vec::new();
    if let Some(geometry) = element.get("geometry")
        && !geometry.is_null()
    {
        let array = geometry.as_array()?;
        for item in array {
            points.push(overpass_point(item)?);
        }
    }
    if !collect_member_geometries(element, &mut points) || points.is_empty() {
        return None;
    }
    let count = points.len() as f64;
    let lon = points.iter().map(|(lon, _)| lon).sum::<f64>() / count;
    let lat = points.iter().map(|(_, lat)| lat).sum::<f64>() / count;
    valid_lon_lat(lon, lat).then_some((lon, lat))
}

fn sanitize_owner_entries<'a>(entries: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut owners = Vec::new();
    let mut seen = HashSet::new();
    for entry in entries {
        for raw in entry.split(';') {
            let trimmed = raw.trim();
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

fn normalize_owner_vec(values: &[String]) -> Vec<String> {
    sanitize_owner_entries(values.iter().map(String::as_str))
}

fn nearest_landing(landings: &[OsmLanding], point: (f64, f64)) -> Option<String> {
    let mut best: Option<(f64, &str)> = None;
    for landing in landings {
        let distance_m = haversine_km(point, (landing.lon, landing.lat)) * 1000.0;
        if distance_m <= LANDING_SNAP_METERS && best.is_none_or(|(current, _)| distance_m < current)
        {
            best = Some((distance_m, landing.external_id.as_str()));
        }
    }
    best.map(|(_, external_id)| external_id.to_string())
}

pub fn parse_overpass(body: &serde_json::Value) -> Result<(Vec<OsmLanding>, Vec<OsmRoute>)> {
    let object = body
        .as_object()
        .context("OSM Overpass response must be a JSON object")?;
    if let Some(remark) = object
        .get("remark")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|remark| !remark.is_empty())
    {
        bail!("OSM Overpass remark: {remark}");
    }
    let elements = object
        .get("elements")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("OSM Overpass response is missing elements"))?;
    if elements.is_empty() {
        bail!("OSM Overpass response contains no elements");
    }

    let mut landings = Vec::new();
    let mut seen_landings = HashSet::new();
    for element in elements {
        let Some((kind, id)) = element_identity(element) else {
            continue;
        };
        let tags = element.get("tags").and_then(Value::as_object);
        if tag_value(tags, "telecom").as_deref() != Some("cable_landing_station") {
            continue;
        }
        let Some((lon, lat)) = element_landing_point(element) else {
            continue;
        };
        let external_id = format!("osm:{kind}/{id}");
        if !seen_landings.insert(external_id.clone()) {
            continue;
        }
        let name = tag_value(tags, "name").unwrap_or_else(|| format!("OSM landing {kind}/{id}"));
        landings.push(OsmLanding {
            external_id,
            name,
            lat,
            lon,
        });
    }

    let mut routes = Vec::new();
    let mut seen_routes = HashSet::new();
    for element in elements {
        let Some((kind, id)) = element_identity(element) else {
            continue;
        };
        let tags = element.get("tags").and_then(Value::as_object);
        if tag_value(tags, "communication").as_deref() != Some("line") {
            continue;
        }
        let external_id = format!("osm:{kind}/{id}");
        if !seen_routes.insert(external_id.clone()) {
            continue;
        }

        let mut coordinates_lines: Vec<Vec<(f64, f64)>> = Vec::new();
        match kind {
            "way" => {
                if let Some(geometry) = element.get("geometry")
                    && let Some(line) = parse_geometry_line(geometry)
                {
                    coordinates_lines.push(line);
                }
            }
            "relation" => {
                if let Some(members) = element.get("members").and_then(Value::as_array) {
                    for member in members {
                        let Some(geometry) = member.get("geometry") else {
                            continue;
                        };
                        if let Some(line) = parse_geometry_line(geometry) {
                            coordinates_lines.push(line);
                        }
                    }
                }
            }
            _ => {}
        }
        if coordinates_lines.is_empty() {
            continue;
        }

        let route_type = if tag_value(tags, "submarine").as_deref() == Some("yes")
            || tag_value(tags, "location").as_deref() == Some("underwater")
            || tag_value(tags, "seamark:type").as_deref() == Some("cable_submarine")
        {
            "SUBMARINE_CABLE".to_string()
        } else {
            "TERRESTRIAL_FIBER".to_string()
        };
        let status = if tag_value(tags, "disused").as_deref() == Some("yes") {
            "DECOMMISSIONED".to_string()
        } else if tag_value(tags, "construction").is_some() {
            "UNDER_CONSTRUCTION".to_string()
        } else if tag_value(tags, "proposed").is_some() {
            "PLANNED".to_string()
        } else {
            "ACTIVE".to_string()
        };
        let name = tag_value(tags, "name")
            .or_else(|| tag_value(tags, "ref"))
            .unwrap_or_else(|| format!("OSM route {kind}/{id}"));
        let owners = tag_value(tags, "operator")
            .map(|operator| sanitize_owner_entries([operator.as_str()]))
            .unwrap_or_default();

        let mut segments = Vec::new();
        for (index, coordinates) in coordinates_lines.into_iter().enumerate() {
            let from_landing = nearest_landing(&landings, coordinates[0]);
            let to_landing =
                nearest_landing(&landings, *coordinates.last().expect("line has 2 points"));
            segments.push(OsmSegment {
                external_id: format!("{external_id}:{index}"),
                coordinates,
                from_landing,
                to_landing,
            });
        }
        let length_km = Some(
            segments
                .iter()
                .map(|segment| line_length_km(&segment.coordinates))
                .sum::<f64>(),
        );
        let mut route_landings = Vec::new();
        let mut seen_route_landings = HashSet::new();
        for segment in &segments {
            for landing in [&segment.from_landing, &segment.to_landing]
                .into_iter()
                .flatten()
            {
                if seen_route_landings.insert(landing.clone()) {
                    route_landings.push(landing.clone());
                }
            }
        }

        routes.push(OsmRoute {
            external_id,
            name,
            route_type,
            status,
            owners,
            length_km,
            landings: route_landings,
            segments,
        });
    }

    Ok((landings, routes))
}

enum FetchFailure {
    Retryable {
        message: String,
        retry_after: Option<Duration>,
        rate_limited: bool,
    },
    Fatal(String),
}

enum PostOutcome {
    NotModified,
    Fetched { body: Vec<u8>, sha256: String },
}

enum OverpassOutcome {
    Backoff,
    NotModified,
    Fetched {
        body: Vec<u8>,
        sha256: String,
        unchanged: bool,
    },
}

fn retry_after_duration(headers: &HeaderMap, now: DateTime<Utc>) -> Option<Duration> {
    let raw = headers.get(RETRY_AFTER)?.to_str().ok()?;
    let retry_at = fetch_runtime::policy::parse_retry_after(Some(raw), now)?;
    (retry_at - now).to_std().ok()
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

async fn post_overpass_once(
    client: &reqwest::Client,
    endpoint: &str,
    now: DateTime<Utc>,
) -> std::result::Result<PostOutcome, FetchFailure> {
    let response = client
        .post(endpoint)
        .header(USER_AGENT, USER_AGENT_VALUE)
        .header(ACCEPT_ENCODING, "gzip")
        .timeout(REQUEST_TIMEOUT)
        .form(&[("data", OVERPASS_QUERY)])
        .send()
        .await
        .map_err(|error| FetchFailure::Retryable {
            message: format!(
                "OSM Overpass request failed: {}",
                http_cache::without_url_message(&anyhow::Error::new(error))
            ),
            retry_after: None,
            rate_limited: false,
        })?;

    let status = response.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(PostOutcome::NotModified);
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(FetchFailure::Retryable {
            message: "OSM Overpass request failed: HTTP 429 Too Many Requests".to_string(),
            retry_after: retry_after_duration(response.headers(), now),
            rate_limited: true,
        });
    }
    if status.is_server_error() {
        return Err(FetchFailure::Retryable {
            message: format!("OSM Overpass request failed: HTTP {status}"),
            retry_after: retry_after_duration(response.headers(), now),
            rate_limited: false,
        });
    }
    if !status.is_success() {
        return Err(FetchFailure::Fatal(format!(
            "OSM Overpass request failed: HTTP {status}"
        )));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        return Err(FetchFailure::Fatal(
            "OSM Overpass response exceeds the size limit".to_string(),
        ));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|error| FetchFailure::Retryable {
            message: format!(
                "OSM Overpass body read failed: {}",
                http_cache::without_url_message(&anyhow::Error::new(error))
            ),
            retry_after: None,
            rate_limited: false,
        })?;
    if bytes.len() as u64 > MAX_BODY_BYTES {
        return Err(FetchFailure::Fatal(
            "OSM Overpass response exceeds the size limit".to_string(),
        ));
    }
    let body = bytes.to_vec();
    let sha256 = http_cache::sha256_hex(&body);
    Ok(PostOutcome::Fetched { body, sha256 })
}

async fn fetch_overpass(
    pool: &PgPool,
    client: &reqwest::Client,
    endpoint: &str,
    request_key: &str,
    now: DateTime<Utc>,
    cap: &http_cache::RequestCap,
) -> Result<OverpassOutcome> {
    if http_cache::cache_backoff_active(pool, SOURCE, request_key, now).await? {
        return Ok(OverpassOutcome::Backoff);
    }
    let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, request_key).await?;
    let mut last_error = String::new();
    let mut last_retry_after: Option<Duration> = None;
    let mut last_rate_limited = false;

    for attempt in 0..MAX_ATTEMPTS {
        http_cache::acquire_request_slot(cap, pool, SOURCE, request_key, now).await?;
        match post_overpass_once(client, endpoint, now).await {
            Ok(PostOutcome::NotModified) => return Ok(OverpassOutcome::NotModified),
            Ok(PostOutcome::Fetched { body, sha256 }) => {
                let unchanged = previous_hash.as_deref() == Some(sha256.as_str());
                return Ok(OverpassOutcome::Fetched {
                    body,
                    sha256,
                    unchanged,
                });
            }
            Err(FetchFailure::Fatal(message)) => {
                http_cache::log_record_error(
                    pool,
                    SOURCE,
                    request_key,
                    now,
                    http_cache::ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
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
                        let next = now
                            + chrono::Duration::from_std(retry_after)
                                .unwrap_or_else(|_| chrono::Duration::seconds(60));
                        let message = format!(
                            "{last_error} (Retry-After {}s; the worker retries hourly)",
                            retry_after.as_secs()
                        );
                        http_cache::log_record_error(
                            pool,
                            SOURCE,
                            request_key,
                            now,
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
                    if is_loopback_endpoint(endpoint) {
                        Duration::ZERO
                    } else {
                        retry_after
                    }
                } else {
                    retry_delay(endpoint, attempt)
                };
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
            }
        }
    }

    let message =
        format!("OSM Overpass request failed after {MAX_ATTEMPTS} attempts: {last_error}");
    let next = now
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
        pool,
        SOURCE,
        request_key,
        now,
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

pub async fn run_osm_network_routes(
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
        tracing::info!(source = SOURCE, "OSM route budget exhausted; skipping run");
        return Ok(RunStats::default());
    }
    let request_key = cache_request_key(endpoint);
    let cap = http_cache::RequestCap::new(MAX_REQUESTS_PER_RUN);
    let outcome = fetch_overpass(pool, client, endpoint, &request_key, now, &cap).await?;
    match outcome {
        OverpassOutcome::Backoff => {
            tracing::info!(request_key = %request_key, "OSM Overpass request is in cache backoff");
            Ok(RunStats::default())
        }
        OverpassOutcome::NotModified => {
            http_cache::record_not_modified(pool, SOURCE, &request_key, now).await?;
            Ok(RunStats::default())
        }
        OverpassOutcome::Fetched {
            body,
            sha256,
            unchanged,
        } => {
            if unchanged {
                http_cache::record_success(pool, SOURCE, &request_key, now, None, None, &sha256)
                    .await?;
                tracing::info!("OSM Overpass content unchanged; skipping parse/upsert");
                return Ok(RunStats::default());
            }
            let parsed = async {
                let value: Value = serde_json::from_slice(&body)
                    .context("OSM Overpass response is not valid JSON")?;
                parse_overpass(&value)
            }
            .await;
            let (landings, routes) = match parsed {
                Ok(parsed) => parsed,
                Err(error) => {
                    let message = format!(
                        "OSM Overpass response rejected: {}",
                        http_cache::without_url_message(&error)
                    );
                    http_cache::log_record_error(
                        pool,
                        SOURCE,
                        &request_key,
                        now,
                        http_cache::ErrorStatus::Error,
                        &message,
                        Some(now + chrono::Duration::seconds(300)),
                    )
                    .await;
                    bail!("{message}");
                }
            };
            if landings.is_empty() && routes.is_empty() {
                let message =
                    "OSM Overpass response contains no usable landings or routes".to_string();
                http_cache::log_record_error(
                    pool,
                    SOURCE,
                    &request_key,
                    now,
                    http_cache::ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
                bail!("{message}");
            }
            let stats = match run_osm_network_routes_with_data(pool, &landings, &routes, now).await
            {
                Ok(stats) => stats,
                Err(error) => {
                    let message = format!(
                        "OSM route snapshot sync failed: {}",
                        http_cache::without_url_message(&error)
                    );
                    http_cache::log_record_error(
                        pool,
                        SOURCE,
                        &request_key,
                        now,
                        http_cache::ErrorStatus::Error,
                        &message,
                        Some(now + chrono::Duration::seconds(300)),
                    )
                    .await;
                    return Err(error);
                }
            };
            http_cache::record_success(pool, SOURCE, &request_key, now, None, None, &sha256)
                .await?;
            Ok(stats)
        }
    }
}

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

pub async fn run_osm_network_routes_with_data(
    pool: &PgPool,
    landings: &[OsmLanding],
    routes: &[OsmRoute],
    fetched_at: DateTime<Utc>,
) -> Result<RunStats> {
    if !http_cache::source_gate_open(pool, SOURCE).await? {
        tracing::info!(source = SOURCE, "source gate blocked");
        return Ok(RunStats::default());
    }
    let mut tx = pool.begin().await?;
    let mut seen_landings = HashSet::new();
    let unique_landings: Vec<&OsmLanding> = landings
        .iter()
        .filter(|landing| {
            valid_lon_lat(landing.lon, landing.lat)
                && !landing.external_id.trim().is_empty()
                && seen_landings.insert(landing.external_id.clone())
        })
        .collect();
    let mut seen_routes = HashSet::new();
    let unique_routes: Vec<&OsmRoute> = routes
        .iter()
        .filter(|route| {
            !route.external_id.trim().is_empty() && seen_routes.insert(route.external_id.clone())
        })
        .collect();

    for landing in &unique_landings {
        let name = {
            let trimmed = landing.name.trim();
            if trimmed.is_empty() {
                format!("OSM landing {}", landing.external_id)
            } else {
                trimmed.to_string()
            }
        };
        let city: Option<(i64, String, String)> = sqlx::query_as(
            "SELECT c.id, c.name, c.country_code::text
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
        .bind(landing.lon)
        .bind(landing.lat)
        .bind(LANDING_SNAP_METERS)
        .fetch_optional(&mut *tx)
        .await?;
        let (city_id, city_name, country_code, scope, external_code, external_name) = match city {
            Some((id, name, country)) => (
                Some(id),
                Some(name),
                Some(country),
                "EUROPE",
                None::<String>,
                None::<String>,
            ),
            None => (
                None,
                None,
                None,
                "EXTERNAL",
                Some("XX".to_string()),
                Some("Unknown".to_string()),
            ),
        };
        sqlx::query(
            "INSERT INTO network_landing_points
                 (source_key, external_id, name, city_id, city_name, country_code,
                  scope, external_country_code, external_country_name, location,
                  location_precision, status, fetched_at, active)
             VALUES ($1, $2, $3, $4, $5, $6::char(2), $7, $8::char(2), $9,
                     ST_SetSRID(ST_MakePoint($10, $11), 4326)::geography,
                     'EXACT_PUBLIC', 'ACTIVE', $12, true)
             ON CONFLICT (source_key, external_id) DO UPDATE SET
                 name = EXCLUDED.name,
                 city_id = EXCLUDED.city_id,
                 city_name = EXCLUDED.city_name,
                 country_code = EXCLUDED.country_code,
                 scope = EXCLUDED.scope,
                 external_country_code = EXCLUDED.external_country_code,
                 external_country_name = EXCLUDED.external_country_name,
                 location = EXCLUDED.location,
                 location_precision = EXCLUDED.location_precision,
                 status = EXCLUDED.status,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true",
        )
        .bind(SOURCE)
        .bind(&landing.external_id)
        .bind(&name)
        .bind(city_id)
        .bind(&city_name)
        .bind(&country_code)
        .bind(scope)
        .bind(&external_code)
        .bind(&external_name)
        .bind(landing.lon)
        .bind(landing.lat)
        .bind(fetched_at)
        .execute(&mut *tx)
        .await?;
    }

    type LandingRow = (String, i64, Option<String>);
    let landing_rows: Vec<LandingRow> = sqlx::query_as(
        "SELECT external_id, id, country_code::text
         FROM network_landing_points
         WHERE source_key = $1 AND active",
    )
    .bind(SOURCE)
    .fetch_all(&mut *tx)
    .await?;
    let landing_map: HashMap<String, (i64, Option<String>)> = landing_rows
        .into_iter()
        .map(|(external_id, id, country)| (external_id, (id, country)))
        .collect();

    let mut rejected_segments = 0_i64;
    for route in &unique_routes {
        let name = {
            let trimmed = route.name.trim();
            if trimmed.is_empty() {
                format!("OSM route {}", route.external_id)
            } else {
                trimmed.to_string()
            }
        };
        let route_type = match route.route_type.as_str() {
            "SUBMARINE_CABLE" => "SUBMARINE_CABLE",
            _ => "TERRESTRIAL_FIBER",
        };
        let status = match route.status.as_str() {
            "ACTIVE" | "PLANNED" | "UNDER_CONSTRUCTION" | "DECOMMISSIONED" | "UNKNOWN" => {
                route.status.as_str()
            }
            _ => "UNKNOWN",
        };
        let owners = normalize_owner_vec(&route.owners);
        let length_km = route
            .length_km
            .filter(|value| value.is_finite() && *value >= 0.0);
        let route_id: i64 = sqlx::query_scalar(
            "INSERT INTO network_routes
                 (source_key, external_id, name, normalized_name, route_type, status,
                  cross_border, owners, length_km, capacity_gbps, fiber_pairs, rfs_year,
                  confidence, fetched_at, active)
             VALUES ($1, $2, $3, rf_unaccent(lower($3)), $4, $5, false, $6, $7,
                     NULL, NULL, NULL, $8, $9, true)
             ON CONFLICT (source_key, external_id) DO UPDATE SET
                 name = EXCLUDED.name,
                 normalized_name = EXCLUDED.normalized_name,
                 route_type = EXCLUDED.route_type,
                 status = EXCLUDED.status,
                 owners = EXCLUDED.owners,
                 length_km = EXCLUDED.length_km,
                 capacity_gbps = NULL,
                 fiber_pairs = NULL,
                 rfs_year = NULL,
                 confidence = EXCLUDED.confidence,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true
             RETURNING id",
        )
        .bind(SOURCE)
        .bind(&route.external_id)
        .bind(&name)
        .bind(route_type)
        .bind(status)
        .bind(&owners)
        .bind(length_km)
        .bind(CONFIDENCE)
        .bind(fetched_at)
        .fetch_one(&mut *tx)
        .await?;

        let mut route_landing_ids: Vec<i64> = Vec::new();
        let mut seen_route_landings = HashSet::new();
        for landing_id in route
            .landings
            .iter()
            .filter_map(|external_id| landing_map.get(external_id).map(|(id, _)| *id))
        {
            if seen_route_landings.insert(landing_id) {
                route_landing_ids.push(landing_id);
            }
        }
        let mut matched_segments = 0_i64;
        for (index, segment) in route.segments.iter().enumerate() {
            if validate_coordinates(&segment.coordinates).is_err() {
                rejected_segments += 1;
                continue;
            }
            let first = segment.coordinates[0];
            let last = *segment
                .coordinates
                .last()
                .expect("validated line has an end");
            let from_landing = segment
                .from_landing
                .as_deref()
                .and_then(|external_id| landing_map.get(external_id))
                .map(|(id, country)| (*id, country.clone()));
            let to_landing = segment
                .to_landing
                .as_deref()
                .and_then(|external_id| landing_map.get(external_id))
                .map(|(id, country)| (*id, country.clone()));
            let from_city = nearest_city(&mut tx, first).await?;
            let to_city = nearest_city(&mut tx, last).await?;
            if from_city.is_none()
                && to_city.is_none()
                && from_landing.is_none()
                && to_landing.is_none()
            {
                rejected_segments += 1;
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
            let segment_external_id = {
                let trimmed = segment.external_id.trim();
                if trimmed.is_empty() {
                    format!("{}:{index}", route.external_id)
                } else {
                    trimmed.to_string()
                }
            };
            let coordinates: Vec<Value> = segment
                .coordinates
                .iter()
                .map(|(lon, lat)| json!([lon, lat]))
                .collect();
            let geometry = serde_json::to_string(&json!({
                "type": "LineString",
                "coordinates": coordinates,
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
            .execute(&mut *tx)
            .await?;
            matched_segments += 1;
            for landing_id in [
                from_landing.as_ref().map(|(id, _)| *id),
                to_landing.as_ref().map(|(id, _)| *id),
            ]
            .into_iter()
            .flatten()
            {
                if seen_route_landings.insert(landing_id) {
                    route_landing_ids.push(landing_id);
                }
            }
        }
        if matched_segments == 0 {
            tracing::warn!(
                route = %route.external_id,
                "OSM route has no usable segments after endpoint matching"
            );
        }
        sqlx::query(
            "DELETE FROM network_route_landings
             WHERE route_id = $1 AND source_key = $2",
        )
        .bind(route_id)
        .bind(SOURCE)
        .execute(&mut *tx)
        .await?;
        for (sequence, landing_id) in route_landing_ids.into_iter().enumerate() {
            sqlx::query(
                "INSERT INTO network_route_landings
                     (route_id, landing_id, source_key, sequence, active, fetched_at)
                 VALUES ($1, $2, $3, $4, true, $5)",
            )
            .bind(route_id)
            .bind(landing_id)
            .bind(SOURCE)
            .bind(i16::try_from(sequence).unwrap_or(i16::MAX))
            .bind(fetched_at)
            .execute(&mut *tx)
            .await?;
        }
    }

    sqlx::query(
        "UPDATE network_landing_points
         SET active = false
         WHERE source_key = $1 AND active AND fetched_at < $2",
    )
    .bind(SOURCE)
    .bind(fetched_at)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE network_routes
         SET active = false
         WHERE source_key = $1 AND active AND fetched_at < $2",
    )
    .bind(SOURCE)
    .bind(fetched_at)
    .execute(&mut *tx)
    .await?;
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
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE network_route_landings rl
         SET active = false
         FROM network_routes r
         WHERE rl.route_id = r.id
           AND rl.source_key = $1
           AND r.source_key = $1
           AND NOT r.active
           AND rl.active",
    )
    .bind(SOURCE)
    .execute(&mut *tx)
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
    .execute(&mut *tx)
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
    .bind(fetched_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    if rejected_segments > 0 {
        tracing::info!(
            rejected = rejected_segments,
            "OSM segments rejected without endpoints"
        );
    }
    let seen = (unique_landings.len() + unique_routes.len()) as i64;
    Ok(RunStats {
        seen,
        changed: seen,
        skipped: false,
    })
}

pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    let endpoint = policy
        .bulk_source_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_ENDPOINT);
    let client = http_cache::build_http_client(USER_AGENT_VALUE, CONNECT_TIMEOUT, REQUEST_TIMEOUT)?;
    run_osm_network_routes(pool, &client, endpoint)
        .await
        .map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_parses_landings_routes_and_drops_contact_fields() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/osm_network_routes/europe_overpass.json"
        ))
        .unwrap();
        let (landings, routes) = parse_overpass(&fixture).unwrap();
        assert_eq!(landings.len(), 2);
        assert_eq!(landings[0].external_id, "osm:node/101");
        assert_eq!(landings[0].name, "Synthetic Landing North");
        assert_eq!(landings[1].external_id, "osm:node/102");
        assert!(
            routes
                .iter()
                .any(|route| route.external_id == "osm:way/201")
        );
        let relation = routes
            .iter()
            .find(|route| route.external_id == "osm:relation/301")
            .expect("relation route");
        assert_eq!(relation.segments.len(), 2);
        assert_eq!(relation.segments[0].external_id, "osm:relation/301:0");
        assert_eq!(relation.segments[1].external_id, "osm:relation/301:1");
        assert_eq!(relation.status, "PLANNED");
        assert_eq!(relation.route_type, "SUBMARINE_CABLE");
        let way = routes
            .iter()
            .find(|route| route.external_id == "osm:way/201")
            .unwrap();
        assert_eq!(way.route_type, "SUBMARINE_CABLE");
        assert_eq!(way.status, "ACTIVE");
        assert_eq!(way.owners, vec!["Synthetic Telco", "Another Telco"]);
        assert!(way.length_km.is_some_and(|length| length > 0.0));
        assert_eq!(
            way.segments[0].from_landing.as_deref(),
            Some("osm:node/101")
        );
        assert_eq!(way.segments[0].to_landing.as_deref(), Some("osm:node/102"));
        assert!(
            !routes
                .iter()
                .any(|route| route.external_id == "osm:way/204")
        );
        assert!(
            !routes
                .iter()
                .any(|route| route.external_id == "osm:way/205")
        );
        let debug = format!("{landings:?}{routes:?}");
        for forbidden in ["secret@example.test", "+48000", "secret.example.test"] {
            assert!(!debug.contains(forbidden), "contact leaked: {forbidden}");
        }
    }

    #[test]
    fn status_and_route_type_variants_map_exactly() {
        let value = serde_json::json!({
            "elements": [
                {"type":"way","id":1,"tags":{"communication":"line","disused":"yes"},"geometry":[{"lat":54.0,"lon":18.0},{"lat":54.1,"lon":18.1}]},
                {"type":"way","id":2,"tags":{"communication":"line","construction":"yes"},"geometry":[{"lat":54.0,"lon":18.0},{"lat":54.1,"lon":18.1}]},
                {"type":"way","id":3,"tags":{"communication":"line","proposed":"yes","seamark:type":"cable_submarine"},"geometry":[{"lat":54.0,"lon":18.0},{"lat":54.1,"lon":18.1}]},
                {"type":"way","id":4,"tags":{"communication":"line","submarine":"yes"},"geometry":[{"lat":54.0,"lon":18.0},{"lat":54.1,"lon":18.1}]},
                {"type":"way","id":5,"tags":{"communication":"line","location":"underwater"},"geometry":[{"lat":54.0,"lon":18.0},{"lat":54.1,"lon":18.1}]},
                {"type":"way","id":6,"tags":{"communication":"line"},"geometry":[{"lat":54.0,"lon":18.0},{"lat":54.1,"lon":18.1}]}
            ]
        });
        let (_, routes) = parse_overpass(&value).unwrap();
        let by_id = |id: &str| routes.iter().find(|route| route.external_id == id).unwrap();
        assert_eq!(by_id("osm:way/1").status, "DECOMMISSIONED");
        assert_eq!(by_id("osm:way/2").status, "UNDER_CONSTRUCTION");
        assert_eq!(by_id("osm:way/3").status, "PLANNED");
        assert_eq!(by_id("osm:way/3").route_type, "SUBMARINE_CABLE");
        assert_eq!(by_id("osm:way/4").route_type, "SUBMARINE_CABLE");
        assert_eq!(by_id("osm:way/5").route_type, "SUBMARINE_CABLE");
        assert_eq!(by_id("osm:way/6").route_type, "TERRESTRIAL_FIBER");
        assert_eq!(by_id("osm:way/6").status, "ACTIVE");
    }

    #[test]
    fn parser_rejects_empty_elements_and_invalid_geometry() {
        assert!(parse_overpass(&serde_json::json!({"elements": []})).is_err());
        let bad = serde_json::json!({
            "elements": [
                {"type":"node","id":1,"lat":95.0,"lon":18.0,"tags":{"telecom":"cable_landing_station","name":"bad"}},
                {"type":"way","id":2,"tags":{"communication":"line"},"geometry":[{"lat":54.0,"lon":18.0}]},
                {"type":"way","id":3,"tags":{"communication":"line"},"geometry":[{"lat":54.0,"lon":400.0},{"lat":54.1,"lon":18.1}]},
                {"type":"way","id":4,"tags":{"communication":"line"},"geometry":[{"lat":54.0,"lon":18.0},{"lat":54.1,"lon":18.1}]}
            ]
        });
        let (landings, routes) = parse_overpass(&bad).unwrap();
        assert!(landings.is_empty());
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].external_id, "osm:way/4");
    }

    #[test]
    fn owners_allowlist_skips_rejected_and_respects_limits() {
        let many = (0..25)
            .map(|index| format!("Owner {index}"))
            .collect::<Vec<_>>()
            .join(";");
        let too_long = "x".repeat(201);
        let operator =
            format!("  Good Co ;; bad@example.test; Bad\nControl; {too_long}; Good Co; {many}");
        let value = serde_json::json!({
            "elements": [{
                "type":"way","id":7,
                "tags":{"communication":"line","operator":operator},
                "geometry":[{"lat":54.0,"lon":18.0},{"lat":54.1,"lon":18.1}]
            }]
        });
        let (_, routes) = parse_overpass(&value).unwrap();
        let owners = &routes[0].owners;
        assert_eq!(owners.len(), 20);
        assert_eq!(owners[0], "Good Co");
        assert!(
            owners
                .iter()
                .all(|owner| !owner.contains('@') && owner.chars().count() <= 200)
        );
        assert!(
            !owners
                .iter()
                .any(|owner| owner.contains('\n') || owner.contains('\t'))
        );
    }

    #[test]
    fn fallback_names_and_landing_way_centroid_are_used() {
        let value = serde_json::json!({
            "elements": [
                {"type":"way","id":10,"tags":{"telecom":"cable_landing_station"},"geometry":[{"lat":54.0,"lon":18.0},{"lat":54.02,"lon":18.02}]},
                {"type":"way","id":11,"tags":{"communication":"line","ref":"REF-11"},"geometry":[{"lat":54.0,"lon":18.0},{"lat":54.1,"lon":18.1}]},
                {"type":"relation","id":12,"tags":{"communication":"line"},"members":[{"type":"way","ref":1,"geometry":[{"lat":54.0,"lon":18.0},{"lat":54.05,"lon":18.05}]}]}
            ]
        });
        let (landings, routes) = parse_overpass(&value).unwrap();
        assert_eq!(landings[0].name, "OSM landing way/10");
        let way = routes
            .iter()
            .find(|route| route.external_id == "osm:way/11")
            .unwrap();
        assert_eq!(way.name, "REF-11");
        let relation = routes
            .iter()
            .find(|route| route.external_id == "osm:relation/12")
            .unwrap();
        assert_eq!(relation.name, "OSM route relation/12");
    }

    #[test]
    fn cache_request_key_is_stable_and_redacted() {
        let key = cache_request_key(DEFAULT_ENDPOINT);
        assert_eq!(key, "osm-network-routes:overpass:europe:overpass-api-de");
        let mock = cache_request_key("http://127.0.0.1:8080/api/interpreter?token=secret");
        assert_eq!(
            mock,
            cache_request_key("http://127.0.0.1:8080/api/interpreter?token=secret")
        );
        for forbidden in ["http://", "https://", "?", "token", "secret", "@"] {
            assert!(!mock.contains(forbidden), "{mock} leaked {forbidden}");
        }
        assert_eq!(SOURCE, "OSM");
        assert_eq!(WORKER, "osm-network-routes");
        assert_eq!(USER_AGENT_VALUE, "rf-platform-osm-network/0.1");
        assert_eq!(LICENSE, "ODbL-1.0");
        assert_eq!(ATTRIBUTION, "© OpenStreetMap contributors");
        assert_eq!(EUROPE_BBOX, "34.0,-25.0,72.0,45.0");
        assert_eq!(LANDING_SNAP_METERS, 5000.0);
        assert_eq!(CITY_SNAP_METERS, 15000.0);
        assert_eq!(MAX_BODY_BYTES, 32 * 1024 * 1024);
        assert_eq!(REQUEST_TIMEOUT, Duration::from_secs(180));
    }
}
