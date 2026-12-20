//! Shared OGC WFS 2.0 GeoJSON client for the maritime workers.
//!
//! The client is deliberately strict: a page must be JSON, must be a
//! `FeatureCollection`, must declare `numberMatched` for pagination, and must
//! declare EPSG:4326. A `200 text/html` homepage (the old `sipam.gov.pl`
//! alias), a WFS `resultType=hits` XML document, or a projected collection is
//! a hard failure, never an empty snapshot. Pagination uses the WFS 2.0
//! `count`/`startIndex` pair; a failed page aborts the whole layer.
//!
//! All requests use `Accept: application/json`, a caller-supplied
//! `User-Agent`, and a 60 s request timeout. Tests always point this client at
//! a loopback mock server.

use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use reqwest::header::{ACCEPT, RETRY_AFTER, USER_AGENT};
use serde::Deserialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::sources::http_cache;

/// WFS 2.0 page size used by the maritime workers.
pub const PAGE_SIZE: usize = 500;

/// One initial request plus two retries for transient failures.
pub const MAX_ATTEMPTS: u32 = 3;

const BACKOFF_BASE: Duration = Duration::from_secs(1);
const BACKOFF_MAX: Duration = Duration::from_secs(10);
/// A short `Retry-After` is slept and retried; a longer one fails the request
/// immediately so the worker-level one-hour retry is the outer safety.
const MAX_RETRY_AFTER_SLEEP: Duration = Duration::from_secs(5);

/// Upper bound on pages for one layer. SIPAM's largest layers are below 1,000
/// features, so 40 pages leaves a wide safety margin while still refusing a
/// pagination loop.
pub const MAX_PAGES: usize = 40;

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
pub const MAX_BODY_BYTES: u64 = 32 * 1024 * 1024;

/// One validated, fully paginated WFS layer snapshot.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct FeatureCollection {
    pub features: Vec<Feature>,
    #[serde(rename = "numberMatched")]
    pub number_matched: u64,
    #[serde(default, rename = "numberReturned")]
    pub number_returned: u64,
    /// SHA-256 of every response body in the paginated snapshot.
    #[serde(skip)]
    pub sha256: String,
    /// True when every page was 304 or returned a previously cached hash.
    #[serde(skip)]
    pub unchanged: bool,
    /// Per-page cache keys touched by this fetch.
    #[serde(skip)]
    pub request_keys: Vec<String>,
}

/// Per-run cache context for one WFS layer fetch.
pub struct WfsCache<'a> {
    pub pool: &'a PgPool,
    pub source_key: &'a str,
    pub key_prefix: &'a str,
    pub now: DateTime<Utc>,
    pub cap: &'a http_cache::RequestCap,
}

/// One GeoJSON feature. Unknown members (for example `geometry_name`) and
/// unknown property keys are ignored by serde.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Feature {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub geometry: Option<Value>,
    #[serde(default)]
    pub properties: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
struct WireCollection {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    features: Vec<Feature>,
    #[serde(default, rename = "numberMatched")]
    number_matched: Option<u64>,
    #[serde(default, rename = "numberReturned")]
    number_returned: Option<u64>,
    #[serde(default)]
    crs: Option<Value>,
}

struct FetchedPage {
    collection: FeatureCollection,
    body: Vec<u8>,
}

/// Builds one WFS 2.0 `GetFeature` URL for a layer.
pub fn layer_url(endpoint: &str, type_name: &str, start_index: usize) -> Result<String> {
    let mut url = reqwest::Url::parse(endpoint)
        .with_context(|| format!("invalid WFS endpoint {endpoint:?}"))?;
    url.query_pairs_mut()
        .append_pair("service", "WFS")
        .append_pair("version", "2.0.0")
        .append_pair("request", "GetFeature")
        .append_pair("typeName", type_name)
        .append_pair("outputFormat", "application/json")
        .append_pair("srsName", "EPSG:4326")
        .append_pair("count", &PAGE_SIZE.to_string())
        .append_pair("startIndex", &start_index.to_string());
    Ok(url.into())
}

