//! Station read queries.
//!
//! Current reads use the live `stations`/`station_channels` and
//! `station_sources` tables; `as_of` reads use the append-only state-history
//! mirrors for station, channel, and source provenance state. Historical
//! provenance is only available from snapshots recorded after the source
//! history backfill; older dates return an empty source list. The
//! `station_sources.raw` column is never selected or stored in history.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use uuid::Uuid;

use super::{push_search_contains, push_search_rank_order};
use crate::error::ApiError;
use crate::models::{
    ChannelSummary, GeoPoint, HistoryItem, Page, SourceSummary, StationDetail, StationSummary,
};

/// A validated bounding box in WGS84 decimal degrees.
#[derive(Debug, Clone, Copy)]
pub struct Bbox {
    pub min_lon: f64,
    pub min_lat: f64,
    pub max_lon: f64,
    pub max_lat: f64,
}

/// A clamped page request.
#[derive(Debug, Clone, Copy)]
pub struct Pagination {
    pub limit: i64,
    pub offset: i64,
}

/// A validated ordering for the station list.
///
/// `Name` is the default. Every variant ends with the stable id tie-breaker so
/// pagination cannot repeat or skip rows that share a sort key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StationSort {
    #[default]
    Name,
    NameDesc,
    Status,
    SourceType,
    Kind,
    ValidTo,
}

impl StationSort {
    /// The accepted `sort` values, in the order shown to clients.
    pub const VALUES: &'static str = "name, name_desc, status, source_type, kind, valid_to";

    /// Parses an allowlisted `sort` value.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "name" => Some(Self::Name),
            "name_desc" => Some(Self::NameDesc),
            "status" => Some(Self::Status),
            "source_type" => Some(Self::SourceType),
            "kind" => Some(Self::Kind),
            "valid_to" => Some(Self::ValidTo),
            _ => None,
        }
    }

    /// The primary `ORDER BY` expression.
    ///
    /// Station names use the Polish ICU collation so diacritics follow the
    /// Polish alphabet instead of the en_US cluster default.
    fn order_by(self) -> &'static str {
        match self {
            Self::Name => "s.station_name COLLATE \"pl-PL-x-icu\" ASC NULLS LAST",
            Self::NameDesc => "s.station_name COLLATE \"pl-PL-x-icu\" DESC NULLS LAST",
            Self::Status => "s.status ASC",
            Self::SourceType => "s.source_type ASC",
            Self::Kind => "s.station_kind ASC",
            Self::ValidTo => "s.valid_to ASC NULLS LAST",
        }
    }

    /// The direction shared by the primary key and its id tie-breaker.
    fn direction(self) -> &'static str {
        match self {
            Self::NameDesc => "DESC",
            _ => "ASC",
        }
    }
}

/// Pushes the `ORDER BY` clause for the station summary list.
///
/// `id_column` is the stable identity column of the queried relation: `s.id`
/// for the live table and `s.station_id` for the state-history subquery.
fn push_station_order(builder: &mut QueryBuilder<Postgres>, sort: StationSort, id_column: &str) {
    builder.push(" ORDER BY ");
    builder.push(sort.order_by());
    builder.push(", ");
    builder.push(id_column);
    builder.push(" ");
    builder.push(sort.direction());
}

/// Relevance ordering for unified search when a query is present.
fn push_station_search_order(
    builder: &mut QueryBuilder<Postgres>,
    filters: &StationFilters,
    id_column: &str,
) {
    if filters.rank_by_relevance
        && let Some(q) = filters.q.as_deref()
    {
        let rank_expr = if filters.extended_q {
            SEARCH_EXPR
        } else {
            BASE_SEARCH_EXPR
        };
        push_search_rank_order(
            builder,
            rank_expr,
            q,
            "s.station_name COLLATE \"pl-PL-x-icu\"",
            id_column,
        );
        return;
    }
    push_station_order(builder, filters.sort, id_column);
}

/// Filters shared by the current and historical station list.
#[derive(Debug, Clone, Default)]
pub struct StationFilters {
    pub q: Option<String>,
    pub kind: Option<String>,
    pub status: Option<String>,
    pub source_type: Option<String>,
    pub bbox: Option<Bbox>,
    pub sort: StationSort,
    pub as_of: Option<NaiveDate>,
    /// When true, `q` also matches the operator name and permit number. The
    /// station list keeps its original name/callsign/location fields; unified
    /// search opts in to the wider match set.
    pub extended_q: bool,
    /// When true and `q` is set, unified search orders rows by prefix match,
    /// trigram similarity, then station name and id instead of `sort`.
    pub rank_by_relevance: bool,
}

const SUMMARY_COLUMNS: &str = "\
    s.station_name, s.callsign, s.station_kind, s.network_type, s.source_type, \
    s.status::text AS status, \
    ST_Y(s.location::geometry)::float8 AS lat, \
    ST_X(s.location::geometry)::float8 AS lon, \
    s.location_name, s.location_precision::text AS location_precision, \
    s.valid_to, s.data_quality::text AS data_quality";

