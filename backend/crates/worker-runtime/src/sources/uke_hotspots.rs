//! UKE JST hotspot XLSX adapter for `external_sites`.
//!
//! The source publishes a single archival workbook whose coordinates are
//! PUWG-92 (EPSG:2180): the `latitude` column carries the easting and the
//! `longitude` column the northing. The adapter projects both to WGS84 before
//! storing the point and rejects the handful of corrupt rows that fall
//! outside Poland.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::time::Duration;

use anyhow::{Context, Result};
use calamine::{Data, Reader, open_workbook_auto_from_rs};
use chrono::{DateTime, Utc};
use core_models::puwg92::{Puwg92Point, puwg92_to_wgs84};
use reqwest::header::{
    ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, RETRY_AFTER, USER_AGENT,
};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

const SOURCE: &str = "UKE_HOTSPOTS";
const CATEGORY: &str = "HOTSPOT";
const LICENSE: &str = "CC0 1.0";
const ATTRIBUTION: &str = "Urząd Komunikacji Elektronicznej";
const CONFIDENCE: &str = "HIGH";
const USER_AGENT_VALUE: &str = "rf-platform-uke-hotspots/0.1";
const BATCH_SIZE: usize = 1000;
const MAX_BODY_BYTES: u64 = 16 * 1024 * 1024;

/// Poland's bounding box; the source has a few rows projectable to points far
/// outside the country.
const MIN_LON: f64 = 13.5;
const MAX_LON: f64 = 24.5;
const MIN_LAT: f64 = 48.5;
const MAX_LAT: f64 = 55.5;

#[derive(Debug, Clone, PartialEq)]
pub struct Hotspot {
    pub external_id: String,
    pub name: Option<String>,
    pub tags: Value,
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Debug, Default)]
pub struct ParseReport {
    pub entries: Vec<Hotspot>,
    pub skipped: i64,
}

/// Parses the first worksheet of the UKE JST hotspot workbook.
///
/// Rows are skipped when they are deleted, have no usable ID or coordinates,
/// or project outside Poland.
pub fn parse_xlsx(bytes: &[u8]) -> Result<ParseReport> {
    let mut workbook = open_workbook_auto_from_rs(Cursor::new(bytes))
        .context("invalid UKE hotspots XLSX workbook")?;
    let sheet_name = workbook
        .sheet_names()
        .into_iter()
        .next()
        .ok_or_else(|| anyhow::anyhow!("UKE hotspots workbook has no worksheet"))?;
    let range = workbook
        .worksheet_range(&sheet_name)
        .with_context(|| format!("invalid UKE hotspots sheet {sheet_name:?}"))?;

    let mut rows = range.rows();
    let header = rows
        .next()
        .ok_or_else(|| anyhow::anyhow!("UKE hotspots sheet is empty"))?;
    let headers: Vec<String> = header.iter().map(header_text).collect();

    let id = find_header(&headers, "id").context("UKE hotspots sheet has no id column")?;
    let latitude =
        find_header(&headers, "latitude").context("UKE hotspots sheet has no latitude column")?;
    let longitude =
        find_header(&headers, "longitude").context("UKE hotspots sheet has no longitude column")?;
    let is_deleted = find_header(&headers, "is_deleted");
    let name = find_header(&headers, "name");

    let tag_columns: [(&str, Option<usize>); 13] = [
        ("province_name", find_header(&headers, "province_name")),
        ("province_code", find_header(&headers, "province_code")),
        ("district_name", find_header(&headers, "district_name")),
        ("district_code", find_header(&headers, "district_code")),
        ("commune_name", find_header(&headers, "commune_name")),
        ("commune_code", find_header(&headers, "commune_code")),
        ("commune_type", find_header(&headers, "commune_type")),
        ("city_name", find_header(&headers, "city_name")),
        ("city_code", find_header(&headers, "city_code")),
        ("street", find_header(&headers, "street")),
        ("street_no", find_header(&headers, "street_no")),
        ("range", find_header(&headers, "range")),
        ("regulation_url", find_header(&headers, "regulation_url")),
    ];

    let mut report = ParseReport::default();
    for row in rows {
        if row.iter().all(|cell| matches!(cell, Data::Empty)) {
            continue;
        }
        if is_deleted
            .and_then(|index| cell_text(row.get(index)))
            .is_some_and(|value| value.eq_ignore_ascii_case("true"))
        {
            report.skipped += 1;
            continue;
        }

        let Some(external_id) = cell_text(row.get(id)) else {
            report.skipped += 1;
            continue;
        };
        let (Some(easting), Some(northing)) = (
            cell_number(row.get(latitude)),
            cell_number(row.get(longitude)),
        ) else {
            report.skipped += 1;
            continue;
        };

        // The legacy headers are swapped relative to WGS84: `latitude` is the
        // PUWG-92 easting (y) and `longitude` the northing (x).
        let Ok(coordinate) = puwg92_to_wgs84(Puwg92Point {
            x_northing: northing,
            y_easting: easting,
            height_m: None,
        }) else {
            report.skipped += 1;
            continue;
        };
        let (lat, lon) = (coordinate.lat(), coordinate.lon());
        if !(MIN_LON..=MAX_LON).contains(&lon) || !(MIN_LAT..=MAX_LAT).contains(&lat) {
            report.skipped += 1;
            continue;
        }

        let mut tags = Map::new();
        for (key, index) in tag_columns {
            let value = if key == "regulation_url" {
                url_json(index.and_then(|index| row.get(index)))
            } else {
                index
                    .and_then(|index| row.get(index))
                    .map(cell_json)
                    .unwrap_or(Value::Null)
            };
            tags.insert(key.to_string(), value);
        }

        report.entries.push(Hotspot {
            external_id,
            name: name.and_then(|index| cell_text(row.get(index))),
            tags: Value::Object(tags),
            latitude: lat,
            longitude: lon,
        });
    }
    Ok(report)
}

