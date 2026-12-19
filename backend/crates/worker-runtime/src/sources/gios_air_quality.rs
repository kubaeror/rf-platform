//! GIOŚ EKOINFONET current air-quality stations and index (Phase C10a).
//!
//! The v1 API is key-free JSON-LD with Polish field names. Station identity is
//! `Identyfikator stacji`; coordinates are strings under `WGS84 φ N` and
//! `WGS84 λ E`. Index timestamps are Europe/Warsaw local time without an
//! offset. The adapter converts them to UTC and rejects nonexistent DST times.
//!
//! C10a uses only the station list and the per-station air-quality index. It
//! never writes the UKE `stations`/`network_sites` tables.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, LocalResult, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Europe::Warsaw;
use reqwest::header::USER_AGENT;
use serde_json::{Map, Value, json};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use uuid::Uuid;

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

const SOURCE: &str = "GIOS";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_BODY_BYTES: u64 = 8 * 1024 * 1024;
const STATION_PAGE_SIZE: usize = 1000;
const MAX_STATION_PAGES: usize = 10;
pub const INDEX_CONCURRENCY: usize = 4;
const BATCH_SIZE: usize = 500;

/// Explicit per-run request cap: list pages plus station indices.
pub const MAX_REQUESTS_PER_RUN: usize = 400;

/// The v1 API base. The worker-catalog seed stores the full station-list URL;
/// this base is used for the per-station index request.
pub const DEFAULT_ENDPOINT: &str = "https://api.gios.gov.pl/pjp-api/v1/rest";

/// The source's exact attribution, copied from the catalog at write time.
pub const ATTRIBUTION: &str = "Źródło danych: GIOŚ - EKOINFONET";

/// The licence recorded on `env_stations` when the catalog value is absent.
pub const LICENSE: &str = "CC BY 4.0";

pub const USER_AGENT_VALUE: &str = "rf-platform-gios/0.1";

/// The inclusive Poland-and-border-areas clip. Stations outside it are stored
/// with `location = NULL`/`location_precision = 'UNKNOWN'`, never at (0, 0).
pub const POLAND_BBOX: (f64, f64, f64, f64) = (49.0, 14.0, 55.0, 24.2);

/// Sub-index variables exposed by the v1 index response. The response omits
/// keys or sends `null`/`-1` per pollutant; all seven variables are still
/// written so consumers can distinguish "missing" from "absent".
pub const SUB_INDEX_POLLUTANTS: [&str; 7] = ["PM10", "PM2.5", "NO2", "O3", "SO2", "CO", "C6H6"];

/// The API error code returned for manual-only stations. It is HTTP 200, not
/// an HTTP error, and means "no current automatic index", not "fetch failed".
pub const MANUAL_NO_DATA_CODE: &str = "API-ERR-100003";

/// One station-list row normalized from the Polish JSON-LD fields.
#[derive(Debug, Clone, PartialEq)]
pub struct GiosStation {
    pub external_id: String,
    pub code: Option<String>,
    pub name: String,
    pub city: Option<String>,
    pub voivodeship: Option<String>,
    pub address: Option<String>,
    /// `(latitude, longitude)` only when the source coordinates are a usable
    /// point inside the Poland clip. `None` becomes location NULL/UNKNOWN.
    pub location: Option<(f64, f64)>,
    pub raw: Value,
}

impl GiosStation {
    pub fn location_precision(&self) -> &'static str {
        if self.location.is_some() {
            "EXACT"
        } else {
            "UNKNOWN"
        }
    }
}

/// One page of the station-list envelope plus its declared page count.
#[derive(Debug, Clone, PartialEq)]
pub struct StationPage {
    pub stations: Vec<GiosStation>,
    pub total_pages: usize,
}

/// One pollutant sub-index. `value = None` includes `-1`, `null`, and values
/// outside the 0..=5 AQI scale.
#[derive(Debug, Clone, PartialEq)]
pub struct GiosSubIndex {
    pub pollutant: &'static str,
    pub value: Option<f64>,
    pub category: Option<String>,
    pub calculated_at: Option<DateTime<Utc>>,
    pub source_at: Option<DateTime<Utc>>,
}

/// One parsed station index response.
#[derive(Debug, Clone, PartialEq)]
pub struct GiosIndex {
    pub station_id: String,
    pub value: Option<f64>,
    pub category: Option<String>,
    pub calculated_at: Option<DateTime<Utc>>,
    pub source_at: Option<DateTime<Utc>>,
    pub status: Option<bool>,
    pub critical: Option<String>,
    /// True when the API returned `API-ERR-100003` (manual-only station). The
    /// rows are written as `MISSING` and do not count as a station failure.
    pub no_data: bool,
    pub sub_indices: Vec<GiosSubIndex>,
    pub raw: Value,
}

/// One `env_current` row derived from a parsed index.
#[derive(Debug, Clone, PartialEq)]
pub struct CurrentValue {
    pub variable: String,
    pub value: Option<f64>,
    pub unit: &'static str,
    pub observed_at: Option<DateTime<Utc>>,
    pub quality: &'static str,
    pub detail: Value,
    pub raw: Value,
}

