//! RadioID.net `user.csv` adapter for `callsign_directory`.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;

const BATCH_SIZE: usize = 1000;
const PRUNE_MIN_ENTRIES: usize = 10_000;

#[derive(Debug, Clone, PartialEq)]
pub struct RadioIdEntry {
    pub dmr_id: i64,
    pub callsign: String,
    pub name: Option<String>,
    pub country: Option<String>,
}

#[derive(Debug, Default)]
pub struct ParseReport {
    pub entries: Vec<RadioIdEntry>,
    pub skipped: i64,
    pub errors: Vec<String>,
}

pub fn parse_csv(bytes: &[u8]) -> Result<ParseReport> {
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(bytes);
    let headers: Vec<String> = reader
        .headers()
        .context("RadioID CSV has no header")?
        .iter()
        .map(normalize_header)
        .collect();

    let radio_id = find(&headers, &["radio_id", "dmr_id", "id"])
        .context("RadioID CSV has no RADIO_ID column")?;
    let callsign = find(&headers, &["callsign"]).context("RadioID CSV has no CALLSIGN column")?;
    let first_name = find(&headers, &["first_name"]);
    let last_name = find(&headers, &["last_name"]);
    let name = find(&headers, &["name"]);
    let country = find(&headers, &["country"]);

    let mut report = ParseReport::default();
    for (index, row) in reader.records().enumerate() {
        let row = match row {
            Ok(row) => row,
            Err(error) => {
                report.skipped += 1;
                report.errors.push(format!("row {}: {error}", index + 2));
                continue;
            }
        };
        let get = |column: Option<usize>| -> Option<&str> {
            column
                .and_then(|column| row.get(column))
                .map(str::trim)
                .filter(|value| !value.is_empty())
        };
        let Some(dmr_id) = get(Some(radio_id)).and_then(|value| value.parse::<i64>().ok()) else {
            report.skipped += 1;
            continue;
        };
        if dmr_id <= 0 {
            report.skipped += 1;
            continue;
        }
        let Some(callsign) = get(Some(callsign)) else {
            report.skipped += 1;
            continue;
        };

        let combined = match (get(first_name), get(last_name)) {
            (None, None) => None,
            (Some(first), None) => Some(first.to_string()),
            (None, Some(last)) => Some(last.to_string()),
            (Some(first), Some(last)) => Some(format!("{first} {last}")),
        };
        report.entries.push(RadioIdEntry {
            dmr_id,
            callsign: callsign.to_string(),
            name: combined.or_else(|| get(name).map(str::to_string)),
            country: get(country).map(str::to_string),
        });
    }
    Ok(report)
}

pub async fn upsert(pool: &PgPool, entries: &[RadioIdEntry]) -> Result<RunStats> {
    upsert_with_options(pool, entries, PRUNE_MIN_ENTRIES).await
}

/// Upsert and, for a full snapshot above `prune_min`, remove directory IDs
/// that disappeared from the source. The threshold protects a truncated or
/// partial download from wiping the directory.
pub async fn upsert_with_options(
    pool: &PgPool,
    entries: &[RadioIdEntry],
    prune_min: usize,
) -> Result<RunStats> {
    // A malformed export can repeat a RADIO_ID. PostgreSQL refuses a single
    // INSERT whose ON CONFLICT target appears twice, so keep the last row per
    // ID before batching.
    let mut by_id: BTreeMap<i64, RadioIdEntry> = BTreeMap::new();
    for entry in entries {
        by_id.insert(entry.dmr_id, entry.clone());
    }
    let unique: Vec<RadioIdEntry> = by_id.into_values().collect();

    let mut tx = pool.begin().await?;
    if !unique.is_empty() && unique.len() >= prune_min {
        let existing: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM callsign_directory
             WHERE source = 'RADIOID' AND dmr_id IS NOT NULL",
        )
        .fetch_one(&mut *tx)
        .await?;
        // A truncated but still above-floor feed must not wipe the directory:
        // require the new snapshot to retain at least half of the current rows.
        if existing > 0 && (unique.len() as i64) * 2 >= existing {
            let ids: Vec<i64> = unique.iter().map(|entry| entry.dmr_id).collect();
            sqlx::query(
                "DELETE FROM callsign_directory
                 WHERE source = 'RADIOID'
                   AND dmr_id IS NOT NULL
                   AND NOT (dmr_id = ANY($1))",
            )
            .bind(&ids)
            .execute(&mut *tx)
            .await?;
        }
    }
    for chunk in unique.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO callsign_directory (source, dmr_id, callsign, name, country) ",
        );
        query.push_values(chunk, |mut row, entry| {
            row.push_bind("RADIOID")
                .push_bind(entry.dmr_id)
                .push_bind(&entry.callsign)
                .push_bind(&entry.name)
                .push_bind(&entry.country);
        });
        query.push(
            " ON CONFLICT (source, dmr_id) DO UPDATE SET \
                 callsign = EXCLUDED.callsign, \
                 name = EXCLUDED.name, \
                 country = EXCLUDED.country, \
                 updated_at = now()",
        );
        query.build().execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(RunStats {
        seen: unique.len() as i64,
        changed: unique.len() as i64,
        skipped: false,
    })
}

