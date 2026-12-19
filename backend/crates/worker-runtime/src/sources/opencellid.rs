//! OpenCelliD Poland country export (Phase C14a).
//!
//! The token-gated `GET /ocid/downloads?type=mcc&file=260.csv.gz` export is
//! downloaded once per run, decompressed in memory, parsed with an optional
//! exact CSV header, filtered to MCC 260, and batch-upserted into the
//! source-isolated `cell_sites` table. The real country export is headerless;
//! the first record is normally a data row.
//!
//! The API token is read only from `OPENCELLID_API_KEY`. It is never logged,
//! stored, or used in `fetch_cache`: conditional requests use the redacted
//! [`CACHE_REQUEST_KEY`], and all request errors use `reqwest::Error::without_url`.
//! The worker writes only `cell_sites`; it never touches UKE `stations`
//! /`network_sites`, C11 `broadcast_*`, C8a `amateur_*`, C12a `external_*`, or
//! C13a `infra_atlas_probe`.
//!
//! Coordinates are the published estimates. A row outside the Poland
//! envelope keeps `location = NULL`; it is never dropped or moved. `raw`
//! stores the sanitized CSV row (no token).

use std::collections::BTreeMap;
use std::io::Read;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use flate2::read::GzDecoder;
use reqwest::Url;
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, USER_AGENT};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

pub const SOURCE: &str = "OPENCELLID";
pub const DEFAULT_ENDPOINT: &str = "https://opencellid.org/ocid/downloads?type=mcc&file=260.csv.gz";
pub const REQUIRED_HOST: &str = "opencellid.org";
pub const API_KEY_ENV: &str = "OPENCELLID_API_KEY";
/// Redacted conditional-cache key. The real URL carries the token, so it must
/// never be used as `fetch_cache.request_key`.
pub const CACHE_REQUEST_KEY: &str = "opencellid:mcc:260";
pub const USER_AGENT_VALUE: &str = "rf-platform-opencellid/0.1";
pub const LICENSE: &str = "CC BY-SA 4.0";
pub const ATTRIBUTION: &str = "Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.";

/// Inclusive Poland envelope: `(min_lon, min_lat, max_lon, max_lat)`.
pub const POLAND_ENVELOPE: (f64, f64, f64, f64) = (13.0, 48.5, 25.0, 56.5);

/// A complete Poland export is far above this floor. A shorter snapshot is a
/// truncated download or an upstream filter change, not a legitimate update.
/// The 2026-12-07 live export had 38,274 valid MCC-260 rows (the 18-month
/// window), so 25,000 is the conservative floor; the half-of-current-active
/// guard protects later, smaller snapshots.
pub const MIN_ROWS: usize = 25_000;

pub const MAX_GZIP_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_CSV_BYTES: u64 = 256 * 1024 * 1024;

pub const CSV_HEADERS: [&str; 14] = [
    "radio",
    "mcc",
    "net",
    "area",
    "cell",
    "unit",
    "lon",
    "lat",
    "range",
    "samples",
    "changeable",
    "created",
    "updated",
    "averageSignal",
];
pub const CSV_HEADER: &str =
    "radio,mcc,net,area,cell,unit,lon,lat,range,samples,changeable,created,updated,averageSignal";

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// One initial request plus two retries for transient failures.
const MAX_ATTEMPTS: u32 = 3;
const BATCH_SIZE: usize = 1_000;
const BACKOFF_BASE: Duration = Duration::from_secs(2);
const BACKOFF_MAX: Duration = Duration::from_secs(30);

