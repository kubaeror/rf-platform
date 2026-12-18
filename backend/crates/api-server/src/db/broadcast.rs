//! Phase C11 UKE broadcast read queries.
//!
//! Two sources feed the `broadcast_*` tables: `UKE_DAB` and `UKE_DVB`. Rows are
//! only visible while the requested source is enabled and licence-approved,
//! matching the aviation, LoRaWAN, and air-quality pending gates. The DVB
//! surface additionally hides the stored `5G_BROADCAST` experiment without
//! deleting it. The internal `raw` column is never selected: it carries the
//! source CSV row and tender metadata that must not reach the API or a map
//! tile.
//!
//! Official broadcast identifiers (EId, SId, ONID/NID/TSID, LCN) are nullable
//! and are never inferred here; UKE publishes transmitter permits only. A
//! DAB MUXR3 block layer is not an ensemble. History stays in
//! `broadcast_transmitter_history` and is not exposed by this module.

use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use super::{like_pattern, push_search_contains, push_search_rank_order, search_term};
use crate::db::stations::{Bbox, Pagination};
use crate::error::ApiError;
use crate::models::{
    BroadcastMultiplex, BroadcastNetwork, BroadcastNetworkDetail, BroadcastSite,
    BroadcastSiteDetail, BroadcastSource, BroadcastSummary, BroadcastTransmitter,
    BroadcastTransmitterNetwork, Page,
};

/// A UKE broadcast service exposed under `/api/v1/broadcast/{service}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BroadcastService {
    Dab,
    Dvb,
}

impl BroadcastService {
    /// The `source_catalog` key that owns the rows for this service.
    pub const fn source_key(self) -> &'static str {
        match self {
            Self::Dab => "UKE_DAB",
            Self::Dvb => "UKE_DVB",
        }
    }

    /// The URL path segment that selects this service.
    pub const fn path(self) -> &'static str {
        match self {
            Self::Dab => "dab",
            Self::Dvb => "dvb",
        }
    }

    /// SQL fragment that hides the stored 5G experiment from the DVB surface.
    ///
    /// The fragment assumes a `broadcast_networks n` alias in scope. It is a
    /// trusted constant, never user input, so it may be pushed into a
    /// `QueryBuilder` verbatim. DAB keeps the empty fragment.
    pub const fn exclude_5g_sql(self) -> &'static str {
        match self {
            Self::Dab => "",
            Self::Dvb => "AND n.standard <> '5G_BROADCAST'",
        }
    }

    pub fn from_path(value: &str) -> Option<Self> {
        match value {
            "dab" => Some(Self::Dab),
            "dvb" => Some(Self::Dvb),
            _ => None,
        }
    }
}

/// Fallback freshness window when the source row has no override: 60 days,
/// enough for a monthly snapshot plus a missed refresh.
const DEFAULT_STALE_AFTER_SECS: i64 = 5_184_000;

/// Filters for `GET /api/v1/broadcast/{service}/networks`.
#[derive(Debug, Clone, Default)]
pub struct BroadcastNetworkFilters {
    pub q: Option<String>,
    pub scope: Option<String>,
}

/// Filters for `GET /api/v1/broadcast/{service}/sites`.
#[derive(Debug, Clone, Default)]
pub struct BroadcastSiteFilters {
    pub q: Option<String>,
    pub bbox: Option<Bbox>,
    pub voivodeship: Option<String>,
    pub network: Option<String>,
    /// When true and `q` is set, unified search orders by prefix match,
    /// trigram similarity, then lower(name) and id.
    pub rank_by_relevance: bool,
}

