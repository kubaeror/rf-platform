//! Raw archive handling: hashing and ZIP extraction.

use std::io::{Cursor, Read};

use bytes::Bytes;
use sha2::{Digest, Sha256};

use crate::dane::Snapshot;
use crate::error::{IngestError, Result};

/// SHA-256 digest of `bytes` as lowercase hexadecimal.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// One file extracted from a raw archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawFile {
    /// Entry name as stored in the archive (or the snapshot filename for a
    /// single-file payload).
    pub name: String,
    /// File contents.
    pub bytes: Bytes,
}

/// Raw bytes downloaded for a snapshot, together with their hash and the
/// files they contain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawArchive {
    /// Snapshot the bytes belong to.
    pub snapshot: Snapshot,
    /// Original downloaded bytes.
    pub bytes: Bytes,
    /// SHA-256 of [`RawArchive::bytes`].
    pub sha256: String,
    /// Extracted files in name order.
    pub files: Vec<RawFile>,
}

impl RawArchive {
    /// Hash `bytes` and extract the files they contain.
    ///
    /// ZIP payloads are unpacked in name order; any other payload is treated
    /// as a single file named after the snapshot. Empty payloads and ZIPs
    /// without file entries are rejected. ZIP entries whose declared or actual
    /// uncompressed size would exceed `max_uncompressed_bytes` are rejected
    /// before they are allocated, and a single-file payload larger than the
    /// limit is rejected as well.
    pub fn from_bytes(
        snapshot: &Snapshot,
        bytes: Bytes,
        max_uncompressed_bytes: u64,
    ) -> Result<Self> {
        if bytes.is_empty() {
            return Err(IngestError::Parse(format!(
                "archive for {} is empty",
                snapshot.filename
            )));
        }

        let sha256 = sha256_hex(&bytes);
        let files = if is_zip(&bytes) {
            extract_zip(&bytes, max_uncompressed_bytes)?
        } else {
            let size = bytes.len() as u64;
            if size > max_uncompressed_bytes {
                return Err(IngestError::Parse(format!(
                    "payload for {} is {size} bytes, over the {max_uncompressed_bytes} byte uncompressed limit",
                    snapshot.filename
                )));
            }
            vec![single_file(snapshot, bytes.clone())]
        };

        if files.is_empty() {
            return Err(IngestError::Parse(format!(
                "archive for {} contains no files",
                snapshot.filename
            )));
        }

        Ok(Self {
            snapshot: snapshot.clone(),
            bytes,
            sha256,
            files,
        })
    }
}

/// Extract every non-directory entry from a ZIP payload, sorted by name.
///
/// The declared size of each entry and the running uncompressed total are
/// checked against `max_uncompressed_bytes` before memory is allocated. The
/// reader is also capped so a lying ZIP header cannot exceed the remaining
/// budget.
pub fn extract_zip(bytes: &[u8], max_uncompressed_bytes: u64) -> Result<Vec<RawFile>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| IngestError::Parse(format!("invalid ZIP archive: {error}")))?;

    // A hostile ZIP can declare a huge number of entries; reserve only a
    // bounded amount up front and let the vector grow with real files.
    let mut files = Vec::with_capacity(archive.len().min(1024));
    let mut total_uncompressed: u64 = 0;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|error| {
            IngestError::Parse(format!("failed to read ZIP entry {index}: {error}"))
        })?;

        if entry.is_dir() {
            continue;
        }

        let name = entry
            .name()
            .map_err(|error| IngestError::Parse(format!("invalid ZIP entry name: {error}")))?
            .into_owned();
        let entry_size = entry.size();
        if entry_size > max_uncompressed_bytes {
            return Err(IngestError::Parse(format!(
                "ZIP entry {name} is {entry_size} bytes, over the {max_uncompressed_bytes} byte uncompressed limit"
            )));
        }
        let remaining = max_uncompressed_bytes - total_uncompressed;
        if entry_size > remaining {
            return Err(IngestError::Parse(format!(
                "ZIP entry {name} would grow the uncompressed archive to {} bytes, over the {max_uncompressed_bytes} byte limit",
                total_uncompressed + entry_size
            )));
        }

        // Bound the allocation and the read itself; a malformed header may
        // declare less than the entry actually expands to.
        let capacity = entry_size.min(64 * 1024) as usize;
        let mut contents = Vec::with_capacity(capacity);
        (&mut entry)
            .take(remaining.saturating_add(1))
            .read_to_end(&mut contents)
            .map_err(|error| {
                IngestError::Parse(format!("failed to read ZIP entry {name}: {error}"))
            })?;

        let actual_size = contents.len() as u64;
        if actual_size > remaining {
            return Err(IngestError::Parse(format!(
                "ZIP entry {name} expands to {actual_size} bytes, over the remaining {remaining} byte uncompressed limit"
            )));
        }
        total_uncompressed += actual_size;

        files.push(RawFile {
            name,
            bytes: Bytes::from(contents),
        });
    }

    files.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(files)
}

/// Treat a non-ZIP payload as a single file named after the snapshot.
pub fn single_file(snapshot: &Snapshot, bytes: Bytes) -> RawFile {
    RawFile {
        name: snapshot.filename.clone(),
        bytes,
    }
}

fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
        || bytes.starts_with(b"PK\x05\x06")
        || bytes.starts_with(b"PK\x07\x08")
}
