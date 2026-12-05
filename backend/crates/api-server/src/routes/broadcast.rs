//! Phase C11a UKE DAB+ broadcast JSON endpoints.
//!
//! Every route is authenticated. The `broadcast_*` tables are read-only here;
//! the `uke-dab-worker` owns ingestion and provenance. A disabled or
//! licence-pending `UKE_DAB` source exposes no rows. Only the internal `raw`
//! column is never selected, and no route writes the UKE regulatory
//! `stations`, `station_channels`, `station_sources`, `station_history`, or
//! `network_sites` tables.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::broadcast::{self, BroadcastNetworkFilters, BroadcastSiteFilters};
use crate::error::ApiError;
use crate::models::{
    BroadcastDabSummary, BroadcastNetwork, BroadcastNetworkDetail, BroadcastNetworkQuery,
    BroadcastSite, BroadcastSiteDetail, BroadcastSiteQuery, Page,
};
use crate::routes::{normalize, pagination};

use super::live::parse_bbox;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/broadcast/dab/summary", get(summary))
        .route("/api/v1/broadcast/dab/networks", get(list_networks))
        .route("/api/v1/broadcast/dab/networks/{key}", get(network_detail))
        .route("/api/v1/broadcast/dab/sites", get(list_sites))
        .route("/api/v1/broadcast/dab/sites/{id}", get(site_detail))
}

/// Network/multiplex/site counts, current transmitter count, and source state.
pub async fn summary(State(state): State<AppState>) -> Result<Json<BroadcastDabSummary>, ApiError> {
    Ok(Json(broadcast::summary(&state.db).await?))
}

/// Visible DAB networks with current site/transmitter counts.
pub async fn list_networks(
    State(state): State<AppState>,
    Query(query): Query<BroadcastNetworkQuery>,
) -> Result<Json<Page<BroadcastNetwork>>, ApiError> {
    let filters = BroadcastNetworkFilters {
        q: normalize(query.q),
        scope: normalize(query.scope).map(|value| value.to_ascii_lowercase()),
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        broadcast::list_networks(&state.db, &filters, page).await?,
    ))
}

/// One network with its block layers and transmitter permits.
pub async fn network_detail(
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> Result<Json<BroadcastNetworkDetail>, ApiError> {
    broadcast::get_network(&state.db, &key)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("broadcast network not found"))
}

/// Visible DAB sites with search, voivodeship, network, and bbox filters.
pub async fn list_sites(
    State(state): State<AppState>,
    Query(query): Query<BroadcastSiteQuery>,
) -> Result<Json<Page<BroadcastSite>>, ApiError> {
    let filters = BroadcastSiteFilters {
        q: normalize(query.q),
        bbox: parse_bbox(query.bbox.as_deref())?,
        voivodeship: normalize(query.voivodeship),
        network: normalize(query.network),
    };
    let page = pagination(query.limit, query.offset);

    Ok(Json(
        broadcast::list_sites(&state.db, &filters, page).await?,
    ))
}

/// One site with its current transmitters.
pub async fn site_detail(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<BroadcastSiteDetail>, ApiError> {
    broadcast::get_site(&state.db, id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("broadcast site not found"))
}
