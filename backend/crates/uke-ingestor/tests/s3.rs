//! Raw archive object-store tests backed by `object_store::memory::InMemory`.

use std::sync::Arc;

use bytes::Bytes;
use chrono::NaiveDate;
use object_store::memory::InMemory;
use uke_ingestor::Source;
use uke_ingestor::archive::sha256_hex;
use uke_ingestor::dane::Snapshot;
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
async fn get_raw_reports_missing_keys() {
    let store = RawStore::new(Arc::new(InMemory::new()));
    let error = store
        .get_raw("uke/RRL/1070/2026-09-30/missing.zip")
        .await
        .expect_err("missing object");

    assert!(matches!(error, uke_ingestor::IngestError::Storage(_)));
}
