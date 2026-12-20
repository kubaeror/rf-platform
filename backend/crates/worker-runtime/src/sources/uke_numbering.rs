//! UKE `Tablice Zagospodarowania Numeracji` JSON tables (B6).
//!
//! The public numbering registry is published as fourteen DataTables JSON
//! endpoints, one per category. Every source value is a string; the adapter
//! stores them verbatim because leading zeroes (`"01"`), spaces (`"010 001"`)
//! and range syntax (`"12(5,7)"`) are significant. Ranges are never expanded:
//! `number_prefix` is the part before `(` and `number_pattern` is the part
//! inside the parentheses.
//!
//! A run reserves the fetch budget once, then fetches all fourteen category
//! tables with per-URL conditional headers. Every non-304 category must be a
//! complete, non-empty snapshot (`recordsTotal == data.len()`); the bodies are
//! parsed before the database is touched, so a failure in any category leaves
//! the previous snapshot intact (all-or-nothing). The upsert is a single
//! transaction. Each category that returned a fresh 200 is pruned to
//! `fetched_at >= run_start`, but only when its new row count reaches 50% of
//! the existing category count; a 304 category is never pruned.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, NaiveDate, Utc};
use reqwest::header::{ETAG, LAST_MODIFIED, RETRY_AFTER, USER_AGENT};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

const SOURCE: &str = "UKE_NUMBERING";

/// Explicit per-run request cap (14).
pub const MAX_REQUESTS_PER_RUN: usize = 14;
const LICENSE: &str = "CC0 1.0";
const ATTRIBUTION: &str = "Urząd Komunikacji Elektronicznej";
const CONFIDENCE: &str = "HIGH";
const USER_AGENT_VALUE: &str = "rf-platform-uke-numbering/0.1";
const REQUEST_TIMEOUT_SECS: u64 = 120;
const MAX_BODY_BYTES: u64 = 8 * 1024 * 1024;
const BATCH_SIZE: usize = 1000;

/// The fourteen table names used in `{category}_tables.json` URLs.
pub const CATEGORIES: [&str; 14] = [
    "pstn", "plmn", "mnc", "ndsi", "aus", "hesc", "ndin", "nds", "ispc", "nspc", "voip", "nrnp",
    "m2m", "orvc",
];

/// One numbered range or number from one category table.
#[derive(Debug, Clone, PartialEq)]
pub struct NumberingPlan {
    pub external_id: String,
    pub category: String,
    pub number_raw: String,
    pub number_prefix: Option<String>,
    pub number_pattern: Option<String>,
    pub number_kind: Option<String>,
    pub provider_id: Option<String>,
    pub provider_name: Option<String>,
    pub zone_ab: Option<String>,
    pub zone_name: Option<String>,
    pub zone_symbol: Option<String>,
    pub numbering_area: Option<String>,
    pub number_type: Option<String>,
    pub service_description: Option<String>,
    pub service_entity: Option<String>,
    pub network: Option<String>,
    pub location: Option<String>,
    pub date_added: Option<NaiveDate>,
    pub date_deleted: Option<NaiveDate>,
    pub modified_at: Option<NaiveDate>,
    pub raw: Value,
}

/// Returns the JSON key that carries the number/range for a category.
fn number_field(category: &str) -> Option<&'static str> {
    Some(match category {
        "pstn" | "plmn" | "m2m" | "voip" | "ndin" => "scope",
        "mnc" | "ndsi" | "nds" | "aus" | "hesc" | "ispc" | "nspc" => "number",
        "nrnp" => "routing_number",
        "orvc" => "phone_number",
        _ => return None,
    })
}

