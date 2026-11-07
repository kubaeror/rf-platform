//! Canonical keys and row hashes used to identify and deduplicate drafts.
//!
//! Every key and hash is the lowercase hexadecimal SHA-256 of a canonical
//! JSON array. The array holds optional strings in a fixed field order, so the
//! same logical record always produces the same digest regardless of source
//! formatting, key order, or channel ordering. Field order and normalization
//! are a stability contract: changing either re-keys every stored record.

use chrono::NaiveDate;
use sha2::{Digest, Sha256};

use crate::coords::Coordinate;
use crate::enums::LocationPrecision;
use crate::models::{
    ChannelDraft, NetworkSiteDraft, RegistryEntryDraft, SourceDraft, StationDraft,
};
use crate::text::{normalize_optional_callsign, normalize_optional_text};

/// Computes the station business key.
///
/// The key identifies a station across sources: source type, permit, name,
/// kind, callsign, location name, coordinates, coverage, and link group. The
/// source record id is only used when nothing else identifies the station.
pub fn business_key(station: &StationDraft) -> String {
    let permit = normalize_optional_text(station.permit_number.as_deref());
    let name = normalize_optional_text(station.station_name.as_deref());
    let callsign = normalize_optional_callsign(station.callsign.as_deref());
    let location_name = normalize_optional_text(station.location_name.as_deref());
    let link_group = normalize_optional_text(station.link_group_key.as_deref());
    let fallback = if permit.is_none()
        && name.is_none()
        && callsign.is_none()
        && location_name.is_none()
        && station.location.is_none()
        && link_group.is_none()
    {
        normalize_optional_text(station.source_record_id.as_deref())
    } else {
        None
    };
    // The link group identifies a radiolink station; endpoint coordinates only
    // describe the direction of the row and would split reversed rows. A city
    // centroid is an area reference, not a station site: excluding it keeps the
    // key stable when a previously unknown city-only row is geocoded, so the
    // first ingest after loading centroids is a MODIFIED update, not a new row.
    let (latitude_field, longitude_field) =
        if link_group.is_some() || station.location_precision == LocationPrecision::City {
            (None, None)
        } else {
            (latitude(station.location), longitude(station.location))
        };

    hash_fields(&[
        Some(station.source_type.to_string()),
        permit,
        name,
        Some(station.station_kind.to_string()),
        callsign,
        location_name,
        latitude_field,
        longitude_field,
        fixed(station.coverage_radius_km, 2),
        link_group,
        fallback,
    ])
}

/// Computes the channel business key from its technical identity.
pub fn channel_key(channel: &ChannelDraft) -> String {
    hash_fields(&[
        Some(channel.freq_tx_hz.to_string()),
        integer(channel.freq_rx_hz),
        integer(channel.bandwidth_hz),
        fixed(channel.azimuth_deg, 2),
        fixed(channel.antenna_height_agl, 2),
        channel.polarization.map(|value| value.to_string()),
        Some(channel.channel_role.to_string()),
    ])
}

/// Computes the station row hash.
///
/// The hash covers every persisted station field except provenance, seen
/// timestamps, occurrence count, and derived keys. Channel hashes are sorted
/// and appended so channel order does not affect the digest.
pub fn station_row_hash(station: &StationDraft) -> String {
    let link_group = normalize_optional_text(station.link_group_key.as_deref());
    // A radiolink row can report the same link in either direction. Canonical
    // endpoints make AB and BA rows hash identically while leaving non-link
    // stations untouched.
    let (location, point_b) = match (
        link_group.as_ref(),
        station.location,
        station.point_b_location,
    ) {
        (Some(_), Some(a), Some(b)) => {
            let (first, second) = canonical_link_endpoints(a, b);
            (Some(first), Some(second))
        }
        _ => (station.location, station.point_b_location),
    };

    let mut fields = vec![
        Some(station.source_type.to_string()),
        normalize_optional_text(station.source_record_id.as_deref()),
        normalize_optional_text(station.permit_number.as_deref()),
        normalize_optional_text(station.permit_status.as_deref()),
        normalize_optional_text(station.operator_name.as_deref()),
        normalize_optional_text(station.station_name.as_deref()),
        Some(station.station_kind.to_string()),
        normalize_optional_text(station.network_type.as_deref()),
        latitude(location),
        longitude(location),
        normalize_optional_text(station.location_name.as_deref()),
        Some(station.location_precision.to_string()),
        normalize_optional_text(station.teryt_code.as_deref()),
        fixed(station.coverage_radius_km, 2),
        latitude(point_b),
        longitude(point_b),
        link_group,
        fixed(station.link_length_km, 3),
        fixed(station.link_bearing_deg, 2),
        normalize_optional_callsign(station.callsign.as_deref()),
        Some(station.status.to_string()),
        date(station.valid_from),
        date(station.valid_to),
        Some(station.data_quality.to_string()),
    ];

    let mut channel_hashes: Vec<String> = station.channels.iter().map(channel_row_hash).collect();
    channel_hashes.sort();
    fields.extend(channel_hashes.into_iter().map(Some));

    hash_fields(&fields)
}

