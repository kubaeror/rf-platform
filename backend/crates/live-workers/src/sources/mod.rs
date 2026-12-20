//! Live source identifiers, dispatch, and per-source modules.
//!
//! Each module owns one feed's fetch, parse, and write path.

use std::time::Duration;

use anyhow::bail;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use reqwest::header::{ACCEPT, ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, RETRY_AFTER};
use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::RunStats;
use crate::config::Config;
use crate::context::WorkerContext;
use crate::db::{RepeaterDraft, upsert_repeaters};
use crate::redact::short_error;

pub mod aprs;
pub mod brandmeister;
pub mod fm_poland;
pub mod mesh;
pub mod sondehub;
pub mod web_sdr;

/// A live feed owned by one worker task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceKind {
    BrandMeister,
    FmPoland,
    SondeHub,
    WebSdr,
    Aprs,
    Meshtastic,
    MeshCore,
}

const ALL_SOURCES: &[SourceKind] = &[
    SourceKind::BrandMeister,
    SourceKind::FmPoland,
    SourceKind::SondeHub,
    SourceKind::WebSdr,
    SourceKind::Aprs,
    SourceKind::Meshtastic,
    SourceKind::MeshCore,
];

impl SourceKind {
    /// Every supported source, in run order.
    pub fn all() -> &'static [SourceKind] {
        ALL_SOURCES
    }

    /// Stable source name used in the CLI, heartbeat rows, and advisory locks.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BrandMeister => "brandmeister",
            Self::FmPoland => "fm-poland",
            Self::SondeHub => "sondehub",
            Self::WebSdr => "web-sdr",
            Self::Aprs => "aprs",
            Self::Meshtastic => "meshtastic",
            Self::MeshCore => "meshcore",
        }
    }

    /// Parse a source name. Underscore aliases are accepted for environment
    /// variables and older scripts.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> anyhow::Result<Self> {
        match value.trim() {
            "brandmeister" => Ok(Self::BrandMeister),
            "fm-poland" | "fm_poland" => Ok(Self::FmPoland),
            "sondehub" => Ok(Self::SondeHub),
            "web-sdr" | "web_sdr" | "websdr" => Ok(Self::WebSdr),
            "aprs" => Ok(Self::Aprs),
            "meshtastic" => Ok(Self::Meshtastic),
            "meshcore" => Ok(Self::MeshCore),
            other => bail!(
                "unknown live source {other:?}; expected one of: \
                 brandmeister, fm-poland, sondehub, web-sdr, aprs, meshtastic, meshcore"
            ),
        }
    }

    /// Poll or restart interval for this source.
    pub fn interval(self, config: &Config) -> Duration {
        match self {
            Self::BrandMeister => config.brandmeister_interval,
            Self::FmPoland => config.fm_poland_interval,
            Self::SondeHub => config.sondehub_max_reconnect,
            Self::WebSdr => config.web_sdr_interval,
            Self::Aprs => config.aprs_max_reconnect,
            Self::Meshtastic => config.meshtastic_interval,
            Self::MeshCore => config.meshcore_interval,
        }
    }

    /// Interval reported in `worker_heartbeats.expected_interval_secs`.
    ///
    /// SondeHub reports on a 120 s cadence even though reconnects are capped at
    /// 60 s, so a brief reconnect does not look like a stalled worker.
    pub fn expected_interval(self, config: &Config) -> Duration {
        match self {
            Self::SondeHub => Duration::from_secs(120),
            Self::Aprs => Duration::from_secs(60),
            _ => self.interval(config),
        }
    }

    /// Upper bound for error backoff.
    pub fn backoff_cap(self, config: &Config) -> Duration {
        match self {
            Self::SondeHub => config.sondehub_max_reconnect,
            Self::Aprs => config.aprs_max_reconnect,
            _ => Duration::from_secs(900),
        }
    }
}

/// Default backoff before a failed HTTP source is retried when the upstream
/// does not send a usable `Retry-After`.
pub(crate) const DEFAULT_ERROR_BACKOFF_SECS: i64 = 300;

/// Earliest allowed retry after an HTTP/parse/processing error.
pub(crate) fn next_allowed_at(
    now: DateTime<Utc>,
    retry_after: Option<&str>,
    fallback_secs: i64,
) -> DateTime<Utc> {
    fetch_runtime::policy::parse_retry_after(retry_after, now)
        .filter(|next| *next > now)
        .unwrap_or_else(|| now + ChronoDuration::seconds(fallback_secs))
}

/// Lower-case hex SHA-256 of raw response bytes for `fetch_cache`.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Previous `fetch_cache.content_sha256` for a source/request key, if any.
pub(crate) async fn cached_content_sha256(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
) -> anyhow::Result<Option<String>> {
    let row: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT content_sha256 FROM fetch_cache
         WHERE source_key = $1 AND request_key = $2",
    )
    .bind(source_key)
    .bind(request_key)
    .fetch_optional(pool)
    .await?;
    Ok(row.and_then(|(hash,)| hash))
}