/// Builds the HTTP client used by the maritime WFS workers.
pub fn client(user_agent: &str) -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .user_agent(user_agent)
        .gzip(true)
        .http1_only()
        .build()
        .context("could not build the WFS HTTP client")
}

/// Parses and validates one WFS page.
pub fn parse_page(body: &[u8]) -> Result<FeatureCollection> {
    if body
        .iter()
        .find(|byte| !byte.is_ascii_whitespace())
        .is_some_and(|byte| *byte == b'<')
    {
        bail!(
            "WFS response is not a GeoJSON FeatureCollection (HTML/XML response; \
             check the host and outputFormat)"
        );
    }

    let wire: WireCollection = serde_json::from_slice(body)
        .context("WFS response is not a GeoJSON FeatureCollection (invalid JSON; HTML alias?)")?;
    if wire.kind != "FeatureCollection" {
        bail!(
            "WFS response type {:?} is not a GeoJSON FeatureCollection",
            wire.kind
        );
    }
    validate_crs(wire.crs.as_ref())?;
    let number_matched = wire
        .number_matched
        .ok_or_else(|| anyhow!("WFS FeatureCollection is missing numberMatched"))?;
    let number_returned = wire.number_returned.unwrap_or(wire.features.len() as u64);
    if number_returned > wire.features.len() as u64 {
        bail!(
            "WFS page declares numberReturned={number_returned} but contains {} features",
            wire.features.len()
        );
    }

    Ok(FeatureCollection {
        features: wire.features,
        number_matched,
        number_returned,
        sha256: hex::encode(Sha256::digest(body)),
        unchanged: false,
        request_keys: Vec::new(),
    })
}

/// Fetches every page of one WFS layer.
///
/// `url` is the first page URL (normally built by [`layer_url`]). All other
/// query parameters are preserved while `startIndex` advances. A page that
/// fails, changes `numberMatched`, or stalls before `numberMatched` aborts the
/// whole layer, so the caller never receives a partial snapshot. Cache success
/// writes are deferred until every page of the layer succeeded.
pub async fn fetch_features(
    client: &reqwest::Client,
    url: &str,
    user_agent: &str,
    cache: Option<&WfsCache<'_>>,
) -> Result<FeatureCollection> {
    let (collection, pending) = fetch_features_deferred(client, url, user_agent, cache).await?;
    if let Some(cache) = cache {
        pending.commit(cache).await?;
    }
    Ok(collection)
}

/// Fetches every page without writing cache success/not-modified rows, so a
/// caller can commit those writes only after its domain upsert succeeds.
pub async fn fetch_features_deferred(
    client: &reqwest::Client,
    url: &str,
    user_agent: &str,
    cache: Option<&WfsCache<'_>>,
) -> Result<(FeatureCollection, PendingWrites)> {
    fetch_features_cached(client, url, user_agent, cache).await
}