// ---------------------------------------------------------------------------
// Parsing helpers
// ---------------------------------------------------------------------------

fn json_value(body: &[u8], context: &str) -> Result<Value> {
    serde_json::from_slice(body)
        .with_context(|| format!("GIOŚ {context} schema change: response is not valid JSON"))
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
    let value = object.get(key)?;
    let parsed = if let Some(number) = value.as_f64() {
        number
    } else {
        value.as_str()?.trim().parse::<f64>().ok()?
    };
    parsed.is_finite().then_some(parsed)
}

fn station_identifier(value: &Value) -> Option<String> {
    match value {
        Value::Number(number) => number
            .as_i64()
            .map(|value| value.to_string())
            .or_else(|| number.as_u64().map(|value| value.to_string()))
            .or_else(|| {
                number
                    .as_f64()
                    .filter(|value| value.fract() == 0.0)
                    .map(|value| (value as i64).to_string())
            }),
        Value::String(raw) => {
            let value = raw.trim();
            (!value.is_empty()).then(|| value.to_string())
        }
        _ => None,
    }
}

fn api_error(object: &Map<String, Value>) -> Option<(String, String)> {
    let code = text(object, "error_code")?;
    let result = text(object, "error_result").unwrap_or_default();
    let reason = text(object, "error_reason").unwrap_or_default();
    Some((code, format!("{result} {reason}")))
}

fn reject_error_body(object: &Map<String, Value>) -> Result<()> {
    if let Some((code, message)) = api_error(object) {
        bail!("GIOŚ API error {code}: {message}");
    }
    Ok(())
}

/// Builds a complete MISSING index for a manual-only station. No upstream
/// value, category, or timestamp is promoted into the data fields.
fn no_data_index(station_id: &str, raw: Value) -> GiosIndex {
    GiosIndex {
        station_id: station_id.to_string(),
        value: None,
        category: None,
        calculated_at: None,
        source_at: None,
        status: None,
        critical: None,
        no_data: true,
        sub_indices: SUB_INDEX_POLLUTANTS
            .iter()
            .map(|pollutant| GiosSubIndex {
                pollutant,
                value: None,
                category: None,
                calculated_at: None,
                source_at: None,
            })
            .collect(),
        raw,
    }
}

/// True for the inclusive national clip used for map-visible stations.
pub fn within_poland_bbox(latitude: f64, longitude: f64) -> bool {
    let (min_lat, min_lon, max_lat, max_lon) = POLAND_BBOX;
    (min_lat..=max_lat).contains(&latitude) && (min_lon..=max_lon).contains(&longitude)
}

fn usable_location(latitude: Option<f64>, longitude: Option<f64>) -> Option<(f64, f64)> {
    let (latitude, longitude) = (latitude?, longitude?);
    if latitude == 0.0 && longitude == 0.0 {
        return None;
    }
    if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
        return None;
    }
    within_poland_bbox(latitude, longitude).then_some((latitude, longitude))
}

fn parse_station_row(object: &Map<String, Value>) -> Option<GiosStation> {
    let external_id = station_identifier(object.get("Identyfikator stacji")?)?;
    let name = text(object, "Nazwa stacji")?;
    let location = usable_location(number(object, "WGS84 φ N"), number(object, "WGS84 λ E"));
    Some(GiosStation {
        external_id,
        code: text(object, "Kod stacji"),
        name,
        city: text(object, "Nazwa miasta"),
        voivodeship: text(object, "Województwo"),
        address: text(object, "Ulica"),
        location,
        raw: Value::Object(object.clone()),
    })
}

/// Parses one station-list page. Duplicate station IDs collapse to the last
/// row, matching the upsert order. A bare JSON array (without the JSON-LD
/// envelope) is accepted for fixtures and future API changes.
pub fn parse_station_page(body: &[u8]) -> Result<StationPage> {
    let value = json_value(body, "station list")?;
    let (rows, total_pages) = match &value {
        Value::Array(rows) => (rows.as_slice(), 1_usize),
        Value::Object(object) => {
            reject_error_body(object)?;
            let rows = object
                .get("Lista stacji pomiarowych")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    anyhow!("GIOŚ station-list schema change: missing Lista stacji pomiarowych")
                })?;
            let total_pages = object
                .get("totalPages")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .max(1) as usize;
            (rows.as_slice(), total_pages)
        }
        _ => bail!("GIOŚ station-list schema change: expected an object or array"),
    };

    let mut stations: BTreeMap<String, GiosStation> = BTreeMap::new();
    for row in rows {
        let Some(object) = row.as_object() else {
            continue;
        };
        if let Some(station) = parse_station_row(object) {
            stations.insert(station.external_id.clone(), station);
        }
    }
    Ok(StationPage {
        stations: stations.into_values().collect(),
        total_pages,
    })
}

/// Parses a station-list page into rows only.
pub fn parse_stations(body: &[u8]) -> Result<Vec<GiosStation>> {
    Ok(parse_station_page(body)?.stations)
}

