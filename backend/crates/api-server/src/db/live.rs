//! Live feed read queries.
//!
//! Live data is current-state only, so there is no `as_of` path. The `raw`
//! JSON columns are internal and are never selected here.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};
use url::Url;
use uuid::Uuid;

use super::like_pattern;
use crate::db::stations::{Bbox, Pagination};
use crate::error::ApiError;
use crate::models::{
    AdminWebSdrSummary, GeoPoint, LiveRepeaterDetail, LiveRepeaterSummary, LiveSondeDetail,
    LiveSondeSummary, LiveSummary, Page, SondePosition, WebSdrSummary, WorkerDetailResponse,
    WorkerRunSummary, WorkerStatus, WorkersResponse,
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
    pub sdr_type: Option<String>,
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
    w.location_name, w.bands, w.bands_hz, w.sdr_type, w.status, w.users, \
    w.users_max, w.ext_api, w.last_checked_at, w.last_online_at, w.attribution, \
    (w.last_checked_at IS NULL OR w.last_checked_at < now() - interval '10 minutes') AS stale";

/// Columns returned by the admin receiver endpoints. `created_by` and the row
/// timestamps are internal and deliberately not selected.
const ADMIN_WEBSDR_COLUMNS: &str = "\
    id, name, url, \
    ST_Y(location::geometry)::float8 AS lat, \
    ST_X(location::geometry)::float8 AS lon, \
    location_name, bands, bands_hz, sdr_type, status, users, users_max, ext_api, \
    source, attribution, last_imported_at, health_fail_count, last_error, notes, \
    is_active, last_checked_at, last_online_at";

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

/// Worker catalog rows joined with their latest heartbeat.
///
/// `age_seconds` and `healthy` are derived in Rust by [`worker_health`] using
/// the caller's clock, so `/admin/workers` and `/admin/slo` share one rule and
/// tests can inject a deterministic `now`.
///
/// The join is a FULL OUTER JOIN: a catalog row without a heartbeat still
/// appears (`has_run = false`), and an unseeded heartbeat does not disappear
/// (it uses the `UNCATEGORIZED` fallback and `has_catalog = false`).
const WORKER_SUMMARY_SELECT: &str = "\
    SELECT x.worker, x.source_key, x.source_name, x.category, x.data_category, \
           x.worker_kind, x.fetch_mode, x.deployment_kind, x.health_mode, \
           x.endpoint, x.schedule, x.priority, x.enabled, x.needs_network, \
           x.needs_secrets, x.secret_env_prefix, x.retention_days, x.status, \
           x.expected_interval_secs, x.last_started_at, x.last_finished_at, \
           x.last_success_at, x.last_error, x.items_seen, x.items_changed, \
           x.has_run, x.has_catalog \
    FROM ( \
        SELECT COALESCE(w.worker, h.worker) AS worker, \
               w.source_key, s.name AS source_name, \
               COALESCE(w.category, 'UNCATEGORIZED') AS category, \
               COALESCE(w.data_category, 'UNCATEGORIZED') AS data_category, \
               COALESCE(w.worker_kind, 'UNKNOWN') AS worker_kind, \
               COALESCE(w.fetch_mode, 'UNKNOWN') AS fetch_mode, \
               COALESCE(w.deployment_kind, 'UNKNOWN') AS deployment_kind, \
               COALESCE(w.health_mode, 'UNKNOWN') AS health_mode, \
               w.endpoint, w.schedule, \
               COALESCE(w.priority, 100::smallint) AS priority, \
               COALESCE(w.enabled, false) AS enabled, \
               COALESCE(w.needs_network, false) AS needs_network, \
               COALESCE(w.needs_secrets, false) AS needs_secrets, \
               w.secret_env_prefix, w.retention_days, \
               COALESCE(h.status, 'UNKNOWN') AS status, \
               COALESCE(h.expected_interval_secs, 0) AS expected_interval_secs, \
               h.last_started_at, h.last_finished_at, h.last_success_at, \
               h.last_error, \
               COALESCE(h.items_seen, 0) AS items_seen, \
               COALESCE(h.items_changed, 0) AS items_changed, \
               (h.worker IS NOT NULL) AS has_run, \
               (w.worker IS NOT NULL) AS has_catalog \
        FROM worker_catalog w \
        FULL OUTER JOIN worker_heartbeats h ON h.worker = w.worker \
        LEFT JOIN source_catalog s ON s.key = w.source_key \
    ) x";

/// Shared worker health evaluation for `/admin/workers` and `/admin/slo`.
///
/// Keeps the 6b health-loop rule: a worker without a successful run is
/// unknown, except when its first run already ended `FAILED` or `DEGRADED`,
/// which is unhealthy and must alert. A recent success is fresh regardless of
/// the row's status, so a `DEGRADED` worker that just succeeded stays healthy.
/// A NULL or non-positive `expected_interval_secs` otherwise means unknown
/// health. A success is fresh while its age is at most
/// `expected_interval_secs * 2 + 60`.
pub fn worker_health(
    last_success_at: Option<DateTime<Utc>>,
    expected_interval_secs: i32,
    status: &str,
    now: DateTime<Utc>,
) -> (Option<i64>, Option<bool>) {
    let age_seconds =
        last_success_at.map(|success| (now - success).num_milliseconds().div_euclid(1000));

    let healthy = match last_success_at {
        None if matches!(status, "FAILED" | "DEGRADED") => Some(false),
        None => None,
        Some(_) if expected_interval_secs <= 0 => None,
        Some(_) => {
            Some(age_seconds.is_some_and(|age| age <= i64::from(expected_interval_secs) * 2 + 60))
        }
    };

    (age_seconds, healthy)
}

/// The newest `worker_runs` rows for one worker.
const WORKER_RUNS_SQL: &str = "\
    SELECT id, worker, started_at, finished_at, status, items_seen, \
           items_changed, error \
    FROM worker_runs \
    WHERE worker = $1 \
    ORDER BY started_at DESC, id DESC \
    LIMIT 20";

/// Category labels accepted by `GET /api/v1/admin/workers?category=`.
///
/// `UNCATEGORIZED` is an API fallback for heartbeat-only rows, not a database
/// catalog value.
pub const WORKER_CATEGORIES: [&str; 16] = [
    "UKE_PL",
    "UKE_OPEN_DATA",
    "EXTERNAL_STATIC",
    "LIVE_RF",
    "MESH_LORA",
    "DMR_NETWORKS",
    "ENVIRONMENT",
    "GEOSPATIAL",
    "DERIVED",
    "BROADCAST",
    "AMATEUR",
    "MARITIME",
    "SPECTRUM",
    "CELLULAR",
    "NETWORK_INFRA",
    "UNCATEGORIZED",
];

/// Data-category labels accepted by `GET /api/v1/admin/workers?data_category=`.
pub const WORKER_DATA_CATEGORIES: [&str; 27] = [
    "STATIONS",
    "NETWORK_SITES",
    "REGISTRY",
    "EXTERNAL_SITES",
    "CALLSIGNS",
    "LIVE_NODES",
    "LIVE_AIRCRAFT",
    "LIVE_VESSELS",
    "HF_SPOTS",
    "WEATHER",
    "GEOSPATIAL",
    "BROADCAST",
    "SATELLITES",
    "ANALYTICS",
    "OPERATORS",
    "EQUIPMENT",
    "BROADBAND",
    "NUMBERING",
    "AMATEUR",
    "MARITIME",
    "SPECTRUM",
    "CELL_SITES",
    "NETWORK_CITIES",
    "NETWORK_FACILITIES",
    "NETWORK_ROUTES",
    "SUBMARINE_CABLES",
    "UNCATEGORIZED",
];

/// Worker kinds accepted by `GET /api/v1/admin/workers?kind=`.
pub const WORKER_KINDS: [&str; 6] = [
    "BATCH_INGEST",
    "FETCH_SYNC",
    "LIVE_STREAM",
    "LIVE_POLL",
    "DERIVED",
    "EXPORT",
];

/// Status labels accepted by `GET /api/v1/admin/workers?status=`.
pub const WORKER_STATUSES: [&str; 6] =
    ["RUNNING", "OK", "SKIPPED", "DEGRADED", "FAILED", "UNKNOWN"];

/// The allowlisted sort fields for the admin worker list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerSort {
    Worker,
    Category,
    DataCategory,
    Kind,
    Status,
    LastSuccessAt,
    ItemsSeen,
    Priority,
    ExpectedIntervalSecs,
    ItemsChanged,
}

