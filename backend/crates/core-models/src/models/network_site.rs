//! Draft network-site records staged for ingestion.
//!
//! Drafts mirror the foundation schema's `network_sites` table but are not yet
//! persisted: they carry an operator name instead of an operator id, and keys
//! and row hashes are computed later by the ingestor. Cellular networks such as
//! GSM are modelled here rather than as stations.

use chrono::{DateTime, NaiveDate, Utc};

use crate::coords::Coordinate;
use crate::enums::{NetworkType, SiteCategory, SourceType, StationStatus};
use crate::error::ValidationError;

/// A network site staged for ingestion.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NetworkSiteDraft {
    pub source_type: SourceType,
    pub source_record_id: Option<String>,
    pub permit_number: Option<String>,
    pub operator_name: Option<String>,
    pub network_type: NetworkType,
    pub band_min_hz: Option<i64>,
    pub band_max_hz: Option<i64>,
    pub center_hz: Option<i64>,
    pub site_ref: Option<String>,
    pub location: Option<Coordinate>,
    pub location_name: Option<String>,
    pub teryt_code: Option<String>,
    pub site_category: SiteCategory,
    pub status: StationStatus,
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
    pub last_seen_snapshot: Option<NaiveDate>,
    pub source_dataset: Option<String>,
    pub source_file: Option<String>,
    pub source_url: Option<String>,
    pub source_license: Option<String>,
    pub retrieved_at: Option<DateTime<Utc>>,
}

impl NetworkSiteDraft {
    /// Creates a network-site draft with the foundation schema's default values.
    pub fn new(source_type: SourceType, network_type: NetworkType) -> Self {
        Self {
            source_type,
            source_record_id: None,
            permit_number: None,
            operator_name: None,
            network_type,
            band_min_hz: None,
            band_max_hz: None,
            center_hz: None,
            site_ref: None,
            location: None,
            location_name: None,
            teryt_code: None,
            site_category: SiteCategory::Bts,
            status: StationStatus::Active,
            valid_from: None,
            valid_to: None,
            last_seen_snapshot: None,
            source_dataset: None,
            source_file: None,
            source_url: None,
            source_license: None,
            retrieved_at: None,
        }
    }

    /// Checks the network site against the database constraints.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if matches!((self.band_min_hz, self.band_max_hz), (Some(min), Some(max)) if min > max) {
            return Err(ValidationError::InvalidBandRange);
        }
        if is_invalid_window(self.valid_from, self.valid_to) {
            return Err(ValidationError::InvalidValidityWindow);
        }
        Ok(())
    }
}

fn is_invalid_window(valid_from: Option<NaiveDate>, valid_to: Option<NaiveDate>) -> bool {
    matches!((valid_from, valid_to), (Some(from), Some(to)) if to < from)
}