async fn fetch_features_cached(
    client: &reqwest::Client,
    url: &str,
    user_agent: &str,
    cache: Option<&WfsCache<'_>>,
) -> Result<(FeatureCollection, PendingWrites)> {
    let Some(cache) = cache else {
        let (collection, _) = fetch_features_unconditional(client, url, user_agent, None).await?;
        return Ok((collection, PendingWrites { writes: Vec::new() }));
    };
    let known_starts = previous_page_starts(cache).await?;
    let first_start = url_start_index(url);
    let mut start_index = first_start;
    let mut next_url = url.to_string();
    let mut features: Vec<Feature> = Vec::new();
    let mut number_matched: Option<u64> = None;
    let mut hasher = Sha256::new();
    let mut unchanged = true;
    let mut request_keys = Vec::new();
    let mut pending: Vec<PendingWrite> = Vec::new();

    for page_index in 0..MAX_PAGES {
        let key = http_cache::redacted_key(cache.key_prefix, &["page", &start_index.to_string()]);
        request_keys.push(key.clone());
        let fetched =
            match fetch_page(client, &next_url, user_agent, Some(cache), &key, false).await {
                Ok(fetched) => fetched,
                Err(error) if http_cache::is_request_cap_exceeded(&error).is_some() => {
                    return Err(error);
                }
                Err(error) => {
                    return Err(error.context(format!(
                        "WFS page {page_index} at startIndex {start_index} failed"
                    )));
                }
            };
        let page = match fetched {
            PageOutcome::Backoff => {
                bail!("WFS page {page_index} at startIndex {start_index} is in cache backoff")
            }
            PageOutcome::NotModified { previous_sha256 } => {
                if page_index == 0 {
                    let Some(previous_sha256) = previous_sha256 else {
                        bail!(
                            "WFS 304 response has no cached content hash at startIndex \
                             {start_index}; refusing to treat an unverified page as unchanged"
                        );
                    };
                    let remaining: Vec<usize> = known_starts
                        .iter()
                        .copied()
                        .filter(|start| *start > start_index)
                        .collect();
                    if remaining.is_empty() {
                        pending.push(PendingWrite::NotModified { key: key.clone() });
                        return Ok((
                            FeatureCollection {
                                features: Vec::new(),
                                number_matched: 0,
                                number_returned: 0,
                                sha256: previous_sha256,
                                unchanged: true,
                                request_keys,
                            },
                            PendingWrites { writes: pending },
                        ));
                    }
                    pending.push(PendingWrite::NotModified { key: key.clone() });
                    let mut changed = false;
                    for start in remaining {
                        let probe_key = http_cache::redacted_key(
                            cache.key_prefix,
                            &["page", &start.to_string()],
                        );
                        request_keys.push(probe_key.clone());
                        let probe_url = with_start_index(url, start)?;
                        match fetch_page(
                            client,
                            &probe_url,
                            user_agent,
                            Some(cache),
                            &probe_key,
                            false,
                        )
                        .await?
                        {
                            PageOutcome::NotModified { previous_sha256 } => {
                                if previous_sha256.is_none() {
                                    bail!(
                                        "WFS 304 response has no cached content hash at \
                                         startIndex {start}; refusing to treat an unverified \
                                         page as unchanged"
                                    );
                                }
                                pending.push(PendingWrite::NotModified { key: probe_key });
                            }
                            PageOutcome::Fetched { .. } => {
                                changed = true;
                                break;
                            }
                            PageOutcome::Backoff => {
                                bail!("WFS page at startIndex {start} is in cache backoff")
                            }
                        }
                    }
                    if !changed {
                        return Ok((
                            FeatureCollection {
                                features: Vec::new(),
                                number_matched: 0,
                                number_returned: 0,
                                sha256: previous_sha256,
                                unchanged: true,
                                request_keys,
                            },
                            PendingWrites { writes: pending },
                        ));
                    }
                    return fetch_features_unconditional(client, url, user_agent, Some(cache))
                        .await;
                }
                return fetch_features_unconditional(client, url, user_agent, Some(cache)).await;
            }
            PageOutcome::Fetched {
                page,
                previous_sha256,
                etag,
                last_modified,
                sha256,
            } => {
                if previous_sha256.as_deref() != Some(sha256.as_str()) {
                    unchanged = false;
                }
                pending.push(PendingWrite::Success {
                    key: key.clone(),
                    etag,
                    last_modified,
                    sha256,
                });
                page
            }
        };
        let page_matched = page.collection.number_matched;
        match number_matched {
            Some(matched) if matched != page_matched => {
                let message = format!(
                    "WFS numberMatched changed during pagination ({matched} -> {page_matched})"
                );
                record_validation_error(cache, &key, &message).await;
                bail!("{message}");
            }
            None => number_matched = Some(page_matched),
            _ => {}
        }

        let returned = page.collection.features.len();
        hasher.update(&page.body);
        features.extend(page.collection.features);

        if features.len() as u64 >= page_matched {
            break;
        }
        if returned == 0 {
            let message = format!(
                "WFS pagination returned no features before numberMatched ({page_matched})"
            );
            record_validation_error(cache, &key, &message).await;
            bail!("{message}");
        }
        start_index = start_index.saturating_add(returned);
        next_url = match with_start_index(url, start_index) {
            Ok(next) => next,
            Err(error) => {
                record_validation_error(cache, &key, &error.to_string()).await;
                return Err(error);
            }
        };
        if page_index + 1 == MAX_PAGES {
            let message = format!("WFS pagination exceeded {MAX_PAGES} pages");
            record_validation_error(cache, &key, &message).await;
            bail!("{message}");
        }
    }

    Ok((
        FeatureCollection {
            number_matched: number_matched.unwrap_or(features.len() as u64),
            number_returned: features.len() as u64,
            features,
            sha256: hex::encode(hasher.finalize()),
            unchanged,
            request_keys,
        },
        PendingWrites { writes: pending },
    ))
}