impl WorkerSort {
    /// The accepted `sort` values, in the order shown to clients.
    pub const VALUES: &'static str = "worker, category, data_category, kind, status, \
         last_success_at, items_seen, priority, expected_interval_secs, items_changed";

    /// Parses an allowlisted `sort` value.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "worker" => Some(Self::Worker),
            "category" => Some(Self::Category),
            "data_category" => Some(Self::DataCategory),
            "kind" => Some(Self::Kind),
            "status" => Some(Self::Status),
            "last_success_at" => Some(Self::LastSuccessAt),
            "items_seen" => Some(Self::ItemsSeen),
            "priority" => Some(Self::Priority),
            "expected_interval_secs" => Some(Self::ExpectedIntervalSecs),
            "items_changed" => Some(Self::ItemsChanged),
            _ => None,
        }
    }

    fn column(self) -> &'static str {
        match self {
            Self::Worker => "x.worker",
            Self::Category => "x.category",
            Self::DataCategory => "x.data_category",
            Self::Kind => "x.worker_kind",
            Self::Status => "x.status",
            Self::LastSuccessAt => "x.last_success_at",
            Self::ItemsSeen => "x.items_seen",
            Self::Priority => "x.priority",
            // The subquery already coalesces these heartbeat columns to zero;
            // keep the explicit form so the null-ordering intent is local.
            Self::ExpectedIntervalSecs => "COALESCE(x.expected_interval_secs, 0)",
            Self::ItemsChanged => "COALESCE(x.items_changed, 0)",
        }
    }
}

