//! Phase B external-data JSON endpoints.
//!
//! Every route is authenticated. The external tables are read-only here: the
//! UKE workers own ingestion and provenance.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;
use uuid::Uuid;

use crate::AppState;
use crate::db::external::{
    self, BroadbandSiteFilters, EquipmentFilters, ExternalOperatorFilters, ExternalSiteFilters,
    NUMBERING_CATEGORIES, NumberingPlanFilters, OPERATOR_STATUSES,
};
use crate::db::stations::Bbox;
use crate::error::ApiError;
use crate::models::{
    BroadbandSite, BroadbandSiteQuery, Equipment, EquipmentDetail, EquipmentQuery,
    ExternalOperator, ExternalOperatorQuery, ExternalSite, ExternalSiteQuery, NumberingPlan,
    NumberingPlanQuery, Page,
};
use crate::routes::{normalize, pagination};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/external-sites", get(list_external_sites))
        .route("/api/v1/external-operators", get(list_external_operators))
        .route("/api/v1/equipment", get(list_equipment))
        .route("/api/v1/equipment/{id}", get(get_equipment))
        .route("/api/v1/broadband-sites", get(list_broadband_sites))
        .route("/api/v1/numbering-plans", get(list_numbering_plans))
}

/// External sites (e.g. UKE hotspots) with source/category/bbox filters.
pub async fn list_external_sites(
    State(state): State<AppState>,
    Query(query): Query<ExternalSiteQuery>,
) -> Result<Json<Page<ExternalSite>>, ApiError> {
    let filters = ExternalSiteFilters {
        source: normalize(query.source),
        category: normalize(query.category),
        q: normalize(query.q),
        bbox: parse_bbox(query.bbox.as_deref())?,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        external::list_external_sites(&state.db, &filters, page).await?,
    ))
}

/// Registered telecom operators with a status allowlist and NIP search.
pub async fn list_external_operators(
    State(state): State<AppState>,
    Query(query): Query<ExternalOperatorQuery>,
) -> Result<Json<Page<ExternalOperator>>, ApiError> {
    let status = normalize(query.status);
    validate_filter(status.as_deref(), &OPERATOR_STATUSES, "status")?;

    let filters = ExternalOperatorFilters {
        source: normalize(query.source),
        status,
        q: normalize(query.q),
        nip: normalize(query.nip),
        source_gated: false,
        rank_by_relevance: false,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        external::list_external_operators(&state.db, &filters, page).await?,
    ))
}

/// Unlicensed-equipment register entries. `status` is free text because the
/// register uses its own decision wording.
pub async fn list_equipment(
    State(state): State<AppState>,
    Query(query): Query<EquipmentQuery>,
) -> Result<Json<Page<Equipment>>, ApiError> {
    let filters = EquipmentFilters {
        source: normalize(query.source),
        status: normalize(query.status),
        q: normalize(query.q),
        source_gated: false,
        rank_by_relevance: false,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        external::list_equipment(&state.db, &filters, page).await?,
    ))
}

/// One equipment entry with up to 500 station conditions.
pub async fn get_equipment(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<EquipmentDetail>, ApiError> {
    external::get_equipment(&state.db, id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("equipment not found"))
}

/// SIIS 2020 broadband archive nodes with bbox filtering.
pub async fn list_broadband_sites(
    State(state): State<AppState>,
    Query(query): Query<BroadbandSiteQuery>,
) -> Result<Json<Page<BroadbandSite>>, ApiError> {
    let filters = BroadbandSiteFilters {
        source: normalize(query.source),
        q: normalize(query.q),
        bbox: parse_bbox(query.bbox.as_deref())?,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        external::list_broadband_sites(&state.db, &filters, page).await?,
    ))
}

/// UKE numbering plans with the category allowlist and provider/zone filters.
pub async fn list_numbering_plans(
    State(state): State<AppState>,
    Query(query): Query<NumberingPlanQuery>,
) -> Result<Json<Page<NumberingPlan>>, ApiError> {
    let category = normalize(query.category);
    validate_filter(category.as_deref(), &NUMBERING_CATEGORIES, "category")?;

    let filters = NumberingPlanFilters {
        category,
        provider: normalize(query.provider),
        zone: normalize(query.zone),
        q: normalize(query.q),
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        external::list_numbering_plans(&state.db, &filters, page).await?,
    ))
}

fn validate_filter(value: Option<&str>, allowed: &[&str], field: &str) -> Result<(), ApiError> {
    let Some(value) = value else {
        return Ok(());
    };

    if !allowed.contains(&value) {
        return Err(ApiError::bad_request(format!(
            "{field} must be one of {}",
            allowed.join(", ")
        )));
    }

    Ok(())
}

fn parse_bbox(value: Option<&str>) -> Result<Option<Bbox>, ApiError> {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };

    let parts: Vec<&str> = raw.split(',').collect();
    if parts.len() != 4 {
        return Err(ApiError::bad_request(
            "bbox must be min_lon,min_lat,max_lon,max_lat",
        ));
    }

    let mut coordinates = [0.0_f64; 4];
    for (index, part) in parts.iter().enumerate() {
        let coordinate = part
            .trim()
            .parse::<f64>()
            .map_err(|_| ApiError::bad_request("bbox coordinates must be numbers"))?;
        if !coordinate.is_finite() {
            return Err(ApiError::bad_request("bbox coordinates must be finite"));
        }
        coordinates[index] = coordinate;
    }

    let [min_lon, min_lat, max_lon, max_lat] = coordinates;
    if !(-180.0..=180.0).contains(&min_lon) || !(-180.0..=180.0).contains(&max_lon) {
        return Err(ApiError::bad_request(
            "bbox longitude must be between -180 and 180",
        ));
    }
    if !(-90.0..=90.0).contains(&min_lat) || !(-90.0..=90.0).contains(&max_lat) {
        return Err(ApiError::bad_request(
            "bbox latitude must be between -90 and 90",
        ));
    }
    if min_lon > max_lon || min_lat > max_lat {
        return Err(ApiError::bad_request(
            "bbox minimums must not exceed maximums",
        ));
    }

    Ok(Some(Bbox {
        min_lon,
        min_lat,
        max_lon,
        max_lat,
    }))
}
