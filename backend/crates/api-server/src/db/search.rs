//! Unified search across the existing read models.
//!
//! Every group delegates to its existing list query so source gates, PZK
//! opt-outs, ordering, and the no-`raw` projection stay in one place. Each
//! group is capped by the requested limit independently. List queries share
//! `rf_unaccent(lower(...))` normalization, escaped LIKE patterns, and the
//! prefix/similarity ranking that matches the migration 0056 trigram indexes.

use sqlx::PgPool;

use super::amateur::{self, AmateurNodeFilters};
use super::broadcast::{self, BroadcastService, BroadcastSiteFilters};
use super::bts::{self, BtsFilters};
use super::external::{self, EquipmentFilters, ExternalOperatorFilters};
use super::stations::{self, Bbox, Pagination, StationFilters};
use crate::error::ApiError;
use crate::models::{SearchBroadcastSite, SearchResponse};

/// Nationwide Poland bounding box, matching the `/bts` page default.
pub const POLAND_BBOX: Bbox = Bbox {
    min_lon: 14.1,
    min_lat: 49.0,
    max_lon: 24.2,
    max_lat: 54.9,
};

/// Search every visible data group for `q`, returning at most `limit` items
/// per group. Broadcast results combine DAB and DVB and use one shared cap.
pub async fn search(pool: &PgPool, q: &str, limit: i64) -> Result<SearchResponse, ApiError> {
    let page = Pagination { limit, offset: 0 };
    let query = Some(q.to_string());

    let station_filters = StationFilters {
        q: query.clone(),
        extended_q: true,
        rank_by_relevance: true,
        ..StationFilters::default()
    };
    let stations = stations::list_stations(pool, &station_filters, page)
        .await?
        .items;

    let bts_filters = BtsFilters {
        bbox: Some(POLAND_BBOX),
        q: query.clone(),
        rank_by_relevance: true,
        ..BtsFilters::default()
    };
    let bts_sites = bts::list_bts_sites(pool, &bts_filters, page).await?.items;

    let operator_filters = ExternalOperatorFilters {
        q: query.clone(),
        source_gated: true,
        rank_by_relevance: true,
        ..ExternalOperatorFilters::default()
    };
    let operators = external::list_external_operators(pool, &operator_filters, page)
        .await?
        .items;

    let equipment_filters = EquipmentFilters {
        q: query.clone(),
        source_gated: true,
        rank_by_relevance: true,
        ..EquipmentFilters::default()
    };
    let equipment = external::list_equipment(pool, &equipment_filters, page)
        .await?
        .items;

    let mut broadcast_sites = Vec::new();
    for (service, label) in [
        (BroadcastService::Dab, "DAB"),
        (BroadcastService::Dvb, "DVB"),
    ] {
        let site_filters = BroadcastSiteFilters {
            q: query.clone(),
            rank_by_relevance: true,
            ..BroadcastSiteFilters::default()
        };
        let page_result = broadcast::list_sites(pool, service, &site_filters, page).await?;
        broadcast_sites.extend(
            page_result
                .items
                .into_iter()
                .map(|site| SearchBroadcastSite {
                    service: label.to_string(),
                    site,
                }),
        );
    }
    let limit_usize = usize::try_from(limit.max(0)).unwrap_or(usize::MAX);
    broadcast_sites.truncate(limit_usize);

    let amateur_filters = AmateurNodeFilters {
        q: query,
        rank_by_relevance: true,
        ..AmateurNodeFilters::default()
    };
    let amateur_nodes = amateur::list_nodes(pool, &amateur_filters, page)
        .await?
        .items;

    Ok(SearchResponse {
        query: q.to_string(),
        stations,
        bts_sites,
        operators,
        equipment,
        broadcast_sites,
        amateur_nodes,
    })
}