/// A validated sort direction for the admin worker list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerDirection {
    Asc,
    Desc,
}

impl WorkerDirection {
    /// The accepted `order` values, in the order shown to clients.
    pub const VALUES: &'static str = "asc, desc";

    /// Parses an allowlisted `order` value.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "asc" => Some(Self::Asc),
            "desc" => Some(Self::Desc),
            _ => None,
        }
    }

    fn as_sql(self) -> &'static str {
        match self {
            Self::Asc => "ASC",
            Self::Desc => "DESC",
        }
    }
}

/// The validated ordering for the admin worker list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerOrder {
    pub sort: Option<WorkerSort>,
    pub direction: WorkerDirection,
}

impl WorkerOrder {
    /// Builds an ordering from a parsed sort and an optional direction.
    ///
    /// The default (no `sort`) is `category ASC, priority ASC, worker ASC`.
    /// Explicit sorts append `worker ASC` as the stable tie-breaker.
    pub fn new(sort: Option<WorkerSort>, direction: Option<WorkerDirection>) -> Self {
        Self {
            sort,
            direction: direction.unwrap_or(WorkerDirection::Asc),
        }
    }

    fn push(self, builder: &mut QueryBuilder<Postgres>) {
        builder.push(" ORDER BY ");

        let Some(sort) = self.sort else {
            builder.push("x.category ASC, x.priority ASC, x.worker ASC");
            return;
        };

        builder.push(sort.column());
        builder.push(" ");
        builder.push(self.direction.as_sql());

        if sort == WorkerSort::LastSuccessAt {
            builder.push(" NULLS LAST");
        }
        if sort != WorkerSort::Worker {
            builder.push(", x.worker ASC");
        }
    }
}

impl Default for WorkerOrder {
    fn default() -> Self {
        Self {
            sort: None,
            direction: WorkerDirection::Asc,
        }
    }
}