/// One normalized cell observation, ready for `cell_sites`.
#[derive(Debug, Clone, PartialEq)]
pub struct CellSite {
    pub external_id: String,
    pub radio: String,
    pub mcc: i16,
    pub mnc: i16,
    pub lac: i64,
    pub cid: i64,
    pub pci_psc: Option<i32>,
    /// `(longitude, latitude)` only when the published coordinates fall inside
    /// the Poland envelope; otherwise `None` and the column stays NULL.
    pub location: Option<(f64, f64)>,
    pub range_m: Option<i32>,
    pub samples: Option<i32>,
    pub first_seen_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
    /// The sanitized CSV record, compactly stored as one JSON string. It
    /// contains no download token.
    pub raw: Value,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct ParseReport {
    /// Number of CSV data records; a leading header, if present, is excluded.
    pub rows: usize,
    pub non_mcc: usize,
    pub invalid_radio: usize,
    pub malformed: usize,
    /// Field-count histogram for rejected rows, so a schema variant can be
    /// identified from the next run without storing raw payloads.
    pub malformed_lengths: BTreeMap<usize, usize>,
    /// Which field/layout rejected the row, for the next diagnostic run.
    pub malformed_reasons: BTreeMap<&'static str, usize>,
    /// First few sanitized examples per reason; public cell CSV only, no token.
    pub malformed_examples: BTreeMap<&'static str, Vec<String>>,
    /// Valid rows that omitted the deprecated trailing `averageSignal` column.
    pub thirteen_column: usize,
    pub duplicates: usize,
    /// Unique valid MCC-260 rows, deduplicated last-wins and sorted by ID.
    pub cells: Vec<CellSite>,
}

enum Skipped {
    NonMcc,
    InvalidRadio,
    Malformed(&'static str),
}

fn field<'b>(fields: &[&'b str], index: usize) -> &'b str {
    fields.get(index).copied().unwrap_or("").trim()
}

fn parse_i64(value: &str) -> Option<i64> {
    value.parse::<i64>().ok()
}

fn parse_i32_positive(value: &str) -> Option<i32> {
    value.parse::<i32>().ok().filter(|value| *value >= 0)
}

fn parse_range(value: &str) -> Option<i32> {
    if value.is_empty() {
        return None;
    }
    parse_i32_positive(value)
}

fn parse_timestamp(value: &str) -> Option<DateTime<Utc>> {
    if value.is_empty() {
        return None;
    }
    let seconds = value.parse::<i64>().ok()?;
    DateTime::from_timestamp(seconds, 0)
}

fn parse_coordinate(value: &str) -> Option<f64> {
    if value.is_empty() {
        return None;
    }
    value.parse::<f64>().ok().filter(|value| value.is_finite())
}

fn parse_location(longitude: &str, latitude: &str) -> Option<(f64, f64)> {
    let (longitude, latitude) = (parse_coordinate(longitude)?, parse_coordinate(latitude)?);
    let (min_lon, min_lat, max_lon, max_lat) = POLAND_ENVELOPE;
    ((min_lon..=max_lon).contains(&longitude) && (min_lat..=max_lat).contains(&latitude))
        .then_some((longitude, latitude))
}