async fn fetch_features_unconditional(
    client: &reqwest::Client,
    url: &str,
    user_agent: &str,
    cache: Option<&WfsCache<'_>>,
) -> Result<(FeatureCollection, PendingWrites)> {
    let first_start = url_start_index(url);
    let mut start_index = first_start;
    let mut next_url = url.to_string();
    let mut features: Vec<Feature> = Vec::new();
    let mut number_matched: Option<u64> = None;
    let mut hasher = Sha256::new();
    let mut unchanged = true;
    let mut request_keys = Vec::new();
    let mut pending: Vec<PendingWrite> = Vec::new();

    for page_index in 0..MAX_PAGES {
        let key = cache.map(|cache| {
            http_cache::redacted_key(cache.key_prefix, &["page", &start_index.to_string()])
        });
        if let Some(key) = key.as_deref() {
            request_keys.push(key.to_string());
        }
        let fetched = match fetch_page(
            client,
            &next_url,
            user_agent,
            cache,
            key.as_deref().unwrap_or(""),
            true,
        )
        .await
        {
            Ok(fetched) => fetched,
            Err(error) if http_cache::is_request_cap_exceeded(&error).is_some() => {
                return Err(error);
            }
            Err(error) => {
                return Err(error.context(format!(
                    "WFS page {page_index} at startIndex {start_index} failed"
                )));
            }
        };
        let page = match fetched {
            PageOutcome::Fetched {
                page,
                previous_sha256,
                etag,
                last_modified,
                sha256,
            } => {
                if previous_sha256.as_deref() != Some(sha256.as_str()) {
                    unchanged = false;
                }
                if let (Some(key), Some(_)) = (key.clone(), cache) {
                    pending.push(PendingWrite::Success {
                        key,
                        etag,
                        last_modified,
                        sha256,
                    });
                }
                page
            }
            PageOutcome::NotModified { .. } | PageOutcome::Backoff => {
                bail!("WFS unconditional fetch did not return page data")
            }
        };
        let page_matched = page.collection.number_matched;
        match number_matched {
            Some(matched) if matched != page_matched => {
                if let (Some(cache), Some(key)) = (cache, key.as_deref()) {
                    record_validation_error(
                        cache,
                        key,
                        &format!(
                            "WFS numberMatched changed during pagination ({matched} -> {page_matched})"
                        ),
                    )
                    .await;
                }
                bail!("WFS numberMatched changed during pagination ({matched} -> {page_matched})");
            }
            None => number_matched = Some(page_matched),
            _ => {}
        }
        let returned = page.collection.features.len();
        hasher.update(&page.body);
        features.extend(page.collection.features);
        if features.len() as u64 >= page_matched {
            break;
        }
        if returned == 0 {
            let message = format!(
                "WFS pagination returned no features before numberMatched ({page_matched})"
            );
            if let (Some(cache), Some(key)) = (cache, key.as_deref()) {
                record_validation_error(cache, key, &message).await;
            }
            bail!("{message}");
        }
        start_index = start_index.saturating_add(returned);
        next_url = match with_start_index(url, start_index) {
            Ok(next) => next,
            Err(error) => {
                if let (Some(cache), Some(key)) = (cache, key.as_deref()) {
                    record_validation_error(cache, key, &error.to_string()).await;
                }
                return Err(error);
            }
        };
        if page_index + 1 == MAX_PAGES {
            let message = format!("WFS pagination exceeded {MAX_PAGES} pages");
            if let (Some(cache), Some(key)) = (cache, key.as_deref()) {
                record_validation_error(cache, key, &message).await;
            }
            bail!("{message}");
        }
    }

    Ok((
        FeatureCollection {
            number_matched: number_matched.unwrap_or(features.len() as u64),
            number_returned: features.len() as u64,
            features,
            sha256: hex::encode(hasher.finalize()),
            unchanged,
            request_keys,
        },
        PendingWrites { writes: pending },
    ))
}

