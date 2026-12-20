//! HTTP client with retries, text decoding, conditional requests and budgets.
//!
//! Requests are retried with exponential backoff (1s, 2s, 4s) for 429/5xx,
//! transport failures and truncated bodies, and every request carries the
//! configured user agent. Response bodies are streamed and bounded by the
//! configured download limit.
//!
//! When the ingestor has a database pool, each cached request reserves source
//! budget before every attempt, sends validators from `fetch_cache`, and
//! records `record_not_modified`/`record_error`/`record_success`. Only cache
//! metadata is persisted there: bodies stay in memory at most for the current
//! process and raw bytes are archived only in S3.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use chrono::{DateTime, Utc};
use fetch_runtime::{
    ConditionalHeaders, ErrorStatus, conditional_headers, record_error, record_not_modified,
    record_success,
};
use reqwest::StatusCode;
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, RETRY_AFTER};
use sqlx::PgPool;

use crate::archive::sha256_hex;
use crate::config::Config;

/// Maximum in-run retry delay. Longer `Retry-After` gates are recorded and the
/// request fails immediately instead of blocking the whole run.
const MAX_RETRY_SLEEP: Duration = Duration::from_secs(5);

/// Explicit per-request minimum interval for legacy sources whose catalog
/// `refresh_interval_secs` is NULL. The database default (60 s via
/// `fetch_runtime::reserve_budget`'s `COALESCE(refresh_interval_secs, 60)`)
/// would otherwise block the snapshot download immediately after discovery in
/// the same run. Retry/error gates in `next_allowed_at` are still honored.
const NULL_CATALOG_MIN_INTERVAL_SECS: i32 = 0;

use crate::error::{IngestError, Result};

/// Shared cache owner for the UKE BIP page (Airport and Registry use it).
///
/// `source_catalog` has no separate `UKE_BIP` row, so the shared BIP page cache,
/// budget and freshness are intentionally attributed to its first consumer,
/// `AIRPORT`. Registry therefore reuses the same `fetch_cache` row rather than
/// duplicating budget/freshness writes under a synthetic key.
pub const BIP_SHARED_SOURCE_KEY: &str = "AIRPORT";
/// Stable dataset alias for the shared UKE BIP page.
pub const UKE_BIP_DATASET_KEY: &str = "UKE_BIP";

/// Stable redacted request key for a dane.gov.pl resources page.
pub fn dane_request_key(dataset_id: &str, page: u32) -> String {
    format!("dane:{dataset_id}:resources:page:{page}")
}

/// Stable redacted request key for a UKE BIP page.
pub fn bip_request_key(dataset_key: &str, page: u32) -> String {
    format!("bip:{dataset_key}:page:{page}")
}

/// Stable redacted request key for a PLK page key (for example `index` or
/// `year:2026`).
pub fn plk_request_key(page_key: &str) -> String {
    format!("plk:{page_key}")
}

/// Stable redacted request key for a snapshot download.
///
/// The raw URL, query string and any embedded credentials are never stored in
/// the cache key; only a deterministic short hash identifies the resource.
pub fn download_request_key(source_type: &str, dataset_id: &str, resource_url: &str) -> String {
    format!(
        "uke:{source_type}:{dataset_id}:resource:{}",
        stable_short_hash(resource_url)
    )
}

/// Deterministic short SHA-256 prefix used in redacted cache keys.
pub fn stable_short_hash(value: &str) -> String {
    sha256_hex(value.as_bytes())[..16].to_string()
}

/// Cache metadata returned with a successful HTTP body.
///
/// The body itself is never passed to `fetch_cache`; only these fields are.
#[derive(Debug, Clone)]
pub struct CacheMeta {
    source_key: String,
    request_key: String,
    etag: Option<String>,
    last_modified: Option<String>,
    content_sha256: String,
}

impl CacheMeta {
    /// Redacted cache request key (never contains a raw URL or secret).
    pub fn request_key(&self) -> &str {
        &self.request_key
    }

    /// Outcome of a cached GET.
    pub fn outcome(&self, bytes: Bytes) -> CachedBytes {
        CachedBytes::Modified {
            bytes,
            meta: Some(self.clone()),
        }
    }
}

/// Result of a cache-aware HTTP GET.
#[derive(Debug)]
pub enum CachedBytes {
    /// A fresh response body was downloaded.
    Modified {
        bytes: Bytes,
        meta: Option<CacheMeta>,
    },
    /// The server returned 304; `cached_body` is only an in-process copy from
    /// an earlier request in this process (never read from `fetch_cache`).
    NotModified { cached_body: Option<Bytes> },
}