/// Aggregate counts for one service. The visible-network CTE applies the source
/// gate and the trusted 5G exclusion once; every count joins through it so the
/// hidden experiment cannot leak into a site or transmitter total.
///
/// The site count requires a visible (non-5G) transmitter. Worker-created DAB
/// sites are always built from transmitter rows, so this preserves the C11a
/// DAB site count; DVB needs the predicate to drop 5G-only sites.
fn summary_sql(service: BroadcastService) -> String {
    format!(
        "WITH visible_networks AS ( \
             SELECT n.id \
             FROM broadcast_networks n \
             JOIN source_catalog sc ON sc.key = n.source_key \
              AND sc.enabled AND sc.license_status = 'approved' \
             WHERE n.source_key = $1 {exclude} \
         ) \
         SELECT \
             (SELECT count(*) FROM visible_networks) AS network_count, \
             (SELECT count(*) FROM broadcast_multiplexes m \
              JOIN visible_networks n ON n.id = m.network_id \
              WHERE m.source_key = $1) AS multiplex_count, \
             (SELECT count(*) FROM broadcast_sites s \
              WHERE s.source_key = $1 \
                AND EXISTS ( \
                    SELECT 1 FROM broadcast_transmitters t \
                    JOIN broadcast_multiplexes m ON m.id = t.multiplex_id \
                    JOIN visible_networks n ON n.id = m.network_id \
                    WHERE t.site_id = s.id AND t.source_key = $1 \
                )) AS site_count, \
             (SELECT count(*) FROM broadcast_transmitters t \
              JOIN broadcast_multiplexes m ON m.id = t.multiplex_id \
              JOIN visible_networks n ON n.id = m.network_id \
              WHERE t.source_key = $1 AND t.is_current) AS transmitter_count, \
             (SELECT max(t.last_seen) FROM broadcast_transmitters t \
              JOIN broadcast_multiplexes m ON m.id = t.multiplex_id \
              JOIN visible_networks n ON n.id = m.network_id \
              WHERE t.source_key = $1 AND t.is_current) AS as_of",
        exclude = service.exclude_5g_sql()
    )
}

const NETWORK_COLUMNS: &str = "\
    SELECT n.id, n.network_key AS key, n.label, n.standard, n.scope, n.operator, \
           n.is_experimental, n.first_seen, n.last_seen, \
           count(DISTINCT m.id) AS multiplex_count, \
           count(DISTINCT t.site_id) FILTER (WHERE t.is_current) AS site_count, \
           count(t.id) FILTER (WHERE t.is_current) AS transmitter_count \
    FROM broadcast_networks n \
    JOIN source_catalog sc ON sc.key = n.source_key \
     AND sc.enabled AND sc.license_status = 'approved' \
    LEFT JOIN broadcast_multiplexes m ON m.network_id = n.id \
    LEFT JOIN broadcast_transmitters t ON t.multiplex_id = m.id";

const MULTIPLEX_COLUMNS: &str = "\
    SELECT m.id, m.mux_key AS key, m.block_or_channel AS block, m.frequency_hz, \
           m.bandwidth_hz, m.region_label, m.status, m.official_ensemble_id, \
           m.official_network_id, m.official_transport_stream_id, \
           m.valid_from, m.valid_to, \
           count(DISTINCT t.site_id) FILTER (WHERE t.is_current) AS site_count, \
           count(t.id) FILTER (WHERE t.is_current) AS transmitter_count \
    FROM broadcast_multiplexes m \
    LEFT JOIN broadcast_transmitters t ON t.multiplex_id = m.id \
    WHERE m.network_id = $1 \
    GROUP BY m.id \
    ORDER BY m.block_or_channel, m.id";

const TRANSMITTER_COLUMNS: &str = "\
    SELECT t.id, t.site_id, s.external_id AS site_external_id, \
           s.name AS site_name, n.id AS network_id, n.network_key AS network_key, \
           n.label AS network_label, m.id AS multiplex_id, \
           m.mux_key AS multiplex_key, m.block_or_channel AS block, \
           m.frequency_hz, m.bandwidth_hz, t.decision_number, t.decision_date, \
           t.permit_status, t.is_experimental, t.is_current, \
           t.erp_watts::float8 AS erp_watts, t.erp_dbw::float8 AS erp_dbw, \
           t.antenna_height_agl_m::float8 AS antenna_height_agl_m, \
           t.site_height_amsl_m::float8 AS site_height_amsl_m, \
           t.polarization, t.antenna_type, t.antenna_configuration, \
           t.radiation_pattern, t.system, t.valid_from, t.valid_to, \
           t.first_seen, t.last_seen \
    FROM broadcast_transmitters t \
    JOIN broadcast_sites s ON s.id = t.site_id \
    JOIN broadcast_multiplexes m ON m.id = t.multiplex_id \
    JOIN broadcast_networks n ON n.id = m.network_id \
    JOIN source_catalog sc ON sc.key = t.source_key \
     AND sc.enabled AND sc.license_status = 'approved'";

