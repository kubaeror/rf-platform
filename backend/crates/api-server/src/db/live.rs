//! Live feed read queries.
//!
//! Live data is current-state only, so there is no `as_of` path. The `raw`
//! JSON columns are internal and are never selected here.

use chrono::{DateTime, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use uuid::Uuid;

use super::like_pattern;
use crate::db::stations::{Bbox, Pagination};
use crate::error::ApiError;
use crate::models::{
    AdminWebSdrSummary, GeoPoint, LiveRepeaterDetail, LiveRepeaterSummary, LiveSondeDetail,
    LiveSondeSummary, LiveSummary, Page, SondePosition, WebSdrSummary, WorkerStatus,
    WorkersResponse,
};

/// Filters for the live repeater list.
#[derive(Debug, Clone, Default)]
pub struct RepeaterFilters {
    pub q: Option<String>,
    pub source_type: Option<String>,
    pub status: Option<String>,
    pub bbox: Option<Bbox>,
}

/// Filters for the live sonde list.
#[derive(Debug, Clone, Default)]
pub struct SondeFilters {
    pub q: Option<String>,
    pub status: Option<String>,
    pub bbox: Option<Bbox>,
}

/// Filters for the WebSDR receiver list.
#[derive(Debug, Clone, Default)]
pub struct WebSdrFilters {
    pub status: Option<String>,
    pub bbox: Option<Bbox>,
}

const REPEATER_SUMMARY_COLUMNS: &str = "\
    r.id, r.source_type, r.source_id, r.callsign, r.name, r.repeater_kind, \
    ST_Y(r.location::geometry)::float8 AS lat, \
    ST_X(r.location::geometry)::float8 AS lon, \
    r.location_name, r.freq_tx_hz, r.freq_rx_hz, r.color_code::int AS color_code, \
    r.ctcss_tenths_hz, r.mode, r.status, r.last_seen_at, r.updated_at";

const REPEATER_DETAIL_COLUMNS: &str = "\
    r.id, r.source_type, r.source_id, r.callsign, r.name, r.repeater_kind, \
    ST_Y(r.location::geometry)::float8 AS lat, \
    ST_X(r.location::geometry)::float8 AS lon, \
    r.location_name, r.freq_tx_hz, r.freq_rx_hz, r.color_code::int AS color_code, \
    r.ctcss_tenths_hz, r.mode, r.status, r.last_seen_at, r.updated_at, \
    r.description, r.website, r.first_seen_at, r.last_changed_at";

const SONDE_SUMMARY_COLUMNS: &str = "\
    s.serial, s.sonde_type, s.manufacturer, s.frequency_hz, s.status, \
    ST_Y(s.latest_position::geometry)::float8 AS latest_lat, \
    ST_X(s.latest_position::geometry)::float8 AS latest_lon, \
    s.latest_alt_m, s.latest_vel_v_mps, s.latest_vel_h_mps, s.latest_heading_deg, \
    s.last_seen_at";

const WEBSDR_COLUMNS: &str = "\
    w.id, w.name, w.url, \
    ST_Y(w.location::geometry)::float8 AS lat, \
    ST_X(w.location::geometry)::float8 AS lon, \
    w.location_name, w.bands, w.status, w.users, w.last_checked_at, w.last_online_at";

/// Columns returned by the admin receiver endpoints. `source`, `created_by`,
/// and the row timestamps are internal and deliberately not selected.
const ADMIN_WEBSDR_COLUMNS: &str = "\
    id, name, url, \
    ST_Y(location::geometry)::float8 AS lat, \
    ST_X(location::geometry)::float8 AS lon, \
    location_name, bands, status, users, notes, is_active, \
    last_checked_at, last_online_at";

/// The newest track points in the requested window, returned oldest first.
const SONDE_POSITIONS_SQL: &str = "\
    SELECT p.observed_at, \
           ST_Y(p.location::geometry)::float8 AS lat, \
           ST_X(p.location::geometry)::float8 AS lon, \
           p.alt_m, p.vel_v_mps, p.vel_h_mps, p.heading_deg, \
           p.temperature_c, p.humidity_pct, p.pressure_hpa, p.snr_db \
    FROM ( \
        SELECT observed_at, location, alt_m, vel_v_mps, vel_h_mps, heading_deg, \
               temperature_c, humidity_pct, pressure_hpa, snr_db \
        FROM sonde_positions \
        WHERE serial = $1 \
          AND observed_at >= now() - make_interval(hours => $2) \
        ORDER BY observed_at DESC \
        LIMIT 720 \
    ) p \
    ORDER BY p.observed_at ASC";

/// Worker heartbeats with the same freshness rule as the 6b health loop.
///
/// `age_seconds` and `healthy` are derived by the database so every reader sees
/// the same clock. A worker without a successful run is unknown, except when its
/// first run already ended `FAILED` or `DEGRADED`, which is unhealthy and must
/// alert. A recent success is fresh regardless of the row's status, matching the
/// 6b health loop, so a `DEGRADED` worker that just succeeded stays healthy.
/// A NULL or non-positive `expected_interval_secs` otherwise means unknown
/// health. `expected_interval_secs` is
/// still coalesced to zero for display so the UI can render a missing cadence.
const WORKER_HEARTBEATS_SQL: &str = "\
    SELECT worker, status, \
           COALESCE(expected_interval_secs, 0) AS expected_interval_secs, \
           last_started_at, last_finished_at, last_success_at, last_error, \
           items_seen, items_changed, \
           CASE WHEN last_success_at IS NULL THEN NULL \
                ELSE floor(extract(epoch FROM now() - last_success_at))::bigint \
           END AS age_seconds, \
           CASE \
               WHEN last_success_at IS NULL \
                    AND status IN ('FAILED', 'DEGRADED') THEN FALSE \
               WHEN last_success_at IS NULL THEN NULL \
               WHEN expected_interval_secs IS NULL OR expected_interval_secs <= 0 \
                   THEN NULL \
               WHEN floor(extract(epoch FROM now() - last_success_at)) \
                    <= expected_interval_secs * 2 + 60 THEN TRUE \
               ELSE FALSE \
           END AS healthy \
    FROM worker_heartbeats \
    ORDER BY worker ASC";

#[derive(Debug, sqlx::FromRow)]
struct RepeaterSummaryRow {
    id: Uuid,
    source_type: String,
    source_id: String,
    callsign: Option<String>,
    name: Option<String>,
    repeater_kind: String,
    lat: Option<f64>,
    lon: Option<f64>,
    location_name: Option<String>,
    freq_tx_hz: Option<i64>,
    freq_rx_hz: Option<i64>,
    color_code: Option<i32>,
    ctcss_tenths_hz: Option<i32>,
    mode: Option<String>,
    status: String,
    last_seen_at: Option<DateTime<Utc>>,
    updated_at: DateTime<Utc>,
}

impl From<RepeaterSummaryRow> for LiveRepeaterSummary {
    fn from(row: RepeaterSummaryRow) -> Self {
        Self {
            id: row.id,
            source_type: row.source_type,
            source_id: row.source_id,
            callsign: row.callsign,
            name: row.name,
            repeater_kind: row.repeater_kind,
            location: geo_point(row.lat, row.lon),
            location_name: row.location_name,
            freq_tx_hz: row.freq_tx_hz,
            freq_rx_hz: row.freq_rx_hz,
            color_code: row.color_code,
            ctcss_tenths_hz: row.ctcss_tenths_hz,
            mode: row.mode,
            status: row.status,
            last_seen_at: row.last_seen_at,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct RepeaterDetailRow {
    id: Uuid,
    source_type: String,
    source_id: String,
    callsign: Option<String>,
    name: Option<String>,
    repeater_kind: String,
    lat: Option<f64>,
    lon: Option<f64>,
    location_name: Option<String>,
    freq_tx_hz: Option<i64>,
    freq_rx_hz: Option<i64>,
    color_code: Option<i32>,
    ctcss_tenths_hz: Option<i32>,
    mode: Option<String>,
    status: String,
    last_seen_at: Option<DateTime<Utc>>,
    updated_at: DateTime<Utc>,
    description: Option<String>,
    website: Option<String>,
    first_seen_at: DateTime<Utc>,
    last_changed_at: Option<DateTime<Utc>>,
}

impl From<RepeaterDetailRow> for LiveRepeaterDetail {
    fn from(row: RepeaterDetailRow) -> Self {
        Self {
            id: row.id,
            source_type: row.source_type,
            source_id: row.source_id,
            callsign: row.callsign,
            name: row.name,
            repeater_kind: row.repeater_kind,
            location: geo_point(row.lat, row.lon),
            location_name: row.location_name,
            freq_tx_hz: row.freq_tx_hz,
            freq_rx_hz: row.freq_rx_hz,
            color_code: row.color_code,
            ctcss_tenths_hz: row.ctcss_tenths_hz,
            mode: row.mode,
            status: row.status,
            last_seen_at: row.last_seen_at,
            updated_at: row.updated_at,
            description: row.description,
            website: row.website,
            first_seen_at: row.first_seen_at,
            last_changed_at: row.last_changed_at,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct SondeSummaryRow {
    serial: String,
    sonde_type: Option<String>,
    manufacturer: Option<String>,
    frequency_hz: Option<i64>,
    status: String,
    latest_lat: Option<f64>,
    latest_lon: Option<f64>,
    latest_alt_m: Option<f64>,
    latest_vel_v_mps: Option<f64>,
    latest_vel_h_mps: Option<f64>,
    latest_heading_deg: Option<f64>,
    last_seen_at: Option<DateTime<Utc>>,
}

impl From<SondeSummaryRow> for LiveSondeSummary {
    fn from(row: SondeSummaryRow) -> Self {
        Self {
            serial: row.serial,
            sonde_type: row.sonde_type,
            manufacturer: row.manufacturer,
            frequency_hz: row.frequency_hz,
            status: row.status,
            latest_position: geo_point(row.latest_lat, row.latest_lon),
            latest_alt_m: row.latest_alt_m,
            latest_vel_v_mps: row.latest_vel_v_mps,
            latest_vel_h_mps: row.latest_vel_h_mps,
            latest_heading_deg: row.latest_heading_deg,
            last_seen_at: row.last_seen_at,
        }
    }
}

impl SondeSummaryRow {
    fn into_detail(self, positions: Vec<SondePositionRow>) -> LiveSondeDetail {
        LiveSondeDetail {
            serial: self.serial,
            sonde_type: self.sonde_type,
            manufacturer: self.manufacturer,
            frequency_hz: self.frequency_hz,
            status: self.status,
            latest_position: geo_point(self.latest_lat, self.latest_lon),
            latest_alt_m: self.latest_alt_m,
            latest_vel_v_mps: self.latest_vel_v_mps,
            latest_vel_h_mps: self.latest_vel_h_mps,
            latest_heading_deg: self.latest_heading_deg,
            last_seen_at: self.last_seen_at,
            positions: positions.into_iter().map(SondePosition::from).collect(),
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct SondePositionRow {
    observed_at: DateTime<Utc>,
    lat: Option<f64>,
    lon: Option<f64>,
    alt_m: Option<f64>,
    vel_v_mps: Option<f64>,
    vel_h_mps: Option<f64>,
    heading_deg: Option<f64>,
    temperature_c: Option<f64>,
    humidity_pct: Option<f64>,
    pressure_hpa: Option<f64>,
    snr_db: Option<f64>,
}

impl From<SondePositionRow> for SondePosition {
    fn from(row: SondePositionRow) -> Self {
        Self {
            observed_at: row.observed_at,
            location: geo_point(row.lat, row.lon),
            alt_m: row.alt_m,
            vel_v_mps: row.vel_v_mps,
            vel_h_mps: row.vel_h_mps,
            heading_deg: row.heading_deg,
            temperature_c: row.temperature_c,
            humidity_pct: row.humidity_pct,
            pressure_hpa: row.pressure_hpa,
            snr_db: row.snr_db,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct WebSdrRow {
    id: Uuid,
    name: String,
    url: String,
    lat: Option<f64>,
    lon: Option<f64>,
    location_name: Option<String>,
    bands: Option<String>,
    status: String,
    users: Option<i32>,
    last_checked_at: Option<DateTime<Utc>>,
    last_online_at: Option<DateTime<Utc>>,
}

impl From<WebSdrRow> for WebSdrSummary {
    fn from(row: WebSdrRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            url: row.url,
            location: geo_point(row.lat, row.lon),
            location_name: row.location_name,
            bands: row.bands,
            status: row.status,
            users: row.users,
            last_checked_at: row.last_checked_at,
            last_online_at: row.last_online_at,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct AdminWebSdrRow {
    id: Uuid,
    name: String,
    url: String,
    lat: Option<f64>,
    lon: Option<f64>,
    location_name: Option<String>,
    bands: Option<String>,
    status: String,
    users: Option<i32>,
    notes: Option<String>,
    is_active: bool,
    last_checked_at: Option<DateTime<Utc>>,
    last_online_at: Option<DateTime<Utc>>,
}

impl From<AdminWebSdrRow> for AdminWebSdrSummary {
    fn from(row: AdminWebSdrRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            url: row.url,
            location: geo_point(row.lat, row.lon),
            location_name: row.location_name,
            bands: row.bands,
            status: row.status,
            users: row.users,
            notes: row.notes,
            is_active: row.is_active,
            last_checked_at: row.last_checked_at,
            last_online_at: row.last_online_at,
        }
    }
}

/// A new admin-curated receiver.
pub struct NewWebSdr {
    pub name: String,
    pub url: String,
    pub location: Option<GeoPoint>,
    pub location_name: Option<String>,
    pub bands: Option<String>,
    pub notes: Option<String>,
    pub created_by: Uuid,
}

/// A partial receiver update. `None` leaves a field unchanged; a nested `None`
/// clears a nullable field.
#[derive(Default)]
pub struct WebSdrChanges {
    pub name: Option<String>,
    pub url: Option<String>,
    pub location: Option<Option<GeoPoint>>,
    pub location_name: Option<Option<String>>,
    pub bands: Option<Option<String>>,
    pub notes: Option<Option<String>>,
    pub is_active: Option<bool>,
}

impl WebSdrChanges {
    pub fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.url.is_none()
            && self.location.is_none()
            && self.location_name.is_none()
            && self.bands.is_none()
            && self.notes.is_none()
            && self.is_active.is_none()
    }
}

#[derive(Debug, sqlx::FromRow)]
struct SummaryRow {
    repeaters: i64,
    sondes: i64,
    web_sdrs: i64,
    last_repeater_update: Option<DateTime<Utc>>,
    last_sonde_update: Option<DateTime<Utc>>,
    last_web_sdr_check: Option<DateTime<Utc>>,
}

#[derive(Debug, sqlx::FromRow)]
struct WorkerHeartbeatRow {
    worker: String,
    status: String,
    expected_interval_secs: i32,
    last_started_at: Option<DateTime<Utc>>,
    last_finished_at: Option<DateTime<Utc>>,
    last_success_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    items_seen: i64,
    items_changed: i64,
    age_seconds: Option<i64>,
    healthy: Option<bool>,
}

impl From<WorkerHeartbeatRow> for WorkerStatus {
    fn from(row: WorkerHeartbeatRow) -> Self {
        Self {
            worker: row.worker,
            status: row.status,
            expected_interval_secs: row.expected_interval_secs,
            last_started_at: row.last_started_at,
            last_finished_at: row.last_finished_at,
            last_success_at: row.last_success_at,
            last_error: row.last_error,
            items_seen: row.items_seen,
            items_changed: row.items_changed,
            age_seconds: row.age_seconds,
            healthy: row.healthy,
        }
    }
}

/// List live repeaters ordered by display name, then callsign and id.
pub async fn list_repeaters(
    pool: &PgPool,
    filters: &RepeaterFilters,
    page: Pagination,
) -> Result<Page<LiveRepeaterSummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT ");
    query.push(REPEATER_SUMMARY_COLUMNS);
    query.push(" FROM live_repeaters r WHERE TRUE");
    push_repeater_filters(&mut query, filters);
    query.push(" ORDER BY r.name ASC NULLS LAST, r.callsign ASC NULLS LAST, r.id ASC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<RepeaterSummaryRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("live repeater list", error))?;

    let total = repeater_count(pool, filters).await?;

    Ok(Page {
        items: rows.into_iter().map(LiveRepeaterSummary::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Fetch one live repeater with its descriptive fields.
pub async fn get_repeater(pool: &PgPool, id: Uuid) -> Result<Option<LiveRepeaterDetail>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT ");
    query.push(REPEATER_DETAIL_COLUMNS);
    query.push(" FROM live_repeaters r WHERE r.id = ");
    query.push_bind(id);

    let row = query
        .build_query_as::<RepeaterDetailRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| query_error("live repeater detail", error))?;

    Ok(row.map(LiveRepeaterDetail::from))
}

/// List live sondes, most recently seen first.
pub async fn list_sondes(
    pool: &PgPool,
    filters: &SondeFilters,
    page: Pagination,
) -> Result<Page<LiveSondeSummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT ");
    query.push(SONDE_SUMMARY_COLUMNS);
    query.push(" FROM live_sondes s WHERE TRUE");
    push_sonde_filters(&mut query, filters);
    query.push(" ORDER BY s.last_seen_at DESC NULLS LAST, s.serial ASC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<SondeSummaryRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("live sonde list", error))?;

    let total = sonde_count(pool, filters).await?;

    Ok(Page {
        items: rows.into_iter().map(LiveSondeSummary::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// Fetch one live sonde and up to 720 track points from the last `hours`.
///
/// `hours` is clamped to 1–6 here as a second line of defence; the route also
/// clamps it so negative and oversized query values behave consistently.
pub async fn get_sonde(
    pool: &PgPool,
    serial: &str,
    hours: i64,
) -> Result<Option<LiveSondeDetail>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT ");
    query.push(SONDE_SUMMARY_COLUMNS);
    query.push(" FROM live_sondes s WHERE s.serial = ");
    query.push_bind(serial);

    let row = query
        .build_query_as::<SondeSummaryRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| query_error("live sonde detail", error))?;

    let Some(row) = row else {
        return Ok(None);
    };

    let hours = i32::try_from(hours.clamp(1, 6)).unwrap_or(2);
    let positions = sqlx::query_as::<_, SondePositionRow>(SONDE_POSITIONS_SQL)
        .bind(serial)
        .bind(hours)
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("live sonde positions", error))?;

    Ok(Some(row.into_detail(positions)))
}

/// List active WebSDR receivers, alphabetically by name.
pub async fn list_web_sdrs(
    pool: &PgPool,
    filters: &WebSdrFilters,
    page: Pagination,
) -> Result<Page<WebSdrSummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT ");
    query.push(WEBSDR_COLUMNS);
    query.push(" FROM web_sdr_receivers w WHERE w.is_active = true");
    push_web_sdr_filters(&mut query, filters);
    query.push(" ORDER BY w.name ASC, w.id ASC LIMIT ");
    query.push_bind(page.limit);
    query.push(" OFFSET ");
    query.push_bind(page.offset);

    let rows = query
        .build_query_as::<WebSdrRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("web sdr list", error))?;

    let total = web_sdr_count(pool, filters).await?;

    Ok(Page {
        items: rows.into_iter().map(WebSdrSummary::from).collect(),
        total,
        limit: page.limit,
        offset: page.offset,
    })
}

/// List every receiver for the admin view, including inactive ones.
pub async fn list_admin_web_sdrs(pool: &PgPool) -> Result<Vec<AdminWebSdrSummary>, ApiError> {
    let rows = sqlx::query_as::<_, AdminWebSdrRow>(
        "SELECT \
             id, name, url, \
             ST_Y(location::geometry)::float8 AS lat, \
             ST_X(location::geometry)::float8 AS lon, \
             location_name, bands, status, users, notes, is_active, \
             last_checked_at, last_online_at \
         FROM web_sdr_receivers \
         ORDER BY name ASC, id ASC",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| query_error("admin web sdr list", error))?;

    Ok(rows.into_iter().map(AdminWebSdrSummary::from).collect())
}

/// Insert one admin-curated receiver. The source is always `MANUAL` and the
/// receiver starts active; the worker owns the health columns.
pub async fn create_web_sdr(
    pool: &PgPool,
    receiver: &NewWebSdr,
) -> Result<AdminWebSdrSummary, ApiError> {
    let row = sqlx::query_as::<_, AdminWebSdrRow>(
        "INSERT INTO web_sdr_receivers (\
             name, url, location, location_name, bands, notes, source, is_active, created_by\
         ) VALUES (\
             $1, $2, \
             CASE WHEN $3::double precision IS NULL OR $4::double precision IS NULL \
                  THEN NULL \
                  ELSE ST_SetSRID(ST_MakePoint($4::double precision, $3::double precision), 4326)::geography \
             END, \
             $5, $6, $7, 'MANUAL', true, $8\
         ) RETURNING \
             id, name, url, \
             ST_Y(location::geometry)::float8 AS lat, \
             ST_X(location::geometry)::float8 AS lon, \
             location_name, bands, status, users, notes, is_active, \
             last_checked_at, last_online_at",
    )
        .bind(&receiver.name)
        .bind(&receiver.url)
        .bind(receiver.location.map(|point| point.lat))
        .bind(receiver.location.map(|point| point.lon))
        .bind(receiver.location_name.as_deref())
        .bind(receiver.bands.as_deref())
        .bind(receiver.notes.as_deref())
        .bind(receiver.created_by)
        .fetch_one(pool)
        .await
        .map_err(|error| web_sdr_write_error("admin web sdr create", error))?;

    Ok(AdminWebSdrSummary::from(row))
}

/// Apply a partial update and return the refreshed receiver.
pub async fn update_web_sdr(
    pool: &PgPool,
    id: Uuid,
    changes: &WebSdrChanges,
) -> Result<Option<AdminWebSdrSummary>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("UPDATE web_sdr_receivers SET ");
    let mut comma = false;

    if let Some(name) = changes.name.as_deref() {
        if comma {
            query.push(", ");
        }
        query.push("name = ");
        query.push_bind(name);
        comma = true;
    }

    if let Some(url) = changes.url.as_deref() {
        if comma {
            query.push(", ");
        }
        query.push("url = ");
        query.push_bind(url);
        comma = true;
    }

    if let Some(location) = changes.location {
        if comma {
            query.push(", ");
        }
        match location {
            Some(point) => {
                query.push("location = ST_SetSRID(ST_MakePoint(");
                query.push_bind(point.lon);
                query.push(", ");
                query.push_bind(point.lat);
                query.push("), 4326)::geography");
            }
            None => {
                query.push("location = NULL");
            }
        }
        comma = true;
    }

    if let Some(location_name) = changes.location_name.as_ref().map(Option::as_deref) {
        if comma {
            query.push(", ");
        }
        query.push("location_name = ");
        match location_name {
            Some(value) => {
                query.push_bind(value);
            }
            None => {
                query.push("NULL");
            }
        }
        comma = true;
    }

    if let Some(bands) = changes.bands.as_ref().map(Option::as_deref) {
        if comma {
            query.push(", ");
        }
        query.push("bands = ");
        match bands {
            Some(value) => {
                query.push_bind(value);
            }
            None => {
                query.push("NULL");
            }
        }
        comma = true;
    }

    if let Some(notes) = changes.notes.as_ref().map(Option::as_deref) {
        if comma {
            query.push(", ");
        }
        query.push("notes = ");
        match notes {
            Some(value) => {
                query.push_bind(value);
            }
            None => {
                query.push("NULL");
            }
        }
        comma = true;
    }

    if let Some(is_active) = changes.is_active {
        if comma {
            query.push(", ");
        }
        query.push("is_active = ");
        query.push_bind(is_active);
    }

    query.push(" WHERE id = ");
    query.push_bind(id);
    query.push(" RETURNING ");
    query.push(ADMIN_WEBSDR_COLUMNS);

    let row = query
        .build_query_as::<AdminWebSdrRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| web_sdr_write_error("admin web sdr update", error))?;

    Ok(row.map(AdminWebSdrSummary::from))
}

/// Delete one receiver. Returns `false` when it does not exist.
pub async fn delete_web_sdr(pool: &PgPool, id: Uuid) -> Result<bool, ApiError> {
    let deleted = sqlx::query("DELETE FROM web_sdr_receivers WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|error| query_error("admin web sdr delete", error))?
        .rows_affected();

    Ok(deleted > 0)
}

/// Counts for every current live feed: all repeaters and sondes, and active
/// WebSDR receivers only. Timestamps are the latest row update per feed.
pub async fn summary(pool: &PgPool) -> Result<LiveSummary, ApiError> {
    let row = sqlx::query_as::<_, SummaryRow>(
        "SELECT \
             (SELECT count(*) FROM live_repeaters) AS repeaters, \
             (SELECT count(*) FROM live_sondes) AS sondes, \
             (SELECT count(*) FROM web_sdr_receivers WHERE is_active) AS web_sdrs, \
             (SELECT max(updated_at) FROM live_repeaters) AS last_repeater_update, \
             (SELECT max(updated_at) FROM live_sondes) AS last_sonde_update, \
             (SELECT max(last_checked_at) FROM web_sdr_receivers WHERE is_active) \
                 AS last_web_sdr_check",
    )
    .fetch_one(pool)
    .await
    .map_err(|error| query_error("live summary", error))?;

    Ok(LiveSummary {
        repeaters: row.repeaters,
        sondes: row.sondes,
        web_sdrs: row.web_sdrs,
        last_repeater_update: row.last_repeater_update,
        last_sonde_update: row.last_sonde_update,
        last_web_sdr_check: row.last_web_sdr_check,
    })
}

/// List every worker heartbeat, ordered by worker name.
pub async fn list_workers(pool: &PgPool) -> Result<WorkersResponse, ApiError> {
    let rows = sqlx::query_as::<_, WorkerHeartbeatRow>(WORKER_HEARTBEATS_SQL)
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("worker heartbeat list", error))?;

    Ok(WorkersResponse {
        workers: rows.into_iter().map(WorkerStatus::from).collect(),
    })
}

async fn repeater_count(pool: &PgPool, filters: &RepeaterFilters) -> Result<i64, ApiError> {
    let mut query =
        QueryBuilder::<Postgres>::new("SELECT count(*) FROM live_repeaters r WHERE TRUE");
    push_repeater_filters(&mut query, filters);
    query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("live repeater count", error))
}

async fn sonde_count(pool: &PgPool, filters: &SondeFilters) -> Result<i64, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT count(*) FROM live_sondes s WHERE TRUE");
    push_sonde_filters(&mut query, filters);
    query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("live sonde count", error))
}

async fn web_sdr_count(pool: &PgPool, filters: &WebSdrFilters) -> Result<i64, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT count(*) FROM web_sdr_receivers w WHERE w.is_active = true",
    );
    push_web_sdr_filters(&mut query, filters);
    query
        .build_query_scalar::<i64>()
        .fetch_one(pool)
        .await
        .map_err(|error| query_error("web sdr count", error))
}

fn push_repeater_filters(builder: &mut QueryBuilder<Postgres>, filters: &RepeaterFilters) {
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

fn push_sonde_filters(builder: &mut QueryBuilder<Postgres>, filters: &SondeFilters) {
    if let Some(query) = filters.q.as_deref() {
        let pattern = like_pattern(query);
        builder.push(" AND (s.serial ILIKE ");
        builder.push_bind(pattern.clone());
        builder.push(" ESCAPE '\\' OR s.sonde_type ILIKE ");
        builder.push_bind(pattern.clone());
        builder.push(" ESCAPE '\\' OR s.manufacturer ILIKE ");
        builder.push_bind(pattern);
        builder.push(" ESCAPE '\\')");
    }

    if let Some(status) = filters.status.as_deref() {
        builder.push(" AND s.status = ");
        builder.push_bind(status);
    }

    if let Some(bbox) = filters.bbox {
        builder.push(
            " AND s.latest_position IS NOT NULL AND \
             ST_Intersects(s.latest_position::geometry, ST_MakeEnvelope(",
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

fn push_web_sdr_filters(builder: &mut QueryBuilder<Postgres>, filters: &WebSdrFilters) {
    if let Some(status) = filters.status.as_deref() {
        builder.push(" AND w.status = ");
        builder.push_bind(status);
    }

    if let Some(bbox) = filters.bbox {
        builder.push(
            " AND w.location IS NOT NULL AND ST_Intersects(w.location::geometry, \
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

fn geo_point(lat: Option<f64>, lon: Option<f64>) -> Option<GeoPoint> {
    match (lat, lon) {
        (Some(lat), Some(lon)) => Some(GeoPoint { lat, lon }),
        _ => None,
    }
}

fn query_error(context: &'static str, error: sqlx::Error) -> ApiError {
    super::query_error(context, "live query failed", "live data unavailable", error)
}

fn web_sdr_write_error(context: &'static str, error: sqlx::Error) -> ApiError {
    if error
        .as_database_error()
        .is_some_and(|database_error| database_error.is_unique_violation())
    {
        return ApiError::conflict("odbiornik z tym URL już istnieje");
    }

    tracing::error!(%error, context = context, "web sdr write failed");
    ApiError::internal("aktualizacja odbiornika WebSDR jest niedostępna")
}