/// Parses one category table and validates that it is a complete snapshot.
pub fn parse_category(category: &str, body: &[u8]) -> Result<Vec<NumberingPlan>> {
    let category = category.to_ascii_lowercase();
    let number_key = number_field(&category)
        .ok_or_else(|| anyhow!("unknown UKE numbering category {category:?}"))?;
    let table = category.to_ascii_uppercase();

    let payload: Value = serde_json::from_slice(body)
        .with_context(|| format!("UKE numbering {category} response is not valid JSON"))?;
    let object = payload
        .as_object()
        .ok_or_else(|| anyhow!("UKE numbering {category} response is not an object"))?;
    let records_total = object
        .get("recordsTotal")
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow!("UKE numbering {category} response has no recordsTotal"))?;
    let data = object
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("UKE numbering {category} response has no data array"))?;
    if data.is_empty() {
        bail!("UKE numbering {category} response has empty data");
    }
    if records_total != data.len() as u64 {
        bail!(
            "UKE numbering {category} response is incomplete: recordsTotal {records_total} but {} rows",
            data.len()
        );
    }

    let mut plans = Vec::with_capacity(data.len());
    let mut skipped = 0usize;
    for (index, row) in data.iter().enumerate() {
        let object = row
            .as_object()
            .ok_or_else(|| anyhow!("UKE numbering {category} row {index} is not a JSON object"))?;
        let number_raw = object
            .get(number_key)
            .and_then(Value::as_str)
            .ok_or_else(|| {
                anyhow!("UKE numbering {category} row {index} has no {number_key} string")
            })?;
        if number_raw.is_empty() {
            skipped += 1;
            continue;
        }

        let raw_json = serde_json::to_string(row)
            .with_context(|| format!("UKE numbering {category} row {index} cannot be hashed"))?;
        let external_id = sha256_hex(format!("{category}|{raw_json}"));
        let (number_prefix, number_pattern) = split_number(number_raw);

        plans.push(NumberingPlan {
            external_id,
            category: table.clone(),
            number_raw: number_raw.to_string(),
            number_prefix,
            number_pattern,
            // NRNP calls the kind of route `routing_number_type`.
            number_kind: text(object, "routing_number_type"),
            provider_id: text(object, "provider_id"),
            provider_name: text(object, "provider_name"),
            zone_ab: text(object, "zone_ab"),
            zone_name: text(object, "zone_name"),
            zone_symbol: text(object, "zone_symbol"),
            numbering_area: text(object, "numbering_area"),
            number_type: text(object, "number_type"),
            // NDIN publishes `service_type_name` where AUS/HESC publish
            // `service_description`.
            service_description: text(object, "service_description")
                .or_else(|| text(object, "service_type_name")),
            service_entity: text(object, "entity_providing_services"),
            network: text(object, "network"),
            location: text(object, "location"),
            date_added: date(object, "date_added")?,
            date_deleted: date(object, "date_deletion")?,
            modified_at: date(object, "modification")?,
            raw: row.clone(),
        });
    }
    if skipped > 0 {
        tracing::warn!(
            category,
            skipped,
            "skipped UKE numbering rows without a number"
        );
    }
    Ok(plans)
}

/// Splits `"12(5,7)"` into prefix `"12"` and pattern `"5,7"`. Ranges are kept
/// as text; nothing is expanded.
fn split_number(number: &str) -> (Option<String>, Option<String>) {
    match number.split_once('(') {
        Some((prefix, rest)) => (
            non_empty(prefix),
            non_empty(rest.strip_suffix(')').unwrap_or(rest)),
        ),
        None => (Some(number.to_string()), None),
    }
}

fn text(object: &Map<String, Value>, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn non_empty(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_string())
}

fn date(object: &Map<String, Value>, key: &str) -> Result<Option<NaiveDate>> {
    let Some(value) = text(object, key) else {
        return Ok(None);
    };
    NaiveDate::parse_from_str(&value, "%Y-%m-%d")
        .map(Some)
        .with_context(|| format!("UKE numbering row has an invalid {key} date {value:?}"))
}

fn sha256_hex(value: impl AsRef<[u8]>) -> String {
    hex::encode(Sha256::digest(value.as_ref()))
}