/// Exact expression of `broadcast_sites_search_trgm_idx` (migration 0056).
const SITE_SEARCH_EXPR: &str =
    "rf_unaccent(lower(coalesce(s.name,'') || ' ' || coalesce(s.city,'')))";
/// Exact expression of `broadcast_sites_search_details_trgm_idx` (migration
/// 0056) for the legacy address/external_id/voivodeship OR branch.
const SITE_DETAILS_SEARCH_EXPR: &str = "rf_unaccent(lower(coalesce(s.address,'') || ' ' || coalesce(s.external_id,'') || ' ' || coalesce(s.voivodeship,'')))";

// The network join hides the stored 5G experiment while keeping the site row
// null-extended. Filtering 5G in WHERE would drop a site whose only current
// transmitters are 5G even when it also has an expired non-5G permit, making
// the list disagree with the summary site count. DAB has no 5G rows, so the
// join predicate leaves its sites unchanged.
const SITE_COLUMNS: &str = "\
    SELECT s.id, s.source_key, s.external_id, s.name, s.city, s.address, \
           s.voivodeship, s.site_type, \
           s.height_amsl_m::float8 AS height_amsl_m, \
           ST_Y(s.location::geometry)::float8 AS lat, \
           ST_X(s.location::geometry)::float8 AS lon, \
           catalog.license, catalog.attribution, \
           count(t.id) FILTER (WHERE n.id IS NOT NULL) AS transmitter_count, \
           COALESCE( \
               array_agg(DISTINCT n.label ORDER BY n.label) \
                   FILTER (WHERE t.id IS NOT NULL AND n.id IS NOT NULL), \
               '{}' \
           ) AS networks, \
           COALESCE( \
               array_agg(DISTINCT m.block_or_channel ORDER BY m.block_or_channel) \
                   FILTER (WHERE t.id IS NOT NULL AND n.id IS NOT NULL), \
               '{}' \
           ) AS blocks \
    FROM broadcast_sites s \
    JOIN source_catalog catalog ON catalog.key = s.source_key \
     AND catalog.enabled AND catalog.license_status = 'approved' \
    LEFT JOIN broadcast_transmitters t ON t.site_id = s.id AND t.is_current \
    LEFT JOIN broadcast_multiplexes m ON m.id = t.multiplex_id \
    LEFT JOIN broadcast_networks n ON n.id = m.network_id \
     AND n.standard <> '5G_BROADCAST'";

#[derive(Debug, sqlx::FromRow)]
struct SummaryStatsRow {
    network_count: i64,
    multiplex_count: i64,
    site_count: i64,
    transmitter_count: i64,
    as_of: Option<DateTime<Utc>>,
}

#[derive(Debug, sqlx::FromRow)]
struct SourceRow {
    key: String,
    name: String,
    license: Option<String>,
    attribution: Option<String>,
    terms_url: Option<String>,
    data_freshness: String,
    enabled: bool,
    license_status: String,
    refresh_interval_secs: Option<i32>,
    stale_after_secs: Option<i32>,
    last_success_at: Option<DateTime<Utc>>,
    last_attempt_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
}

impl SourceRow {
    fn stale_after(&self) -> Duration {
        Duration::seconds(i64::from(
            self.stale_after_secs
                .unwrap_or(DEFAULT_STALE_AFTER_SECS as i32),
        ))
    }