fn normalize_header(header: &str) -> String {
    header
        .trim_start_matches('\u{feff}')
        .trim()
        .to_ascii_lowercase()
        .replace([' ', '-'], "_")
}

fn find(headers: &[String], aliases: &[&str]) -> Option<usize> {
    headers
        .iter()
        .position(|header| aliases.contains(&header.as_str()))
}

use std::time::Duration;

use reqwest::header::{
    ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, RETRY_AFTER, USER_AGENT,
};
use sha2::{Digest, Sha256};

use crate::run::SourcePolicy;
use crate::sources::http_cache;

const MAX_BODY_BYTES: u64 = 64 * 1024 * 1024;

/// Fetch `user.csv`, honour conditional GET/budget, and upsert callsign rows.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> anyhow::Result<Option<RunStats>> {
    let url = policy
        .bulk_source_url
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("RADIOID has no bulk source URL"))?;
    let now = chrono::Utc::now();
    let request_key = http_cache::redacted_key("radioid", &["user.csv"]);
    let budget = fetch_runtime::reserve_budget(pool, "RADIOID", now).await?;
    if !budget.allowed {
        tracing::info!(
            next_allowed_at = ?budget.next_allowed_at,
            "RADIOID budget exhausted; skipping fetch"
        );
        return Ok(Some(RunStats {
            skipped: true,
            ..RunStats::default()
        }));
    }

    if http_cache::cache_backoff_active(pool, "RADIOID", &request_key, now).await? {
        tracing::info!("RadioID request is in cache backoff; skipping fetch");
        return Ok(Some(RunStats::default()));
    }
    let conditional = fetch_runtime::conditional_headers(pool, "RADIOID", &request_key).await?;
    let previous_hash = http_cache::cached_content_sha256(pool, "RADIOID", &request_key).await?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .user_agent("rf-platform-radioid/0.1")
        .build()?;
    let mut request = client
        .get(url)
        .header(USER_AGENT, "rf-platform-radioid/0.1");
    if let Some(etag) = conditional.etag.as_deref() {
        request = request.header(IF_NONE_MATCH, etag);
    }
    if let Some(last_modified) = conditional.last_modified.as_deref() {
        request = request.header(IF_MODIFIED_SINCE, last_modified);
    }

    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            let message = format!("RadioID request failed: {}", error.without_url());
            http_cache::record_error(
                pool,
                "RADIOID",
                &request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await?;
            anyhow::bail!("{message}");
        }
    };
    let status = response.status();
    let etag = header_value(&response, ETAG);
    let last_modified = header_value(&response, LAST_MODIFIED);

    if status == reqwest::StatusCode::NOT_MODIFIED {
        fetch_runtime::record_not_modified(pool, "RADIOID", &request_key, now).await?;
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
            "RADIOID",
            &request_key,
            now,
            error_status,
            &format!("RadioID HTTP {status}"),
            next,
        )
        .await?;
        anyhow::bail!("RadioID rate limited or unavailable: HTTP {status}");
    }
    if !status.is_success() {
        http_cache::record_error(
            pool,
            "RADIOID",
            &request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &format!("RadioID HTTP {status}"),
            Some(now + chrono::Duration::seconds(300)),
        )
        .await?;
        anyhow::bail!("RadioID fetch failed: HTTP {status}");
    }

    let processed = async {
        if response
            .content_length()
            .is_some_and(|length| length > MAX_BODY_BYTES)
        {
            anyhow::bail!("RadioID response exceeds the size limit");
        }
        let bytes = response.bytes().await.map_err(|error| {
            anyhow::anyhow!("RadioID body read failed: {}", error.without_url())
        })?;
        if bytes.len() as u64 > MAX_BODY_BYTES {
            anyhow::bail!("RadioID response exceeds the size limit");
        }
        let sha256 = hex::encode(Sha256::digest(&bytes));
        if previous_hash.as_deref() == Some(sha256.as_str()) {
            fetch_runtime::record_not_modified(pool, "RADIOID", &request_key, now).await?;
            return Ok::<_, anyhow::Error>(RunStats::default());
        }
        let report = parse_csv(&bytes)?;
        if report.entries.is_empty() {
            anyhow::bail!("RadioID response contains no valid callsign rows");
        }
        let stats = upsert(pool, &report.entries).await?;
        fetch_runtime::record_success(
            pool,
            "RADIOID",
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
            "RadioID callsign import complete"
        );
        Ok::<_, anyhow::Error>(stats)
    }
    .await;

    if let Err(error) = &processed {
        let message = format!(
            "RadioID response processing failed: {}",
            http_cache::without_url_message(error)
        );
        if let Err(cache_error) = http_cache::record_error(
            pool,
            "RADIOID",
            &request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &message,
            Some(now + chrono::Duration::seconds(300)),
        )
        .await
        {
            tracing::error!(%cache_error, "RadioID cache error write failed");
        }
        tracing::warn!(%error, "RadioID response processing failed");
    }

    processed.map(Some)
}

fn header_value(response: &reqwest::Response, name: reqwest::header::HeaderName) -> Option<String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}
