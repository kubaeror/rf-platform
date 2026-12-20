//! Raw archive object-store tests backed by `object_store::memory::InMemory`.

use std::sync::Arc;

use bytes::Bytes;
use chrono::NaiveDate;
use object_store::memory::InMemory;
use uke_ingestor::Source;
use uke_ingestor::archive::sha256_hex;
use uke_ingestor::config::Config;
use uke_ingestor::dane::Snapshot;
use uke_ingestor::error::IngestError;
use uke_ingestor::s3::RawStore;

fn snapshot() -> Snapshot {
    Snapshot {
        source: Source::Rrl,
        dataset_id: "1070".to_string(),
        snapshot_date: NaiveDate::from_ymd_opt(2026, 9, 30).unwrap(),
        resource_url: "https://api.dane.gov.pl/resources/300/file".to_string(),
        filename: "1070-300.zip".to_string(),
        format: "zip".to_string(),
        title: "Wykaz pozwolen radiowych".to_string(),
        license: "CC BY 4.0".to_string(),
    }
}

#[tokio::test]
async fn put_raw_uses_expected_key_and_round_trips() {
    let store = RawStore::new(Arc::new(InMemory::new()));
    let snapshot = snapshot();
    let bytes = Bytes::from_static(b"raw archive bytes");
    let sha = sha256_hex(&bytes);

    let key = store
        .put_raw(&snapshot, bytes.clone())
        .await
        .expect("put raw");

    assert_eq!(key, format!("uke/RRL/1070/2026-09-30/{sha}-1070-300.zip"));
    assert_eq!(store.get_raw(&key).await.expect("get raw"), bytes);
}

#[tokio::test]
async fn manifest_contains_source_date_and_sha() {
    let store = RawStore::new(Arc::new(InMemory::new()));
    let snapshot = snapshot();
    let bytes = Bytes::from_static(b"raw archive bytes");
    let sha = sha256_hex(&bytes);

    let raw_key = store
        .put_raw(&snapshot, bytes.clone())
        .await
        .expect("put raw");
    let manifest_key = store
        .put_manifest(
            &snapshot,
            &raw_key,
            &sha,
            bytes.len() as u64,
            "application/zip",
        )
        .await
        .expect("put manifest");

    assert_eq!(manifest_key, format!("{raw_key}.manifest.json"));

    let manifest_bytes = store.get_raw(&manifest_key).await.expect("get manifest");
    let manifest: serde_json::Value =
        serde_json::from_slice(&manifest_bytes).expect("manifest is JSON");

    assert_eq!(manifest["source"], "RRL");
    assert_eq!(manifest["dataset_id"], "1070");
    assert_eq!(manifest["snapshot_date"], "2026-09-30");
    assert_eq!(manifest["sha256"], sha);
    assert_eq!(manifest["filename"], "1070-300.zip");
    assert_eq!(manifest["size"], bytes.len() as u64);
    assert_eq!(manifest["content_type"], "application/zip");
    assert_eq!(manifest["license"], "CC BY 4.0");
    assert_eq!(
        manifest["resource_url"],
        "https://api.dane.gov.pl/resources/300/file"
    );
    assert!(
        manifest["retrieved_at"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    );
}

#[tokio::test]
async fn filenames_are_sanitized_for_object_keys() {
    let store = RawStore::new(Arc::new(InMemory::new()));
    let mut snapshot = snapshot();
    snapshot.filename = "wykaz pozwolen/2026?.zip".to_string();
    let bytes = Bytes::from_static(b"bytes");
    let sha = sha256_hex(&bytes);

    let key = store.put_raw(&snapshot, bytes).await.expect("put raw");

    assert_eq!(
        key,
        format!("uke/RRL/1070/2026-09-30/{sha}-wykaz_pozwolen_2026_.zip")
    );
}

#[tokio::test]
async fn empty_filename_uses_file_placeholder() {
    let store = RawStore::new(Arc::new(InMemory::new()));
    let mut snapshot = snapshot();
    snapshot.filename = String::new();
    let bytes = Bytes::from_static(b"bytes");
    let sha = sha256_hex(&bytes);

    let key = store.put_raw(&snapshot, bytes).await.expect("put raw");

    assert_eq!(key, format!("uke/RRL/1070/2026-09-30/{sha}-file"));
}

#[tokio::test]
async fn only_special_characters_become_underscores() {
    let store = RawStore::new(Arc::new(InMemory::new()));
    let mut snapshot = snapshot();
    snapshot.filename = "?*<>|".to_string();
    let bytes = Bytes::from_static(b"bytes");
    let sha = sha256_hex(&bytes);

    let key = store.put_raw(&snapshot, bytes).await.expect("put raw");

    assert_eq!(key, format!("uke/RRL/1070/2026-09-30/{sha}-_____"));
}

#[tokio::test]
async fn traversal_filename_cannot_escape_the_key_prefix() {
    let store = RawStore::new(Arc::new(InMemory::new()));
    let mut snapshot = snapshot();
    snapshot.filename = "../../etc/passwd".to_string();
    let bytes = Bytes::from_static(b"bytes");
    let sha = sha256_hex(&bytes);

    let key = store.put_raw(&snapshot, bytes).await.expect("put raw");

    assert_eq!(
        key,
        format!("uke/RRL/1070/2026-09-30/{sha}-.._.._etc_passwd")
    );
    assert!(!key.contains('\\'));
    assert_eq!(key.split('/').count(), 5);
    assert!(!key.split('/').any(|segment| segment == ".."));
}

#[tokio::test]
async fn unicode_filename_is_sanitized_to_ascii() {
    let store = RawStore::new(Arc::new(InMemory::new()));
    let mut snapshot = snapshot();
    snapshot.filename = "wykaz-ń-łódź.zip".to_string();
    let bytes = Bytes::from_static(b"bytes");
    let sha = sha256_hex(&bytes);

    let key = store.put_raw(&snapshot, bytes).await.expect("put raw");

    assert_eq!(
        key,
        format!("uke/RRL/1070/2026-09-30/{sha}-wykaz-_-__d_.zip")
    );
    assert!(key.is_ascii());
    assert!(!key.contains('\\'));
}

const VALID_S3: [(&str, &str); 5] = [
    ("S3_BUCKET", "rf-raw"),
    ("S3_REGION", "us-east-1"),
    ("S3_ACCESS_KEY", "key"),
    ("S3_SECRET_KEY", "secret"),
    ("S3_ENDPOINT", "http://localhost:9000"),
];

fn s3_config(field: Option<&str>, value: Option<&str>) -> Config {
    Config::from_lookup(|key| {
        if Some(key) == field {
            return value.map(ToOwned::to_owned);
        }
        VALID_S3
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| (*value).to_string())
    })
    .expect("test configuration")
}