/// Upserts all hotspots and prunes rows missing from a full snapshot.
///
/// The prune only runs when the new snapshot has at least half as many rows as
/// the source currently holds. A truncated download therefore cannot wipe the
/// table; it is retried on the next run.
pub async fn upsert(
    pool: &PgPool,
    entries: &[Hotspot],
    run_start: DateTime<Utc>,
) -> Result<RunStats> {
    // PostgreSQL rejects a single INSERT whose conflict target repeats, so
    // keep the last row per external ID before batching.
    let mut by_id: BTreeMap<String, &Hotspot> = BTreeMap::new();
    for entry in entries {
        by_id.insert(entry.external_id.clone(), entry);
    }
    let unique: Vec<&Hotspot> = by_id.into_values().collect();

    let mut tx = pool.begin().await?;
    for chunk in unique.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO external_sites
                 (source, external_id, category, name, tags, license, attribution,
                  confidence, location, fetched_at, updated_at)
             ",
        );
        query.push_values(chunk, |mut row, hotspot| {
            row.push_bind(SOURCE)
                .push_bind(&hotspot.external_id)
                .push_bind(CATEGORY)
                .push_bind(&hotspot.name)
                .push_bind(&hotspot.tags)
                .push_bind(LICENSE)
                .push_bind(ATTRIBUTION)
                .push_bind(CONFIDENCE)
                .push("ST_SetSRID(ST_MakePoint(")
                .push_bind_unseparated(hotspot.longitude)
                .push_unseparated(", ")
                .push_bind_unseparated(hotspot.latitude)
                .push_unseparated("), 4326)::geography")
                .push("now()")
                .push("now()");
        });
        query.push(
            " ON CONFLICT (source, external_id) DO UPDATE SET \
                 category = EXCLUDED.category, \
                 name = EXCLUDED.name, \
                 tags = EXCLUDED.tags, \
                 license = EXCLUDED.license, \
                 attribution = EXCLUDED.attribution, \
                 confidence = EXCLUDED.confidence, \
                 location = EXCLUDED.location, \
                 fetched_at = EXCLUDED.fetched_at, \
                 updated_at = now()",
        );
        query.build().execute(&mut *tx).await?;
    }

    if !unique.is_empty() {
        let existing: i64 =
            sqlx::query_scalar("SELECT count(*) FROM external_sites WHERE source = $1")
                .bind(SOURCE)
                .fetch_one(&mut *tx)
                .await?;
        if (unique.len() as i64) * 2 >= existing {
            let pruned = sqlx::query(
                "DELETE FROM external_sites
                 WHERE source = $1 AND fetched_at < $2",
            )
            .bind(SOURCE)
            .bind(run_start)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            if pruned > 0 {
                tracing::info!(pruned, "pruned stale UKE hotspot rows");
            }
        } else {
            tracing::warn!(
                new_entries = unique.len(),
                existing,
                "skipping UKE hotspot prune: snapshot is smaller than half the current rows"
            );
        }
    }

    tx.commit().await?;
    Ok(RunStats {
        seen: unique.len() as i64,
        changed: unique.len() as i64,
        skipped: false,
    })
}

