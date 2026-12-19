//! PZK (przemienniki.net) all-mode Poland repeater map (Phase C8a).
//!
//! The export is a complete JSON snapshot with top-level `generated`, `masks`,
//! and `repeaters`. PZK's `country` tag is not trustworthy: the export contains
//! foreign repeaters mislabeled as `pl`. A row is kept only when it is not
//! deleted, is visible, has a callsign with a Polish prefix, and sits inside
//! the Poland bbox. Frequencies are stored as integer Hz and the offset is the
//! signed `rx - tx` difference.
//!
//! PZK is usable only under its private/non-commercial exception. The worker
//! writes `amateur_nodes`/`amateur_networks` only; it never touches UKE
//! `stations`/`network_sites` or C11 `broadcast_*`.

use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, NaiveDateTime, Utc};
use reqwest::header::USER_AGENT;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

pub const SOURCE: &str = "PZK";
const MAX_REQUESTS_PER_RUN: usize = 1;
pub const NETWORK_ID: &str = "PZK";
pub const LICENSE: &str = "PZK database rights (private/non-commercial only)";
pub const ATTRIBUTION: &str = "Dane: przemienniki.net / PZK";
pub const DEFAULT_ENDPOINT: &str = "https://przemienniki.net/export/rpts.json";
pub const USER_AGENT_VALUE: &str = "rf-platform-pzk/0.1";

const REQUEST_TIMEOUT_SECS: u64 = 60;
const MAX_BODY_BYTES: u64 = 8 * 1024 * 1024;
const BATCH_SIZE: usize = 500;
/// The smallest snapshot treated as complete. A shorter response is a fetch or
/// schema failure, not a legitimate daily update.
pub const PRUNE_MIN_ROWS: usize = 500;

/// Inclusive Poland clip `(latitude_min, longitude_min, latitude_max,
/// longitude_max)`. The foreign `DB0FBG` row sits at 50.88, 13.33 and falls
/// outside the western edge.
pub const POLAND_BBOX: (f64, f64, f64, f64) = (48.9, 14.0, 55.0, 24.3);

const MODE_MASKS: [(u64, &str); 8] = [
    (4, "FM"),
    (32, "D-STAR"),
    (256, "ATV"),
    (1024, "DMR"),
    (2048, "P25"),
    (4096, "C4FM"),
    (8192, "TETRA"),
    (16384, "M17"),
];

const STATUS_MASKS: [(u64, &str); 6] = [
    (1, "on_air"),
    (2, "off_air"),
    (4, "unknown"),
    (8, "testing"),
    (16, "building"),
    (32, "planned"),
];

/// Only technical fields are persisted. PZK `notes` may contain contact
/// email addresses, so it is never copied into `amateur_nodes.raw`.
const RAW_KEYS: &[&str] = &[
    "id",
    "qra",
    "status",
    "qrg_tx",
    "qrg_rx",
    "mode",
    "mode_txt",
    "band_txt",
    "qth",
    "country",
    "latitude",
    "longitude",
    "lat",
    "lng",
    "locator",
    "updated_at",
    "deleted",
    "visible",
    "hash",
];

/// One parsed PZK repeater row. `location` is `None` when neither the exact
/// point nor the locator-derived point is usable; the row is still kept with
/// `confidence = "LOW"` so the catalog does not silently lose repeaters.
#[derive(Debug, Clone, PartialEq)]
pub struct PzkRepeater {
    pub external_id: String,
    pub callsign: String,
    pub name: Option<String>,
    pub modes: Vec<String>,
    pub status: Option<String>,
    pub freq_hz: Option<i64>,
    pub offset_hz: Option<i64>,
    /// `(latitude, longitude)` after falling back from the exact point to
    /// the locator-derived `lat`/`lng`.
    pub location: Option<(f64, f64)>,
    pub confidence: &'static str,
    pub location_text: Option<String>,
    pub country_code: &'static str,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub raw: Value,
}

/// The complete snapshot plus the number of rows rejected by the filters.
#[derive(Debug, Clone, PartialEq)]
pub struct PzkSnapshot {
    pub generated: String,
    pub repeaters: Vec<PzkRepeater>,
    pub skipped: usize,
}

/// Decodes the PZK `mode` bitmask using the documented mask catalog.
pub fn decode_modes(mask: u64) -> Vec<String> {
    MODE_MASKS
        .iter()
        .filter(|(bit, _)| mask & bit != 0)
        .map(|(_, label)| (*label).to_string())
        .collect()
}