/// Record an error outcome in `fetch_cache`/`source_freshness` with a redacted
/// message and error backoff. The response body is never stored.
pub(crate) async fn record_cache_error(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    now: DateTime<Utc>,
    status: fetch_runtime::ErrorStatus,
    message: &str,
    retry_after: Option<&str>,
) -> anyhow::Result<()> {
    let message = short_error(&anyhow::anyhow!("{message}"));
    let next = next_allowed_at(now, retry_after, DEFAULT_ERROR_BACKOFF_SECS);
    fetch_runtime::record_error(
        pool,
        source_key,
        request_key,
        now,
        status,
        &message,
        Some(next),
    )
    .await?;
    Ok(())
}

/// Response body plus validators from a conditional JSON GET. The body is
/// returned only in memory for parsing and is never written to `fetch_cache`.
pub(crate) struct FetchedJson {
    pub body: String,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

pub(crate) enum FetchOutcome {
    NotModified,
    Body(FetchedJson),
    HttpError {
        status: reqwest::StatusCode,
        retry_after: Option<String>,
    },
}

/// Shared conditional GET used by live JSON pollers. Only validators and the
/// caller-computed SHA-256 are ever persisted by `fetch_runtime`.
pub(crate) async fn fetch_json_conditional(
    client: &reqwest::Client,
    url: &str,
    etag: Option<&str>,
    last_modified: Option<&str>,
) -> anyhow::Result<FetchOutcome> {
    let mut request = client.get(url).header(ACCEPT, "application/json");
    if let Some(etag) = etag {
        request = request.header(IF_NONE_MATCH, etag);
    }
    if let Some(last_modified) = last_modified {
        request = request.header(IF_MODIFIED_SINCE, last_modified);
    }

    let response = request
        .send()
        .await
        .map_err(|error| anyhow::Error::new(error.without_url()))?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(FetchOutcome::NotModified);
    }
    if !status.is_success() {
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        return Ok(FetchOutcome::HttpError {
            status,
            retry_after,
        });
    }

    let etag = response
        .headers()
        .get(ETAG)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let last_modified = response
        .headers()
        .get(LAST_MODIFIED)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let body = response
        .text()
        .await
        .map_err(|error| anyhow::Error::new(error.without_url()))?;

    Ok(FetchOutcome::Body(FetchedJson {
        body,
        etag,
        last_modified,
    }))
}

/// Shared budget/conditional-GET/parse/upsert flow for the two repeater poll
/// sources. Source-specific parsing and wording stay in their modules.
pub(crate) async fn run_repeater_poll(
    ctx: &WorkerContext,
    source_key: &str,
    request_key: &str,
    label: &str,
    url: &str,
    parse: fn(&str) -> anyhow::Result<Vec<RepeaterDraft>>,
) -> anyhow::Result<RunStats> {
    let now = Utc::now();
    let budget = fetch_runtime::reserve_budget(&ctx.pool, source_key, now).await?;
    if !budget.allowed {
        tracing::info!(
            source = source_key,
            next_allowed_at = ?budget.next_allowed_at,
            "{label} budget exhausted; skipping poll"
        );
        return Ok(RunStats::default());
    }

    let validators = fetch_runtime::conditional_headers(&ctx.pool, source_key, request_key).await?;
    let outcome = fetch_json_conditional(
        &ctx.http,
        url,
        validators.etag.as_deref(),
        validators.last_modified.as_deref(),
    )
    .await;

    let fetched = match outcome {
        Ok(FetchOutcome::NotModified) => {
            fetch_runtime::record_not_modified(&ctx.pool, source_key, request_key, now).await?;
            return Ok(RunStats::default());
        }
        Ok(FetchOutcome::Body(fetched)) => fetched,
        Ok(FetchOutcome::HttpError {
            status,
            retry_after,
        }) => {
            let message = format!("{label} HTTP {}", status.as_u16());
            let error_status = if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                fetch_runtime::ErrorStatus::RateLimited
            } else {
                fetch_runtime::ErrorStatus::Error
            };
            record_cache_error(
                &ctx.pool,
                source_key,
                request_key,
                now,
                error_status,
                &message,
                retry_after.as_deref(),
            )
            .await?;
            bail!("{label} fetch failed: {message}");
        }
        Err(error) => {
            let error = error.context(format!("fetching {label} endpoint"));
            record_cache_error(
                &ctx.pool,
                source_key,
                request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &short_error(&error),
                None,
            )
            .await?;
            return Err(error);
        }
    };

    let content_sha256 = sha256_hex(fetched.body.as_bytes());
    if cached_content_sha256(&ctx.pool, source_key, request_key)
        .await?
        .as_deref()
        == Some(content_sha256.as_str())
    {
        // Same body hash as the last accepted 200: do not re-parse, reconcile,
        // or touch repeater rows. Keep validators/hash and mark freshness.
        fetch_runtime::record_not_modified(&ctx.pool, source_key, request_key, now).await?;
        tracing::debug!(
            source = source_key,
            "unchanged repeater body hash; skipping parse and reconcile"
        );
        return Ok(RunStats::default());
    }
    let drafts = match parse(&fetched.body) {
        Ok(drafts) => drafts,
        Err(error) => {
            record_cache_error(
                &ctx.pool,
                source_key,
                request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &short_error(&error),
                None,
            )
            .await?;
            return Err(error);
        }
    };

    let stats = match upsert_repeaters(&ctx.pool, source_key, &drafts, true).await {
        Ok(stats) => stats,
        Err(error) => {
            record_cache_error(
                &ctx.pool,
                source_key,
                request_key,
                now,
                fetch_runtime::ErrorStatus::Error,
                &short_error(&error),
                None,
            )
            .await?;
            return Err(error);
        }
    };

    fetch_runtime::record_success(
        &ctx.pool,
        source_key,
        request_key,
        now,
        fetched.etag.as_deref(),
        fetched.last_modified.as_deref(),
        &content_sha256,
    )
    .await?;

    Ok(stats)
}

