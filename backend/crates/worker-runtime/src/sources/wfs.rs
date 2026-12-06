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
use chrono::Utc;
use reqwest::header::{ACCEPT, RETRY_AFTER, USER_AGENT};
use serde::Deserialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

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
    })
}

/// Fetches every page of one WFS layer.
///
/// `url` is the first page URL (normally built by [`layer_url`]). All other
/// query parameters are preserved while `startIndex` advances. A page that
/// fails, changes `numberMatched`, or stalls before `numberMatched` aborts the
/// whole layer, so the caller never receives a partial snapshot.
pub async fn fetch_features(
    client: &reqwest::Client,
    url: &str,
    user_agent: &str,
) -> Result<FeatureCollection> {
    let first_start = url_start_index(url);
    let mut start_index = first_start;
    let mut next_url = url.to_string();
    let mut features: Vec<Feature> = Vec::new();
    let mut number_matched: Option<u64> = None;
    let mut hasher = Sha256::new();

    for page_index in 0..MAX_PAGES {
        let page = fetch_page(client, &next_url, user_agent)
            .await
            .with_context(|| format!("WFS page {page_index} at startIndex {start_index} failed"))?;
        let page_matched = page.collection.number_matched;
        match number_matched {
            Some(matched) if matched != page_matched => {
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
            bail!("WFS pagination returned no features before numberMatched ({page_matched})");
        }
        start_index = start_index.saturating_add(returned);
        next_url = with_start_index(url, start_index)?;
        if page_index + 1 == MAX_PAGES {
            bail!("WFS pagination exceeded {MAX_PAGES} pages");
        }
    }

    Ok(FeatureCollection {
        number_matched: number_matched.unwrap_or(features.len() as u64),
        number_returned: features.len() as u64,
        features,
        sha256: hex::encode(hasher.finalize()),
    })
}

enum FetchFailure {
    Retryable {
        message: String,
        retry_after: Option<Duration>,
    },
    Fatal(String),
}

async fn fetch_page(client: &reqwest::Client, url: &str, user_agent: &str) -> Result<FetchedPage> {
    let mut last_error = String::new();

    for attempt in 0..MAX_ATTEMPTS {
        match fetch_page_once(client, url, user_agent).await {
            Ok(page) => return Ok(page),
            Err(FetchFailure::Fatal(message)) => return Err(anyhow!("{message}")),
            Err(FetchFailure::Retryable {
                message,
                retry_after,
            }) => {
                last_error = message;
                if attempt + 1 >= MAX_ATTEMPTS {
                    break;
                }
                let delay = if let Some(retry_after) = retry_after {
                    if retry_after > MAX_RETRY_AFTER_SLEEP {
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

    Err(anyhow!(
        "WFS request failed after {MAX_ATTEMPTS} attempts: {last_error}"
    ))
}

async fn fetch_page_once(
    client: &reqwest::Client,
    url: &str,
    user_agent: &str,
) -> std::result::Result<FetchedPage, FetchFailure> {
    let response = client
        .get(url)
        .header(ACCEPT, "application/json")
        .header(USER_AGENT, user_agent)
        .send()
        .await
        .map_err(|error| FetchFailure::Retryable {
            message: format!("WFS request failed: {}", error_chain(&error)),
            retry_after: None,
        })?;

    let status = response.status();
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
        });
    }
    if status.is_server_error() {
        return Err(FetchFailure::Retryable {
            message: format!("WFS request failed: HTTP {status}"),
            retry_after: None,
        });
    }
    if !status.is_success() {
        return Err(FetchFailure::Fatal(format!(
            "WFS request failed: HTTP {status}"
        )));
    }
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
            message: format!("WFS body read failed: {}", error.without_url()),
            retry_after: None,
        })?;
    if bytes.len() as u64 > MAX_BODY_BYTES {
        return Err(FetchFailure::Fatal(
            "WFS response exceeds the 32 MiB page limit".to_string(),
        ));
    }
    let body = bytes.to_vec();
    let collection = parse_page(&body).map_err(|error| FetchFailure::Fatal(error.to_string()))?;
    Ok(FetchedPage { collection, body })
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

fn error_chain(error: &reqwest::Error) -> String {
    let mut message = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        source = cause.source();
    }
    message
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