/// Filters for the admin worker list.
#[derive(Debug, Clone, Default)]
pub struct WorkerFilters {
    pub category: Option<String>,
    pub data_category: Option<String>,
    pub kind: Option<String>,
    pub status: Option<String>,
    pub enabled: Option<bool>,
    pub q: Option<String>,
    pub order: WorkerOrder,
}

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
    bands_hz: Option<Value>,
    sdr_type: String,
    status: String,
    users: Option<i32>,
    users_max: Option<i32>,
    ext_api: Option<i16>,
    last_checked_at: Option<DateTime<Utc>>,
    last_online_at: Option<DateTime<Utc>>,
    attribution: Option<String>,
    stale: bool,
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
            bands_hz: row.bands_hz,
            sdr_type: row.sdr_type,
            status: row.status,
            users: row.users,
            users_max: row.users_max,
            ext_api: row.ext_api,
            last_checked_at: row.last_checked_at,
            last_online_at: row.last_online_at,
            attribution: row.attribution,
            stale: row.stale,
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
    bands_hz: Option<Value>,
    sdr_type: String,
    status: String,
    users: Option<i32>,
    users_max: Option<i32>,
    ext_api: Option<i16>,
    source: String,
    attribution: Option<String>,
    last_imported_at: Option<DateTime<Utc>>,
    health_fail_count: i32,
    last_error: Option<String>,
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
            bands_hz: row.bands_hz,
            sdr_type: row.sdr_type,
            status: row.status,
            users: row.users,
            users_max: row.users_max,
            ext_api: row.ext_api,
            source: row.source,
            attribution: row.attribution,
            last_imported_at: row.last_imported_at,
            health_fail_count: row.health_fail_count,
            last_error: row.last_error,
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
struct WorkerSummaryRow {
    worker: String,
    source_key: Option<String>,
    source_name: Option<String>,
    category: String,
    data_category: String,
    worker_kind: String,
    fetch_mode: String,
    deployment_kind: String,
    health_mode: String,
    endpoint: Option<String>,
    schedule: Option<String>,
    priority: i16,
    enabled: bool,
    needs_network: bool,
    needs_secrets: bool,
    secret_env_prefix: Option<String>,
    retention_days: Option<i32>,
    status: String,
    expected_interval_secs: i32,
    last_started_at: Option<DateTime<Utc>>,
    last_finished_at: Option<DateTime<Utc>>,
    last_success_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    items_seen: i64,
    items_changed: i64,
    has_run: bool,
    has_catalog: bool,
}

