//! Phase C8a amateur-network read queries.
//!
//! Five sources feed the `amateur_*` tables: `PZK`, `BRANDMEISTER_TALKGROUPS`,
//! `ALLSTAR`, `M17`, and the disabled `DVREF`. A row is visible only while its
//! network is enabled and its source is enabled and licence-approved, matching
//! the aviation, LoRaWAN, broadcast, and air-quality pending gates. The
//! catalogue still lists a disabled network with zero counts so a UI can show
//! it as pending.
//!
//! `amateur_optouts` is authoritative: a stored row whose
//! `(network_id, external_id)` is opted out is never returned by a list or a
//! detail endpoint. The internal `raw` column is never selected.
//!
//! Summary and network counts are country-scoped (the routes default to `PL`)
//! for nodes and reflectors; talkgroup counts stay global because the
//! BrandMeister talkgroup catalogue has no country column. A `None` country
//! means the full catalogue (`country=all` on the route).
//!
//! No route writes these tables, and nothing here reads the UKE
//! `stations`/`network_sites` or C11 `broadcast_*` tables.

use chrono::{DateTime, Duration, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use super::{like_pattern, push_search_contains, push_search_rank_order, search_term};
use crate::db::stations::{Bbox, Pagination};
use crate::error::ApiError;
use crate::models::{
    AmateurModeCount, AmateurNetwork, AmateurNode, AmateurReflector, AmateurSummary,
    AmateurTalkgroup, Page,
};

/// Fallback freshness window when a source has no stale override: 30 days.
const DEFAULT_STALE_AFTER_SECS: i64 = 2_592_000;

/// Filters for `GET /api/v1/amateur/talkgroups`.
#[derive(Debug, Clone, Default)]
pub struct AmateurTalkgroupFilters {
    pub network: Option<String>,
    pub q: Option<String>,
}

/// Filters for `GET /api/v1/amateur/nodes`.
#[derive(Debug, Clone, Default)]
pub struct AmateurNodeFilters {
    pub network: Option<String>,
    pub mode: Option<String>,
    pub bbox: Option<Bbox>,
    pub q: Option<String>,
    pub status: Option<String>,
    pub country: Option<String>,
    /// When true and `q` is set, unified search orders by prefix match,
    /// trigram similarity, then callsign and id.
    pub rank_by_relevance: bool,
}

/// Filters for `GET /api/v1/amateur/reflectors`.
#[derive(Debug, Clone, Default)]
pub struct AmateurReflectorFilters {
    pub network: Option<String>,
    pub q: Option<String>,
    pub country: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct NetworkRow {
    network_id: String,
    name: String,
    mode: String,
    operator: Option<String>,
    homepage: Option<String>,
    source_key: String,
    license: Option<String>,
    attribution: Option<String>,
    terms_url: Option<String>,
    auth_mode: String,
    enabled: bool,
    license_status: String,
    data_freshness: String,
    stale_after_secs: Option<i32>,
    last_success_at: Option<DateTime<Utc>>,
    node_count: i64,
    talkgroup_count: i64,
    reflector_count: i64,
}

impl NetworkRow {
    fn into_network(self, now: DateTime<Utc>) -> AmateurNetwork {
        let stale_after = Duration::seconds(i64::from(
            self.stale_after_secs
                .unwrap_or(DEFAULT_STALE_AFTER_SECS as i32),
        ));
        let stale = self
            .last_success_at
            .is_none_or(|last_success_at| now.signed_duration_since(last_success_at) > stale_after);

        AmateurNetwork {
            network_id: self.network_id,
            name: self.name,
            mode: self.mode,
            operator: self.operator,
            homepage: self.homepage,
            source_key: self.source_key,
            license: self.license,
            attribution: self.attribution,
            terms_url: self.terms_url,
            auth_mode: self.auth_mode,
            enabled: self.enabled,
            license_status: self.license_status,
            data_freshness: self.data_freshness,
            last_success_at: self.last_success_at,
            stale,
            node_count: self.node_count,
            talkgroup_count: self.talkgroup_count,
            reflector_count: self.reflector_count,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct NodeRow {
    id: i64,
    network_id: String,
    network_name: String,
    external_id: String,
    callsign: Option<String>,
    name: Option<String>,
    modes: Vec<String>,
    freq_hz: Option<i64>,
    offset_hz: Option<i64>,
    color_code: Option<i16>,
    ran: Option<i16>,
    nac: Option<i16>,
    lat: Option<f64>,
    lon: Option<f64>,
    location_text: Option<String>,
    country_code: Option<String>,
    status: Option<String>,
    last_seen_at: Option<DateTime<Utc>>,
    source_key: String,
    license: Option<String>,
    attribution: Option<String>,
    confidence: String,
    fetched_at: DateTime<Utc>,
}

impl From<NodeRow> for AmateurNode {
    fn from(row: NodeRow) -> Self {
        Self {
            id: row.id,
            network_id: row.network_id,
            network_name: row.network_name,
            external_id: row.external_id,
            callsign: row.callsign,
            name: row.name,
            modes: row.modes,
            freq_hz: row.freq_hz,
            offset_hz: row.offset_hz,
            color_code: row.color_code,
            ran: row.ran,
            nac: row.nac,
            lat: row.lat,
            lon: row.lon,
            location_text: row.location_text,
            country_code: row.country_code,
            status: row.status,
            last_seen_at: row.last_seen_at,
            source_key: row.source_key,
            license: row.license,
            attribution: row.attribution,
            confidence: row.confidence,
            fetched_at: row.fetched_at,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct TalkgroupRow {
    id: i64,
    network_id: String,
    network_name: String,
    tgid: i32,
    name: String,
    description: Option<String>,
    country_code: Option<String>,
    language: Option<String>,
    timeslot: Option<i16>,
    bridge: Option<String>,
    external_id: String,
    source_key: String,
    license: Option<String>,
    attribution: Option<String>,
    fetched_at: DateTime<Utc>,
}

impl From<TalkgroupRow> for AmateurTalkgroup {
    fn from(row: TalkgroupRow) -> Self {
        Self {
            id: row.id,
            network_id: row.network_id,
            network_name: row.network_name,
            tgid: row.tgid,
            name: row.name,
            description: row.description,
            country_code: row.country_code,
            language: row.language,
            timeslot: row.timeslot,
            bridge: row.bridge,
            external_id: row.external_id,
            source_key: row.source_key,
            license: row.license,
            attribution: row.attribution,
            fetched_at: row.fetched_at,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct ReflectorRow {
    id: i64,
    network_id: String,
    network_name: String,
    external_id: String,
    designator: Option<String>,
    name: Option<String>,
    modules: Vec<String>,
    host: Option<String>,
    port: Option<i32>,
    country_code: Option<String>,
    sponsor: Option<String>,
    last_verified_at: Option<DateTime<Utc>>,
    source_key: String,
    license: Option<String>,
    attribution: Option<String>,
    fetched_at: DateTime<Utc>,
}

impl From<ReflectorRow> for AmateurReflector {
    fn from(row: ReflectorRow) -> Self {
        Self {
            id: row.id,
            network_id: row.network_id,
            network_name: row.network_name,
            external_id: row.external_id,
            designator: row.designator,
            name: row.name,
            modules: row.modules,
            host: row.host,
            port: row.port,
            country_code: row.country_code,
            sponsor: row.sponsor,
            last_verified_at: row.last_verified_at,
            source_key: row.source_key,
            license: row.license,
            attribution: row.attribution,
            fetched_at: row.fetched_at,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct ModeRow {
    mode: String,
    node_count: i64,
}

/// Aggregate totals per network and per mode plus the shared freshness
/// window. Node/reflector counts and mode totals are scoped to `country`
/// (`None` means global); talkgroup counts stay global. A disabled or pending
/// source contributes no counts, while every network still appears in
/// `networks` so the pending DVRef row is visible in the catalogue.
pub async fn summary(pool: &PgPool, country: Option<&str>) -> Result<AmateurSummary, ApiError> {
    let now = Utc::now();
    let networks = load_networks(pool, now, country).await?;

    let visible: Vec<&AmateurNetwork> = networks.iter().filter(|network| network.enabled).collect();
    let last_success_at = visible
        .iter()
        .filter_map(|network| network.last_success_at)
        .max();
    let stale = visible.is_empty() || visible.iter().all(|network| network.stale);

    let total_nodes = networks.iter().map(|network| network.node_count).sum();
    let total_talkgroups = networks.iter().map(|network| network.talkgroup_count).sum();
    let total_reflectors = networks.iter().map(|network| network.reflector_count).sum();

    let modes = sqlx::query_as::<_, ModeRow>(MODE_COUNTS_SQL)
        .bind(country)
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("amateur mode counts", error))?
        .into_iter()
        .map(|row| AmateurModeCount {
            mode: row.mode,
            node_count: row.node_count,
        })
        .collect();

    Ok(AmateurSummary {
        generated_at: now,
        last_success_at,
        stale,
        total_nodes,
        total_talkgroups,
        total_reflectors,
        networks,
        modes,
    })
}

/// The network catalogue, including disabled networks with zero counts.
pub async fn list_networks(
    pool: &PgPool,
    country: Option<&str>,
    page: Pagination,
) -> Result<Page<AmateurNetwork>, ApiError> {
    let networks = load_networks(pool, Utc::now(), country).await?;
    let total = networks.len() as i64;
    let offset = usize::try_from(page.offset).unwrap_or(usize::MAX);
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);

    Ok(Page {
        items: networks.into_iter().skip(offset).take(limit).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Talkgroups ordered by `(network_id, tgid)` for stable pagination.
pub async fn list_talkgroups(
    pool: &PgPool,
    filters: &AmateurTalkgroupFilters,
    page: Pagination,
) -> Result<Page<AmateurTalkgroup>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(TALKGROUP_COLUMNS);
    push_talkgroup_scope(&mut query);
    push_talkgroup_filters(&mut query, filters);
    query.push(" ORDER BY t.network_id, t.tgid, t.id LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<TalkgroupRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("amateur talkgroup list", error))?;

    let total = talkgroup_count(pool, filters).await?;

    Ok(Page {
        items: rows.into_iter().map(AmateurTalkgroup::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Nodes ordered by `(network_id, external_id)` for stable pagination. The
/// country filter is supplied by the route (default `PL`); a bbox only matches
/// rows with a stored point, so AllStar's table-only rows never appear in a
/// spatial query.
pub async fn list_nodes(
    pool: &PgPool,
    filters: &AmateurNodeFilters,
    page: Pagination,
) -> Result<Page<AmateurNode>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(NODE_COLUMNS);
    push_node_scope(&mut query);
    push_node_filters(&mut query, filters);
    if filters.rank_by_relevance {
        if let Some(q) = filters.q.as_deref() {
            let term = search_term(q);
            push_search_rank_order(&mut query, NODE_SEARCH_EXPR, &term, "n.callsign", "n.id");
        } else {
            query.push(" ORDER BY n.network_id, n.external_id, n.id");
        }
    } else {
        query.push(" ORDER BY n.network_id, n.external_id, n.id");
    }
    query.push(" LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<NodeRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("amateur node list", error))?;

    let total = node_count(pool, filters).await?;

    Ok(Page {
        items: rows.into_iter().map(AmateurNode::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// One visible node by network and stable external id.
pub async fn get_node(
    pool: &PgPool,
    network_id: &str,
    external_id: &str,
) -> Result<Option<AmateurNode>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(NODE_COLUMNS);
    push_node_scope(&mut query);
    query.push(" AND lower(n.network_id) = lower(");
    query.push_bind(network_id);
    query.push(") AND n.external_id = ");
    query.push_bind(external_id);

    query
        .build_query_as::<NodeRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| query_error("amateur node detail", error))
        .map(|row| row.map(AmateurNode::from))
}

/// Reflectors ordered by `(network_id, designator)` for stable pagination.
pub async fn list_reflectors(
    pool: &PgPool,
    filters: &AmateurReflectorFilters,
    page: Pagination,
) -> Result<Page<AmateurReflector>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(REFLECTOR_COLUMNS);
    push_reflector_scope(&mut query);
    push_reflector_filters(&mut query, filters);
    query.push(" ORDER BY r.network_id, r.designator, r.id LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<ReflectorRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("amateur reflector list", error))?;

    let total = reflector_count(pool, filters).await?;

    Ok(Page {
        items: rows.into_iter().map(AmateurReflector::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

async fn load_networks(
    pool: &PgPool,
    now: DateTime<Utc>,
    country: Option<&str>,
) -> Result<Vec<AmateurNetwork>, ApiError> {
    sqlx::query_as::<_, NetworkRow>(NETWORK_SQL)
        .bind(country)
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("amateur network catalogue", error))
        .map(|rows| rows.into_iter().map(|row| row.into_network(now)).collect())
}

async fn talkgroup_count(
    pool: &PgPool,
    filters: &AmateurTalkgroupFilters,
) -> Result<i64, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT count(*)");
    query.push(TALKGROUP_FROM);
    push_talkgroup_scope(&mut query);
    push_talkgroup_filters(&mut query, filters);
    query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("amateur talkgroup count", error))
}

async fn node_count(pool: &PgPool, filters: &AmateurNodeFilters) -> Result<i64, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT count(*)");
    query.push(NODE_FROM);
    push_node_scope(&mut query);
    push_node_filters(&mut query, filters);
    query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("amateur node count", error))
}

async fn reflector_count(
    pool: &PgPool,
    filters: &AmateurReflectorFilters,
) -> Result<i64, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT count(*)");
    query.push(REFLECTOR_FROM);
    push_reflector_scope(&mut query);
    push_reflector_filters(&mut query, filters);
    query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("amateur reflector count", error))
}

const NETWORK_SQL: &str = "\
    SELECT n.network_id, n.name, n.mode, n.operator, n.homepage, n.source_key, \
           COALESCE(n.license, sc.license) AS license, \
           COALESCE(n.attribution, sc.attribution) AS attribution, \
           sc.terms_url, n.auth_mode, \
           (n.enabled AND sc.enabled AND sc.license_status = 'approved') AS enabled, \
           sc.license_status, sc.data_freshness, sc.stale_after_secs, \
           f.last_success_at, \
           CASE WHEN n.enabled AND sc.enabled AND sc.license_status = 'approved' \
                THEN (SELECT count(*) FROM amateur_nodes x \
                      WHERE x.network_id = n.network_id \
                        AND ($1::text IS NULL OR lower(x.country_code) = lower($1)) \
                        AND NOT EXISTS ( \
                            SELECT 1 FROM amateur_optouts o \
                            WHERE o.network_id = x.network_id \
                              AND o.external_id = x.external_id)) \
                ELSE 0 END AS node_count, \
           CASE WHEN n.enabled AND sc.enabled AND sc.license_status = 'approved' \
                THEN (SELECT count(*) FROM amateur_talkgroups x \
                      WHERE x.network_id = n.network_id \
                        AND NOT EXISTS ( \
                            SELECT 1 FROM amateur_optouts o \
                            WHERE o.network_id = x.network_id \
                              AND o.external_id = x.external_id)) \
                ELSE 0 END AS talkgroup_count, \
           CASE WHEN n.enabled AND sc.enabled AND sc.license_status = 'approved' \
                THEN (SELECT count(*) FROM amateur_reflectors x \
                      WHERE x.network_id = n.network_id \
                        AND ($1::text IS NULL OR lower(x.country_code) = lower($1)) \
                        AND NOT EXISTS ( \
                            SELECT 1 FROM amateur_optouts o \
                            WHERE o.network_id = x.network_id \
                              AND o.external_id = x.external_id)) \
                ELSE 0 END AS reflector_count \
    FROM amateur_networks n \
    JOIN source_catalog sc ON sc.key = n.source_key \
    LEFT JOIN source_freshness f ON f.source_key = n.source_key \
    ORDER BY n.network_id";

const MODE_COUNTS_SQL: &str = "\
    SELECT node_mode.mode AS mode, count(*) AS node_count \
    FROM amateur_nodes n \
    JOIN amateur_networks net ON net.network_id = n.network_id \
    JOIN source_catalog sc ON sc.key = n.source_key \
    CROSS JOIN LATERAL unnest(n.modes) AS node_mode(mode) \
    WHERE net.enabled AND sc.enabled AND sc.license_status = 'approved' \
      AND ($1::text IS NULL OR lower(n.country_code) = lower($1)) \
      AND NOT EXISTS ( \
          SELECT 1 FROM amateur_optouts o \
          WHERE o.network_id = n.network_id AND o.external_id = n.external_id) \
    GROUP BY node_mode.mode \
    ORDER BY node_mode.mode";

const NODE_FROM: &str = "\
    FROM amateur_nodes n \
    JOIN amateur_networks net ON net.network_id = n.network_id \
    JOIN source_catalog sc ON sc.key = n.source_key";

/// Exact expression of `amateur_nodes_search_trgm_idx` (migration 0056).
const NODE_SEARCH_EXPR: &str =
    "rf_unaccent(lower(coalesce(n.callsign,'') || ' ' || coalesce(n.name,'')))";
/// Exact expression of `amateur_nodes_search_details_trgm_idx` (migration
/// 0056) for the legacy location_text/external_id OR branch.
const NODE_DETAILS_SEARCH_EXPR: &str =
    "rf_unaccent(lower(coalesce(n.location_text,'') || ' ' || coalesce(n.external_id,'')))";

const NODE_COLUMNS: &str = "\
    SELECT n.id, n.network_id, net.name AS network_name, n.external_id, \
           n.callsign, n.name, n.modes, n.freq_hz, n.offset_hz, n.color_code, \
           n.ran, n.nac, \
           ST_Y(n.location::geometry)::float8 AS lat, \
           ST_X(n.location::geometry)::float8 AS lon, \
           n.location_text, n.country_code, n.status, n.last_seen_at, \
           n.source_key, COALESCE(n.license, sc.license) AS license, \
           COALESCE(n.attribution, sc.attribution) AS attribution, \
           n.confidence, n.fetched_at \
    FROM amateur_nodes n \
    JOIN amateur_networks net ON net.network_id = n.network_id \
    JOIN source_catalog sc ON sc.key = n.source_key";

const TALKGROUP_FROM: &str = "\
    FROM amateur_talkgroups t \
    JOIN amateur_networks net ON net.network_id = t.network_id \
    JOIN source_catalog sc ON sc.key = t.source_key";

const TALKGROUP_COLUMNS: &str = "\
    SELECT t.id, t.network_id, net.name AS network_name, t.tgid, t.name, \
           t.description, t.country_code, t.language, t.timeslot, t.bridge, \
           t.external_id, t.source_key, \
           COALESCE(net.license, sc.license) AS license, \
           COALESCE(net.attribution, sc.attribution) AS attribution, t.fetched_at \
    FROM amateur_talkgroups t \
    JOIN amateur_networks net ON net.network_id = t.network_id \
    JOIN source_catalog sc ON sc.key = t.source_key";

const REFLECTOR_FROM: &str = "\
    FROM amateur_reflectors r \
    JOIN amateur_networks net ON net.network_id = r.network_id \
    JOIN source_catalog sc ON sc.key = r.source_key";

const REFLECTOR_COLUMNS: &str = "\
    SELECT r.id, r.network_id, net.name AS network_name, r.external_id, \
           r.designator, r.name, r.modules, r.host, r.port, r.country_code, \
           r.sponsor, r.last_verified_at, r.source_key, \
           COALESCE(r.license, sc.license) AS license, \
           COALESCE(r.attribution, sc.attribution) AS attribution, r.fetched_at \
    FROM amateur_reflectors r \
    JOIN amateur_networks net ON net.network_id = r.network_id \
    JOIN source_catalog sc ON sc.key = r.source_key";

fn push_node_scope(query: &mut QueryBuilder<Postgres>) {
    query.push(
        " WHERE net.enabled AND sc.enabled AND sc.license_status = 'approved' \
           AND NOT EXISTS ( \
               SELECT 1 FROM amateur_optouts o \
               WHERE o.network_id = n.network_id AND o.external_id = n.external_id)",
    );
}

fn push_node_filters(query: &mut QueryBuilder<Postgres>, filters: &AmateurNodeFilters) {
    if let Some(network) = filters.network.as_deref() {
        query.push(" AND lower(n.network_id) = lower(");
        query.push_bind(network);
        query.push(")");
    }
    if let Some(mode) = filters.mode.as_deref() {
        query.push(
            " AND EXISTS ( \
                 SELECT 1 FROM unnest(n.modes) AS node_mode(mode) \
                 WHERE lower(node_mode.mode) = lower(",
        );
        query.push_bind(mode);
        query.push("))");
    }
    if let Some(status) = filters.status.as_deref() {
        query.push(" AND lower(n.status) = lower(");
        query.push_bind(status);
        query.push(")");
    }
    if let Some(country) = filters.country.as_deref() {
        query.push(" AND lower(n.country_code) = lower(");
        query.push_bind(country);
        query.push(")");
    }
    if let Some(bbox) = filters.bbox {
        query.push(
            " AND n.location IS NOT NULL AND ST_Intersects(\
             n.location::geometry, ST_MakeEnvelope(",
        );
        query.push_bind(bbox.min_lon);
        query.push(", ");
        query.push_bind(bbox.min_lat);
        query.push(", ");
        query.push_bind(bbox.max_lon);
        query.push(", ");
        query.push_bind(bbox.max_lat);
        query.push(", 4326))");
    }
    if let Some(q) = filters.q.as_deref() {
        let term = search_term(q);
        query.push(" AND (");
        push_search_contains(query, NODE_SEARCH_EXPR, &term);
        query.push(" OR ");
        push_search_contains(query, NODE_DETAILS_SEARCH_EXPR, &term);
        query.push(")");
    }
}

fn push_talkgroup_scope(query: &mut QueryBuilder<Postgres>) {
    query.push(
        " WHERE net.enabled AND sc.enabled AND sc.license_status = 'approved' \
           AND NOT EXISTS ( \
               SELECT 1 FROM amateur_optouts o \
               WHERE o.network_id = t.network_id AND o.external_id = t.external_id)",
    );
}

fn push_talkgroup_filters(query: &mut QueryBuilder<Postgres>, filters: &AmateurTalkgroupFilters) {
    if let Some(network) = filters.network.as_deref() {
        query.push(" AND lower(t.network_id) = lower(");
        query.push_bind(network);
        query.push(")");
    }
    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND (t.name ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR t.description ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR t.external_id ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR t.tgid::text ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\')");
    }
}

fn push_reflector_scope(query: &mut QueryBuilder<Postgres>) {
    query.push(
        " WHERE net.enabled AND sc.enabled AND sc.license_status = 'approved' \
           AND NOT EXISTS ( \
               SELECT 1 FROM amateur_optouts o \
               WHERE o.network_id = r.network_id AND o.external_id = r.external_id)",
    );
}

fn push_reflector_filters(query: &mut QueryBuilder<Postgres>, filters: &AmateurReflectorFilters) {
    if let Some(network) = filters.network.as_deref() {
        query.push(" AND lower(r.network_id) = lower(");
        query.push_bind(network);
        query.push(")");
    }
    if let Some(country) = filters.country.as_deref() {
        query.push(" AND lower(r.country_code) = lower(");
        query.push_bind(country);
        query.push(")");
    }
    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND (r.designator ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR r.name ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR r.sponsor ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR r.external_id ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\')");
    }
}

fn query_error(context: &'static str, error: sqlx::Error) -> ApiError {
    super::query_error(
        context,
        "amateur network query failed",
        "amateur network data unavailable",
        error,
    )
}