/// Computes the channel row hash.
///
/// Every persisted channel field participates except `last_seen_snapshot`.
pub fn channel_row_hash(channel: &ChannelDraft) -> String {
    hash_fields(&[
        Some(channel.freq_tx_hz.to_string()),
        integer(channel.freq_rx_hz),
        integer(channel.bandwidth_hz),
        emission_code(channel.emission_code.as_deref()),
        Some(channel.modulation.to_string()),
        boolean(channel.is_digital),
        Some(channel.modulation_source.to_string()),
        fixed(channel.erp_dbw, 2),
        fixed(channel.erp_watts, 2),
        fixed(channel.eirp_dbm, 2),
        fixed(channel.antenna_height_agl, 2),
        fixed(channel.azimuth_deg, 2),
        fixed(channel.elevation_deg, 2),
        fixed(channel.antenna_gain_db, 2),
        channel.polarization.map(|value| value.to_string()),
        Some(channel.channel_role.to_string()),
        Some(channel.status.to_string()),
        date(channel.valid_from),
        date(channel.valid_to),
    ])
}

/// Computes the hash of a raw source payload.
///
/// Only `raw` is hashed: provenance and occurrence count are deliberately
/// excluded so re-observing the same payload does not change its hash.
pub fn source_row_hash(source: &SourceDraft) -> String {
    let bytes = serde_json::to_vec(&source.raw).expect("source raw JSON is serializable");
    hex::encode(Sha256::digest(bytes))
}

/// Computes the network site business key.
///
/// The key distinguishes band assignments at the same permit/site/coordinates;
/// location name is excluded because it is descriptive, not identifying.
pub fn network_site_business_key(site: &NetworkSiteDraft) -> String {
    let permit = normalize_optional_text(site.permit_number.as_deref());
    let site_ref = normalize_optional_text(site.site_ref.as_deref());
    let fallback = if permit.is_none() && site_ref.is_none() && site.location.is_none() {
        normalize_optional_text(site.source_record_id.as_deref())
    } else {
        None
    };

    hash_fields(&[
        Some(site.source_type.to_string()),
        permit,
        Some(site.network_type.to_string()),
        integer(site.band_min_hz),
        integer(site.band_max_hz),
        site_ref,
        latitude(site.location),
        longitude(site.location),
        fallback,
    ])
}

/// Computes the network site row hash.
pub fn network_site_row_hash(site: &NetworkSiteDraft) -> String {
    hash_fields(&[
        Some(site.source_type.to_string()),
        normalize_optional_text(site.source_record_id.as_deref()),
        normalize_optional_text(site.permit_number.as_deref()),
        normalize_optional_text(site.operator_name.as_deref()),
        Some(site.network_type.to_string()),
        integer(site.band_min_hz),
        integer(site.band_max_hz),
        integer(site.center_hz),
        normalize_optional_text(site.site_ref.as_deref()),
        latitude(site.location),
        longitude(site.location),
        normalize_optional_text(site.location_name.as_deref()),
        normalize_optional_text(site.teryt_code.as_deref()),
        Some(site.status.to_string()),
        date(site.valid_from),
        date(site.valid_to),
    ])
}

/// Computes the registry entry business key.
///
/// The key identifies a registry row by its register identity: registry type,
/// permit, name, callsign, MMSI, ATIS, aircraft type, frequency band, location
/// name, and source type. Provenance and lifecycle state are excluded.
pub fn registry_entry_business_key(entry: &RegistryEntryDraft) -> String {
    registry_entry_fields(entry, false)
}

/// Computes the registry entry row hash.
///
/// The hash covers every business-key field plus the lifecycle status and
/// validity end date. Provenance fields are excluded.
pub fn registry_entry_row_hash(entry: &RegistryEntryDraft) -> String {
    registry_entry_fields(entry, true)
}