/// Exact expression of `stations_search_trgm_idx` (migration 0056). Keep the
/// `COALESCE` order and `rf_unaccent(lower(...))` wrapper identical to the
/// index definition so the trigram GIN index can serve the search predicate.
const SEARCH_EXPR: &str = "rf_unaccent(lower(coalesce(s.station_name,'') || ' ' || coalesce(s.callsign,'') || ' ' || coalesce(s.location_name,'') || ' ' || coalesce(s.permit_number,'')))";
/// Relevance expression for the non-extended station list (which does not
/// project `permit_number`), matching the three base summary fields.
const BASE_SEARCH_EXPR: &str = "rf_unaccent(lower(coalesce(s.station_name,'') || ' ' || coalesce(s.callsign,'') || ' ' || coalesce(s.location_name,'')))";
const OPERATOR_SEARCH_EXPR: &str = "rf_unaccent(lower(coalesce(o.name,'')))";

const DETAIL_COLUMNS: &str = "\
    s.station_name, s.callsign, s.station_kind, s.network_type, s.source_type, \
    s.status::text AS status, \
    ST_Y(s.location::geometry)::float8 AS lat, \
    ST_X(s.location::geometry)::float8 AS lon, \
    s.location_name, s.location_precision::text AS location_precision, \
    s.valid_to, s.data_quality::text AS data_quality, \
    s.permit_number, s.permit_status, o.name AS operator_name, s.teryt_code, \
    s.coverage_radius_km::float8 AS coverage_radius_km, \
    ST_Y(s.point_b_location::geometry)::float8 AS point_b_lat, \
    ST_X(s.point_b_location::geometry)::float8 AS point_b_lon, \
    s.link_group_key::text AS link_group_key, \
    s.link_length_km::float8 AS link_length_km, \
    s.link_bearing_deg::float8 AS link_bearing_deg, \
    s.first_seen_snapshot, s.last_seen_snapshot";

const CURRENT_DETAIL_SOURCE: &str = "\
    FROM stations s \
    LEFT JOIN operators o ON o.id = s.operator_id \
    WHERE s.id = ";

const HISTORICAL_DETAIL_SOURCE: &str = "\
    FROM ( \
        SELECT station_id AS id, station_name, callsign, station_kind, network_type, \
               source_type, status, location, location_name, location_precision, \
               valid_to, data_quality, permit_number, permit_status, operator_id, \
               teryt_code, coverage_radius_km, point_b_location, link_group_key, \
               link_length_km, link_bearing_deg, first_seen_snapshot, last_seen_snapshot \
        FROM station_state_history \
        WHERE station_id = ";

const HISTORICAL_DETAIL_END: &str = "\
     ORDER BY snapshot_date DESC, station_state_history.id DESC \
     LIMIT 1 \
    ) s \
    LEFT JOIN operators o ON o.id = s.operator_id";

const CURRENT_CHANNELS_SQL: &str = "\
    SELECT channel_key::text AS channel_key, freq_tx_hz, freq_rx_hz, bandwidth_hz, \
           emission_code, modulation, is_digital, \
           erp_dbw::float8 AS erp_dbw, erp_watts::float8 AS erp_watts, \
           eirp_dbm::float8 AS eirp_dbm, \
           antenna_height_agl::float8 AS antenna_height_agl, \
           azimuth_deg::float8 AS azimuth_deg, \
           elevation_deg::float8 AS elevation_deg, \
           antenna_gain_db::float8 AS antenna_gain_db, \
           polarization, channel_role, status::text AS status, valid_from, valid_to \
    FROM station_channels \
    WHERE station_id = $1 \
    ORDER BY freq_tx_hz, channel_key";

const HISTORICAL_CHANNELS_SQL: &str = "\
    SELECT c.channel_key::text AS channel_key, c.freq_tx_hz, c.freq_rx_hz, \
           c.bandwidth_hz, c.emission_code, c.modulation, c.is_digital, \
           c.erp_dbw::float8 AS erp_dbw, c.erp_watts::float8 AS erp_watts, \
           c.eirp_dbm::float8 AS eirp_dbm, \
           c.antenna_height_agl::float8 AS antenna_height_agl, \
           c.azimuth_deg::float8 AS azimuth_deg, \
           c.elevation_deg::float8 AS elevation_deg, \
           c.antenna_gain_db::float8 AS antenna_gain_db, \
           c.polarization, c.channel_role, c.status::text AS status, \
           c.valid_from, c.valid_to \
    FROM ( \
        SELECT DISTINCT ON (channel_key) \
               channel_key, freq_tx_hz, freq_rx_hz, bandwidth_hz, emission_code, \
               modulation, is_digital, erp_dbw, erp_watts, eirp_dbm, \
               antenna_height_agl, azimuth_deg, elevation_deg, antenna_gain_db, \
               polarization, channel_role, status, valid_from, valid_to \
        FROM station_channel_state_history \
        WHERE station_id = $1 AND snapshot_date <= $2 \
        ORDER BY channel_key, snapshot_date DESC, id DESC \
    ) c \
    ORDER BY c.freq_tx_hz, c.channel_key";