/// Dispatch a single run of `kind`.
pub async fn run_source(kind: SourceKind, ctx: &WorkerContext) -> anyhow::Result<RunStats> {
    match kind {
        SourceKind::BrandMeister => brandmeister::run_once(ctx).await,
        SourceKind::FmPoland => fm_poland::run_once(ctx).await,
        SourceKind::SondeHub => sondehub::run_once(ctx).await,
        SourceKind::WebSdr => web_sdr::run_once(ctx).await,
        SourceKind::Aprs => aprs::run_once(ctx).await,
        SourceKind::Meshtastic => mesh::run_meshtastic(ctx).await,
        SourceKind::MeshCore => mesh::run_meshcore(ctx).await,
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use super::*;

    fn spawn_http_server(status: &'static str, body: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let address = listener.local_addr().expect("mock server address");

        thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut request = [0_u8; 1024];
            let _ = stream.read(&mut request);
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });

        format!("http://{address}")
    }

    #[tokio::test]
    async fn fetch_json_conditional_reports_304_200_and_http_errors() {
        let client = reqwest::Client::new();

        let ok = spawn_http_server("200 OK", "[]");
        match fetch_json_conditional(&client, &ok, None, None)
            .await
            .expect("200")
        {
            FetchOutcome::Body(fetched) => assert_eq!(fetched.body, "[]"),
            _ => panic!("expected a body"),
        }

        let not_modified = spawn_http_server("304 Not Modified", "");
        assert!(matches!(
            fetch_json_conditional(&client, &not_modified, Some("\"v1\""), None)
                .await
                .expect("304"),
            FetchOutcome::NotModified
        ));

        let error = spawn_http_server("503 Service Unavailable", "down");
        match fetch_json_conditional(&client, &error, None, None)
            .await
            .expect("classified HTTP error")
        {
            FetchOutcome::HttpError { status, .. } => assert_eq!(status.as_u16(), 503),
            _ => panic!("expected an HTTP error"),
        }
    }

    #[tokio::test]
    async fn fetch_json_conditional_transport_error_drops_the_raw_url() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind unused port");
        let port = listener.local_addr().expect("unused port").port();
        drop(listener);
        let url = format!("http://127.0.0.1:{port}/device?token=super-secret");
        let client = reqwest::Client::new();

        let error = match fetch_json_conditional(&client, &url, None, None).await {
            Ok(_) => panic!("connection refused must be a transport error"),
            Err(error) => error,
        };
        let message = format!("{error:#}");
        assert!(!message.contains("super-secret"), "{message}");
        assert!(!message.contains("token="), "{message}");
    }

    #[test]
    fn source_kind_round_trips_through_names() {
        for kind in SourceKind::all() {
            assert_eq!(
                SourceKind::from_str(kind.as_str()).expect("known source"),
                *kind
            );
        }
    }

    #[test]
    fn source_kind_accepts_underscore_aliases() {
        assert_eq!(
            SourceKind::from_str("fm_poland").expect("alias"),
            SourceKind::FmPoland
        );
        assert_eq!(
            SourceKind::from_str("web_sdr").expect("alias"),
            SourceKind::WebSdr
        );
    }

    #[test]
    fn source_kind_rejects_unknown_names() {
        let error = SourceKind::from_str("unknown").expect_err("unknown source");
        assert!(error.to_string().contains("unknown live source"));
    }

    #[test]
    fn all_sources_are_unique() {
        let mut names: Vec<&str> = SourceKind::all().iter().map(|kind| kind.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), SourceKind::all().len());
        assert_eq!(names.len(), 7);
    }
}