/// Fetches the workbook, honouring the source budget and conditional GET, then
/// upserts hotspot rows.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    let url = policy
        .bulk_source_url
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("UKE_HOTSPOTS has no bulk source URL"))?;
    let now = Utc::now();
    let request_key = http_cache::redacted_key("uke_hotspots", &["resource"]);
    let budget = fetch_runtime::reserve_budget(pool, SOURCE, now).await?;
    if !budget.allowed {
        tracing::info!(
            next_allowed_at = ?budget.next_allowed_at,
            "UKE_HOTSPOTS budget exhausted; skipping fetch"
        );
        return Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }));
    }

    if http_cache::cache_backoff_active(pool, SOURCE, &request_key, now).await? {
        tracing::info!("UKE_HOTSPOTS request is in cache backoff; skipping fetch");
        return Ok(Some(RunStats::default()));
    }
    let conditional = fetch_runtime::conditional_headers(pool, SOURCE, &request_key).await?;
    let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, &request_key).await?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent(USER_AGENT_VALUE)
        .build()?;
    let mut request = client.get(url).header(USER_AGENT, USER_AGENT_VALUE);
    if let Some(etag) = conditional.etag.as_deref() {
        request = request.header(IF_NONE_MATCH, etag);
    }
    if let Some(last_modified) = conditional.last_modified.as_deref() {
        request = request.header(IF_MODIFIED_SINCE, last_modified);
    }

    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            let message = format!("UKE hotspot request failed: {}", error.without_url());
            if let Err(cache_error) = http_cache::record_error(
                pool,
                SOURCE,
                &request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await
            {
                tracing::error!(%cache_error, "UKE hotspot cache error write failed");
            }
            anyhow::bail!("{message}");
        }
    };
    let status = response.status();
    let etag = header_value(&response, ETAG);
    let last_modified = header_value(&response, LAST_MODIFIED);

    if status == reqwest::StatusCode::NOT_MODIFIED {
        fetch_runtime::record_not_modified(pool, SOURCE, &request_key, now).await?;
        return Ok(Some(RunStats::default()));
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok());
        let next = fetch_runtime::policy::parse_retry_after(retry_after, now)
            .or(Some(now + chrono::Duration::seconds(60)));
        let error_status = if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            fetch_runtime::ErrorStatus::RateLimited
        } else {
            fetch_runtime::ErrorStatus::Error
        };
        http_cache::record_error(
            pool,
            SOURCE,
            &request_key,
            now,
            error_status,
            &format!("UKE hotspots HTTP {status}"),
            next,
        )
        .await?;
        anyhow::bail!("UKE hotspot rate limited or unavailable: HTTP {status}");
    }
    if !status.is_success() {
        http_cache::record_error(
            pool,
            SOURCE,
            &request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &format!("UKE hotspots HTTP {status}"),
            Some(now + chrono::Duration::seconds(300)),
        )
        .await?;
        anyhow::bail!("UKE hotspot fetch failed: HTTP {status}");
    }

    let processed = async {
        if response
            .content_length()
            .is_some_and(|length| length > MAX_BODY_BYTES)
        {
            anyhow::bail!("UKE hotspot response exceeds the size limit");
        }
        let bytes = response.bytes().await.map_err(|error| {
            anyhow::anyhow!("UKE hotspot body read failed: {}", error.without_url())
        })?;
        if bytes.len() as u64 > MAX_BODY_BYTES {
            anyhow::bail!("UKE hotspot response exceeds the size limit");
        }
        let sha256 = hex::encode(Sha256::digest(&bytes));
        if previous_hash.as_deref() == Some(sha256.as_str()) {
            fetch_runtime::record_not_modified(pool, SOURCE, &request_key, now).await?;
            return Ok::<_, anyhow::Error>(RunStats::default());
        }
        let report = parse_xlsx(&bytes)?;
        if report.entries.is_empty() {
            anyhow::bail!("UKE hotspot response contains no valid hotspot rows");
        }
        let stats = upsert(pool, &report.entries, now).await?;
        fetch_runtime::record_success(
            pool,
            SOURCE,
            &request_key,
            now,
            etag.as_deref(),
            last_modified.as_deref(),
            &sha256,
        )
        .await?;
        tracing::info!(
            seen = stats.seen,
            skipped = report.skipped,
            "UKE hotspot import complete"
        );
        Ok::<_, anyhow::Error>(stats)
    }
    .await;

    if let Err(error) = &processed {
        let message = format!(
            "UKE hotspots response processing failed: {}",
            http_cache::without_url_message(error)
        );
        if let Err(cache_error) = http_cache::record_error(
            pool,
            SOURCE,
            &request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &message,
            Some(now + chrono::Duration::seconds(300)),
        )
        .await
        {
            tracing::error!(%cache_error, "UKE hotspot cache error write failed");
        }
        tracing::warn!(%error, "UKE hotspot response processing failed");
    }

    processed.map(Some)
}

