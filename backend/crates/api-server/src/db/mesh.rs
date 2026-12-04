//! Mesh live read queries and admin opt-out management.
//!
//! The public list/detail/summary and MVT tile all apply the same visibility
//! predicate (Meshtastic 8 h, MeshCore 30 d) and exclude every active opt-out.
//! `raw` is internal and is never selected here.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use uuid::Uuid;

use super::like_pattern;
use crate::db::stations::{Bbox, Pagination};
use crate::error::ApiError;
use crate::models::{MeshNodeDetail, MeshNodeSummary, MeshNodesSummary, MeshOptoutSummary, Page};

/// The shared public visibility predicate. `n` is the `live_mesh_nodes` alias.
pub const MESH_VISIBLE_PREDICATE: &str = "\
    (((n.source = 'MESHTASTIC' AND n.last_seen_at > now() - interval '8 hours') \
      OR (n.source = 'MESHCORE' AND n.last_seen_at > now() - interval '30 days'))) \
    AND ( \
        n.source <> 'MESHCORE' \
        OR EXISTS ( \
            SELECT 1 FROM source_catalog sc \
            WHERE sc.key = 'MESHCORE' \
              AND sc.enabled \
              AND sc.license_status = 'approved' \
        ) \
    ) \
    AND NOT EXISTS ( \
        SELECT 1 FROM mesh_node_optouts o \
        WHERE o.revoked_at IS NULL AND o.source = n.source AND o.node_id = n.node_id \
    )";

const MESH_SUMMARY_COLUMNS: &str = "\
    n.id, n.source, n.node_id, n.node_id_native, n.long_name, n.short_name, \
    n.role, n.hardware, n.firmware, n.region, n.modem_preset, n.radio_params, \
    ST_Y(n.location::geometry)::float8 AS lat, \
    ST_X(n.location::geometry)::float8 AS lon, \
    n.altitude_m, n.precision_m::int AS precision_bits, \
    n.battery_level::int AS battery_pct, n.voltage::float8 AS voltage_v, \
    n.snr, n.rssi, n.hops, n.last_seen_at, n.first_seen_at, n.confidence, \
    n.license, n.attribution";

const MESH_DETAIL_COLUMNS: &str = "\
    n.id, n.source, n.node_id, n.node_id_native, n.long_name, n.short_name, \
    n.role, n.hardware, n.firmware, n.region, n.modem_preset, n.radio_params, \
    ST_Y(n.location::geometry)::float8 AS lat, \
    ST_X(n.location::geometry)::float8 AS lon, \
    n.altitude_m, n.precision_m::int AS precision_bits, \
    n.battery_level::int AS battery_pct, n.voltage::float8 AS voltage_v, \
    n.snr, n.rssi, n.hops, n.last_seen_at, n.last_position_at, \
    n.source_updated_at, n.first_seen_at, n.updated_at, n.confidence, \
    n.license, n.attribution";

/// Roles emitted by Meshtastic and MeshCore. Used by the public role filter.
pub const MESH_ROLES: [&str; 15] = [
    "CLIENT",
    "CLIENT_BASE",
    "CLIENT_MUTE",
    "CLIENT_HIDDEN",
    "ROUTER",
    "ROUTER_CLIENT",
    "ROUTER_LATE",
    "REPEATER",
    "ROOM_SERVER",
    "TRACKER",
    "SENSOR",
    "TAK",
    "REPEATER_LATE",
    "LOST_AND_FOUND",
    "UNKNOWN",
];

/// Filters for the public mesh list.
#[derive(Debug, Clone, Default)]
pub struct MeshFilters {
    pub source: Option<String>,
    pub role: Option<String>,
    pub q: Option<String>,
    pub bbox: Option<Bbox>,
}

#[derive(Debug, sqlx::FromRow)]
struct MeshNodeRow {
    id: i64,
    source: String,
    node_id: String,
    node_id_native: Option<String>,
    long_name: Option<String>,
    short_name: Option<String>,
    role: Option<String>,
    hardware: Option<String>,
    firmware: Option<String>,
    region: Option<String>,
    modem_preset: Option<String>,
    radio_params: Option<Value>,
    lat: Option<f64>,
    lon: Option<f64>,
    altitude_m: Option<i32>,
    precision_bits: Option<i32>,
    battery_pct: Option<i32>,
    voltage_v: Option<f64>,
    snr: Option<f32>,
    rssi: Option<i16>,
    hops: Option<i16>,
    last_seen_at: DateTime<Utc>,
    first_seen_at: DateTime<Utc>,
    confidence: f32,
    license: String,
    attribution: String,
}