/// Converts a Europe/Warsaw local timestamp without an offset to UTC.
///
/// Nonexistent spring-forward times are rejected (`None`). Ambiguous
/// fall-back times deterministically choose the earlier instant.
pub fn parse_warsaw_local(raw: &str) -> Option<DateTime<Utc>> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let naive = NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S")
        .or_else(|_| NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M"))
        .or_else(|_| NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S"))
        .ok()?;
    match Warsaw.from_local_datetime(&naive) {
        LocalResult::Single(value) => Some(value.with_timezone(&Utc)),
        LocalResult::Ambiguous(earlier, _later) => {
            tracing::debug!(
                timestamp = raw,
                "ambiguous Europe/Warsaw time; choosing the earlier instant"
            );
            Some(earlier.with_timezone(&Utc))
        }
        LocalResult::None => {
            tracing::warn!(
                timestamp = raw,
                "nonexistent Europe/Warsaw DST time; rejecting"
            );
            None
        }
    }
}

fn local_time(object: &Map<String, Value>, key: &str) -> Option<DateTime<Utc>> {
    text(object, key).and_then(|value| parse_warsaw_local(&value))
}

fn index_value(object: &Map<String, Value>, key: &str) -> Option<f64> {
    // The Polish AQI scale is 0..=5; `-1` and out-of-range values are missing.
    number(object, key).filter(|value| (0.0..=5.0).contains(value))
}

fn bool_field(object: &Map<String, Value>, key: &str) -> Option<bool> {
    object.get(key).and_then(|value| match value {
        Value::Bool(value) => Some(*value),
        Value::String(value) => match value.trim().to_ascii_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        },
        _ => None,
    })
}

/// Parses one station index. `station_id` is the requested `Identyfikator
/// stacji`; a response carrying a different station ID is rejected rather than
/// written to the wrong station.
pub fn parse_index(station_id: &str, body: &[u8]) -> Result<GiosIndex> {
    let value = json_value(body, "air-quality index")?;
    let object = match &value {
        Value::Object(object) => object,
        Value::Array(rows) => rows
            .first()
            .and_then(Value::as_object)
            .ok_or_else(|| anyhow!("GIOŚ index schema change: empty JSON array"))?,
        _ => bail!("GIOŚ index schema change: expected a JSON object"),
    };
    if let Some((code, message)) = api_error(object) {
        if code == MANUAL_NO_DATA_CODE {
            return Ok(no_data_index(station_id, value.clone()));
        }
        bail!("GIOŚ API error {code}: {message}");
    }
    let payload = match object.get("AqIndex") {
        Some(Value::Object(payload)) => payload,
        Some(_) => bail!("GIOŚ index schema change: AqIndex is not an object"),
        None => object,
    };
    if let Some((code, message)) = api_error(payload) {
        if code == MANUAL_NO_DATA_CODE {
            return Ok(no_data_index(station_id, value.clone()));
        }
        bail!("GIOŚ API error {code}: {message}");
    }

    if let Some(api_id) = payload
        .get("Identyfikator stacji pomiarowej")
        .and_then(station_identifier)
        && api_id != station_id
    {
        bail!("GIOŚ index station mismatch: requested {station_id}, response {api_id}");
    }

    let mut sub_indices = Vec::with_capacity(SUB_INDEX_POLLUTANTS.len());
    for pollutant in SUB_INDEX_POLLUTANTS {
        sub_indices.push(GiosSubIndex {
            pollutant,
            value: index_value(
                payload,
                &format!("Wartość indeksu dla wskaźnika {pollutant}"),
            ),
            category: text(
                payload,
                // Live v1 uses ż (U+017C) in the category key but ź (U+017A)
                // in the value and date keys. Keep this spelling exact.
                &format!("Nazwa kategorii indeksu dla wskażnika {pollutant}"),
            ),
            calculated_at: local_time(
                payload,
                &format!("Data wykonania obliczeń indeksu dla wskaźnika {pollutant}"),
            ),
            source_at: local_time(
                payload,
                &format!(
                    "Data danych źródłowych, z których policzono wartość indeksu dla wskaźnika {pollutant}"
                ),
            ),
        });
    }

    Ok(GiosIndex {
        station_id: station_id.to_string(),
        value: index_value(payload, "Wartość indeksu"),
        category: text(payload, "Nazwa kategorii indeksu"),
        calculated_at: local_time(payload, "Data wykonania obliczeń indeksu"),
        source_at: local_time(
            payload,
            "Data danych źródłowych, z których policzono wartość indeksu dla wskaźnika st",
        ),
        status: bool_field(payload, "Status indeksu ogólnego dla stacji pomiarowej"),
        critical: text(payload, "Kod zanieczyszczenia krytycznego"),
        no_data: false,
        sub_indices,
        raw: value,
    })
}

