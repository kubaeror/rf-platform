//! CelesTrak GP catalog (Phase C4).
//!
//! One run reserves the fetch budget once, then fetches the four requested
//! groups as CSV/OMM. CSV is authoritative: every row carries a full OMM
//! object, including catalog numbers >= 100000 that cannot be represented by a
//! fixed-width TLE. `tle_line1`/`tle_line2` therefore stay nullable.
//!
//! CelesTrak publishes GP data every two hours and answers a repeat download
//! inside the same window with HTTP 403 and `GP data has not updated ...`; that
//! response is recorded as `NOT_MODIFIED`, not as a failure. There is no ETag,
//! so a SHA-256 of the body plus the two-hour window deduplicates retries.
//!
//! All four groups are fetched and parsed before the database is touched. A
//! failed group keeps the previous snapshot, and categories are rebuilt
//! exactly only after a complete all-group refresh; a partial refresh merges
//! the freshly observed groups into the existing categories.
//!
//! The budget's 6-hour minimum interval is the normal pre-fetch guard (CelesTrak
//! updates every two hours). The SHA-256 + two-hour cache window is a second
//! guard for retries where the budget interval has already elapsed or is
//! disabled in a test/one-off run.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, NaiveDateTime, Utc};
use reqwest::header::USER_AGENT;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

const SOURCE: &str = "CELESTRAK";
const LICENSE: &str = "USSF GP public data; CelesTrak usage policy";
const ATTRIBUTION: &str = "CelesTrak / Dr. T.S. Kelso";
const USER_AGENT_VALUE: &str = "rf-platform-celestrak/0.1 (satellite catalog)";
const REQUEST_TIMEOUT_SECS: u64 = 60;
const MAX_BODY_BYTES: u64 = 32 * 1024 * 1024;
const BATCH_SIZE: usize = 1000;

/// Group order is fixed: `active` is the superset, the other three add
/// category membership.
pub const GROUPS: [&str; 4] = ["active", "amateur", "weather", "stations"];

/// Explicit per-run request cap (four groups, no retries).
pub const MAX_REQUESTS_PER_RUN: usize = 4;

const OMM_COLUMNS: [&str; 17] = [
    "OBJECT_NAME",
    "OBJECT_ID",
    "EPOCH",
    "MEAN_MOTION",
    "ECCENTRICITY",
    "INCLINATION",
    "RA_OF_ASC_NODE",
    "ARG_OF_PERICENTER",
    "MEAN_ANOMALY",
    "EPHEMERIS_TYPE",
    "CLASSIFICATION_TYPE",
    "NORAD_CAT_ID",
    "ELEMENT_SET_NO",
    "REV_AT_EPOCH",
    "BSTAR",
    "MEAN_MOTION_DOT",
    "MEAN_MOTION_DDOT",
];

/// One CelesTrak CSV/OMM row.
#[derive(Debug, Clone, PartialEq)]
pub struct CelestrakRow {
    pub norad_cat_id: i64,
    pub name: String,
    pub object_id: Option<String>,
    pub epoch: DateTime<Utc>,
    pub categories: Vec<String>,
    pub omm: Value,
}

/// Parses one CelesTrak CSV group. The response must contain the documented
/// 17-column OMM header and at least one data row.
pub fn parse_group(group: &str, body: &[u8]) -> Result<Vec<CelestrakRow>> {
    if !GROUPS.contains(&group) {
        bail!("unknown CelesTrak group {group:?}");
    }

    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(body);
    let header = reader.headers().context("CelesTrak CSV has no header")?;
    let mut indexes = BTreeMap::new();
    for (index, name) in header.iter().enumerate() {
        indexes.insert(
            name.trim_start_matches('\u{feff}').trim().to_string(),
            index,
        );
    }
    for column in OMM_COLUMNS {
        if !indexes.contains_key(column) {
            bail!("CelesTrak CSV is missing column {column:?}");
        }
    }

    let mut rows = Vec::new();
    for (index, record) in reader.records().enumerate() {
        let record = record.with_context(|| format!("CelesTrak CSV row {}", index + 2))?;
        let value = |column: &str| -> &str {
            record
                .get(indexes[column])
                .map(str::trim)
                .unwrap_or_default()
        };

        let norad = value("NORAD_CAT_ID")
            .parse::<i64>()
            .with_context(|| format!("CelesTrak row {} has an invalid NORAD_CAT_ID", index + 2))?;
        if norad <= 0 {
            bail!(
                "CelesTrak row {} has a non-positive NORAD_CAT_ID",
                index + 2
            );
        }
        let name = value("OBJECT_NAME");
        if name.is_empty() {
            bail!("CelesTrak row {} has an empty OBJECT_NAME", index + 2);
        }
        let epoch_raw = value("EPOCH");
        let epoch = parse_epoch(epoch_raw)
            .with_context(|| format!("CelesTrak row {} has an invalid EPOCH", index + 2))?;

        let mut omm = Map::new();
        for column in OMM_COLUMNS {
            let raw = value(column);
            match column {
                "OBJECT_NAME" | "OBJECT_ID" | "EPOCH" | "CLASSIFICATION_TYPE" => {
                    omm.insert(column.to_string(), Value::String(raw.to_string()));
                }
                "NORAD_CAT_ID" | "EPHEMERIS_TYPE" | "ELEMENT_SET_NO" | "REV_AT_EPOCH" => {
                    let parsed = raw.parse::<i64>().with_context(|| {
                        format!("CelesTrak row {} has an invalid {column}", index + 2)
                    })?;
                    omm.insert(column.to_string(), Value::from(parsed));
                }
                _ => {
                    let parsed = raw
                        .parse::<f64>()
                        .with_context(|| {
                            format!("CelesTrak row {} has an invalid {column}", index + 2)
                        })
                        .and_then(|number| {
                            serde_json::Number::from_f64(number)
                                .map(Value::Number)
                                .ok_or_else(|| {
                                    anyhow!("CelesTrak row {} has a non-finite {column}", index + 2)
                                })
                        })?;
                    omm.insert(column.to_string(), parsed);
                }
            }
        }

        rows.push(CelestrakRow {
            norad_cat_id: norad,
            name: name.to_string(),
            object_id: non_empty(value("OBJECT_ID")),
            epoch,
            categories: vec![group.to_string()],
            omm: Value::Object(omm),
        });
    }

    if rows.is_empty() {
        bail!("CelesTrak {group} response contains no rows");
    }
    Ok(rows)
}

