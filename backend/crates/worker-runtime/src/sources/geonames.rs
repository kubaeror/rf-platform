//! GeoNames Europe cities dump (Phase Wave 6 T5).
//!
//! The public `cities15000.zip` dump is fetched once per weekly run through
//! the shared conditional HTTP cache (`geonames:cities15000`), parsed from
//! columns 0,1,2,4,5,8,14,17 of `cities15000.txt`, filtered to
//! `geo_countries.in_scope`, and upserted into `network_cities` plus
//! `network_city_external_refs` (`PRIMARY`/`HIGH`). The worker soft-deletes
//! only its own `GEONAMES` city rows that are absent from a successful
//! snapshot; it never touches UKE `stations`/`network_sites`, C11
//! `broadcast_*`, C8a `amateur_*`, C12a `external_*`, or C13a
//! `infra_atlas_probe` tables. No alternatenames, user names, contacts, or
//! raw payloads are stored.

use std::collections::HashSet;
use std::io::{Cursor, Read};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use reqwest::header::USER_AGENT;
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use crate::heartbeat::RunStats;
use crate::run::SourcePolicy;
use crate::sources::http_cache;

pub const SOURCE: &str = "GEONAMES";
pub const WORKER: &str = "geonames-cities-europe";
pub const DEFAULT_ENDPOINT: &str = "https://download.geonames.org/export/dump/cities15000.zip";
pub const USER_AGENT_VALUE: &str = "rf-platform-geonames/0.1";
pub const LICENSE: &str = "CC BY 4.0";
pub const ATTRIBUTION: &str = "© GeoNames (https://www.geonames.org/)";

/// The complete `cities15000.zip` dump has tens of thousands of places; any
/// snapshot below 500 valid in-scope cities is a truncated or broken file.
pub const MIN_RESULTS: usize = 500;
pub const MAX_BODY_BYTES: u64 = 64 * 1024 * 1024;

/// Stable, redacted cache key: the upstream URL never appears in `fetch_cache`.
pub const REQUEST_KEY: &str = "geonames:cities15000";
pub const CACHE_REQUEST_KEY: &str = REQUEST_KEY;

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// Explicit hard per-run request cap including retries: one initial attempt
/// plus three retries for transient 429/5xx/transport failures.
pub const MAX_REQUESTS_PER_RUN: usize = 4;
const MAX_ATTEMPTS: u32 = 4;
const BACKOFF_BASE: Duration = Duration::from_secs(1);
const BACKOFF_MAX: Duration = Duration::from_secs(30);
const MAX_RETRY_AFTER_SLEEP: Duration = Duration::from_secs(5);
const MAX_UNCOMPRESSED_BYTES: u64 = 256 * 1024 * 1024;
const BATCH_SIZE: usize = 1_000;

/// One allowlisted GeoNames place: columns 0,1,2,4,5,8,14,17 only.
#[derive(Debug, Clone, PartialEq)]
pub struct GeoNamesCity {
    pub external_id: String,
    pub name: String,
    pub ascii_name: Option<String>,
    pub country_code: String,
    pub latitude: f64,
    pub longitude: f64,
    pub population: Option<i32>,
    pub timezone: Option<String>,
}