#[test]
fn missing_or_blank_s3_fields_name_the_missing_key() {
    for field in [
        "S3_BUCKET",
        "S3_REGION",
        "S3_ACCESS_KEY",
        "S3_SECRET_KEY",
        "S3_ENDPOINT",
    ] {
        for value in [None, Some("   ")] {
            let config = s3_config(Some(field), value);
            let error = RawStore::from_config(&config)
                .expect_err("missing S3 setting should not build a store");

            assert!(
                matches!(error, IngestError::Config(ref message) if message.contains(field)),
                "{field}={value:?} produced {error:?}"
            );
        }
    }
}

#[test]
fn malformed_endpoint_fails_url_parsing() {
    let config = s3_config(Some("S3_ENDPOINT"), Some("not a url"));
    let error = RawStore::from_config(&config).expect_err("invalid URL should not build a store");

    assert!(
        matches!(
            error,
            IngestError::Config(ref message)
                if message.contains("S3_ENDPOINT must be a valid URL")
        ),
        "malformed endpoint produced {error:?}"
    );
}

#[test]
fn non_http_endpoint_fails_scheme_check_and_names_the_scheme() {
    let config = s3_config(Some("S3_ENDPOINT"), Some("ftp://example.com"));
    let error =
        RawStore::from_config(&config).expect_err("non-http endpoint should not build a store");

    assert!(
        matches!(
            error,
            IngestError::Config(ref message)
                if message.contains("must use http or https") && message.contains("ftp")
        ),
        "ftp endpoint produced {error:?}"
    );
}

#[test]
fn endpoint_normalization_builds_without_panicking() {
    for endpoint in ["http://example.com/a b", "http://exämple.com"] {
        let config = s3_config(Some("S3_ENDPOINT"), Some(endpoint));

        RawStore::from_config(&config)
            .unwrap_or_else(|error| panic!("endpoint {endpoint:?} failed to build: {error:?}"));
    }
}

#[test]
fn normal_endpoint_is_accepted() {
    let config = s3_config(Some("S3_ENDPOINT"), Some("http://localhost:8333"));

    RawStore::from_config(&config).expect("normal http endpoint should build");
}

#[tokio::test]
async fn get_raw_reports_missing_keys() {
    let store = RawStore::new(Arc::new(InMemory::new()));
    let error = store
        .get_raw("uke/RRL/1070/2026-09-30/missing.zip")
        .await
        .expect_err("missing object");

    assert!(matches!(error, IngestError::Storage(_)));
}

#[tokio::test]
async fn put_raw_dedup_skips_existing_object_until_force() {
    let store = RawStore::new(Arc::new(InMemory::new()));
    let snapshot = snapshot();
    let bytes = Bytes::from_static(b"raw archive bytes");
    let sha = sha256_hex(&bytes);

    let first = store
        .put_raw_dedup(&snapshot, bytes.clone(), false)
        .await
        .expect("first put");
    assert!(first.written);
    assert_eq!(
        first.key,
        format!("uke/RRL/1070/2026-09-30/{sha}-1070-300.zip")
    );

    let second = store
        .put_raw_dedup(&snapshot, bytes.clone(), false)
        .await
        .expect("second put");
    assert!(
        !second.written,
        "existing content-addressed object needs no PUT"
    );
    assert_eq!(second.key, first.key);

    let forced = store
        .put_raw_dedup(&snapshot, bytes, true)
        .await
        .expect("forced put");
    assert!(forced.written, "--force must repeat the PUT");
    assert_eq!(forced.key, first.key);
}

#[tokio::test]
async fn put_manifest_dedup_skips_existing_manifest_until_force() {
    let store = RawStore::new(Arc::new(InMemory::new()));
    let snapshot = snapshot();
    let bytes = Bytes::from_static(b"raw archive bytes");
    let sha = sha256_hex(&bytes);
    let key = format!("uke/RRL/1070/2026-09-30/{sha}-1070-300.zip");

    let first = store
        .put_manifest_dedup(
            &snapshot,
            &key,
            &sha,
            bytes.len() as u64,
            "application/zip",
            false,
        )
        .await
        .expect("first manifest");
    assert_eq!(first, Some(format!("{key}.manifest.json")));

    let second = store
        .put_manifest_dedup(
            &snapshot,
            &key,
            &sha,
            bytes.len() as u64,
            "application/zip",
            false,
        )
        .await
        .expect("second manifest");
    assert_eq!(second, None, "existing manifest needs no second PUT");

    let forced = store
        .put_manifest_dedup(
            &snapshot,
            &key,
            &sha,
            bytes.len() as u64,
            "application/zip",
            true,
        )
        .await
        .expect("forced manifest");
    assert_eq!(forced, Some(format!("{key}.manifest.json")));
}
