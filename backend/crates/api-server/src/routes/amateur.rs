//! Phase C8a amateur-network JSON endpoints.
//!
//! Every route is authenticated and read-only. The `amateur_*` tables are
//! owned by the PZK, BrandMeister talkgroup, AllStar, M17, and (disabled)
//! DVRef workers. A disabled or licence-pending source exposes no rows, while
//! the network catalogue still lists it so the UI can show a pending state.
//! The internal `raw` column is never selected. No route writes the UKE
//! `stations`/`network_sites` or C11 `broadcast_*` tables.

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;

use crate::AppState;
use crate::db::amateur::{
    self, AmateurNodeFilters, AmateurReflectorFilters, AmateurTalkgroupFilters,
};
use crate::error::ApiError;
use crate::models::{
    AmateurNetwork, AmateurNetworkQuery, AmateurNode, AmateurNodeQuery, AmateurReflector,
    AmateurReflectorQuery, AmateurSummary, AmateurTalkgroup, AmateurTalkgroupQuery, Page,
};
use crate::routes::{normalize, pagination};

use super::live::parse_bbox;

/// The amateur catalogue is Poland-first; both list endpoints default to it.
const DEFAULT_COUNTRY: &str = "PL";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/amateur/summary", get(summary))
        .route("/api/v1/amateur/networks", get(list_networks))
        .route("/api/v1/amateur/talkgroups", get(list_talkgroups))
        .route("/api/v1/amateur/nodes", get(list_nodes))
        .route(
            "/api/v1/amateur/nodes/{network}/{external_id}",
            get(node_detail),
        )
        .route("/api/v1/amateur/reflectors", get(list_reflectors))
}

fn default_country(value: Option<String>) -> Option<String> {
    Some(normalize(value).unwrap_or_else(|| DEFAULT_COUNTRY.to_string()))
}

/// Totals, per-network state, and per-mode node counts.
pub async fn summary(State(state): State<AppState>) -> Result<Json<AmateurSummary>, ApiError> {
    Ok(Json(amateur::summary(&state.db).await?))
}

/// The full network catalogue, including disabled networks with zero counts.
pub async fn list_networks(
    State(state): State<AppState>,
    Query(query): Query<AmateurNetworkQuery>,
) -> Result<Json<Page<AmateurNetwork>>, ApiError> {
    let page = pagination(query.limit, query.offset);
    Ok(Json(amateur::list_networks(&state.db, page).await?))
}

/// Talkgroups, filtered by network and free text, ordered by `(network, tgid)`.
pub async fn list_talkgroups(
    State(state): State<AppState>,
    Query(query): Query<AmateurTalkgroupQuery>,
) -> Result<Json<Page<AmateurTalkgroup>>, ApiError> {
    let filters = AmateurTalkgroupFilters {
        network: normalize(query.network),
        q: normalize(query.q),
    };
    let page = pagination(query.limit, query.offset);
    Ok(Json(
        amateur::list_talkgroups(&state.db, &filters, page).await?,
    ))
}

/// Nodes with network/mode/status/country/text/bbox filters. The country
/// defaults to PL; a bbox only matches rows with a stored point.
pub async fn list_nodes(
    State(state): State<AppState>,
    Query(query): Query<AmateurNodeQuery>,
) -> Result<Json<Page<AmateurNode>>, ApiError> {
    let filters = AmateurNodeFilters {
        network: normalize(query.network),
        mode: normalize(query.mode),
        bbox: parse_bbox(query.bbox.as_deref())?,
        q: normalize(query.q),
        status: normalize(query.status).map(|value| value.to_ascii_lowercase()),
        country: default_country(query.country),
    };
    let page = pagination(query.limit, query.offset);
    Ok(Json(amateur::list_nodes(&state.db, &filters, page).await?))
}

/// One visible node with provenance; unknown or disabled networks are 404.
pub async fn node_detail(
    State(state): State<AppState>,
    Path((network, external_id)): Path<(String, String)>,
) -> Result<Json<AmateurNode>, ApiError> {
    amateur::get_node(&state.db, &network, &external_id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("amateur node not found"))
}

/// Reflectors, defaulting to PL. The pending DVRef source returns no rows.
pub async fn list_reflectors(
    State(state): State<AppState>,
    Query(query): Query<AmateurReflectorQuery>,
) -> Result<Json<Page<AmateurReflector>>, ApiError> {
    let filters = AmateurReflectorFilters {
        network: normalize(query.network),
        q: normalize(query.q),
        country: default_country(query.country),
    };
    let page = pagination(query.limit, query.offset);
    Ok(Json(
        amateur::list_reflectors(&state.db, &filters, page).await?,
    ))
}