/// Deferred WFS page cache writes. Commit only after the layer snapshot is
/// committed to its domain tables.
pub struct PendingWrites {
    writes: Vec<PendingWrite>,
}

impl PendingWrites {
    pub async fn commit(self, cache: &WfsCache<'_>) -> Result<()> {
        apply_pending_writes(cache, self.writes).await
    }
}

enum PendingWrite {
    Success {
        key: String,
        etag: Option<String>,
        last_modified: Option<String>,
        sha256: String,
    },
    NotModified {
        key: String,
    },
}

async fn apply_pending_writes(cache: &WfsCache<'_>, pending: Vec<PendingWrite>) -> Result<()> {
    for write in pending {
        match write {
            PendingWrite::Success {
                key,
                etag,
                last_modified,
                sha256,
            } => {
                http_cache::record_success(
                    cache.pool,
                    cache.source_key,
                    &key,
                    cache.now,
                    etag.as_deref(),
                    last_modified.as_deref(),
                    &sha256,
                )
                .await?;
            }
            PendingWrite::NotModified { key } => {
                http_cache::record_not_modified(cache.pool, cache.source_key, &key, cache.now)
                    .await?;
            }
        }
    }
    Ok(())
}

async fn record_validation_error(cache: &WfsCache<'_>, key: &str, message: &str) {
    http_cache::log_record_error(
        cache.pool,
        cache.source_key,
        key,
        cache.now,
        http_cache::ErrorStatus::Error,
        message,
        Some(cache.now + chrono::Duration::seconds(300)),
    )
    .await;
}

async fn previous_page_starts(cache: &WfsCache<'_>) -> Result<Vec<usize>> {
    let prefix = format!("{}:page:", cache.key_prefix);
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT request_key FROM fetch_cache
         WHERE source_key = $1 AND left(request_key, length($2)) = $2",
    )
    .bind(cache.source_key)
    .bind(&prefix)
    .fetch_all(cache.pool)
    .await?;
    let mut starts: Vec<usize> = keys
        .iter()
        .filter_map(|key| key.strip_prefix(&prefix)?.parse::<usize>().ok())
        .collect();
    starts.sort_unstable();
    starts.dedup();
    Ok(starts)
}

enum PageOutcome {
    Backoff,
    NotModified {
        previous_sha256: Option<String>,
    },
    Fetched {
        page: FetchedPage,
        previous_sha256: Option<String>,
        etag: Option<String>,
        last_modified: Option<String>,
        sha256: String,
    },
}

enum FetchFailure {
    Retryable {
        message: String,
        retry_after: Option<Duration>,
        rate_limited: bool,
    },
    Fatal(String),
}

enum PageResponse {
    NotModified,
    Fetched {
        collection: FeatureCollection,
        body: Vec<u8>,
        etag: Option<String>,
        last_modified: Option<String>,
    },
}

