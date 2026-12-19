//! SatNOGS DB satellite metadata and transmitter catalog (Phase C4).
//!
//! SatNOGS publishes two complete snapshots, the satellite list and the
//! transmitter list. Both are fetched daily and deduplicated by SHA-256 of the
//! body; there is no pagination, ETag, or Last-Modified header. Transmitters
//! join to `satellites` by NORAD ID first and by SatNOGS `sat_id` second.
//!
//! Missing transmitters are soft-pruned (`withdrawn_at`) only after a complete
//! snapshot with at least 4,000 rows and at least half of the current
//! non-withdrawn rows, so a truncated response cannot retire the catalog.
//! The data is CC BY-SA 4.0 and every row keeps its attribution.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, NaiveDate, Utc};
use reqwest::header::USER_AGENT;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use uuid::Uuid;

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

const SOURCE: &str = "SATNOGS";
const LICENSE: &str = "CC BY-SA 4.0";
const ATTRIBUTION: &str = "SatNOGS DB contributors / Libre Space Foundation";
const USER_AGENT_VALUE: &str = "rf-platform-satnogs/0.1 (satellite catalog)";
const REQUEST_TIMEOUT_SECS: u64 = 120;
const MAX_BODY_BYTES: u64 = 16 * 1024 * 1024;
const BATCH_SIZE: usize = 500;
const PRUNE_MIN_ROWS: usize = 4_000;

/// Explicit per-run request cap (two snapshot endpoints).
pub const MAX_REQUESTS_PER_RUN: usize = 2;

/// One SatNOGS satellite row.
#[derive(Debug, Clone, PartialEq)]
pub struct SatnogsSatellite {
    pub sat_id: String,
    pub norad_cat_id: Option<i64>,
    pub norad_follow_id: Option<i64>,
    pub name: String,
    pub alt_names: Option<String>,
    pub status: String,
    pub launched: Option<NaiveDate>,
    pub decayed: Option<NaiveDate>,
    pub operator: Option<String>,
    pub countries: Option<String>,
    pub website: Option<String>,
    pub raw: Value,
}

/// One SatNOGS transmitter, transceiver, or transponder.
#[derive(Debug, Clone, PartialEq)]
pub struct SatnogsTransmitter {
    pub source_uuid: String,
    pub description: String,
    pub transmitter_type: String,
    pub mode: Option<String>,
    pub mode_id: Option<i32>,
    pub uplink_mode: Option<String>,
    pub uplink_low_hz: Option<i64>,
    pub uplink_high_hz: Option<i64>,
    pub downlink_low_hz: Option<i64>,
    pub downlink_high_hz: Option<i64>,
    pub uplink_drift_ppb: Option<i32>,
    pub downlink_drift_ppb: Option<i32>,
    pub uplink_drifted_hz: Option<i64>,
    pub downlink_drifted_hz: Option<i64>,
    pub baud: Option<f64>,
    pub invert: bool,
    pub status: String,
    pub service: Option<String>,
    pub iaru_coordination: Option<String>,
    pub iaru_coordination_url: Option<String>,
    pub frequency_violation: bool,
    pub unconfirmed: bool,
    pub citation: Option<String>,
    pub source_updated_at: Option<DateTime<Utc>>,
    pub sat_id: Option<String>,
    pub norad_cat_id: Option<i64>,
    pub raw: Value,
}

/// Maps SatNOGS display statuses to the catalog allowlist.
pub fn map_status(raw: Option<&str>) -> &'static str {
    match raw.unwrap_or_default().trim().to_ascii_lowercase().as_str() {
        "in orbit" => "IN_ORBIT",
        "re-entered" | "reentered" => "RE_ENTERED",
        "future" => "FUTURE",
        "launch failed" => "LAUNCH_FAILED",
        _ => "UNKNOWN",
    }
}

