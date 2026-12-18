//! Phase C14b canonical BTS JSON endpoints.
//!
//! `/api/v1/bts` is authenticated and current-only. It requires a bbox, orders
//! by `site_key` for deterministic pagination, and derives its effective match
//! state and per-source licence entries from visible members. A disabled
//! `BTS_MATCH` source answers with an empty page and `source_enabled=false`;
//! the detail route 404s. `raw` is never selected.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;

use core_models::enums::NetworkType;

use crate::AppState;
use crate::db::bts::{self, BtsFilters, BtsSourceFilter};
use crate::error::ApiError;
use crate::models::{BtsDetailQuery, BtsListResponse, BtsQuery, BtsSiteDetail};
use crate::routes::{normalize, pagination};

use super::live::parse_bbox;

/// Operator keys accepted by the `operator` filter.
const OPERATOR_KEYS: [&str; 5] = ["plus", "t-mobile", "orange", "play", "unknown"];

/// Derived status values accepted by the `status` filter.
const STATUS_VALUES: [&str; 5] = ["ACTIVE", "EXPIRED", "CONFIRMED_DEAD", "OBSERVED", "UNKNOWN"];

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/bts", get(list_bts_sites))
        .route("/api/v1/bts/{site_key}", get(get_bts_site))
}

/// Canonical BTS sites inside the required bbox.
pub async fn list_bts_sites(
    State(state): State<AppState>,
    Query(query): Query<BtsQuery>,
) -> Result<Json<BtsListResponse>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;

    let bbox = parse_bbox(query.bbox.as_deref())?
        .ok_or_else(|| ApiError::bad_request("bbox is required"))?;
    if bbox.min_lat <= -85.0 || bbox.max_lat >= 85.0 {
        return Err(ApiError::bad_request("bbox latitude span is too large"));
    }

    let filters = BtsFilters {
        bbox: Some(bbox),
        q: normalize(query.q),
        operator: parse_operator(query.operator)?,
        network_type: parse_network_type(query.network_type)?,
        status: parse_status_filter(query.status)?,
        source: parse_source_filter(query.source)?,
        site_key: None,
        rank_by_relevance: false,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(bts::list_bts_sites(&state.db, &filters, page).await?))
}

/// One canonical BTS site plus its visible provenance.
pub async fn get_bts_site(
    State(state): State<AppState>,
    Path(site_key): Path<String>,
    Query(query): Query<BtsDetailQuery>,
) -> Result<Json<BtsSiteDetail>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;

    bts::get_bts_site(&state.db, &site_key)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("BTS site not found"))
}

/// `all` (or an absent value), `uke`, `opencellid`, `matched`, `ambiguous`.
fn parse_source_filter(value: Option<String>) -> Result<BtsSourceFilter, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(BtsSourceFilter::All);
    };

    match value.to_ascii_lowercase().as_str() {
        "all" => Ok(BtsSourceFilter::All),
        "uke" => Ok(BtsSourceFilter::Uke),
        "opencellid" => Ok(BtsSourceFilter::OpenCellId),
        "matched" => Ok(BtsSourceFilter::Matched),
        "ambiguous" => Ok(BtsSourceFilter::Ambiguous),
        _ => Err(ApiError::bad_request(
            "source must be one of all, uke, opencellid, matched, ambiguous",
        )),
    }
}

/// Validates an operator key and returns its canonical lower-case spelling.
fn parse_operator(value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };

    let key = value.to_ascii_lowercase();
    if OPERATOR_KEYS.contains(&key.as_str()) {
        Ok(Some(key))
    } else {
        Err(ApiError::bad_request(format!(
            "operator must be one of {}",
            OPERATOR_KEYS.join(", ")
        )))
    }
}

/// Validates a `NetworkType` wire value and returns its canonical spelling.
fn parse_network_type(value: Option<String>) -> Result<Option<&'static str>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };

    value
        .parse::<NetworkType>()
        .map(|network_type| Some(network_type.as_str()))
        .map_err(|_| {
            ApiError::bad_request(format!(
                "network_type must be one of {}",
                NetworkType::ALL
                    .iter()
                    .map(|network_type| network_type.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        })
}

/// Validates a derived status value and returns its canonical spelling.
fn parse_status_filter(value: Option<String>) -> Result<Option<&'static str>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };

    let status = value.to_ascii_uppercase();
    STATUS_VALUES
        .iter()
        .copied()
        .find(|candidate| *candidate == status)
        .map(Some)
        .ok_or_else(|| {
            ApiError::bad_request(format!(
                "status must be one of {}",
                STATUS_VALUES.join(", ")
            ))
        })
}

/// Current-state endpoints do not support time travel.
fn reject_as_of(as_of: Option<&str>) -> Result<(), ApiError> {
    if as_of.is_some() {
        return Err(ApiError::bad_request(
            "as_of is not supported for current data",
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{parse_network_type, parse_operator, parse_source_filter, parse_status_filter};
    use crate::db::bts::BtsSourceFilter;

    #[test]
    fn source_filter_accepts_the_documented_values() {
        assert_eq!(
            parse_source_filter(None).expect("default"),
            BtsSourceFilter::All
        );
        assert_eq!(
            parse_source_filter(Some("UKE".to_string())).expect("uke"),
            BtsSourceFilter::Uke
        );
        assert_eq!(
            parse_source_filter(Some("opencellid".to_string())).expect("cells"),
            BtsSourceFilter::OpenCellId
        );
        assert!(parse_source_filter(Some("wifi".to_string())).is_err());
    }

    #[test]
    fn operator_filter_is_lower_case_and_allowlisted() {
        assert_eq!(
            parse_operator(Some(" ORANGE ".to_string())).expect("orange"),
            Some("orange".to_string())
        );
        assert_eq!(parse_operator(None).expect("absent"), None);
        assert!(parse_operator(Some("nokia".to_string())).is_err());
    }

    #[test]
    fn network_type_filter_uses_the_domain_wire_values() {
        assert_eq!(
            parse_network_type(Some("lte".to_string())).expect("lte"),
            Some("LTE")
        );
        assert_eq!(
            parse_network_type(Some("gsm-r".to_string())).expect("gsm-r"),
            Some("GSM-R")
        );
        assert!(parse_network_type(Some("wifi".to_string())).is_err());
    }

    #[test]
    fn status_filter_is_case_insensitive_and_allowlisted() {
        assert_eq!(
            parse_status_filter(Some("observed".to_string())).expect("observed"),
            Some("OBSERVED")
        );
        assert_eq!(
            parse_status_filter(Some("confirmed_dead".to_string())).expect("dead"),
            Some("CONFIRMED_DEAD")
        );
        assert!(parse_status_filter(Some("dead".to_string())).is_err());
    }
}
