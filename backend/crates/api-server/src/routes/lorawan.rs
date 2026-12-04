//! Phase C7 LoRaWAN gateway JSON endpoints.
//!
//! Current-state only; `as_of` is rejected. Every route is authenticated. The
//! database layer applies the shared pending gate, so an unapproved source
//! yields an empty list and a 404 detail even when rows exist.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::lorawan::{self, LorawanFilters};
use crate::db::stations::{Bbox, Pagination};
use crate::error::ApiError;
use crate::models::{
    LorawanGateway, LorawanGatewayDetailQuery, LorawanGatewayGroup, LorawanGatewayQuery, Page,
};
use crate::routes::normalize;

use super::live::parse_bbox;

/// Default page size for the gateway list.
pub const LORAWAN_DEFAULT_LIMIT: u32 = 200;
/// Hard cap on a gateway page.
pub const LORAWAN_MAX_LIMIT: u32 = 2000;

/// The largest bbox accepted by the LoRaWAN endpoints, in square degrees.
///
/// The Poland-and-border-areas view is roughly 60 square degrees. A
/// whole-country viewport fits comfortably; continental requests are rejected.
pub const LORAWAN_MAX_BBOX_AREA_SQ_DEG: f64 = 100.0;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/lorawan/gateways", get(list_gateways))
        .route("/api/v1/lorawan/gateways/{external_id}", get(get_gateway))
}

/// Approved gateways grouped by physical gateway, with search, bbox, online,
/// tenant, and placement filters applying before grouping.
pub async fn list_gateways(
    State(state): State<AppState>,
    Query(query): Query<LorawanGatewayQuery>,
) -> Result<Json<Page<LorawanGatewayGroup>>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;

    let filters = LorawanFilters {
        q: normalize(query.q),
        bbox: parse_lorawan_bbox(query.bbox.as_deref())?,
        online: query.online,
        tenant: normalize(query.tenant),
        placement: normalize(query.placement).map(|value| value.to_ascii_uppercase()),
    };
    let page = lorawan_pagination(query.limit, query.offset)?;

    Ok(Json(
        lorawan::list_gateways(&state.db, &filters, page).await?,
    ))
}

/// One approved gateway by its stable `pb:{netID}:{tenantID}:{id}` key.
pub async fn get_gateway(
    State(state): State<AppState>,
    Path(external_id): Path<String>,
    Query(query): Query<LorawanGatewayDetailQuery>,
) -> Result<Json<LorawanGateway>, ApiError> {
    reject_as_of(query.as_of.as_deref())?;

    lorawan::get_gateway(&state.db, &external_id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("LoRaWAN gateway not found"))
}

fn lorawan_pagination(limit: Option<u32>, offset: Option<u32>) -> Result<Pagination, ApiError> {
    let limit = limit.unwrap_or(LORAWAN_DEFAULT_LIMIT);
    if limit == 0 || limit > LORAWAN_MAX_LIMIT {
        return Err(ApiError::bad_request(format!(
            "limit must be between 1 and {LORAWAN_MAX_LIMIT}"
        )));
    }

    Ok(Pagination {
        limit: i64::from(limit),
        offset: i64::from(offset.unwrap_or(0)),
    })
}

fn parse_lorawan_bbox(value: Option<&str>) -> Result<Option<Bbox>, ApiError> {
    let Some(bbox) = parse_bbox(value)? else {
        return Ok(None);
    };

    let area = (bbox.max_lon - bbox.min_lon) * (bbox.max_lat - bbox.min_lat);
    if area > LORAWAN_MAX_BBOX_AREA_SQ_DEG {
        return Err(ApiError::bad_request(format!(
            "bbox area must not exceed {LORAWAN_MAX_BBOX_AREA_SQ_DEG} square degrees"
        )));
    }

    Ok(Some(bbox))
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
    use super::*;

    #[test]
    fn lorawan_limit_defaults_to_200_and_caps_at_2000() {
        assert_eq!(lorawan_pagination(None, None).expect("default").limit, 200);
        assert_eq!(
            lorawan_pagination(Some(2000), Some(10))
                .expect("max")
                .offset,
            10
        );
        assert!(lorawan_pagination(Some(0), None).is_err());
        assert!(lorawan_pagination(Some(2001), None).is_err());
    }

    #[test]
    fn lorawan_bbox_accepts_poland_and_rejects_oversized_views() {
        assert!(
            parse_lorawan_bbox(Some("14.1,49.0,24.2,54.9"))
                .expect("Poland bbox")
                .is_some()
        );
        assert!(parse_lorawan_bbox(Some("-10,35,40,60")).is_err());
        assert!(parse_lorawan_bbox(Some("10,60,9,59")).is_err());
    }
}
