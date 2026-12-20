//! Wave 7 current-only, source-gated facility energy/context detail and
//! facility-depth analytics JSON endpoints.
//!
//! `GET /api/infra/v1/network/facilities/{id}` and
//! `GET /api/v1/analytics/network/facility-depth` are authenticated, reject
//! `as_of` with the shared current-data message, validate ISO2 country and the
//! energy/context `metric` allowlist before calling
//! `db::network_facility_context`, never require CSRF for GET, and keep JSON
//! responses `Cache-Control: no-store` through the global middleware.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::network_facility_context::{self, FACILITY_METRICS};
use crate::error::ApiError;
use crate::models::{
    NetworkFacilityDepthAnalyticsQuery, NetworkFacilityDepthAnalyticsResponse,
    NetworkFacilityDetail, NetworkFacilityDetailQuery,
};
use crate::routes::normalize;

use super::network_routes::{parse_country, reject_as_of};

const FACILITY_METRIC_VALUES: [&str; 16] = [
    "IT_POWER_KW",
    "TOTAL_POWER_MW",
    "ENERGY_KWH_YEAR",
    "PUE",
    "WUE_L_PER_KWH",
    "ERF",
    "REF",
    "WATER_M3_YEAR",
    "RACK_COUNT",
    "OCCUPANCY_PCT",
    "TIER",
    "GRID_PROXIMITY",
    "WATER_RISK",
    "SOLAR_PVOUT",
    "WIND_POWER_DENSITY",
    "POWER_PLANT_PROXIMITY",
];

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/infra/v1/network/facilities/{id}",
            get(get_facility_detail),
        )
        .route(
            "/api/v1/analytics/network/facility-depth",
            get(get_facility_depth_analytics),
        )
}

fn parse_metric(value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };
    let canonical = value.to_ascii_uppercase();
    if FACILITY_METRIC_VALUES.contains(&canonical.as_str()) {
        Ok(Some(canonical))
    } else {
        Err(ApiError::bad_request(format!(
            "metric must be one of {FACILITY_METRICS}"
        )))
    }
}

pub async fn get_facility_detail(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<NetworkFacilityDetailQuery>,
) -> Result<Json<NetworkFacilityDetail>, ApiError> {
    reject_as_of(query.as_of)?;
    if id <= 0 {
        return Err(ApiError::bad_request("facility id must be positive"));
    }
    network_facility_context::load_facility_detail(&state.db, id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("facility not found"))
}

pub async fn get_facility_depth_analytics(
    State(state): State<AppState>,
    Query(query): Query<NetworkFacilityDepthAnalyticsQuery>,
) -> Result<Json<NetworkFacilityDepthAnalyticsResponse>, ApiError> {
    reject_as_of(query.as_of)?;
    let country = parse_country(query.country)?;
    let metric = parse_metric(query.metric)?;

    Ok(Json(
        network_facility_context::load_facility_depth_analytics(
            &state.db,
            country.as_deref(),
            metric.as_deref(),
        )
        .await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facility_context_validators_normalize_allowlists_and_reject_invalid() {
        assert_eq!(parse_metric(None).expect("absent"), None);
        assert_eq!(
            parse_metric(Some(" pue ".to_string())).expect("pue"),
            Some("PUE".to_string())
        );
        assert_eq!(
            parse_metric(Some("grid_proximity".to_string())).expect("grid"),
            Some("GRID_PROXIMITY".to_string())
        );
        assert_eq!(
            parse_metric(Some("POWER_PLANT_PROXIMITY".to_string())).expect("power"),
            Some("POWER_PLANT_PROXIMITY".to_string())
        );
        assert_eq!(parse_metric(Some("  ".to_string())).expect("blank"), None);
        for invalid in ["AVG", "EU_EED_DC_REPORTING", "RAW", "PUE,IT_POWER_KW"] {
            assert!(
                parse_metric(Some(invalid.to_string())).is_err(),
                "{invalid}"
            );
        }
    }
}
