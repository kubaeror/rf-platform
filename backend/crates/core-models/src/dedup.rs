//! Deduplication of draft records observed more than once.
//!
//! A row is a duplicate only when both its business key and its row hash match
//! an earlier row. Rows that share a business key but differ in row hash are
//! updates, not duplicates, and are kept. The first draft in each group is
//! retained, and occurrence counts are summed with saturation.

use std::collections::HashMap;

use crate::enums::SourceType;
use crate::keys::{
    business_key, network_site_business_key, network_site_row_hash, source_row_hash,
    station_row_hash,
};
use crate::models::{NetworkSiteDraft, SourceDraft, StationDraft};

/// Collapses exact station duplicates, preserving first-occurrence order.
///
/// Duplicates are grouped by `(business_key, station_row_hash)`. The first
/// draft and its channel list are kept; occurrence counts are summed with
/// saturation.
pub fn deduplicate_stations(stations: Vec<StationDraft>) -> Vec<StationDraft> {
    let mut seen: HashMap<(String, String), usize> = HashMap::new();
    let mut output: Vec<StationDraft> = Vec::new();

    for station in stations {
        let key = (business_key(&station), station_row_hash(&station));
        match seen.get(&key) {
            Some(&position) => {
                let occurrence_count = output[position].occurrence_count;
                output[position].occurrence_count =
                    occurrence_count.saturating_add(station.occurrence_count);
            }
            None => {
                seen.insert(key, output.len());
                output.push(station);
            }
        }
    }

    output
}

/// Collapses exact source duplicates, preserving first-occurrence order.
///
/// Duplicates are grouped by
/// `(source_type, source_record_id, source_row_hash)`. The first draft is kept;
/// occurrence counts are summed with saturation.
pub fn deduplicate_sources(sources: Vec<SourceDraft>) -> Vec<SourceDraft> {
    let mut seen: HashMap<(SourceType, String, String), usize> = HashMap::new();
    let mut output: Vec<SourceDraft> = Vec::new();

    for source in sources {
        let key = (
            source.source_type,
            source.source_record_id.clone().unwrap_or_default(),
            source_row_hash(&source),
        );
        match seen.get(&key) {
            Some(&position) => {
                let occurrence_count = output[position].occurrence_count;
                output[position].occurrence_count =
                    occurrence_count.saturating_add(source.occurrence_count);
            }
            None => {
                seen.insert(key, output.len());
                output.push(source);
            }
        }
    }

    output
}

/// Collapses exact network-site duplicates, preserving first-occurrence order.
///
/// Duplicates are grouped by `(network_site_business_key, network_site_row_hash)`.
/// The first draft is kept. Network sites have no occurrence counter.
pub fn deduplicate_network_sites(sites: Vec<NetworkSiteDraft>) -> Vec<NetworkSiteDraft> {
    let mut seen: HashMap<(String, String), usize> = HashMap::new();
    let mut output: Vec<NetworkSiteDraft> = Vec::new();

    for site in sites {
        let key = (
            network_site_business_key(&site),
            network_site_row_hash(&site),
        );
        if seen.contains_key(&key) {
            continue;
        }
        seen.insert(key, output.len());
        output.push(site);
    }

    output
}
