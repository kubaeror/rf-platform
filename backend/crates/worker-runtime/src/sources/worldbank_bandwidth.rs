//! World Bank bandwidth worker (ITU IT.NET.BNDW / IT.NET.BNDW.PC) and offline
//! CSV/JSON export fallback.
//!
//! The worker fetches two indicator bodies from the World Bank v2 API with
//! conditional HTTP caching, one run-level budget reservation, and an explicit
//! per-run request cap (every HTTP attempt consumes one cap slot; retries do
//! not reserve additional budget). A refresh/import writes only
//! `network_country_bandwidth` and the `network_import_runs` audit row in one
//! transaction, filtered to in-scope `geo_countries`. No raw responses, API
//! URLs, or secrets are stored.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};

use crate::heartbeat::RunStats;
use crate::network_refs::ImportSummary;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

pub const SOURCE: &str = "WORLD_BANK_BANDWIDTH";
pub const WORKER: &str = "worldbank-bandwidth";
pub const DEFAULT_ENDPOINT: &str = "https://api.worldbank.org/v2";
pub const USER_AGENT_VALUE: &str = "rf-platform-worldbank/0.1";
pub const INDICATORS: [&str; 2] = ["IT.NET.BNDW", "IT.NET.BNDW.PC"];
pub const DATE_RANGE: &str = "2015:2026";
pub const MAX_BODY_BYTES: u64 = 16 * 1024 * 1024;
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(45);
/// Per-run HTTP attempt cap: 2 indicators x up to 3 attempts each.
pub const MAX_REQUESTS_PER_RUN: usize = 6;

const MAX_ATTEMPTS: u32 = 3;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const BACKOFF_BASE: Duration = Duration::from_secs(1);
const BACKOFF_MAX: Duration = Duration::from_secs(30);
const MAX_RETRY_AFTER_SLEEP: Duration = Duration::from_secs(5);
const DATASET_NAME: &str = "worldbank-it-net-bndw";
const EXPORT_CSV_COLUMNS: [&str; 4] = ["country_iso3", "year", "indicator", "value"];

#[derive(Debug, Clone, PartialEq)]
pub struct WorldBankPoint {
    pub country_iso3: String,
    pub year: i16,
    pub indicator: String,
    pub value: f64,
    pub unit: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum WorldBankExportFormat {
    #[value(name = "csv")]
    Csv,
    #[value(name = "json")]
    Json,
}

pub fn unit_for_indicator(indicator: &str) -> Option<&'static str> {
    match indicator {
        "IT.NET.BNDW" => Some("Mbps"),
        "IT.NET.BNDW.PC" => Some("bps_per_user"),
        _ => None,
    }
}

/// Stable redacted per-indicator cache key.
pub fn cache_request_key(indicator: &str) -> String {
    http_cache::redacted_key("worldbank", &["indicator", indicator])
}

fn parse_year_value(value: Option<&Value>) -> Option<i16> {
    match value? {
        Value::String(text) => parse_year_str(text),
        Value::Number(number) => number.as_i64().and_then(|year| i16::try_from(year).ok()),
        _ => None,
    }
}

fn parse_year_str(raw: &str) -> Option<i16> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    trimmed.parse::<i16>().ok()
}

pub(crate) fn validate_iso3(raw: &str) -> Option<String> {
    let value = raw.trim().to_ascii_uppercase();
    (value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_alphabetic())).then_some(value)
}

fn normalize_export_indicator(raw: &str) -> Result<(&'static str, &'static str)> {
    match raw.trim() {
        "IT.NET.BNDW" => Ok(("IT.NET.BNDW", "Mbps")),
        "IT.NET.BNDW.PC" => Ok(("IT.NET.BNDW.PC", "bps_per_user")),
        _ => bail!("unknown World Bank indicator"),
    }
}

fn parse_export_year(raw: &str) -> Result<i16> {
    let year = parse_year_str(raw).ok_or_else(|| anyhow!("invalid World Bank export year"))?;
    if !(2000..=2100).contains(&year) {
        bail!("World Bank export year is outside 2000-2100");
    }
    Ok(year)
}

