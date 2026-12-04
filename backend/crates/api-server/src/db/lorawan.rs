//! Phase C7 Packet Broker LoRaWAN gateway read queries.
//!
//! The table is populated by the `lorawan-gateways` worker, but it is only
//! readable when the `LORAWAN` source catalog row is enabled and
//! licence-approved. The same pending gate applies to the list, the detail
//! endpoint, and the MVT layer. Hidden and retired rows are never served.
//!
//! `raw` is internal and is never selected here: it can contain contact
//! objects from an upstream response and must not reach the API. No owner
//! identity exists in the source; nothing is invented.

use chrono::{DateTime, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use super::like_pattern;
use crate::db::stations::{Bbox, Pagination};
use crate::error::ApiError;
use crate::models::{LorawanGateway, Page};

/// The shared public visibility predicate. `g` is the `lorawan_gateways` alias.
///
/// The source starts disabled/pending until written data-reuse permission is
/// recorded. Rows inserted manually while the gate is closed stay invisible.
pub const LORAWAN_VISIBLE_PREDICATE: &str = "\
    g.hidden_at IS NULL \
    AND g.retired_at IS NULL \
    AND EXISTS ( \
        SELECT 1 FROM source_catalog sc \
        WHERE sc.key = 'LORAWAN' \
          AND sc.enabled \
          AND sc.license_status = 'approved' \
    )";

const GATEWAY_COLUMNS: &str = "\
    SELECT g.id, 'LORAWAN' AS source, g.external_id, g.net_id::text AS net_id, \
           g.tenant_id, g.gateway_id, g.eui::text AS eui, g.cluster_id, \
           g.latitude AS lat, g.longitude AS lon, g.altitude_m, \
           g.altitude_known, g.accuracy_m, g.online, g.antenna_placement, \
           g.antenna_count, g.fine_timestamps, g.frequency_plan, \
           g.frequency_plan_source, g.source_updated_at, g.first_seen_at, \
           g.last_synced_at, catalog.license, g.attribution, catalog.confidence \
    FROM lorawan_gateways g \
    JOIN source_catalog catalog ON catalog.key = 'LORAWAN'";

/// Filters for `GET /api/v1/lorawan/gateways`.
#[derive(Debug, Clone, Default)]
pub struct LorawanFilters {
    pub q: Option<String>,
    pub bbox: Option<Bbox>,
    pub online: Option<bool>,
    pub tenant: Option<String>,
    pub placement: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct LorawanGatewayRow {
    id: i64,
    source: String,
    external_id: String,
    net_id: String,
    tenant_id: String,
    gateway_id: String,
    eui: Option<String>,
    cluster_id: Option<String>,
    lat: f64,
    lon: f64,
    altitude_m: Option<f64>,
    altitude_known: bool,
    accuracy_m: Option<f64>,
    online: Option<bool>,
    antenna_placement: Option<String>,
    antenna_count: Option<i16>,
    fine_timestamps: Option<bool>,
    frequency_plan: Option<String>,
    frequency_plan_source: String,
    source_updated_at: DateTime<Utc>,
    first_seen_at: DateTime<Utc>,
    last_synced_at: DateTime<Utc>,
    license: Option<String>,
    attribution: String,
    confidence: String,
}

impl From<LorawanGatewayRow> for LorawanGateway {
    fn from(row: LorawanGatewayRow) -> Self {
        Self {
            id: row.id,
            source: row.source,
            external_id: row.external_id,
            net_id: row.net_id,
            tenant_id: row.tenant_id,
            gateway_id: row.gateway_id,
            eui: row.eui,
            cluster_id: row.cluster_id,
            lat: row.lat,
            lon: row.lon,
            altitude_m: row.altitude_m,
            altitude_known: row.altitude_known,
            accuracy_m: row.accuracy_m,
            online: row.online,
            antenna_placement: row.antenna_placement,
            antenna_count: row.antenna_count,
            fine_timestamps: row.fine_timestamps,
            frequency_plan: row.frequency_plan,
            frequency_plan_source: row.frequency_plan_source,
            source_updated_at: row.source_updated_at,
            first_seen_at: row.first_seen_at,
            last_synced_at: row.last_synced_at,
            license: row.license,
            attribution: row.attribution,
            confidence: row.confidence,
        }
    }
}

/// List visible gateways in stable `gateway_id` order.
pub async fn list_gateways(
    pool: &PgPool,
    filters: &LorawanFilters,
    page: Pagination,
) -> Result<Page<LorawanGateway>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(GATEWAY_COLUMNS);
    query.push(" WHERE ");
    query.push(LORAWAN_VISIBLE_PREDICATE);
    push_lorawan_filters(&mut query, filters);
    query.push(" ORDER BY g.gateway_id ASC, g.id ASC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<LorawanGatewayRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("LoRaWAN gateway list", error))?;

    let total = gateway_count(pool, filters).await?;

    Ok(Page {
        items: rows.into_iter().map(LorawanGateway::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Fetch one visible gateway by its stable `pb:{netID}:{tenantID}:{id}` key.
pub async fn get_gateway(
    pool: &PgPool,
    external_id: &str,
) -> Result<Option<LorawanGateway>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(GATEWAY_COLUMNS);
    query.push(" WHERE g.external_id = ");
    query.push_bind(external_id);
    query.push(" AND ");
    query.push(LORAWAN_VISIBLE_PREDICATE);

    let row = query
        .build_query_as::<LorawanGatewayRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| query_error("LoRaWAN gateway detail", error))?;

    Ok(row.map(LorawanGateway::from))
}

async fn gateway_count(pool: &PgPool, filters: &LorawanFilters) -> Result<i64, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT count(*) FROM lorawan_gateways g WHERE ");
    query.push(LORAWAN_VISIBLE_PREDICATE);
    push_lorawan_filters(&mut query, filters);
    query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("LoRaWAN gateway count", error))
}

fn push_lorawan_filters(builder: &mut QueryBuilder<Postgres>, filters: &LorawanFilters) {
    if let Some(query) = filters.q.as_deref() {
        let pattern = like_pattern(query);
        builder.push(" AND (g.external_id ILIKE ");
        builder.push_bind(pattern.clone());
        builder.push(" ESCAPE '\\' OR g.gateway_id ILIKE ");
        builder.push_bind(pattern.clone());
        builder.push(" ESCAPE '\\' OR g.eui::text ILIKE ");
        builder.push_bind(pattern.clone());
        builder.push(" ESCAPE '\\' OR g.tenant_id ILIKE ");
        builder.push_bind(pattern.clone());
        builder.push(" ESCAPE '\\' OR g.net_id::text ILIKE ");
        builder.push_bind(pattern);
        builder.push(" ESCAPE '\\')");
    }

    if let Some(bbox) = filters.bbox {
        builder.push(
            " AND ST_Intersects(g.geom::geometry, \
             ST_MakeEnvelope(",
        );
        builder.push_bind(bbox.min_lon);
        builder.push(", ");
        builder.push_bind(bbox.min_lat);
        builder.push(", ");
        builder.push_bind(bbox.max_lon);
        builder.push(", ");
        builder.push_bind(bbox.max_lat);
        builder.push(", 4326))");
    }

    if let Some(online) = filters.online {
        builder.push(" AND g.online = ");
        builder.push_bind(online);
    }

    if let Some(tenant) = filters.tenant.as_deref() {
        builder.push(" AND g.tenant_id = ");
        builder.push_bind(tenant);
    }

    if let Some(placement) = filters.placement.as_deref() {
        builder.push(" AND g.antenna_placement = ");
        builder.push_bind(placement);
    }
}

fn query_error(context: &'static str, error: sqlx::Error) -> ApiError {
    super::query_error(
        context,
        "LoRaWAN gateway query failed",
        "LoRaWAN gateway data unavailable",
        error,
    )
}