/// Merges parsed groups by NORAD ID and unions their category membership.
/// Earlier rows keep their name/OMM; later groups only add categories.
pub fn merge_groups(groups: &[(String, Vec<CelestrakRow>)]) -> Vec<CelestrakRow> {
    let mut merged: BTreeMap<i64, CelestrakRow> = BTreeMap::new();
    for (group, rows) in groups {
        for row in rows {
            match merged.get_mut(&row.norad_cat_id) {
                Some(existing) => {
                    if !existing.categories.contains(group) {
                        existing.categories.push(group.clone());
                    }
                    let mut categories: BTreeSet<String> =
                        existing.categories.iter().cloned().collect();
                    categories.extend(row.categories.iter().cloned());
                    existing.categories = categories.into_iter().collect();
                }
                None => {
                    merged.insert(row.norad_cat_id, row.clone());
                }
            }
        }
    }
    merged.into_values().collect()
}

/// A repeat CelesTrak download inside the same two-hour window is a 403 with
/// this body. It means the cached snapshot is still current.
pub fn is_not_updated_body(body: &[u8]) -> bool {
    String::from_utf8_lossy(body)
        .trim_start()
        .starts_with("GP data has not updated")
}

fn parse_epoch(raw: &str) -> Result<DateTime<Utc>> {
    let raw = raw.trim().trim_end_matches('Z');
    let naive = NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S%.f")
        .with_context(|| format!("invalid CelesTrak epoch {raw:?}"))?;
    Ok(naive.and_utc())
}

fn non_empty(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_string())
}

fn sha256_hex(value: &[u8]) -> String {
    hex::encode(Sha256::digest(value))
}

fn group_url(base: &reqwest::Url, group: &str) -> Result<reqwest::Url> {
    let mut url = base.clone();
    url.set_query(None);
    url.query_pairs_mut()
        .append_pair("GROUP", group)
        .append_pair("FORMAT", "csv");
    Ok(url)
}