fn parse_record(record: &csv::StringRecord) -> Result<CellSite, Skipped> {
    let mut fields: Vec<&str> = record.iter().collect();

    if fields.len() == 13 {
        // Two 13-column variants occur: an omitted trailing `averageSignal`
        // (append) and an omitted middle `unit` (insert). Try both, but only
        // accept a layout whose lon/lat then land in the standard positions.
        let mut appended = fields.clone();
        appended.push("");
        if parse_location(appended[6], appended[7]).is_some() {
            fields = appended;
        } else {
            let mut inserted = fields.clone();
            inserted.insert(5, "");
            if parse_location(inserted[6], inserted[7]).is_some() {
                fields = inserted;
            } else {
                return Err(Skipped::Malformed("layout"));
            }
        }
    } else if fields.len() != 14 {
        return Err(Skipped::Malformed("layout"));
    }

    let mcc_raw = field(&fields, 1);
    let mcc = parse_i64(mcc_raw).ok_or(Skipped::Malformed("mcc"))?;
    if mcc != 260 {
        return Err(Skipped::NonMcc);
    }
    let mcc = i16::try_from(mcc).map_err(|_| Skipped::Malformed("mcc-range"))?;

    let radio = field(&fields, 0).to_ascii_uppercase();
    if !matches!(radio.as_str(), "GSM" | "UMTS" | "LTE" | "NR" | "CDMA") {
        return Err(Skipped::InvalidRadio);
    }

    let mnc = parse_i64(field(&fields, 2)).ok_or(Skipped::Malformed("mnc"))?;
    let mnc = i16::try_from(mnc)
        .ok()
        .filter(|mnc| *mnc >= 0)
        .ok_or(Skipped::Malformed("mnc-range"))?;
    let lac = parse_i64(field(&fields, 3))
        .filter(|lac| *lac >= 0)
        .ok_or(Skipped::Malformed("lac"))?;
    let cid = parse_i64(field(&fields, 4))
        .filter(|cid| *cid >= 0)
        .ok_or(Skipped::Malformed("cid"))?;

    let unit_raw = field(&fields, 5);
    // `-1` is the export's sentinel for an unknown PSC/PCI; treat it like an
    // empty column so the cell is kept without a unit component in its key.
    let pci_psc = if unit_raw.is_empty() || unit_raw == "-1" {
        None
    } else {
        Some(parse_i32_positive(unit_raw).ok_or(Skipped::Malformed("unit"))?)
    };

    let external_id = match pci_psc {
        Some(unit) => format!("{radio}:{mcc}:{mnc}:{lac}:{cid}:{unit}"),
        None => format!("{radio}:{mcc}:{mnc}:{lac}:{cid}"),
    };

    let mut raw = Vec::with_capacity(CSV_HEADERS.len());
    for index in 0..CSV_HEADERS.len() {
        raw.extend_from_slice(record.get(index).unwrap_or("").as_bytes());
        if index + 1 < CSV_HEADERS.len() {
            raw.push(b',');
        }
    }
    let raw = Value::String(String::from_utf8_lossy(&raw).into_owned());

    Ok(CellSite {
        external_id,
        radio,
        mcc,
        mnc,
        lac,
        cid,
        pci_psc,
        location: parse_location(field(&fields, 6), field(&fields, 7)),
        range_m: parse_range(field(&fields, 8)),
        samples: parse_range(field(&fields, 9)),
        first_seen_at: parse_timestamp(field(&fields, 11)),
        updated_at: parse_timestamp(field(&fields, 12)),
        raw,
    })
}

fn ingest_record(
    record: &csv::StringRecord,
    report: &mut ParseReport,
    by_id: &mut BTreeMap<String, CellSite>,
) {
    report.rows += 1;
    match parse_record(record) {
        Ok(cell) => {
            if record.len() == 13 {
                report.thirteen_column += 1;
            }
            if by_id.insert(cell.external_id.clone(), cell).is_some() {
                report.duplicates += 1;
            }
        }
        Err(Skipped::NonMcc) => report.non_mcc += 1,
        Err(Skipped::InvalidRadio) => report.invalid_radio += 1,
        Err(Skipped::Malformed(reason)) => {
            report.malformed += 1;
            *report.malformed_lengths.entry(record.len()).or_insert(0) += 1;
            *report.malformed_reasons.entry(reason).or_insert(0) += 1;
            let examples = report.malformed_examples.entry(reason).or_default();
            if examples.len() < 3 {
                let sample = record.iter().collect::<Vec<_>>().join(",");
                examples.push(sample.chars().take(200).collect());
            }
        }
    }
}

