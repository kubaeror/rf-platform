//! Phase C13a infrastructure JSON endpoints.
//!
//! Both routes are authenticated and current-only. `/sources` exposes the
//! RIPE Atlas licence/attribution/terms/freshness and the disabled/pending
//! PeeringDB seed without any PeeringDB data. `/probes` lists active RIPE Atlas
//! probes with a connected/Poland default and status/country/bbox/search/
//! pagination filters. Every response is source-gated in the database layer,
//! `as_of` is rejected, and `description`/owner text is never selected.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::infra::{self, ProbeFilters, ProbeStatus};
use crate::error::ApiError;
use crate::models::{AtlasProbe, AtlasProbeQuery, AtlasSourcesQuery, InfraSourcesResponse, Page};
use crate::routes::{normalize, pagination};

use super::live::parse_bbox;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/infra/v1/sources", get(list_sources))
        .route("/api/infra/v1/probes", get(list_probes))
}

/// RIPE Atlas (enabled/approved) and the pending PeeringDB seed.
pub async fn list_sources(
    State(state): State<AppState>,
    Query(query): Query<AtlasSourcesQuery>,
) -> Result<Json<InfraSourcesResponse>, ApiError> {
    if query.as_of.is_some() {
        return Err(ApiError::bad_request(
            "as_of is not supported for current data",
        ));
    }

    Ok(Json(infra::list_sources(&state.db).await?))
}

/// Active probes, defaulting to connected probes in Poland.
pub async fn list_probes(
    State(state): State<AppState>,
    Query(query): Query<AtlasProbeQuery>,
) -> Result<Json<Page<AtlasProbe>>, ApiError> {
    if query.as_of.is_some() {
        return Err(ApiError::bad_request(
            "as_of is not supported for current data",
        ));
    }

    let status = match normalize(query.status) {
        Some(value) => ProbeStatus::from_str(&value).ok_or_else(|| {
            ApiError::bad_request(format!("status must be one of {}", ProbeStatus::VALUES))
        })?,
        None => ProbeStatus::default(),
    };
    let country = normalize(query.country)
        .map(|value| value.to_ascii_uppercase())
        .unwrap_or_else(|| "PL".to_string());
    if country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err(ApiError::bad_request(
            "country must be a two-letter country code",
        ));
    }

    let filters = ProbeFilters {
        status,
        country,
        bbox: parse_bbox(query.bbox.as_deref())?,
        q: normalize(query.q),
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(infra::list_probes(&state.db, &filters, page).await?))
}
