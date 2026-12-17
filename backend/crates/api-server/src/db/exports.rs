//! Export read queries.
//!
//! Station exports reuse the station-list filters and support the same
//! historical `as_of` snapshot semantics over `station_state_history` and
//! `station_channel_state_history`. Repeater exports are current-only and
//! reuse the live repeater list filters. Both queries join `source_catalog`
//! so disabled, pending, or rejected sources never leak into an export.
//!
//! Only the explicit safe allowlist columns are selected; `raw`, source
//! files/URLs, operator details, and repeater descriptions/websites are never
//! read from the database.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use uuid::Uuid;

use super::like_pattern;
use super::stations::Bbox;
use crate::error::ApiError;
use crate::export::PointExportRow;

/// A validated station export request.
#[derive(Debug, Clone, Default)]
pub struct StationExportFilters {
    pub q: Option<String>,
    pub kind: Option<String>,
    pub status: Option<String>,
    pub source_type: Option<String>,
    pub bbox: Option<Bbox>,
    pub freq_min_hz: Option<i64>,
    pub freq_max_hz: Option<i64>,
    pub as_of: Option<NaiveDate>,
    pub limit: i64,
}

/// A validated live repeater export request.
#[derive(Debug, Clone, Default)]
pub struct RepeaterExportFilters {
    pub q: Option<String>,
    pub source_type: Option<String>,
    pub status: Option<String>,
    pub bbox: Option<Bbox>,
    pub limit: i64,
}

const STATION_SELECT: &str = "\
    SELECT s.id, s.station_name, s.callsign, s.station_kind, s.network_type, \
           s.source_type, s.status::text AS status, \
           ST_Y(s.location::geometry)::float8 AS lat, \
           ST_X(s.location::geometry)::float8 AS lon, \
           s.location_name, s.location_precision::text AS location_precision, \
           s.teryt_code, s.valid_to, s.data_quality::text AS data_quality";

const STATION_SOURCE_GATE: &str = "\
    JOIN source_catalog sc \
      ON sc.key = s.source_type AND sc.enabled AND sc.license_status = 'approved'";

#[derive(Debug, sqlx::FromRow)]
struct StationExportRecord {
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
    teryt_code: Option<String>,
    valid_to: Option<NaiveDate>,
    data_quality: String,
}

#[derive(Debug, sqlx::FromRow)]
struct RepeaterExportRecord {
    id: Uuid,
    callsign: Option<String>,
    name: Option<String>,
    source_type: String,
    freq_tx_hz: Option<i64>,
    freq_rx_hz: Option<i64>,
    mode: Option<String>,
    status: String,
    lat: Option<f64>,
    lon: Option<f64>,
    location_name: Option<String>,
    last_seen_at: Option<DateTime<Utc>>,
}

/// Fetch stations matching the station-list filters, optionally as of a
/// historical snapshot date.
pub async fn export_stations(
    pool: &PgPool,
    filters: &StationExportFilters,
) -> Result<Vec<PointExportRow>, ApiError> {
    let rows = match filters.as_of {
        Some(as_of) => {
            let mut query = QueryBuilder::<Postgres>::new(STATION_SELECT);
            query.push(
                " FROM ( \
                     SELECT DISTINCT ON (station_id) \
                            station_id AS id, station_name, callsign, station_kind, \
                            network_type, source_type, status, location, location_geom, \
                            location_name, location_precision, teryt_code, valid_to, \
                            data_quality \
                     FROM station_state_history \
                     WHERE snapshot_date <= ",
            );
            query.push_bind(as_of);
            push_historical_bbox_prefilter(&mut query, filters, as_of);
            query.push(" ORDER BY station_id, snapshot_date DESC, id DESC) s ");
            query.push(STATION_SOURCE_GATE);
            query.push(" WHERE TRUE");
            push_station_filters(&mut query, filters);
            push_station_frequency_filter(&mut query, filters, Some(as_of));
            push_station_order(&mut query);
            query.push(" LIMIT ");
            query.push_bind(filters.limit);

            query
                .build_query_as::<StationExportRecord>()
                .fetch_all(pool)
                .await
                .map_err(|error| query_error("station export", error))?
        }
        None => {
            let mut query = QueryBuilder::<Postgres>::new(STATION_SELECT);
            query.push(" FROM stations s ");
            query.push(STATION_SOURCE_GATE);
            query.push(" WHERE TRUE");
            push_station_filters(&mut query, filters);
            push_station_frequency_filter(&mut query, filters, None);
            push_station_order(&mut query);
            query.push(" LIMIT ");
            query.push_bind(filters.limit);

            query
                .build_query_as::<StationExportRecord>()
                .fetch_all(pool)
                .await
                .map_err(|error| query_error("station export", error))?
        }
    };

    Ok(rows.into_iter().map(station_export_row).collect())
}