/// Upserts all rows in one transaction and prunes each category that returned
/// a fresh full snapshot. `seen_categories` holds the uppercase table names of
/// those 200 responses.
pub async fn upsert(
    pool: &PgPool,
    plans: &[NumberingPlan],
    run_start: DateTime<Utc>,
    seen_categories: &[String],
) -> Result<RunStats> {
    // PostgreSQL rejects an INSERT whose conflict target repeats in one
    // statement, so keep the last row per content hash before batching.
    let mut by_id: BTreeMap<&str, &NumberingPlan> = BTreeMap::new();
    for plan in plans {
        by_id.insert(&plan.external_id, plan);
    }
    let unique: Vec<&NumberingPlan> = by_id.into_values().collect();

    let fresh: BTreeSet<&str> = seen_categories.iter().map(String::as_str).collect();
    let mut new_rows: BTreeMap<&str, i64> = BTreeMap::new();
    for plan in &unique {
        *new_rows.entry(plan.category.as_str()).or_default() += 1;
    }

    let mut tx = pool.begin().await?;

    let mut existing: BTreeMap<&str, i64> = BTreeMap::new();
    for category in &fresh {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM numbering_plans WHERE source = $1 AND category = $2",
        )
        .bind(SOURCE)
        .bind(*category)
        .fetch_one(&mut *tx)
        .await?;
        existing.insert(category, count);
    }

    for chunk in unique.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO numbering_plans
                 (source, external_id, category, number_raw, number_prefix,
                  number_pattern, number_kind, provider_id, provider_name,
                  zone_ab, zone_name, zone_symbol, numbering_area, number_type,
                  service_description, service_entity, network, location,
                  date_added, date_deleted, modified_at, license, attribution,
                  confidence, raw, fetched_at, updated_at)
             ",
        );
        query.push_values(chunk, |mut row, plan| {
            row.push_bind(SOURCE)
                .push_bind(&plan.external_id)
                .push_bind(&plan.category)
                .push_bind(&plan.number_raw)
                .push_bind(&plan.number_prefix)
                .push_bind(&plan.number_pattern)
                .push_bind(&plan.number_kind)
                .push_bind(&plan.provider_id)
                .push_bind(&plan.provider_name)
                .push_bind(&plan.zone_ab)
                .push_bind(&plan.zone_name)
                .push_bind(&plan.zone_symbol)
                .push_bind(&plan.numbering_area)
                .push_bind(&plan.number_type)
                .push_bind(&plan.service_description)
                .push_bind(&plan.service_entity)
                .push_bind(&plan.network)
                .push_bind(&plan.location)
                .push_bind(plan.date_added)
                .push_bind(plan.date_deleted)
                .push_bind(plan.modified_at)
                .push_bind(LICENSE)
                .push_bind(ATTRIBUTION)
                .push_bind(CONFIDENCE)
                .push_bind(&plan.raw)
                .push_bind(run_start)
                .push_bind(run_start);
        });
        query.push(
            " ON CONFLICT (source, external_id) DO UPDATE SET \
                 category = EXCLUDED.category, \
                 number_raw = EXCLUDED.number_raw, \
                 number_prefix = EXCLUDED.number_prefix, \
                 number_pattern = EXCLUDED.number_pattern, \
                 number_kind = EXCLUDED.number_kind, \
                 provider_id = EXCLUDED.provider_id, \
                 provider_name = EXCLUDED.provider_name, \
                 zone_ab = EXCLUDED.zone_ab, \
                 zone_name = EXCLUDED.zone_name, \
                 zone_symbol = EXCLUDED.zone_symbol, \
                 numbering_area = EXCLUDED.numbering_area, \
                 number_type = EXCLUDED.number_type, \
                 service_description = EXCLUDED.service_description, \
                 service_entity = EXCLUDED.service_entity, \
                 network = EXCLUDED.network, \
                 location = EXCLUDED.location, \
                 date_added = EXCLUDED.date_added, \
                 date_deleted = EXCLUDED.date_deleted, \
                 modified_at = EXCLUDED.modified_at, \
                 license = EXCLUDED.license, \
                 attribution = EXCLUDED.attribution, \
                 confidence = EXCLUDED.confidence, \
                 raw = EXCLUDED.raw, \
                 fetched_at = EXCLUDED.fetched_at, \
                 updated_at = now()",
        );
        query.build().execute(&mut *tx).await?;
    }

    let mut pruned = 0u64;
    for category in &fresh {
        let new_count = new_rows.get(category).copied().unwrap_or(0);
        let existing_count = existing.get(category).copied().unwrap_or(0);
        if new_count * 2 < existing_count {
            tracing::warn!(
                category,
                new_count,
                existing_count,
                "skipping UKE numbering prune: category is smaller than half the current rows"
            );
            continue;
        }
        pruned += sqlx::query(
            "DELETE FROM numbering_plans
             WHERE source = $1 AND category = $2 AND fetched_at < $3",
        )
        .bind(SOURCE)
        .bind(*category)
        .bind(run_start)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    }
    tx.commit().await?;

    tracing::info!(
        rows = plans.len(),
        written = unique.len(),
        categories = fresh.len(),
        pruned,
        "UKE numbering snapshot upserted"
    );

    Ok(RunStats {
        seen: plans.len() as i64,
        changed: unique.len() as i64,
        skipped: false,
    })
}