async fn fetch_page(
    client: &reqwest::Client,
    url: &str,
    user_agent: &str,
    cache: Option<&WfsCache<'_>>,
    request_key: &str,
    unconditional: bool,
) -> Result<PageOutcome> {
    let mut conditional = fetch_runtime::ConditionalHeaders {
        etag: None,
        last_modified: None,
    };
    let mut previous_sha256 = None;
    if let Some(cache) = cache
        && !request_key.is_empty()
    {
        if !unconditional
            && http_cache::cache_backoff_active(
                cache.pool,
                cache.source_key,
                request_key,
                cache.now,
            )
            .await?
        {
            return Ok(PageOutcome::Backoff);
        }
        if !unconditional {
            conditional =
                http_cache::conditional_headers(cache.pool, cache.source_key, request_key).await?;
        }
        previous_sha256 =
            http_cache::cached_content_sha256(cache.pool, cache.source_key, request_key).await?;
    }

    let mut last_error = String::new();
    let mut last_retry_after: Option<Duration> = None;
    let mut last_rate_limited = false;

    for attempt in 0..MAX_ATTEMPTS {
        if let Some(cache) = cache
            && !request_key.is_empty()
        {
            http_cache::acquire_request_slot(
                cache.cap,
                cache.pool,
                cache.source_key,
                request_key,
                cache.now,
            )
            .await?;
        }
        match fetch_page_once(client, url, user_agent, &conditional).await {
            Ok(PageResponse::NotModified) => {
                return Ok(PageOutcome::NotModified { previous_sha256 });
            }
            Ok(PageResponse::Fetched {
                collection,
                body,
                etag,
                last_modified,
            }) => {
                let sha256 = http_cache::sha256_hex(&body);
                return Ok(PageOutcome::Fetched {
                    page: FetchedPage { collection, body },
                    previous_sha256,
                    etag,
                    last_modified,
                    sha256,
                });
            }
            Err(FetchFailure::Fatal(message)) => {
                if let Some(cache) = cache
                    && !request_key.is_empty()
                {
                    http_cache::log_record_error(
                        cache.pool,
                        cache.source_key,
                        request_key,
                        cache.now,
                        http_cache::ErrorStatus::Error,
                        &message,
                        Some(cache.now + chrono::Duration::seconds(300)),
                    )
                    .await;
                }
                return Err(anyhow!("{message}"));
            }
            Err(FetchFailure::Retryable {
                message,
                retry_after,
                rate_limited,
            }) => {
                last_error = message;
                last_retry_after = retry_after;
                last_rate_limited = rate_limited;
                if attempt + 1 >= MAX_ATTEMPTS {
                    break;
                }
                let delay = if let Some(retry_after) = retry_after {
                    if retry_after > MAX_RETRY_AFTER_SLEEP {
                        let next = cache.map(|cache| {
                            cache.now
                                + chrono::Duration::from_std(retry_after)
                                    .unwrap_or_else(|_| chrono::Duration::seconds(60))
                        });
                        if let Some(cache) = cache
                            && !request_key.is_empty()
                        {
                            http_cache::log_record_error(
                                cache.pool,
                                cache.source_key,
                                request_key,
                                cache.now,
                                if rate_limited {
                                    http_cache::ErrorStatus::RateLimited
                                } else {
                                    http_cache::ErrorStatus::Error
                                },
                                &last_error,
                                next,
                            )
                            .await;
                        }
                        return Err(anyhow!(
                            "{last_error} (retry after {}s; worker retries hourly)",
                            retry_after.as_secs()
                        ));
                    }
                    retry_after
                } else {
                    retry_delay(url, attempt)
                };
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
            }
        }
    }

    let message = format!("WFS request failed after {MAX_ATTEMPTS} attempts: {last_error}");
    if let Some(cache) = cache
        && !request_key.is_empty()
    {
        let next = cache.now
            + last_retry_after
                .and_then(|delay| chrono::Duration::from_std(delay).ok())
                .unwrap_or_else(|| {
                    if last_rate_limited {
                        chrono::Duration::seconds(60)
                    } else {
                        chrono::Duration::seconds(300)
                    }
                });
        http_cache::log_record_error(
            cache.pool,
            cache.source_key,
            request_key,
            cache.now,
            if last_rate_limited {
                http_cache::ErrorStatus::RateLimited
            } else {
                http_cache::ErrorStatus::Error
            },
            &message,
            Some(next),
        )
        .await;
    }
    Err(anyhow!("{message}"))
}

