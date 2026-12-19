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
    AmateurReflectorQuery, AmateurSummary, AmateurSummaryQuery, AmateurTalkgroup,
    AmateurTalkgroupQuery, Page,
};
use crate::routes::{normalize, pagination};

use super::live::parse_bbox;

/// The amateur catalogue is Poland-first; summary, network counts, nodes, and
/// reflectors default to it. `country=all` opens the full catalogue, while
/// talkgroups stay global because they carry no country column.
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

/// Resolves the country filter. An absent value keeps the PL default;
/// `all` (case-insensitive) means no country predicate.
fn country_filter(value: Option<String>) -> Option<String> {
    match normalize(value) {
        Some(value) if value.eq_ignore_ascii_case("all") => None,
        Some(value) => Some(value),
        None => Some(DEFAULT_COUNTRY.to_string()),
    }
}

/// Totals, per-network state, and per-mode node counts, scoped to `country`
/// (default PL; `country=all` for the global catalogue).
pub async fn summary(
    State(state): State<AppState>,
    Query(query): Query<AmateurSummaryQuery>,
) -> Result<Json<AmateurSummary>, ApiError> {
    let country = country_filter(query.country);
    Ok(Json(amateur::summary(&state.db, country.as_deref()).await?))
}

/// The full network catalogue, including disabled networks with zero counts.
pub async fn list_networks(
    State(state): State<AppState>,
    Query(query): Query<AmateurNetworkQuery>,
) -> Result<Json<Page<AmateurNetwork>>, ApiError> {
    let country = country_filter(query.country);
    let page = pagination(query.limit, query.offset);
    Ok(Json(
        amateur::list_networks(&state.db, country.as_deref(), page).await?,
    ))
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
/// defaults to PL; `country=all` browses every country. A bbox only matches
/// rows with a stored point.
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
        country: country_filter(query.country),
        rank_by_relevance: false,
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

/// Reflectors, defaulting to PL; `country=all` browses the global catalogue.
/// The pending DVRef source returns no rows.
pub async fn list_reflectors(
    State(state): State<AppState>,
    Query(query): Query<AmateurReflectorQuery>,
) -> Result<Json<Page<AmateurReflector>>, ApiError> {
    let filters = AmateurReflectorFilters {
        network: normalize(query.network),
        q: normalize(query.q),
        country: country_filter(query.country),
    };
    let page = pagination(query.limit, query.offset);
    Ok(Json(
        amateur::list_reflectors(&state.db, &filters, page).await?,
    ))
}