impl From<MeshNodeRow> for MeshNodeSummary {
    fn from(row: MeshNodeRow) -> Self {
        Self {
            id: row.id,
            source: row.source,
            node_id: row.node_id,
            node_id_native: row.node_id_native,
            long_name: row.long_name,
            short_name: row.short_name,
            role: row.role,
            hardware: row.hardware,
            firmware: row.firmware,
            region: row.region,
            modem_preset: row.modem_preset,
            radio_params: row.radio_params,
            lat: row.lat,
            lon: row.lon,
            altitude_m: row.altitude_m,
            precision_bits: row.precision_bits.map(|value| value as i16),
            battery_pct: row.battery_pct.map(|value| value as i16),
            voltage_v: row.voltage_v,
            snr: row.snr,
            rssi: row.rssi,
            hops: row.hops,
            last_seen_at: row.last_seen_at,
            first_seen_at: row.first_seen_at,
            confidence: row.confidence,
            license: row.license,
            attribution: row.attribution,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct MeshNodeDetailRow {
    id: i64,
    source: String,
    node_id: String,
    node_id_native: Option<String>,
    long_name: Option<String>,
    short_name: Option<String>,
    role: Option<String>,
    hardware: Option<String>,
    firmware: Option<String>,
    region: Option<String>,
    modem_preset: Option<String>,
    radio_params: Option<Value>,
    lat: Option<f64>,
    lon: Option<f64>,
    altitude_m: Option<i32>,
    precision_bits: Option<i32>,
    battery_pct: Option<i32>,
    voltage_v: Option<f64>,
    snr: Option<f32>,
    rssi: Option<i16>,
    hops: Option<i16>,
    last_seen_at: DateTime<Utc>,
    last_position_at: Option<DateTime<Utc>>,
    source_updated_at: Option<DateTime<Utc>>,
    first_seen_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    confidence: f32,
    license: String,
    attribution: String,
}

impl From<MeshNodeDetailRow> for MeshNodeDetail {
    fn from(row: MeshNodeDetailRow) -> Self {
        Self {
            id: row.id,
            source: row.source,
            node_id: row.node_id,
            node_id_native: row.node_id_native,
            long_name: row.long_name,
            short_name: row.short_name,
            role: row.role,
            hardware: row.hardware,
            firmware: row.firmware,
            region: row.region,
            modem_preset: row.modem_preset,
            radio_params: row.radio_params,
            lat: row.lat,
            lon: row.lon,
            altitude_m: row.altitude_m,
            precision_bits: row.precision_bits.map(|value| value as i16),
            battery_pct: row.battery_pct.map(|value| value as i16),
            voltage_v: row.voltage_v,
            snr: row.snr,
            rssi: row.rssi,
            hops: row.hops,
            last_seen_at: row.last_seen_at,
            last_position_at: row.last_position_at,
            source_updated_at: row.source_updated_at,
            first_seen_at: row.first_seen_at,
            updated_at: row.updated_at,
            confidence: row.confidence,
            license: row.license,
            attribution: row.attribution,
        }
    }
}

/// List visible mesh nodes, newest first.
pub async fn list_mesh_nodes(
    pool: &PgPool,
    filters: &MeshFilters,
    page: Pagination,
) -> Result<Page<MeshNodeSummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT ");
    query.push(MESH_SUMMARY_COLUMNS);
    query.push(" FROM live_mesh_nodes n WHERE ");
    query.push(MESH_VISIBLE_PREDICATE);
    push_mesh_filters(&mut query, filters);
    query.push(" ORDER BY n.last_seen_at DESC, n.id ASC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<MeshNodeRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("mesh node list", error))?;

    let total = mesh_count(pool, filters).await?;

    Ok(Page {
        items: rows.into_iter().map(MeshNodeSummary::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Fetch one visible mesh node by numeric id.
pub async fn get_mesh_node(pool: &PgPool, id: i64) -> Result<Option<MeshNodeDetail>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT ");
    query.push(MESH_DETAIL_COLUMNS);
    query.push(" FROM live_mesh_nodes n WHERE n.id = ");
    query.push_bind(id);
    query.push(" AND ");
    query.push(MESH_VISIBLE_PREDICATE);

    let row = query
        .build_query_as::<MeshNodeDetailRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| query_error("mesh node detail", error))?;

    Ok(row.map(MeshNodeDetail::from))
}

/// Visible counts by source for `/api/v1/live/summary`.
pub async fn mesh_summary(pool: &PgPool) -> Result<MeshNodesSummary, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT count(*) \
                FILTER (WHERE n.source IN ('MESHTASTIC', 'MESHCORE')) AS total, \
                count(*) FILTER (WHERE n.source = 'MESHTASTIC') AS meshtastic, \
                count(*) FILTER (WHERE n.source = 'MESHCORE') AS meshcore \
         FROM live_mesh_nodes n WHERE ",
    );
    query.push(MESH_VISIBLE_PREDICATE);

    let row = query
        .build_query_as::<(i64, i64, i64)>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("mesh summary", error))?;

    Ok(MeshNodesSummary {
        total: row.0,
        meshtastic: row.1,
        meshcore: row.2,
    })
}

async fn mesh_count(pool: &PgPool, filters: &MeshFilters) -> Result<i64, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT count(*) FROM live_mesh_nodes n WHERE ");
    query.push(MESH_VISIBLE_PREDICATE);
    push_mesh_filters(&mut query, filters);
    query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("mesh node count", error))
}