/// HTTP client shared by the discovery clients.
#[derive(Debug, Clone)]
pub struct HttpClient {
    client: reqwest::Client,
    max_retries: u32,
    max_download_bytes: u64,
    pool: Option<PgPool>,
    memory: Arc<Mutex<HashMap<(String, String), Bytes>>>,
}

impl HttpClient {
    /// Build a client from the ingestor configuration.
    pub fn new(config: &Config) -> Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent(&config.user_agent)
            .timeout(config.http_timeout)
            .build()
            .map_err(|error| IngestError::Http(format!("failed to build HTTP client: {error}")))?;

        Ok(Self {
            client,
            max_retries: config.max_retries,
            max_download_bytes: config.max_download_bytes,
            pool: None,
            memory: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    /// Attach the database pool used for `fetch_cache` and budgets.
    pub fn with_pool(mut self, pool: PgPool) -> Self {
        self.pool = Some(pool);
        self
    }

    /// Cache-aware GET used by discovery and snapshot downloads.
    ///
    /// When a pool is attached, source budget is reserved before every attempt
    /// (including retries), conditional headers are read from `fetch_cache`,
    /// and failures/304 outcomes are recorded there. Successful 200 bodies
    /// return metadata; callers commit `record_success` after parsing or
    /// processing succeeds so a later parse error records `ERROR` instead.
    pub async fn get_cached_bytes(
        &self,
        source_key: &str,
        request_key: &str,
        url: &str,
        conditional: bool,
    ) -> Result<CachedBytes> {
        self.get_cached_bytes_inner(source_key, request_key, url, conditional, false)
            .await
    }

    /// Cache-aware GET that ignores the stored content hash and always
    /// returns a fresh 200 body for explicit `--force` re-ingestion.
    pub async fn get_cached_bytes_force(
        &self,
        source_key: &str,
        request_key: &str,
        url: &str,
        conditional: bool,
    ) -> Result<CachedBytes> {
        self.get_cached_bytes_inner(source_key, request_key, url, conditional, true)
            .await
    }

    async fn get_cached_bytes_inner(
        &self,
        source_key: &str,
        request_key: &str,
        url: &str,
        conditional: bool,
        bypass_content_hash: bool,
    ) -> Result<CachedBytes> {
        let headers = match (&self.pool, conditional) {
            (Some(pool), true) => conditional_headers(pool, source_key, request_key)
                .await
                .map_err(cache_error)?,
            _ => ConditionalHeaders {
                etag: None,
                last_modified: None,
            },
        };
        self.fetch(
            url,
            Some((source_key, request_key)),
            headers,
            bypass_content_hash,
        )
        .await
    }

    async fn cached_content_sha256(
        &self,
        source_key: &str,
        request_key: &str,
    ) -> Result<Option<String>> {
        let Some(pool) = &self.pool else {
            return Ok(None);
        };
        sqlx::query_scalar::<_, String>(
            "SELECT content_sha256 FROM fetch_cache \
             WHERE source_key = $1 AND request_key = $2 \
               AND content_sha256 IS NOT NULL \
               AND status IN ('OK', 'NOT_MODIFIED')",
        )
        .bind(source_key)
        .bind(request_key)
        .fetch_optional(pool)
        .await
        .map_err(|error| IngestError::Cache(format!("fetch cache hash lookup failed: {error}")))
    }

    async fn fetch(
        &self,
        url: &str,
        cache_key: Option<(&str, &str)>,
        conditional_headers: ConditionalHeaders,
        bypass_content_hash: bool,
    ) -> Result<CachedBytes> {
        let display_url = redacted_url(url);
        let sent_conditionals =
            conditional_headers.etag.is_some() || conditional_headers.last_modified.is_some();
        let mut attempt = 0u32;
        'attempt: loop {
            if let Some((source_key, _)) = cache_key {
                self.reserve_budget(source_key).await?;
            }

            let mut request = self.client.get(url);
            if let Some(etag) = conditional_headers.etag.as_deref() {
                request = request.header(IF_NONE_MATCH, etag);
            }
            if let Some(last_modified) = conditional_headers.last_modified.as_deref() {
                request = request.header(IF_MODIFIED_SINCE, last_modified);
            }

            let response = match request.send().await {
                Ok(response) => response,
                Err(error) => {
                    let detail = error.without_url();
                    let message = format!("request to {display_url} failed: {detail}");
                    if attempt < self.max_retries {
                        let delay = backoff(attempt);
                        tracing::warn!(
                            attempt,
                            retry_in_secs = delay.as_secs(),
                            "HTTP request failed; retrying"
                        );
                        tokio::time::sleep(delay).await;
                        attempt += 1;
                        continue;
                    }
                    self.record_final_cache_error(
                        cache_key,
                        ErrorStatus::Error,
                        "HTTP transport error",
                        Some(Utc::now() + chrono::Duration::seconds(60)),
                    )
                    .await?;
                    return Err(IngestError::Http(message));
                }
            };

            let status = response.status();
            if status == StatusCode::NOT_MODIFIED {
                if !sent_conditionals {
                    self.record_final_cache_error(
                        cache_key,
                        ErrorStatus::Error,
                        "unexpected HTTP 304 to unconditional request",
                        Some(Utc::now() + chrono::Duration::seconds(300)),
                    )
                    .await?;
                    return Err(IngestError::Http(format!(
                        "request to {display_url} returned unexpected HTTP 304"
                    )));
                }
                if let (Some(pool), Some((source_key, request_key))) = (&self.pool, cache_key) {
                    record_not_modified(pool, source_key, request_key, Utc::now())
                        .await
                        .map_err(cache_error)?;
                }
                let cached_body = cache_key.and_then(|(source_key, request_key)| {
                    self.memory
                        .lock()
                        .expect("HTTP cache lock")
                        .get(&(source_key.to_string(), request_key.to_string()))
                        .cloned()
                });
                return Ok(CachedBytes::NotModified { cached_body });
            }

            if !status.is_success() {
                let message = format!("request to {display_url} returned HTTP {status}");
                let retryable = status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
                let retry_after = response
                    .headers()
                    .get(RETRY_AFTER)
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_string);
                let now = Utc::now();
                let retry_after_at =
                    fetch_runtime::policy::parse_retry_after(retry_after.as_deref(), now);
                let retry_delay = match retry_after_at {
                    Some(target) => (target - now)
                        .to_std()
                        .unwrap_or(Duration::ZERO)
                        .max(backoff(attempt)),
                    None => backoff(attempt),
                };
                if retryable && attempt < self.max_retries && retry_delay <= MAX_RETRY_SLEEP {
                    tracing::warn!(
                        status = status.as_u16(),
                        attempt,
                        retry_in_secs = retry_delay.as_secs(),
                        "HTTP error response; retrying"
                    );
                    tokio::time::sleep(retry_delay).await;
                    attempt += 1;
                    continue;
                }

                let (error_status, next_allowed_at) = if status == StatusCode::TOO_MANY_REQUESTS {
                    (
                        ErrorStatus::RateLimited,
                        retry_after_at.unwrap_or(now + chrono::Duration::seconds(60)),
                    )
                } else if status.is_server_error() {
                    (
                        ErrorStatus::Error,
                        retry_after_at.unwrap_or(now + chrono::Duration::seconds(60)),
                    )
                } else {
                    (ErrorStatus::Error, now + chrono::Duration::seconds(300))
                };
                let cache_message = format!("HTTP {}", status.as_u16());
                self.record_final_cache_error(
                    cache_key,
                    error_status,
                    &cache_message,
                    Some(next_allowed_at),
                )
                .await?;
                return Err(IngestError::Http(message));
            }

            if let Some(length) = response.content_length()
                && length > self.max_download_bytes
            {
                let message = format!(
                    "response from {display_url} declares {length} bytes, over the {} byte download limit",
                    self.max_download_bytes
                );
                self.record_final_cache_error(
                    cache_key,
                    ErrorStatus::Error,
                    "response over download limit",
                    Some(Utc::now() + chrono::Duration::seconds(300)),
                )
                .await?;
                return Err(IngestError::Http(message));
            }

            let etag = header_value(&response, ETAG);
            let last_modified = header_value(&response, LAST_MODIFIED);
            let mut response = response;
            let mut body = BytesMut::new();
            loop {
                match response.chunk().await {
                    Ok(Some(chunk)) => {
                        let new_length = body.len() as u64 + chunk.len() as u64;
                        if new_length > self.max_download_bytes {
                            let message = format!(
                                "response from {display_url} exceeded the {} byte download limit",
                                self.max_download_bytes
                            );
                            self.record_final_cache_error(
                                cache_key,
                                ErrorStatus::Error,
                                "response over download limit",
                                Some(Utc::now() + chrono::Duration::seconds(300)),
                            )
                            .await?;
                            return Err(IngestError::Http(message));
                        }
                        body.extend_from_slice(&chunk);
                    }
                    Ok(None) => {
                        let bytes = body.freeze();
                        if let Some((source_key, request_key)) = cache_key {
                            let content_sha256 = sha256_hex(&bytes);
                            if !bypass_content_hash
                                && self
                                    .cached_content_sha256(source_key, request_key)
                                    .await?
                                    .as_deref()
                                    == Some(content_sha256.as_str())
                            {
                                if let Some(pool) = &self.pool {
                                    record_not_modified(pool, source_key, request_key, Utc::now())
                                        .await
                                        .map_err(cache_error)?;
                                }
                                self.memory.lock().expect("HTTP cache lock").insert(
                                    (source_key.to_string(), request_key.to_string()),
                                    bytes.clone(),
                                );
                                return Ok(CachedBytes::NotModified {
                                    cached_body: Some(bytes),
                                });
                            }
                            let meta = CacheMeta {
                                source_key: source_key.to_string(),
                                request_key: request_key.to_string(),
                                etag,
                                last_modified,
                                content_sha256,
                            };
                            self.memory.lock().expect("HTTP cache lock").insert(
                                (source_key.to_string(), request_key.to_string()),
                                bytes.clone(),
                            );
                            return Ok(CachedBytes::Modified {
                                bytes,
                                meta: Some(meta),
                            });
                        }
                        return Ok(CachedBytes::Modified { bytes, meta: None });
                    }
                    Err(error) => {
                        let detail = error.without_url();
                        let message = format!("failed to read body from {display_url}: {detail}");
                        if attempt < self.max_retries {
                            let delay = backoff(attempt);
                            tracing::warn!(
                                attempt,
                                retry_in_secs = delay.as_secs(),
                                "HTTP body read failed; retrying"
                            );
                            tokio::time::sleep(delay).await;
                            attempt += 1;
                            continue 'attempt;
                        }
                        self.record_final_cache_error(
                            cache_key,
                            ErrorStatus::Error,
                            "HTTP body read failed",
                            Some(Utc::now() + chrono::Duration::seconds(60)),
                        )
                        .await?;
                        return Err(IngestError::Http(message));
                    }
                }
            }
        }
    }