enum CelestrakCacheWrite {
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

impl CelestrakCacheWrite {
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
    writes: &[CelestrakCacheWrite],
    now: DateTime<Utc>,
) -> Result<()> {
    for write in writes {
        match write {
            CelestrakCacheWrite::Success {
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
            CelestrakCacheWrite::NotModified { request_key } => {
                http_cache::record_not_modified(pool, SOURCE, request_key, now).await?;
            }
        }
    }
    Ok(())
}

enum FetchedGroup {
    Fresh {
        request_key: String,
        group: String,
        etag: Option<String>,
        last_modified: Option<String>,
        sha256: String,
        rows: Vec<CelestrakRow>,
    },
    NotModified {
        write: CelestrakCacheWrite,
    },
    Backoff,
}

async fn record_group_error(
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

async fn fetch_group(
    pool: &PgPool,
    client: &reqwest::Client,
    url: &reqwest::Url,
    group: &str,
    now: DateTime<Utc>,
    cap: &http_cache::RequestCap,
) -> Result<FetchedGroup> {
    let request_key = http_cache::redacted_key("celestrak", &[group]);
    if http_cache::cache_backoff_active(pool, SOURCE, &request_key, now).await? {
        tracing::info!(group, "CelesTrak group is in cache backoff; skipping");
        return Ok(FetchedGroup::Backoff);
    }
    http_cache::acquire_request_slot(cap, pool, SOURCE, &request_key, now).await?;
    let conditional = fetch_runtime::conditional_headers(pool, SOURCE, &request_key).await?;
    let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, &request_key).await?;
    let request = http_cache::apply_conditionals(
        client.get(url.clone()).header(USER_AGENT, USER_AGENT_VALUE),
        &conditional,
    );
    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            let message = format!("CelesTrak request failed: {}", error.without_url());
            record_group_error(
                pool,
                &request_key,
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
        return Ok(FetchedGroup::NotModified {
            write: CelestrakCacheWrite::NotModified { request_key },
        });
    }
    if status == reqwest::StatusCode::FORBIDDEN {
        let body = response.bytes().await.unwrap_or_default();
        if is_not_updated_body(&body) {
            return Ok(FetchedGroup::NotModified {
                write: CelestrakCacheWrite::NotModified { request_key },
            });
        }
        let message = format!("CelesTrak {group} fetch failed: HTTP {status}");
        record_group_error(
            pool,
            &request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &format!("CelesTrak HTTP {status}"),
            Some(now + chrono::Duration::hours(1)),
        )
        .await;
        bail!("{message}");
    }

    if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
        let retry_after = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok());
        let minimum = if status.is_server_error() {
            now + chrono::Duration::minutes(15)
        } else {
            now + chrono::Duration::minutes(1)
        };
        let next = fetch_runtime::policy::parse_retry_after(retry_after, now)
            .map(|parsed| parsed.max(minimum))
            .unwrap_or(minimum);
        let error_status = if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            fetch_runtime::ErrorStatus::RateLimited
        } else {
            fetch_runtime::ErrorStatus::Error
        };
        let message = format!("CelesTrak {group} is rate limited or unavailable: HTTP {status}");
        record_group_error(
            pool,
            &request_key,
            now,
            error_status,
            &format!("CelesTrak HTTP {status}"),
            Some(next),
        )
        .await;
        bail!("{message}");
    }

    if !status.is_success() {
        let message = format!("CelesTrak {group} fetch failed: HTTP {status}");
        record_group_error(
            pool,
            &request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &format!("CelesTrak HTTP {status}"),
            Some(now + chrono::Duration::minutes(5)),
        )
        .await;
        bail!("{message}");
    }

    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        let message = format!("CelesTrak {group} response exceeds the size limit");
        record_group_error(
            pool,
            &request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &message,
            Some(now + chrono::Duration::seconds(300)),
        )
        .await;
        bail!("{message}");
    }
    let bytes = match response.bytes().await {
        Ok(bytes) => bytes,
        Err(error) => {
            let message = format!("CelesTrak body read failed: {}", error.without_url());
            record_group_error(
                pool,
                &request_key,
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
        let message = format!("CelesTrak {group} response exceeds the size limit");
        record_group_error(
            pool,
            &request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &message,
            Some(now + chrono::Duration::seconds(300)),
        )
        .await;
        bail!("{message}");
    }

    let sha256 = sha256_hex(&bytes);
    if previous_hash.as_deref() == Some(sha256.as_str()) {
        return Ok(FetchedGroup::NotModified {
            write: CelestrakCacheWrite::NotModified { request_key },
        });
    }

    let rows = match parse_group(group, &bytes) {
        Ok(rows) => rows,
        Err(error) => {
            let message = format!(
                "CelesTrak {group} response rejected: {}",
                http_cache::without_url_message(&error)
            );
            record_group_error(
                pool,
                &request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }
    };
    Ok(FetchedGroup::Fresh {
        request_key,
        group: group.to_string(),
        etag,
        last_modified,
        sha256,
        rows,
    })
}

/// Upserts the merged snapshot. `complete` means every group returned a fresh
/// 200 response; only then are categories rebuilt exactly.
pub async fn upsert(
    pool: &PgPool,
    rows: &[CelestrakRow],
    complete: bool,
    run_start: DateTime<Utc>,
) -> Result<RunStats> {
    let mut tx = pool.begin().await?;
    for chunk in rows.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO satellites
                 (norad_cat_id, name, status, categories, tle_epoch, tle_source,
                  tle_license, tle_attribution, tle_fetched_at, omm, fetched_at)
             ",
        );
        query.push_values(chunk, |mut row, satellite| {
            row.push_bind(satellite.norad_cat_id)
                .push_bind(&satellite.name)
                .push_bind("IN_ORBIT")
                .push_bind(&satellite.categories)
                .push_bind(satellite.epoch)
                .push_bind(SOURCE)
                .push_bind(LICENSE)
                .push_bind(ATTRIBUTION)
                .push_bind(run_start)
                .push_bind(&satellite.omm)
                .push_bind(run_start);
        });
        query.push(
            " ON CONFLICT (norad_cat_id) DO UPDATE SET \
                 name = EXCLUDED.name, \
                 status = CASE \
                     WHEN satellites.status IN ('UNKNOWN', 'IN_ORBIT') THEN 'IN_ORBIT' \
                     ELSE satellites.status \
                 END, \
                 tle_epoch = EXCLUDED.tle_epoch, \
                 tle_source = EXCLUDED.tle_source, \
                 tle_license = EXCLUDED.tle_license, \
                 tle_attribution = EXCLUDED.tle_attribution, \
                 tle_fetched_at = EXCLUDED.tle_fetched_at, \
                 omm = EXCLUDED.omm, \
                 fetched_at = EXCLUDED.fetched_at, \
                 updated_at = now(), \
                 categories = ",
        );
        if complete {
            query.push("EXCLUDED.categories");
        } else {
            query.push(
                "ARRAY(SELECT DISTINCT unnest(satellites.categories || EXCLUDED.categories) \
                 ORDER BY 1)",
            );
        }
        query.build().execute(&mut *tx).await?;
    }

    if complete {
        let ids: Vec<i64> = rows.iter().map(|row| row.norad_cat_id).collect();
        sqlx::query(
            "UPDATE satellites
             SET categories = '{}'::text[]
             WHERE categories <> '{}'::text[]
               AND NOT (norad_cat_id = ANY($1))",
        )
        .bind(&ids)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;

    Ok(RunStats {
        seen: rows.len() as i64,
        changed: rows.len() as i64,
        skipped: false,
    })
}

/// Fetches the four groups and imports one complete or merged snapshot.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    let base = policy
        .bulk_source_url
        .as_deref()
        .ok_or_else(|| anyhow!("CELESTRAK has no bulk source URL"))?;
    let base = reqwest::Url::parse(base).context("CELESTRAK bulk source URL is invalid")?;
    let now = Utc::now();
    if !http_cache::reserve_run_budget(pool, SOURCE, now).await? {
        tracing::info!("CELESTRAK budget exhausted; skipping fetch");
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

    let mut snapshots = Vec::new();
    let mut pending: Vec<CelestrakCacheWrite> = Vec::new();
    let mut complete = true;
    for group in GROUPS {
        let url = group_url(&base, group)?;
        let fetched = match fetch_group(pool, &client, &url, group, now, &cap).await {
            Ok(fetched) => fetched,
            Err(error) => {
                let message = format!(
                    "CelesTrak import failed: {}",
                    http_cache::without_url_message(&error)
                );
                for write in pending.iter().filter(|write| write.is_success()) {
                    record_group_error(
                        pool,
                        write.request_key(),
                        now,
                        fetch_runtime::ErrorStatus::Error,
                        &message,
                        Some(now + chrono::Duration::seconds(300)),
                    )
                    .await;
                }
                let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
                return Err(error);
            }
        };
        match fetched {
            FetchedGroup::Fresh {
                request_key,
                group,
                etag,
                last_modified,
                sha256,
                rows,
            } => {
                pending.push(CelestrakCacheWrite::Success {
                    request_key,
                    etag,
                    last_modified,
                    sha256,
                });
                snapshots.push((group, rows));
            }
            FetchedGroup::NotModified { write } => {
                pending.push(write);
                complete = false;
            }
            FetchedGroup::Backoff => {
                if pending.is_empty() {
                    tracing::info!(
                        group,
                        "CelesTrak first group is in cache backoff; skipping run"
                    );
                    return Ok(Some(RunStats::default()));
                }
                let message = format!("CelesTrak {group} is in cache backoff");
                for write in pending.iter().filter(|write| write.is_success()) {
                    record_group_error(
                        pool,
                        write.request_key(),
                        now,
                        fetch_runtime::ErrorStatus::Error,
                        &message,
                        Some(now + chrono::Duration::seconds(300)),
                    )
                    .await;
                }
                let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
                bail!("{message}");
            }
        }
    }

    if snapshots.is_empty() {
        if let Err(error) = apply_pending_writes(pool, &pending, now).await {
            let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
            return Err(error);
        }
        tracing::info!("CelesTrak import complete: every group is current or not modified");
        return Ok(Some(RunStats::default()));
    }

    let rows = merge_groups(&snapshots);
    let processed = async {
        if rows.is_empty() {
            bail!("CelesTrak snapshot contains no objects");
        }
        upsert(pool, &rows, complete, now).await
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
                "CelesTrak import failed: {}",
                http_cache::without_url_message(&error)
            );
            for write in &pending {
                record_group_error(
                    pool,
                    write.request_key(),
                    now,
                    fetch_runtime::ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
            }
            let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
            tracing::warn!(%error, "CelesTrak import failed");
            Err(error)
        }
    }
}