impl WorkerSummaryRow {
    fn into_status(self, now: DateTime<Utc>) -> WorkerStatus {
        let (age_seconds, healthy) = worker_health(
            self.last_success_at,
            self.expected_interval_secs,
            &self.status,
            now,
        );

        WorkerStatus {
            worker: self.worker,
            source_key: self.source_key,
            source_name: self.source_name,
            category: self.category,
            data_category: self.data_category,
            worker_kind: self.worker_kind,
            fetch_mode: self.fetch_mode,
            deployment_kind: self.deployment_kind,
            health_mode: self.health_mode,
            endpoint: redact_endpoint(self.endpoint.as_deref()),
            schedule: self.schedule,
            priority: self.priority,
            enabled: self.enabled,
            needs_network: self.needs_network,
            needs_secrets: self.needs_secrets,
            secret_env_prefix: self.secret_env_prefix,
            retention_days: self.retention_days,
            status: self.status,
            expected_interval_secs: self.expected_interval_secs,
            last_started_at: self.last_started_at,
            last_finished_at: self.last_finished_at,
            last_success_at: self.last_success_at,
            last_error: self.last_error,
            items_seen: self.items_seen,
            items_changed: self.items_changed,
            age_seconds,
            healthy,
            has_run: self.has_run,
            has_catalog: self.has_catalog,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct WorkerRunRow {
    id: i64,
    worker: String,
    started_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
    status: String,
    items_seen: i64,
    items_changed: i64,
    error: Option<String>,
}

impl From<WorkerRunRow> for WorkerRunSummary {
    fn from(row: WorkerRunRow) -> Self {
        Self {
            id: row.id,
            worker: row.worker,
            started_at: row.started_at,
            finished_at: row.finished_at,
            status: row.status,
            items_seen: row.items_seen,
            items_changed: row.items_changed,
            error: row.error,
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
             location_name, bands, bands_hz, sdr_type, status, users, users_max, \
             ext_api, source, attribution, last_imported_at, health_fail_count, \
             last_error, notes, is_active, last_checked_at, last_online_at \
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
             location_name, bands, bands_hz, sdr_type, status, users, users_max, \
             ext_api, source, attribution, last_imported_at, health_fail_count, \
             last_error, notes, is_active, last_checked_at, last_online_at",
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

    let mesh_nodes = super::mesh::mesh_summary(pool).await?;

    Ok(LiveSummary {
        repeaters: row.repeaters,
        sondes: row.sondes,
        web_sdrs: row.web_sdrs,
        mesh_nodes,
        last_repeater_update: row.last_repeater_update,
        last_sonde_update: row.last_sonde_update,
        last_web_sdr_check: row.last_web_sdr_check,
    })
}

/// List catalog workers and unseeded heartbeats with the requested filters.
pub async fn list_workers(
    pool: &PgPool,
    filters: &WorkerFilters,
) -> Result<WorkersResponse, ApiError> {
    list_workers_at(pool, filters, Utc::now()).await
}

/// Same as [`list_workers`] with an injected clock for deterministic health.
pub(crate) async fn list_workers_at(
    pool: &PgPool,
    filters: &WorkerFilters,
    now: DateTime<Utc>,
) -> Result<WorkersResponse, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(WORKER_SUMMARY_SELECT);
    query.push(" WHERE TRUE");
    push_worker_filters(&mut query, filters);
    filters.order.push(&mut query);

    let rows = query
        .build_query_as::<WorkerSummaryRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("worker list", error))?;

    Ok(WorkersResponse {
        workers: rows.into_iter().map(|row| row.into_status(now)).collect(),
    })
}

/// Fetch one worker summary by id. Returns `None` for an unknown worker.
pub async fn get_worker(
    pool: &PgPool,
    worker: &str,
) -> Result<Option<WorkerDetailResponse>, ApiError> {
    let Some(summary) = fetch_worker_summary(pool, worker).await? else {
        return Ok(None);
    };

    let runs = sqlx::query_as::<_, WorkerRunRow>(WORKER_RUNS_SQL)
        .bind(worker)
        .fetch_all(pool)
        .await
        .map_err(|error| query_error("worker runs", error))?;

    Ok(Some(WorkerDetailResponse {
        worker: summary,
        runs: runs.into_iter().map(WorkerRunSummary::from).collect(),
    }))
}

/// The result of an admin catalog enable/disable request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerEnableOutcome {
    /// The requested state was stored.
    Updated,
    /// No catalog row has this worker id.
    NotFound,
    /// Enabling was refused because the worker's source is not license-clear.
    SourceNotApproved,
}

/// Enable or disable one catalog worker.
///
/// Disabling is always accepted for an existing row. Enabling is accepted for a
/// derived worker (`source_key IS NULL`) or when its source is approved,
/// key-free, and uses a free auth mode; otherwise the stored state is left
/// unchanged and the caller receives [`WorkerEnableOutcome::SourceNotApproved`].
pub async fn set_worker_enabled(
    pool: &PgPool,
    worker: &str,
    enabled: bool,
) -> Result<WorkerEnableOutcome, ApiError> {
    let (found, updated): (bool, bool) = sqlx::query_as(
        "WITH target AS ( \
             SELECT w.worker, w.source_key, s.license_status, s.key_free, s.auth_mode \
             FROM worker_catalog w \
             LEFT JOIN source_catalog s ON s.key = w.source_key \
             WHERE w.worker = $1 \
         ), updated AS ( \
             UPDATE worker_catalog w \
             SET enabled = $2 \
             FROM target t \
             WHERE w.worker = t.worker \
               AND ( \
                   NOT $2 \
                   OR t.source_key IS NULL \
                   OR ( \
                       t.license_status = 'approved' \
                       AND t.key_free \
                       AND t.auth_mode IN ( \
                           'FREE_NO_KEY', 'FREE_KEY', 'FREE_ACCOUNT', \
                           'FREE_APPROVAL', 'RECIPROCITY' \
                       ) \
                   ) \
               ) \
             RETURNING w.worker \
         ) \
         SELECT EXISTS (SELECT 1 FROM target), EXISTS (SELECT 1 FROM updated)",
    )
    .bind(worker)
    .bind(enabled)
    .fetch_one(pool)
    .await
    .map_err(|error| query_error("worker update", error))?;

    Ok(match (found, updated) {
        (false, _) => WorkerEnableOutcome::NotFound,
        (true, true) => WorkerEnableOutcome::Updated,
        (true, false) => WorkerEnableOutcome::SourceNotApproved,
    })
}

/// Fetch one worker summary by id. Returns `None` for an unknown worker.
pub async fn get_worker_status(
    pool: &PgPool,
    worker: &str,
) -> Result<Option<WorkerStatus>, ApiError> {
    fetch_worker_summary(pool, worker).await
}

async fn fetch_worker_summary(
    pool: &PgPool,
    worker: &str,
) -> Result<Option<WorkerStatus>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(WORKER_SUMMARY_SELECT);
    query.push(" WHERE x.worker = ");
    query.push_bind(worker);

    let row = query
        .build_query_as::<WorkerSummaryRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| query_error("worker detail", error))?;