fn variable_suffix(pollutant: &str) -> String {
    pollutant
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

/// Flattens a parsed index into the `env_current` rows written by the worker.
pub fn current_values(index: &GiosIndex) -> Vec<CurrentValue> {
    let mut rows = Vec::with_capacity(1 + index.sub_indices.len());
    rows.push(CurrentValue {
        variable: "aqi".to_string(),
        value: index.value,
        unit: "index",
        observed_at: index.calculated_at,
        quality: if index.value.is_some() {
            "OK"
        } else {
            "MISSING"
        },
        detail: json!({
            "category": index.category,
            "critical": index.critical,
        }),
        raw: index.raw.clone(),
    });
    for sub in &index.sub_indices {
        rows.push(CurrentValue {
            variable: format!("aqi_{}", variable_suffix(sub.pollutant)),
            value: sub.value,
            unit: "index",
            observed_at: sub.calculated_at.or(index.calculated_at),
            quality: if sub.value.is_some() { "OK" } else { "MISSING" },
            detail: json!({ "category": sub.category }),
            raw: index.raw.clone(),
        });
    }
    rows
}

// ---------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------

fn station_page_url(base: &str, page: usize) -> Result<String> {
    let mut url =
        reqwest::Url::parse(base).with_context(|| format!("invalid GIOŚ endpoint {base:?}"))?;
    let path = format!("{}/station/findAll", url.path().trim_end_matches('/'));
    url.set_path(&path);
    url.query_pairs_mut()
        .append_pair("page", &page.to_string())
        .append_pair("size", &STATION_PAGE_SIZE.to_string());
    Ok(url.into())
}

fn index_url(base: &str, station_id: &str) -> Result<String> {
    let mut url =
        reqwest::Url::parse(base).with_context(|| format!("invalid GIOŚ endpoint {base:?}"))?;
    let path = format!(
        "{}/aqindex/getIndex/{station_id}",
        url.path().trim_end_matches('/')
    );
    url.set_path(&path);
    Ok(url.into())
}

async fn read_body(response: reqwest::Response, label: &str) -> Result<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        bail!("GIOŚ {label} response exceeds the 8 MiB limit");
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|error| anyhow!("GIOŚ {label} body read failed: {}", error.without_url()))?;
    if bytes.len() as u64 > MAX_BODY_BYTES {
        bail!("GIOŚ {label} response exceeds the 8 MiB limit");
    }
    Ok(bytes.to_vec())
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

async fn apply_cache_writes(pool: &PgPool, writes: &[CacheWrite], now: DateTime<Utc>) {
    for write in writes {
        let result = match write {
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
                .await
            }
            CacheWrite::NotModified { request_key } => {
                http_cache::record_not_modified(pool, SOURCE, request_key, now).await
            }
        };
        if let Err(error) = result {
            tracing::error!(%error, "GIOŚ fetch-cache write failed");
        }
    }
}

struct StationList {
    stations: Vec<GiosStation>,
    writes: Vec<CacheWrite>,
    unchanged: bool,
}

async fn existing_stations(pool: &PgPool) -> Result<Vec<GiosStation>> {
    let raws: Vec<Value> = sqlx::query_scalar(
        "SELECT raw FROM env_stations
         WHERE source_key = $1 AND station_kind = 'AIR_QUALITY'
         ORDER BY external_id",
    )
    .bind(SOURCE)
    .fetch_all(pool)
    .await?;
    Ok(raws
        .iter()
        .filter_map(|raw| raw.as_object().and_then(parse_station_row))
        .collect())
}

