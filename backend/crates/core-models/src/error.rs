//! Typed parse and validation errors shared by the domain models.

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ParseError {
    #[error("empty input")]
    Empty,
    #[error("unknown {enum_name} value: {value}")]
    UnknownEnumValue {
        enum_name: &'static str,
        value: String,
    },
    #[error("invalid coordinate: {0}")]
    InvalidCoordinate(String),
    #[error("invalid frequency: {0}")]
    InvalidFrequency(String),
    #[error("ambiguous frequency list: {0}")]
    AmbiguousFrequencyList(String),
    #[error("invalid date: {0}")]
    InvalidDate(String),
    #[error("invalid packed DMS: {0}")]
    InvalidPackedDms(String),
    #[error("invalid emission code: {0}")]
    InvalidEmissionCode(String),
    #[error("invalid PUWG-92 point: {0}")]
    InvalidPuwg92(String),
    #[error("invalid number list: {0}")]
    InvalidNumberList(String),
    #[error("projection error: {0}")]
    Projection(String),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ValidationError {
    #[error("location is null but location_precision is {0}")]
    MissingLocationPrecision(crate::enums::LocationPrecision),
    #[error("valid_to is before valid_from")]
    InvalidValidityWindow,
    #[error("point_b_location requires link_group_key")]
    MissingLinkGroupKey,
    #[error("occurrence_count must be positive")]
    InvalidOccurrenceCount,
    #[error("freq_tx_hz must be positive")]
    InvalidTxFrequency,
    #[error("freq_rx_hz must be positive")]
    InvalidRxFrequency,
    #[error("bandwidth_hz must be positive")]
    InvalidBandwidth,
    #[error("band_min_hz must be <= band_max_hz")]
    InvalidBandRange,
}