/// Parses a decompressed OpenCelliD CSV. The country export is headerless; if
/// the first record matches [`CSV_HEADER`] exactly it is skipped, and a
/// header-like first record that differs is a fatal schema drift. Malformed
/// rows are counted and skipped, and duplicate composite IDs are collapsed
/// last-wins.
pub fn parse_csv(bytes: &[u8]) -> Result<ParseReport> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(bytes);

    let mut records = reader.records();
    let first = records
        .next()
        .ok_or_else(|| anyhow!("OpenCelliD CSV is empty"))?
        .context("OpenCelliD CSV row could not be parsed")?;
    let first_fields: Vec<&str> = first.iter().map(str::trim).collect();
    let exact_header = first_fields == CSV_HEADERS;
    let header_like = first_fields.iter().any(|field| {
        CSV_HEADERS
            .iter()
            .any(|header| field.eq_ignore_ascii_case(header))
    });

    if header_like && !exact_header {
        bail!("OpenCelliD CSV header does not match the expected schema: expected {CSV_HEADER:?}");
    }

    let mut report = ParseReport::default();
    let mut by_id: BTreeMap<String, CellSite> = BTreeMap::new();
    if !exact_header {
        ingest_record(&first, &mut report, &mut by_id);
    }
    for record in records {
        let record = record.context("OpenCelliD CSV row could not be parsed")?;
        ingest_record(&record, &mut report, &mut by_id);
    }
    report.cells = by_id.into_values().collect();
    Ok(report)
}

/// Decompresses one gzip export payload with the production limits.
pub fn decode_payload(payload: &[u8]) -> Result<Vec<u8>> {
    decode_payload_with_limits(payload, MAX_GZIP_BYTES, MAX_CSV_BYTES)
}

/// Decompresses a gzip body (or accepts an already-decompressed CSV body) and
/// enforces both the compressed and decompressed size caps.
pub fn decode_payload_with_limits(
    payload: &[u8],
    max_compressed: u64,
    max_csv: u64,
) -> Result<Vec<u8>> {
    if payload.starts_with(&[0x1f, 0x8b]) {
        if payload.len() as u64 > max_compressed {
            bail!(
                "OpenCelliD gzip response is {} bytes, above the {max_compressed} byte compressed limit",
                payload.len()
            );
        }
        let decoder = GzDecoder::new(payload);
        let mut csv = Vec::new();
        decoder
            .take(max_csv.saturating_add(1))
            .read_to_end(&mut csv)
            .context("OpenCelliD gzip CSV could not be decompressed")?;
        if csv.len() as u64 > max_csv {
            bail!(
                "OpenCelliD decompressed CSV is {} bytes, above the {max_csv} byte decompressed limit",
                csv.len()
            );
        }
        Ok(csv)
    } else {
        if payload.len() as u64 > max_csv {
            bail!(
                "OpenCelliD decompressed CSV is {} bytes, above the {max_csv} byte decompressed limit",
                payload.len()
            );
        }
        Ok(payload.to_vec())
    }
}

/// Parses the checked-in/incoming gzip export.
pub fn parse_gzip(payload: &[u8]) -> Result<ParseReport> {
    parse_csv(&decode_payload(payload)?)
}

