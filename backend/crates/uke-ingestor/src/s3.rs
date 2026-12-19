//! Raw archive storage on S3-compatible object stores.

use std::sync::Arc;

use bytes::Bytes;
use chrono::{SecondsFormat, Utc};
use object_store::aws::AmazonS3Builder;
use object_store::path::Path;
use object_store::{ObjectStore, ObjectStoreExt, PutPayload};

use crate::archive::sha256_hex;
use crate::config::Config;
use crate::dane::Snapshot;
use crate::error::{IngestError, Result};

/// Object-store writer for raw archives and their manifests.
///
/// Keys follow the layout
/// `uke/{source}/{dataset_id}/{snapshot_date}/{sha256}-{filename}`. The
/// manifest is stored next to the raw object with a `.manifest.json` suffix.
#[derive(Debug, Clone)]
pub struct RawStore {
    store: Arc<dyn ObjectStore>,
}

/// Outcome of a raw/object PUT with existence dedup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PutOutcome {
    /// Content-addressed object key.
    pub key: String,
    /// Whether the object was actually written (`false` means HEAD found it).
    pub written: bool,
}

impl RawStore {
    /// Wrap an existing object store (used by tests).
    pub fn new(store: Arc<dyn ObjectStore>) -> Self {
        Self { store }
    }

    /// Build a store from the S3 settings in `config`.
    pub fn from_config(config: &Config) -> Result<Self> {
        let bucket = required(config.s3_bucket.as_deref(), "S3_BUCKET")?;
        let region = required(config.s3_region.as_deref(), "S3_REGION")?;
        let access_key = required(config.s3_access_key.as_deref(), "S3_ACCESS_KEY")?;
        let secret_key = required(config.s3_secret_key.as_deref(), "S3_SECRET_KEY")?;
        let endpoint = validate_endpoint(required(config.s3_endpoint.as_deref(), "S3_ENDPOINT")?)?;

        let store = AmazonS3Builder::new()
            .with_bucket_name(bucket)
            .with_region(region)
            .with_access_key_id(access_key)
            .with_secret_access_key(secret_key)
            .with_endpoint(endpoint.as_str())
            .with_allow_http(endpoint.scheme() == "http")
            .build()
            .map_err(|error| IngestError::Storage(format!("failed to build S3 client: {error}")))?;

        Ok(Self {
            store: Arc::new(store),
        })
    }

    /// Store raw bytes and return the object key.
    pub async fn put_raw(&self, snapshot: &Snapshot, bytes: Bytes) -> Result<String> {
        let sha256 = sha256_hex(&bytes);
        let key = raw_key(snapshot, &sha256);
        self.store
            .put(&Path::from(key.as_str()), PutPayload::from(bytes))
            .await
            .map_err(|error| IngestError::Storage(format!("failed to put {key}: {error}")))?;
        Ok(key)
    }

    /// Check whether an object exists using HEAD.
    pub async fn exists(&self, key: &str) -> Result<bool> {
        match self.store.head(&Path::from(key)).await {
            Ok(_) => Ok(true),
            Err(object_store::Error::NotFound { .. }) => Ok(false),
            Err(error) => Err(IngestError::Storage(format!(
                "failed to head {key}: {error}"
            ))),
        }
    }

    /// Store raw bytes unless the content-addressed key already exists.
    ///
    /// `force` explicitly repeats the PUT (used by `--force`). On a non-forced
    /// rerun an existing identical object is not rewritten.
    pub async fn put_raw_dedup(
        &self,
        snapshot: &Snapshot,
        bytes: Bytes,
        force: bool,
    ) -> Result<PutOutcome> {
        let sha256 = sha256_hex(&bytes);
        let key = raw_key(snapshot, &sha256);
        if !force && self.exists(&key).await? {
            return Ok(PutOutcome {
                key,
                written: false,
            });
        }
        self.store
            .put(&Path::from(key.as_str()), PutPayload::from(bytes))
            .await
            .map_err(|error| IngestError::Storage(format!("failed to put {key}: {error}")))?;
        Ok(PutOutcome { key, written: true })
    }

    /// Read a raw object by key.
    pub async fn get_raw(&self, key: &str) -> Result<Bytes> {
        let result = self
            .store
            .get(&Path::from(key))
            .await
            .map_err(|error| IngestError::Storage(format!("failed to get {key}: {error}")))?;
        result
            .bytes()
            .await
            .map_err(|error| IngestError::Storage(format!("failed to read {key}: {error}")))
    }