const SOURCES_SQL: &str = "\
    SELECT source_type, source_record_id, source_dataset, source_file, source_url, \
           source_license, retrieved_at \
    FROM station_sources \
    WHERE station_id = $1 \
    ORDER BY source_type, id";

// Latest provenance per source identity at or before `$2`. `row_hash` keeps
// distinct payloads as distinct rows, matching `station_sources_identity_uq`.
const HISTORICAL_SOURCES_SQL: &str = "\
    SELECT DISTINCT ON (source_type, coalesce(source_record_id, ''), row_hash) \
           source_type, source_record_id, source_dataset, source_file, \
           source_url, source_license, retrieved_at \
    FROM station_source_state_history \
    WHERE station_id = $1 AND snapshot_date <= $2 \
    ORDER BY source_type, coalesce(source_record_id, ''), row_hash, \
             snapshot_date DESC, id DESC";

#[derive(Debug, sqlx::FromRow)]
struct StationSummaryRow {
    id: Uuid,
    station_name: Option<String>,
    callsign: Option<String>,
    station_kind: String,
    network_type: Option<String>,
    source_type: String,
    status: String,
    lat: Option<f64>,
    lon: Option<f64>,
    location_name: Option<String>,
    location_precision: String,
    valid_to: Option<NaiveDate>,
    data_quality: String,
}

