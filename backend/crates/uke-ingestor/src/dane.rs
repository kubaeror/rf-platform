//! dane.gov.pl discovery.
//!
//! The public API at `api.dane.gov.pl/1.4` exposes dataset resources as
//! JSON:API. Each resource carries a publication date (`data_date`) and one or
//! more downloadable files. Discovery selects the newest resource at or after
//! the configured cutoff and converts it into a [`Snapshot`].

use chrono::{DateTime, NaiveDate, Utc};
use fetch_runtime::ErrorStatus;
use serde::Deserialize;

use crate::error::{IngestError, Result};
use crate::http::{CachedBytes, HttpClient, dane_request_key, decode_text};
use crate::sources::Source;

/// Base URL of the dane.gov.pl JSON:API.
pub const DANE_API_BASE: &str = "https://api.dane.gov.pl/1.4";

/// Licence declared for dane.gov.pl resources.
pub const DANE_LICENSE: &str = "CC BY 4.0";

/// One raw resource to download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// Ingestor source this snapshot belongs to.
    pub source: Source,
    /// Dataset identifier (`1070`, `BIP_AIRPORT`, `PKP_LINES`, ...).
    pub dataset_id: String,
    /// Publication date reported by the source.
    pub snapshot_date: NaiveDate,
    /// URL the raw bytes are downloaded from.
    pub resource_url: String,
    /// Filename stored in the raw archive.
    pub filename: String,
    /// Raw file format (`zip`, `csv`, `pdf`, `xlsx`, ...).
    pub format: String,
    /// Human-readable resource title.
    pub title: String,
    /// Licence of the source data.
    pub license: String,
}

/// Result of a cache-aware discovery request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscoveryOutcome {
    /// Fresh (or in-process cached) snapshot metadata.
    Snapshots(Vec<Snapshot>),
    /// Upstream answered 304 and no snapshot metadata can be derived here.
    NotModified,
}

/// Client for the dane.gov.pl resources API.
#[derive(Debug, Clone)]
pub struct DaneClient {
    http: HttpClient,
    api_base: String,
}

impl DaneClient {
    /// Build a client using the public dane.gov.pl API.
    pub fn new(http: HttpClient) -> Self {
        Self::with_api_base(http, DANE_API_BASE)
    }

    /// Build a client against an alternative API base (used by tests or
    /// proxies).
    pub fn with_api_base(http: HttpClient, api_base: impl Into<String>) -> Self {
        Self {
            http,
            api_base: api_base.into(),
        }
    }

    /// Discover the newest snapshot for `source`.
    ///
    /// Only dane.gov.pl sources are accepted. The returned vector contains at
    /// most one snapshot: the resource with the greatest `(data_date, id)` at
    /// or after `cutoff`. When `snapshot` is set, only that exact date is
    /// considered. If the selected resource has no downloadable file,
    /// discovery fails instead of falling back to an older resource.
    pub async fn discover(
        &self,
        source: Source,
        cutoff: NaiveDate,
        snapshot: Option<NaiveDate>,
    ) -> Result<Vec<Snapshot>> {
        match self.discover_cached(source, cutoff, snapshot).await? {
            DiscoveryOutcome::Snapshots(snapshots) => Ok(snapshots),
            DiscoveryOutcome::NotModified => Ok(Vec::new()),
        }
    }

    /// Cache-aware discovery using conditional GET and `fetch_cache`.
    pub async fn discover_cached(
        &self,
        source: Source,
        cutoff: NaiveDate,
        snapshot: Option<NaiveDate>,
    ) -> Result<DiscoveryOutcome> {
        self.discover_inner(source, cutoff, snapshot, true).await
    }

    /// Unconditional discovery used only as a recovery fallback when a 304
    /// cannot be mapped back to an already ingested snapshot.
    pub async fn discover_fresh(
        &self,
        source: Source,
        cutoff: NaiveDate,
        snapshot: Option<NaiveDate>,
    ) -> Result<Vec<Snapshot>> {
        match self.discover_inner(source, cutoff, snapshot, false).await? {
            DiscoveryOutcome::Snapshots(snapshots) => Ok(snapshots),
            DiscoveryOutcome::NotModified => Err(IngestError::Http(
                "dane.gov.pl returned 304 to an unconditional request".to_string(),
            )),
        }
    }

    async fn discover_inner(
        &self,
        source: Source,
        cutoff: NaiveDate,
        snapshot: Option<NaiveDate>,
        conditional: bool,
    ) -> Result<DiscoveryOutcome> {
        let dataset_id = dane_dataset_id(source)?;
        let url = format!(
            "{}/datasets/{dataset_id}/resources?per_page=100",
            self.api_base
        );
        let request_key = dane_request_key(dataset_id, 1);
        match self
            .http
            .get_cached_bytes(source.as_str(), &request_key, &url, conditional)
            .await?
        {
            CachedBytes::Modified { bytes, meta } => {
                let body = decode_text(&bytes);
                let snapshots = match discover_from_json(source, cutoff, snapshot, &body) {
                    Ok(snapshots) => snapshots,
                    Err(error) => {
                        if let Some(meta) = &meta {
                            self.http
                                .record_processing_error(
                                    meta,
                                    "dane.gov.pl resources response parse failed",
                                )
                                .await?;
                        }
                        return Err(error);
                    }
                };
                if let Some(meta) = &meta {
                    self.http.commit_cached_success(meta).await?;
                }
                Ok(DiscoveryOutcome::Snapshots(snapshots))
            }
            CachedBytes::NotModified { cached_body } => {
                let Some(bytes) = cached_body else {
                    return Ok(DiscoveryOutcome::NotModified);
                };
                let body = decode_text(&bytes);
                match discover_from_json(source, cutoff, snapshot, &body) {
                    Ok(snapshots) => Ok(DiscoveryOutcome::Snapshots(snapshots)),
                    Err(error) => {
                        self.http
                            .record_cache_error(
                                source.as_str(),
                                &request_key,
                                ErrorStatus::Error,
                                "dane.gov.pl cached resources response parse failed",
                                Some(Utc::now() + chrono::Duration::seconds(300)),
                            )
                            .await?;
                        Err(error)
                    }
                }
            }
        }
    }
}