    /// Store the JSON manifest for a raw object and return its key.
    pub async fn put_manifest(
        &self,
        snapshot: &Snapshot,
        raw_key: &str,
        sha256: &str,
        size: u64,
        content_type: &str,
    ) -> Result<String> {
        let manifest = serde_json::json!({
            "source": snapshot.source.as_str(),
            "dataset_id": snapshot.dataset_id,
            "snapshot_date": snapshot.snapshot_date.format("%Y-%m-%d").to_string(),
            "resource_url": snapshot.resource_url,
            "filename": snapshot.filename,
            "sha256": sha256,
            "size": size,
            "content_type": content_type,
            "retrieved_at": Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
            "license": snapshot.license,
        });
        let body = serde_json::to_vec_pretty(&manifest)
            .map_err(|error| IngestError::Storage(format!("failed to encode manifest: {error}")))?;
        let key = format!("{raw_key}.manifest.json");

        self.store
            .put(&Path::from(key.as_str()), PutPayload::from(body))
            .await
            .map_err(|error| IngestError::Storage(format!("failed to put {key}: {error}")))?;

        Ok(key)
    }

    /// Store the manifest unless that exact manifest already exists.
    ///
    /// Returns `None` when an existing manifest was left untouched and
    /// `Some(key)` when it was written (or forced).
    pub async fn put_manifest_dedup(
        &self,
        snapshot: &Snapshot,
        raw_key: &str,
        sha256: &str,
        size: u64,
        content_type: &str,
        force: bool,
    ) -> Result<Option<String>> {
        let key = format!("{raw_key}.manifest.json");
        if !force && self.exists(&key).await? {
            return Ok(None);
        }
        self.put_manifest(snapshot, raw_key, sha256, size, content_type)
            .await
            .map(Some)
    }
}

fn raw_key(snapshot: &Snapshot, sha256: &str) -> String {
    format!(
        "uke/{}/{}/{}/{}-{}",
        snapshot.source.as_str(),
        snapshot.dataset_id,
        snapshot.snapshot_date.format("%Y-%m-%d"),
        sha256,
        sanitize_filename(&snapshot.filename)
    )
}

fn sanitize_filename(filename: &str) -> String {
    let sanitized: String = filename
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect();

    if sanitized.is_empty() {
        "file".to_string()
    } else {
        sanitized
    }
}

fn required<'a>(value: Option<&'a str>, key: &str) -> Result<&'a str> {
    value.ok_or_else(|| IngestError::Config(format!("{key} must be set to use the raw archive")))
}

/// Parse and normalize an endpoint before it reaches `object_store`.
///
/// `object_store` defers endpoint validation to the first request, where it
/// converts the raw string to an `http::Uri` and panics if that fails. A
/// `Url`-parsed endpoint is ASCII and percent-encoded/punycoded, so passing
/// the normalized form keeps `url`-valid but `Uri`-invalid inputs (internal
/// spaces, non-ASCII hosts) from reaching that panic.
///
/// Errors never include the raw endpoint so credentials cannot leak.
fn validate_endpoint(endpoint: &str) -> Result<reqwest::Url> {
    let url = reqwest::Url::parse(endpoint).map_err(|error| {
        IngestError::Config(format!("S3_ENDPOINT must be a valid URL: {error}"))
    })?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(IngestError::Config(format!(
            "S3_ENDPOINT must use http or https, got {:?}",
            url.scheme()
        )));
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_endpoint_normalizes_url_valid_uri_invalid_values() {
        let endpoint = validate_endpoint("http://example.com/a b").expect("internal space");
        assert!(endpoint.as_str().is_ascii());
        assert!(endpoint.as_str().contains("%20"));

        let endpoint = validate_endpoint("http://exämple.com").expect("non-ASCII host");
        assert!(endpoint.as_str().is_ascii());
        assert!(endpoint.as_str().contains("xn--"));
    }

    #[test]
    fn validate_endpoint_rejects_non_http_schemes() {
        let error = validate_endpoint("ftp://example.com").expect_err("ftp is unsupported");
        assert!(matches!(error, IngestError::Config(message) if message.contains("S3_ENDPOINT")));
    }
}