fn optional(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// Lowercases and collapses all whitespace runs to single spaces.
pub fn normalize_city_name(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Deterministic city key: `{country}:{normalized-with-dashes}-{external_id}`.
pub fn make_city_key(country_code: &str, name: &str, external_id: &str) -> String {
    let country = country_code.trim().to_ascii_lowercase();
    let slug = normalize_city_name(name).replace(' ', "-");
    format!("{country}:{slug}-{}", external_id.trim())
}

fn parse_city_row(columns: &[&str], in_scope_countries: &HashSet<String>) -> Option<GeoNamesCity> {
    if columns.len() < 18 {
        return None;
    }
    let external_id = columns[0].trim();
    external_id.parse::<u64>().ok().filter(|id| *id > 0)?;
    let name = columns[1].trim();
    if name.is_empty() {
        return None;
    }
    let ascii_name = optional(columns[2]);
    let latitude = columns[4]
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && (-90.0..=90.0).contains(value))?;
    let longitude = columns[5]
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && (-180.0..=180.0).contains(value))?;
    let country_code = columns[8].trim().to_ascii_uppercase();
    if country_code.len() != 2 || !country_code.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return None;
    }
    if !in_scope_countries.contains(&country_code) {
        return None;
    }
    let population = columns[14]
        .trim()
        .parse::<i32>()
        .ok()
        .filter(|value| *value >= 0);
    let timezone = optional(columns[17]);
    Some(GeoNamesCity {
        external_id: external_id.to_string(),
        name: name.to_string(),
        ascii_name,
        country_code,
        latitude,
        longitude,
        population,
        timezone,
    })
}

/// Parses the ZIP's `cities15000.txt` TSV, skipping invalid/out-of-scope rows
/// and deduplicating external IDs (first wins). A broken ZIP/archive or a
/// missing text member is an error; a short result is allowed here and is
/// rejected by the full-snapshot worker.
pub fn parse_cities_zip(
    bytes: &[u8],
    in_scope_countries: &HashSet<String>,
) -> Result<Vec<GeoNamesCity>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .context("GeoNames cities ZIP is not a valid archive")?;
    let mut chosen: Option<usize> = None;
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .with_context(|| format!("GeoNames ZIP member {index} could not be read"))?;
        let name = entry
            .name()
            .with_context(|| format!("GeoNames ZIP member {index} has an invalid name"))?;
        if name.ends_with('/') {
            continue;
        }
        let name_text = name.as_ref();
        let file_name = name_text.rsplit('/').next().unwrap_or(name_text);
        if file_name.eq_ignore_ascii_case("cities15000.txt") {
            chosen = Some(index);
            break;
        }
        if chosen.is_none() && file_name.to_ascii_lowercase().ends_with(".txt") {
            chosen = Some(index);
        }
    }
    let index =
        chosen.ok_or_else(|| anyhow::anyhow!("GeoNames ZIP contains no cities text file"))?;
    let mut text = String::new();
    let mut member = archive
        .by_index(index)
        .context("GeoNames cities text member could not be opened")?;
    member
        .by_ref()
        .take(MAX_UNCOMPRESSED_BYTES.saturating_add(1))
        .read_to_string(&mut text)
        .context("GeoNames cities text is not valid UTF-8")?;
    if text.len() as u64 > MAX_UNCOMPRESSED_BYTES {
        bail!("GeoNames cities text exceeds the {MAX_UNCOMPRESSED_BYTES} byte decompressed limit");
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);

    let mut cities = Vec::new();
    let mut seen = HashSet::new();
    for line in text.lines() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.trim().is_empty() {
            continue;
        }
        let columns: Vec<&str> = line.split('\t').collect();
        if columns
            .first()
            .is_some_and(|first| first.trim().eq_ignore_ascii_case("geonameid"))
        {
            continue;
        }
        let Some(city) = parse_city_row(&columns, in_scope_countries) else {
            continue;
        };
        if seen.insert(city.external_id.clone()) {
            cities.push(city);
        }
    }
    Ok(cities)
}

async fn source_gate_open(pool: &PgPool) -> Result<bool> {
    let row: Option<(bool, String, bool, bool)> = sqlx::query_as(
        "SELECT enabled, license_status, consent_required,
                (consent_reference IS NOT NULL AND btrim(consent_reference) <> ''
                 AND consent_date IS NOT NULL)
         FROM source_catalog WHERE key = $1",
    )
    .bind(SOURCE)
    .fetch_optional(pool)
    .await?;
    Ok(match row {
        Some((enabled, license_status, consent_required, consent_recorded)) => {
            enabled && license_status == "approved" && (!consent_required || consent_recorded)
        }
        None => false,
    })
}