enum FetchedCategoryOutcome {
    Fresh {
        snapshot: FetchedCategory,
        plans: Vec<NumberingPlan>,
    },
    NotModified,
    Backoff,
}

struct FetchedCategory {
    request_key: String,
    etag: Option<String>,
    last_modified: Option<String>,
    sha256: String,
    category: String,
}

/// Fetches one category table.
async fn fetch_category(
    pool: &PgPool,
    client: &reqwest::Client,
    base: &str,
    category: &str,
    now: DateTime<Utc>,
    cap: &http_cache::RequestCap,
) -> Result<FetchedCategoryOutcome> {
    let url = format!("{base}/{category}_tables.json?start=0&length=50000");
    let request_key = http_cache::redacted_key("uke_numbering", &[category]);
    if http_cache::cache_backoff_active(pool, SOURCE, &request_key, now).await? {
        tracing::info!(
            category,
            "UKE numbering category is in cache backoff; skipping"
        );
        return Ok(FetchedCategoryOutcome::Backoff);
    }
    http_cache::acquire_request_slot(cap, pool, SOURCE, &request_key, now).await?;
    let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, &request_key).await?;
    let conditional = fetch_runtime::conditional_headers(pool, SOURCE, &request_key).await?;
    let request = http_cache::apply_conditionals(
        client.get(&url).header(USER_AGENT, USER_AGENT_VALUE),
        &conditional,
    );

    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            let message = format!("UKE numbering request failed: {}", error.without_url());
            record_cache_error(
                pool,
                &request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            return Err(anyhow!(message));
        }
    };
    let status = response.status();
    let etag = header_value(&response, ETAG);
    let last_modified = header_value(&response, LAST_MODIFIED);

    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(FetchedCategoryOutcome::NotModified);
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
            &format!("UKE numbering HTTP {status}"),
            next,
        )
        .await?;
        bail!("UKE numbering rate limited or unavailable: HTTP {status}");
    }
    if !status.is_success() {
        http_cache::record_error(
            pool,
            SOURCE,
            &request_key,
            now,
            fetch_runtime::ErrorStatus::Error,
            &format!("UKE numbering HTTP {status}"),
            Some(now + chrono::Duration::seconds(300)),
        )
        .await?;
        bail!("UKE numbering fetch failed: HTTP {status}");
    }

    let processed: Result<Option<(String, Vec<NumberingPlan>)>> = async {
        let bytes = read_body(response).await?;
        let sha256 = sha256_hex(&bytes);
        if previous_hash.as_deref() == Some(sha256.as_str()) {
            return Ok(None);
        }
        let plans = parse_category(category, &bytes)?;
        Ok(Some((sha256, plans)))
    }
    .await;

    match processed {
        Ok(None) => Ok(FetchedCategoryOutcome::NotModified),
        Ok(Some((sha256, plans))) => Ok(FetchedCategoryOutcome::Fresh {
            snapshot: FetchedCategory {
                request_key,
                etag,
                last_modified,
                sha256,
                category: category.to_ascii_uppercase(),
            },
            plans,
        }),
        Err(error) => {
            let message = format!(
                "UKE numbering response processing failed: {}",
                http_cache::without_url_message(&error)
            );
            record_cache_error(
                pool,
                &request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            tracing::warn!(%error, "UKE numbering response processing failed");
            Err(error)
        }
    }
}