    let now = Utc::now();
    Ok(row.map(|row| row.into_status(now)))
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

fn push_worker_filters(builder: &mut QueryBuilder<Postgres>, filters: &WorkerFilters) {
    if let Some(category) = filters.category.as_deref() {
        builder.push(" AND x.category = ");
        builder.push_bind(category);
    }

    if let Some(data_category) = filters.data_category.as_deref() {
        builder.push(" AND x.data_category = ");
        builder.push_bind(data_category);
    }

    if let Some(kind) = filters.kind.as_deref() {
        builder.push(" AND x.worker_kind = ");
        builder.push_bind(kind);
    }

    if let Some(status) = filters.status.as_deref() {
        builder.push(" AND x.status = ");
        builder.push_bind(status);
    }

    if let Some(enabled) = filters.enabled {
        builder.push(" AND x.enabled = ");
        builder.push_bind(enabled);
    }

    if let Some(query) = filters.q.as_deref() {
        let pattern = like_pattern(query);
        builder.push(" AND (x.worker ILIKE ");
        builder.push_bind(pattern.clone());
        builder.push(" ESCAPE '\\' OR x.source_key ILIKE ");
        builder.push_bind(pattern.clone());
        builder.push(" ESCAPE '\\' OR x.source_name ILIKE ");
        builder.push_bind(pattern);
        builder.push(" ESCAPE '\\')");
    }
}

fn push_web_sdr_filters(builder: &mut QueryBuilder<Postgres>, filters: &WebSdrFilters) {
    if let Some(status) = filters.status.as_deref() {
        builder.push(" AND w.status = ");
        builder.push_bind(status);
    }

    if let Some(sdr_type) = filters.sdr_type.as_deref() {
        builder.push(" AND w.sdr_type = ");
        builder.push_bind(sdr_type);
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

/// Remove URL userinfo, credential-bearing query parameters, fragments, and
/// token-like path segments.
///
/// Endpoints may point at feeds whose query string carries a token. Returning
/// only a parsed, stripped URL is safer than trying to mask an opaque string;
/// an unparseable endpoint is omitted entirely.
fn redact_endpoint(endpoint: Option<&str>) -> Option<String> {
    let endpoint = endpoint?;
    let mut url = Url::parse(endpoint).ok()?;

    if url.set_username("").is_err() {
        return None;
    }
    let _ = url.set_password(None);
    url.set_fragment(None);

    let path = redact_path(url.path());
    url.set_path(&path);

    let filtered: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(key, _)| !is_sensitive_query_key(key))
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();

    if filtered.is_empty() {
        url.set_query(None);
    } else {
        let query = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(
                filtered
                    .iter()
                    .map(|(key, value)| (key.as_str(), value.as_str())),
            )
            .finish();
        url.set_query(Some(&query));
    }

    Some(url.into())
}

/// Replace credential-bearing path segments with `REDACTED`.
///
/// This mirrors `live-workers`' error-text redaction so an endpoint that carries
/// a token in the path does not leak it through the admin API.
fn redact_path(path: &str) -> String {
    let mut output = String::with_capacity(path.len());
    for (index, segment) in path.split('/').enumerate() {
        if index > 0 {
            output.push('/');
        }
        if is_token_path_segment(segment) {
            output.push_str("REDACTED");
        } else {
            output.push_str(segment);
        }
    }
    output
}

/// Whether a path segment looks like a credential rather than a route name.
fn is_token_path_segment(segment: &str) -> bool {
    const KEYWORDS: [&str; 8] = [
        "token",
        "secret",
        "password",
        "api_key",
        "apikey",
        "signature",
        "credential",
        "auth",
    ];

    let lower = segment.to_ascii_lowercase();
    if KEYWORDS.iter().any(|keyword| lower.contains(keyword)) {
        return true;
    }

    let long = segment.len() >= 24;
    let mixed = segment.chars().any(|c| c.is_ascii_alphabetic())
        && segment.chars().any(|c| c.is_ascii_digit());
    long && (mixed || segment.chars().filter(|c| matches!(c, '-' | '_')).count() >= 2)
}

fn is_sensitive_query_key(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "token" | "key" | "apikey" | "api_key" | "password" | "secret" | "access_token"
    )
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_redaction_strips_userinfo_and_sensitive_query_keys() {
        let redacted = redact_endpoint(Some(
            "https://alice:s3cret@api.example.test/feed?token=abc&band=2m\
             &key=def&apikey=ghi&api_key=jkl&password=mno&secret=pqr\
             &access_token=stu",
        ))
        .expect("URL parses");

        for secret in [
            "alice", "s3cret", "abc", "def", "ghi", "jkl", "mno", "pqr", "stu",
        ] {
            assert!(
                !redacted.contains(secret),
                "{redacted} must not contain {secret}"
            );
        }
        assert!(redacted.contains("api.example.test/feed"), "{redacted}");
        assert!(redacted.contains("band=2m"), "{redacted}");
    }

    #[test]
    fn endpoint_redaction_strips_fragments_and_token_path_segments() {
        let redacted = redact_endpoint(Some(
            "https://api.example.test/token/0123456789abcdef0123456789abcdef/feed\
             #access_token=fragment-secret",
        ))
        .expect("URL parses");

        for secret in ["0123456789abcdef", "fragment-secret"] {
            assert!(
                !redacted.contains(secret),
                "{redacted} must not contain {secret}"
            );
        }
        assert!(redacted.contains("/REDACTED/"), "{redacted}");
        assert!(redacted.contains("/feed"), "{redacted}");
        assert!(!redacted.contains('#'), "{redacted}");

        assert_eq!(
            redact_endpoint(Some("https://api.example.test/token/super-secret")),
            Some("https://api.example.test/REDACTED/REDACTED".to_string())
        );
    }

    #[test]
    fn endpoint_redaction_handles_empty_and_invalid_endpoints() {
        assert_eq!(
            redact_endpoint(Some("https://api.example.test/feed")),
            Some("https://api.example.test/feed".to_string())
        );
        assert_eq!(redact_endpoint(Some("not a url")), None);
        assert_eq!(redact_endpoint(None), None);
    }

    #[test]
    fn worker_health_keeps_the_shared_interval_plus_grace_rule() {
        use chrono::{Duration, TimeZone};

        let now = Utc
            .with_ymd_and_hms(2026, 12, 14, 12, 0, 0)
            .single()
            .expect("valid timestamp");

        assert_eq!(
            worker_health(Some(now - Duration::seconds(300)), 120, "OK", now),
            (Some(300), Some(true)),
            "exactly 2*interval+60 is still healthy"
        );
        assert_eq!(
            worker_health(Some(now - Duration::seconds(301)), 120, "OK", now),
            (Some(301), Some(false))
        );
        assert_eq!(
            worker_health(Some(now - Duration::seconds(30)), 60, "DEGRADED", now),
            (Some(30), Some(true)),
            "a recent success stays healthy regardless of status"
        );
        assert_eq!(
            worker_health(None, 60, "FAILED", now),
            (None, Some(false)),
            "a failed first run is unhealthy"
        );
        assert_eq!(
            worker_health(None, 60, "SKIPPED", now),
            (None, None),
            "a skipped first run is not a failure"
        );
        assert_eq!(worker_health(None, 60, "RUNNING", now), (None, None));
        assert_eq!(
            worker_health(Some(now - Duration::seconds(30)), 0, "OK", now),
            (Some(30), None),
            "a non-positive cadence is unknown"
        );
        assert_eq!(worker_health(None, 0, "UNKNOWN", now), (None, None));
    }

    #[test]
    fn worker_sort_and_order_allowlists_are_exact() {
        for value in [
            "worker",
            "category",
            "data_category",
            "kind",
            "status",
            "last_success_at",
            "items_seen",
            "priority",
            "expected_interval_secs",
            "items_changed",
        ] {
            assert!(WorkerSort::parse(value).is_some(), "{value}");
            assert!(WorkerSort::VALUES.contains(value), "{value} is advertised");
        }
        for value in ["Worker", "name", "started_at", "priority desc"] {
            assert!(WorkerSort::parse(value).is_none(), "{value}");
        }
        assert!(WorkerDirection::parse("asc").is_some());
        assert!(WorkerDirection::parse("desc").is_some());
        assert!(WorkerDirection::parse("ASC").is_none());
    }
}