async fn existing_station_ids(pool: &PgPool) -> Result<HashMap<String, Uuid>> {
    let rows: Vec<(String, Uuid)> = sqlx::query_as(
        "SELECT external_id, id FROM env_stations
         WHERE source_key = $1 AND station_kind = 'AIR_QUALITY'",
    )
    .bind(SOURCE)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

async fn fetch_station_list(
    pool: &PgPool,
    client: &reqwest::Client,
    base: &str,
    now: DateTime<Utc>,
    cap: &http_cache::RequestCap,
) -> Result<StationList> {
    let mut stations: BTreeMap<String, GiosStation> = BTreeMap::new();
    let mut writes: Vec<CacheWrite> = Vec::new();
    let mut unchanged = true;
    let mut page = 0_usize;
    let mut declared_pages = 1_usize;
    let mut first_key = String::new();

    loop {
        let url = station_page_url(base, page)?;
        let request_key = http_cache::redacted_key("gios", &["list", &format!("page:{page}")]);
        if first_key.is_empty() {
            first_key = request_key.clone();
        }
        if http_cache::cache_backoff_active(pool, SOURCE, &request_key, now).await? {
            bail!("GIOŚ station list page {page} is in cache backoff");
        }
        http_cache::acquire_request_slot(cap, pool, SOURCE, &request_key, now).await?;
        let conditional = http_cache::conditional_headers(pool, SOURCE, &request_key).await?;
        let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, &request_key).await?;

        let request = http_cache::apply_conditionals(
            client.get(&url).header(USER_AGENT, USER_AGENT_VALUE),
            &conditional,
        );
        let response = match request.send().await {
            Ok(response) => response,
            Err(error) => {
                let message = format!(
                    "GIOŚ station-list request failed: {}",
                    http_cache::without_url_message(&anyhow::Error::new(error))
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

        let status = response.status();
        if status == reqwest::StatusCode::NOT_MODIFIED {
            writes.push(CacheWrite::NotModified {
                request_key: request_key.clone(),
            });
            for station in existing_stations(pool).await? {
                stations.insert(station.external_id.clone(), station);
            }
            if page == 0 {
                let known_pages: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM fetch_cache
                     WHERE source_key = $1 AND request_key LIKE 'gios:list:page:%'",
                )
                .bind(SOURCE)
                .fetch_one(pool)
                .await
                .unwrap_or(1);
                declared_pages = usize::try_from(known_pages).unwrap_or(1).max(1);
            }
            if page + 1 >= declared_pages {
                break;
            }
            page += 1;
            continue;
        }
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            let next = http_cache::retry_after_at(response.headers(), now, 3600);
            let message = format!("GIOŚ station list rate limited: HTTP {status}");
            http_cache::log_record_error(
                pool,
                SOURCE,
                &request_key,
                now,
                http_cache::ErrorStatus::RateLimited,
                &message,
                Some(next),
            )
            .await;
            bail!("{message}");
        }
        if !status.is_success() {
            let message = format!("GIOŚ station list failed: HTTP {status}");
            http_cache::log_record_error(
                pool,
                SOURCE,
                &request_key,
                now,
                http_cache::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::hours(1)),
            )
            .await;
            bail!("{message}");
        }
        let (etag, last_modified) = http_cache::response_validators(&response);

        let bytes = match read_body(response, "station list").await {
            Ok(bytes) => bytes,
            Err(error) => {
                http_cache::log_record_error(
                    pool,
                    SOURCE,
                    &request_key,
                    now,
                    http_cache::ErrorStatus::Error,
                    &error.to_string(),
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
                return Err(error);
            }
        };
        let sha256 = http_cache::sha256_hex(&bytes);
        if previous_hash.as_deref() != Some(sha256.as_str()) {
            unchanged = false;
        }

        let page_data = match parse_station_page(&bytes) {
            Ok(page_data) => page_data,
            Err(error) => {
                let message = format!("GIOŚ station list rejected: {error}");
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
        if page_data.total_pages > MAX_STATION_PAGES {
            let message = format!(
                "GIOŚ station list declares {} pages, above the {MAX_STATION_PAGES}-page limit",
                page_data.total_pages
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
        declared_pages = page_data.total_pages;
        writes.push(CacheWrite::Success {
            request_key: request_key.clone(),
            etag,
            last_modified,
            sha256,
        });
        for station in page_data.stations {
            stations.insert(station.external_id.clone(), station);
        }
        if page + 1 >= page_data.total_pages {
            break;
        }
        page += 1;
    }

    if stations.is_empty() {
        let key = if first_key.is_empty() {
            "gios:list:page:0".to_string()
        } else {
            first_key
        };
        let message = "GIOŚ station list contains no stations";
        http_cache::log_record_error(
            pool,
            SOURCE,
            &key,
            now,
            http_cache::ErrorStatus::Error,
            message,
            Some(now + chrono::Duration::seconds(300)),
        )
        .await;
        bail!("{message}");
    }

    Ok(StationList {
        stations: stations.into_values().collect(),
        writes,
        unchanged,
    })
}

#[derive(Debug)]
struct IndexFailure {
    message: String,
    rate_limited: bool,
    budget_exhausted: bool,
}

enum IndexResult {
    Backoff,
    Modified {
        index: GiosIndex,
        changed: bool,
        cache: CacheWrite,
    },
    NotModified {
        cache: CacheWrite,
    },
    Failed(IndexFailure),
}

async fn fetch_index(
    pool: &PgPool,
    client: &reqwest::Client,
    station_id: &str,
    url: &str,
    request_key: &str,
    now: DateTime<Utc>,
    cap: &http_cache::RequestCap,
) -> IndexResult {
    match http_cache::cache_backoff_active(pool, SOURCE, request_key, now).await {
        Ok(true) => return IndexResult::Backoff,
        Ok(false) => {}
        Err(error) => {
            return IndexResult::Failed(IndexFailure {
                message: format!("GIOŚ index cache read failed: {error}"),
                rate_limited: false,
                budget_exhausted: false,
            });
        }
    }
    if let Err(error) = http_cache::acquire_request_slot(cap, pool, SOURCE, request_key, now).await
    {
        let budget_exhausted = http_cache::is_request_cap_exceeded(&error).is_some();
        let message = http_cache::without_url_message(&error);
        return IndexResult::Failed(IndexFailure {
            message,
            rate_limited: false,
            budget_exhausted,
        });
    }
    let conditional = match http_cache::conditional_headers(pool, SOURCE, request_key).await {
        Ok(value) => value,
        Err(error) => {
            return IndexResult::Failed(IndexFailure {
                message: format!("GIOŚ index cache read failed: {error}"),
                rate_limited: false,
                budget_exhausted: false,
            });
        }
    };
    let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, request_key)
        .await
        .unwrap_or(None);

    let request = http_cache::apply_conditionals(
        client.get(url).header(USER_AGENT, USER_AGENT_VALUE),
        &conditional,
    );
    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            let message = format!(
                "request failed: {}",
                http_cache::without_url_message(&anyhow::Error::new(error))
            );
            http_cache::log_record_error(
                pool,
                SOURCE,
                request_key,
                now,
                http_cache::ErrorStatus::Error,
                &format!("GIOŚ station {station_id} {message}"),
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            return IndexResult::Failed(IndexFailure {
                message,
                rate_limited: false,
                budget_exhausted: false,
            });
        }
    };
    let status = response.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        return IndexResult::NotModified {
            cache: CacheWrite::NotModified {
                request_key: request_key.to_string(),
            },
        };
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        let next = http_cache::retry_after_at(response.headers(), now, 3600);
        let message = format!("HTTP {status}");
        http_cache::log_record_error(
            pool,
            SOURCE,
            request_key,
            now,
            http_cache::ErrorStatus::RateLimited,
            &format!("GIOŚ station {station_id} rate limited: {message}"),
            Some(next),
        )
        .await;
        return IndexResult::Failed(IndexFailure {
            message,
            rate_limited: true,
            budget_exhausted: false,
        });
    }
    if !status.is_success() {
        let message = format!("HTTP {status}");
        http_cache::log_record_error(
            pool,
            SOURCE,
            request_key,
            now,
            http_cache::ErrorStatus::Error,
            &format!("GIOŚ station {station_id} failed: {message}"),
            Some(now + chrono::Duration::hours(1)),
        )
        .await;
        return IndexResult::Failed(IndexFailure {
            message,
            rate_limited: false,
            budget_exhausted: false,
        });
    }
    let (etag, last_modified) = http_cache::response_validators(&response);
    let bytes = match read_body(response, "station index").await {
        Ok(bytes) => bytes,
        Err(error) => {
            let message = error.to_string();
            http_cache::log_record_error(
                pool,
                SOURCE,
                request_key,
                now,
                http_cache::ErrorStatus::Error,
                &format!("GIOŚ station {station_id}: {message}"),
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            return IndexResult::Failed(IndexFailure {
                message,
                rate_limited: false,
                budget_exhausted: false,
            });
        }
    };
    let sha256 = http_cache::sha256_hex(&bytes);
    let index = match parse_index(station_id, &bytes) {
        Ok(index) => index,
        Err(error) => {
            let message = error.to_string();
            http_cache::log_record_error(
                pool,
                SOURCE,
                request_key,
                now,
                http_cache::ErrorStatus::Error,
                &format!("GIOŚ station {station_id} rejected: {message}"),
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            return IndexResult::Failed(IndexFailure {
                message,
                rate_limited: false,
                budget_exhausted: false,
            });
        }
    };
    let changed = previous_hash.as_deref() != Some(sha256.as_str());
    IndexResult::Modified {
        index,
        changed,
        cache: CacheWrite::Success {
            request_key: request_key.to_string(),
            etag,
            last_modified,
            sha256,
        },
    }
}

struct SweepOutcome {
    results: Vec<(String, IndexResult)>,
    skipped: usize,
    failed_tasks: usize,
    budget_exhausted: bool,
}

/// Fetches one index per targeted station with bounded concurrency. A 429 or
/// exhausted budget sets a run-level stop flag so remaining stations are not
/// attempted; there is no retry loop.
async fn sweep_indices(
    pool: &PgPool,
    client: &reqwest::Client,
    base: &str,
    stations: &[(String, String)],
    now: DateTime<Utc>,
    cap: Arc<http_cache::RequestCap>,
) -> Result<SweepOutcome> {
    let semaphore = Arc::new(Semaphore::new(INDEX_CONCURRENCY));
    let rate_limited = Arc::new(AtomicBool::new(false));
    let budget_exhausted_flag = Arc::new(AtomicBool::new(false));
    let mut set = JoinSet::new();
    let mut skipped = 0_usize;

    for (external_id, _name) in stations {
        if rate_limited.load(AtomicOrdering::SeqCst)
            || budget_exhausted_flag.load(AtomicOrdering::SeqCst)
        {
            skipped += 1;
            continue;
        }
        let permit = semaphore
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| anyhow!("GIOŚ index concurrency semaphore closed"))?;
        if rate_limited.load(AtomicOrdering::SeqCst)
            || budget_exhausted_flag.load(AtomicOrdering::SeqCst)
        {
            skipped += 1;
            drop(permit);
            continue;
        }
        let url = index_url(base, external_id)?;
        let request_key = http_cache::redacted_key("gios", &["index", external_id]);
        let client = client.clone();
        let external_id = external_id.clone();
        let task_id = external_id.clone();
        let rate_limited = rate_limited.clone();
        let budget_exhausted_flag = budget_exhausted_flag.clone();
        let pool = pool.clone();
        let cap = cap.clone();
        set.spawn(async move {
            let _permit = permit;
            let result = fetch_index(&pool, &client, &task_id, &url, &request_key, now, &cap).await;
            if let IndexResult::Failed(failure) = &result {
                if failure.rate_limited {
                    rate_limited.store(true, AtomicOrdering::SeqCst);
                }
                if failure.budget_exhausted {
                    budget_exhausted_flag.store(true, AtomicOrdering::SeqCst);
                }
            }
            (external_id, result)
        });
    }

    let mut results = Vec::with_capacity(stations.len().saturating_sub(skipped));
    let mut failed_tasks = 0_usize;
    while let Some(joined) = set.join_next().await {
        match joined {
            Ok(result) => results.push(result),
            Err(error) => {
                failed_tasks += 1;
                tracing::error!(%error, "GIOŚ station-index task failed");
            }
        }
    }

    Ok(SweepOutcome {
        results,
        skipped,
        failed_tasks,
        budget_exhausted: budget_exhausted_flag.load(AtomicOrdering::SeqCst),
    })
}

// ---------------------------------------------------------------------------
// Database writes
// ---------------------------------------------------------------------------

fn station_metadata(station: &GiosStation) -> Value {
    let raw = station.raw.as_object();
    json!({
        "code": station.code,
        "address": station.address,
        "city_id": raw.and_then(|object| object.get("Identyfikator miasta")).cloned(),
        "municipality": raw.and_then(|object| object.get("Gmina")).cloned(),
        "county": raw.and_then(|object| object.get("Powiat")).cloned(),
    })
}

async fn upsert_stations(
    pool: &PgPool,
    stations: &[GiosStation],
    now: DateTime<Utc>,
    license: &str,
    attribution: &str,
) -> Result<HashMap<String, Uuid>> {
    let mut tx = pool.begin().await?;
    let mut ids = HashMap::with_capacity(stations.len());

    for chunk in stations.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO env_stations
                 (source_key, external_id, station_kind, name, city, voivodeship,
                  location, location_precision, metadata, first_seen_at,
                  last_seen_at, license, attribution, raw)
             ",
        );
        query.push_values(chunk, |mut row, station| {
            row.push_bind(SOURCE)
                .push_bind(&station.external_id)
                .push_bind("AIR_QUALITY")
                .push_bind(&station.name)
                .push_bind(&station.city)
                .push_bind(&station.voivodeship);
            match station.location {
                Some((latitude, longitude)) => {
                    row.push("ST_SetSRID(ST_MakePoint(")
                        .push_bind_unseparated(longitude)
                        .push_unseparated(", ")
                        .push_bind_unseparated(latitude)
                        .push_unseparated("), 4326)::geography");
                }
                None => {
                    row.push("NULL::geography");
                }
            }
            row.push_bind(station.location_precision())
                .push_bind(station_metadata(station))
                .push_bind(now)
                .push_bind(now)
                .push_bind(license)
                .push_bind(attribution)
                .push_bind(&station.raw);
        });
        query.push(
            " ON CONFLICT (source_key, external_id) DO UPDATE SET
                 station_kind = EXCLUDED.station_kind,
                 name = EXCLUDED.name,
                 city = EXCLUDED.city,
                 voivodeship = EXCLUDED.voivodeship,
                 location = EXCLUDED.location,
                 location_precision = EXCLUDED.location_precision,
                 metadata = EXCLUDED.metadata,
                 last_seen_at = EXCLUDED.last_seen_at,
                 license = EXCLUDED.license,
                 attribution = EXCLUDED.attribution,
                 raw = EXCLUDED.raw
             RETURNING external_id, id",
        );
        let rows: Vec<(String, Uuid)> = query.build_query_as().fetch_all(&mut *tx).await?;
        ids.extend(rows);
    }

    tx.commit().await?;
    Ok(ids)
}

async fn upsert_current(
    pool: &PgPool,
    rows: &[(Uuid, CurrentValue)],
    now: DateTime<Utc>,
) -> Result<usize> {
    let mut tx = pool.begin().await?;

    for chunk in rows.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO env_current
                 (station_id, variable, value, unit, observed_at, fetched_at,
                  quality, detail, raw)
             ",
        );
        query.push_values(chunk, |mut row, (station_id, value)| {
            row.push_bind(*station_id)
                .push_bind(&value.variable)
                .push_bind(value.value)
                .push_bind(value.unit)
                .push_bind(value.observed_at)
                .push_bind(now)
                .push_bind(value.quality)
                .push_bind(&value.detail)
                .push_bind(&value.raw);
        });
        query.push(
            " ON CONFLICT (station_id, variable) DO UPDATE SET
                 value = EXCLUDED.value,
                 unit = EXCLUDED.unit,
                 observed_at = EXCLUDED.observed_at,
                 fetched_at = EXCLUDED.fetched_at,
                 quality = EXCLUDED.quality,
                 detail = EXCLUDED.detail,
                 raw = EXCLUDED.raw",
        );
        query.build().execute(&mut *tx).await?;
    }

    tx.commit().await?;
    Ok(rows.len())
}

