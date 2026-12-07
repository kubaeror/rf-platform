//! Phase C10a GIOŚ air-quality JSON endpoints.
//!
//! Every route is authenticated. The environment tables are read-only here;
//! the `gios-air-quality` worker owns ingestion. A disabled or licence-pending
//! source exposes no stations. Partial data is normal: a station without an
//! overall AQI returns null AQI fields, and missing sub-indices stay null.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;
use uuid::Uuid;

use crate::AppState;
use crate::db::environment::{self, AirQualityStationFilters};
use crate::error::ApiError;
use crate::models::{
    AirQualityStationQuery, EnvironmentStation, EnvironmentStationDetail, EnvironmentSummary, Page,
};
use crate::routes::{normalize, pagination};

use super::live::parse_bbox;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/environment/air-quality/summary", get(summary))
        .route(
            "/api/v1/environment/air-quality/stations",
            get(list_stations),
        )
        .route(
            "/api/v1/environment/air-quality/stations/{id}",
            get(station_detail),
        )
}

/// Station count, worst/mean AQI, freshness, and source licence metadata.
pub async fn summary(State(state): State<AppState>) -> Result<Json<EnvironmentSummary>, ApiError> {
    Ok(Json(environment::summary(&state.db).await?))
}

/// Visible stations with current overall AQI, search, bbox, and AQI filters.
pub async fn list_stations(
    State(state): State<AppState>,
    Query(query): Query<AirQualityStationQuery>,
) -> Result<Json<Page<EnvironmentStation>>, ApiError> {
    let filters = AirQualityStationFilters {
        q: normalize(query.q),
        bbox: parse_bbox(query.bbox.as_deref())?,
        aqi: parse_aqi(query.aqi)?,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        environment::list_stations(&state.db, &filters, page).await?,
    ))
}

/// One station with every current variable and pollutant sub-index.
pub async fn station_detail(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<EnvironmentStationDetail>, ApiError> {
    environment::get_station(&state.db, id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("air quality station not found"))
}

fn parse_aqi(value: Option<u32>) -> Result<Option<f64>, ApiError> {
    match value {
        Some(aqi) if aqi <= 5 => Ok(Some(f64::from(aqi))),
        Some(_) => Err(ApiError::bad_request(
            "aqi must be an integer between 0 and 5",
        )),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aqi_filter_accepts_the_gios_zero_to_five_scale() {
        assert_eq!(parse_aqi(None).expect("absent"), None);
        assert_eq!(parse_aqi(Some(0)).expect("zero"), Some(0.0));
        assert_eq!(parse_aqi(Some(5)).expect("five"), Some(5.0));
        assert!(parse_aqi(Some(6)).is_err());
    }
}