/// Parses the full `/api/satellites/` snapshot. Rows without a NORAD ID are
/// returned with `None`; the worker skips them because the catalog identity is
/// NORAD-based.
pub fn parse_satellites(body: &[u8]) -> Result<Vec<SatnogsSatellite>> {
    let payload: Value =
        serde_json::from_slice(body).context("SatNOGS satellites response is not valid JSON")?;
    let rows = payload
        .as_array()
        .ok_or_else(|| anyhow!("SatNOGS satellites response is not an array"))?;
    if rows.is_empty() {
        bail!("SatNOGS satellites response contains no rows");
    }

    let mut satellites = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let object = row
            .as_object()
            .ok_or_else(|| anyhow!("SatNOGS satellite row {index} is not an object"))?;
        let sat_id = text(object, "sat_id")
            .ok_or_else(|| anyhow!("SatNOGS satellite row {index} has no sat_id"))?;
        let name = text(object, "name")
            .ok_or_else(|| anyhow!("SatNOGS satellite row {index} has no name"))?;

        satellites.push(SatnogsSatellite {
            sat_id,
            norad_cat_id: integer(object, "norad_cat_id")?,
            norad_follow_id: integer(object, "norad_follow_id")?,
            name,
            alt_names: text(object, "names"),
            status: map_status(text(object, "status").as_deref()).to_string(),
            launched: date(object, "launched")?,
            decayed: date(object, "decayed")?,
            operator: text(object, "operator").and_then(|value| {
                (!value.eq_ignore_ascii_case("none") && !value.eq_ignore_ascii_case("unknown"))
                    .then_some(value)
            }),
            countries: text(object, "countries"),
            website: text(object, "website"),
            raw: row.clone(),
        });
    }
    Ok(satellites)
}

/// Parses the full `/api/transmitters/` snapshot.
pub fn parse_transmitters(body: &[u8]) -> Result<Vec<SatnogsTransmitter>> {
    let payload: Value =
        serde_json::from_slice(body).context("SatNOGS transmitters response is not valid JSON")?;
    let rows = payload
        .as_array()
        .ok_or_else(|| anyhow!("SatNOGS transmitters response is not an array"))?;
    if rows.is_empty() {
        bail!("SatNOGS transmitters response contains no rows");
    }

    let mut transmitters = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let object = row
            .as_object()
            .ok_or_else(|| anyhow!("SatNOGS transmitter row {index} is not an object"))?;
        let source_uuid = text(object, "uuid")
            .ok_or_else(|| anyhow!("SatNOGS transmitter row {index} has no uuid"))?;
        let transmitter_type = text(object, "type")
            .ok_or_else(|| anyhow!("SatNOGS transmitter row {index} has no type"))?;
        let status = text(object, "status")
            .ok_or_else(|| anyhow!("SatNOGS transmitter row {index} has no status"))?;

        let mut baud = number(object, "baud")?;
        if baud.is_some_and(|value| value < 0.0) {
            baud = None;
        }
        let mut mode_id = integer(object, "mode_id")?.and_then(|value| i32::try_from(value).ok());
        if mode_id.is_some_and(|value| value <= 0) {
            mode_id = None;
        }

        transmitters.push(SatnogsTransmitter {
            source_uuid,
            description: text(object, "description").unwrap_or_default(),
            transmitter_type,
            mode: text(object, "mode"),
            mode_id,
            uplink_mode: scalar_text(object, "uplink_mode"),
            uplink_low_hz: integer(object, "uplink_low")?,
            uplink_high_hz: integer(object, "uplink_high")?,
            downlink_low_hz: integer(object, "downlink_low")?,
            downlink_high_hz: integer(object, "downlink_high")?,
            uplink_drift_ppb: integer(object, "uplink_drift")?
                .and_then(|value| i32::try_from(value).ok()),
            downlink_drift_ppb: integer(object, "downlink_drift")?
                .and_then(|value| i32::try_from(value).ok()),
            uplink_drifted_hz: integer(object, "uplink_drifted")?,
            downlink_drifted_hz: integer(object, "downlink_drifted")?,
            baud,
            invert: boolean(object, "invert"),
            status,
            service: text(object, "service"),
            iaru_coordination: text(object, "iaru_coordination"),
            iaru_coordination_url: text(object, "iaru_coordination_url"),
            frequency_violation: boolean(object, "frequency_violation"),
            unconfirmed: boolean(object, "unconfirmed"),
            citation: text(object, "citation"),
            source_updated_at: timestamp(object, "updated")?,
            sat_id: text(object, "sat_id"),
            norad_cat_id: integer(object, "norad_cat_id")?,
            raw: row.clone(),
        });
    }
    Ok(transmitters)
}

fn text(object: &Map<String, Value>, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("none"))
        .map(str::to_string)
}

