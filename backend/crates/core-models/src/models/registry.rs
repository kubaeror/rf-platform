//! Draft registry entries staged for ingestion.
//!
//! A registry draft mirrors the foundation schema's `registry_entries` table:
//! non-station reference data such as maritime, aviation, radiolocation, and
//! radionavigation register rows. Keys and row hashes are computed later by the
//! ingestor; there is no raw payload column, so source-only values stay in the
//! corresponding source draft.

use chrono::{DateTime, NaiveDate, Utc};

use crate::enums::{RegistryType, SourceType, StationStatus};
use crate::error::ValidationError;

/// A registry entry staged for ingestion.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RegistryEntryDraft {
    pub registry_type: RegistryType,
    pub permit_number: Option<String>,
    pub name: Option<String>,
    pub callsign: Option<String>,
    pub mmsi: Option<String>,
    pub atis: Option<String>,
    pub aircraft_type: Option<String>,
    pub frequency_min_hz: Option<i64>,
    pub frequency_max_hz: Option<i64>,
    pub location_name: Option<String>,
    pub status: StationStatus,
    pub valid_to: Option<NaiveDate>,
    pub source_type: SourceType,
    pub source_dataset: Option<String>,
    pub source_file: Option<String>,
    pub source_url: Option<String>,
    pub source_license: Option<String>,
    pub retrieved_at: Option<DateTime<Utc>>,
}

impl RegistryEntryDraft {
    /// Creates a registry entry draft with the foundation schema's defaults.
    pub fn new(registry_type: RegistryType, source_type: SourceType) -> Self {
        Self {
            registry_type,
            permit_number: None,
            name: None,
            callsign: None,
            mmsi: None,
            atis: None,
            aircraft_type: None,
            frequency_min_hz: None,
            frequency_max_hz: None,
            location_name: None,
            status: StationStatus::Active,
            valid_to: None,
            source_type,
            source_dataset: None,
            source_file: None,
            source_url: None,
            source_license: None,
            retrieved_at: None,
        }
    }

    /// Checks the registry entry against the database constraints.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if let (Some(min), Some(max)) = (self.frequency_min_hz, self.frequency_max_hz)
            && min > max
        {
            return Err(ValidationError::InvalidBandRange);
        }
        Ok(())
    }
}