async fn load_in_scope_countries(pool: &PgPool) -> Result<HashSet<String>> {
    let codes: Vec<String> = sqlx::query_scalar("SELECT code FROM geo_countries WHERE in_scope")
        .fetch_all(pool)
        .await?;
    Ok(codes
        .into_iter()
        .map(|code| code.trim().to_ascii_uppercase())
        .collect())
}

/// Builds the HTTP client with the GeoNames contract timeouts/user agent.
pub fn build_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .user_agent(USER_AGENT_VALUE)
        .gzip(true)
        .http1_only()
        .build()
        .context("could not build the GeoNames HTTP client")
}

fn is_loopback_endpoint(endpoint: &str) -> bool {
    let Some(rest) = endpoint
        .strip_prefix("http://")
        .or_else(|| endpoint.strip_prefix("https://"))
    else {
        return false;
    };
    rest.starts_with("127.0.0.1:") || rest.starts_with("localhost:") || rest.starts_with("[::1]:")
}

fn retry_delay(endpoint: &str, attempt: u32) -> Duration {
    if is_loopback_endpoint(endpoint) {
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

async fn record_error(
    pool: &PgPool,
    key: &str,
    now: DateTime<Utc>,
    status: http_cache::ErrorStatus,
    message: &str,
    next_allowed_at: Option<DateTime<Utc>>,
) {
    http_cache::log_record_error(pool, SOURCE, key, now, status, message, next_allowed_at).await;
}

/// Fetches, validates and imports one GeoNames cities snapshot. The gate is
/// checked before any HTTP/budget/write; only one run-level budget unit is
/// reserved and at most [`MAX_REQUESTS_PER_RUN`] attempts (including retries)
/// may be made.
pub async fn run_geonames(
    pool: &PgPool,
    client: &reqwest::Client,
    endpoint: &str,
) -> Result<RunStats> {
    if !source_gate_open(pool).await? {
        tracing::info!(source = SOURCE, "source gate blocked");
        return Ok(RunStats::default());
    }
    let in_scope = load_in_scope_countries(pool).await?;
    let now = Utc::now();
    if !http_cache::reserve_run_budget(pool, SOURCE, now).await? {
        tracing::info!("GeoNames budget exhausted; skipping fetch");
        return Ok(RunStats::default());
    }
    let key = REQUEST_KEY;
    if http_cache::cache_backoff_active(pool, SOURCE, key, now).await? {
        tracing::info!("GeoNames request is in cache backoff; skipping fetch");
        return Ok(RunStats::default());
    }
    let conditional = http_cache::conditional_headers(pool, SOURCE, key).await?;
    let previous_hash = http_cache::cached_content_sha256(pool, SOURCE, key).await?;
    let cap = http_cache::RequestCap::new(MAX_REQUESTS_PER_RUN);
    let mut last_error = String::new();
    let mut last_rate_limited = false;
    let mut last_next_allowed: Option<DateTime<Utc>> = None;

    for attempt in 0..MAX_ATTEMPTS {
        http_cache::acquire_request_slot(&cap, pool, SOURCE, key, now).await?;
        let request = http_cache::apply_conditionals(
            client.get(endpoint).header(USER_AGENT, USER_AGENT_VALUE),
            &conditional,
        );
        let response = match request.send().await {
            Ok(response) => response,
            Err(error) => {
                last_error = format!(
                    "GeoNames request failed: {}",
                    http_cache::without_url_message(&anyhow::Error::new(error))
                );
                last_rate_limited = false;
                last_next_allowed = Some(now + chrono::Duration::seconds(300));
                if attempt + 1 >= MAX_ATTEMPTS {
                    break;
                }
                let delay = retry_delay(endpoint, attempt);
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                continue;
            }
        };

        let status = response.status();
        if status == reqwest::StatusCode::NOT_MODIFIED {
            http_cache::record_not_modified(pool, SOURCE, key, now).await?;
            return Ok(RunStats::default());
        }
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            let retry_at = fetch_runtime::policy::parse_retry_after(
                response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|value| value.to_str().ok()),
                now,
            );
            last_error = format!("GeoNames request failed: HTTP {status}");
            last_rate_limited = true;
            last_next_allowed = Some(retry_at.unwrap_or_else(|| now + chrono::Duration::hours(1)));
            if attempt + 1 >= MAX_ATTEMPTS {
                break;
            }
            if let Some(retry_at) = retry_at {
                let delay = (retry_at - now).to_std().unwrap_or(Duration::ZERO);
                if delay > MAX_RETRY_AFTER_SLEEP {
                    let message = format!(
                        "{last_error} (Retry-After {}s; the worker retries hourly)",
                        delay.as_secs()
                    );
                    record_error(
                        pool,
                        key,
                        now,
                        http_cache::ErrorStatus::RateLimited,
                        &message,
                        Some(retry_at),
                    )
                    .await;
                    bail!("{message}");
                }
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                } else {
                    let delay = retry_delay(endpoint, attempt);
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                    }
                }
            } else {
                let delay = retry_delay(endpoint, attempt);
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
            }
            continue;
        }
        if status.is_server_error() {
            let retry_at = fetch_runtime::policy::parse_retry_after(
                response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|value| value.to_str().ok()),
                now,
            );
            last_error = format!("GeoNames request failed: HTTP {status}");
            last_rate_limited = false;
            last_next_allowed =
                Some(retry_at.unwrap_or_else(|| now + chrono::Duration::seconds(300)));
            if attempt + 1 >= MAX_ATTEMPTS {
                break;
            }
            if let Some(retry_at) = retry_at {
                let delay = (retry_at - now).to_std().unwrap_or(Duration::ZERO);
                if delay > MAX_RETRY_AFTER_SLEEP {
                    let message = format!("{last_error} (Retry-After {}s)", delay.as_secs());
                    record_error(
                        pool,
                        key,
                        now,
                        http_cache::ErrorStatus::Error,
                        &message,
                        Some(retry_at),
                    )
                    .await;
                    bail!("{message}");
                }
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                } else {
                    let delay = retry_delay(endpoint, attempt);
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                    }
                }
            } else {
                let delay = retry_delay(endpoint, attempt);
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
            }
            continue;
        }
        if !status.is_success() {
            let message = format!("GeoNames request failed: HTTP {status}");
            record_error(
                pool,
                key,
                now,
                http_cache::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }

        let (etag, last_modified) = http_cache::response_validators(&response);
        if response
            .content_length()
            .is_some_and(|length| length > MAX_BODY_BYTES)
        {
            let message = format!("GeoNames response exceeds the {MAX_BODY_BYTES} byte limit");
            record_error(
                pool,
                key,
                now,
                http_cache::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }
        let body = match response.bytes().await {
            Ok(bytes) if bytes.len() as u64 <= MAX_BODY_BYTES => bytes.to_vec(),
            Ok(_) => {
                let message = format!("GeoNames response exceeds the {MAX_BODY_BYTES} byte limit");
                record_error(
                    pool,
                    key,
                    now,
                    http_cache::ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
                bail!("{message}");
            }
            Err(error) => {
                last_error = format!(
                    "GeoNames body read failed: {}",
                    http_cache::without_url_message(&anyhow::Error::new(error))
                );
                last_rate_limited = false;
                last_next_allowed = Some(now + chrono::Duration::seconds(300));
                if attempt + 1 >= MAX_ATTEMPTS {
                    break;
                }
                let delay = retry_delay(endpoint, attempt);
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                continue;
            }
        };
        let sha256 = http_cache::sha256_hex(&body);
        if previous_hash.as_deref() == Some(sha256.as_str()) {
            http_cache::record_success(
                pool,
                SOURCE,
                key,
                now,
                etag.as_deref(),
                last_modified.as_deref(),
                &sha256,
            )
            .await?;
            return Ok(RunStats::default());
        }

        let cities = match parse_cities_zip(&body, &in_scope) {
            Ok(cities) => cities,
            Err(error) => {
                let message = format!(
                    "GeoNames snapshot rejected: {}",
                    http_cache::without_url_message(&error)
                );
                record_error(
                    pool,
                    key,
                    now,
                    http_cache::ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
                bail!("{message}");
            }
        };
        if cities.len() < MIN_RESULTS {
            let message = format!(
                "GeoNames snapshot has {} cities, below the {MIN_RESULTS}-city minimum",
                cities.len()
            );
            record_error(
                pool,
                key,
                now,
                http_cache::ErrorStatus::Error,
                &message,
                Some(now + chrono::Duration::seconds(300)),
            )
            .await;
            bail!("{message}");
        }
        let stats = match run_geonames_with_cities(pool, &cities, now).await {
            Ok(stats) => stats,
            Err(error) => {
                let message = format!(
                    "GeoNames snapshot sync failed: {}",
                    http_cache::without_url_message(&error)
                );
                record_error(
                    pool,
                    key,
                    now,
                    http_cache::ErrorStatus::Error,
                    &message,
                    Some(now + chrono::Duration::seconds(300)),
                )
                .await;
                return Err(error);
            }
        };
        http_cache::record_success(
            pool,
            SOURCE,
            key,
            now,
            etag.as_deref(),
            last_modified.as_deref(),
            &sha256,
        )
        .await?;
        tracing::info!(
            seen = stats.seen,
            changed = stats.changed,
            "GeoNames cities snapshot upserted"
        );
        return Ok(stats);
    }

    let message = format!("GeoNames request failed after {MAX_ATTEMPTS} attempts: {last_error}");
    let status = if last_rate_limited {
        http_cache::ErrorStatus::RateLimited
    } else {
        http_cache::ErrorStatus::Error
    };
    let next = last_next_allowed.unwrap_or_else(|| {
        now + chrono::Duration::seconds(if last_rate_limited { 3600 } else { 300 })
    });
    record_error(pool, key, now, status, &message, Some(next)).await;
    bail!("{message}")
}

/// Upserts the parsed cities and their `PRIMARY`/`HIGH` external refs inside
/// one transaction, then soft-deletes GEONAMES cities absent from this
/// snapshot. Other sources and tables are untouched.
pub async fn run_geonames_with_cities(
    pool: &PgPool,
    cities: &[GeoNamesCity],
    fetched_at: DateTime<Utc>,
) -> Result<RunStats> {
    let mut tx = pool.begin().await?;
    for chunk in cities.chunks(BATCH_SIZE) {
        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO network_cities
                 (country_code, city_key, name, normalized_name, location,
                  population, timezone, source_key, external_id, fetched_at, active)
             ",
        );
        query.push_values(chunk, |mut row, city| {
            let country_code = city.country_code.trim().to_ascii_uppercase();
            let city_key = make_city_key(&country_code, &city.name, &city.external_id);
            row.push_bind(country_code)
                .push_bind(city_key)
                .push_bind(&city.name)
                .push("rf_unaccent(lower(")
                .push_bind_unseparated(&city.name)
                .push_unseparated("))")
                .push("ST_SetSRID(ST_MakePoint(")
                .push_bind_unseparated(city.longitude)
                .push_unseparated(", ")
                .push_bind_unseparated(city.latitude)
                .push_unseparated("), 4326)::geography")
                .push_bind(city.population)
                .push_bind(&city.timezone)
                .push_bind(SOURCE)
                .push_bind(&city.external_id)
                .push_bind(fetched_at)
                .push_bind(true);
        });
        query.push(
            " ON CONFLICT (source_key, external_id) DO UPDATE SET
                 country_code = EXCLUDED.country_code,
                 city_key = EXCLUDED.city_key,
                 name = EXCLUDED.name,
                 normalized_name = EXCLUDED.normalized_name,
                 location = EXCLUDED.location,
                 population = EXCLUDED.population,
                 timezone = EXCLUDED.timezone,
                 fetched_at = EXCLUDED.fetched_at,
                 active = true",
        );
        query.build().execute(&mut *tx).await?;
    }

    let external_ids: Vec<String> = cities.iter().map(|city| city.external_id.clone()).collect();
    sqlx::query(
        "INSERT INTO network_city_external_refs
             (source_key, ref_type, external_id, city_id, source_name,
              matched_by, confidence, fetched_at, active)
         SELECT $1, 'CITY', c.external_id, c.id, c.name,
                'PRIMARY', 'HIGH', $2, true
         FROM network_cities c
         WHERE c.source_key = $1 AND c.external_id = ANY($3)
         ON CONFLICT (source_key, ref_type, external_id) DO UPDATE SET
             city_id = EXCLUDED.city_id,
             source_name = EXCLUDED.source_name,
             matched_by = EXCLUDED.matched_by,
             confidence = EXCLUDED.confidence,
             fetched_at = EXCLUDED.fetched_at,
             active = true",
    )
    .bind(SOURCE)
    .bind(fetched_at)
    .bind(&external_ids)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE network_cities
         SET active = false
         WHERE source_key = $1 AND active AND fetched_at < $2",
    )
    .bind(SOURCE)
    .bind(fetched_at)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO source_freshness
             (source_key, last_success_at, last_attempt_at, last_error, stale)
         SELECT key, $2, $2, NULL, false FROM source_catalog WHERE key = $1
         ON CONFLICT (source_key) DO UPDATE SET
             last_success_at = EXCLUDED.last_success_at,
             last_attempt_at = EXCLUDED.last_attempt_at,
             last_error = NULL,
             stale = false",
    )
    .bind(SOURCE)
    .bind(fetched_at)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(RunStats {
        seen: cities.len() as i64,
        changed: cities.len() as i64,
        skipped: false,
    })
}

