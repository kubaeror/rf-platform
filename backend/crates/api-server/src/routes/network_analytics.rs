//! Wave 6 gated Europe network analytics JSON endpoint.
//!
//! `GET /api/v1/analytics/network` is authenticated, current-only, and
//! source-gated in the database layer. The handler rejects `as_of` with the
//! shared current-data message and validates the optional ISO2 `country` and
//! `traffic_class` filters before calling `db::network_analytics`. GET requests
//! never require CSRF and JSON responses stay `Cache-Control: no-store`.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::network::{TRAFFIC_CLASS_VALUES, canonical_traffic_class};
use crate::db::network_analytics;
use crate::error::ApiError;
use crate::models::{NetworkAnalyticsQuery, NetworkAnalyticsResponse};
use crate::routes::normalize;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/analytics/network", get(get_network_analytics))
}

fn reject_as_of(as_of: Option<String>) -> Result<(), ApiError> {
    if as_of.is_some() {
        return Err(ApiError::bad_request(
            "as_of is not supported for current data",
        ));
    }
    Ok(())
}

fn parse_country(value: Option<String>) -> Result<Option<String>, ApiError> {
    let Some(value) = normalize(value) else {
        return Ok(None);
    };
    let country = value.to_ascii_uppercase();
    if country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err(ApiError::bad_request(
            "country must be a two-letter country code",
        ));
    }
    Ok(Some(country))
}

fn parse_traffic_class(value: Option<String>) -> Result<Option<String>, ApiError> {
    match normalize(value) {
        Some(value) => canonical_traffic_class(&value)
            .map(|parsed| Some(parsed.to_string()))
            .ok_or_else(|| {
                ApiError::bad_request(format!(
                    "traffic_class must be one of {TRAFFIC_CLASS_VALUES}"
                ))
            }),
        None => Ok(None),
    }
}

pub async fn get_network_analytics(
    State(state): State<AppState>,
    Query(query): Query<NetworkAnalyticsQuery>,
) -> Result<Json<NetworkAnalyticsResponse>, ApiError> {
    reject_as_of(query.as_of)?;
    let country = parse_country(query.country)?;
    let traffic_class = parse_traffic_class(query.traffic_class)?;

    Ok(Json(
        network_analytics::load_network_analytics(
            &state.db,
            country.as_deref(),
            traffic_class.as_deref(),
        )
        .await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn country_validation_accepts_iso2_and_normalizes_case() {
        assert_eq!(
            parse_country(Some(" pl ".to_string())).expect("valid"),
            Some("PL".to_string())
        );
        assert_eq!(parse_country(Some("  ".to_string())).expect("blank"), None);
        assert_eq!(parse_country(None).expect("absent"), None);
        for invalid in ["POL", "P1", "P", "PL,DE", "1P"] {
            assert!(
                parse_country(Some(invalid.to_string())).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn as_of_is_rejected_for_current_network_analytics() {
        assert!(reject_as_of(None).is_ok());
        assert!(reject_as_of(Some("".to_string())).is_err());
        assert!(reject_as_of(Some("2026-01-01".to_string())).is_err());
    }

    #[test]
    fn traffic_class_filter_accepts_only_the_allowlist() {
        assert_eq!(
            parse_traffic_class(Some(" 1-5gbps ".to_string())).expect("valid"),
            Some("1-5Gbps".to_string())
        );
        assert_eq!(
            parse_traffic_class(Some("   ".to_string())).expect("blank"),
            None
        );
        assert!(parse_traffic_class(Some("bogus".to_string())).is_err());
    }
}
