//! Raw archive extraction tests.
//!
//! ZIP payloads are built in memory so the tests stay hermetic.

use std::io::{Cursor, Write};

use bytes::Bytes;
use chrono::NaiveDate;
use uke_ingestor::archive::{RawArchive, sha256_hex};
use uke_ingestor::dane::Snapshot;
use uke_ingestor::{IngestError, Source};

fn snapshot(filename: &str, format: &str) -> Snapshot {
    Snapshot {
        source: Source::Rrl,
        dataset_id: "1070".to_string(),
        snapshot_date: NaiveDate::from_ymd_opt(2026, 9, 30).unwrap(),
        resource_url: "https://api.dane.gov.pl/resources/300/file".to_string(),
        filename: filename.to_string(),
        format: format.to_string(),
        title: "Wykaz pozwolen radiowych".to_string(),
        license: "CC BY 4.0".to_string(),
    }
}

fn zip_bytes(entries: &[(&str, &[u8])]) -> Bytes {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, contents) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(contents).unwrap();
        }
        writer.finish().unwrap();
    }
    Bytes::from(cursor.into_inner())
}

#[test]
fn zip_yields_files_in_name_order() {
    let bytes = zip_bytes(&[("b.csv", b"second"), ("a.csv", b"first")]);
    let archive = RawArchive::from_bytes(&snapshot("1070-300.zip", "zip"), bytes.clone(), u64::MAX)
        .expect("extract archive");

    assert_eq!(archive.sha256, sha256_hex(&bytes));
    assert_eq!(archive.bytes, bytes);
    assert_eq!(archive.files.len(), 2);
    assert_eq!(archive.files[0].name, "a.csv");
    assert_eq!(archive.files[0].bytes, Bytes::from_static(b"first"));
    assert_eq!(archive.files[1].name, "b.csv");
    assert_eq!(archive.files[1].bytes, Bytes::from_static(b"second"));
}

#[test]
fn zip_ignores_directory_entries() {
    let bytes = zip_bytes(&[("dir/", b""), ("dir/a.csv", b"first")]);
    let archive = RawArchive::from_bytes(&snapshot("1070-300.zip", "zip"), bytes, u64::MAX)
        .expect("extract archive");

    assert_eq!(archive.files.len(), 1);
    assert_eq!(archive.files[0].name, "dir/a.csv");
}

#[test]
fn single_csv_is_named_from_snapshot() {
    let bytes = Bytes::from_static(b"name,frequency\nRRL-1,100.0\n");
    let archive = RawArchive::from_bytes(&snapshot("1070-300.csv", "csv"), bytes.clone(), u64::MAX)
        .expect("single file archive");

    assert_eq!(archive.sha256, sha256_hex(&bytes));
    assert_eq!(archive.files.len(), 1);
    assert_eq!(archive.files[0].name, "1070-300.csv");
    assert_eq!(archive.files[0].bytes, bytes);
}

#[test]
fn empty_archive_is_rejected() {
    let error = RawArchive::from_bytes(&snapshot("1070-300.zip", "zip"), Bytes::new(), u64::MAX)
        .expect_err("empty archive");

    assert!(matches!(error, IngestError::Parse(_)));
}

#[test]
fn zip_without_files_is_rejected() {
    let bytes = zip_bytes(&[]);
    let error = RawArchive::from_bytes(&snapshot("1070-300.zip", "zip"), bytes, u64::MAX)
        .expect_err("empty zip");

    assert!(matches!(error, IngestError::Parse(_)));
}

#[test]
fn archive_rejects_zip_entry_over_limit() {
    let payload = vec![0u8; 1024 * 1024];
    let bytes = zip_bytes(&[("big.csv", &payload)]);

    let error = RawArchive::from_bytes(&snapshot("1070-300.zip", "zip"), bytes, 1024)
        .expect_err("entry over the uncompressed limit must fail");

    assert!(matches!(error, IngestError::Parse(message) if message.contains("limit")));
}

#[test]
fn single_file_at_uncompressed_limit_is_accepted() {
    let bytes = Bytes::from(vec![b'x'; 1024]);
    let archive = RawArchive::from_bytes(&snapshot("1070-300.csv", "csv"), bytes.clone(), 1024)
        .expect("a single file exactly at the uncompressed limit must be accepted");

    assert_eq!(archive.files.len(), 1);
    assert_eq!(archive.files[0].bytes.len(), 1024);
}

#[test]
fn single_file_over_uncompressed_limit_is_rejected() {
    let bytes = Bytes::from(vec![b'x'; 1025]);
    let error = RawArchive::from_bytes(&snapshot("1070-300.csv", "csv"), bytes, 1024)
        .expect_err("a single file over the uncompressed limit must fail");

    assert!(matches!(error, IngestError::Parse(message) if message.contains("limit")));
}

#[test]
fn zip_entry_at_uncompressed_limit_is_accepted() {
    let payload = vec![0u8; 1024];
    let bytes = zip_bytes(&[("exact.csv", &payload)]);
    let archive = RawArchive::from_bytes(&snapshot("1070-300.zip", "zip"), bytes, 1024)
        .expect("a ZIP entry exactly at the uncompressed limit must be accepted");

    assert_eq!(archive.files.len(), 1);
    assert_eq!(archive.files[0].bytes.len(), 1024);
}

#[test]
fn archive_accepts_total_uncompressed_at_limit() {
    let first = vec![0u8; 512];
    let second = vec![0u8; 512];
    let bytes = zip_bytes(&[("a.csv", &first), ("b.csv", &second)]);
    let archive = RawArchive::from_bytes(&snapshot("1070-300.zip", "zip"), bytes, 1024)
        .expect("a total exactly at the uncompressed limit must be accepted");

    assert_eq!(archive.files.len(), 2);
    assert_eq!(
        archive
            .files
            .iter()
            .map(|file| file.bytes.len())
            .sum::<usize>(),
        1024
    );
}

#[test]
fn archive_rejects_total_uncompressed_over_limit() {
    let first = vec![0u8; 700];
    let second = vec![0u8; 700];
    let bytes = zip_bytes(&[("a.csv", &first), ("b.csv", &second)]);

    let error = RawArchive::from_bytes(&snapshot("1070-300.zip", "zip"), bytes, 1024)
        .expect_err("combined uncompressed size over the limit must fail");

    assert!(matches!(error, IngestError::Parse(message) if message.contains("limit")));
}

#[test]
fn sha256_hex_matches_known_digest() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}