    fn into_source(self, now: DateTime<Utc>) -> BroadcastSource {
        let stale = self.last_success_at.is_none_or(|last_success_at| {
            now.signed_duration_since(last_success_at) > self.stale_after()
        });

        BroadcastSource {
            key: self.key,
            name: self.name,
            license: self.license,
            attribution: self.attribution,
            terms_url: self.terms_url,
            data_freshness: self.data_freshness,
            enabled: self.enabled,
            license_status: self.license_status,
            refresh_interval_secs: self.refresh_interval_secs,
            stale_after_secs: self.stale_after_secs,
            last_success_at: self.last_success_at,
            last_attempt_at: self.last_attempt_at,
            last_error: self.last_error,
            stale,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct NetworkRow {
    id: i64,
    key: String,
    label: String,
    standard: String,
    scope: String,
    operator: Option<String>,
    is_experimental: bool,
    multiplex_count: i64,
    site_count: i64,
    transmitter_count: i64,
    first_seen: DateTime<Utc>,
    last_seen: DateTime<Utc>,
}

impl From<NetworkRow> for BroadcastNetwork {
    fn from(row: NetworkRow) -> Self {
        Self {
            id: row.id,
            key: row.key,
            label: row.label,
            standard: row.standard,
            scope: row.scope,
            operator: row.operator,
            is_experimental: row.is_experimental,
            multiplex_count: row.multiplex_count,
            site_count: row.site_count,
            transmitter_count: row.transmitter_count,
            first_seen: row.first_seen,
            last_seen: row.last_seen,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct MultiplexRow {
    id: i64,
    key: String,
    block: String,
    frequency_hz: i64,
    bandwidth_hz: i32,
    region_label: Option<String>,
    status: String,
    official_ensemble_id: Option<i32>,
    official_network_id: Option<i32>,
    official_transport_stream_id: Option<i32>,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
    site_count: i64,
    transmitter_count: i64,
}

impl MultiplexRow {
    fn into_multiplex(self, transmitters: Vec<BroadcastTransmitter>) -> BroadcastMultiplex {
        BroadcastMultiplex {
            id: self.id,
            key: self.key,
            block: self.block,
            frequency_hz: self.frequency_hz,
            bandwidth_hz: self.bandwidth_hz,
            region_label: self.region_label,
            status: self.status,
            official_ensemble_id: self.official_ensemble_id,
            official_network_id: self.official_network_id,
            official_transport_stream_id: self.official_transport_stream_id,
            valid_from: self.valid_from,
            valid_to: self.valid_to,
            site_count: self.site_count,
            transmitter_count: self.transmitter_count,
            transmitters,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct SiteRow {
    id: i64,
    source_key: String,
    external_id: String,
    name: String,
    city: Option<String>,
    address: Option<String>,
    voivodeship: Option<String>,
    site_type: Option<String>,
    height_amsl_m: Option<f64>,
    lat: Option<f64>,
    lon: Option<f64>,
    license: Option<String>,
    attribution: Option<String>,
    transmitter_count: i64,
    networks: Vec<String>,
    blocks: Vec<String>,
}

impl From<SiteRow> for BroadcastSite {
    fn from(row: SiteRow) -> Self {
        Self {
            id: row.id,
            source_key: row.source_key,
            external_id: row.external_id,
            name: row.name,
            city: row.city,
            address: row.address,
            voivodeship: row.voivodeship,
            site_type: row.site_type,
            height_amsl_m: row.height_amsl_m,
            lat: row.lat,
            lon: row.lon,
            transmitter_count: row.transmitter_count,
            networks: row.networks,
            blocks: row.blocks,
            license: row.license,
            attribution: row.attribution,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct TransmitterRow {
    id: i64,
    site_id: i64,
    site_external_id: String,
    site_name: String,
    network_id: i64,
    network_key: String,
    network_label: String,
    multiplex_id: i64,
    multiplex_key: String,
    block: String,
    frequency_hz: i64,
    bandwidth_hz: i32,
    decision_number: String,
    decision_date: Option<NaiveDate>,
    permit_status: String,
    is_experimental: bool,
    is_current: bool,
    erp_watts: Option<f64>,
    erp_dbw: Option<f64>,
    antenna_height_agl_m: Option<f64>,
    site_height_amsl_m: Option<f64>,
    polarization: Option<String>,
    antenna_type: Option<String>,
    antenna_configuration: Option<String>,
    radiation_pattern: Option<serde_json::Value>,
    system: String,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
    first_seen: DateTime<Utc>,
    last_seen: DateTime<Utc>,
}

impl From<TransmitterRow> for BroadcastTransmitter {
    fn from(row: TransmitterRow) -> Self {
        Self {
            id: row.id,
            site_id: row.site_id,
            site_external_id: row.site_external_id,
            site_name: row.site_name,
            network: BroadcastTransmitterNetwork {
                id: row.network_id,
                key: row.network_key,
                label: row.network_label,
            },
            multiplex_id: row.multiplex_id,
            multiplex_key: row.multiplex_key,
            block: row.block,
            frequency_hz: row.frequency_hz,
            bandwidth_hz: row.bandwidth_hz,
            decision_number: row.decision_number,
            decision_date: row.decision_date,
            permit_status: row.permit_status,
            is_experimental: row.is_experimental,
            is_current: row.is_current,
            erp_watts: row.erp_watts,
            erp_dbw: row.erp_dbw,
            antenna_height_agl_m: row.antenna_height_agl_m,
            site_height_amsl_m: row.site_height_amsl_m,
            polarization: row.polarization,
            antenna_type: row.antenna_type,
            antenna_configuration: row.antenna_configuration,
            radiation_pattern: row.radiation_pattern,
            system: row.system,
            valid_from: row.valid_from,
            valid_to: row.valid_to,
            first_seen: row.first_seen,
            last_seen: row.last_seen,
        }
    }
}

/// Aggregate network, multiplex, site, and current-transmitter counts plus the
/// source freshness window. A closed source gate yields zero counts, and the
/// DVB service never counts the stored 5G experiment.
pub async fn summary(
    pool: &PgPool,
    service: BroadcastService,
) -> Result<BroadcastSummary, ApiError> {
    let now = Utc::now();
    let source = load_source(pool, service).await?;
    let stale_after = source.as_ref().map_or(
        Duration::seconds(DEFAULT_STALE_AFTER_SECS),
        SourceRow::stale_after,
    );

    // The only dynamic fragment is `BroadcastService::exclude_5g_sql`, a
    // trusted constant selected by the path enum; the source key stays bound.
    let sql = sqlx::AssertSqlSafe(summary_sql(service));
    let stats = sqlx::query_as::<_, SummaryStatsRow>(sql)
        .bind(service.source_key())
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("broadcast summary", error))?;

    let stale = stats
        .as_of
        .is_none_or(|as_of| now.signed_duration_since(as_of) > stale_after);

    Ok(BroadcastSummary {
        service: service.path().to_string(),
        source_key: service.source_key().to_string(),
        generated_at: now,
        network_count: stats.network_count,
        multiplex_count: stats.multiplex_count,
        site_count: stats.site_count,
        transmitter_count: stats.transmitter_count,
        as_of: stats.as_of,
        stale,
        source: source.map(|row| row.into_source(now)),
    })
}

/// List visible networks ordered by label and id for stable pagination.
pub async fn list_networks(
    pool: &PgPool,
    service: BroadcastService,
    filters: &BroadcastNetworkFilters,
    page: Pagination,
) -> Result<Page<BroadcastNetwork>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(NETWORK_COLUMNS);
    push_network_scope(&mut query, service);
    push_network_filters(&mut query, filters);
    query.push(" GROUP BY n.id ORDER BY n.label, n.id LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<NetworkRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("broadcast network list", error))?;

    let total = network_count(pool, service, filters).await?;

    Ok(Page {
        items: rows.into_iter().map(BroadcastNetwork::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// One visible network with every block layer and its transmitters.
///
/// The counts describe current transmitters, while the nested transmitter
/// array keeps expired permits with an explicit `is_current = false` so a
/// detail view can still explain an expired experimental layer.
pub async fn get_network(
    pool: &PgPool,
    service: BroadcastService,
    key: &str,
) -> Result<Option<BroadcastNetworkDetail>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(NETWORK_COLUMNS);
    push_network_scope(&mut query, service);
    query.push(" AND n.network_key = ");
    query.push_bind(key);
    query.push(" GROUP BY n.id");

    let network = query
        .build_query_as::<NetworkRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| query_error("broadcast network detail", error))?;

    let Some(network) = network else {
        return Ok(None);
    };

    let multiplexes = sqlx::query_as::<_, MultiplexRow>(MULTIPLEX_COLUMNS)
        .bind(network.id)
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("broadcast network multiplexes", error))?;

    let mut transmitters = QueryBuilder::<Postgres>::new(TRANSMITTER_COLUMNS);
    transmitters.push(" WHERE n.id = ");
    transmitters.push_bind(network.id);
    push_transmitter_scope(&mut transmitters, service);
    transmitters.push(" ORDER BY m.block_or_channel, lower(s.name), t.id");

    let rows = transmitters
        .build_query_as::<TransmitterRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("broadcast network transmitters", error))?;

    let mut by_multiplex: HashMap<i64, Vec<BroadcastTransmitter>> = HashMap::new();
    for row in rows {
        by_multiplex
            .entry(row.multiplex_id)
            .or_default()
            .push(BroadcastTransmitter::from(row));
    }

    Ok(Some(BroadcastNetworkDetail {
        network: BroadcastNetwork::from(network),
        multiplexes: multiplexes
            .into_iter()
            .map(|row| {
                let transmitters = by_multiplex.remove(&row.id).unwrap_or_default();
                row.into_multiplex(transmitters)
            })
            .collect(),
    }))
}

/// List visible sites ordered by lower(name) and id for stable pagination.
///
/// A site with no current transmitter is still returned with
/// `transmitter_count = 0` and empty network/block summaries; partial data is
/// normal. The network filter only matches current transmitters.
pub async fn list_sites(
    pool: &PgPool,
    service: BroadcastService,
    filters: &BroadcastSiteFilters,
    page: Pagination,
) -> Result<Page<BroadcastSite>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(SITE_COLUMNS);
    push_site_scope(&mut query, service);
    push_site_filters(&mut query, service, filters);
    query.push(" GROUP BY s.id, catalog.license, catalog.attribution");
    if filters.rank_by_relevance {
        if let Some(q) = filters.q.as_deref() {
            let term = search_term(q);
            push_search_rank_order(&mut query, SITE_SEARCH_EXPR, &term, "lower(s.name)", "s.id");
        } else {
            query.push(" ORDER BY lower(s.name), s.id");
        }
    } else {
        query.push(" ORDER BY lower(s.name), s.id");
    }
    query.push(" LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<SiteRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("broadcast site list", error))?;

    let total = site_count(pool, service, filters).await?;

    Ok(Page {
        items: rows.into_iter().map(BroadcastSite::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// One visible site with its current transmitters.
pub async fn get_site(
    pool: &PgPool,
    service: BroadcastService,
    id: i64,
) -> Result<Option<BroadcastSiteDetail>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(SITE_COLUMNS);
    push_site_scope(&mut query, service);
    query.push(" AND s.id = ");
    query.push_bind(id);
    query.push(" GROUP BY s.id, catalog.license, catalog.attribution");

    let site = query
        .build_query_as::<SiteRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| query_error("broadcast site detail", error))?;

    let Some(site) = site else {
        return Ok(None);
    };

    let mut transmitters = QueryBuilder::<Postgres>::new(TRANSMITTER_COLUMNS);
    transmitters.push(" WHERE t.site_id = ");
    transmitters.push_bind(id);
    push_transmitter_scope(&mut transmitters, service);
    transmitters.push(" AND t.is_current ORDER BY m.block_or_channel, t.id");

    let rows = transmitters
        .build_query_as::<TransmitterRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("broadcast site transmitters", error))?;

    Ok(Some(BroadcastSiteDetail {
        site: BroadcastSite::from(site),
        transmitters: rows.into_iter().map(BroadcastTransmitter::from).collect(),
    }))
}

async fn load_source(
    pool: &PgPool,
    service: BroadcastService,
) -> Result<Option<SourceRow>, ApiError> {
    sqlx::query_as::<_, SourceRow>(
        "SELECT s.key, s.name, s.license, s.attribution, s.terms_url,
                s.data_freshness, s.enabled, s.license_status,
                s.refresh_interval_secs, s.stale_after_secs,
                f.last_success_at, f.last_attempt_at, f.last_error
         FROM source_catalog s
         LEFT JOIN source_freshness f ON f.source_key = s.key
         WHERE s.key = $1",
    )
    .bind(service.source_key())
    .fetch_optional(pool)
    .await
    .map_err(|error| query_error("broadcast source", error))
}

async fn network_count(
    pool: &PgPool,
    service: BroadcastService,
    filters: &BroadcastNetworkFilters,
) -> Result<i64, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT count(*) FROM broadcast_networks n \
         JOIN source_catalog sc ON sc.key = n.source_key \
          AND sc.enabled AND sc.license_status = 'approved'",
    );
    push_network_scope(&mut query, service);
    push_network_filters(&mut query, filters);
    query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("broadcast network count", error))
}

async fn site_count(
    pool: &PgPool,
    service: BroadcastService,
    filters: &BroadcastSiteFilters,
) -> Result<i64, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT count(*) FROM broadcast_sites s \
         JOIN source_catalog catalog ON catalog.key = s.source_key \
          AND catalog.enabled AND catalog.license_status = 'approved'",
    );
    push_site_scope(&mut query, service);
    push_site_filters(&mut query, service, filters);
    query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("broadcast site count", error))
}

fn push_network_scope(query: &mut QueryBuilder<Postgres>, service: BroadcastService) {
    query.push(" WHERE n.source_key = ");
    query.push_bind(service.source_key());
    query.push(" ");
    query.push(service.exclude_5g_sql());
}

fn push_transmitter_scope(query: &mut QueryBuilder<Postgres>, service: BroadcastService) {
    query.push(" AND t.source_key = ");
    query.push_bind(service.source_key());
    query.push(" ");
    query.push(service.exclude_5g_sql());
}

/// Scope sites to the requested source. DVB additionally keeps only sites that
/// have at least one DVB transmitter, so a site owned solely by the stored 5G
/// experiment cannot appear and a shared site stays visible without its 5G
/// transmitters.
fn push_site_scope(query: &mut QueryBuilder<Postgres>, service: BroadcastService) {
    query.push(" WHERE s.source_key = ");
    query.push_bind(service.source_key());

    if service == BroadcastService::Dvb {
        query.push(
            " AND EXISTS ( \
                 SELECT 1 FROM broadcast_transmitters st \
                 JOIN broadcast_multiplexes sm ON sm.id = st.multiplex_id \
                 JOIN broadcast_networks n ON n.id = sm.network_id \
                 WHERE st.site_id = s.id AND st.source_key = ",
        );
        query.push_bind(service.source_key());
        query.push(" ");
        query.push(service.exclude_5g_sql());
        query.push(")");
    }
}

fn push_network_filters(query: &mut QueryBuilder<Postgres>, filters: &BroadcastNetworkFilters) {
    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND (n.label ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR n.network_key ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\')");
    }
    if let Some(scope) = filters.scope.as_deref() {
        query.push(" AND n.scope = ");
        query.push_bind(scope);
    }
}

fn push_site_filters(
    query: &mut QueryBuilder<Postgres>,
    service: BroadcastService,
    filters: &BroadcastSiteFilters,
) {
    if let Some(q) = filters.q.as_deref() {
        let term = search_term(q);
        query.push(" AND (");
        push_search_contains(query, SITE_SEARCH_EXPR, &term);
        query.push(" OR ");
        push_search_contains(query, SITE_DETAILS_SEARCH_EXPR, &term);
        query.push(")");
    }
    if let Some(bbox) = filters.bbox {
        query.push(
            " AND s.location IS NOT NULL AND ST_Intersects(\
             s.location::geometry, ST_MakeEnvelope(",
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
    if let Some(voivodeship) = filters.voivodeship.as_deref() {
        query.push(" AND lower(s.voivodeship) = lower(");
        query.push_bind(voivodeship);
        query.push(")");
    }
    if let Some(network) = filters.network.as_deref() {
        query.push(
            " AND EXISTS ( \
                 SELECT 1 FROM broadcast_transmitters ft \
                 JOIN broadcast_multiplexes fm ON fm.id = ft.multiplex_id \
                 JOIN broadcast_networks n ON n.id = fm.network_id \
                 WHERE ft.site_id = s.id AND ft.is_current \
                   AND ft.source_key = ",
        );
        query.push_bind(service.source_key());
        query.push(" ");
        query.push(service.exclude_5g_sql());
        query.push(" AND (lower(n.network_key) = lower(");
        query.push_bind(network);
        query.push(") OR lower(n.label) = lower(");
        query.push_bind(network);
        query.push(")))");
    }
}

fn query_error(context: &'static str, error: sqlx::Error) -> ApiError {
    super::query_error(
        context,
        "UKE broadcast query failed",
        "broadcast data unavailable",
        error,
    )
}