fn parse_export_value_str(raw: &str) -> Result<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("missing World Bank export value");
    }
    let value: f64 = trimmed
        .parse()
        .map_err(|_| anyhow!("invalid World Bank export value"))?;
    if !value.is_finite() || value < 0.0 {
        bail!("World Bank export value must be finite and non-negative");
    }
    Ok(value)
}

/// Parses a World Bank indicator response `[metadata, rows]` without trusting
/// the API `unit` field. `null`/empty values are skipped; malformed rows and
/// out-of-contract years/values reject the response.
pub fn parse_indicator_body(indicator: &str, body: &[u8]) -> Result<Vec<WorldBankPoint>> {
    let unit =
        unit_for_indicator(indicator).ok_or_else(|| anyhow!("unknown World Bank indicator"))?;
    let root: Value = serde_json::from_slice(body)
        .map_err(|_| anyhow!("World Bank indicator response is not valid JSON"))?;
    let root = root
        .as_array()
        .ok_or_else(|| anyhow!("World Bank indicator response must be a [metadata, rows] array"))?;
    if root.len() < 2 {
        bail!("World Bank indicator response must contain metadata and rows");
    }
    let rows = root[1]
        .as_array()
        .ok_or_else(|| anyhow!("World Bank indicator rows must be an array"))?;
    let mut points = Vec::with_capacity(rows.len());
    for row in rows {
        let object = row
            .as_object()
            .ok_or_else(|| anyhow!("World Bank indicator row must be an object"))?;
        let row_indicator = object
            .get("indicator")
            .and_then(Value::as_object)
            .and_then(|indicator| indicator.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .ok_or_else(|| anyhow!("World Bank row is missing indicator.id"))?;
        if row_indicator != indicator {
            bail!("World Bank row indicator.id does not match the requested indicator");
        }
        let country_iso3 = object
            .get("countryiso3code")
            .and_then(Value::as_str)
            .and_then(validate_iso3)
            .ok_or_else(|| anyhow!("World Bank row has an invalid countryiso3code"))?;
        let year = parse_year_value(object.get("date"))
            .ok_or_else(|| anyhow!("World Bank row has an invalid date"))?;
        if !(2000..=2100).contains(&year) {
            bail!("World Bank row year is outside 2000-2100");
        }
        let value = match object.get("value") {
            None | Some(Value::Null) => continue,
            Some(Value::String(text)) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let parsed: f64 = trimmed
                    .parse()
                    .map_err(|_| anyhow!("World Bank row has an invalid value"))?;
                if !parsed.is_finite() || parsed < 0.0 {
                    bail!("World Bank row value must be finite and non-negative");
                }
                parsed
            }
            Some(Value::Number(number)) => {
                let parsed = number
                    .as_f64()
                    .ok_or_else(|| anyhow!("World Bank row has an invalid value"))?;
                if !parsed.is_finite() || parsed < 0.0 {
                    bail!("World Bank row value must be finite and non-negative");
                }
                parsed
            }
            Some(_) => bail!("World Bank row has an invalid value"),
        };
        points.push(WorldBankPoint {
            country_iso3,
            year,
            indicator: indicator.to_string(),
            value,
            unit: unit.to_string(),
        });
    }
    Ok(points)
}

/// Parses the offline fallback CSV with exactly
/// `country_iso3,year,indicator,value`.
pub fn parse_worldbank_export_csv(bytes: &[u8]) -> Result<Vec<WorldBankPoint>> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .trim(csv::Trim::All)
        .flexible(false)
        .from_reader(bytes);
    let mut records = reader.records();
    let header = match records.next() {
        Some(Ok(record)) => record,
        Some(Err(_)) => bail!("invalid World Bank CSV header"),
        None => bail!("empty World Bank CSV input"),
    };
    if header.len() != EXPORT_CSV_COLUMNS.len() {
        bail!("World Bank CSV must contain exactly the four contract columns");
    }
    let mut columns = HashMap::new();
    for (index, field) in header.iter().enumerate() {
        let name = field.trim().to_ascii_lowercase();
        if !EXPORT_CSV_COLUMNS.contains(&name.as_str()) || columns.insert(name, index).is_some() {
            bail!("World Bank CSV contains an unexpected or duplicate column");
        }
    }
    for column in EXPORT_CSV_COLUMNS {
        if !columns.contains_key(column) {
            bail!("World Bank CSV is missing a required column");
        }
    }
    let mut points = Vec::new();
    for record in records {
        let record = record.map_err(|_| anyhow!("malformed World Bank CSV row"))?;
        if record.len() != EXPORT_CSV_COLUMNS.len() {
            bail!("malformed World Bank CSV row");
        }
        let field = |name: &str| record.get(columns[name]).unwrap_or_default().trim();
        let country_iso3 =
            validate_iso3(field("country_iso3")).ok_or_else(|| anyhow!("invalid country_iso3"))?;
        let year = parse_export_year(field("year"))?;
        let (indicator, unit) = normalize_export_indicator(field("indicator"))?;
        let value = parse_export_value_str(field("value"))?;
        points.push(WorldBankPoint {
            country_iso3,
            year,
            indicator: indicator.to_string(),
            value,
            unit: unit.to_string(),
        });
    }
    Ok(points)
}

