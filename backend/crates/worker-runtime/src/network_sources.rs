//! Shared source-gate and country-allowlist helpers for network importers.
//!
//! All network import paths use one gate ordering: a source must exist, have an
//! `approved` licence, be enabled, and carry recorded consent evidence when
//! `consent_required=true`. The closed 50-country seed list is shared by the
//! offline parsers; DB-backed imports additionally verify `geo_countries.in_scope`.

use anyhow::Result;
use chrono::NaiveDate;
use sqlx::PgPool;

/// Closed `geo_countries` seed codes (migration 0061).
pub const SUPPORTED_COUNTRY_CODES: [&str; 50] = [
    "AD", "AL", "AT", "AX", "BA", "BE", "BG", "BY", "CH", "CY", "CZ", "DE", "DK", "EE", "ES", "FI",
    "FO", "FR", "GB", "GG", "GI", "GR", "HR", "HU", "IE", "IM", "IS", "IT", "JE", "LI", "LT", "LU",
    "LV", "MC", "MD", "ME", "MK", "MT", "NL", "NO", "PL", "PT", "RO", "RS", "SE", "SI", "SK", "SM",
    "UA", "VA",
];

pub fn is_supported_country_code(value: &str) -> bool {
    SUPPORTED_COUNTRY_CODES.contains(&value)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceGateState {
    Approved,
    Pending,
    Disabled,
    Rejected,
    Missing,
}

type SourceGateRow = (bool, String, bool, Option<String>, Option<NaiveDate>);

/// Single source-gate implementation shared by all network importers.
///
/// Ordering is canonical: missing -> licence (`rejected` / non-approved
/// `pending`) -> disabled -> missing consent (`pending`) -> approved.
pub async fn check_source_gate_state(pool: &PgPool, source_key: &str) -> Result<SourceGateState> {
    let row: Option<SourceGateRow> = sqlx::query_as(
        "SELECT enabled, license_status, consent_required, consent_reference, consent_date
         FROM source_catalog
         WHERE key = $1",
    )
    .bind(source_key)
    .fetch_optional(pool)
    .await?;
    let Some((enabled, license_status, consent_required, consent_reference, consent_date)) = row
    else {
        return Ok(SourceGateState::Missing);
    };
    match license_status.as_str() {
        "approved" => {}
        "rejected" => return Ok(SourceGateState::Rejected),
        _ => return Ok(SourceGateState::Pending),
    }
    if !enabled {
        return Ok(SourceGateState::Disabled);
    }
    if consent_required {
        let has_reference = consent_reference
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty());
        if !has_reference || consent_date.is_none() {
            return Ok(SourceGateState::Pending);
        }
    }
    Ok(SourceGateState::Approved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn country_allowlist_is_the_closed_unique_seed_set() {
        let unique: HashSet<&str> = SUPPORTED_COUNTRY_CODES.into_iter().collect();
        assert_eq!(SUPPORTED_COUNTRY_CODES.len(), 50);
        assert_eq!(unique.len(), 50);
        assert!(is_supported_country_code("PL"));
        assert!(!is_supported_country_code("US"));
        assert!(!is_supported_country_code("ZZ"));
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn gate_ordering_is_consistent_across_all_network_importers(pool: PgPool) {
        use crate::network_perf::check_perf_source_gate;
        use crate::network_refs::{SourceGate, check_source_gate};
        use crate::network_routes_import::check_route_source_gate;
        use crate::network_routing::check_routing_source_gate;

        assert_eq!(
            check_source_gate_state(&pool, "OPEN_FIBRE_DATA")
                .await
                .unwrap(),
            SourceGateState::Pending
        );
        assert_eq!(
            check_route_source_gate(&pool, "OPEN_FIBRE_DATA")
                .await
                .unwrap(),
            SourceGateState::Pending
        );
        assert_eq!(
            check_perf_source_gate(&pool, "OPEN_FIBRE_DATA")
                .await
                .unwrap(),
            SourceGateState::Pending
        );
        assert_eq!(
            check_source_gate(&pool, "OPEN_FIBRE_DATA").await.unwrap(),
            SourceGate::Pending
        );
        assert_eq!(
            check_routing_source_gate(&pool, "OPEN_FIBRE_DATA")
                .await
                .unwrap(),
            SourceGate::Pending
        );

        sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'OSM'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            check_source_gate_state(&pool, "OSM").await.unwrap(),
            SourceGateState::Disabled
        );
        assert_eq!(
            check_source_gate(&pool, "OSM").await.unwrap(),
            SourceGate::Disabled
        );
        assert_eq!(
            check_perf_source_gate(&pool, "OSM").await.unwrap(),
            SourceGateState::Disabled
        );
        assert_eq!(
            check_source_gate_state(&pool, "NO_SUCH_NETWORK_SOURCE")
                .await
                .unwrap(),
            SourceGateState::Missing
        );
        assert_eq!(
            check_source_gate(&pool, "NO_SUCH_NETWORK_SOURCE")
                .await
                .unwrap(),
            SourceGate::NotFound
        );
    }
}