/// Some SatNOGS builds return a numeric `uplink_mode`; preserve it as text.
fn scalar_text(object: &Map<String, Value>, key: &str) -> Option<String> {
    match object.get(key)? {
        Value::String(value) => {
            let value = value.trim();
            (!value.is_empty() && !value.eq_ignore_ascii_case("none")).then(|| value.to_string())
        }
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

fn integer(object: &Map<String, Value>, key: &str) -> Result<Option<i64>> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(value)) => value
            .as_i64()
            .map(Some)
            .ok_or_else(|| anyhow!("SatNOGS field {key} is not an integer")),
        Some(Value::String(value)) if value.trim().is_empty() => Ok(None),
        Some(Value::String(value)) => value
            .trim()
            .parse::<i64>()
            .map(Some)
            .with_context(|| format!("SatNOGS field {key} is not an integer")),
        Some(_) => bail!("SatNOGS field {key} is not an integer"),
    }
}

fn number(object: &Map<String, Value>, key: &str) -> Result<Option<f64>> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(value)) => value
            .as_f64()
            .map(Some)
            .ok_or_else(|| anyhow!("SatNOGS field {key} is not a number")),
        Some(Value::String(value)) if value.trim().is_empty() => Ok(None),
        Some(Value::String(value)) => value
            .trim()
            .parse::<f64>()
            .map(Some)
            .with_context(|| format!("SatNOGS field {key} is not a number")),
        Some(_) => bail!("SatNOGS field {key} is not a number"),
    }
}