/// Hashes the registry entry fields, optionally appending lifecycle state.
fn registry_entry_fields(entry: &RegistryEntryDraft, include_state: bool) -> String {
    let mut fields = vec![
        Some(entry.registry_type.to_string()),
        normalize_optional_text(entry.permit_number.as_deref()),
        normalize_optional_text(entry.name.as_deref()),
        normalize_optional_callsign(entry.callsign.as_deref()),
        normalize_optional_text(entry.mmsi.as_deref()),
        normalize_optional_text(entry.atis.as_deref()),
        normalize_optional_text(entry.aircraft_type.as_deref()),
        integer(entry.frequency_min_hz),
        integer(entry.frequency_max_hz),
        normalize_optional_text(entry.location_name.as_deref()),
        Some(entry.source_type.to_string()),
    ];
    if include_state {
        fields.push(Some(entry.status.to_string()));
        fields.push(date(entry.valid_to));
    }
    hash_fields(&fields)
}

/// Orders a link's two endpoints canonically, lower-first by microdegrees.
///
/// The pair is ordered by rounded microdegree coordinates so the result is
/// independent of which endpoint is reported first. This is the public
/// contract shared by [`link_group_key`] and [`station_row_hash`].
pub fn canonical_link_endpoints(a: Coordinate, b: Coordinate) -> (Coordinate, Coordinate) {
    if microdegrees(a) <= microdegrees(b) {
        (a, b)
    } else {
        (b, a)
    }
}

/// Computes the link group key for a permit and its two endpoints.
///
/// Endpoints are ordered by rounded microdegree coordinates so the key is
/// independent of which endpoint is reported first.
pub fn link_group_key(permit: Option<&str>, a: Coordinate, b: Coordinate) -> String {
    let permit = normalize_optional_text(permit);
    let (first, second) = canonical_link_endpoints(a, b);

    hash_fields(&[
        permit,
        Some(fixed_value(first.lat(), 6)),
        Some(fixed_value(first.lon(), 6)),
        Some(fixed_value(second.lat(), 6)),
        Some(fixed_value(second.lon(), 6)),
    ])
}

/// Hashes a canonical field array as lowercase SHA-256 hex.
fn hash_fields(fields: &[Option<String>]) -> String {
    let bytes = serde_json::to_vec(fields).expect("canonical field arrays are serializable");
    hex::encode(Sha256::digest(bytes))
}

/// Formats a coordinate component at six decimal places.
fn latitude(coordinate: Option<Coordinate>) -> Option<String> {
    coordinate.map(|value| fixed_value(value.lat(), 6))
}

/// Formats a coordinate component at six decimal places.
fn longitude(coordinate: Option<Coordinate>) -> Option<String> {
    coordinate.map(|value| fixed_value(value.lon(), 6))
}

/// Rounds a coordinate to integer microdegrees for ordering.
fn microdegrees(coordinate: Coordinate) -> (i64, i64) {
    (
        (coordinate.lat() * 1_000_000.0).round() as i64,
        (coordinate.lon() * 1_000_000.0).round() as i64,
    )
}

/// Formats an optional number with a fixed number of decimal places.
fn fixed(value: Option<f64>, places: usize) -> Option<String> {
    value.map(|value| fixed_value(value, places))
}

/// Formats a number with a fixed number of decimal places.
///
/// Negative zero is rendered without its sign and non-finite values fall back
/// to Rust's `NaN`/`inf` spelling instead of panicking.
fn fixed_value(value: f64, places: usize) -> String {
    let mut formatted = format!("{value:.places$}");
    if formatted.starts_with('-') && formatted[1..].chars().all(|c| c == '0' || c == '.') {
        formatted.remove(0);
    }
    formatted
}

/// Formats an optional integer.
fn integer<T: ToString>(value: Option<T>) -> Option<String> {
    value.map(|value| value.to_string())
}

/// Formats an optional boolean.
fn boolean(value: Option<bool>) -> Option<String> {
    value.map(|value| value.to_string())
}

/// Formats an optional date as `YYYY-MM-DD`.
fn date(value: Option<NaiveDate>) -> Option<String> {
    value.map(|value| value.format("%Y-%m-%d").to_string())
}

/// Trims and uppercases an optional emission code, treating blank as absent.
fn emission_code(value: Option<&str>) -> Option<String> {
    value
        .map(|value| value.trim().to_ascii_uppercase())
        .filter(|value| !value.is_empty())
}