fn push_mesh_filters(builder: &mut QueryBuilder<Postgres>, filters: &MeshFilters) {
    if let Some(source) = filters.source.as_deref() {
        builder.push(" AND n.source = ");
        builder.push_bind(source);
    }

    if let Some(role) = filters.role.as_deref() {
        builder.push(" AND n.role = ");
        builder.push_bind(role);
    }

    if let Some(query) = filters.q.as_deref() {
        let pattern = like_pattern(query);
        builder.push(" AND (n.long_name ILIKE ");
        builder.push_bind(pattern.clone());
        builder.push(" ESCAPE '\\' OR n.short_name ILIKE ");
        builder.push_bind(pattern.clone());
        builder.push(" ESCAPE '\\' OR n.node_id ILIKE ");
        builder.push_bind(pattern.clone());
        builder.push(" ESCAPE '\\' OR n.node_id_native ILIKE ");
        builder.push_bind(pattern);
        builder.push(" ESCAPE '\\')");
    }

    if let Some(bbox) = filters.bbox {
        builder.push(
            " AND n.location IS NOT NULL AND ST_Intersects(n.location::geometry, \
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
}

/// List opt-outs for the admin view, active first.
pub async fn list_mesh_optouts(
    pool: &PgPool,
    source: Option<&str>,
    status: Option<&str>,
) -> Result<Vec<MeshOptoutSummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT o.id, o.source, o.node_id, o.reason, o.requested_at, o.status, \
                o.revoked_at, o.revoked_by, o.evidence_url, o.notes, o.created_by, \
                u.username AS created_by_username, \
                r.username AS revoked_by_username, o.created_at \
         FROM mesh_node_optouts o \
         LEFT JOIN users u ON u.id = o.created_by \
         LEFT JOIN users r ON r.id = o.revoked_by \
         WHERE TRUE",
    );
    if let Some(source) = source {
        query.push(" AND o.source = ");
        query.push_bind(source);
    }
    if let Some(status) = status {
        query.push(" AND o.status = ");
        query.push_bind(status);
    }
    query.push(" ORDER BY (o.revoked_at IS NULL) DESC, o.requested_at DESC, o.id DESC");

    let rows = query
        .build_query_as::<MeshOptoutRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("mesh opt-out list", error))?;

    Ok(rows.into_iter().map(MeshOptoutSummary::from).collect())
}

#[derive(Debug, sqlx::FromRow)]
struct MeshOptoutRow {
    id: i64,
    source: String,
    node_id: String,
    reason: Option<String>,
    requested_at: DateTime<Utc>,
    status: String,
    revoked_at: Option<DateTime<Utc>>,
    revoked_by: Option<Uuid>,
    revoked_by_username: Option<String>,
    evidence_url: Option<String>,
    notes: Option<String>,
    created_by: Option<Uuid>,
    created_by_username: Option<String>,
    created_at: DateTime<Utc>,
}

impl From<MeshOptoutRow> for MeshOptoutSummary {
    fn from(row: MeshOptoutRow) -> Self {
        Self {
            id: row.id,
            source: row.source,
            node_id: row.node_id,
            reason: row.reason,
            requested_at: row.requested_at,
            status: row.status,
            revoked_at: row.revoked_at,
            revoked_by: row.revoked_by,
            revoked_by_username: row.revoked_by_username,
            evidence_url: row.evidence_url,
            notes: row.notes,
            created_by: row.created_by,
            created_by_username: row.created_by_username,
            created_at: row.created_at,
        }
    }
}