    async fn reserve_budget(&self, source_key: &str) -> Result<()> {
        let Some(pool) = &self.pool else {
            return Ok(());
        };
        let now = Utc::now();
        // Sources without an explicit catalog retry interval use per-request
        // budgets (documented explicit override of the 60 s fallback; see
        // NULL_CATALOG_MIN_INTERVAL_SECS). Existing fetch_budget rows, including
        // non-NULL catalog intervals, are never modified here.
        sqlx::query(
            "INSERT INTO fetch_budget
                 (source_key, daily_limit, window_started_at, min_interval_secs)
             SELECT key, daily_budget, $2, $3
             FROM source_catalog
             WHERE key = $1 AND refresh_interval_secs IS NULL
             ON CONFLICT (source_key) DO NOTHING",
        )
        .bind(source_key)
        .bind(now)
        .bind(NULL_CATALOG_MIN_INTERVAL_SECS)
        .execute(pool)
        .await
        .map_err(|error| IngestError::Cache(format!("fetched budget setup failed: {error}")))?;

        let reservation = fetch_runtime::reserve_budget(pool, source_key, now)
            .await
            .map_err(cache_error)?;
        if reservation.allowed {
            return Ok(());
        }
        Err(IngestError::Budget(format!(
            "budget exhausted for {source_key}"
        )))
    }