/// Rejects a short or collapsed snapshot before it can touch `cell_sites`. The
/// hard floor protects the first ingest; the half-of-current guard protects a
/// previously complete catalog from a still-above-floor truncation.
pub fn ensure_complete(total: usize, current_active: i64) -> Result<()> {
    if total < MIN_ROWS {
        bail!("OpenCelliD snapshot has {total} valid rows, below the {MIN_ROWS}-row minimum");
    }
    if current_active > 0 && (total as i64) * 2 < current_active {
        bail!(
            "OpenCelliD snapshot has {total} valid rows, below half of the current \
             {current_active} active cells"
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Token / URL handling
// ---------------------------------------------------------------------------

/// Reads the token through an injected lookup so the missing-key contract is
/// testable without mutating process-wide environment variables.
pub fn api_key_from_lookup(lookup: impl FnOnce(&str) -> Option<String>) -> Result<String> {
    lookup(API_KEY_ENV)
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty())
        .ok_or_else(|| anyhow!("{API_KEY_ENV} is not set"))
}

pub fn api_key_from_env() -> Result<String> {
    api_key_from_lookup(|name| std::env::var(name).ok())
}

/// Rejects any non-HTTPS production host other than the canonical OpenCelliD
/// host. Loopback endpoints are allowed for the offline mock server.
pub fn validate_endpoint(endpoint: &str) -> Result<()> {
    let url = Url::parse(endpoint).context("invalid OpenCelliD endpoint URL")?;
    if is_loopback(&url) {
        return Ok(());
    }
    if url.scheme() != "https" || url.host_str() != Some(REQUIRED_HOST) {
        bail!("OpenCelliD endpoint must use https://{REQUIRED_HOST}");
    }
    Ok(())
}

fn is_loopback(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    bare.parse::<std::net::IpAddr>()
        .map(|address| address.is_loopback())
        .unwrap_or(false)
}

/// Builds the token download URL and forces the Poland MCC 260 file even if a
/// stale catalog endpoint pointed at another export.
pub fn build_download_url(endpoint: &str, api_key: &str) -> Result<Url> {
    let api_key = api_key.trim();
    if api_key.is_empty() {
        bail!("{API_KEY_ENV} is not set");
    }
    let mut url = Url::parse(endpoint).context("invalid OpenCelliD endpoint URL")?;
    url.query_pairs_mut()
        .clear()
        .append_pair("type", "mcc")
        .append_pair("file", "260.csv.gz")
        .append_pair("token", api_key);
    Ok(url)
}

// ---------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------

struct FetchedSnapshot {
    body: Vec<u8>,
    etag: Option<String>,
    last_modified: Option<String>,
    sha256: String,
}

fn header_value(response: &reqwest::Response, name: reqwest::header::HeaderName) -> Option<String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

fn retry_delay(url: &Url, attempt: u32) -> Duration {
    if is_loopback(url) {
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

async fn record_cache_error(
    pool: &PgPool,
    now: DateTime<Utc>,
    status: fetch_runtime::ErrorStatus,
    message: &str,
    next_allowed_at: Option<DateTime<Utc>>,
) {
    if let Err(error) = fetch_runtime::record_error(
        pool,
        SOURCE,
        CACHE_REQUEST_KEY,
        now,
        status,
        message,
        next_allowed_at,
    )
    .await
    {
        tracing::error!(%error, "OpenCelliD cache error write failed");
    }
}

/// OpenCelliD sometimes returns its rate-limit/auth errors as HTTP 200 JSON
/// instead of a 4xx status. Detect the `{"status":"error","message":"..."}`
/// envelope before treating the body as gzip/CSV.
fn api_error_message(body: &[u8]) -> Option<String> {
    let first = body.iter().position(|byte| !byte.is_ascii_whitespace())?;
    if body[first] != b'{' {
        return None;
    }
    let value: Value = serde_json::from_slice(&body[first..]).ok()?;
    if value.get("status").and_then(Value::as_str) != Some("error") {
        return None;
    }
    Some(
        value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown API error")
            .to_string(),
    )
}

/// The download quota resets at UTC midnight; retry a few minutes later.
fn next_utc_midnight(now: DateTime<Utc>) -> DateTime<Utc> {
    now.date_naive()
        .succ_opt()
        .unwrap_or(now.date_naive())
        .and_hms_opt(0, 5, 0)
        .expect("00:05 is a valid time")
        .and_utc()
}

/// Fetches the gzip export with conditional headers. `Ok(None)` is a 304 and
/// leaves the last snapshot untouched. 401/429 write a next-day budget gate;
/// the local two-download budget resets at UTC midnight; 5xx is retried up to
/// [`MAX_ATTEMPTS`] total attempts with backoff.
///
/// A 304 still consumed the daily budget reservation made by [`run_inner`].
/// This conservative tradeoff keeps the shared budget accounting simple.
async fn fetch_snapshot(
    pool: &PgPool,
    client: &reqwest::Client,
    url: &Url,
    now: DateTime<Utc>,
) -> Result<Option<FetchedSnapshot>> {
    let conditional = fetch_runtime::conditional_headers(pool, SOURCE, CACHE_REQUEST_KEY).await?;
    let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, CACHE_REQUEST_KEY).await?;
    let mut last_error = String::new();

    for attempt in 0..MAX_ATTEMPTS {
        let mut request = client.get(url.clone()).header(USER_AGENT, USER_AGENT_VALUE);
        if let Some(etag) = conditional.etag.as_deref() {
            request = request.header(IF_NONE_MATCH, etag);
        }
        if let Some(last_modified) = conditional.last_modified.as_deref() {
            request = request.header(IF_MODIFIED_SINCE, last_modified);
        }

        let response = match request.send().await {
            Ok(response) => response,
            Err(error) => {
                last_error = format!("request failed: {}", error.without_url());
                if attempt + 1 >= MAX_ATTEMPTS {
                    break;
                }
                let delay = retry_delay(url, attempt);
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                continue;
            }
        };

        let status = response.status();
        let etag = header_value(&response, ETAG);
        let last_modified = header_value(&response, LAST_MODIFIED);

        if status == reqwest::StatusCode::NOT_MODIFIED {
            // The daily budget reservation was already spent before this
            // conditional request; a 304 intentionally does not refund it.
            fetch_runtime::record_not_modified(pool, SOURCE, CACHE_REQUEST_KEY, now).await?;
            return Ok(None);
        }
        if status == reqwest::StatusCode::UNAUTHORIZED
            || status == reqwest::StatusCode::TOO_MANY_REQUESTS
        {
            let next_day = now + chrono::Duration::hours(24);
            let error_status = if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                fetch_runtime::ErrorStatus::RateLimited
            } else {
                fetch_runtime::ErrorStatus::Error
            };
            record_cache_error(
                pool,
                now,
                error_status,
                &format!("OpenCelliD HTTP {status}"),
                Some(next_day),
            )
            .await;
            bail!("OpenCelliD download failed: HTTP {status}");
        }
        if status.is_server_error() {
            last_error = format!("HTTP {status}");
            if attempt + 1 >= MAX_ATTEMPTS {
                break;
            }
            let delay = retry_delay(url, attempt);
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            continue;
        }
        if !status.is_success() {
            record_cache_error(
                pool,
                now,
                fetch_runtime::ErrorStatus::Error,
                &format!("OpenCelliD HTTP {status}"),
                None,
            )
            .await;
            bail!("OpenCelliD download failed: HTTP {status}");
        }

        if response
            .content_length()
            .is_some_and(|length| length > MAX_GZIP_BYTES)
        {
            record_cache_error(
                pool,
                now,
                fetch_runtime::ErrorStatus::Error,
                "OpenCelliD response exceeds the 16 MiB gzip limit",
                None,
            )
            .await;
            bail!("OpenCelliD gzip response exceeds the 16 MiB limit");
        }
        let bytes = match response.bytes().await {
            Ok(bytes) => bytes,
            Err(error) => {
                last_error = format!("body read failed: {}", error.without_url());
                if attempt + 1 >= MAX_ATTEMPTS {
                    break;
                }
                let delay = retry_delay(url, attempt);
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                continue;
            }
        };
        if bytes.len() as u64 > MAX_GZIP_BYTES {
            record_cache_error(
                pool,
                now,
                fetch_runtime::ErrorStatus::Error,
                "OpenCelliD response exceeds the 16 MiB gzip limit",
                None,
            )
            .await;
            bail!("OpenCelliD gzip response exceeds the 16 MiB limit");
        }
        if let Some(api_error) = api_error_message(&bytes) {
            let rate_limited = api_error.contains("RATE_LIMITED");
            let next_allowed_at = rate_limited.then(|| next_utc_midnight(now));
            record_cache_error(
                pool,
                now,
                if rate_limited {
                    fetch_runtime::ErrorStatus::RateLimited
                } else {
                    fetch_runtime::ErrorStatus::Error
                },
                &format!("OpenCelliD API error: {api_error}"),
                next_allowed_at,
            )
            .await;
            bail!("OpenCelliD API error: {api_error}");
        }
        let sha256 = hex::encode(Sha256::digest(&bytes));
        if previous_hash.as_deref() == Some(sha256.as_str()) {
            fetch_runtime::record_not_modified(pool, SOURCE, CACHE_REQUEST_KEY, now).await?;
            return Ok(None);
        }
        return Ok(Some(FetchedSnapshot {
            body: bytes.to_vec(),
            etag,
            last_modified,
            sha256,
        }));
    }

    record_cache_error(
        pool,
        now,
        fetch_runtime::ErrorStatus::Error,
        "OpenCelliD download failed",
        None,
    )
    .await;
    bail!("OpenCelliD download failed after {MAX_ATTEMPTS} attempts: {last_error}");
}

// ---------------------------------------------------------------------------
// Database writes
// ---------------------------------------------------------------------------

/// Upserts one complete snapshot in a single transaction and marks cells
/// missing from the snapshot inactive. Rows are never deleted.
async fn sync_snapshot(
    pool: &PgPool,
    cells: &[CellSite],
    now: DateTime<Utc>,
    license: &str,
    attribution: &str,
    rows_seen: usize,
) -> Result<RunStats> {
    let mut tx = pool.begin().await?;

    let current_active: i64 =
        sqlx::query_scalar("SELECT count(*) FROM cell_sites WHERE source_key = $1 AND active")
            .bind(SOURCE)
            .fetch_one(&mut *tx)
            .await?;
    ensure_complete(cells.len(), current_active)?;

    for chunk in cells.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO cell_sites
                 (source_key, external_id, radio, mcc, mnc, lac, cid, pci_psc,
                  location, range_m, samples, first_seen_at, updated_at,
                  fetched_at, active, license, attribution, raw)
             ",
        );
        query.push_values(chunk, |mut row, cell| {
            row.push_bind(SOURCE)
                .push_bind(&cell.external_id)
                .push_bind(&cell.radio)
                .push_bind(cell.mcc)
                .push_bind(cell.mnc)
                .push_bind(cell.lac)
                .push_bind(cell.cid)
                .push_bind(cell.pci_psc);
            match cell.location {
                Some((longitude, latitude)) => {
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
            row.push_bind(cell.range_m)
                .push_bind(cell.samples)
                .push_bind(cell.first_seen_at)
                .push_bind(cell.updated_at)
                .push_bind(now)
                .push_bind(true)
                .push_bind(license)
                .push_bind(attribution)
                .push_bind(&cell.raw);
        });
        query.push(
            " ON CONFLICT (source_key, external_id) DO UPDATE SET
                 radio = EXCLUDED.radio,
                 mcc = EXCLUDED.mcc,
                 mnc = EXCLUDED.mnc,
                 lac = EXCLUDED.lac,
                 cid = EXCLUDED.cid,
                 pci_psc = EXCLUDED.pci_psc,
                 location = EXCLUDED.location,
                 range_m = EXCLUDED.range_m,
                 samples = EXCLUDED.samples,
                 first_seen_at = LEAST(cell_sites.first_seen_at, EXCLUDED.first_seen_at),
                 updated_at = GREATEST(cell_sites.updated_at, EXCLUDED.updated_at),
                 fetched_at = EXCLUDED.fetched_at,
                 active = true,
                 license = EXCLUDED.license,
                 attribution = EXCLUDED.attribution,
                 raw = EXCLUDED.raw",
        );
        query.build().execute(&mut *tx).await?;
    }

    sqlx::query(
        "UPDATE cell_sites
         SET active = false
         WHERE source_key = $1 AND active AND fetched_at < $2",
    )
    .bind(SOURCE)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(RunStats {
        seen: rows_seen as i64,
        changed: cells.len() as i64,
        skipped: false,
    })
}

// ---------------------------------------------------------------------------
// Run
// ---------------------------------------------------------------------------

fn check_policy(policy: &SourcePolicy) -> Result<()> {
    if !policy.enabled {
        bail!("source OPENCELLID is disabled");
    }
    if policy.license_status != "approved" {
        bail!(
            "source OPENCELLID is not approved (licence status {})",
            policy.license_status
        );
    }
    Ok(())
}

async fn run_inner(
    pool: &PgPool,
    policy: &SourcePolicy,
    api_key: String,
) -> Result<Option<RunStats>> {
    check_policy(policy)?;
    let api_key = api_key.trim();
    if api_key.is_empty() {
        bail!("{API_KEY_ENV} is not set");
    }

    // The admin-visible worker_catalog endpoint is the operational source of
    // truth. `source_catalog.bulk_source_url` stays a test/ops override for
    // loopback mocks; production leaves it NULL.
    let catalog_endpoint: Option<String> =
        sqlx::query_scalar("SELECT endpoint FROM worker_catalog WHERE worker = 'opencellid'")
            .fetch_optional(pool)
            .await
            .context("failed to load the OpenCelliD worker endpoint")?;
    let endpoint = policy
        .bulk_source_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            catalog_endpoint
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
        })
        .unwrap_or(DEFAULT_ENDPOINT);
    validate_endpoint(endpoint)?;

    let now = Utc::now();
    let budget = fetch_runtime::reserve_daily_budget(pool, SOURCE, now).await?;
    if !budget.allowed {
        tracing::info!(
            next_allowed_at = ?budget.next_allowed_at,
            "OpenCelliD budget exhausted; skipping fetch"
        );
        return Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }));
    }

    let url = build_download_url(endpoint, api_key)?;
    let client = reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .user_agent(USER_AGENT_VALUE)
        .no_gzip()
        .http1_only()
        .build()?;

    let Some(fetched) = fetch_snapshot(pool, &client, &url, now).await? else {
        return Ok(None);
    };
    let report = parse_csv(&decode_payload(&fetched.body)?)?;

    let license = policy.license.as_deref().unwrap_or(LICENSE);
    let attribution = policy.attribution.as_deref().unwrap_or(ATTRIBUTION);
    let stats = sync_snapshot(pool, &report.cells, now, license, attribution, report.rows).await?;

    fetch_runtime::record_success(
        pool,
        SOURCE,
        CACHE_REQUEST_KEY,
        now,
        fetched.etag.as_deref(),
        fetched.last_modified.as_deref(),
        &fetched.sha256,
    )
    .await?;

    tracing::info!(
        seen = stats.seen,
        changed = stats.changed,
        non_mcc = report.non_mcc,
        invalid_radio = report.invalid_radio,
        malformed = report.malformed,
        malformed_lengths = ?report.malformed_lengths,
        malformed_reasons = ?report.malformed_reasons,
        malformed_examples = ?report.malformed_examples,
        thirteen_column = report.thirteen_column,
        duplicates = report.duplicates,
        "OpenCelliD snapshot upserted"
    );
    Ok(Some(stats))
}

/// Production entry point. Reads `OPENCELLID_API_KEY` before any network
/// request; a missing key is a clear error, not a download attempt.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    run_inner(pool, policy, api_key_from_env()?).await
}

/// Testable entry point with an explicit token. It follows exactly the same
/// path as [`run`] but avoids process-wide environment mutation in tests.
pub async fn run_with_key(
    pool: &PgPool,
    policy: &SourcePolicy,
    api_key: &str,
) -> Result<Option<RunStats>> {
    run_inner(pool, policy, api_key.to_string()).await
}
