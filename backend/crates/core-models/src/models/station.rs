//! Draft station and channel records staged for ingestion.
//!
//! Drafts mirror the foundation schema's `stations` and `station_channels`
//! tables but are not yet persisted: they carry an operator name instead of an
//! operator id, and keys and row hashes are computed later by the ingestor.
//! Source-only values with no foundation column stay in the source draft's raw
//! payload rather than becoming model fields.

use chrono::{DateTime, NaiveDate, Utc};

use crate::coords::Coordinate;
use crate::enums::{
    ChannelRole, DataQuality, LocationPrecision, Modulation, ModulationSource, Polarization,
    SourceType, StationKind, StationStatus,
};
use crate::error::ValidationError;

/// A station record staged for ingestion.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StationDraft {
    pub source_type: SourceType,
    pub source_record_id: Option<String>,
    pub permit_number: Option<String>,
    pub permit_status: Option<String>,
    pub operator_name: Option<String>,
    pub station_name: Option<String>,
    pub station_kind: StationKind,
    pub network_type: Option<String>,
    pub location: Option<Coordinate>,
    pub location_name: Option<String>,
    pub location_precision: LocationPrecision,
    pub teryt_code: Option<String>,
    pub coverage_radius_km: Option<f64>,
    pub point_b_location: Option<Coordinate>,
    pub link_group_key: Option<String>,
    pub link_length_km: Option<f64>,
    pub link_bearing_deg: Option<f64>,
    pub callsign: Option<String>,
    pub status: StationStatus,
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
    pub first_seen_snapshot: Option<NaiveDate>,
    pub last_seen_snapshot: Option<NaiveDate>,
    pub last_confirmed_at: Option<DateTime<Utc>>,
    pub data_quality: DataQuality,
    pub occurrence_count: u32,
    pub source_dataset: Option<String>,
    pub source_file: Option<String>,
    pub source_url: Option<String>,
    pub source_license: Option<String>,
    pub retrieved_at: Option<DateTime<Utc>>,
    pub channels: Vec<ChannelDraft>,
}

impl StationDraft {
    /// Creates a station draft with the foundation schema's default values.
    pub fn new(source_type: SourceType, station_kind: StationKind) -> Self {
        Self {
            source_type,
            source_record_id: None,
            permit_number: None,
            permit_status: None,
            operator_name: None,
            station_name: None,
            station_kind,
            network_type: None,
            location: None,
            location_name: None,
            location_precision: LocationPrecision::Unknown,
            teryt_code: None,
            coverage_radius_km: None,
            point_b_location: None,
            link_group_key: None,
            link_length_km: None,
            link_bearing_deg: None,
            callsign: None,
            status: StationStatus::Active,
            valid_from: None,
            valid_to: None,
            first_seen_snapshot: None,
            last_seen_snapshot: None,
            last_confirmed_at: None,
            data_quality: DataQuality::Unknown,
            occurrence_count: 1,
            source_dataset: None,
            source_file: None,
            source_url: None,
            source_license: None,
            retrieved_at: None,
            channels: vec![],
        }
    }

    /// Checks the station and its channels against the database constraints.
    ///
    /// Returns the first violation found, including the first invalid channel.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.location.is_none() && self.location_precision != LocationPrecision::Unknown {
            return Err(ValidationError::MissingLocationPrecision(
                self.location_precision,
            ));
        }
        if is_invalid_window(self.valid_from, self.valid_to) {
            return Err(ValidationError::InvalidValidityWindow);
        }
        if self.point_b_location.is_some()
            && self
                .link_group_key
                .as_deref()
                .is_none_or(|key| key.trim().is_empty())
        {
            return Err(ValidationError::MissingLinkGroupKey);
        }
        if self.occurrence_count == 0 {
            return Err(ValidationError::InvalidOccurrenceCount);
        }
        for channel in &self.channels {
            channel.validate()?;
        }
        Ok(())
    }
}

/// A frequency channel staged for ingestion as part of a station draft.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChannelDraft {
    pub freq_tx_hz: i64,
    pub freq_rx_hz: Option<i64>,
    pub bandwidth_hz: Option<i32>,
    pub emission_code: Option<String>,
    pub modulation: Modulation,
    pub is_digital: Option<bool>,
    pub modulation_source: ModulationSource,
    pub erp_dbw: Option<f64>,
    pub erp_watts: Option<f64>,
    pub eirp_dbm: Option<f64>,
    pub antenna_height_agl: Option<f64>,
    pub azimuth_deg: Option<f64>,
    pub elevation_deg: Option<f64>,
    pub antenna_gain_db: Option<f64>,
    pub polarization: Option<Polarization>,
    pub channel_role: ChannelRole,
    pub status: StationStatus,
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
    pub last_seen_snapshot: Option<NaiveDate>,
}

impl ChannelDraft {
    /// Creates a channel draft with the foundation schema's default values.
    pub fn new(freq_tx_hz: i64) -> Self {
        Self {
            freq_tx_hz,
            freq_rx_hz: None,
            bandwidth_hz: None,
            emission_code: None,
            modulation: Modulation::Unknown,
            is_digital: None,
            modulation_source: ModulationSource::None,
            erp_dbw: None,
            erp_watts: None,
            eirp_dbm: None,
            antenna_height_agl: None,
            azimuth_deg: None,
            elevation_deg: None,
            antenna_gain_db: None,
            polarization: None,
            channel_role: ChannelRole::Tx,
            status: StationStatus::Active,
            valid_from: None,
            valid_to: None,
            last_seen_snapshot: None,
        }
    }

    /// Checks the channel against the database constraints.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.freq_tx_hz <= 0 {
            return Err(ValidationError::InvalidTxFrequency);
        }
        if self.freq_rx_hz.is_some_and(|hz| hz <= 0) {
            return Err(ValidationError::InvalidRxFrequency);
        }
        if self.bandwidth_hz.is_some_and(|hz| hz <= 0) {
            return Err(ValidationError::InvalidBandwidth);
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