fn header_text(cell: &Data) -> String {
    normalize_header(&plain_text(cell).unwrap_or_default())
}

fn normalize_header(raw: &str) -> String {
    raw.replace('\u{feff}', "")
        .replace('\u{a0}', " ")
        .trim()
        .to_ascii_lowercase()
        .replace([' ', '-'], "_")
}

fn find_header(headers: &[String], name: &str) -> Option<usize> {
    headers.iter().position(|header| header == name)
}

fn cell_text(cell: Option<&Data>) -> Option<String> {
    let value = plain_text(cell?)?.replace('\u{a0}', " ");
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

fn plain_text(cell: &Data) -> Option<String> {
    match cell {
        Data::String(value) => Some(value.clone()),
        Data::Int(value) => Some(value.to_string()),
        Data::Float(value) => Some(format_number(*value)),
        Data::Bool(value) => Some(value.to_string()),
        Data::DateTime(_) => None,
        Data::DateTimeIso(value) | Data::DurationIso(value) => Some(value.clone()),
        Data::Error(_) | Data::Empty => None,
    }
}

fn format_number(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 9_000_000_000_000_000.0 {
        format!("{value:.0}")
    } else {
        value.to_string()
    }
}

fn cell_number(cell: Option<&Data>) -> Option<f64> {
    match cell? {
        Data::Int(value) => Some(*value as f64),
        Data::Float(value) => Some(*value),
        Data::String(value) => value
            .replace(['\u{a0}', ' '], "")
            .replace(',', ".")
            .parse()
            .ok(),
        _ => None,
    }
}

fn cell_json(cell: &Data) -> Value {
    match cell {
        Data::Int(value) => json!(value),
        Data::Float(value) if value.is_finite() => {
            if value.fract() == 0.0 && value.abs() < 9_000_000_000_000_000.0 {
                json!(*value as i64)
            } else {
                json!(value)
            }
        }
        Data::Bool(value) => json!(value),
        _ => cell_text(Some(cell)).map_or(Value::Null, Value::String),
    }
}

fn url_json(cell: Option<&Data>) -> Value {
    match cell_text(cell) {
        Some(value) if value != "." => Value::String(value),
        _ => Value::Null,
    }
}

fn header_value(response: &reqwest::Response, name: reqwest::header::HeaderName) -> Option<String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}