async fn read_body(response: reqwest::Response) -> Result<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        bail!("UKE numbering response exceeds the size limit");
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|error| anyhow!("UKE numbering body read failed: {}", error.without_url()))?;
    if bytes.len() as u64 > MAX_BODY_BYTES {
        bail!("UKE numbering response exceeds the size limit");
    }
    Ok(bytes.to_vec())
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

/// Fetches all fourteen tables and imports the complete snapshot.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    let base = policy
        .bulk_source_url
        .as_deref()
        .ok_or_else(|| anyhow!("UKE_NUMBERING has no bulk source URL"))?
        .trim_end_matches('/')
        .to_string();
    if base.is_empty() {
        bail!("UKE_NUMBERING has an empty bulk source URL");
    }
    let now = Utc::now();
    if !http_cache::reserve_run_budget(pool, SOURCE, now).await? {
        tracing::info!("UKE_NUMBERING budget exhausted; skipping fetch");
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

    let mut metadata = Vec::new();
    let mut plans = Vec::new();
    let mut not_modified: Vec<String> = Vec::new();
    for category in CATEGORIES {
        match fetch_category(pool, &client, &base, category, now, &cap).await {
            Ok(FetchedCategoryOutcome::Fresh {
                snapshot,
                plans: category_plans,
            }) => {
                metadata.push(snapshot);
                plans.extend(category_plans);
            }
            Ok(FetchedCategoryOutcome::NotModified) => {
                not_modified.push(http_cache::redacted_key("uke_numbering", &[category]))
            }
            Ok(FetchedCategoryOutcome::Backoff) => {
                let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
                bail!("UKE numbering category {category} is in cache backoff");
            }
            Err(error) => {
                let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
                return Err(error);
            }
        }
    }
    if metadata.is_empty() {
        for request_key in &not_modified {
            if let Err(error) =
                fetch_runtime::record_not_modified(pool, SOURCE, request_key, now).await
            {
                let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
                return Err(error.into());
            }
        }
        tracing::info!(
            not_modified = not_modified.len(),
            "UKE numbering import complete: all category tables not modified"
        );
        return Ok(Some(RunStats::default()));
    }

    let seen_categories: Vec<String> = metadata
        .iter()
        .map(|snapshot| snapshot.category.clone())
        .collect();

    let processed = async {
        let stats = upsert(pool, &plans, now, &seen_categories).await?;
        for snapshot in &metadata {
            fetch_runtime::record_success(
                pool,
                SOURCE,
                &snapshot.request_key,
                now,
                snapshot.etag.as_deref(),
                snapshot.last_modified.as_deref(),
                &snapshot.sha256,
            )
            .await?;
        }
        for request_key in &not_modified {
            fetch_runtime::record_not_modified(pool, SOURCE, request_key, now).await?;
        }
        Ok::<_, anyhow::Error>(stats)
    }
    .await;

    if let Err(error) = &processed {
        let _ = http_cache::restore_last_success(pool, SOURCE, previous_last_success).await;
        for snapshot in &metadata {
            let message = format!(
                "UKE numbering import failed: {}",
                http_cache::without_url_message(error)
            );
            record_cache_error(
                pool,
                &snapshot.request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
        }
        tracing::warn!(%error, "UKE numbering import failed");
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