impl From<StationSummaryRow> for StationSummary {
    fn from(row: StationSummaryRow) -> Self {
        Self {
            id: row.id,
            station_name: row.station_name,
            callsign: row.callsign,
            station_kind: row.station_kind,
            network_type: row.network_type,
            source_type: row.source_type,
            status: row.status,
            location: geo_point(row.lat, row.lon),
            location_name: row.location_name,
            location_precision: row.location_precision,
            valid_to: row.valid_to,
            data_quality: row.data_quality,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct StationDetailRow {
    id: Uuid,
    station_name: Option<String>,
    callsign: Option<String>,
    station_kind: String,
    network_type: Option<String>,
    source_type: String,
    status: String,
    lat: Option<f64>,
    lon: Option<f64>,
    location_name: Option<String>,
    location_precision: String,
    valid_to: Option<NaiveDate>,
    data_quality: String,
    permit_number: Option<String>,
    permit_status: Option<String>,
    operator_name: Option<String>,
    teryt_code: Option<String>,
    coverage_radius_km: Option<f64>,
    point_b_lat: Option<f64>,
    point_b_lon: Option<f64>,
    link_group_key: Option<String>,
    link_length_km: Option<f64>,
    link_bearing_deg: Option<f64>,
    first_seen_snapshot: Option<NaiveDate>,
    last_seen_snapshot: Option<NaiveDate>,
}

impl StationDetailRow {
    fn into_detail(self, channels: Vec<ChannelRow>, sources: Vec<SourceRow>) -> StationDetail {
        StationDetail {
            id: self.id,
            station_name: self.station_name,
            callsign: self.callsign,
            station_kind: self.station_kind,
            network_type: self.network_type,
            source_type: self.source_type,
            status: self.status,
            location: geo_point(self.lat, self.lon),
            location_name: self.location_name,
            location_precision: self.location_precision,
            valid_to: self.valid_to,
            data_quality: self.data_quality,
            permit_number: self.permit_number,
            permit_status: self.permit_status,
            operator_name: self.operator_name,
            teryt_code: self.teryt_code,
            coverage_radius_km: self.coverage_radius_km,
            point_b_location: geo_point(self.point_b_lat, self.point_b_lon),
            link_group_key: self.link_group_key,
            link_length_km: self.link_length_km,
            link_bearing_deg: self.link_bearing_deg,
            first_seen_snapshot: self.first_seen_snapshot,
            last_seen_snapshot: self.last_seen_snapshot,
            channels: channels.into_iter().map(ChannelSummary::from).collect(),
            sources: sources.into_iter().map(SourceSummary::from).collect(),
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct ChannelRow {
    channel_key: String,
    freq_tx_hz: i64,
    freq_rx_hz: Option<i64>,
    bandwidth_hz: Option<i32>,
    emission_code: Option<String>,
    modulation: String,
    is_digital: Option<bool>,
    erp_dbw: Option<f64>,
    erp_watts: Option<f64>,
    eirp_dbm: Option<f64>,
    antenna_height_agl: Option<f64>,
    azimuth_deg: Option<f64>,
    elevation_deg: Option<f64>,
    antenna_gain_db: Option<f64>,
    polarization: Option<String>,
    channel_role: String,
    status: String,
    valid_from: Option<NaiveDate>,
    valid_to: Option<NaiveDate>,
}

impl From<ChannelRow> for ChannelSummary {
    fn from(row: ChannelRow) -> Self {
        Self {
            channel_key: row.channel_key,
            freq_tx_hz: row.freq_tx_hz,
            freq_rx_hz: row.freq_rx_hz,
            bandwidth_hz: row.bandwidth_hz,
            emission_code: row.emission_code,
            modulation: row.modulation,
            is_digital: row.is_digital,
            erp_dbw: row.erp_dbw,
            erp_watts: row.erp_watts,
            eirp_dbm: row.eirp_dbm,
            antenna_height_agl: row.antenna_height_agl,
            azimuth_deg: row.azimuth_deg,
            elevation_deg: row.elevation_deg,
            antenna_gain_db: row.antenna_gain_db,
            polarization: row.polarization,
            channel_role: row.channel_role,
            status: row.status,
            valid_from: row.valid_from,
            valid_to: row.valid_to,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct SourceRow {
    source_type: String,
    source_record_id: Option<String>,
    source_dataset: Option<String>,
    source_file: Option<String>,
    source_url: Option<String>,
    source_license: Option<String>,
    retrieved_at: Option<DateTime<Utc>>,
}

impl From<SourceRow> for SourceSummary {
    fn from(row: SourceRow) -> Self {
        Self {
            source_type: row.source_type,
            source_record_id: row.source_record_id,
            source_dataset: row.source_dataset,
            source_file: row.source_file,
            source_url: row.source_url,
            source_license: row.source_license,
            retrieved_at: row.retrieved_at,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct HistoryRow {
    id: i64,
    snapshot_date: NaiveDate,
    action: String,
    diff: serde_json::Value,
    created_at: DateTime<Utc>,
}

impl From<HistoryRow> for HistoryItem {
    fn from(row: HistoryRow) -> Self {
        Self {
            id: row.id,
            snapshot_date: row.snapshot_date,
            action: row.action,
            diff: row.diff,
            created_at: row.created_at,
        }
    }
}

/// List stations from the live tables or the latest state at or before
/// `filters.as_of`.
pub async fn list_stations(
    pool: &PgPool,
    filters: &StationFilters,
    page: Pagination,
) -> Result<Page<StationSummary>, ApiError> {
    let (rows, total) = match filters.as_of {
        Some(_) => {
            let mut query = historical_summary_query(filters);
            push_station_search_order(&mut query, filters, "s.station_id");
            query.push(" LIMIT ");
            query.push_bind(page.limit);
            query.push(" OFFSET ");
            query.push_bind(page.offset);
            let rows = query
                .build_query_as::<StationSummaryRow>()
                .fetch_all(pool)
                .await
                .map_err(|error| query_error("station list", error))?;

            let mut count = historical_count_query(filters);
            let total = count
                .build_query_scalar::<i64>()
                .fetch_one(pool)
                .await
                .map_err(|error| query_error("station count", error))?;

            (rows, total)
        }
        None => {
            let mut query = current_summary_query(filters);
            push_station_search_order(&mut query, filters, "s.id");
            query.push(" LIMIT ");
            query.push_bind(page.limit);
            query.push(" OFFSET ");
            query.push_bind(page.offset);
            let rows = query
                .build_query_as::<StationSummaryRow>()
                .fetch_all(pool)
                .await
                .map_err(|error| query_error("station list", error))?;

            let mut count = current_count_query(filters);
            let total = count
                .build_query_scalar::<i64>()
                .fetch_one(pool)
                .await
                .map_err(|error| query_error("station count", error))?;

            (rows, total)
        }
    };

    Ok(Page {
        items: rows.into_iter().map(StationSummary::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Fetch one station with its channels and provenance metadata.
///
/// Current reads use the live tables. Historical reads use the latest state at
/// or before `as_of` for the station, channels, and source provenance.
/// Returns `None` when the live station is absent, or when no state row exists
/// at or before `as_of` for a historical read.
pub async fn get_station(
    pool: &PgPool,
    id: Uuid,
    as_of: Option<NaiveDate>,
) -> Result<Option<StationDetail>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT s.id, ");
    query.push(DETAIL_COLUMNS);
    query.push(" ");
    match as_of {
        Some(as_of) => {
            query.push(HISTORICAL_DETAIL_SOURCE);
            query.push_bind(id);
            query.push(" AND snapshot_date <= ");
            query.push_bind(as_of);
            query.push(" ");
            query.push(HISTORICAL_DETAIL_END);
        }
        None => {
            query.push(CURRENT_DETAIL_SOURCE);
            query.push_bind(id);
        }
    }

    let row = query
        .build_query_as::<StationDetailRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| query_error("station detail", error))?;

    let Some(row) = row else {
        return Ok(None);
    };

    let channels = match as_of {
        Some(as_of) => sqlx::query_as::<_, ChannelRow>(HISTORICAL_CHANNELS_SQL)
            .bind(id)
            .bind(as_of)
            .fetch_all(pool)
            .await
            .map_err(|error| query_error("station channels", error))?,
        None => sqlx::query_as::<_, ChannelRow>(CURRENT_CHANNELS_SQL)
            .bind(id)
            .fetch_all(pool)
            .await
            .map_err(|error| query_error("station channels", error))?,
    };

    let sources = match as_of {
        Some(as_of) => sqlx::query_as::<_, SourceRow>(HISTORICAL_SOURCES_SQL)
            .bind(id)
            .bind(as_of)
            .fetch_all(pool)
            .await
            .map_err(|error| query_error("station sources", error))?,
        None => sqlx::query_as::<_, SourceRow>(SOURCES_SQL)
            .bind(id)
            .fetch_all(pool)
            .await
            .map_err(|error| query_error("station sources", error))?,
    };

    Ok(Some(row.into_detail(channels, sources)))
}

/// Fetch a station's change log, newest first.
///
/// Returns `None` when the station does not exist.
pub async fn list_station_history(
    pool: &PgPool,
    id: Uuid,
    page: Pagination,
) -> Result<Option<Page<HistoryItem>>, ApiError> {
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM stations WHERE id = $1)")
        .bind(id)
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("station history lookup", error))?;

    if !exists {
        return Ok(None);
    }

    let rows = sqlx::query_as::<_, HistoryRow>(
        "SELECT id, snapshot_date, action::text AS action, diff, created_at \
         FROM station_history \
         WHERE station_id = $1 \
         ORDER BY snapshot_date DESC, id DESC \
         LIMIT $2 OFFSET $3",
    )
    .bind(id)
    .bind(page.limit)
    .bind(page.offset)
    .fetch_all(pool)
    .await
    .map_err(|error| query_error("station history", error))?;

    let total =
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM station_history WHERE station_id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .map_err(|error| query_error("station history count", error))?;

    Ok(Some(Page {
        items: rows.into_iter().map(HistoryItem::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    }))
}

fn current_summary_query(filters: &StationFilters) -> QueryBuilder<Postgres> {
    if let Some(q) = filters.q.as_deref().filter(|_| filters.extended_q) {
        let mut builder = QueryBuilder::new("SELECT * FROM (");
        push_station_search_branch(&mut builder, filters, q, true, false);
        builder.push(" UNION ");
        push_station_search_branch(&mut builder, filters, q, true, true);
        builder.push(") s");
        return builder;
    }
    let mut builder = QueryBuilder::new("SELECT s.id, ");
    builder.push(SUMMARY_COLUMNS);
    builder.push(" FROM stations s WHERE TRUE");
    push_summary_filters(&mut builder, filters);
    builder
}

fn current_count_query(filters: &StationFilters) -> QueryBuilder<Postgres> {
    if let Some(q) = filters.q.as_deref().filter(|_| filters.extended_q) {
        let mut builder = QueryBuilder::new("SELECT count(*) FROM (");
        push_station_search_branch(&mut builder, filters, q, false, false);
        builder.push(" UNION ");
        push_station_search_branch(&mut builder, filters, q, false, true);
        builder.push(") counted");
        return builder;
    }
    let mut builder = QueryBuilder::new("SELECT count(*) FROM stations s WHERE TRUE");
    push_summary_filters(&mut builder, filters);
    builder
}

/// One arm of the unified-search station query. The indexed expression arm is
/// separate from the operator-name arm so PostgreSQL can use
/// `stations_search_trgm_idx` without an unindexed `OR` branch. The extra
/// `permit_number` projection is added only when extended relevance ranking
/// needs `SEARCH_EXPR` in the outer `ORDER BY`.
fn push_station_search_branch(
    builder: &mut QueryBuilder<Postgres>,
    filters: &StationFilters,
    term: &str,
    include_summary: bool,
    operator_branch: bool,
) {
    builder.push("SELECT s.id");
    if include_summary {
        builder.push(", ");
        builder.push(SUMMARY_COLUMNS);
        if filters.rank_by_relevance {
            builder.push(", s.permit_number");
        }
    }
    builder.push(" FROM stations s WHERE TRUE");
    push_summary_non_q_filters(builder, filters);
    builder.push(" AND ");
    if operator_branch {
        builder.push("EXISTS (SELECT 1 FROM operators o WHERE o.id = s.operator_id AND ");
        push_search_contains(builder, OPERATOR_SEARCH_EXPR, term);
        builder.push(")");
    } else {
        push_search_contains(builder, SEARCH_EXPR, term);
    }
}

/// Keeps the operator-name branch shared by non-union station paths.
fn push_operator_match(builder: &mut QueryBuilder<Postgres>, term: &str) {
    builder.push("EXISTS (SELECT 1 FROM operators o WHERE o.id = s.operator_id AND ");
    push_search_contains(builder, OPERATOR_SEARCH_EXPR, term);
    builder.push(")");
}

fn historical_summary_query(filters: &StationFilters) -> QueryBuilder<Postgres> {
    let as_of = filters.as_of.expect("historical query requires as_of");
    let mut builder = QueryBuilder::new("SELECT s.station_id AS id, ");
    builder.push(SUMMARY_COLUMNS);
    builder.push(
        " FROM ( \
             SELECT DISTINCT ON (station_id) \
                    station_id, station_name, callsign, station_kind, network_type, \
                    source_type, status, location, location_geom, location_name, \
                    location_precision, permit_number, operator_id, valid_to, data_quality \
             FROM station_state_history \
             WHERE snapshot_date <= ",
    );
    builder.push_bind(as_of);
    push_historical_bbox_prefilter(&mut builder, filters, as_of);
    builder.push(" ORDER BY station_id, snapshot_date DESC, id DESC) s WHERE TRUE");
    push_summary_filters(&mut builder, filters);
    builder
}

fn historical_count_query(filters: &StationFilters) -> QueryBuilder<Postgres> {
    let as_of = filters.as_of.expect("historical query requires as_of");
    let mut builder = QueryBuilder::new(
        "SELECT count(*) FROM ( \
             SELECT DISTINCT ON (station_id) \
                    station_id, station_name, callsign, station_kind, network_type, \
                    source_type, status, location, location_geom, location_name, \
                    location_precision, permit_number, operator_id, valid_to, data_quality \
             FROM station_state_history \
             WHERE snapshot_date <= ",
    );
    builder.push_bind(as_of);
    push_historical_bbox_prefilter(&mut builder, filters, as_of);
    builder.push(" ORDER BY station_id, snapshot_date DESC, id DESC) s WHERE TRUE");
    push_summary_filters(&mut builder, filters);
    builder
}

/// Narrows historical bbox candidates through the history geometry GiST
/// before `DISTINCT ON` selects each station's latest state.
///
/// The predicate is a superset: a station whose latest state at `as_of` is
/// inside the box may have moved, but the outer `s.location_geom` predicate
/// still performs the exact final filter.
fn push_historical_bbox_prefilter(
    builder: &mut QueryBuilder<Postgres>,
    filters: &StationFilters,
    as_of: NaiveDate,
) {
    let Some(bbox) = filters.bbox else {
        return;
    };

    builder.push(
        " AND station_id IN ( \
             SELECT DISTINCT h.station_id FROM station_state_history h \
             WHERE h.snapshot_date <= ",
    );
    builder.push_bind(as_of);
    builder.push(
        " AND h.location_geom IS NOT NULL \
          AND ST_Intersects(h.location_geom, ST_MakeEnvelope(",
    );
    push_envelope(builder, bbox);
    builder.push("))");
}

/// Pushes the four envelope corners and the SRID, leaving the closing
/// `ST_MakeEnvelope` parenthesis consumed.
fn push_envelope(builder: &mut QueryBuilder<Postgres>, bbox: Bbox) {
    builder.push_bind(bbox.min_lon);
    builder.push(", ");
    builder.push_bind(bbox.min_lat);
    builder.push(", ");
    builder.push_bind(bbox.max_lon);
    builder.push(", ");
    builder.push_bind(bbox.max_lat);
    builder.push(", 4326)");
}

/// Pushes the filters shared by the current and historical station queries.
///
/// A bbox is the visible planar rectangle of the map viewport. The current
/// `stations.location_geom` predicate and the historical candidate prefilter
/// both use the generated `location_geom` GiST indexes, so high-latitude boxes
/// do not gain the geodesic bulge of a geography envelope. The outer historical
/// bbox predicate runs after `DISTINCT ON` for exact final filtering and is not
/// itself index-backed.
fn push_summary_filters(builder: &mut QueryBuilder<Postgres>, filters: &StationFilters) {
    if let Some(q) = filters.q.as_deref() {
        builder.push(" AND (");
        if filters.extended_q {
            push_search_contains(builder, SEARCH_EXPR, q);
            builder.push(" OR ");
            push_operator_match(builder, q);
        } else {
            for (index, expr) in [
                "rf_unaccent(lower(coalesce(s.station_name,'')))",
                "rf_unaccent(lower(coalesce(s.callsign,'')))",
                "rf_unaccent(lower(coalesce(s.location_name,'')))",
            ]
            .into_iter()
            .enumerate()
            {
                if index > 0 {
                    builder.push(" OR ");
                }
                push_search_contains(builder, expr, q);
            }
        }
        builder.push(")");
    }
    push_summary_non_q_filters(builder, filters);
}

/// Pushes all station filters except `q`; shared by the ordinary and the
/// indexed-plus-operator `UNION` search query paths.
fn push_summary_non_q_filters(builder: &mut QueryBuilder<Postgres>, filters: &StationFilters) {
    if let Some(kind) = filters.kind.as_deref() {
        builder.push(" AND s.station_kind = ");
        builder.push_bind(kind);
    }

    if let Some(status) = filters.status.as_deref() {
        builder.push(" AND s.status::text = ");
        builder.push_bind(status);
    }

    if let Some(source_type) = filters.source_type.as_deref() {
        builder.push(" AND s.source_type = ");
        builder.push_bind(source_type);
    }

    if let Some(bbox) = filters.bbox {
        builder.push(
            " AND s.location_geom IS NOT NULL \
              AND ST_Intersects(s.location_geom, ST_MakeEnvelope(",
        );
        push_envelope(builder, bbox);
        builder.push(")");
    }
}

fn geo_point(lat: Option<f64>, lon: Option<f64>) -> Option<GeoPoint> {
    match (lat, lon) {
        (Some(lat), Some(lon)) => Some(GeoPoint { lat, lon }),
        _ => None,
    }
}

fn query_error(context: &'static str, error: sqlx::Error) -> ApiError {
    super::query_error(
        context,
        "station query failed",
        "station data unavailable",
        error,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bbox_filters() -> StationFilters {
        StationFilters {
            bbox: Some(Bbox {
                min_lon: 20.9,
                min_lat: 52.1,
                max_lon: 21.2,
                max_lat: 52.4,
            }),
            as_of: Some(NaiveDate::from_ymd_opt(2026, 9, 30).expect("valid as_of date")),
            ..StationFilters::default()
        }
    }

    fn bbox_filters_with(bbox: Bbox) -> StationFilters {
        StationFilters {
            bbox: Some(bbox),
            as_of: Some(NaiveDate::from_ymd_opt(2026, 9, 30).expect("valid as_of date")),
            ..StationFilters::default()
        }
    }

    fn assert_planar_bbox(query: &str, sql: &str) {
        assert!(
            sql.contains("ST_Intersects(s.location_geom, ST_MakeEnvelope("),
            "{query} must intersect the planar generated column: {sql}"
        );
        let predicate = &sql[sql.find("ST_Intersects(").expect("bbox predicate")..];
        assert!(
            !predicate.contains("::geography"),
            "{query} must not use a geography envelope: {sql}"
        );
    }

    #[test]
    fn station_sort_parses_allowlisted_values() {
        for (value, expected) in [
            ("name", StationSort::Name),
            ("name_desc", StationSort::NameDesc),
            ("status", StationSort::Status),
            ("source_type", StationSort::SourceType),
            ("kind", StationSort::Kind),
            ("valid_to", StationSort::ValidTo),
        ] {
            assert_eq!(StationSort::parse(value), Some(expected), "{value}");
        }

        for value in ["", "NAME", "name,status", "valid_to DESC", "id"] {
            assert_eq!(StationSort::parse(value), None, "{value}");
        }
    }

    #[test]
    fn station_sort_defaults_to_name() {
        assert_eq!(StationSort::default(), StationSort::Name);
        assert_eq!(StationFilters::default().sort, StationSort::Name);
    }

    fn station_order_sql(sort: StationSort, id_column: &str) -> String {
        let mut builder = QueryBuilder::<Postgres>::new("SELECT 1");
        push_station_order(&mut builder, sort, id_column);
        builder.sql().as_str().to_string()
    }

    #[test]
    fn station_order_is_allowlisted_with_id_tie_breaker() {
        for (sort, expected) in [
            (
                StationSort::Name,
                "s.station_name COLLATE \"pl-PL-x-icu\" ASC NULLS LAST, s.id ASC",
            ),
            (
                StationSort::NameDesc,
                "s.station_name COLLATE \"pl-PL-x-icu\" DESC NULLS LAST, s.id DESC",
            ),
            (StationSort::Status, "s.status ASC, s.id ASC"),
            (StationSort::SourceType, "s.source_type ASC, s.id ASC"),
            (StationSort::Kind, "s.station_kind ASC, s.id ASC"),
            (StationSort::ValidTo, "s.valid_to ASC NULLS LAST, s.id ASC"),
        ] {
            assert_eq!(
                station_order_sql(sort, "s.id"),
                format!("SELECT 1 ORDER BY {expected}"),
                "{sort:?}"
            );
        }
    }

    #[test]
    fn rank_by_relevance_and_extended_search_match_projected_columns() {
        let base = StationFilters {
            q: Some("alpha".to_string()),
            ..StationFilters::default()
        };

        // Non-extended relevance ranking must not reference or project the
        // extended permit number column.
        let mut filters = StationFilters {
            rank_by_relevance: true,
            ..base.clone()
        };
        let mut query = current_summary_query(&filters);
        push_station_search_order(&mut query, &filters, "s.id");
        let sql = query.sql().as_str().to_string();
        assert!(
            !sql.contains("permit_number"),
            "non-extended ranked query must not require permit_number: {sql}"
        );
        assert!(sql.contains(BASE_SEARCH_EXPR), "{sql}");

        // Extended search without relevance ordering does not need the extra
        // projection solely for the outer ORDER BY.
        filters = StationFilters {
            extended_q: true,
            ..base.clone()
        };
        let sql = current_summary_query(&filters).sql().as_str().to_string();
        assert!(
            !sql.contains(", s.permit_number"),
            "unranked extended query must not project unused permit_number: {sql}"
        );

        // Extended relevance ranking projects permit_number in both UNION arms
        // and uses the indexed SEARCH_EXPR in the outer ORDER BY.
        filters = StationFilters {
            extended_q: true,
            rank_by_relevance: true,
            ..base
        };
        let mut query = current_summary_query(&filters);
        push_station_search_order(&mut query, &filters, "s.id");
        let sql = query.sql().as_str().to_string();
        assert_eq!(
            sql.matches(", s.permit_number").count(),
            2,
            "both UNION arms must project permit_number for extended ranking: {sql}"
        );
        let order = &sql[sql.rfind(" ORDER BY ").expect("order by")..];
        assert!(
            order.contains(SEARCH_EXPR),
            "extended ranking must order by the indexed expression: {order}"
        );
    }

    #[test]
    fn historical_station_order_ties_break_on_station_id() {
        for (sort, expected) in [
            (
                StationSort::Name,
                "s.station_name COLLATE \"pl-PL-x-icu\" ASC NULLS LAST",
            ),
            (
                StationSort::NameDesc,
                "s.station_name COLLATE \"pl-PL-x-icu\" DESC NULLS LAST",
            ),
            (StationSort::Status, "s.status ASC"),
            (StationSort::SourceType, "s.source_type ASC"),
            (StationSort::Kind, "s.station_kind ASC"),
            (StationSort::ValidTo, "s.valid_to ASC NULLS LAST"),
        ] {
            let direction = if sort == StationSort::NameDesc {
                "DESC"
            } else {
                "ASC"
            };
            assert_eq!(
                station_order_sql(sort, "s.station_id"),
                format!("SELECT 1 ORDER BY {expected}, s.station_id {direction}"),
                "{sort:?}"
            );
        }
    }

    #[test]
    fn station_bbox_query_uses_planar_geometry_for_every_span() {
        let cases = [
            (
                "medium high-latitude span",
                Bbox {
                    min_lon: 10.0,
                    min_lat: 60.0,
                    max_lon: 40.0,
                    max_lat: 75.0,
                },
            ),
            (
                "wide longitude span",
                Bbox {
                    min_lon: -170.0,
                    min_lat: -10.0,
                    max_lon: 170.0,
                    max_lat: 10.0,
                },
            ),
            (
                "180-degree latitude span",
                Bbox {
                    min_lon: 20.9,
                    min_lat: -90.0,
                    max_lon: 21.2,
                    max_lat: 90.0,
                },
            ),
        ];

        for (label, bbox) in cases {
            let filters = bbox_filters_with(bbox);

            for (query, sql) in [
                (
                    "current summary",
                    current_summary_query(&filters).sql().as_str().to_string(),
                ),
                (
                    "current count",
                    current_count_query(&filters).sql().as_str().to_string(),
                ),
                (
                    "historical summary",
                    historical_summary_query(&filters)
                        .sql()
                        .as_str()
                        .to_string(),
                ),
                (
                    "historical count",
                    historical_count_query(&filters).sql().as_str().to_string(),
                ),
            ] {
                assert_planar_bbox(&format!("{label} {query}"), &sql);
            }
        }
    }

    #[test]
    fn historical_bbox_queries_select_location_geom() {
        let filters = bbox_filters();

        for (query, sql) in [
            (
                "historical summary",
                historical_summary_query(&filters)
                    .sql()
                    .as_str()
                    .to_string(),
            ),
            (
                "historical count",
                historical_count_query(&filters).sql().as_str().to_string(),
            ),
        ] {
            let subquery = &sql[..sql.find(") s WHERE TRUE").expect("subquery tail")];
            assert!(
                subquery.contains("location_geom"),
                "{query} must expose location_geom from the state-history subquery: {sql}"
            );
        }
    }

    #[test]
    fn historical_bbox_query_prefilters_with_history_geometry() {
        let filters = bbox_filters();

        for (query, sql) in [
            (
                "historical summary",
                historical_summary_query(&filters)
                    .sql()
                    .as_str()
                    .to_string(),
            ),
            (
                "historical count",
                historical_count_query(&filters).sql().as_str().to_string(),
            ),
        ] {
            let subquery = &sql[..sql.find(") s WHERE TRUE").expect("subquery tail")];
            assert!(
                subquery.contains(
                    "station_id IN ( SELECT DISTINCT h.station_id FROM station_state_history h"
                ),
                "{query} must prefilter history ids before DISTINCT ON: {sql}"
            );
            assert!(
                subquery.contains("h.snapshot_date <= "),
                "{query} must bound the history prefilter by as_of: {sql}"
            );
            assert!(
                subquery.contains("h.location_geom IS NOT NULL"),
                "{query} must require a history geometry: {sql}"
            );
            assert!(
                subquery.contains("ST_Intersects(h.location_geom, ST_MakeEnvelope("),
                "{query} must use the history geometry GiST candidate: {sql}"
            );
            assert!(
                sql.contains("ST_Intersects(s.location_geom, ST_MakeEnvelope("),
                "{query} must keep the outer exact bbox predicate: {sql}"
            );
            assert_eq!(
                sql.matches("ST_MakeEnvelope(").count(),
                2,
                "{query} must have both the history candidate and outer predicates: {sql}"
            );
            let prefilter = &subquery[subquery
                .find("ST_Intersects(h.location_geom")
                .expect("history bbox predicate")..];
            assert!(
                !prefilter.contains("::geography"),
                "{query} must not use a geography prefilter: {sql}"
            );
        }
    }
}