async fn fetch_page_once(
    client: &reqwest::Client,
    url: &str,
    user_agent: &str,
    conditional: &fetch_runtime::ConditionalHeaders,
) -> std::result::Result<PageResponse, FetchFailure> {
    let request = http_cache::apply_conditionals(
        client
            .get(url)
            .header(ACCEPT, "application/json")
            .header(USER_AGENT, user_agent),
        conditional,
    );
    let response = request
        .send()
        .await
        .map_err(|error| FetchFailure::Retryable {
            message: format!(
                "WFS request failed: {}",
                http_cache::without_url_message(&anyhow::Error::new(error))
            ),
            retry_after: None,
            rate_limited: false,
        })?;

    let status = response.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(PageResponse::NotModified);
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| fetch_runtime::policy::parse_retry_after(Some(value), Utc::now()))
            .and_then(|at| (at - Utc::now()).to_std().ok());
        return Err(FetchFailure::Retryable {
            message: format!("WFS rate limited: HTTP {status}"),
            retry_after,
            rate_limited: true,
        });
    }
    if status.is_server_error() {
        return Err(FetchFailure::Retryable {
            message: format!("WFS request failed: HTTP {status}"),
            retry_after: None,
            rate_limited: false,
        });
    }
    if !status.is_success() {
        return Err(FetchFailure::Fatal(format!(
            "WFS request failed: HTTP {status}"
        )));
    }
    let (etag, last_modified) = http_cache::response_validators(&response);
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        return Err(FetchFailure::Fatal(
            "WFS response exceeds the 32 MiB page limit".to_string(),
        ));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|error| FetchFailure::Retryable {
            message: format!(
                "WFS body read failed: {}",
                http_cache::without_url_message(&anyhow::Error::new(error))
            ),
            retry_after: None,
            rate_limited: false,
        })?;
    if bytes.len() as u64 > MAX_BODY_BYTES {
        return Err(FetchFailure::Fatal(
            "WFS response exceeds the 32 MiB page limit".to_string(),
        ));
    }
    let body = bytes.to_vec();
    let collection = parse_page(&body).map_err(|error| FetchFailure::Fatal(error.to_string()))?;
    Ok(PageResponse::Fetched {
        collection,
        body,
        etag,
        last_modified,
    })
}

fn retry_delay(url: &str, attempt: u32) -> Duration {
    if is_loopback_endpoint(url) {
        return Duration::ZERO;
    }
    let delay = fetch_runtime::policy::backoff_delay(
        attempt,
        chrono::Duration::from_std(BACKOFF_BASE).unwrap_or_default(),
        chrono::Duration::from_std(BACKOFF_MAX).unwrap_or_default(),
    );
    delay.to_std().unwrap_or(BACKOFF_MAX)
}

fn is_loopback_endpoint(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
    else {
        return false;
    };
    rest.starts_with("127.0.0.1:") || rest.starts_with("localhost:") || rest.starts_with("[::1]:")
}

fn url_start_index(url: &str) -> usize {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|url| {
            url.query_pairs()
                .find(|(key, _)| key == "startIndex")
                .and_then(|(_, value)| value.parse().ok())
        })
        .unwrap_or(0)
}

fn with_start_index(url: &str, start_index: usize) -> Result<String> {
    let mut parsed =
        reqwest::Url::parse(url).with_context(|| format!("invalid WFS page URL {url:?}"))?;
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    {
        let mut query = parsed.query_pairs_mut();
        query.clear();
        let mut replaced = false;
        for (key, value) in pairs {
            if key == "startIndex" {
                query.append_pair(&key, &start_index.to_string());
                replaced = true;
            } else {
                query.append_pair(&key, &value);
            }
        }
        if !replaced {
            query.append_pair("startIndex", &start_index.to_string());
        }
    }
    Ok(parsed.into())
}

fn validate_crs(crs: Option<&Value>) -> Result<()> {
    let Some(crs) = crs else {
        bail!("WFS FeatureCollection has no crs; request srsName=EPSG:4326");
    };
    let Some(name) = crs_name(crs) else {
        bail!("WFS FeatureCollection crs has no name");
    };
    if epsg_code(name) != Some(4326) {
        bail!("WFS CRS {name:?} is not EPSG:4326");
    }
    Ok(())
}

fn crs_name(crs: &Value) -> Option<&str> {
    match crs {
        Value::String(name) => Some(name),
        Value::Object(object) => object
            .get("properties")
            .and_then(|properties| properties.get("name"))
            .and_then(Value::as_str)
            .or_else(|| object.get("name").and_then(Value::as_str)),
        _ => None,
    }
}

fn epsg_code(name: &str) -> Option<u32> {
    let upper = name.trim().to_ascii_uppercase();
    if !upper.contains("EPSG") {
        return None;
    }
    upper
        .rsplit([':', '/'])
        .next()
        .and_then(|code| code.trim().parse().ok())
}