    async fn record_final_cache_error(
        &self,
        cache_key: Option<(&str, &str)>,
        status: ErrorStatus,
        message: &str,
        next_allowed_at: Option<DateTime<Utc>>,
    ) -> Result<()> {
        if let (Some(pool), Some((source_key, request_key))) = (&self.pool, cache_key) {
            record_error(
                pool,
                source_key,
                request_key,
                Utc::now(),
                status,
                message,
                next_allowed_at,
            )
            .await
            .map_err(cache_error)?;
        }
        Ok(())
    }

    /// Record a successful processed response in `fetch_cache`.
    pub async fn commit_cached_success(&self, meta: &CacheMeta) -> Result<()> {
        let Some(pool) = &self.pool else {
            return Ok(());
        };
        record_success(
            pool,
            &meta.source_key,
            &meta.request_key,
            Utc::now(),
            meta.etag.as_deref(),
            meta.last_modified.as_deref(),
            &meta.content_sha256,
        )
        .await
        .map_err(cache_error)
    }

    /// Record a processing/parse/storage error for the cached request.
    pub async fn record_processing_error(&self, meta: &CacheMeta, message: &str) -> Result<()> {
        self.record_cache_error(
            &meta.source_key,
            &meta.request_key,
            ErrorStatus::Error,
            message,
            Some(Utc::now() + chrono::Duration::seconds(300)),
        )
        .await
    }