fn boolean(object: &Map<String, Value>, key: &str) -> bool {
    object.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn date(object: &Map<String, Value>, key: &str) -> Result<Option<NaiveDate>> {
    let Some(value) = text(object, key) else {
        return Ok(None);
    };
    let date = value.get(..10).unwrap_or(&value);
    NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map(Some)
        .with_context(|| format!("SatNOGS field {key} is not a date"))
}

fn timestamp(object: &Map<String, Value>, key: &str) -> Result<Option<DateTime<Utc>>> {
    let Some(value) = text(object, key) else {
        return Ok(None);
    };
    DateTime::parse_from_rfc3339(&value)
        .map(|value| Some(value.with_timezone(&Utc)))
        .with_context(|| format!("SatNOGS field {key} is not an RFC 3339 timestamp"))
}

fn sha256_hex(value: &[u8]) -> String {
    hex::encode(Sha256::digest(value))
}

fn transmitters_url(base: &reqwest::Url) -> Result<reqwest::Url> {
    let path = base.path().replace("satellites", "transmitters");
    if path == base.path() {
        bail!("SATNOGS bulk source URL does not point at /api/satellites/");
    }
    let mut url = base.clone();
    url.set_path(&path);
    url.set_query(None);
    url.query_pairs_mut().append_pair("format", "json");
    Ok(url)
}

enum SatnogsCacheWrite {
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

impl SatnogsCacheWrite {
    fn request_key(&self) -> &str {
        match self {
            Self::Success { request_key, .. } | Self::NotModified { request_key } => request_key,
        }
    }

    fn is_success(&self) -> bool {
        matches!(self, Self::Success { .. })
    }
}

async fn apply_pending_writes(
    pool: &PgPool,
    writes: &[SatnogsCacheWrite],
    now: DateTime<Utc>,
) -> Result<()> {
    for write in writes {
        match write {
            SatnogsCacheWrite::Success {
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
            SatnogsCacheWrite::NotModified { request_key } => {
                http_cache::record_not_modified(pool, SOURCE, request_key, now).await?;
            }
        }
    }
    Ok(())
}

enum FetchedJson {
    Fresh {
        request_key: String,
        etag: Option<String>,
        last_modified: Option<String>,
        sha256: String,
        body: Vec<u8>,
    },
    NotModified {
        write: SatnogsCacheWrite,
    },
    Backoff,
}

async fn fetch_json(
    pool: &PgPool,
    client: &reqwest::Client,
    url: &reqwest::Url,
    request_key: &str,
    now: DateTime<Utc>,
    cap: &http_cache::RequestCap,
) -> Result<FetchedJson> {
    if http_cache::cache_backoff_active(pool, SOURCE, request_key, now).await? {
        tracing::info!(
            request_key,
            "SatNOGS endpoint is in cache backoff; skipping"
        );
        return Ok(FetchedJson::Backoff);
    }
    http_cache::acquire_request_slot(cap, pool, SOURCE, request_key, now).await?;
    let conditional = fetch_runtime::conditional_headers(pool, SOURCE, request_key).await?;
    let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, request_key).await?;
    let request = http_cache::apply_conditionals(
        client.get(url.clone()).header(USER_AGENT, USER_AGENT_VALUE),
        &conditional,
    );
    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            let message = format!("SatNOGS request failed: {}", error.without_url());
            http_cache::log_record_error(
                pool,
                SOURCE,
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
    let (etag, last_modified) = http_cache::response_validators(&response);

    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(FetchedJson::NotModified {
            write: SatnogsCacheWrite::NotModified {
                request_key: request_key.to_string(),
            },
        });
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
        let next = http_cache::retry_after_at(response.headers(), now, 300);
        let error_status = if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            fetch_runtime::ErrorStatus::RateLimited
        } else {
            fetch_runtime::ErrorStatus::Error
        };
        http_cache::log_record_error(
            pool,
            SOURCE,
            request_key,
            now,
            error_status,
            &format!("SatNOGS HTTP {status}"),
            Some(next),
        )
        .await;
        bail!("SatNOGS is rate limited or unavailable: HTTP {status}");
    }
    if !status.is_success() {
        http_cache::log_record_error(
            pool,
            SOURCE,
            request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &format!("SatNOGS HTTP {status}"),
            Some(now + chrono::Duration::minutes(5)),
        )
        .await;
        bail!("SatNOGS fetch failed: HTTP {status}");
    }

    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        http_cache::log_record_error(
            pool,
            SOURCE,
            request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            "SatNOGS response exceeds the size limit",
            Some(now + chrono::Duration::seconds(300)),
        )
        .await;
        bail!("SatNOGS response exceeds the size limit");
    }
    let bytes = match response.bytes().await {
        Ok(bytes) => bytes,
        Err(error) => {
            let message = format!("SatNOGS body read failed: {}", error.without_url());
            http_cache::log_record_error(
                pool,
                SOURCE,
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
    if bytes.len() as u64 > MAX_BODY_BYTES {
        http_cache::log_record_error(
            pool,
            SOURCE,
            request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            "SatNOGS response exceeds the size limit",
            Some(now + chrono::Duration::seconds(300)),
        )
        .await;
        bail!("SatNOGS response exceeds the size limit");
    }
    let sha256 = sha256_hex(&bytes);
    if previous_hash.as_deref() == Some(sha256.as_str()) {
        return Ok(FetchedJson::NotModified {
            write: SatnogsCacheWrite::NotModified {
                request_key: request_key.to_string(),
            },
        });
    }

    Ok(FetchedJson::Fresh {
        request_key: request_key.to_string(),
        etag,
        last_modified,
        sha256,
        body: bytes.to_vec(),
    })
}

async fn upsert_satellites(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    satellites: &[SatnogsSatellite],
    run_start: DateTime<Utc>,
) -> Result<i64> {
    // Keep the last row per NORAD, then enforce sat_id uniqueness in the
    // incoming snapshot. PostgreSQL's ON CONFLICT cannot update one row twice
    // in a single statement, and a duplicate sat_id would violate the partial
    // unique index.
    let mut by_norad: BTreeMap<i64, &SatnogsSatellite> = BTreeMap::new();
    for satellite in satellites {
        if let Some(norad) = satellite.norad_cat_id {
            by_norad.insert(norad, satellite);
        }
    }
    let mut seen_sat_ids = HashSet::new();
    let mut rows: Vec<&SatnogsSatellite> = Vec::new();
    for satellite in satellites {
        let Some(norad) = satellite.norad_cat_id else {
            continue;
        };
        let selected = by_norad.get(&norad).copied();
        if !selected.is_some_and(|selected| std::ptr::eq(selected, satellite)) {
            continue;
        }
        if seen_sat_ids.insert(satellite.sat_id.as_str()) {
            rows.push(satellite);
        }
    }
    // SatNOGS can move a sat_id to a new NORAD. Clear the old holder first, or
    // the partial unique index rejects the new row on every daily run.
    for chunk in rows.chunks(BATCH_SIZE) {
        let mut clear = QueryBuilder::<Postgres>::new(
            "UPDATE satellites AS s
             SET satnogs_sat_id = NULL, updated_at = now()
             FROM (",
        );
        clear.push_values(chunk, |mut row, satellite| {
            row.push_bind(satellite.norad_cat_id.expect("filtered above"))
                .push_bind(satellite.sat_id.as_str());
        });
        clear.push(
            ") AS v(norad_cat_id, satnogs_sat_id)
             WHERE s.satnogs_sat_id = v.satnogs_sat_id
               AND s.norad_cat_id <> v.norad_cat_id",
        );
        clear.build().execute(&mut **tx).await?;
    }

    for chunk in rows.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO satellites
                 (norad_cat_id, norad_follow_id, satnogs_sat_id, name, alt_names,
                  status, launched, decayed, operator, countries, website,
                  metadata_source, metadata_license, metadata_attribution, raw,
                  fetched_at)
             ",
        );
        query.push_values(chunk, |mut row, satellite| {
            let norad = satellite.norad_cat_id.expect("filtered above");
            row.push_bind(norad)
                .push_bind(satellite.norad_follow_id)
                .push_bind(&satellite.sat_id)
                .push_bind(&satellite.name)
                .push_bind(&satellite.alt_names)
                .push_bind(&satellite.status)
                .push_bind(satellite.launched)
                .push_bind(satellite.decayed)
                .push_bind(&satellite.operator)
                .push_bind(&satellite.countries)
                .push_bind(&satellite.website)
                .push_bind(SOURCE)
                .push_bind(LICENSE)
                .push_bind(ATTRIBUTION)
                .push_bind(&satellite.raw)
                .push_bind(run_start);
        });
        query.push(
            " ON CONFLICT (norad_cat_id) DO UPDATE SET \
                 norad_follow_id = EXCLUDED.norad_follow_id, \
                 satnogs_sat_id = EXCLUDED.satnogs_sat_id, \
                 name = EXCLUDED.name, \
                 alt_names = EXCLUDED.alt_names, \
                 status = EXCLUDED.status, \
                 launched = EXCLUDED.launched, \
                 decayed = EXCLUDED.decayed, \
                 operator = EXCLUDED.operator, \
                 countries = EXCLUDED.countries, \
                 website = EXCLUDED.website, \
                 metadata_source = EXCLUDED.metadata_source, \
                 metadata_license = EXCLUDED.metadata_license, \
                 metadata_attribution = EXCLUDED.metadata_attribution, \
                 raw = EXCLUDED.raw, \
                 fetched_at = EXCLUDED.fetched_at, \
                 updated_at = now()",
        );
        query.build().execute(&mut **tx).await?;
    }
    Ok(rows.len() as i64)
}

struct SatelliteMaps {
    by_norad: HashMap<i64, Uuid>,
    by_sat_id: HashMap<String, Uuid>,
}

async fn load_satellite_maps(tx: &mut sqlx::Transaction<'_, Postgres>) -> Result<SatelliteMaps> {
    let rows: Vec<(Uuid, i64, Option<String>)> =
        sqlx::query_as("SELECT id, norad_cat_id, satnogs_sat_id FROM satellites")
            .fetch_all(&mut **tx)
            .await?;
    let mut by_norad = HashMap::with_capacity(rows.len());
    let mut by_sat_id = HashMap::new();
    for (id, norad, sat_id) in rows {
        by_norad.insert(norad, id);
        if let Some(sat_id) = sat_id {
            by_sat_id.insert(sat_id, id);
        }
    }
    Ok(SatelliteMaps {
        by_norad,
        by_sat_id,
    })
}

async fn upsert_transmitters(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    transmitters: &[SatnogsTransmitter],
    maps: &SatelliteMaps,
    run_start: DateTime<Utc>,
) -> Result<(i64, i64)> {
    let existing: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM satellite_transponders
         WHERE source = $1 AND withdrawn_at IS NULL",
    )
    .bind(SOURCE)
    .fetch_one(&mut **tx)
    .await?;

    let mut unique: BTreeMap<&str, (&SatnogsTransmitter, Uuid)> = BTreeMap::new();
    let mut skipped = 0i64;
    for transmitter in transmitters {
        if !matches!(
            transmitter.transmitter_type.as_str(),
            "Transmitter" | "Transceiver" | "Transponder"
        ) || !matches!(
            transmitter.status.as_str(),
            "active" | "inactive" | "invalid"
        ) {
            skipped += 1;
            continue;
        }
        let satellite_id = transmitter
            .norad_cat_id
            .and_then(|norad| maps.by_norad.get(&norad).copied())
            .or_else(|| {
                transmitter
                    .sat_id
                    .as_ref()
                    .and_then(|sat_id| maps.by_sat_id.get(sat_id).copied())
            });
        let Some(satellite_id) = satellite_id else {
            skipped += 1;
            continue;
        };
        unique.insert(&transmitter.source_uuid, (transmitter, satellite_id));
    }
    let rows: Vec<(&SatnogsTransmitter, Uuid)> = unique.into_values().collect();

    for chunk in rows.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO satellite_transponders
                 (satellite_id, source, source_uuid, description, transmitter_type,
                  mode, mode_id, uplink_mode, uplink_low_hz, uplink_high_hz,
                  downlink_low_hz, downlink_high_hz, uplink_drift_ppb,
                  downlink_drift_ppb, uplink_drifted_hz, downlink_drifted_hz,
                  baud, invert, status, service, iaru_coordination,
                  iaru_coordination_url, frequency_violation, unconfirmed,
                  citation, license, attribution, source_updated_at, fetched_at,
                  last_seen_at, withdrawn_at, raw)
             ",
        );
        query.push_values(chunk, |mut row, (transmitter, satellite_id)| {
            let uplink_high = ordered_high(transmitter.uplink_low_hz, transmitter.uplink_high_hz);
            let downlink_high =
                ordered_high(transmitter.downlink_low_hz, transmitter.downlink_high_hz);
            row.push_bind(*satellite_id)
                .push_bind(SOURCE)
                .push_bind(&transmitter.source_uuid)
                .push_bind(&transmitter.description)
                .push_bind(&transmitter.transmitter_type)
                .push_bind(&transmitter.mode)
                .push_bind(transmitter.mode_id)
                .push_bind(&transmitter.uplink_mode)
                .push_bind(transmitter.uplink_low_hz)
                .push_bind(uplink_high)
                .push_bind(transmitter.downlink_low_hz)
                .push_bind(downlink_high)
                .push_bind(transmitter.uplink_drift_ppb)
                .push_bind(transmitter.downlink_drift_ppb)
                .push_bind(transmitter.uplink_drifted_hz)
                .push_bind(transmitter.downlink_drifted_hz)
                .push_bind(transmitter.baud)
                .push_bind(transmitter.invert)
                .push_bind(&transmitter.status)
                .push_bind(&transmitter.service)
                .push_bind(&transmitter.iaru_coordination)
                .push_bind(&transmitter.iaru_coordination_url)
                .push_bind(transmitter.frequency_violation)
                .push_bind(transmitter.unconfirmed)
                .push_bind(&transmitter.citation)
                .push_bind(LICENSE)
                .push_bind(ATTRIBUTION)
                .push_bind(transmitter.source_updated_at)
                .push_bind(run_start)
                .push_bind(run_start)
                .push_bind(Option::<DateTime<Utc>>::None)
                .push_bind(&transmitter.raw);
        });
        query.push(
            " ON CONFLICT (source, source_uuid) DO UPDATE SET \
                 satellite_id = EXCLUDED.satellite_id, \
                 description = EXCLUDED.description, \
                 transmitter_type = EXCLUDED.transmitter_type, \
                 mode = EXCLUDED.mode, \
                 mode_id = EXCLUDED.mode_id, \
                 uplink_mode = EXCLUDED.uplink_mode, \
                 uplink_low_hz = EXCLUDED.uplink_low_hz, \
                 uplink_high_hz = EXCLUDED.uplink_high_hz, \
                 downlink_low_hz = EXCLUDED.downlink_low_hz, \
                 downlink_high_hz = EXCLUDED.downlink_high_hz, \
                 uplink_drift_ppb = EXCLUDED.uplink_drift_ppb, \
                 downlink_drift_ppb = EXCLUDED.downlink_drift_ppb, \
                 uplink_drifted_hz = EXCLUDED.uplink_drifted_hz, \
                 downlink_drifted_hz = EXCLUDED.downlink_drifted_hz, \
                 baud = EXCLUDED.baud, \
                 invert = EXCLUDED.invert, \
                 status = EXCLUDED.status, \
                 service = EXCLUDED.service, \
                 iaru_coordination = EXCLUDED.iaru_coordination, \
                 iaru_coordination_url = EXCLUDED.iaru_coordination_url, \
                 frequency_violation = EXCLUDED.frequency_violation, \
                 unconfirmed = EXCLUDED.unconfirmed, \
                 citation = EXCLUDED.citation, \
                 license = EXCLUDED.license, \
                 attribution = EXCLUDED.attribution, \
                 source_updated_at = EXCLUDED.source_updated_at, \
                 fetched_at = EXCLUDED.fetched_at, \
                 last_seen_at = EXCLUDED.last_seen_at, \
                 withdrawn_at = NULL, \
                 raw = EXCLUDED.raw, \
                 updated_at = now()",
        );
        query.build().execute(&mut **tx).await?;
    }

    let written = rows.len();
    let mut pruned = 0i64;
    if written >= PRUNE_MIN_ROWS && (existing == 0 || written as i64 * 2 >= existing) {
        pruned = sqlx::query(
            "UPDATE satellite_transponders
             SET withdrawn_at = $1
             WHERE source = $2
               AND withdrawn_at IS NULL
               AND last_seen_at < $3",
        )
        .bind(run_start)
        .bind(SOURCE)
        .bind(run_start)
        .execute(&mut **tx)
        .await?
        .rows_affected() as i64;
    } else if written < PRUNE_MIN_ROWS {
        tracing::info!(
            written,
            existing,
            "SatNOGS snapshot below the prune floor; keeping all transponders"
        );
    } else {
        tracing::warn!(
            written,
            existing,
            "SatNOGS snapshot below half the current rows; skipping prune"
        );
    }

    Ok((written as i64, skipped + pruned))
}

