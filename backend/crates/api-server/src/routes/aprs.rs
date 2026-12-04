//! APRS-IS live JSON endpoints.
//!
//! APRS is current-state only; both endpoints reject `as_of`.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::aprs::{self, APRS_PACKET_TYPES, AprsFilters};
use crate::error::ApiError;
use crate::models::{LiveAprsDetail, LiveAprsDetailQuery, LiveAprsQuery, LiveAprsSummary, Page};
use crate::routes::{normalize, pagination};

use super::live::parse_bbox;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/live/aprs", get(list_aprs))
        .route("/api/v1/live/aprs/{callsign}", get(get_aprs))
}

pub async fn list_aprs(
    State(state): State<AppState>,
    Query(query): Query<LiveAprsQuery>,
) -> Result<Json<Page<LiveAprsSummary>>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;

    let packet_type = match normalize(query.packet_type) {
        Some(value) => {
            let value = value.to_ascii_uppercase();
            if !APRS_PACKET_TYPES.contains(&value.as_str()) {
                return Err(ApiError::bad_request(
                    "packet_type must be one of POSITION, WEATHER, TELEMETRY, STATUS, OBJECT, ITEM, OTHER",
                ));
            }
            Some(value)
        }
        None => None,
    };

    let filters = AprsFilters {
        q: normalize(query.q),
        packet_type,
        bbox: parse_bbox(query.bbox.as_deref())?,
        // A negative value clamps to one hour, matching the other live lists.
        since_hours: query.since.unwrap_or(24).clamp(1, 48),
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(aprs::list_aprs(&state.db, &filters, page).await?))
}

pub async fn get_aprs(
    State(state): State<AppState>,
    Path(callsign): Path<String>,
    Query(query): Query<LiveAprsDetailQuery>,
) -> Result<Json<LiveAprsDetail>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;
    let callsign = validate_callsign(&callsign)?;

    aprs::get_aprs(&state.db, &callsign)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("APRS station not found"))
}

/// Validate and normalize an APRS callsign path segment.
fn validate_callsign(raw: &str) -> Result<String, ApiError> {
    let callsign = raw.trim().to_ascii_uppercase();
    if callsign.is_empty() || callsign.len() > 9 {
        return Err(ApiError::bad_request("invalid APRS callsign"));
    }

    let (base, ssid) = match callsign.split_once('-') {
        Some((base, ssid)) => (base, Some(ssid)),
        None => (callsign.as_str(), None),
    };

    let valid_base = (3..=9).contains(&base.len())
        && base
            .chars()
            .all(|character| character.is_ascii_alphanumeric());
    let valid_ssid = ssid.is_none_or(|ssid| {
        (1..=2).contains(&ssid.len()) && ssid.chars().all(|c| c.is_ascii_alphanumeric())
    });

    if !valid_base || !valid_ssid {
        return Err(ApiError::bad_request("invalid APRS callsign"));
    }

    Ok(callsign)
}

fn reject_as_of(as_of: Option<&str>) -> Result<(), ApiError> {
    if as_of.is_some() {
        return Err(ApiError::bad_request(
            "as_of is not supported for live data",
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callsigns_are_validated_and_uppercased() {
        assert_eq!(
            validate_callsign("sq9iab-13").expect("callsign"),
            "SQ9IAB-13"
        );
        assert_eq!(validate_callsign("SR9WXL").expect("callsign"), "SR9WXL");
        for invalid in ["", "AB", "SP5ABC-123", "SP5ABC-", "SP5 ABC", "SP5ABC_"] {
            assert!(
                validate_callsign(invalid).is_err(),
                "{invalid:?} must be rejected"
            );
        }
    }
}
