//! APRS-IS current-state read queries.
//!
//! `live_aprs` is current-state only. The raw TNC2 line, path and internal
//! provenance columns are never selected here. The public list is bounded to
//! the last `since` hours (1-48, default 24); the detail lookup additionally
//! refuses rows outside the 36 h retention window.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use super::like_pattern;
use crate::db::stations::{Bbox, Pagination};
use crate::error::ApiError;
use crate::models::{AprsSymbol, GeoPoint, LiveAprsDetail, LiveAprsSummary, Page};

/// Rows older than this are considered outside the current state, even if a
/// delayed retention prune has not run yet.
pub const APRS_RETENTION_HOURS: i64 = 36;

/// Packet types accepted by the public list filter.
pub const APRS_PACKET_TYPES: [&str; 7] = [
    "POSITION",
    "WEATHER",
    "TELEMETRY",
    "STATUS",
    "OBJECT",
    "ITEM",
    "OTHER",
];

/// Filters for the APRS list.
#[derive(Debug, Clone, Default)]
pub struct AprsFilters {
    pub q: Option<String>,
    pub packet_type: Option<String>,
    pub bbox: Option<Bbox>,
    pub since_hours: i64,
}

const APRS_SUMMARY_COLUMNS: &str = "\
    a.callsign, a.base_callsign, a.ssid, a.packet_type, \
    ST_Y(a.location::geometry)::float8 AS lat, \
    ST_X(a.location::geometry)::float8 AS lon, \
    a.altitude_m, a.speed_kmh, a.course_deg, a.symbol_table, a.symbol_code, \
    a.comment, a.weather, a.telemetry, a.last_seen_at, a.confidence, a.attribution";

const APRS_DETAIL_COLUMNS: &str = "\
    a.callsign, a.base_callsign, a.ssid, a.packet_type, \
    ST_Y(a.location::geometry)::float8 AS lat, \
    ST_X(a.location::geometry)::float8 AS lon, \
    a.altitude_m, a.speed_kmh, a.course_deg, a.symbol_table, a.symbol_code, \
    a.comment, a.weather, a.telemetry, a.observed_at, a.last_seen_at, \
    a.first_seen_at, a.packet_count, a.license, a.attribution, a.confidence";

#[derive(Debug, sqlx::FromRow)]
struct AprsSummaryRow {
    callsign: String,
    base_callsign: String,
    ssid: Option<String>,
    packet_type: String,
    lat: Option<f64>,
    lon: Option<f64>,
    altitude_m: Option<f64>,
    speed_kmh: Option<f64>,
    course_deg: Option<f64>,
    symbol_table: Option<String>,
    symbol_code: Option<String>,
    comment: Option<String>,
    weather: Option<Value>,
    telemetry: Option<Value>,
    last_seen_at: DateTime<Utc>,
    confidence: String,
    attribution: String,
}