fn ordered_high(low: Option<i64>, high: Option<i64>) -> Option<i64> {
    match (low, high) {
        (Some(low), Some(high)) if high >= low => Some(high),
        _ => None,
    }
}

/// Fetches both SatNOGS snapshots and imports the changed ones atomically.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    let bulk_url = policy
        .bulk_source_url
        .as_deref()
        .ok_or_else(|| anyhow!("SATNOGS has no bulk source URL"))?;
    let satellites_url =
        reqwest::Url::parse(bulk_url).context("SATNOGS bulk source URL is invalid")?;
    let transmitters_url = transmitters_url(&satellites_url)?;
    let now = Utc::now();
    if !http_cache::reserve_run_budget(pool, SOURCE, now).await? {
        tracing::info!("SATNOGS budget exhausted; skipping fetch");
        return Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }));
    }
    let previous_last_success = http_cache::last_success_at(pool, SOURCE).await?;
    let cap = http_cache::RequestCap::new(MAX_REQUESTS_PER_RUN);

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
        .user_agent(USER_AGENT_VALUE)
        .build()?;

    let satellites_key = http_cache::redacted_key("satnogs", &["satellites"]);
    let transmitters_key = http_cache::redacted_key("satnogs", &["transmitters"]);
    let mut pending: Vec<SatnogsCacheWrite> = Vec::new();
    let satellites_fetch =
        match fetch_json(pool, &client, &satellites_url, &satellites_key, now, &cap).await {
            Ok(FetchedJson::Backoff) => {
                tracing::info!("SatNOGS satellites endpoint is in cache backoff; skipping run");
                return Ok(Some(RunStats::default()));
            }
            Ok(fetched) => fetched,
            Err(error) => {
                let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
                return Err(error);
            }
        };
    let transmitters_fetch = match fetch_json(
        pool,
        &client,
        &transmitters_url,
        &transmitters_key,
        now,
        &cap,
    )
    .await
    {
        Ok(FetchedJson::Backoff) => {
            let previous_progress = matches!(
                satellites_fetch,
                FetchedJson::Fresh { .. } | FetchedJson::NotModified { .. }
            );
            if !previous_progress {
                tracing::info!("SatNOGS transmitters endpoint is in cache backoff; skipping run");
                return Ok(Some(RunStats::default()));
            }
            let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
            bail!("SatNOGS transmitters endpoint is in cache backoff")
        }
        Ok(fetched) => fetched,
        Err(error) => {
            let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
            return Err(error);
        }
    };

    let mut satellites = Vec::new();
    let mut satellites_fresh = false;
    match satellites_fetch {
        FetchedJson::Fresh {
            request_key,
            etag,
            last_modified,
            sha256,
            body,
        } => {
            satellites = match parse_satellites(&body) {
                Ok(satellites) => satellites,
                Err(error) => {
                    let message = format!(
                        "SatNOGS satellites response rejected: {}",
                        http_cache::without_url_message(&error)
                    );
                    http_cache::log_record_error(
                        pool,
                        SOURCE,
                        &request_key,
                        now,
                        fetch_runtime::ErrorStatus::Error,
                        &message,
                        Some(now + chrono::Duration::seconds(300)),
                    )
                    .await;
                    for write in pending.iter().filter(|write| write.is_success()) {
                        http_cache::log_record_error(
                            pool,
                            SOURCE,
                            write.request_key(),
                            now,
                            fetch_runtime::ErrorStatus::Error,
                            &message,
                            Some(now + chrono::Duration::seconds(300)),
                        )
                        .await;
                    }
                    let _ =
                        http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
                    bail!("{message}");
                }
            };
            satellites_fresh = true;
            pending.push(SatnogsCacheWrite::Success {
                request_key,
                etag,
                last_modified,
                sha256,
            });
        }
        FetchedJson::NotModified { write } => pending.push(write),
        FetchedJson::Backoff => unreachable!("handled above"),
    }
    let mut transmitters = Vec::new();
    let mut transmitters_fresh = false;
    match transmitters_fetch {
        FetchedJson::Fresh {
            request_key,
            etag,
            last_modified,
            sha256,
            body,
        } => {
            transmitters = match parse_transmitters(&body) {
                Ok(transmitters) => transmitters,
                Err(error) => {
                    let message = format!(
                        "SatNOGS transmitters response rejected: {}",
                        http_cache::without_url_message(&error)
                    );
                    http_cache::log_record_error(
                        pool,
                        SOURCE,
                        &request_key,
                        now,
                        fetch_runtime::ErrorStatus::Error,
                        &message,
                        Some(now + chrono::Duration::seconds(300)),
                    )
                    .await;
                    for write in pending.iter().filter(|write| write.is_success()) {
                        http_cache::log_record_error(
                            pool,
                            SOURCE,
                            write.request_key(),
                            now,
                            fetch_runtime::ErrorStatus::Error,
                            &message,
                            Some(now + chrono::Duration::seconds(300)),
                        )
                        .await;
                    }
                    let _ =
                        http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
                    bail!("{message}");
                }
            };
            transmitters_fresh = true;
            pending.push(SatnogsCacheWrite::Success {
                request_key,
                etag,
                last_modified,
                sha256,
            });
        }
        FetchedJson::NotModified { write } => pending.push(write),
        FetchedJson::Backoff => unreachable!("handled above"),
    }

    if !satellites_fresh && !transmitters_fresh {
        if let Err(error) = apply_pending_writes(pool, &pending, now).await {
            let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
            return Err(error);
        }
        tracing::info!("SatNOGS import complete: both snapshots are current");
        return Ok(Some(RunStats::default()));
    }

    let processed = async {
        let mut tx = pool.begin().await?;
        let satellite_rows = if satellites_fresh {
            upsert_satellites(&mut tx, &satellites, now).await?
        } else {
            0
        };
        let (transmitter_rows, skipped) = if transmitters_fresh {
            let maps = load_satellite_maps(&mut tx).await?;
            upsert_transmitters(&mut tx, &transmitters, &maps, now).await?
        } else {
            (0, 0)
        };
        tx.commit().await?;
        tracing::info!(
            satellites = satellite_rows,
            transmitters = transmitter_rows,
            skipped,
            "SatNOGS snapshot import complete"
        );
        Ok::<_, anyhow::Error>(RunStats {
            seen: satellite_rows + transmitter_rows,
            changed: satellite_rows + transmitter_rows,
            skipped: false,
        })
    }
    .await;

    match processed {
        Ok(stats) => {
            if let Err(error) = apply_pending_writes(pool, &pending, now).await {
                let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
                return Err(error);
            }
            Ok(Some(stats))
        }
        Err(error) => {
            let message = format!(
                "SatNOGS import failed: {}",
                http_cache::without_url_message(&error)
            );
            for write in &pending {
                http_cache::log_record_error(
                    pool,
                    SOURCE,
                    write.request_key(),
                    now,
                    fetch_runtime::ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
            }
            let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
            tracing::warn!(%error, "SatNOGS import failed");
            Err(error)
        }
    }
}
