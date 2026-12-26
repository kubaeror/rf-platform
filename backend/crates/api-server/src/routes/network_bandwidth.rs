//! Wave 7 current-only, source-gated network bandwidth analytics JSON endpoint.
//!
//! `GET /api/v1/analytics/network/bandwidth` is authenticated, rejects `as_of`
//! with the shared current-data message, validates ISO2 country, positive
//! `city_id`, year bounds, network kind, source allowlist and clamps `limit`
//! (only applied to measured performance) before calling
//! `db::network_bandwidth`. GET requests never require CSRF and JSON responses
//! stay `Cache-Control: no-store`.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::network_bandwidth;
use crate::error::ApiError;
use crate::models::{NetworkBandwidthAnalyticsResponse, NetworkBandwidthQuery};
use crate::routes::normalize;

use super::network_routes::{parse_country, reject_as_of};

const MIN_YEAR: i16 = 2000;
const MAX_YEAR: i16 = 2100;
const NETWORK_KIND_VALUES: &str = "FIXED, MOBILE, ALL";
const SOURCE_VALUES: &str =
    "PEERINGDB, WORLD_BANK_BANDWIDTH, ITU_DATAHUB_BANDWIDTH, MLAB_NDT, OOKLA_OPEN";

pub fn router() -> Router<AppState> {
    Router::new().route(
        "/api/v1/analytics/network/bandwidth",
        get(get_bandwidth_analytics),
    )
}

fn parse_network_kind(value: Option<String>) -> Result<Option<String>, ApiError> {
    match normalize(value) {
        Some(value) => match value.to_ascii_uppercase().as_str() {
            "FIXED" => Ok(Some("FIXED".to_string())),
            "MOBILE" => Ok(Some("MOBILE".to_string())),
            "ALL" => Ok(Some("ALL".to_string())),
            _ => Err(ApiError::bad_request(format!(
                "network_kind must be one of {NETWORK_KIND_VALUES}"
            ))),
        },
        None => Ok(None),
    }
}

fn parse_source(value: Option<String>) -> Result<Option<String>, ApiError> {
    match normalize(value) {
        Some(value) => match value.to_ascii_uppercase().as_str() {
            "PEERINGDB" => Ok(Some("PEERINGDB".to_string())),
            "WORLD_BANK_BANDWIDTH" => Ok(Some("WORLD_BANK_BANDWIDTH".to_string())),
            "ITU_DATAHUB_BANDWIDTH" => Ok(Some("ITU_DATAHUB_BANDWIDTH".to_string())),
            "MLAB_NDT" => Ok(Some("MLAB_NDT".to_string())),
            "OOKLA_OPEN" => Ok(Some("OOKLA_OPEN".to_string())),
            _ => Err(ApiError::bad_request(format!(
                "source must be one of {SOURCE_VALUES}"
            ))),
        },
        None => Ok(None),
    }
}

fn parse_year(value: Option<i16>) -> Result<Option<i16>, ApiError> {
    if let Some(year) = value
        && !(MIN_YEAR..=MAX_YEAR).contains(&year)
    {
        return Err(ApiError::bad_request(format!(
            "year must be between {MIN_YEAR} and {MAX_YEAR}"
        )));
    }
    Ok(value)
}

fn parse_city_id(value: Option<i64>) -> Result<Option<i64>, ApiError> {
    if let Some(city_id) = value
        && city_id <= 0
    {
        return Err(ApiError::bad_request("city_id must be positive"));
    }
    Ok(value)
}

pub async fn get_bandwidth_analytics(
    State(state): State<AppState>,
    Query(query): Query<NetworkBandwidthQuery>,
) -> Result<Json<NetworkBandwidthAnalyticsResponse>, ApiError> {
    reject_as_of(query.as_of)?;
    let country = parse_country(query.country)?;
    let city_id = parse_city_id(query.city_id)?;
    let source = parse_source(query.source)?;
    let network_kind = parse_network_kind(query.network_kind)?;
    let year = parse_year(query.year)?;
    let limit = i64::from(query.limit.unwrap_or(50).clamp(1, 200));

    Ok(Json(
        network_bandwidth::load_bandwidth_analytics(
            &state.db,
            country.as_deref(),
            city_id,
            source.as_deref(),
            network_kind.as_deref(),
            year,
            limit,
        )
        .await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bandwidth_validators_accept_allowlists_and_normalize_case() {
        assert_eq!(
            parse_network_kind(Some(" fixed ".to_string())).expect("valid"),
            Some("FIXED".to_string())
        );
        assert_eq!(
            parse_source(Some(" ookla_open ".to_string())).expect("valid"),
            Some("OOKLA_OPEN".to_string())
        );
        assert_eq!(parse_year(Some(2000)).expect("valid"), Some(2000));
        assert_eq!(parse_year(Some(2100)).expect("valid"), Some(2100));
        assert_eq!(parse_city_id(Some(1)).expect("valid"), Some(1));
        assert!(parse_network_kind(Some("SATELLITE".to_string())).is_err());
        assert!(parse_source(Some("TEST_PENDING".to_string())).is_err());
        assert!(parse_year(Some(1999)).is_err());
        assert!(parse_year(Some(2101)).is_err());
        assert!(parse_city_id(Some(0)).is_err());
        assert!(parse_city_id(Some(-5)).is_err());
    }
}