/// One new or re-activated local opt-out.
pub struct NewMeshOptout<'a> {
    pub source: &'a str,
    pub node_id: &'a str,
    pub reason: Option<&'a str>,
    pub evidence_url: Option<&'a str>,
    pub notes: Option<&'a str>,
    pub requested_by_hash: Option<&'a str>,
    pub created_by: Uuid,
}

/// Add or re-activate an opt-out and purge the live row plus history atomically.
pub async fn create_mesh_optout(
    pool: &PgPool,
    optout: &NewMeshOptout<'_>,
) -> Result<MeshOptoutSummary, ApiError> {
    let NewMeshOptout {
        source,
        node_id,
        reason,
        evidence_url,
        notes,
        requested_by_hash,
        created_by,
    } = *optout;
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| write_error("begin mesh opt-out", error))?;

    let id: i64 = sqlx::query_scalar(
        "INSERT INTO mesh_node_optouts
             (source, node_id, reason, evidence_url, notes, requested_by_hash,
              created_by, status)
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'ACTIVE')
         ON CONFLICT (source, node_id) DO UPDATE SET
             reason = COALESCE(EXCLUDED.reason, mesh_node_optouts.reason),
             evidence_url = COALESCE(
                 EXCLUDED.evidence_url, mesh_node_optouts.evidence_url
             ),
             notes = COALESCE(EXCLUDED.notes, mesh_node_optouts.notes),
             requested_by_hash = COALESCE(
                 EXCLUDED.requested_by_hash, mesh_node_optouts.requested_by_hash
             ),
             created_by = EXCLUDED.created_by,
             status = 'ACTIVE',
             revoked_at = NULL,
             revoked_by = NULL,
             requested_at = now()
         RETURNING id",
    )
    .bind(source)
    .bind(node_id)
    .bind(reason)
    .bind(evidence_url)
    .bind(notes)
    .bind(requested_by_hash)
    .bind(created_by)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| write_error("create mesh opt-out", error))?;

    sqlx::query("DELETE FROM live_mesh_nodes WHERE source = $1 AND node_id = $2")
        .bind(source)
        .bind(node_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| write_error("purge mesh live row", error))?;
    sqlx::query("DELETE FROM mesh_node_positions WHERE source = $1 AND node_id = $2")
        .bind(source)
        .bind(node_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| write_error("purge mesh history", error))?;

    tx.commit()
        .await
        .map_err(|error| write_error("commit mesh opt-out", error))?;

    let row = sqlx::query_as::<_, MeshOptoutRow>(
        "SELECT o.id, o.source, o.node_id, o.reason, o.requested_at, o.status, \
                o.revoked_at, o.revoked_by, o.evidence_url, o.notes, o.created_by, \
                u.username AS created_by_username, \
                r.username AS revoked_by_username, o.created_at \
         FROM mesh_node_optouts o \
         LEFT JOIN users u ON u.id = o.created_by \
         LEFT JOIN users r ON r.id = o.revoked_by \
         WHERE o.id = $1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .map_err(|error| query_error("mesh opt-out read-back", error))?;

    Ok(MeshOptoutSummary::from(row))
}

/// Revoke an opt-out. Returns `false` when the id does not exist (an already
/// revoked row is treated as success).
pub async fn revoke_mesh_optout(
    pool: &PgPool,
    id: i64,
    revoked_by: Uuid,
) -> Result<bool, ApiError> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM mesh_node_optouts WHERE id = $1)")
            .bind(id)
            .fetch_one(pool)
            .await
            .map_err(|error| query_error("mesh opt-out exists", error))?;
    if !exists {
        return Ok(false);
    }

    sqlx::query(
        "UPDATE mesh_node_optouts
         SET status = 'REVOKED', revoked_at = now(), revoked_by = $2
         WHERE id = $1 AND revoked_at IS NULL",
    )
    .bind(id)
    .bind(revoked_by)
    .execute(pool)
    .await
    .map_err(|error| write_error("revoke mesh opt-out", error))?;

    Ok(true)
}

fn query_error(context: &'static str, error: sqlx::Error) -> ApiError {
    super::query_error(context, "mesh query failed", "mesh data unavailable", error)
}

fn write_error(context: &'static str, error: sqlx::Error) -> ApiError {
    tracing::error!(%error, context, "mesh write failed");
    ApiError::internal("aktualizacja opt-outu mesh jest niedostępna")
}