/// Worker entry point used by `WorkerSource::GeonamesCities`. The endpoint
/// comes from `source_catalog.bulk_source_url` when configured, otherwise the
/// official GeoNames zip URL.
pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>> {
    if !source_gate_open(pool).await? {
        tracing::info!(source = SOURCE, "source gate blocked");
        return Ok(Some(RunStats::default()));
    }
    if !policy.enabled {
        bail!("source GEONAMES is disabled");
    }
    if policy.license_status != "approved" {
        bail!(
            "source GEONAMES is not approved (licence status {})",
            policy.license_status
        );
    }
    let endpoint = policy
        .bulk_source_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_ENDPOINT);
    let client = build_client()?;
    run_geonames(pool, &client, endpoint).await.map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn scope() -> HashSet<String> {
        ["PL".to_string(), "DE".to_string()].into_iter().collect()
    }

    #[test]
    fn constants_match_the_wave6_contract() {
        assert_eq!(SOURCE, "GEONAMES");
        assert_eq!(WORKER, "geonames-cities-europe");
        assert_eq!(
            DEFAULT_ENDPOINT,
            "https://download.geonames.org/export/dump/cities15000.zip"
        );
        assert_eq!(USER_AGENT_VALUE, "rf-platform-geonames/0.1");
        assert_eq!(LICENSE, "CC BY 4.0");
        assert_eq!(ATTRIBUTION, "© GeoNames (https://www.geonames.org/)");
        assert_eq!(MIN_RESULTS, 500);
        assert_eq!(MAX_BODY_BYTES, 64 * 1024 * 1024);
        assert_eq!(REQUEST_KEY, "geonames:cities15000");
    }

    #[test]
    fn fixture_zip_parses_only_in_scope_valid_rows() {
        let bytes = include_bytes!("../../tests/fixtures/geonames/cities15000.zip");
        let cities = parse_cities_zip(bytes, &scope()).unwrap();
        assert_eq!(cities.len(), 2, "XX and bad coordinate rows are skipped");
        assert_eq!(
            cities[0],
            GeoNamesCity {
                external_id: "3093133".to_string(),
                name: "Łódź".to_string(),
                ascii_name: Some("Lodz".to_string()),
                country_code: "PL".to_string(),
                latitude: 51.7592,
                longitude: 19.4560,
                population: Some(670_642),
                timezone: Some("Europe/Warsaw".to_string()),
            }
        );
        assert_eq!(cities[1].external_id, "2950159");
        assert_eq!(cities[1].name, "Berlin");
        assert_eq!(cities[1].country_code, "DE");
        assert_eq!(cities[1].population, Some(3_426_354));
        let debug = format!("{cities:?}");
        assert!(!debug.contains("Lodz,Lodsch"), "alternatenames are ignored");
        assert!(!debug.contains("Outside City"));
        assert!(!debug.contains("Bad Coord"));
    }

    #[test]
    fn broken_zip_is_rejected() {
        let error = parse_cities_zip(b"not a zip", &scope()).expect_err("broken ZIP fails");
        assert!(
            format!("{error:#}").to_lowercase().contains("zip"),
            "unexpected error: {error:#}"
        );
    }

    #[test]
    fn normalization_and_city_key_are_deterministic_and_unique() {
        assert_eq!(normalize_city_name("  Łódź   Centrum  "), "łódź centrum");
        assert_eq!(normalize_city_name("ŁÓDŹ\t CENTRUM"), "łódź centrum");
        assert_eq!(
            make_city_key("PL", "Łódź", "123"),
            make_city_key(" pl ", "  łódź ", "123")
        );
        assert_eq!(make_city_key("PL", "Łódź", "123"), "pl:łódź-123");
        assert_ne!(
            make_city_key("PL", "Łódź", "123"),
            make_city_key("PL", "Łódź", "124")
        );
        assert_eq!(make_city_key("de", "Bad  Homburg", "7"), "de:bad-homburg-7");
    }

    #[test]
    fn invalid_coordinates_and_short_rows_are_skipped_while_small_parse_is_allowed() {
        let tsv = "1\tGood\tGood\t\t50.0\t20.0\tP\tPPL\tPL\t\t\t\t\t\t10\t\t\tEurope/Warsaw\t2026-12-01\n\
                   2\tBadLat\tBadLat\t\t91.0\t20.0\tP\tPPL\tPL\t\t\t\t\t\t10\t\t\tEurope/Warsaw\t2026-12-01\n\
                   3\tBadLon\tBadLon\t\t50.0\t-181.0\tP\tPPL\tPL\t\t\t\t\t\t10\t\t\tEurope/Warsaw\t2026-12-01\n\
                   4\t\tEmpty\t\t50.0\t20.0\tP\tPPL\tPL\t\t\t\t\t\t10\t\t\tEurope/Warsaw\t2026-12-01\n\
                   5\tBadCountry\tBadCountry\t\t50.0\t20.0\tP\tPPL\tPOL\t\t\t\t\t\t10\t\t\tEurope/Warsaw\t2026-12-01\n\
                   6\tShort\tShort\n";
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut cursor);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            writer.start_file("cities15000.txt", options).unwrap();
            writer.write_all(tsv.as_bytes()).unwrap();
            writer.finish().unwrap();
        }
        let bytes = cursor.into_inner();
        let cities = parse_cities_zip(&bytes, &scope()).unwrap();
        assert_eq!(cities.len(), 1);
        assert_eq!(cities[0].external_id, "1");
        assert_eq!(cities[0].name, "Good");
        assert!(cities.len() < MIN_RESULTS, "parser accepts small fixtures");
    }
}
