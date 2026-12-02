//! S3/SeaweedFS storage for admin manual imports.
//!
//! Object keys use the layout
//! `manual/<source>/<YYYY-MM-DD>/<sha256>/<upload-id>/<sanitized-filename>`. The client
//! filename is never trusted as a path.

use std::sync::Arc;

use bytes::Bytes;
use chrono::{DateTime, Utc};
use object_store::aws::AmazonS3Builder;
use object_store::memory::InMemory;
use object_store::path::Path;
use object_store::{ObjectStore, ObjectStoreExt, PutPayload};
use uuid::Uuid;

use crate::config::Environment;

/// Errors from the manual-import object store. Configuration errors name the
/// missing variable but never include a credential value.
#[derive(Debug, thiserror::Error)]
pub enum ManualStoreError {
    #[error("manual import storage is not configured: {0}")]
    Config(String),
    #[error("manual import storage request failed: {0}")]
    Object(String),
}

impl From<object_store::Error> for ManualStoreError {
    fn from(error: object_store::Error) -> Self {
        Self::Object(error.to_string())
    }
}

#[derive(Clone)]
pub struct ManualImportStore {
    store: Arc<dyn ObjectStore>,
}

impl ManualImportStore {
    /// In-memory store used by tests and local unit tests.
    pub fn in_memory() -> Self {
        Self {
            store: Arc::new(InMemory::new()),
        }
    }

    /// Build the store from the existing `S3_*` variables.
    ///
    /// Production fails closed when any variable is missing. Development and
    /// tests fall back to an in-memory store so local API/e2e runs do not need
    /// a SeaweedFS instance.
    pub fn from_env_for(environment: Environment) -> anyhow::Result<Self> {
        Self::from_parts(
            environment,
            env_optional("S3_ENDPOINT"),
            env_optional("S3_REGION"),
            env_optional("S3_ACCESS_KEY"),
            env_optional("S3_SECRET_KEY"),
            env_optional("S3_BUCKET"),
        )
    }

    fn from_parts(
        environment: Environment,
        endpoint: Option<String>,
        region: Option<String>,
        access_key: Option<String>,
        secret_key: Option<String>,
        bucket: Option<String>,
    ) -> anyhow::Result<Self> {
        match (endpoint, region, access_key, secret_key, bucket) {
            (Some(endpoint), Some(region), Some(access_key), Some(secret_key), Some(bucket)) => {
                let endpoint = validate_endpoint(&endpoint)?;
                let store = AmazonS3Builder::new()
                    .with_bucket_name(bucket)
                    .with_region(region)
                    .with_access_key_id(access_key)
                    .with_secret_access_key(secret_key)
                    .with_endpoint(endpoint.as_str())
                    .with_allow_http(endpoint.scheme() == "http")
                    .build()
                    .map_err(|error| {
                        anyhow::anyhow!("failed to build S3 manual import store: {error}")
                    })?;

                Ok(Self {
                    store: Arc::new(store),
                })
            }
            _ if environment.is_production() => {
                anyhow::bail!("S3 manual import storage must be configured when RF_ENV=production")
            }
            _ => {
                tracing::warn!(
                    "S3 manual import storage is not configured; using an in-memory store"
                );
                Ok(Self::in_memory())
            }
        }
    }

    pub async fn put(&self, key: &str, bytes: Bytes) -> Result<(), ManualStoreError> {
        self.store
            .put(&Path::from(key), PutPayload::from(bytes))
            .await?;
        Ok(())
    }

    pub async fn get(&self, key: &str) -> Result<Bytes, ManualStoreError> {
        let result = self.store.get(&Path::from(key)).await?;
        Ok(result.bytes().await?)
    }

    pub async fn delete(&self, key: &str) -> Result<(), ManualStoreError> {
        self.store.delete(&Path::from(key)).await?;
        Ok(())
    }
}

/// Build a safe object key for one upload.
pub fn object_key(
    source_key: &str,
    filename: &str,
    sha256: &str,
    now: DateTime<Utc>,
    upload_id: Uuid,
) -> String {
    format!(
        "manual/{}/{}/{}/{}/{}",
        sanitize_component(source_key, "source"),
        now.format("%Y-%m-%d"),
        sha256,
        upload_id,
        sanitize_filename(filename)
    )
}

fn sanitize_filename(filename: &str) -> String {
    let basename = filename.rsplit(['/', '\\']).next().unwrap_or("file").trim();
    let sanitized: String = basename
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

fn sanitize_component(value: &str, fallback: &str) -> String {
    let sanitized: String = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '_' | '-') {
                character
            } else {
                '_'
            }
        })
        .collect();

    if sanitized.is_empty() {
        fallback.to_string()
    } else {
        sanitized
    }
}

fn env_optional(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

fn validate_endpoint(endpoint: &str) -> anyhow::Result<url::Url> {
    let url = url::Url::parse(endpoint)
        .map_err(|error| anyhow::anyhow!("S3_ENDPOINT must be a valid URL: {error}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        anyhow::bail!("S3_ENDPOINT must use http or https, got {:?}", url.scheme());
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn object_key_uses_a_sanitized_basename_and_prefix() {
        let now = Utc.with_ymd_and_hms(2026, 12, 2, 12, 0, 0).unwrap();
        let upload_id = Uuid::parse_str("00000000-0000-0000-0000-000000000001").unwrap();
        let key = object_key(
            "REPEATERBOOK",
            "../../etc/passwd",
            &"a".repeat(64),
            now,
            upload_id,
        );
        assert!(key.contains(&upload_id.to_string()));
        assert!(key.starts_with("manual/REPEATERBOOK/2026-12-02/"));
        assert!(!key.contains(".."));
        assert!(!key.contains("etc/passwd"));
        assert!(key.ends_with("/passwd"));
    }

    #[tokio::test]
    async fn development_without_s3_uses_memory_and_production_fails() {
        let development = ManualImportStore::from_parts(
            crate::config::Environment::Development,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("development falls back to memory");
        development
            .put("manual/TEST/dev.csv", Bytes::from_static(b"a,b\n"))
            .await
            .unwrap();
        assert_eq!(
            development.get("manual/TEST/dev.csv").await.unwrap(),
            Bytes::from_static(b"a,b\n")
        );

        let production = ManualImportStore::from_parts(
            crate::config::Environment::Production,
            None,
            None,
            None,
            None,
            None,
        );
        assert!(production.is_err(), "production must fail without S3");
    }

    #[tokio::test]
    async fn in_memory_store_round_trips_and_deletes() {
        let store = ManualImportStore::in_memory();
        let key = "manual/TEST/2026-12-02/hash/file.csv";
        store
            .put(key, Bytes::from_static(b"a,b\n1,2\n"))
            .await
            .unwrap();
        assert_eq!(
            store.get(key).await.unwrap(),
            Bytes::from_static(b"a,b\n1,2\n")
        );
        store.delete(key).await.unwrap();
        assert!(store.get(key).await.is_err());
    }
}