/// Fetch current live repeaters matching the live repeater list filters.
pub async fn export_repeaters(
    pool: &PgPool,
    filters: &RepeaterExportFilters,
) -> Result<Vec<PointExportRow>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT r.id, r.callsign, r.name, r.source_type, r.freq_tx_hz, \
                r.freq_rx_hz, r.mode, r.status, \
                ST_Y(r.location::geometry)::float8 AS lat, \
                ST_X(r.location::geometry)::float8 AS lon, \
                r.location_name, r.last_seen_at \
         FROM live_repeaters r \
         JOIN source_catalog sc \
           ON sc.key = r.source_type AND sc.enabled \
          AND sc.license_status = 'approved' \
         WHERE TRUE",
    );
    push_repeater_filters(&mut query, filters);
    query.push(" ORDER BY r.name ASC NULLS LAST, r.callsign ASC NULLS LAST, r.id ASC LIMIT ");
    query.push_bind(filters.limit);

    let rows = query
        .build_query_as::<RepeaterExportRecord>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("repeater export", error))?;

    Ok(rows.into_iter().map(repeater_export_row).collect())
}

fn push_station_filters(builder: &mut QueryBuilder<Postgres>, filters: &StationExportFilters) {
    if let Some(query) = filters.q.as_deref() {
        let pattern = like_pattern(query);
        builder.push(" AND (s.station_name ILIKE ");
        builder.push_bind(pattern.clone());
        builder.push(" ESCAPE '\\' OR s.callsign ILIKE ");
        builder.push_bind(pattern.clone());
        builder.push(" ESCAPE '\\' OR s.location_name ILIKE ");
        builder.push_bind(pattern);
        builder.push(" ESCAPE '\\')");
    }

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

/// Narrows historical bbox candidates through the history geometry GiST index
/// before `DISTINCT ON`; the outer predicate still performs the exact filter.
fn push_historical_bbox_prefilter(
    builder: &mut QueryBuilder<Postgres>,
    filters: &StationExportFilters,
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

/// Frequency filters match transmit-capable channels (`TX`, `LINK`,
/// `BROADCAST`) by `freq_tx_hz`, consistent with the CHIRP export. Historical
/// requests check the latest channel state at or before `as_of`.
fn push_station_frequency_filter(
    builder: &mut QueryBuilder<Postgres>,
    filters: &StationExportFilters,
    as_of: Option<NaiveDate>,
) {
    if filters.freq_min_hz.is_none() && filters.freq_max_hz.is_none() {
        return;
    }

    if let Some(as_of) = as_of {
        builder.push(
            " AND EXISTS ( \
                 SELECT 1 FROM ( \
                     SELECT DISTINCT ON (channel_key) \
                            channel_key, freq_tx_hz, channel_role \
                     FROM station_channel_state_history h \
                     WHERE h.station_id = s.id AND h.snapshot_date <= ",
        );
        builder.push_bind(as_of);
        builder.push(
            " ORDER BY channel_key, snapshot_date DESC, id DESC \
                 ) c \
                 WHERE c.channel_role IN ('TX', 'LINK', 'BROADCAST')",
        );
    } else {
        builder.push(
            " AND EXISTS ( \
                 SELECT 1 FROM station_channels c \
                 WHERE c.station_id = s.id \
                   AND c.channel_role IN ('TX', 'LINK', 'BROADCAST')",
        );
    }

    if let Some(min) = filters.freq_min_hz {
        builder.push(" AND c.freq_tx_hz >= ");
        builder.push_bind(min);
    }
    if let Some(max) = filters.freq_max_hz {
        builder.push(" AND c.freq_tx_hz <= ");
        builder.push_bind(max);
    }
    builder.push(")");
}

fn push_station_order(builder: &mut QueryBuilder<Postgres>) {
    builder.push(" ORDER BY s.station_name COLLATE \"pl-PL-x-icu\" ASC NULLS LAST, s.id ASC");
}

fn push_repeater_filters(builder: &mut QueryBuilder<Postgres>, filters: &RepeaterExportFilters) {
    if let Some(query) = filters.q.as_deref() {
        let pattern = like_pattern(query);
        builder.push(" AND (r.callsign ILIKE ");
        builder.push_bind(pattern.clone());
        builder.push(" ESCAPE '\\' OR r.name ILIKE ");
        builder.push_bind(pattern.clone());
        builder.push(" ESCAPE '\\' OR r.location_name ILIKE ");
        builder.push_bind(pattern);
        builder.push(" ESCAPE '\\')");
    }

    if let Some(source_type) = filters.source_type.as_deref() {
        builder.push(" AND r.source_type = ");
        builder.push_bind(source_type);
    }

    if let Some(status) = filters.status.as_deref() {
        builder.push(" AND r.status = ");
        builder.push_bind(status);
    }

    if let Some(bbox) = filters.bbox {
        builder.push(
            " AND r.location IS NOT NULL AND ST_Intersects(r.location::geometry, \
              ST_MakeEnvelope(",
        );
        push_envelope(builder, bbox);
        builder.push(")");
    }
}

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

fn station_export_row(record: StationExportRecord) -> PointExportRow {
    let id = record.id.to_string();
    let name = non_blank(record.station_name.as_deref())
        .or_else(|| non_blank(record.callsign.as_deref()))
        .map(str::to_string)
        .unwrap_or_else(|| id.clone());
    let subtitle = format!("kind={}; status={}", record.station_kind, record.status);
    let lat_string = coordinate_string(record.lat);
    let lon_string = coordinate_string(record.lon);
    let lat = record.lat.filter(|value| value.is_finite());
    let lon = record.lon.filter(|value| value.is_finite());

    let properties = vec![
        ("id", id.clone()),
        ("station_name", record.station_name.unwrap_or_default()),
        ("callsign", record.callsign.unwrap_or_default()),
        ("station_kind", record.station_kind),
        ("network_type", record.network_type.unwrap_or_default()),
        ("source_type", record.source_type),
        ("status", record.status),
        ("lat", lat_string),
        ("lon", lon_string),
        ("location_name", record.location_name.unwrap_or_default()),
        ("location_precision", record.location_precision),
        ("teryt_code", record.teryt_code.unwrap_or_default()),
        (
            "valid_to",
            record
                .valid_to
                .map(|date| date.to_string())
                .unwrap_or_default(),
        ),
        ("data_quality", record.data_quality),
    ];

    PointExportRow {
        id,
        name,
        subtitle,
        lat,
        lon,
        properties,
    }
}

fn repeater_export_row(record: RepeaterExportRecord) -> PointExportRow {
    let id = record.id.to_string();
    let name = non_blank(record.name.as_deref())
        .or_else(|| non_blank(record.callsign.as_deref()))
        .map(str::to_string)
        .unwrap_or_else(|| id.clone());
    let subtitle = format!(
        "mode={}; status={}; freq_tx_hz={}; freq_rx_hz={}",
        record.mode.as_deref().unwrap_or(""),
        record.status,
        record
            .freq_tx_hz
            .map(|value| value.to_string())
            .unwrap_or_default(),
        record
            .freq_rx_hz
            .map(|value| value.to_string())
            .unwrap_or_default(),
    );
    let lat_string = coordinate_string(record.lat);
    let lon_string = coordinate_string(record.lon);
    let lat = record.lat.filter(|value| value.is_finite());
    let lon = record.lon.filter(|value| value.is_finite());

    let properties = vec![
        ("id", id.clone()),
        ("callsign", record.callsign.clone().unwrap_or_default()),
        ("name", record.name.clone().unwrap_or_default()),
        ("source_type", record.source_type.clone()),
        (
            "freq_tx_hz",
            record
                .freq_tx_hz
                .map(|value| value.to_string())
                .unwrap_or_default(),
        ),
        (
            "freq_rx_hz",
            record
                .freq_rx_hz
                .map(|value| value.to_string())
                .unwrap_or_default(),
        ),
        ("mode", record.mode.clone().unwrap_or_default()),
        ("status", record.status.clone()),
        ("lat", lat_string),
        ("lon", lon_string),
        (
            "location_name",
            record.location_name.clone().unwrap_or_default(),
        ),
        (
            "last_seen_at",
            record
                .last_seen_at
                .map(|timestamp| timestamp.to_rfc3339())
                .unwrap_or_default(),
        ),
    ];

    PointExportRow {
        id,
        name,
        subtitle,
        lat,
        lon,
        properties,
    }
}

fn non_blank(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

fn coordinate_string(value: Option<f64>) -> String {
    value
        .filter(|coordinate| coordinate.is_finite())
        .map(|coordinate| coordinate.to_string())
        .unwrap_or_default()
}

fn query_error(context: &'static str, error: sqlx::Error) -> ApiError {
    tracing::error!(%error, context, "export query failed");
    ApiError::internal("export data unavailable")
}
