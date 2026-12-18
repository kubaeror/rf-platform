//! Phase C11 UKE broadcast JSON endpoints.
//!
//! Every route is authenticated. The `broadcast_*` tables are read-only here;
//! the UKE DAB and DVB workers own ingestion and provenance. A disabled or
//! licence-pending source exposes no rows, and the DVB service hides the stored
//! 5G Broadcast experiment. Only the internal `raw` column is never selected,
//! and no route writes the UKE regulatory `stations`, `station_channels`,
//! `station_sources`, `station_history`, or `network_sites` tables.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::broadcast::{self, BroadcastNetworkFilters, BroadcastService, BroadcastSiteFilters};
use crate::error::ApiError;
use crate::models::{
    BroadcastNetwork, BroadcastNetworkDetail, BroadcastNetworkQuery, BroadcastSite,
    BroadcastSiteDetail, BroadcastSiteQuery, BroadcastSummary, Page,
};
use crate::routes::{normalize, pagination};

use super::live::parse_bbox;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/broadcast/{service}/summary", get(summary))
        .route("/api/v1/broadcast/{service}/networks", get(list_networks))
        .route(
            "/api/v1/broadcast/{service}/networks/{key}",
            get(network_detail),
        )
        .route("/api/v1/broadcast/{service}/sites", get(list_sites))
        .route("/api/v1/broadcast/{service}/sites/{id}", get(site_detail))
}

fn parse_service(value: &str) -> Result<BroadcastService, ApiError> {
    BroadcastService::from_path(value)
        .ok_or_else(|| ApiError::not_found("broadcast service not found"))
}

/// Network/multiplex/site counts, current transmitter count, and source state.
pub async fn summary(
    State(state): State<AppState>,
    Path(service): Path<String>,
) -> Result<Json<BroadcastSummary>, ApiError> {
    let service = parse_service(&service)?;
    Ok(Json(broadcast::summary(&state.db, service).await?))
}

/// Visible networks with current site/transmitter counts.
pub async fn list_networks(
    State(state): State<AppState>,
    Path(service): Path<String>,
    Query(query): Query<BroadcastNetworkQuery>,
) -> Result<Json<Page<BroadcastNetwork>>, ApiError> {
    let service = parse_service(&service)?;
    let filters = BroadcastNetworkFilters {
        q: normalize(query.q),
        scope: normalize(query.scope).map(|value| value.to_ascii_lowercase()),
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        broadcast::list_networks(&state.db, service, &filters, page).await?,
    ))
}

/// One network with its block layers and transmitter permits.
pub async fn network_detail(
    State(state): State<AppState>,
    Path((service, key)): Path<(String, String)>,
) -> Result<Json<BroadcastNetworkDetail>, ApiError> {
    let service = parse_service(&service)?;
    broadcast::get_network(&state.db, service, &key)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("broadcast network not found"))
}

/// Visible sites with search, voivodeship, network, and bbox filters.
pub async fn list_sites(
    State(state): State<AppState>,
    Path(service): Path<String>,
    Query(query): Query<BroadcastSiteQuery>,
) -> Result<Json<Page<BroadcastSite>>, ApiError> {
    let service = parse_service(&service)?;
    let filters = BroadcastSiteFilters {
        q: normalize(query.q),
        bbox: parse_bbox(query.bbox.as_deref())?,
        voivodeship: normalize(query.voivodeship),
        network: normalize(query.network),
        rank_by_relevance: false,
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        broadcast::list_sites(&state.db, service, &filters, page).await?,
    ))
}

/// One site with its current transmitters.
pub async fn site_detail(
    State(state): State<AppState>,
    Path((service, id)): Path<(String, i64)>,
) -> Result<Json<BroadcastSiteDetail>, ApiError> {
    let service = parse_service(&service)?;
    broadcast::get_site(&state.db, service, id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("broadcast site not found"))
}