// ---------------------------------------------------------------------------
// Run
// ---------------------------------------------------------------------------

pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    if !policy.enabled {
        bail!("source GIOS is disabled");
    }
    if policy.license_status != "approved" {
        bail!(
            "source GIOS is not approved (licence status {})",
            policy.license_status
        );
    }

    let base = policy
        .bulk_source_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_ENDPOINT);

    run_with_base(pool, policy, base).await
}

async fn run_with_base(
    pool: &PgPool,
    policy: &SourcePolicy,
    base: &str,
) -> Result<Option<RunStats>> {
    let now = Utc::now();
    if !http_cache::reserve_run_budget(pool, SOURCE, now).await? {
        tracing::info!("GIOŚ budget exhausted; skipping run");
        return Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }));
    }
    let previous_last_success = http_cache::last_success_at(pool, SOURCE).await?;
    let cap = Arc::new(http_cache::RequestCap::new(MAX_REQUESTS_PER_RUN));

    let client = reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .user_agent(USER_AGENT_VALUE)
        .gzip(true)
        .http1_only()
        .build()?;

    let station_list = match fetch_station_list(pool, &client, base, now, &cap).await {
        Ok(list) => list,
        Err(error) => {
            let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
            return Err(error);
        }
    };
    let license = policy.license.as_deref().unwrap_or(LICENSE);
    let attribution = policy.attribution.as_deref().unwrap_or(ATTRIBUTION);

    let targeted: Vec<(String, String)> = station_list
        .stations
        .iter()
        .filter(|station| station.location.is_some())
        .map(|station| (station.external_id.clone(), station.name.clone()))
        .collect();
    let targeted_count = targeted.len();
    if targeted_count == 0 {
        let _ = upsert_stations(pool, &station_list.stations, now, license, attribution).await;
        apply_cache_writes(pool, &station_list.writes, now).await;
        let first_key = station_list
            .writes
            .iter()
            .map(|write| match write {
                CacheWrite::Success { request_key, .. }
                | CacheWrite::NotModified { request_key } => request_key.clone(),
            })
            .next()
            .unwrap_or_else(|| "gios:list:page:0".to_string());
        let message = "GIOŚ station list has no stations with a usable Poland location";
        http_cache::log_record_error(
            pool,
            SOURCE,
            &first_key,
            now,
            http_cache::ErrorStatus::Error,
            message,
            Some(now + chrono::Duration::hours(1)),
        )
        .await;
        let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
        bail!("{message}");
    }
    let untargetable = station_list.stations.len() - targeted_count;
    if untargetable > 0 {
        tracing::warn!(
            untargetable,
            stations = station_list.stations.len(),
            "GIOŚ stations without a usable location are stored as UNKNOWN and not polled"
        );
    }
    let sweep = sweep_indices(pool, &client, base, &targeted, now, cap.clone()).await?;

    if sweep.budget_exhausted {
        let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
        bail!(
            "GIOŚ index sweep failed for {} stations: request cap exhausted",
            targeted_count
        );
    }

    let ids = if station_list.unchanged {
        existing_station_ids(pool).await?
    } else {
        upsert_stations(pool, &station_list.stations, now, license, attribution).await?
    };

    let mut writes: Vec<CacheWrite> = station_list.writes;
    let mut rows: Vec<(Uuid, CurrentValue)> = Vec::with_capacity(targeted_count * 8);
    let mut failures: Vec<String> = Vec::new();
    let mut successful = 0_i64;
    let mut no_data = 0_i64;
    for (external_id, result) in sweep.results {
        match result {
            IndexResult::Modified {
                index,
                changed,
                cache,
            } => {
                writes.push(cache);
                let Some(station_id) = ids.get(&external_id).copied() else {
                    failures.push(format!("{external_id}: station was not upserted"));
                    continue;
                };
                if !changed {
                    continue;
                }
                if index.no_data {
                    no_data += 1;
                    tracing::info!(
                        station = %external_id,
                        "GIOŚ manual-only station has no current index data"
                    );
                } else {
                    successful += 1;
                }
                for value in current_values(&index) {
                    rows.push((station_id, value));
                }
            }
            IndexResult::NotModified { cache } => {
                writes.push(cache);
            }
            IndexResult::Backoff => {}
            IndexResult::Failed(failure) => {
                tracing::error!(
                    station = %external_id,
                    reason = %failure.message,
                    "GIOŚ station index failed; keeping the previous current rows"
                );
                failures.push(format!("{external_id}: {}", failure.message));
            }
        }
    }
    for _ in 0..sweep.skipped {
        failures.push("not attempted after a rate limit or budget stop".to_string());
    }
    for _ in 0..sweep.failed_tasks {
        failures.push("station-index task failed".to_string());
    }

    let written = upsert_current(pool, &rows, now).await?;
    apply_cache_writes(pool, &writes, now).await;

    let failed = failures.len();
    if targeted_count > 0 && failed * 10 > targeted_count {
        let message = format!("GIOŚ index sweep failed for {failed}/{targeted_count} stations");
        let first_key = match writes.first() {
            Some(CacheWrite::Success { request_key, .. })
            | Some(CacheWrite::NotModified { request_key }) => request_key.clone(),
            None => "gios:list:page:0".to_string(),
        };
        http_cache::log_record_error(
            pool,
            SOURCE,
            &first_key,
            now,
            http_cache::ErrorStatus::Error,
            &message,
            Some(now + chrono::Duration::hours(1)),
        )
        .await;
        let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
        let detail = failures
            .iter()
            .take(5)
            .cloned()
            .collect::<Vec<_>>()
            .join("; ");
        bail!("{message}: {detail}");
    }

    if failed > 0 {
        tracing::warn!(
            failed,
            targeted = targeted_count,
            "GIOŚ partial index sweep kept the previous values"
        );
    }

    tracing::info!(
        stations = station_list.stations.len(),
        targeted = targeted_count,
        successful,
        no_data,
        current_rows = written,
        "GIOŚ air-quality snapshot upserted"
    );
    Ok(Some(RunStats {
        seen: station_list.stations.len() as i64,
        changed: successful,
        skipped: false,
    }))
}