/// Build a dane.gov.pl client honoring the optional test/proxy base override.
pub fn client_from_context(ctx: &crate::pipeline::IngestContext) -> DaneClient {
    match &ctx.config.dane_api_base {
        Some(base) => DaneClient::with_api_base(ctx.http.clone(), base.clone()),
        None => DaneClient::new(ctx.http.clone()),
    }
}

/// Select a snapshot from a dane.gov.pl resources payload.
///
/// This is the pure part of [`DaneClient::discover`], kept public so tests and
/// fixture-driven runs can exercise selection without a network.
pub fn discover_from_json(
    source: Source,
    cutoff: NaiveDate,
    snapshot: Option<NaiveDate>,
    json: &str,
) -> Result<Vec<Snapshot>> {
    let dataset_id = dane_dataset_id(source)?;
    let response: ResourcesResponse = serde_json::from_str(json).map_err(|error| {
        IngestError::Http(format!("invalid dane.gov.pl resources response: {error}"))
    })?;

    let mut candidates: Vec<Candidate<'_>> = Vec::new();
    for resource in &response.data {
        let data_date =
            parse_data_date(resource.attributes.data_date.as_deref()).map_err(|error| {
                IngestError::Parse(format!(
                    "dane.gov.pl dataset {dataset_id} resource {}: {error}",
                    resource.id
                ))
            })?;
        let Some(data_date) = data_date else {
            continue;
        };
        if data_date < cutoff || snapshot.is_some_and(|required| required != data_date) {
            continue;
        }
        candidates.push(Candidate {
            resource,
            data_date,
            id_numeric: resource.id.parse::<i64>().unwrap_or(0),
        });
    }

    // Newest first; the numeric id breaks ties between resources published on
    // the same day.
    candidates.sort_by(|left, right| {
        (right.data_date, right.id_numeric).cmp(&(left.data_date, left.id_numeric))
    });

    let Some(candidate) = candidates.first() else {
        return Ok(Vec::new());
    };

    let Some(download) = first_download(&candidate.resource.attributes) else {
        return Err(IngestError::Parse(format!(
            "dane.gov.pl dataset {dataset_id} resource {} ({}) has no downloadable file",
            candidate.resource.id, candidate.data_date
        )));
    };

    let format = download
        .format
        .as_deref()
        .filter(|value| !value.is_empty())
        .or_else(|| {
            candidate
                .resource
                .attributes
                .format
                .as_deref()
                .filter(|value| !value.is_empty())
        })
        .unwrap_or("zip");
    let filename = format!("{dataset_id}-{}.{format}", candidate.resource.id);

    Ok(vec![Snapshot {
        source,
        dataset_id: dataset_id.to_string(),
        snapshot_date: candidate.data_date,
        resource_url: download.download_url,
        filename,
        format: format.to_string(),
        title: candidate
            .resource
            .attributes
            .title
            .clone()
            .unwrap_or_default(),
        license: DANE_LICENSE.to_string(),
    }])
}

fn dane_dataset_id(source: Source) -> Result<&'static str> {
    source.dane_dataset_id().ok_or_else(|| {
        IngestError::Config(format!(
            "source {} is not published on dane.gov.pl",
            source.as_str()
        ))
    })
}

fn parse_data_date(raw: Option<&str>) -> std::result::Result<Option<NaiveDate>, String> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let value = raw.trim();
    if value.is_empty() {
        return Ok(None);
    }
    if let Ok(date) = NaiveDate::parse_from_str(value, "%Y-%m-%d") {
        return Ok(Some(date));
    }
    if let Ok(datetime) = DateTime::parse_from_rfc3339(value) {
        return Ok(Some(datetime.date_naive()));
    }
    Err(format!("invalid data_date {raw:?}"))
}

struct Candidate<'a> {
    resource: &'a Resource,
    data_date: NaiveDate,
    id_numeric: i64,
}

#[derive(Debug, Clone)]
struct Download {
    download_url: String,
    format: Option<String>,
}

fn first_download(attributes: &ResourceAttributes) -> Option<Download> {
    if let Some(download) = attributes.files.iter().find_map(|file| {
        file.download_url
            .as_deref()
            .filter(|url| !url.is_empty())
            .map(|url| Download {
                download_url: url.to_string(),
                format: file.format.clone(),
            })
    }) {
        return Some(download);
    }

    attributes
        .download_url
        .as_deref()
        .filter(|url| !url.is_empty())
        .map(|url| Download {
            download_url: url.to_string(),
            format: attributes.format.clone(),
        })
}

#[derive(Debug, Deserialize)]
struct ResourcesResponse {
    data: Vec<Resource>,
}

#[derive(Debug, Deserialize)]
struct Resource {
    id: String,
    #[serde(default)]
    attributes: ResourceAttributes,
}

#[derive(Debug, Default, Deserialize)]
struct ResourceAttributes {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    data_date: Option<String>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    download_url: Option<String>,
    #[serde(default)]
    files: Vec<ResourceFile>,
}

#[derive(Debug, Default, Deserialize)]
struct ResourceFile {
    #[serde(default)]
    download_url: Option<String>,
    #[serde(default)]
    format: Option<String>,
}