fn parse_export_json_row(value: &Value) -> Result<WorldBankPoint> {
    let object = value
        .as_object()
        .ok_or_else(|| anyhow!("World Bank export row must be an object"))?;
    let country_iso3 = object
        .get("country_iso3")
        .and_then(Value::as_str)
        .and_then(validate_iso3)
        .ok_or_else(|| anyhow!("World Bank export row has an invalid country_iso3"))?;
    let year = match object.get("year") {
        Some(Value::Number(number)) => number
            .as_i64()
            .and_then(|value| i16::try_from(value).ok())
            .filter(|year| (2000..=2100).contains(year))
            .ok_or_else(|| anyhow!("World Bank export row has an invalid year"))?,
        Some(Value::String(text)) => parse_export_year(text)?,
        _ => bail!("World Bank export row has an invalid year"),
    };
    let indicator_raw = object
        .get("indicator")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("World Bank export row is missing indicator"))?;
    let (indicator, unit) = normalize_export_indicator(indicator_raw)?;
    let value = match object.get("value") {
        Some(Value::Number(number)) => number
            .as_f64()
            .filter(|value| value.is_finite() && *value >= 0.0)
            .ok_or_else(|| anyhow!("World Bank export row has an invalid value"))?,
        Some(Value::String(text)) => parse_export_value_str(text)?,
        _ => bail!("World Bank export row has an invalid value"),
    };
    Ok(WorldBankPoint {
        country_iso3,
        year,
        indicator: indicator.to_string(),
        value,
        unit: unit.to_string(),
    })
}

/// Parses the offline fallback JSON `{"rows":[...]}` or top-level array.
pub fn parse_worldbank_export_json(bytes: &[u8]) -> Result<Vec<WorldBankPoint>> {
    let root: Value = serde_json::from_slice(bytes)
        .map_err(|_| anyhow!("World Bank export is not valid JSON"))?;
    let rows = match &root {
        Value::Array(rows) => rows,
        Value::Object(object) => object
            .get("rows")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("World Bank export object must contain a rows array"))?,
        _ => bail!("World Bank export must be an array or an object with rows"),
    };
    rows.iter().map(parse_export_json_row).collect()
}

pub(crate) fn validate_points(points: &[WorldBankPoint]) -> Result<()> {
    for point in points {
        if unit_for_indicator(&point.indicator).is_none() {
            bail!("invalid World Bank indicator");
        }
        if !(2000..=2100).contains(&point.year) {
            bail!("World Bank year is outside 2000-2100");
        }
        if !point.value.is_finite() || point.value < 0.0 {
            bail!("World Bank value must be finite and non-negative");
        }
        if validate_iso3(&point.country_iso3).is_none() {
            bail!("invalid World Bank country_iso3");
        }
    }
    Ok(())
}

pub(crate) async fn load_in_scope_iso3(conn: &mut PgConnection) -> Result<HashMap<String, String>> {
    let scope_rows: Vec<(String, String)> =
        sqlx::query_as("SELECT code::text, iso3 FROM geo_countries WHERE in_scope")
            .fetch_all(&mut *conn)
            .await?;
    Ok(scope_rows
        .into_iter()
        .map(|(code, iso3)| (iso3.trim().to_ascii_uppercase(), code))
        .collect())
}