    /// Record an error by source and redacted request key.
    ///
    /// `message` must be a fixed, redacted description (no URL, token or
    /// body). When no pool is attached this is a no-op.
    pub async fn record_cache_error(
        &self,
        source_key: &str,
        request_key: &str,
        status: ErrorStatus,
        message: &str,
        next_allowed_at: Option<DateTime<Utc>>,
    ) -> Result<()> {
        let Some(pool) = &self.pool else {
            return Ok(());
        };
        record_error(
            pool,
            source_key,
            request_key,
            Utc::now(),
            status,
            message,
            next_allowed_at,
        )
        .await
        .map_err(cache_error)
    }
}

fn redacted_url(url: &str) -> String {
    if let Ok(mut parsed) = reqwest::Url::parse(url) {
        let _ = parsed.set_username("");
        let _ = parsed.set_password(None);
        parsed.set_query(None);
        parsed.set_fragment(None);
        return parsed.to_string();
    }
    let without_fragment = url.split('#').next().unwrap_or(url);
    without_fragment
        .split('?')
        .next()
        .unwrap_or(without_fragment)
        .to_string()
}

fn cache_error(error: fetch_runtime::FetchRuntimeError) -> IngestError {
    IngestError::Cache(error.to_string())
}

fn backoff(attempt: u32) -> Duration {
    // 1s, 2s, 4s, then stay at 4s for any extra retries.
    Duration::from_secs(1 << attempt.min(2))
}

pub(crate) fn decode_text(bytes: &[u8]) -> String {
    if let Some((encoding, bom_len)) = encoding_rs::Encoding::for_bom(bytes) {
        let (text, _, _) = encoding.decode(&bytes[bom_len..]);
        return text.into_owned();
    }

    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }

    // Legacy UKE and PLK pages are served as Windows-1250. It is a
    // single-byte encoding, so decoding always succeeds.
    let (text, _, _) = encoding_rs::WINDOWS_1250.decode(bytes);
    text.into_owned()
}

fn header_value(response: &reqwest::Response, name: reqwest::header::HeaderName) -> Option<String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf8_and_windows_1250() {
        assert_eq!(decode_text("Wykaz".as_bytes()), "Wykaz");

        let (encoded, _, _) = encoding_rs::WINDOWS_1250.encode("Wykaz pozwoleń");
        assert_eq!(decode_text(&encoded), "Wykaz pozwoleń");
    }

    #[test]
    fn strips_utf8_bom() {
        assert_eq!(decode_text(b"\xef\xbb\xbfWykaz"), "Wykaz");
    }

    #[test]
    fn backoff_is_exponential_and_capped() {
        assert_eq!(backoff(0), Duration::from_secs(1));
        assert_eq!(backoff(1), Duration::from_secs(2));
        assert_eq!(backoff(2), Duration::from_secs(4));
        assert_eq!(backoff(5), Duration::from_secs(4));
    }

    #[test]
    fn request_keys_are_stable_and_redacted() {
        assert_eq!(dane_request_key("1070", 1), "dane:1070:resources:page:1");
        assert_eq!(bip_request_key("UKE_BIP", 1), "bip:UKE_BIP:page:1");
        assert_eq!(plk_request_key("index"), "plk:index");
        assert_eq!(plk_request_key("year:2026"), "plk:year:2026");

        let secret_url = "https://example.test/file.zip?token=super-secret&sig=abc";
        let key = download_request_key("RRL", "1070", secret_url);
        assert!(key.starts_with("uke:RRL:1070:resource:"));
        assert_eq!(key, download_request_key("RRL", "1070", secret_url));
        assert_ne!(
            key,
            download_request_key("RRL", "1070", "https://example.test/other.zip")
        );
        assert!(!key.contains("token"));
        assert!(!key.contains("super-secret"));
        assert!(!key.contains('?'));
        assert!(!key.contains('@'));
        assert!(!key.contains("http"));
        assert_eq!(stable_short_hash(secret_url).len(), 16);
    }

    #[test]
    fn error_urls_drop_credentials_and_query() {
        let redacted = redacted_url("https://user:secret@example.test/file.zip?token=abc#frag");
        assert!(!redacted.contains("secret"));
        assert!(!redacted.contains("token"));
        assert!(!redacted.contains('?'));
        assert!(redacted.contains("example.test/file.zip"));
        assert_eq!(redacted_url("not a url"), "not a url");
    }
}