/// Decodes the PZK `status` bitmask. A combined mask deterministically picks
/// the first known bit in ascending order.
pub fn decode_status(mask: u64) -> Option<&'static str> {
    STATUS_MASKS
        .iter()
        .find(|(bit, _)| mask & bit != 0)
        .map(|(_, label)| *label)
}

/// Inclusive Poland bbox test in `(latitude, longitude)` order.
pub fn within_poland_bbox(latitude: f64, longitude: f64) -> bool {
    let (min_lat, min_lon, max_lat, max_lon) = POLAND_BBOX;
    (min_lat..=max_lat).contains(&latitude) && (min_lon..=max_lon).contains(&longitude)
}

fn text(object: &Map<String, Value>, key: &str) -> Option<String> {
    let value = object.get(key)?;
    let value = match value {
        Value::String(value) => value.trim(),
        _ => return None,
    };
    (!value.is_empty()).then(|| value.to_string())
}

fn scalar(object: &Map<String, Value>, key: &str) -> Option<String> {
    match object.get(key)? {
        Value::String(value) => {
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_string())
        }
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

fn number(object: &Map<String, Value>, key: &str) -> Option<f64> {
    let value = object.get(key)?;
    let parsed = match value {
        Value::Number(number) => number.as_f64()?,
        Value::String(raw) => raw.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    parsed.is_finite().then_some(parsed)
}

fn mask(object: &Map<String, Value>, key: &str) -> u64 {
    let Some(value) = object.get(key) else {
        return 0;
    };
    match value {
        Value::Number(number) => number.as_u64().unwrap_or(0),
        Value::String(raw) => raw.trim().parse::<u64>().unwrap_or(0),
        _ => 0,
    }
}

fn flag_is(object: &Map<String, Value>, key: &str, expected: &str) -> bool {
    scalar(object, key).as_deref() == Some(expected)
}

fn polish_callsign(callsign: &str) -> bool {
    let prefix: String = callsign
        .trim()
        .chars()
        .take(2)
        .collect::<String>()
        .to_ascii_uppercase();
    matches!(
        prefix.as_str(),
        "SP" | "SQ" | "SR" | "SN" | "SO" | "HF" | "3Z"
    )
}

fn mhz_to_hz(mhz: f64) -> Option<i64> {
    if !mhz.is_finite() || mhz <= 0.0 {
        return None;
    }
    let hz = (mhz * 1_000_000.0).round();
    (hz > 0.0 && hz <= i64::MAX as f64).then_some(hz as i64)
}

fn timestamp(object: &Map<String, Value>, key: &str) -> Option<DateTime<Utc>> {
    let raw = text(object, key)?;
    let raw = raw.strip_suffix(" UTC").unwrap_or(&raw).trim();
    if let Ok(value) = DateTime::parse_from_rfc3339(raw) {
        return Some(value.with_timezone(&Utc));
    }
    let naive = NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S")
        .or_else(|_| NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S"))
        .ok()?;
    Some(naive.and_utc())
}

/// Returns a usable Poland point. Zero/missing/out-of-bbox values are not
/// usable, which is exactly the condition that triggers the locator fallback.
fn point(object: &Map<String, Value>, lat_key: &str, lon_key: &str) -> Option<(f64, f64)> {
    let latitude = number(object, lat_key)?;
    let longitude = number(object, lon_key)?;
    within_poland_bbox(latitude, longitude).then_some((latitude, longitude))
}

/// Prefers the exact point (`HIGH`), falls back to the locator-derived point
/// (`MEDIUM`), and otherwise keeps the row without a location (`LOW`).
fn coordinates(object: &Map<String, Value>) -> (Option<(f64, f64)>, &'static str) {
    if let Some(point) = point(object, "latitude", "longitude") {
        return (Some(point), "HIGH");
    }
    if let Some(point) = point(object, "lat", "lng") {
        return (Some(point), "MEDIUM");
    }
    (None, "LOW")
}

fn technical_raw(object: &Map<String, Value>) -> Value {
    let mut raw = Map::new();
    for key in RAW_KEYS {
        if let Some(value) = object.get(*key) {
            raw.insert((*key).to_string(), value.clone());
        }
    }
    Value::Object(raw)
}

fn parse_row(object: &Map<String, Value>) -> Option<PzkRepeater> {
    if !flag_is(object, "deleted", "0") || !flag_is(object, "visible", "1") {
        return None;
    }

    let external_id = scalar(object, "id")?;
    let callsign = text(object, "qra")?;
    if !polish_callsign(&callsign) {
        return None;
    }

    let freq_hz = number(object, "qrg_tx").and_then(mhz_to_hz);
    let offset_hz = match (number(object, "qrg_tx"), number(object, "qrg_rx")) {
        (Some(tx), Some(rx)) if tx > 0.0 && rx > 0.0 => {
            let offset = ((rx - tx) * 1_000_000.0).round();
            (offset.abs() <= i64::MAX as f64).then_some(offset as i64)
        }
        _ => None,
    };

    let name = text(object, "qth");
    let modes = decode_modes(mask(object, "mode"));
    let status = decode_status(mask(object, "status")).map(str::to_string);
    let (location, confidence) = coordinates(object);

    Some(PzkRepeater {
        external_id,
        callsign,
        name: name.clone(),
        modes,
        status,
        freq_hz,
        offset_hz,
        location,
        confidence,
        location_text: name,
        country_code: "PL",
        last_seen_at: timestamp(object, "updated_at"),
        raw: technical_raw(object),
    })
}

/// Parses the complete PZK export. Rows that fail visibility, callsign, or
/// identity checks are counted in `skipped`; duplicate IDs collapse to the last
/// row and are counted as skipped. An unusable point does not drop a repeater:
/// it is retained with no location and `confidence = "LOW"`. Envelope/schema
/// errors fail the whole snapshot.
pub fn parse(body: &[u8]) -> Result<PzkSnapshot> {
    let payload: Value = serde_json::from_slice(body).context("PZK response is not valid JSON")?;
    let object = payload
        .as_object()
        .ok_or_else(|| anyhow!("PZK response is not a JSON object"))?;

    let generated = text(object, "generated")
        .ok_or_else(|| anyhow!("PZK response has no generated timestamp"))?;
    let masks = object
        .get("masks")
        .and_then(Value::as_object)
        .ok_or_else(|| anyhow!("PZK response has no masks object"))?;
    if masks.get("mode").and_then(Value::as_array).is_none()
        || masks.get("status").and_then(Value::as_array).is_none()
    {
        bail!("PZK response masks object has no mode/status catalog");
    }
    let rows = object
        .get("repeaters")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("PZK response has no repeaters array"))?;

    let mut repeaters: BTreeMap<String, PzkRepeater> = BTreeMap::new();
    let mut skipped = 0_usize;
    for row in rows {
        match row.as_object().and_then(parse_row) {
            Some(repeater) => {
                if repeaters
                    .insert(repeater.external_id.clone(), repeater)
                    .is_some()
                {
                    skipped += 1;
                }
            }
            None => skipped += 1,
        }
    }

    Ok(PzkSnapshot {
        generated,
        repeaters: repeaters.into_values().collect(),
        skipped,
    })
}

fn metadata(snapshot: &PzkSnapshot) -> Value {
    json!({
        "generated": snapshot.generated,
        "source_rows": snapshot.repeaters.len() + snapshot.skipped,
        "poland_rows": snapshot.repeaters.len(),
        "skipped_rows": snapshot.skipped,
        "geolocated_rows": snapshot
            .repeaters
            .iter()
            .filter(|repeater| repeater.location.is_some())
            .count(),
    })
}

async fn touch_network(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    now: DateTime<Utc>,
    snapshot: &PzkSnapshot,
    license: &str,
    attribution: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO amateur_networks
             (network_id, name, mode, operator, homepage, source_key, license,
              attribution, auth_mode, enabled, metadata, first_seen, last_seen,
              fetched_at)
         VALUES
             ('PZK', 'PZK repeater map', 'MULTI', 'Polski Związek Krótkofalowców',
              'https://przemienniki.net/', 'PZK', $1, $2, 'FREE_NO_KEY', true,
              $3, now(), $4, $4)
         ON CONFLICT (network_id) DO UPDATE SET
             last_seen = EXCLUDED.last_seen,
             fetched_at = EXCLUDED.fetched_at,
             metadata = EXCLUDED.metadata",
    )
    .bind(license)
    .bind(attribution)
    .bind(metadata(snapshot))
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn upsert_nodes(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    rows: &[&PzkRepeater],
    now: DateTime<Utc>,
    license: &str,
    attribution: &str,
) -> Result<()> {
    for chunk in rows.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO amateur_nodes
                 (network_id, external_id, callsign, name, modes, freq_hz,
                  offset_hz, location, location_text, country_code, status,
                  last_seen_at, source_key, license, attribution, confidence,
                  fetched_at, raw)
             ",
        );
        query.push_values(chunk, |mut row, repeater| {
            row.push_bind(NETWORK_ID)
                .push_bind(&repeater.external_id)
                .push_bind(&repeater.callsign)
                .push_bind(&repeater.name)
                .push_bind(&repeater.modes)
                .push_bind(repeater.freq_hz)
                .push_bind(repeater.offset_hz);
            match repeater.location {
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
            row.push_bind(&repeater.location_text)
                .push_bind(repeater.country_code)
                .push_bind(&repeater.status)
                .push_bind(repeater.last_seen_at)
                .push_bind(SOURCE)
                .push_bind(license)
                .push_bind(attribution)
                .push_bind(repeater.confidence)
                .push_bind(now)
                .push_bind(&repeater.raw);
        });
        query.push(
            " ON CONFLICT (network_id, external_id) DO UPDATE SET
                 callsign = EXCLUDED.callsign,
                 name = EXCLUDED.name,
                 modes = EXCLUDED.modes,
                 freq_hz = EXCLUDED.freq_hz,
                 offset_hz = EXCLUDED.offset_hz,
                 location = EXCLUDED.location,
                 location_text = EXCLUDED.location_text,
                 country_code = EXCLUDED.country_code,
                 status = EXCLUDED.status,
                 last_seen_at = EXCLUDED.last_seen_at,
                 license = EXCLUDED.license,
                 attribution = EXCLUDED.attribution,
                 confidence = EXCLUDED.confidence,
                 fetched_at = EXCLUDED.fetched_at,
                 raw = EXCLUDED.raw",
        );
        query.build().execute(&mut **tx).await?;
    }
    Ok(())
}

async fn sync_snapshot(
    pool: &PgPool,
    snapshot: &PzkSnapshot,
    now: DateTime<Utc>,
    license: &str,
    attribution: &str,
) -> Result<RunStats> {
    let node_count = snapshot.repeaters.len();
    let mut tx = pool.begin().await?;

    touch_network(&mut tx, now, snapshot, license, attribution).await?;

    let current: i64 =
        sqlx::query_scalar("SELECT count(*) FROM amateur_nodes WHERE network_id = $1")
            .bind(NETWORK_ID)
            .fetch_one(&mut *tx)
            .await?;

    let optouts: Vec<String> =
        sqlx::query_scalar("SELECT external_id FROM amateur_optouts WHERE network_id = $1")
            .bind(NETWORK_ID)
            .fetch_all(&mut *tx)
            .await?;
    if !optouts.is_empty() {
        sqlx::query(
            "DELETE FROM amateur_nodes
             WHERE network_id = $1 AND external_id = ANY($2::text[])",
        )
        .bind(NETWORK_ID)
        .bind(&optouts)
        .execute(&mut *tx)
        .await?;
    }

    let opted_out: std::collections::HashSet<&str> = optouts.iter().map(String::as_str).collect();
    let rows: Vec<&PzkRepeater> = snapshot
        .repeaters
        .iter()
        .filter(|repeater| !opted_out.contains(repeater.external_id.as_str()))
        .collect();
    upsert_nodes(&mut tx, &rows, now, license, attribution).await?;

    let written = rows.len() as i64;
    if node_count >= PRUNE_MIN_ROWS && (current == 0 || node_count as i64 * 2 >= current) {
        let pruned = sqlx::query(
            "DELETE FROM amateur_nodes
             WHERE network_id = $1 AND fetched_at < $2",
        )
        .bind(NETWORK_ID)
        .bind(now)
        .execute(&mut *tx)
        .await?
        .rows_affected() as i64;
        if pruned > 0 {
            tracing::info!(
                pruned,
                written,
                "PZK removed repeaters missing from the snapshot"
            );
        }
    } else {
        tracing::warn!(
            written,
            current,
            "PZK snapshot is below the prune guard; keeping rows missing from this run"
        );
    }

    tx.commit().await?;

    Ok(RunStats {
        seen: node_count as i64,
        changed: written,
        skipped: false,
    })
}

struct FetchedSnapshot {
    request_key: String,
    etag: Option<String>,
    last_modified: Option<String>,
    sha256: String,
    body: Vec<u8>,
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

async fn fetch_snapshot(
    pool: &PgPool,
    client: &reqwest::Client,
    url: &str,
    request_key: &str,
    now: DateTime<Utc>,
) -> Result<Option<FetchedSnapshot>> {
    let conditional = fetch_runtime::conditional_headers(pool, SOURCE, request_key).await?;
    let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, request_key).await?;
    let request = http_cache::apply_conditionals(
        client.get(url).header(USER_AGENT, USER_AGENT_VALUE),
        &conditional,
    );
    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            let message = format!("PZK request failed: {}", error.without_url());
            record_cache_error(
                pool,
                request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }
    };

    let status = response.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        fetch_runtime::record_not_modified(pool, SOURCE, request_key, now).await?;
        return Ok(None);
    }
    let (etag, last_modified) = http_cache::response_validators(&response);
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        let next = http_cache::retry_after_at(response.headers(), now, 3600);
        let message = format!("PZK rate limited: HTTP {status}");
        record_cache_error(
            pool,
            request_key,
            now,
            fetch_runtime::ErrorStatus::RateLimited,
            &message,
            Some(next),
        )
        .await;
        bail!("{message}");
    }
    if !status.is_success() {
        let message = format!("PZK fetch failed: HTTP {status}");
        record_cache_error(
            pool,
            request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &message,
            Some(now + chrono::Duration::hours(1)),
        )
        .await;
        bail!("{message}");
    }

    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        let message = "PZK response exceeds the 8 MiB limit";
        record_cache_error(
            pool,
            request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            message,
            Some(now + chrono::Duration::seconds(300)),
        )
        .await;
        bail!("{message}");
    }
    let body = match response.bytes().await {
        Ok(bytes) if bytes.len() as u64 <= MAX_BODY_BYTES => bytes.to_vec(),
        Ok(_) => {
            let message = "PZK response exceeds the 8 MiB limit";
            record_cache_error(
                pool,
                request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }
        Err(error) => {
            let message = format!("PZK body read failed: {}", error.without_url());
            record_cache_error(
                pool,
                request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }
    };
    let sha256 = hex::encode(Sha256::digest(&body));
    if previous_hash.as_deref() == Some(sha256.as_str()) {
        fetch_runtime::record_success(
            pool,
            SOURCE,
            request_key,
            now,
            etag.as_deref(),
            last_modified.as_deref(),
            &sha256,
        )
        .await?;
        return Ok(None);
    }

    Ok(Some(FetchedSnapshot {
        request_key: request_key.to_string(),
        etag,
        last_modified,
        sha256,
        body,
    }))
}

/// Fetches and imports the complete PZK snapshot. A snapshot below
/// [`PRUNE_MIN_ROWS`] is rejected before any write, so a truncated response
/// cannot retire the catalog.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    if !policy.enabled {
        bail!("source PZK is disabled");
    }
    if policy.license_status != "approved" {
        bail!(
            "source PZK is not approved (licence status {})",
            policy.license_status
        );
    }

    let url = policy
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
            "PZK budget exhausted; skipping fetch"
        );
        return Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }));
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
        .user_agent(USER_AGENT_VALUE)
        .gzip(true)
        .build()?;

    let request_key = http_cache::redacted_key("pzk", &["snapshot"]);
    if http_cache::cache_backoff_active(pool, SOURCE, &request_key, now).await? {
        tracing::info!("PZK request is in cache backoff; skipping fetch");
        return Ok(Some(RunStats::default()));
    }
    let cap = http_cache::RequestCap::new(MAX_REQUESTS_PER_RUN);
    http_cache::acquire_request_slot(&cap, pool, SOURCE, &request_key, now).await?;
    let fetched = match fetch_snapshot(pool, &client, url, &request_key, now).await? {
        Some(fetched) => fetched,
        None => return Ok(Some(RunStats::default())),
    };
    let snapshot = match parse(&fetched.body) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            let message = format!("PZK snapshot rejected: {error}");
            record_cache_error(
                pool,
                &fetched.request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }
    };

    if snapshot.repeaters.is_empty() || snapshot.repeaters.len() < PRUNE_MIN_ROWS {
        let message = format!(
            "PZK snapshot has {} Poland rows, below the {PRUNE_MIN_ROWS}-row minimum",
            snapshot.repeaters.len()
        );
        record_cache_error(
            pool,
            &fetched.request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &message,
            Some(now + chrono::Duration::seconds(300)),
        )
        .await;
        bail!("{message}");
    }

    let license = policy.license.as_deref().unwrap_or(LICENSE);
    let attribution = policy.attribution.as_deref().unwrap_or(ATTRIBUTION);
    let stats = match sync_snapshot(pool, &snapshot, now, license, attribution).await {
        Ok(stats) => stats,
        Err(error) => {
            let message = format!(
                "PZK snapshot sync failed: {}",
                http_cache::without_url_message(&error)
            );
            http_cache::log_record_error(
                pool,
                SOURCE,
                &fetched.request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            return Err(error);
        }
    };

    fetch_runtime::record_success(
        pool,
        SOURCE,
        &fetched.request_key,
        now,
        fetched.etag.as_deref(),
        fetched.last_modified.as_deref(),
        &fetched.sha256,
    )
    .await?;

    tracing::info!(
        seen = stats.seen,
        changed = stats.changed,
        skipped_rows = snapshot.skipped,
        "PZK repeater snapshot upserted"
    );

    Ok(Some(stats))
}