pub(crate) fn map_points_to_scope(
    points: &[WorldBankPoint],
    scope: &HashMap<String, String>,
) -> BTreeMap<(String, i16, String), (f64, &'static str)> {
    let mut mapped: BTreeMap<(String, i16, String), (f64, &'static str)> = BTreeMap::new();
    for point in points {
        let iso3 = point.country_iso3.trim().to_ascii_uppercase();
        let Some(country_code) = scope.get(&iso3) else {
            continue;
        };
        let Some(unit) = unit_for_indicator(&point.indicator) else {
            continue;
        };
        mapped.insert(
            (country_code.clone(), point.year, point.indicator.clone()),
            (point.value, unit),
        );
    }
    mapped
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn sync_worldbank_points(
    pool: &PgPool,
    points: &[WorldBankPoint],
    file_sha256: Option<&str>,
    changed_indicators: &[&str],
) -> Result<RunStats> {
    sync_country_bandwidth_points(
        pool,
        SOURCE,
        DATASET_NAME,
        DATE_RANGE,
        points,
        file_sha256,
        changed_indicators,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn sync_country_bandwidth_points(
    pool: &PgPool,
    source_key: &str,
    dataset_name: &str,
    dataset_version: &str,
    points: &[WorldBankPoint],
    file_sha256: Option<&str>,
    changed_indicators: &[&str],
) -> Result<RunStats> {
    validate_points(points)?;
    if changed_indicators.is_empty() {
        bail!("no World Bank indicators to process");
    }
    for indicator in changed_indicators {
        if unit_for_indicator(indicator).is_none() {
            bail!("invalid World Bank indicator");
        }
        if !points.iter().any(|point| point.indicator == *indicator) {
            bail!("missing World Bank points for indicator {indicator}");
        }
    }

    let mut tx = pool.begin().await?;
    let scope = load_in_scope_iso3(&mut tx).await?;
    let mapped = map_points_to_scope(points, &scope);
    for indicator in changed_indicators {
        if !mapped
            .keys()
            .any(|(_, _, row_indicator)| row_indicator == indicator)
        {
            bail!("no in-scope World Bank points for indicator {indicator}");
        }
    }

    let run_started_at: DateTime<Utc> = sqlx::query_scalar(
        "SELECT GREATEST(
             now(),
             COALESCE(
                 (SELECT max(fetched_at) FROM network_country_bandwidth
                  WHERE source_key = $1),
                 now()
             )
         ) + interval '1 microsecond'",
    )
    .bind(source_key)
    .fetch_one(&mut *tx)
    .await?;

    let changed_count = mapped.len() as i64;
    for ((country_code, year, indicator), (value, unit)) in &mapped {
        sqlx::query(
            "INSERT INTO network_country_bandwidth
                 (source_key, country_code, year, indicator, value, unit,
                  fetched_at, active)
             VALUES ($1, $2::char(2), $3, $4, $5, $6, $7, true)
             ON CONFLICT (source_key, country_code, year, indicator) DO UPDATE SET
                 value = EXCLUDED.value,
                 unit = EXCLUDED.unit,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true,
                 updated_at = now()",
        )
        .bind(source_key)
        .bind(country_code)
        .bind(*year)
        .bind(indicator)
        .bind(*value)
        .bind(*unit)
        .bind(run_started_at)
        .execute(&mut *tx)
        .await?;
    }

    let indicator_filter: Vec<String> = changed_indicators
        .iter()
        .map(|indicator| (*indicator).to_string())
        .collect();
    sqlx::query(
        "UPDATE network_country_bandwidth
         SET active = false
         WHERE source_key = $1
           AND active
           AND fetched_at < $2
           AND indicator = ANY($3::text[])",
    )
    .bind(source_key)
    .bind(run_started_at)
    .bind(&indicator_filter)
    .execute(&mut *tx)
    .await?;

    let mut counts = Map::new();
    let mut active_total = 0_i64;
    for indicator in INDICATORS {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM network_country_bandwidth
             WHERE source_key = $1 AND indicator = $2 AND active",
        )
        .bind(source_key)
        .bind(indicator)
        .fetch_one(&mut *tx)
        .await?;
        active_total += count;
        counts.insert(indicator.to_string(), json!(count));
    }
    sqlx::query(
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, dataset_version,
              file_sha256, record_counts, status, started_at, finished_at)
         VALUES ($1, 'PERFORMANCE', $2, $3, $4, $5, 'SUCCEEDED', $6, $6)",
    )
    .bind(source_key)
    .bind(dataset_name)
    .bind(dataset_version)
    .bind(file_sha256)
    .bind(Value::Object(counts))
    .bind(run_started_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(RunStats {
        seen: active_total,
        changed: changed_count,
        skipped: false,
    })
}

/// Offline fallback import. Dry runs parse/validate, map unique in-scope rows
/// and return a summary without writing; writes require both indicators and
/// the source gate. (The DB-free CLI dry-run reports parsed row count instead.)
pub async fn import_worldbank_export(
    pool: &PgPool,
    format: WorldBankExportFormat,
    bytes: &[u8],
    dry_run: bool,
) -> Result<ImportSummary> {
    let points = match format {
        WorldBankExportFormat::Csv => parse_worldbank_export_csv(bytes)?,
        WorldBankExportFormat::Json => parse_worldbank_export_json(bytes)?,
    };
    if dry_run {
        validate_points(&points)?;
        let mut conn = pool.acquire().await?;
        let scope = load_in_scope_iso3(&mut conn).await?;
        let mapped = map_points_to_scope(&points, &scope);
        return Ok(ImportSummary {
            accepted: mapped.len(),
            ..Default::default()
        });
    }
    if !http_cache::source_gate_open(pool, SOURCE).await? {
        bail!("source gate blocked: {SOURCE}");
    }
    let min_year = points
        .iter()
        .map(|point| point.year)
        .min()
        .ok_or_else(|| anyhow!("World Bank export has no points"))?;
    let max_year = points
        .iter()
        .map(|point| point.year)
        .max()
        .ok_or_else(|| anyhow!("World Bank export has no points"))?;
    let dataset_version = format!("{min_year}:{max_year}");
    let file_sha256 = http_cache::sha256_hex(bytes);
    let stats = sync_country_bandwidth_points(
        pool,
        SOURCE,
        DATASET_NAME,
        &dataset_version,
        &points,
        Some(file_sha256.as_str()),
        &INDICATORS,
    )
    .await?;
    Ok(ImportSummary {
        accepted: usize::try_from(stats.changed.max(0)).unwrap_or(0),
        ..Default::default()
    })
}

pub async fn run_worldbank_bandwidth_with_points(
    pool: &PgPool,
    points: &[WorldBankPoint],
    file_sha256: Option<&str>,
) -> Result<RunStats> {
    if !http_cache::source_gate_open(pool, SOURCE).await? {
        bail!("source gate blocked: {SOURCE}");
    }
    sync_worldbank_points(pool, points, file_sha256, &INDICATORS).await
}

fn indicator_url(base_url: &str, indicator: &str) -> String {
    format!(
        "{}/country/all/indicator/{}?format=json&per_page=20000&date={}",
        base_url.trim_end_matches('/'),
        indicator,
        DATE_RANGE
    )
}

async fn record_error_key(
    pool: &PgPool,
    key: &str,
    now: DateTime<Utc>,
    status: http_cache::ErrorStatus,
    message: &str,
    next_allowed_at: Option<DateTime<Utc>>,
) {
    if let Err(error) =
        http_cache::record_error(pool, SOURCE, key, now, status, message, next_allowed_at).await
    {
        tracing::error!(%error, key, "World Bank cache error write failed");
    }
}

enum IndicatorFetch {
    Changed {
        body: Vec<u8>,
        sha256: String,
        etag: Option<String>,
        last_modified: Option<String>,
    },
    NotModified,
    Unchanged,
}

async fn fetch_indicator(
    pool: &PgPool,
    client: &reqwest::Client,
    base_url: &str,
    indicator: &str,
    now: DateTime<Utc>,
    cap: &http_cache::RequestCap,
) -> Result<IndicatorFetch> {
    let key = cache_request_key(indicator);
    let label = format!("World Bank {indicator}");
    let url = indicator_url(base_url, indicator);
    let outcome = http_cache::fetch_conditional(
        pool,
        client,
        cap,
        now,
        http_cache::ConditionalFetch {
            source_key: SOURCE,
            label: &label,
            request_key: &key,
            url: &url,
            user_agent: USER_AGENT_VALUE,
            max_body_bytes: MAX_BODY_BYTES,
            max_attempts: MAX_ATTEMPTS,
            backoff_base: BACKOFF_BASE,
            backoff_max: BACKOFF_MAX,
            max_retry_after_sleep: MAX_RETRY_AFTER_SLEEP,
            require_prior_for_304: true,
        },
    )
    .await?;
    Ok(match outcome {
        http_cache::FetchOutcome::NotModified { .. } => IndicatorFetch::NotModified,
        http_cache::FetchOutcome::Unchanged { .. } => IndicatorFetch::Unchanged,
        http_cache::FetchOutcome::Fetched {
            body,
            sha256,
            etag,
            last_modified,
        } => IndicatorFetch::Changed {
            body,
            sha256,
            etag,
            last_modified,
        },
    })
}

pub async fn run_worldbank_bandwidth(
    pool: &PgPool,
    client: &reqwest::Client,
    base_url: &str,
) -> Result<RunStats> {
    if !http_cache::source_gate_open(pool, SOURCE).await? {
        tracing::info!(source = SOURCE, "source gate blocked");
        return Ok(RunStats {
            skipped: true,
            ..RunStats::default()
        });
    }
    let now = Utc::now();
    let cap = http_cache::RequestCap::new(MAX_REQUESTS_PER_RUN);
    let mut fetched: Vec<(&'static str, IndicatorFetch)> = Vec::with_capacity(INDICATORS.len());
    let mut budget_reserved = false;
    for indicator in INDICATORS {
        let key = cache_request_key(indicator);
        if http_cache::cache_backoff_active(pool, SOURCE, &key, now).await? {
            bail!("World Bank {indicator} request is in cache backoff");
        }
        if !budget_reserved {
            if !http_cache::reserve_run_budget(pool, SOURCE, now).await? {
                tracing::info!(
                    source = SOURCE,
                    "World Bank budget exhausted; skipping fetch"
                );
                return Ok(RunStats {
                    skipped: true,
                    ..RunStats::default()
                });
            }
            budget_reserved = true;
        }
        let outcome = fetch_indicator(pool, client, base_url, indicator, now, &cap).await?;
        fetched.push((indicator, outcome));
    }

    let mut parsed: HashMap<String, Vec<WorldBankPoint>> = HashMap::new();
    for (indicator, outcome) in &fetched {
        if let IndicatorFetch::Changed { body, .. } = outcome {
            match parse_indicator_body(indicator, body) {
                Ok(points) => {
                    if points.is_empty() {
                        let key = cache_request_key(indicator);
                        let message =
                            format!("World Bank {indicator} response contains no usable points");
                        record_error_key(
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
                    parsed.insert((*indicator).to_string(), points);
                }
                Err(error) => {
                    let key = cache_request_key(indicator);
                    let message = format!(
                        "World Bank {indicator} response rejected: {}",
                        http_cache::without_url_message(&error)
                    );
                    record_error_key(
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
            }
        }
    }

    for (indicator, outcome) in &fetched {
        if matches!(outcome, IndicatorFetch::Changed { .. }) {
            continue;
        }
        let has_rows: bool = sqlx::query_scalar(
            "SELECT EXISTS(
                 SELECT 1 FROM network_country_bandwidth
                 WHERE source_key = $1 AND indicator = $2 AND active
             )",
        )
        .bind(SOURCE)
        .bind(*indicator)
        .fetch_one(pool)
        .await?;
        if !has_rows {
            let key = cache_request_key(indicator);
            let message = match outcome {
                IndicatorFetch::NotModified => {
                    format!("World Bank {indicator} returned 304 without prior rows")
                }
                _ => {
                    format!("World Bank {indicator} returned unchanged content without prior rows")
                }
            };
            record_error_key(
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
    }

    let mut changed_indicators: Vec<&'static str> = Vec::new();
    for (indicator, outcome) in &fetched {
        if matches!(outcome, IndicatorFetch::Changed { .. }) {
            changed_indicators.push(*indicator);
        }
    }
    if changed_indicators.is_empty() {
        for indicator in INDICATORS {
            let key = cache_request_key(indicator);
            http_cache::record_not_modified(pool, SOURCE, &key, now).await?;
        }
        return Ok(RunStats::default());
    }

    let mut hasher = Sha256::new();
    let mut changed_points = Vec::new();
    for indicator in INDICATORS {
        let Some((_, outcome)) = fetched.iter().find(|(name, _)| *name == indicator) else {
            continue;
        };
        if let IndicatorFetch::Changed { body, .. } = outcome {
            hasher.update(body);
            if let Some(points) = parsed.remove(indicator) {
                changed_points.extend(points);
            }
        }
    }
    let changed_sha256 = hex::encode(hasher.finalize());
    let stats = match sync_worldbank_points(
        pool,
        &changed_points,
        Some(changed_sha256.as_str()),
        &changed_indicators,
    )
    .await
    {
        Ok(stats) => stats,
        Err(error) => {
            let message = format!(
                "World Bank snapshot sync failed: {}",
                http_cache::without_url_message(&error)
            );
            for indicator in &changed_indicators {
                let key = cache_request_key(indicator);
                record_error_key(
                    pool,
                    &key,
                    now,
                    http_cache::ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
            }
            return Err(error);
        }
    };
    for (indicator, outcome) in &fetched {
        let key = cache_request_key(indicator);
        match outcome {
            IndicatorFetch::Changed {
                sha256,
                etag,
                last_modified,
                ..
            } => {
                http_cache::record_success(
                    pool,
                    SOURCE,
                    &key,
                    now,
                    etag.as_deref(),
                    last_modified.as_deref(),
                    sha256,
                )
                .await?;
            }
            IndicatorFetch::NotModified | IndicatorFetch::Unchanged => {
                http_cache::record_not_modified(pool, SOURCE, &key, now).await?;
            }
        }
    }
    Ok(stats)
}

/// Worker registration entry point.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    let base_url = policy
        .bulk_source_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_ENDPOINT);
    let client = http_cache::build_http_client(USER_AGENT_VALUE, CONNECT_TIMEOUT, REQUEST_TIMEOUT)
        .context("could not build the World Bank HTTP client")?;
    run_worldbank_bandwidth(pool, &client, base_url)
        .await
        .map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indicators_units_and_cache_keys_match_contract() {
        assert_eq!(SOURCE, "WORLD_BANK_BANDWIDTH");
        assert_eq!(WORKER, "worldbank-bandwidth");
        assert_eq!(INDICATORS, ["IT.NET.BNDW", "IT.NET.BNDW.PC"]);
        assert_eq!(DATE_RANGE, "2015:2026");
        assert_eq!(unit_for_indicator("IT.NET.BNDW"), Some("Mbps"));
        assert_eq!(unit_for_indicator("IT.NET.BNDW.PC"), Some("bps_per_user"));
        assert_eq!(unit_for_indicator("IT.OTHER"), None);
        assert_eq!(
            cache_request_key("IT.NET.BNDW"),
            "worldbank:indicator:IT.NET.BNDW"
        );
        assert_eq!(
            cache_request_key("IT.NET.BNDW.PC"),
            "worldbank:indicator:IT.NET.BNDW.PC"
        );
    }

    #[test]
    fn parser_normalizes_unit_and_skips_null_values() {
        let body = serde_json::to_vec(&json!([
            {"page": 1},
            [
                {"countryiso3code": "POL", "date": "2023", "value": 1.5,
                 "indicator": {"id": "IT.NET.BNDW"}, "unit": "different"},
                {"countryiso3code": "DEU", "date": "2024", "value": null,
                 "indicator": {"id": "IT.NET.BNDW"}},
                {"countryiso3code": "FRA", "date": "2022", "value": "",
                 "indicator": {"id": "IT.NET.BNDW"}}
            ]
        ]))
        .unwrap();
        let points = parse_indicator_body("IT.NET.BNDW", &body).unwrap();
        assert_eq!(points.len(), 1);
        assert_eq!(points[0].unit, "Mbps");
        assert_eq!(points[0].country_iso3, "POL");
    }
}
