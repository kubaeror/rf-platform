//! Raw source records staged for ingestion.
//!
//! A source draft keeps the original payload alongside its provenance so the
//! ingestor can trace every derived model back to the record it came from.
//! Values that only exist in the source and have no foundation column stay in
//! `raw` instead of becoming model fields.

use chrono::{DateTime, Utc};

use crate::enums::SourceType;
use crate::error::ValidationError;

/// A source record staged for ingestion.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SourceDraft {
    pub source_type: SourceType,
    pub source_record_id: Option<String>,
    pub source_dataset: Option<String>,
    pub source_file: Option<String>,
    pub source_url: Option<String>,
    pub source_license: Option<String>,
    pub retrieved_at: Option<DateTime<Utc>>,
    pub raw: serde_json::Value,
    pub occurrence_count: u32,
}

impl SourceDraft {
    /// Creates a source draft with the foundation schema's default values.
    pub fn new(source_type: SourceType, raw: serde_json::Value) -> Self {
        Self {
            source_type,
            source_record_id: None,
            source_dataset: None,
            source_file: None,
            source_url: None,
            source_license: None,
            retrieved_at: None,
            raw,
            occurrence_count: 1,
        }
    }

    /// Checks the source against the database constraints.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.occurrence_count == 0 {
            return Err(ValidationError::InvalidOccurrenceCount);
        }
        Ok(())
    }
}