impl From<AprsSummaryRow> for LiveAprsSummary {
    fn from(row: AprsSummaryRow) -> Self {
        Self {
            callsign: row.callsign,
            base_callsign: row.base_callsign,
            ssid: row.ssid,
            packet_type: row.packet_type,
            position: geo_point(row.lat, row.lon),
            altitude_m: row.altitude_m,
            speed_kmh: row.speed_kmh,
            course_deg: row.course_deg,
            symbol: symbol(row.symbol_table, row.symbol_code),
            comment: row.comment,
            weather: row.weather,
            telemetry: row.telemetry,
            last_seen_at: row.last_seen_at,
            confidence: row.confidence,
            attribution: row.attribution,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct AprsDetailRow {
    callsign: String,
    base_callsign: String,
    ssid: Option<String>,
    packet_type: String,
    lat: Option<f64>,
    lon: Option<f64>,
    altitude_m: Option<f64>,
    speed_kmh: Option<f64>,
    course_deg: Option<f64>,
    symbol_table: Option<String>,
    symbol_code: Option<String>,
    comment: Option<String>,
    weather: Option<Value>,
    telemetry: Option<Value>,
    observed_at: Option<DateTime<Utc>>,
    last_seen_at: DateTime<Utc>,
    first_seen_at: DateTime<Utc>,
    packet_count: i32,
    license: String,
    attribution: String,
    confidence: String,
}

impl From<AprsDetailRow> for LiveAprsDetail {
    fn from(row: AprsDetailRow) -> Self {
        Self {
            callsign: row.callsign,
            base_callsign: row.base_callsign,
            ssid: row.ssid,
            packet_type: row.packet_type,
            position: geo_point(row.lat, row.lon),
            altitude_m: row.altitude_m,
            speed_kmh: row.speed_kmh,
            course_deg: row.course_deg,
            symbol: symbol(row.symbol_table, row.symbol_code),
            comment: row.comment,
            weather: row.weather,
            telemetry: row.telemetry,
            observed_at: row.observed_at,
            last_seen_at: row.last_seen_at,
            first_seen_at: row.first_seen_at,
            packet_count: row.packet_count,
            license: row.license,
            attribution: row.attribution,
            confidence: row.confidence,
        }
    }
}

/// List current APRS stations, newest first.
pub async fn list_aprs(
    pool: &PgPool,
    filters: &AprsFilters,
    page: Pagination,
) -> Result<Page<LiveAprsSummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT ");
    query.push(APRS_SUMMARY_COLUMNS);
    query.push(" FROM live_aprs a WHERE a.last_seen_at >= now() - make_interval(hours => ");
    query.push_bind(filters.since_hours.clamp(1, 48));
    query.push("::int)");
    push_aprs_filters(&mut query, filters);
    query.push(" ORDER BY a.last_seen_at DESC, a.callsign ASC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<AprsSummaryRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("APRS list", error))?;

    let total = aprs_count(pool, filters).await?;

    Ok(Page {
        items: rows.into_iter().map(LiveAprsSummary::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Fetch one current APRS station by callsign.
pub async fn get_aprs(pool: &PgPool, callsign: &str) -> Result<Option<LiveAprsDetail>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT ");
    query.push(APRS_DETAIL_COLUMNS);
    query.push(" FROM live_aprs a WHERE upper(a.callsign) = upper(");
    query.push_bind(callsign);
    query.push(") AND a.last_seen_at >= now() - make_interval(hours => ");
    query.push_bind(APRS_RETENTION_HOURS);
    query.push("::int)");

    let row = query
        .build_query_as::<AprsDetailRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| query_error("APRS detail", error))?;

    Ok(row.map(LiveAprsDetail::from))
}

async fn aprs_count(pool: &PgPool, filters: &AprsFilters) -> Result<i64, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT count(*) FROM live_aprs a WHERE a.last_seen_at >= now() - make_interval(hours => ",
    );
    query.push_bind(filters.since_hours.clamp(1, 48));
    query.push("::int)");
    push_aprs_filters(&mut query, filters);
    query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("APRS count", error))
}

fn push_aprs_filters(builder: &mut QueryBuilder<Postgres>, filters: &AprsFilters) {
    if let Some(query) = filters.q.as_deref() {
        let pattern = like_pattern(query);
        builder.push(" AND a.callsign ILIKE ");
        builder.push_bind(pattern);
        builder.push(" ESCAPE '\\'");
    }

    if let Some(packet_type) = filters.packet_type.as_deref() {
        builder.push(" AND a.packet_type = ");
        builder.push_bind(packet_type);
    }

    if let Some(bbox) = filters.bbox {
        builder.push(
            " AND a.location IS NOT NULL AND ST_Intersects(a.location::geometry, \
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

fn symbol(table: Option<String>, code: Option<String>) -> Option<AprsSymbol> {
    match (table, code) {
        (Some(table), Some(code)) => Some(AprsSymbol { table, code }),
        _ => None,
    }
}

fn geo_point(lat: Option<f64>, lon: Option<f64>) -> Option<GeoPoint> {
    match (lat, lon) {
        (Some(lat), Some(lon)) => Some(GeoPoint { lat, lon }),
        _ => None,
    }
}

fn query_error(context: &'static str, error: sqlx::Error) -> ApiError {
    super::query_error(context, "APRS query failed", "APRS data unavailable", error)
}
