use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

pub use rf_engine::satellite_pass::SatellitePass;

/// The role stored in `users.role`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Admin,
    User,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::User => "user",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "admin" => Some(Self::Admin),
            "user" => Some(Self::User),
            _ => None,
        }
    }
}

impl std::fmt::Display for Role {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The authenticated principal inserted into request extensions by
/// `require_auth`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentUser {
    pub id: Uuid,
    pub username: String,
    pub role: Role,
}

/// One row of the public `feature_flags` allowlist.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct FlagRow {
    pub key: String,
    pub enabled: bool,
    pub description: String,
    pub updated_by_username: Option<String>,
    pub updated_at: DateTime<Utc>,
}

/// Response for `GET /api/v1/admin/flags`.
#[derive(Debug, Clone, Serialize)]
pub struct FlagsResponse {
    pub flags: Vec<FlagRow>,
}

/// Body for `PATCH /api/v1/admin/flags/{key}`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateFlagRequest {
    pub enabled: bool,
}

/// Public feature switches exposed by `GET /api/v1/config`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PublicFeatures {
    pub experimental_map_layers: bool,
}

/// Public, unauthenticated configuration for the SPA.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PublicConfigResponse {
    pub maintenance_mode: bool,
    pub read_only_mode: bool,
    pub features: PublicFeatures,
    pub version: Option<String>,
}

/// A user as exposed by the admin API. Never contains `password_hash`.
#[derive(Debug, Clone, Serialize)]
pub struct UserSummary {
    pub id: Uuid,
    pub username: String,
    pub role: Role,
    pub is_active: bool,
    pub last_login_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

/// Database row shape used to build a `UserSummary`. `role` is decoded as a
/// string because the column is a varchar with a check constraint.
#[derive(Debug, sqlx::FromRow)]
pub(crate) struct UserRow {
    pub id: Uuid,
    pub username: String,
    pub role: String,
    pub is_active: bool,
    pub last_login_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl From<UserRow> for UserSummary {
    fn from(row: UserRow) -> Self {
        Self {
            id: row.id,
            username: row.username,
            // `users_role_chk` guarantees one of the two values.
            role: Role::from_str(&row.role).unwrap_or(Role::User),
            is_active: row.is_active,
            last_login_at: row.last_login_at,
            created_at: row.created_at,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateUserRequest {
    pub username: String,
    pub password: String,
    pub role: Role,
}

#[derive(Debug, Deserialize)]
pub struct UpdateUserRequest {
    pub role: Option<Role>,
    pub is_active: Option<bool>,
    pub password: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ListUsersQuery {
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    pub q: Option<String>,
}

/// Query parameters for `GET /api/v1/admin/audit`.
///
/// `from`/`to` stay strings so malformed RFC3339 values get the standard API
/// error envelope, and `action`/`actor` are exact-match filters.
#[derive(Debug, Deserialize)]
pub struct AdminAuditQuery {
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    pub action: Option<String>,
    pub actor: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

/// One append-only admin audit row as exposed by the admin API.
///
/// `detail` is the stored small JSON object (`method` and `path` only);
/// request bodies, query strings, headers, and secrets are never persisted.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct AdminAuditEntry {
    pub id: i64,
    pub actor_user_id: Option<Uuid>,
    pub actor_username: String,
    pub action: String,
    pub target_type: String,
    pub target_id: Option<String>,
    pub outcome: String,
    pub detail: Value,
    pub source_ip: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// Query parameters for `GET /api/v1/admin/request-log`.
///
/// Text filters stay strings so length/method/status/date validation failures
/// get the standard API error envelope.
#[derive(Debug, Deserialize)]
pub struct RequestLogQuery {
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    pub username: Option<String>,
    pub method: Option<String>,
    pub route: Option<String>,
    pub status: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

/// Query parameters for `GET /api/v1/admin/request-log/export`.
///
/// `format` is required (`csv` or `json`) and `limit` (1–50,000, default
/// 10,000) is parsed explicitly so malformed values return the standard 400
/// envelope.
#[derive(Debug, Deserialize)]
pub struct RequestLogExportQuery {
    pub format: Option<String>,
    pub limit: Option<String>,
    pub username: Option<String>,
    pub method: Option<String>,
    pub route: Option<String>,
    pub status: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

/// Applied request-log filters serialized in export JSON responses.
///
/// Every key is always present (`null` when the filter was not supplied).
#[derive(Debug, Clone, Serialize)]
pub struct RequestLogExportFilters {
    pub username: Option<String>,
    pub method: Option<String>,
    pub route: Option<String>,
    pub status: Option<i16>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
}

/// JSON export payload for `GET /api/v1/admin/request-log/export?format=json`.
#[derive(Debug, Serialize)]
pub struct RequestLogExportResponse {
    pub generated_at: DateTime<Utc>,
    pub filters: RequestLogExportFilters,
    pub row_count: usize,
    pub limit: i64,
    pub truncated: bool,
    pub items: Vec<RequestLogEntry>,
}

/// One API request log row as exposed to the admin list/export API (Task 11).
///
/// Rows originate from the operational middleware in `request_log.rs`, which
/// already normalized routes, masked feed tokens, and redacted sensitive query
/// values; bodies, cookies, and raw secrets are never stored.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct RequestLogEntry {
    pub id: i64,
    pub created_at: DateTime<Utc>,
    pub user_id: Option<Uuid>,
    pub username: Option<String>,
    pub method: String,
    pub route: String,
    pub query: Option<String>,
    pub query_keys: Vec<String>,
    pub status: i16,
    pub duration_ms: i32,
    pub response_bytes: Option<i64>,
    /// Stored as PostgreSQL `inet`; admin list/export queries must select
    /// `host(source_ip) AS source_ip` so SQLx decodes it as `Option<String>`.
    pub source_ip: Option<String>,
    pub user_agent: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct LoginResponse {
    pub user: LoginUser,
}

#[derive(Debug, Serialize)]
pub struct LoginUser {
    pub username: String,
    pub role: Role,
}

#[derive(Debug, Serialize)]
pub struct MeResponse {
    pub user: MeUser,
}

#[derive(Debug, Serialize)]
pub struct MeUser {
    pub id: Uuid,
    pub username: String,
    pub role: Role,
}

#[derive(Debug, Serialize)]
pub struct UserResponse {
    pub user: UserSummary,
}

#[derive(Debug, Serialize)]
pub struct UsersResponse {
    pub users: Vec<UserSummary>,
    pub total: i64,
}

#[derive(Debug, Deserialize)]
pub struct ListIngestRunsQuery {
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    pub status: Option<String>,
    pub source_type: Option<String>,
    pub sort: Option<String>,
    pub order: Option<String>,
}

/// One `ingest_runs` row as returned by the admin API.
///
/// Never contains `resource_url` or `file_sha256`.
#[derive(Debug, Clone, Serialize)]
pub struct IngestRunSummary {
    pub id: i64,
    pub source_type: String,
    pub dataset_id: Option<String>,
    pub snapshot_date: Option<NaiveDate>,
    pub status: String,
    pub phase: String,
    pub rows_read: i64,
    pub rows_skipped: Option<i64>,
    pub rows_deduplicated: Option<i64>,
    pub rows_total: Option<i64>,
    pub rows_processed: i64,
    pub rows_inserted: i64,
    pub rows_updated: i64,
    pub rows_expired: i64,
    pub error: Option<String>,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub last_progress_at: DateTime<Utc>,
}

/// The admin data-status snapshot: database health, row counts, ingestion
/// freshness, and worker liveness.
#[derive(Debug, Clone, Serialize)]
pub struct DataStatusResponse {
    pub generated_at: DateTime<Utc>,
    pub database: DataStatusDatabase,
    pub counts: DataStatusCounts,
    pub source_counts: Vec<DataStatusSourceCount>,
    pub quality: DataStatusQuality,
    pub active_runs: Vec<ActiveIngestRun>,
    pub sources: Vec<DataStatusSource>,
    pub workers: Vec<WorkerStatus>,
}

/// Database versions and size.
#[derive(Debug, Clone, Serialize)]
pub struct DataStatusDatabase {
    pub postgres_version: String,
    pub postgis_version: String,
    pub schema_version: i64,
    pub size_bytes: i64,
}

/// Current row counts for the curated dataset.
#[derive(Debug, Clone, Serialize)]
pub struct DataStatusCounts {
    pub stations: i64,
    pub stations_active: i64,
    pub stations_expired: i64,
    pub stations_confirmed_dead: i64,
    pub channels: i64,
    pub network_sites: i64,
    pub bts_sites: i64,
    /// Active physical OpenCelliD rows, counted regardless of the source gate.
    pub opencellid_cells: i64,
    /// All current derived BTS sites.
    pub bts_canonical_sites: i64,
    /// Derived BTS sites with a confident UKE/OpenCelliD match.
    pub bts_matched_sites: i64,
    /// Derived BTS sites that need operator review.
    pub bts_ambiguous_sites: i64,
    pub registry_entries: i64,
    pub reference_channels: i64,
    pub live_repeaters: i64,
    pub live_sondes: i64,
    pub web_sdrs: i64,
}

/// Station and channel counts per source type.
#[derive(Debug, Clone, Serialize)]
pub struct DataStatusSourceCount {
    pub source_type: String,
    pub stations: i64,
    pub channels: i64,
}

/// Active-only data quality metrics, plus the current and recent failure counts.
#[derive(Debug, Clone, Serialize)]
pub struct DataStatusQuality {
    pub stations_missing_location: i64,
    pub stations_unknown_precision: i64,
    pub stations_without_channels: i64,
    /// Expected sources whose latest attempt failed.
    pub sources_failing: i64,
    /// All failed ingest runs started in the last seven days.
    pub failed_runs_7d: i64,
}

/// A currently running ingest run with derived progress and stall state.
#[derive(Debug, Clone, Serialize)]
pub struct ActiveIngestRun {
    pub id: i64,
    pub source_type: String,
    pub phase: String,
    pub rows_total: Option<i64>,
    pub rows_processed: i64,
    pub rows_inserted: i64,
    pub rows_updated: i64,
    pub rows_expired: i64,
    pub started_at: DateTime<Utc>,
    pub last_progress_at: DateTime<Utc>,
    pub elapsed_seconds: i64,
    pub progress_pct: Option<f64>,
    pub stalled: bool,
}

/// Freshness of one expected ingest source.
#[derive(Debug, Clone, Serialize)]
pub struct DataStatusSource {
    pub source_type: String,
    pub expected: bool,
    pub last_success: Option<DataStatusRunRef>,
    pub last_attempt: Option<DataStatusRunRef>,
    pub stale: bool,
}

/// A compact ingest-run reference used in the per-source freshness view.
#[derive(Debug, Clone, Serialize)]
pub struct DataStatusRunRef {
    pub id: i64,
    pub status: String,
    pub phase: String,
    pub snapshot_date: Option<NaiveDate>,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub rows_read: i64,
    pub rows_skipped: Option<i64>,
    pub rows_deduplicated: Option<i64>,
    pub rows_inserted: i64,
    pub rows_updated: i64,
    pub rows_expired: i64,
    pub error: Option<String>,
    pub age_seconds: Option<i64>,
}

/// One catalog worker joined with its latest heartbeat, plus derived freshness
/// and health. Heartbeat-only workers use the `UNCATEGORIZED` fallback and
/// expose `has_catalog = false`.
#[derive(Debug, Clone, Serialize)]
pub struct WorkerStatus {
    pub worker: String,
    pub source_key: Option<String>,
    pub source_name: Option<String>,
    pub category: String,
    pub data_category: String,
    pub worker_kind: String,
    pub fetch_mode: String,
    pub deployment_kind: String,
    pub health_mode: String,
    /// Sensitive query keys and URL userinfo are stripped before serialization.
    pub endpoint: Option<String>,
    pub schedule: Option<String>,
    pub priority: i16,
    pub enabled: bool,
    pub needs_network: bool,
    pub needs_secrets: bool,
    pub secret_env_prefix: Option<String>,
    pub retention_days: Option<i32>,
    pub status: String,
    pub expected_interval_secs: i32,
    pub last_started_at: Option<DateTime<Utc>>,
    pub last_finished_at: Option<DateTime<Utc>>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub items_seen: i64,
    pub items_changed: i64,
    pub age_seconds: Option<i64>,
    /// `None` when the worker has no declared cadence, so health is unknown.
    pub healthy: Option<bool>,
    /// `false` for a catalog row that has never written a heartbeat.
    pub has_run: bool,
    /// `false` for a heartbeat-only row with no `worker_catalog` entry.
    pub has_catalog: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkersResponse {
    pub workers: Vec<WorkerStatus>,
}

/// A catalog worker plus its newest finished runs.
#[derive(Debug, Clone, Serialize)]
pub struct WorkerDetailResponse {
    pub worker: WorkerStatus,
    pub runs: Vec<WorkerRunSummary>,
}

/// One `worker_runs` row. `started_at`/`finished_at` bracket a single run.
#[derive(Debug, Clone, Serialize)]
pub struct WorkerRunSummary {
    pub id: i64,
    pub worker: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub status: String,
    pub items_seen: i64,
    pub items_changed: i64,
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct WorkerListQuery {
    pub category: Option<String>,
    pub data_category: Option<String>,
    pub kind: Option<String>,
    pub status: Option<String>,
    /// Parsed by the route so a malformed value gets the standard API error
    /// envelope instead of a framework query-rejection response.
    pub enabled: Option<String>,
    pub q: Option<String>,
    pub sort: Option<String>,
    pub order: Option<String>,
}

/// The only mutable worker-catalog field exposed by the admin API.
#[derive(Debug, Deserialize)]
pub struct WorkerUpdateRequest {
    pub enabled: bool,
}

/// One curated source joined with runtime freshness and budget state.
#[derive(Debug, Clone, Serialize)]
pub struct SourceStatus {
    pub key: String,
    pub name: String,
    pub category: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub enabled: bool,
    pub auth_mode: String,
    pub key_free: bool,
    /// Environment variable name only; the value is never stored or returned.
    pub api_key_env: Option<String>,
    pub terms_url: Option<String>,
    pub license_status: String,
    pub privacy_review: Option<String>,
    pub data_freshness: String,
    pub refresh_interval_secs: Option<i32>,
    pub daily_budget: Option<i32>,
    pub bulk_source_url: Option<String>,
    pub stale_after_secs: Option<i32>,
    pub confidence: String,
    pub acquisition_mode: String,
    pub manual_file_types: Option<Vec<String>>,
    pub manual_max_bytes: Option<i64>,
    pub updated_at: DateTime<Utc>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub last_attempt_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub stale: bool,
    pub last_snapshot_key: Option<String>,
    pub budget_used_today: i64,
    pub budget_daily_limit: Option<i64>,
    pub budget_next_allowed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SourcesResponse {
    pub sources: Vec<SourceStatus>,
}

/// One public data-source catalog entry for the About page.
///
/// This is the safe allowlist only: no API-key environment name, bulk URL,
/// privacy review, consent reference, confidence, budget, refresh cadence, or
/// auth mode is selected or serialized.
#[derive(Debug, Clone, Serialize)]
pub struct DataSourceInfo {
    pub key: String,
    pub name: String,
    pub category: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub terms_url: Option<String>,
    pub enabled: bool,
    pub license_status: String,
    pub consent_required: bool,
    pub data_freshness: String,
    pub last_success_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DataSourcesResponse {
    pub generated_at: DateTime<Utc>,
    pub sources: Vec<DataSourceInfo>,
}

/// One uploaded manual-import file and its processing state.
#[derive(Debug, Clone, Serialize)]
pub struct ManualImportSummary {
    pub id: i64,
    pub source_key: String,
    pub filename: String,
    pub content_sha256: String,
    pub bytes: i64,
    pub content_type: Option<String>,
    pub uploaded_by: Uuid,
    pub uploaded_by_username: String,
    pub uploaded_at: DateTime<Utc>,
    pub status: String,
    pub error: Option<String>,
    pub processed_at: Option<DateTime<Utc>>,
    pub license_confirmed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ManualImportsResponse {
    pub imports: Vec<ManualImportSummary>,
    pub total: i64,
}

#[derive(Debug, Deserialize)]
pub struct ManualImportListQuery {
    pub source: Option<String>,
    pub status: Option<String>,
    pub q: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct SourceListQuery {
    pub category: Option<String>,
    pub auth_mode: Option<String>,
    pub acquisition_mode: Option<String>,
    pub key_free: Option<String>,
    pub license_status: Option<String>,
    pub enabled: Option<String>,
    pub stale: Option<String>,
    pub q: Option<String>,
    pub sort: Option<String>,
    pub order: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SourceUpdateRequest {
    pub enabled: bool,
}

/// A WGS84 point in the API wire shape.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GeoPoint {
    pub lat: f64,
    pub lon: f64,
}

/// One station row as returned by the list endpoint.
#[derive(Debug, Clone, Serialize)]
pub struct StationSummary {
    pub id: Uuid,
    pub station_name: Option<String>,
    pub callsign: Option<String>,
    pub station_kind: String,
    pub network_type: Option<String>,
    pub source_type: String,
    pub status: String,
    pub location: Option<GeoPoint>,
    pub location_name: Option<String>,
    pub location_precision: String,
    pub valid_to: Option<NaiveDate>,
    pub data_quality: String,
}

/// One frequency channel attached to a station.
#[derive(Debug, Clone, Serialize)]
pub struct ChannelSummary {
    pub channel_key: String,
    pub freq_tx_hz: i64,
    pub freq_rx_hz: Option<i64>,
    pub bandwidth_hz: Option<i32>,
    pub emission_code: Option<String>,
    pub modulation: String,
    pub is_digital: Option<bool>,
    pub erp_dbw: Option<f64>,
    pub erp_watts: Option<f64>,
    pub eirp_dbm: Option<f64>,
    pub antenna_height_agl: Option<f64>,
    pub azimuth_deg: Option<f64>,
    pub elevation_deg: Option<f64>,
    pub antenna_gain_db: Option<f64>,
    pub polarization: Option<String>,
    pub channel_role: String,
    pub status: String,
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
}

/// Provenance metadata for a station. Never includes `station_sources.raw`.
#[derive(Debug, Clone, Serialize)]
pub struct SourceSummary {
    pub source_type: String,
    pub source_record_id: Option<String>,
    pub source_dataset: Option<String>,
    pub source_file: Option<String>,
    pub source_url: Option<String>,
    pub source_license: Option<String>,
    pub retrieved_at: Option<DateTime<Utc>>,
}

/// A station plus its channels and provenance metadata.
#[derive(Debug, Clone, Serialize)]
pub struct StationDetail {
    pub id: Uuid,
    pub station_name: Option<String>,
    pub callsign: Option<String>,
    pub station_kind: String,
    pub network_type: Option<String>,
    pub source_type: String,
    pub status: String,
    pub location: Option<GeoPoint>,
    pub location_name: Option<String>,
    pub location_precision: String,
    pub valid_to: Option<NaiveDate>,
    pub data_quality: String,
    pub permit_number: Option<String>,
    pub permit_status: Option<String>,
    pub operator_name: Option<String>,
    pub teryt_code: Option<String>,
    pub coverage_radius_km: Option<f64>,
    pub point_b_location: Option<GeoPoint>,
    pub link_group_key: Option<String>,
    pub link_length_km: Option<f64>,
    pub link_bearing_deg: Option<f64>,
    pub first_seen_snapshot: Option<NaiveDate>,
    pub last_seen_snapshot: Option<NaiveDate>,
    pub channels: Vec<ChannelSummary>,
    pub sources: Vec<SourceSummary>,
}

/// The current-state UKE coverage snapshot.
///
/// Every aggregate counts active stations and active channels under an active
/// station. No `raw` column, external layer, or historical row is included.
#[derive(Debug, Clone, Serialize)]
pub struct CoverageResponse {
    pub generated_at: DateTime<Utc>,
    pub totals: CoverageTotals,
    pub by_source: Vec<SourceCoverage>,
    pub by_band: Vec<BandCoverage>,
    pub by_operator: Vec<OperatorCoverage>,
    pub by_region: Vec<RegionCoverage>,
    pub quality: QualityCoverage,
    pub freshness: Vec<SourceFreshness>,
}

/// Headline UKE current-state counts.
#[derive(Debug, Clone, Copy, Serialize, Default)]
pub struct CoverageTotals {
    pub stations: i64,
    pub geolocated: i64,
    pub channels: i64,
    pub operators: i64,
    /// Distinct active `stations.source_type` values (UKE-only, ungated).
    pub sources: i64,
}

/// Active station/channel counts per UKE source type.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct SourceCoverage {
    pub source: String,
    pub stations: i64,
    pub geolocated: i64,
    pub channels: i64,
}

/// Active station/channel counts per frequency band.
#[derive(Debug, Clone, Serialize)]
pub struct BandCoverage {
    pub band: String,
    pub stations: i64,
    pub channels: i64,
}

/// Active station/channel counts for one operator (top 20 by stations).
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct OperatorCoverage {
    pub operator: String,
    pub stations: i64,
    pub channels: i64,
}

/// Active station counts for one of the 16 voivodeships or the unassigned row.
#[derive(Debug, Clone, Serialize)]
pub struct RegionCoverage {
    /// `None` is the final “Nieprzypisane” row.
    pub teryt_code: Option<String>,
    pub name: String,
    pub stations: i64,
    pub geolocated: i64,
}

/// Current-data quality gaps plus the stale worker-source count.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct QualityCoverage {
    pub missing_location: i64,
    pub missing_operator: i64,
    pub unknown_quality: i64,
    pub stale_sources: i64,
}

/// Freshness of one enabled/approved source that has an actual worker attempt.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct SourceFreshness {
    pub source: String,
    pub data_freshness: String,
    pub last_success_at: Option<DateTime<Utc>>,
    pub stale: bool,
}

/// Query parameters accepted by the current-state coverage endpoint.
#[derive(Debug, Deserialize)]
pub struct CoverageQuery {
    pub band: Option<String>,
    pub region: Option<String>,
    pub operator: Option<String>,
    pub source: Option<String>,
    /// Boundary level for `/coverage/regions` (`1` default, `2` counties).
    pub level: Option<String>,
    /// Current-state endpoint: a present value is rejected with 400.
    pub as_of: Option<String>,
}

/// Query parameters accepted by the historical coverage trends endpoint.
#[derive(Debug, Deserialize)]
pub struct CoverageTrendsQuery {
    pub months: Option<String>,
    /// Current-state snapshot endpoint: a present value is rejected with 400.
    pub as_of: Option<String>,
}

/// One point in the historical coverage trend series.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct CoverageTrendPoint {
    /// Calendar month formatted as `YYYY-MM`.
    pub month: String,
    /// Latest station snapshot date selected inside that month.
    pub snapshot_date: NaiveDate,
    pub stations: i64,
    pub geolocated: i64,
    pub channels: i64,
}

/// Historical coverage counts per month for the latest requested months.
#[derive(Debug, Clone, Serialize)]
pub struct CoverageTrendsResponse {
    pub generated_at: DateTime<Utc>,
    pub points: Vec<CoverageTrendPoint>,
}

/// Voivodeship or county choropleth features over the same filtered coverage
/// set.
#[derive(Debug, Clone, Serialize)]
pub struct RegionChoroplethResponse {
    pub generated_at: DateTime<Utc>,
    /// Boundary level: `1` voivodeships, `2` counties (powiaty).
    pub level: i16,
    pub features: Vec<RegionChoroplethFeature>,
}

/// One level-1 voivodeship or level-2 county boundary with filtered coverage
/// counts.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct RegionChoroplethFeature {
    /// Two-digit voivodeship prefix (level 1) or four-digit county TERYT code
    /// (level 2, e.g. `1465`).
    pub teryt_code: String,
    pub name: String,
    pub stations: i64,
    pub geolocated: i64,
    pub channels: i64,
    /// Simplified GeoJSON Polygon/MultiPolygon geometry.
    pub geometry: serde_json::Value,
}

/// Read-only derived BTS analytics snapshot from `bts_sites` and
/// `bts_site_members`.
///
/// `gated` is true when `BTS_MATCH` is disabled or not licence-approved; the
/// snapshot then carries zero totals, empty lists, and no freshness. The
/// response never exposes raw source rows.
#[derive(Debug, Clone, Serialize)]
pub struct BtsAnalyticsResponse {
    pub generated_at: DateTime<Utc>,
    pub gated: bool,
    pub totals: BtsAnalyticsTotals,
    pub by_operator: Vec<BtsOperatorAnalytics>,
    pub by_match_state: Vec<BtsMatchStateAnalytics>,
    pub by_member_source: Vec<BtsMemberSourceAnalytics>,
    pub by_location_precision: Vec<BtsLocationPrecisionAnalytics>,
    pub freshness: Option<SourceFreshness>,
}

/// Derived BTS site and member headline counts.
#[derive(Debug, Clone, Copy, Default, Serialize, sqlx::FromRow)]
pub struct BtsAnalyticsTotals {
    pub sites: i64,
    pub matched: i64,
    pub uke_only: i64,
    pub opencellid_only: i64,
    pub ambiguous: i64,
    pub uke_permits: i64,
    pub opencellid_cells: i64,
}

/// Top-20 operators by derived site count; `operator_name` matches the UKE
/// label shown by `/api/v1/bts` and is `null` for cell-only/unknown labels.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct BtsOperatorAnalytics {
    pub operator_key: String,
    pub operator_name: Option<String>,
    pub sites: i64,
    pub matched: i64,
}

/// Derived sites grouped by stored `bts_sites.match_state`.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct BtsMatchStateAnalytics {
    pub match_state: String,
    pub sites: i64,
}

/// Derived members grouped by their source key (joined to `source_catalog`).
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct BtsMemberSourceAnalytics {
    pub source_key: String,
    pub members: i64,
}

/// Derived sites grouped by stored `bts_sites.location_precision`.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct BtsLocationPrecisionAnalytics {
    pub location_precision: String,
    pub sites: i64,
}

/// Query parameters accepted by the BTS analytics endpoint.
#[derive(Debug, Deserialize)]
pub struct BtsAnalyticsQuery {
    /// Current-state endpoint: a present value is rejected with 400.
    pub as_of: Option<String>,
}

/// One `station_history` row as returned by the history endpoint.
#[derive(Debug, Clone, Serialize)]
pub struct HistoryItem {
    pub id: i64,
    pub snapshot_date: NaiveDate,
    pub action: String,
    pub diff: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

/// One Phase B external site (e.g. a UKE hotspot) as returned by the list
/// endpoint. `tags` is the source-specific JSONB bag and stays opaque.
#[derive(Debug, Clone, Serialize)]
pub struct ExternalSite {
    pub id: Uuid,
    pub source: String,
    pub external_id: String,
    pub category: String,
    pub name: Option<String>,
    pub operator: Option<String>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub tags: serde_json::Value,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub confidence: String,
    pub fetched_at: DateTime<Utc>,
}

/// One telecom operator register entry. `services` and `networks` are nullable
/// JSONB arrays decoded as opaque JSON.
#[derive(Debug, Clone, Serialize)]
pub struct ExternalOperator {
    pub id: Uuid,
    pub source: String,
    pub external_id: String,
    pub name: String,
    pub nip: Option<String>,
    pub legal_form: Option<String>,
    pub region: Option<String>,
    pub status: Option<String>,
    pub services: Option<serde_json::Value>,
    pub networks: Option<serde_json::Value>,
    pub website: Option<String>,
    pub entry_date: Option<NaiveDate>,
    pub removal_date: Option<NaiveDate>,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub confidence: Option<String>,
    pub fetched_at: DateTime<Utc>,
}

/// One unlicensed-equipment register entry as returned by the list endpoint.
#[derive(Debug, Clone, Serialize)]
pub struct Equipment {
    pub id: Uuid,
    pub source: String,
    pub external_id: String,
    pub entity_name: String,
    pub entity_address: Option<String>,
    pub legal_form: Option<String>,
    pub status: Option<String>,
    pub decision_text: Option<String>,
    pub application_no: Option<String>,
    pub entry_date: Option<NaiveDate>,
    pub planned_use_start_date: Option<NaiveDate>,
    pub station_count: i32,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub confidence: String,
    pub fetched_at: DateTime<Utc>,
}

/// One equipment entry plus up to 500 station conditions.
#[derive(Debug, Clone, Serialize)]
pub struct EquipmentDetail {
    pub equipment: Equipment,
    pub stations: Vec<EquipmentStation>,
}

/// One `Warunki wykorzystania` station row.
#[derive(Debug, Clone, Serialize)]
pub struct EquipmentStation {
    pub id: i64,
    pub station_id: Option<String>,
    pub station_name: Option<String>,
    pub city: Option<String>,
    pub street: Option<String>,
    pub house_no: Option<String>,
    pub system_type: Option<String>,
    pub cell_type: Option<String>,
    pub erp: Option<f64>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub frequency_specs: serde_json::Value,
    pub equipment: serde_json::Value,
}

/// One SIIS 2020 broadband archive node. `snapshot_date` identifies the
/// archival snapshot and is never the current date.
#[derive(Debug, Clone, Serialize)]
pub struct BroadbandSite {
    pub id: i64,
    pub source: String,
    pub external_id: String,
    pub operator_id: Option<String>,
    pub operator_name: Option<String>,
    pub name: Option<String>,
    pub node_type: Option<String>,
    pub voivodeship: Option<String>,
    pub county: Option<String>,
    pub municipality: Option<String>,
    pub city: Option<String>,
    pub street: Option<String>,
    pub house_no: Option<String>,
    pub postal_code: Option<String>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub snapshot_date: NaiveDate,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub confidence: String,
}

/// One numbering-plan row. `number_raw` is returned verbatim; the API never
/// canonicalises it, so forms such as `12(5,7)` and `01` survive.
#[derive(Debug, Clone, Serialize)]
pub struct NumberingPlan {
    pub id: i64,
    pub source: String,
    pub external_id: String,
    pub category: String,
    pub number_raw: String,
    pub number_prefix: Option<String>,
    pub number_pattern: Option<String>,
    pub number_kind: Option<String>,
    pub provider_id: Option<String>,
    pub provider_name: Option<String>,
    pub zone_ab: Option<String>,
    pub zone_name: Option<String>,
    pub zone_symbol: Option<String>,
    pub numbering_area: Option<String>,
    pub number_type: Option<String>,
    pub service_code: Option<String>,
    pub service_description: Option<String>,
    pub service_entity: Option<String>,
    pub network: Option<String>,
    pub location: Option<String>,
    pub date_added: Option<NaiveDate>,
    pub date_deleted: Option<NaiveDate>,
    pub modified_at: Option<NaiveDate>,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub confidence: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Airport {
    pub id: Uuid,
    pub source: String,
    pub external_id: String,
    pub ident: Option<String>,
    pub icao: Option<String>,
    pub iata: Option<String>,
    pub name: String,
    pub airport_type: Option<String>,
    pub municipality: Option<String>,
    pub iso_region: Option<String>,
    pub country: Option<String>,
    pub scheduled_service: Option<bool>,
    pub elevation_m: Option<f64>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub confidence: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Runway {
    pub id: Uuid,
    pub external_id: String,
    pub airport_ident: Option<String>,
    pub length_m: Option<f64>,
    pub width_m: Option<f64>,
    pub surface: Option<String>,
    pub lighted: Option<bool>,
    pub closed: Option<bool>,
    pub le_ident: Option<String>,
    pub le_lat: Option<f64>,
    pub le_lon: Option<f64>,
    pub le_elevation_m: Option<f64>,
    pub le_heading: Option<f64>,
    pub he_ident: Option<String>,
    pub he_lat: Option<f64>,
    pub he_lon: Option<f64>,
    pub he_elevation_m: Option<f64>,
    pub he_heading: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AirportFrequency {
    pub id: Uuid,
    pub external_id: String,
    pub airport_ident: Option<String>,
    pub frequency_type: Option<String>,
    pub description: Option<String>,
    pub frequency_hz: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AirportDetail {
    pub airport: Airport,
    pub runways: Vec<Runway>,
    pub frequencies: Vec<AirportFrequency>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Navaid {
    pub id: Uuid,
    pub source: String,
    pub external_id: String,
    pub ident: Option<String>,
    pub name: Option<String>,
    pub navaid_type: Option<String>,
    pub frequency_hz: i64,
    pub elevation_m: Option<f64>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub iso_country: Option<String>,
    pub associated_airport: Option<String>,
    pub usage_type: Option<String>,
    pub power: Option<String>,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub confidence: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Airspace {
    pub id: Uuid,
    pub source: String,
    pub external_id: String,
    pub name: String,
    pub airspace_class: Option<String>,
    pub airspace_type: Option<String>,
    pub icao: Option<String>,
    pub country: Option<String>,
    pub lower_limit_m: Option<f64>,
    pub upper_limit_m: Option<f64>,
    pub lower_raw: serde_json::Value,
    pub upper_raw: serde_json::Value,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub confidence: String,
}

/// One satellite catalog row for the list/search endpoint.
#[derive(Debug, Clone, Serialize)]
pub struct SatelliteSummary {
    pub id: uuid::Uuid,
    pub norad_cat_id: i64,
    pub name: String,
    pub alt_names: Option<String>,
    pub status: String,
    pub categories: Vec<String>,
    pub tle_epoch: Option<DateTime<Utc>>,
    pub tle_age_hours: Option<f64>,
    pub active_transponder_count: i64,
    pub has_transponders: bool,
}

/// One transmitter, transceiver, or transponder attached to a satellite.
#[derive(Debug, Clone, Serialize)]
pub struct TransponderSummary {
    pub id: uuid::Uuid,
    pub description: String,
    pub transmitter_type: String,
    pub mode: Option<String>,
    pub mode_id: Option<i32>,
    pub uplink_low_hz: Option<i64>,
    pub uplink_high_hz: Option<i64>,
    pub downlink_low_hz: Option<i64>,
    pub downlink_high_hz: Option<i64>,
    pub baud: Option<f64>,
    pub invert: bool,
    pub status: String,
    pub service: Option<String>,
    pub frequency_violation: bool,
    pub unconfirmed: bool,
    pub license: String,
    pub attribution: String,
    pub citation: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
}

/// One satellite plus its durable metadata and current (non-withdrawn)
/// transponders. Positions are intentionally out of scope for C4.
#[derive(Debug, Clone, Serialize)]
pub struct SatelliteDetail {
    pub id: uuid::Uuid,
    pub norad_cat_id: i64,
    pub name: String,
    pub alt_names: Option<String>,
    pub status: String,
    pub categories: Vec<String>,
    pub launched: Option<NaiveDate>,
    pub decayed: Option<NaiveDate>,
    pub operator: Option<String>,
    pub countries: Option<String>,
    pub website: Option<String>,
    pub tle_epoch: Option<DateTime<Utc>>,
    pub tle_age_hours: Option<f64>,
    pub tle_license: Option<String>,
    pub tle_attribution: Option<String>,
    pub metadata_license: Option<String>,
    pub metadata_attribution: Option<String>,
    pub transponders: Vec<TransponderSummary>,
}

#[derive(Debug, Deserialize)]
pub struct SatelliteQuery {
    pub q: Option<String>,
    pub category: Option<String>,
    pub status: Option<String>,
    #[serde(alias = "norad")]
    pub norad_id: Option<i64>,
    pub freq_hz: Option<i64>,
    pub freq_min_hz: Option<i64>,
    pub freq_max_hz: Option<i64>,
    pub direction: Option<String>,
    pub mode: Option<String>,
    pub has_transponders: Option<bool>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

/// Query parameters for `GET /api/v1/satellites/{norad_id}/passes`.
///
/// Unknown parameters are rejected during deserialization; `as_of` is called
/// out explicitly so the route can return the standard error envelope.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SatellitePassesQuery {
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub hours: Option<i32>,
    pub min_elevation_deg: Option<f64>,
    pub limit: Option<u32>,
    pub as_of: Option<String>,
}

/// SGP4 pass predictions for one satellite and observer over a time window.
#[derive(Debug, Clone, Serialize)]
pub struct SatellitePassesResponse {
    pub norad_cat_id: i64,
    pub observer: GeoPoint,
    pub generated_at: DateTime<Utc>,
    pub hours: i32,
    pub min_elevation_deg: f64,
    pub passes: Vec<SatellitePass>,
}

#[derive(Debug, Deserialize)]
pub struct AirportQuery {
    pub q: Option<String>,
    pub icao: Option<String>,
    #[serde(rename = "type")]
    pub airport_type: Option<String>,
    pub bbox: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct NavaidQuery {
    pub q: Option<String>,
    pub ident: Option<String>,
    #[serde(rename = "type")]
    pub navaid_type: Option<String>,
    pub min_frequency_hz: Option<i64>,
    pub max_frequency_hz: Option<i64>,
    pub bbox: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct AirspaceQuery {
    pub q: Option<String>,
    pub class: Option<String>,
    #[serde(rename = "type")]
    pub airspace_type: Option<String>,
    pub bbox: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct ExternalSiteQuery {
    pub source: Option<String>,
    pub category: Option<String>,
    pub bbox: Option<String>,
    pub q: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct ExternalOperatorQuery {
    pub source: Option<String>,
    pub status: Option<String>,
    pub q: Option<String>,
    pub nip: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct EquipmentQuery {
    pub source: Option<String>,
    pub status: Option<String>,
    pub q: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct BroadbandSiteQuery {
    pub source: Option<String>,
    pub q: Option<String>,
    pub bbox: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct NumberingPlanQuery {
    pub category: Option<String>,
    pub provider: Option<String>,
    pub zone: Option<String>,
    pub q: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

/// A paginated list response.
#[derive(Debug, Clone, Serialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

/// One current RIPE Atlas probe.
///
/// `tags` are the public tag names (a slug is used when a tag has no name).
/// `geometry`/`bbox`/`lat`/`lon` are null for a probe the source published
/// without coordinates, and such a probe is never mapped. `precision` is the
/// stored `'obfuscated'` value; `external_url` points at the public Atlas page.
#[derive(Debug, Clone, Serialize)]
pub struct AtlasProbe {
    pub id: i64,
    pub status: Option<String>,
    pub status_id: Option<i16>,
    pub country_code: Option<String>,
    /// Convenience ASN: IPv4 when present, otherwise IPv6.
    pub asn: Option<i64>,
    pub asn_v4: Option<i64>,
    pub asn_v6: Option<i64>,
    pub is_anchor: Option<bool>,
    pub is_public: Option<bool>,
    pub tags: Vec<String>,
    pub prefix_v4: Option<String>,
    pub prefix_v6: Option<String>,
    pub first_connected: Option<DateTime<Utc>>,
    pub last_connected: Option<DateTime<Utc>>,
    pub total_uptime: Option<i64>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub precision: String,
    pub source: String,
    pub license: String,
    pub attribution: String,
    pub external_url: String,
    pub geometry: Option<Value>,
    pub bbox: Option<[f64; 4]>,
}

/// One infrastructure source and its current availability/freshness.
///
/// PeeringDB is listed as an approved/enabled `NETWORK_INFRA` catalog entry
/// with `consent_required=false` and `record_count=0` until its snapshots are
/// ingested. `data_available` is true only when the source is enabled,
/// approved, and has a current row. The internal consent reference is never
/// selected or serialized.
#[derive(Debug, Clone, Serialize)]
pub struct InfraSource {
    pub key: String,
    pub name: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub terms_url: Option<String>,
    pub enabled: bool,
    pub license_status: String,
    pub consent_required: bool,
    pub data_freshness: String,
    pub last_success_at: Option<DateTime<Utc>>,
    pub last_attempt_at: Option<DateTime<Utc>>,
    pub stale: bool,
    pub record_count: i64,
    pub data_available: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct InfraSourcesResponse {
    pub sources: Vec<InfraSource>,
}

#[derive(Debug, Deserialize)]
pub struct AtlasSourcesQuery {
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AtlasProbeQuery {
    pub status: Option<String>,
    pub country: Option<String>,
    pub bbox: Option<String>,
    pub q: Option<String>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

/// One current OpenCelliD cell observation.
///
/// OpenCelliD positions are community estimates, never exact tower
/// coordinates. `precision` is always `"estimated"`; `range_m` and `samples`
/// are the published upstream values, null when absent. A row the source
/// published without a usable Polish coordinate keeps `lat`/`lon`/`geometry`/
/// `bbox` null and is never mapped. `license`/`attribution` repeat the exact
/// CC BY-SA 4.0 provenance on every row; `raw` is never exposed.
#[derive(Debug, Clone, Serialize)]
pub struct CellSite {
    pub id: i64,
    pub source: String,
    pub external_id: String,
    pub radio: String,
    pub mcc: i16,
    pub mnc: Option<i16>,
    pub lac: Option<i64>,
    pub cid: Option<i64>,
    pub pci_psc: Option<i32>,
    pub range_m: Option<i32>,
    pub samples: Option<i32>,
    pub first_seen_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
    pub fetched_at: DateTime<Utc>,
    pub precision: String,
    pub license: String,
    pub attribution: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub geometry: Option<Value>,
    pub bbox: Option<[f64; 4]>,
}

#[derive(Debug, Deserialize)]
pub struct CellSiteQuery {
    pub bbox: Option<String>,
    pub radio: Option<String>,
    pub mcc: Option<i32>,
    pub mnc: Option<i32>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct CellSiteDetailQuery {
    pub as_of: Option<String>,
}

/// One per-source licence/attribution entry on a derived BTS site.
///
/// Derived sites combine UKE permits and OpenCelliD observations, so the
/// licence is never a property of `bts_sites` itself; it is listed here for
/// every source with a visible member.
#[derive(Debug, Clone, Serialize)]
pub struct BtsSourceLicense {
    pub source: String,
    pub license: String,
    pub attribution: String,
}

/// One canonical BTS site in the list endpoint.
///
/// `match_state`, `has_uke`, `has_opencellid`, `cell_count`, `confidence`, and
/// `licenses` are derived from the visible member set at read time, not copied
/// from the stored `bts_sites.match_state`. `network_types` is sorted and
/// deduplicated.
#[derive(Debug, Clone, Serialize)]
pub struct BtsSiteSummary {
    /// Stable `uke:<16 hex>` or `cell:<id>` identifier. A UKE group without a
    /// `site_ref` is keyed by its normalized operator name plus coordinates
    /// rounded to five decimals, so its key is stable only while those
    /// coordinates do not drift between snapshots.
    pub site_key: String,
    pub operator_key: String,
    pub operator_name: Option<String>,
    pub match_state: String,
    pub confidence: i16,
    pub network_types: Vec<String>,
    pub has_uke: bool,
    pub has_opencellid: bool,
    pub cell_count: i64,
    pub permit_count: i64,
    pub status: String,
    pub location: Option<GeoPoint>,
    pub location_precision: String,
    pub location_name: Option<String>,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub licenses: Vec<BtsSourceLicense>,
}

/// One canonical BTS site plus its visible raw UKE permits and OpenCelliD
/// observations. `cell_count` is the full visible count; `opencellid` is
/// capped at `MAX_BTS_DETAIL_CELLS`.
#[derive(Debug, Clone, Serialize)]
pub struct BtsSiteDetail {
    pub site: BtsSiteSummary,
    pub uke: Vec<BtsUkeMember>,
    pub opencellid: Vec<BtsCellMember>,
    pub cell_count: i64,
    pub cells_truncated: bool,
}

/// One visible UKE permit row attached to a canonical BTS site.
#[derive(Debug, Clone, Serialize)]
pub struct BtsUkeMember {
    pub network_site_id: Uuid,
    pub permit_number: Option<String>,
    pub site_ref: Option<String>,
    pub operator_name: Option<String>,
    pub network_type: String,
    pub band_min_hz: Option<i64>,
    pub band_max_hz: Option<i64>,
    pub center_hz: Option<i64>,
    pub status: String,
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
    pub location: Option<GeoPoint>,
    pub location_name: Option<String>,
    pub teryt_code: Option<String>,
    pub source_type: String,
    pub source_dataset: Option<String>,
    pub source_url: Option<String>,
    pub source_license: Option<String>,
    pub retrieved_at: Option<DateTime<Utc>>,
}

/// One visible OpenCelliD observation attached to a canonical BTS site.
///
/// `precision` is always `estimated`; `license`/`attribution` repeat the exact
/// CC BY-SA 4.0 provenance. `raw` is never exposed.
#[derive(Debug, Clone, Serialize)]
pub struct BtsCellMember {
    pub cell_site_id: i64,
    pub external_id: String,
    pub radio: String,
    pub mcc: i16,
    pub mnc: Option<i16>,
    pub lac: Option<i64>,
    pub cid: Option<i64>,
    pub pci_psc: Option<i32>,
    pub range_m: Option<i32>,
    pub samples: Option<i32>,
    pub first_seen_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
    pub fetched_at: DateTime<Utc>,
    pub precision: String,
    pub location: Option<GeoPoint>,
    pub license: String,
    pub attribution: String,
}

/// The BTS list page plus the matcher-run signal.
///
/// `refreshed_at` is null until the matcher has written a derived snapshot;
/// `source_enabled` is false when `BTS_MATCH` is absent, disabled, or not
/// licence-approved.
#[derive(Debug, Clone, Serialize)]
pub struct BtsListResponse {
    pub items: Vec<BtsSiteSummary>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
    pub refreshed_at: Option<DateTime<Utc>>,
    pub source_enabled: bool,
}

#[derive(Debug, Deserialize)]
pub struct BtsQuery {
    pub bbox: Option<String>,
    pub source: Option<String>,
    pub q: Option<String>,
    pub operator: Option<String>,
    pub network_type: Option<String>,
    pub status: Option<String>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct BtsDetailQuery {
    pub as_of: Option<String>,
}

/// One admin-curated MNC -> operator override used by the BTS matcher.
///
/// The matcher prefers an active row over its built-in Polish MNC map. Unknown
/// and null MNCs never auto-match, and `unknown` is not a valid stored key.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct BtsOperatorAlias {
    pub mcc: i16,
    pub mnc: i16,
    pub operator_key: String,
    pub operator_name: Option<String>,
    pub source_key: String,
    pub is_active: bool,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct BtsOperatorAliasesResponse {
    pub aliases: Vec<BtsOperatorAlias>,
}

/// Create-or-upsert an operator alias. `mcc` defaults to 260; `is_active`
/// defaults to true. `operator_key` must be one of the four verified keys.
#[derive(Debug, Deserialize)]
pub struct BtsOperatorAliasCreateRequest {
    pub mcc: Option<i16>,
    pub mnc: i16,
    pub operator_key: String,
    pub operator_name: Option<String>,
    pub is_active: Option<bool>,
}

/// A partial operator-alias update.
///
/// `operator_name` uses a double option so a JSON `null` clears the name while
/// an omitted key leaves it unchanged.
#[derive(Debug, Deserialize)]
pub struct BtsOperatorAliasUpdateRequest {
    pub operator_key: Option<String>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub operator_name: Option<Option<String>>,
    pub is_active: Option<bool>,
}

/// One admin-created match override for an AMBIGUOUS cell, applied by the
/// matcher on its next run. `MATCH` pins the cell to `target_site_key`;
/// `LEAVE_CELL_ONLY` removes it from UKE matching. Revoking is a soft delete:
/// the row keeps its audit trail and only `revoked_at`/`revoked_by` change.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct BtsMatchOverride {
    pub id: i64,
    pub cell_site_id: i64,
    pub action: String,
    pub target_site_key: Option<String>,
    pub reason: String,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub revoked_by: Option<Uuid>,
}

#[derive(Debug, Serialize)]
pub struct BtsMatchOverridesResponse {
    pub overrides: Vec<BtsMatchOverride>,
}

/// Create a match override. `action` is `MATCH` (with `target_site_key`) or
/// `LEAVE_CELL_ONLY` (without one); `reason` is required and short.
#[derive(Debug, Deserialize)]
pub struct BtsMatchOverrideCreateRequest {
    pub cell_site_id: i64,
    pub action: String,
    pub target_site_key: Option<String>,
    pub reason: String,
}

/// One candidate UKE site for an ambiguous cell: inside the matcher radius,
/// sharing the cell's operator and a compatible technology. `distance_m` is
/// the rounded haversine distance from the cell estimate to the site point.
#[derive(Debug, Clone, Serialize)]
pub struct BtsAmbiguousCandidate {
    pub site_key: String,
    pub operator_key: String,
    pub distance_m: i64,
    pub network_types: Vec<String>,
    pub permit_number: Option<String>,
    pub site_ref: Option<String>,
}

/// One AMBIGUOUS OpenCelliD cell waiting for a review decision, with its
/// candidate UKE sites and its active override, if any. Only gated-visible,
/// active cells are listed; raw OpenCelliD fields are never exposed.
#[derive(Debug, Clone, Serialize)]
pub struct BtsAmbiguousCell {
    pub cell_site_id: i64,
    pub mcc: i16,
    pub mnc: Option<i16>,
    pub lac: Option<i64>,
    pub cid: Option<i64>,
    pub radio: String,
    pub range_m: Option<i32>,
    pub samples: Option<i32>,
    pub location: Option<GeoPoint>,
    pub active_override: Option<BtsMatchOverride>,
    pub candidates: Vec<BtsAmbiguousCandidate>,
}

#[derive(Debug, Serialize)]
pub struct BtsAmbiguousResponse {
    pub cells: Vec<BtsAmbiguousCell>,
}

/// One gating source row behind the admin overview (`BTS_MATCH` in `source`,
/// `OPENCELLID` in `opencellid_source`). `enabled` is the raw catalog flag and
/// `license_status` the raw licence state (`null` only when the catalog row is
/// absent); the gated-visible state is `enabled && license_status ==
/// "approved"`, mirroring `db::bts::bts_source_enabled`.
#[derive(Debug, Clone, Serialize)]
pub struct BtsOverviewSource {
    pub key: String,
    pub enabled: bool,
    pub license_status: Option<String>,
}

/// The `bts-matcher` worker behind the admin overview: catalog enablement
/// joined with its latest heartbeat, mirroring `WorkerStatus` semantics.
/// `status` is `UNKNOWN` and `has_run` is false until the first heartbeat.
#[derive(Debug, Clone, Serialize)]
pub struct BtsOverviewWorker {
    pub worker: String,
    pub status: String,
    pub enabled: bool,
    pub has_run: bool,
    pub last_started_at: Option<DateTime<Utc>>,
    pub last_finished_at: Option<DateTime<Utc>>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

/// Derived BTS counts with the same semantics as `DataStatusCounts`: every
/// current `bts_sites` row is canonical, matched/ambiguous split by
/// `match_state`, and OpenCelliD cells are the active physical rows counted
/// regardless of the source gate.
#[derive(Debug, Clone, Serialize)]
pub struct BtsOverviewCounts {
    pub bts_canonical_sites: i64,
    pub bts_matched_sites: i64,
    pub bts_ambiguous_sites: i64,
    pub opencellid_cells: i64,
}

/// Read-only admin BTS overview (D19): both gating sources, worker/run state,
/// derived counts, and active admin decisions. `source` is `BTS_MATCH`;
/// `opencellid_source` exposes the `OPENCELLID` gate the ambiguous queue also
/// depends on. `last_matcher_success_at` / `last_matcher_failure_at` come from
/// the `worker_runs` history (newest finished `OK` / `FAILED` run), falling
/// back to the heartbeat/freshness timestamps when no run row exists. No raw
/// source fields are exposed.
#[derive(Debug, Clone, Serialize)]
pub struct BtsOverviewResponse {
    pub source: BtsOverviewSource,
    pub opencellid_source: BtsOverviewSource,
    pub worker: BtsOverviewWorker,
    pub counts: BtsOverviewCounts,
    pub active_overrides: i64,
    pub active_operator_aliases: i64,
    pub last_matcher_success_at: Option<DateTime<Utc>>,
    pub last_matcher_failure_at: Option<DateTime<Utc>>,
}

/// Derived BTS totals for the D15 quality snapshot: every current
/// `bts_sites` row is canonical, matched/ambiguous/single-source split by
/// `match_state`, and OpenCelliD cells are the active physical rows counted
/// regardless of the source gate.
#[derive(Debug, Clone, Serialize)]
pub struct BtsQualityTotals {
    pub canonical_sites: i64,
    pub matched_sites: i64,
    pub ambiguous_sites: i64,
    pub uke_only_sites: i64,
    pub opencellid_only_sites: i64,
    pub opencellid_cells_active: i64,
}

/// D15 ratios over `canonical_sites`. `unmatched_pct` is
/// `(uke_only + opencellid_only) / canonical`; the two component ratios overlap
/// with it and are not additional disjoint categories. Every ratio is rounded
/// to one decimal independently, so the headline three can sum to 99.9 or
/// 100.1.
#[derive(Debug, Clone, Serialize)]
pub struct BtsQualityRatios {
    pub matched_pct: f64,
    pub ambiguous_pct: f64,
    pub unmatched_pct: f64,
    pub uke_only_pct: f64,
    pub opencellid_only_pct: f64,
}

/// Confidence buckets over `match_state = 'MATCHED'` sites: fixed integer
/// boundaries, and the five counts sum to `matched_sites`.
#[derive(Debug, Clone, Default, Serialize, sqlx::FromRow)]
pub struct BtsQualityConfidence {
    pub under_20: i64,
    pub from_20_to_39: i64,
    pub from_40_to_59: i64,
    pub from_60_to_79: i64,
    pub from_80_to_100: i64,
}

/// Distance between the nearest UKE member point and the nearest OpenCelliD
/// member point of each matched site. A site missing either side is `unknown`;
/// the five counts sum to `matched_sites`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct BtsQualityLocationDelta {
    pub under_100_m: i64,
    pub from_100_to_499_m: i64,
    pub from_500_to_999_m: i64,
    pub at_least_1000_m: i64,
    pub unknown: i64,
}

/// Derived-layer freshness. `bts_refreshed_at` is `MAX(bts_sites.refreshed_at)`
/// and `bts_stale` compares it with the `BTS_MATCH` freshness window.
/// `opencellid_stale` is the ingest flag from `source_freshness.last_success_at`;
/// `opencellid_stale_cells` is the distinct stale-observation count over active
/// OpenCelliD rows.
#[derive(Debug, Clone, Serialize)]
pub struct BtsQualityFreshness {
    pub bts_refreshed_at: Option<DateTime<Utc>>,
    pub bts_stale: bool,
    pub bts_stale_after_secs: i64,
    pub opencellid_last_success_at: Option<DateTime<Utc>>,
    pub opencellid_stale: bool,
    pub opencellid_stale_cells: i64,
}

/// One `bts-matcher` run in the quality snapshot. `error` is bounded to 500
/// characters by SQL; `duration_ms` exists only for finished runs.
#[derive(Debug, Clone, Serialize)]
pub struct BtsQualityRun {
    pub status: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub duration_ms: Option<i64>,
    pub items_seen: i64,
    pub items_changed: i64,
    pub error: Option<String>,
}

/// Read-only D15 BTS quality snapshot (current derived layer only): totals,
/// ratios, confidence and location-delta buckets, freshness, and the newest
/// `bts-matcher` runs. `source` is `BTS_MATCH`; gating it does not empty the
/// snapshot, it only reports the raw catalog state. No raw source fields are
/// exposed.
#[derive(Debug, Clone, Serialize)]
pub struct BtsQualityResponse {
    pub generated_at: DateTime<Utc>,
    pub source: BtsOverviewSource,
    pub opencellid_source: BtsOverviewSource,
    pub totals: BtsQualityTotals,
    pub ratios: BtsQualityRatios,
    pub confidence: BtsQualityConfidence,
    pub location_delta: BtsQualityLocationDelta,
    pub freshness: BtsQualityFreshness,
    pub recent_runs: Vec<BtsQualityRun>,
}

/// How well a scanned channel reaches the receiver.
///
/// This mirrors `rf_engine::propagation::Audibility` on the wire without
/// adding serialization concerns to the pure RF crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Audibility {
    Audible,
    Marginal,
    OutOfRange,
}

impl From<rf_engine::propagation::Audibility> for Audibility {
    fn from(value: rf_engine::propagation::Audibility) -> Self {
        match value {
            rf_engine::propagation::Audibility::Audible => Self::Audible,
            rf_engine::propagation::Audibility::Marginal => Self::Marginal,
            rf_engine::propagation::Audibility::OutOfRange => Self::OutOfRange,
        }
    }
}

/// Query parameters for the channel scanner.
#[derive(Debug, Deserialize)]
pub struct ScanQuery {
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub radius_km: Option<f64>,
    pub freq_min_hz: Option<i64>,
    pub freq_max_hz: Option<i64>,
    pub modulation: Option<String>,
    pub status: Option<String>,
    pub source_type: Option<String>,
    pub as_of: Option<String>,
    pub sensitivity_dbm: Option<f64>,
    pub gain_dbi: Option<f64>,
    pub loss_db: Option<f64>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

/// One channel that can reach the scan receiver, with its link budget.
#[derive(Debug, Clone, Serialize)]
pub struct ScanItem {
    pub station: StationSummary,
    pub channel: ChannelSummary,
    pub distance_km: f64,
    pub bearing_deg: f64,
    pub eirp_dbm: f64,
    pub path_loss_db: f64,
    pub received_power_dbm: f64,
    pub audibility: Audibility,
}

/// Query parameters for the station-to-point line-of-sight endpoint.
#[derive(Debug, Deserialize)]
pub struct LosQuery {
    pub station_id: Option<String>,
    pub channel_id: Option<String>,
    pub channel_key: Option<String>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub target_height_m: Option<f64>,
    pub sensitivity_dbm: Option<f64>,
    pub gain_dbi: Option<f64>,
    pub loss_db: Option<f64>,
    pub as_of: Option<String>,
}

/// One station-to-point line-of-sight result.
#[derive(Debug, Clone, Serialize)]
pub struct LosResponse {
    pub station_id: Uuid,
    pub channel_id: Option<i64>,
    pub distance_km: f64,
    pub bearing_deg: f64,
    pub eirp_dbm: f64,
    pub path_loss_db: f64,
    pub received_power_dbm: f64,
    pub audibility: Audibility,
    pub curvature_drop_m: f64,
    pub fresnel_radius_m: f64,
    pub los_clear: bool,
}

#[derive(Debug, Deserialize)]
pub struct StationListQuery {
    pub bbox: Option<String>,
    pub q: Option<String>,
    pub kind: Option<String>,
    pub status: Option<String>,
    pub source_type: Option<String>,
    pub sort: Option<String>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct StationDetailQuery {
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct StationExportQuery {
    pub format: Option<String>,
    pub bbox: Option<String>,
    pub source_type: Option<String>,
    pub status: Option<String>,
    pub kind: Option<String>,
    pub q: Option<String>,
    pub freq_min_hz: Option<i64>,
    pub freq_max_hz: Option<i64>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct RepeaterExportQuery {
    pub format: Option<String>,
    pub bbox: Option<String>,
    pub q: Option<String>,
    pub source_type: Option<String>,
    pub status: Option<String>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct StationHistoryQuery {
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

/// One UKE station and its current cross-referenced external points.
#[derive(Debug, Clone, Serialize)]
pub struct NearbyResponse {
    pub station_id: Uuid,
    pub radius_m: i64,
    /// `None` when the station itself has no usable coordinate; `groups` is
    /// then empty rather than an error.
    pub station_location: Option<GeoPoint>,
    pub groups: Vec<NearbyGroup>,
}

/// One external source group inside the radius.
///
/// `count` is the pre-cap group total; `truncated` is true when the global item
/// cap removed rows. Zero-count groups are omitted.
#[derive(Debug, Clone, Serialize)]
pub struct NearbyGroup {
    pub kind: String,
    pub source: String,
    pub license: String,
    pub attribution: String,
    pub count: i64,
    pub truncated: bool,
    pub items: Vec<NearbyItem>,
}

/// One stable external feature near a UKE station.
///
/// `id` is the source's `external_id`. `raw`, `tags`, `location_text`, contact
/// fields, and IPs are never selected. OpenCelliD rows carry
/// `precision = "estimated"` plus the published `range_m`/`samples`.
#[derive(Debug, Clone, Serialize)]
pub struct NearbyItem {
    pub id: String,
    pub name: Option<String>,
    pub distance_m: f64,
    pub source_url: Option<String>,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub precision: Option<String>,
    pub range_m: Option<i32>,
    pub samples: Option<i32>,
}

/// Radius and total item-cap parameters for a nearby request.
#[derive(Debug, Deserialize)]
pub struct NearbyQuery {
    pub radius_m: Option<u32>,
    pub limit: Option<u32>,
    /// Current-only endpoint: any value is rejected by the route.
    pub as_of: Option<String>,
}

/// One live repeater row as returned by the list endpoint.
#[derive(Debug, Clone, Serialize)]
pub struct LiveRepeaterSummary {
    pub id: Uuid,
    pub source_type: String,
    pub source_id: String,
    pub callsign: Option<String>,
    pub name: Option<String>,
    pub repeater_kind: String,
    pub location: Option<GeoPoint>,
    pub location_name: Option<String>,
    pub freq_tx_hz: Option<i64>,
    pub freq_rx_hz: Option<i64>,
    pub color_code: Option<i32>,
    pub ctcss_tenths_hz: Option<i32>,
    pub mode: Option<String>,
    pub status: String,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
}

/// A live repeater plus its descriptive fields.
#[derive(Debug, Clone, Serialize)]
pub struct LiveRepeaterDetail {
    pub id: Uuid,
    pub source_type: String,
    pub source_id: String,
    pub callsign: Option<String>,
    pub name: Option<String>,
    pub repeater_kind: String,
    pub location: Option<GeoPoint>,
    pub location_name: Option<String>,
    pub freq_tx_hz: Option<i64>,
    pub freq_rx_hz: Option<i64>,
    pub color_code: Option<i32>,
    pub ctcss_tenths_hz: Option<i32>,
    pub mode: Option<String>,
    pub status: String,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
    pub description: Option<String>,
    pub website: Option<String>,
    pub first_seen_at: DateTime<Utc>,
    pub last_changed_at: Option<DateTime<Utc>>,
}

/// One live radiosonde row as returned by the list endpoint.
#[derive(Debug, Clone, Serialize)]
pub struct LiveSondeSummary {
    pub serial: String,
    pub sonde_type: Option<String>,
    pub manufacturer: Option<String>,
    pub frequency_hz: Option<i64>,
    pub status: String,
    pub latest_position: Option<GeoPoint>,
    pub latest_alt_m: Option<f64>,
    pub latest_vel_v_mps: Option<f64>,
    pub latest_vel_h_mps: Option<f64>,
    pub latest_heading_deg: Option<f64>,
    pub last_seen_at: Option<DateTime<Utc>>,
}

/// A live radiosonde plus its recent track.
#[derive(Debug, Clone, Serialize)]
pub struct LiveSondeDetail {
    pub serial: String,
    pub sonde_type: Option<String>,
    pub manufacturer: Option<String>,
    pub frequency_hz: Option<i64>,
    pub status: String,
    pub latest_position: Option<GeoPoint>,
    pub latest_alt_m: Option<f64>,
    pub latest_vel_v_mps: Option<f64>,
    pub latest_vel_h_mps: Option<f64>,
    pub latest_heading_deg: Option<f64>,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub positions: Vec<SondePosition>,
}

/// One `sonde_positions` track point.
#[derive(Debug, Clone, Serialize)]
pub struct SondePosition {
    pub observed_at: DateTime<Utc>,
    pub location: Option<GeoPoint>,
    pub alt_m: Option<f64>,
    pub vel_v_mps: Option<f64>,
    pub vel_h_mps: Option<f64>,
    pub heading_deg: Option<f64>,
    pub temperature_c: Option<f64>,
    pub humidity_pct: Option<f64>,
    pub pressure_hpa: Option<f64>,
    pub snr_db: Option<f64>,
}

/// APRS symbol table identifier and code.
#[derive(Debug, Clone, Serialize)]
pub struct AprsSymbol {
    pub table: String,
    pub code: String,
}

/// One current APRS station as returned by the list endpoint.
#[derive(Debug, Clone, Serialize)]
pub struct LiveAprsSummary {
    pub callsign: String,
    pub base_callsign: String,
    pub ssid: Option<String>,
    pub packet_type: String,
    pub position: Option<GeoPoint>,
    pub altitude_m: Option<f64>,
    pub speed_kmh: Option<f64>,
    pub course_deg: Option<f64>,
    pub symbol: Option<AprsSymbol>,
    pub comment: Option<String>,
    pub weather: Option<Value>,
    pub telemetry: Option<Value>,
    pub last_seen_at: DateTime<Utc>,
    pub confidence: String,
    pub attribution: String,
}

/// One current APRS station plus its first-seen/provenance fields.
#[derive(Debug, Clone, Serialize)]
pub struct LiveAprsDetail {
    pub callsign: String,
    pub base_callsign: String,
    pub ssid: Option<String>,
    pub packet_type: String,
    pub position: Option<GeoPoint>,
    pub altitude_m: Option<f64>,
    pub speed_kmh: Option<f64>,
    pub course_deg: Option<f64>,
    pub symbol: Option<AprsSymbol>,
    pub comment: Option<String>,
    pub weather: Option<Value>,
    pub telemetry: Option<Value>,
    pub observed_at: Option<DateTime<Utc>>,
    pub last_seen_at: DateTime<Utc>,
    pub first_seen_at: DateTime<Utc>,
    pub packet_count: i32,
    pub license: String,
    pub attribution: String,
    pub confidence: String,
}

/// One curated WebSDR receiver as returned by the list endpoint.
#[derive(Debug, Clone, Serialize)]
pub struct WebSdrSummary {
    pub id: Uuid,
    pub name: String,
    pub url: String,
    pub location: Option<GeoPoint>,
    pub location_name: Option<String>,
    pub bands: Option<String>,
    pub bands_hz: Option<Value>,
    pub sdr_type: String,
    pub status: String,
    pub users: Option<i32>,
    pub users_max: Option<i32>,
    pub ext_api: Option<i16>,
    pub last_checked_at: Option<DateTime<Utc>>,
    pub last_online_at: Option<DateTime<Utc>>,
    pub attribution: Option<String>,
    /// Derived: the last health check is older than two intervals.
    pub stale: bool,
}

/// One receiver in the admin list, including inactive receivers.
///
/// `source`, `created_by`, and timestamps stay internal; the admin UI only
/// needs the curated fields and the health/activity state.
#[derive(Debug, Clone, Serialize)]
pub struct AdminWebSdrSummary {
    pub id: Uuid,
    pub name: String,
    pub url: String,
    pub location: Option<GeoPoint>,
    pub location_name: Option<String>,
    pub bands: Option<String>,
    pub bands_hz: Option<Value>,
    pub sdr_type: String,
    pub status: String,
    pub users: Option<i32>,
    pub users_max: Option<i32>,
    pub ext_api: Option<i16>,
    pub source: String,
    pub attribution: Option<String>,
    pub last_imported_at: Option<DateTime<Utc>>,
    pub health_fail_count: i32,
    pub last_error: Option<String>,
    pub notes: Option<String>,
    pub is_active: bool,
    pub last_checked_at: Option<DateTime<Utc>>,
    pub last_online_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize)]
pub struct WebSdrsResponse {
    pub receivers: Vec<AdminWebSdrSummary>,
}

#[derive(Debug, Deserialize)]
pub struct WebSdrCreateRequest {
    pub name: String,
    pub url: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub location_name: Option<String>,
    pub bands: Option<String>,
    pub notes: Option<String>,
}

/// A partial receiver update.
///
/// Nullable fields use a double option so a JSON `null` can clear a value while
/// an omitted key leaves it unchanged.
#[derive(Debug, Deserialize)]
pub struct WebSdrUpdateRequest {
    pub name: Option<String>,
    pub url: Option<String>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub lat: Option<Option<f64>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub lon: Option<Option<f64>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub location_name: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub bands: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub notes: Option<Option<String>>,
    pub is_active: Option<bool>,
}

fn deserialize_some<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// Counts and freshness timestamps for the live feeds.
#[derive(Debug, Clone, Serialize)]
pub struct LiveSummary {
    pub repeaters: i64,
    pub sondes: i64,
    pub web_sdrs: i64,
    pub mesh_nodes: MeshNodesSummary,
    pub last_repeater_update: Option<DateTime<Utc>>,
    pub last_sonde_update: Option<DateTime<Utc>>,
    pub last_web_sdr_check: Option<DateTime<Utc>>,
}

/// Visible mesh-node counts by source.
#[derive(Debug, Clone, Copy, Serialize, Default)]
pub struct MeshNodesSummary {
    pub total: i64,
    pub meshtastic: i64,
    pub meshcore: i64,
}

/// One current Meshtastic or MeshCore node in the live list.
///
/// `lat`/`lon` are flat for the public contract; `raw` is never selected.
#[derive(Debug, Clone, Serialize)]
pub struct MeshNodeSummary {
    pub id: i64,
    pub source: String,
    pub node_id: String,
    pub node_id_native: Option<String>,
    pub long_name: Option<String>,
    pub short_name: Option<String>,
    pub role: Option<String>,
    pub hardware: Option<String>,
    pub firmware: Option<String>,
    pub region: Option<String>,
    pub modem_preset: Option<String>,
    pub radio_params: Option<Value>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub altitude_m: Option<i32>,
    pub precision_bits: Option<i16>,
    pub battery_pct: Option<i16>,
    pub voltage_v: Option<f64>,
    pub snr: Option<f32>,
    pub rssi: Option<i16>,
    pub hops: Option<i16>,
    pub last_seen_at: DateTime<Utc>,
    pub first_seen_at: DateTime<Utc>,
    pub confidence: f32,
    pub license: String,
    pub attribution: String,
}

/// A mesh node plus source-position provenance for the detail endpoint.
#[derive(Debug, Clone, Serialize)]
pub struct MeshNodeDetail {
    pub id: i64,
    pub source: String,
    pub node_id: String,
    pub node_id_native: Option<String>,
    pub long_name: Option<String>,
    pub short_name: Option<String>,
    pub role: Option<String>,
    pub hardware: Option<String>,
    pub firmware: Option<String>,
    pub region: Option<String>,
    pub modem_preset: Option<String>,
    pub radio_params: Option<Value>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub altitude_m: Option<i32>,
    pub precision_bits: Option<i16>,
    pub battery_pct: Option<i16>,
    pub voltage_v: Option<f64>,
    pub snr: Option<f32>,
    pub rssi: Option<i16>,
    pub hops: Option<i16>,
    pub last_seen_at: DateTime<Utc>,
    pub last_position_at: Option<DateTime<Utc>>,
    pub source_updated_at: Option<DateTime<Utc>>,
    pub first_seen_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub confidence: f32,
    pub license: String,
    pub attribution: String,
}

/// One local authoritative mesh opt-out. The requester hash, evidence URL, and
/// internal notes are admin-only.
#[derive(Debug, Clone, Serialize)]
pub struct MeshOptoutSummary {
    pub id: i64,
    pub source: String,
    pub node_id: String,
    pub reason: Option<String>,
    pub requested_at: DateTime<Utc>,
    pub status: String,
    pub revoked_at: Option<DateTime<Utc>>,
    pub revoked_by: Option<Uuid>,
    pub revoked_by_username: Option<String>,
    pub evidence_url: Option<String>,
    pub notes: Option<String>,
    pub created_by: Option<Uuid>,
    pub created_by_username: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MeshOptoutsResponse {
    pub optouts: Vec<MeshOptoutSummary>,
}

#[derive(Debug, Deserialize)]
pub struct MeshOptoutQuery {
    pub source: Option<String>,
    pub status: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct MeshOptoutCreateRequest {
    pub source: String,
    pub node_id: String,
    pub reason: Option<String>,
    pub evidence_url: Option<String>,
    pub notes: Option<String>,
    /// Optional SHA-256 of the requester's contact. Never store the contact.
    pub requested_by_hash: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct MeshNodeQuery {
    pub source: Option<String>,
    pub role: Option<String>,
    /// Alias for `role`, accepted for older clients.
    pub status: Option<String>,
    pub q: Option<String>,
    pub bbox: Option<String>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct MeshNodeDetailQuery {
    pub as_of: Option<String>,
}

/// One visible Packet Broker LoRaWAN gateway.
///
/// `raw`, contacts, and owner identity are never selected. `source_updated_at`
/// is the source's registry update time, not a last-seen time.
#[derive(Debug, Clone, Serialize)]
pub struct LorawanGateway {
    pub id: i64,
    pub source: String,
    pub external_id: String,
    pub net_id: String,
    pub tenant_id: String,
    pub gateway_id: String,
    pub eui: Option<String>,
    pub cluster_id: Option<String>,
    pub lat: f64,
    pub lon: f64,
    pub altitude_m: Option<f64>,
    pub altitude_known: bool,
    pub accuracy_m: Option<f64>,
    pub online: Option<bool>,
    pub antenna_placement: Option<String>,
    pub antenna_count: Option<i16>,
    pub fine_timestamps: Option<bool>,
    pub frequency_plan: Option<String>,
    pub frequency_plan_source: String,
    pub source_updated_at: DateTime<Utc>,
    pub first_seen_at: DateTime<Utc>,
    pub last_synced_at: DateTime<Utc>,
    pub license: Option<String>,
    pub attribution: String,
    pub confidence: String,
}

/// One list row: the representative registration plus its physical-gateway
/// group metadata. Registrations sharing an EUI are one group; rows without an
/// EUI group by their own `external_id`.
#[derive(Debug, Clone, Serialize)]
pub struct LorawanGatewayGroup {
    #[serde(flatten)]
    pub gateway: LorawanGateway,
    pub registration_count: i64,
    pub registration_ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct LorawanGatewayQuery {
    pub q: Option<String>,
    pub bbox: Option<String>,
    pub online: Option<bool>,
    pub tenant: Option<String>,
    pub placement: Option<String>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct LorawanGatewayDetailQuery {
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LiveRepeaterQuery {
    pub bbox: Option<String>,
    pub q: Option<String>,
    pub source_type: Option<String>,
    pub status: Option<String>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct LiveSondeQuery {
    pub bbox: Option<String>,
    pub q: Option<String>,
    pub status: Option<String>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct WebSdrQuery {
    pub bbox: Option<String>,
    pub status: Option<String>,
    pub sdr_type: Option<String>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct LiveDetailQuery {
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LiveSondeDetailQuery {
    pub as_of: Option<String>,
    /// Clamped to 1–6 hours; negative values clamp to one hour.
    pub hours: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct LiveAprsQuery {
    pub bbox: Option<String>,
    pub q: Option<String>,
    pub packet_type: Option<String>,
    /// Clamped to 1–48 hours, default 24.
    pub since: Option<i64>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct LiveAprsDetailQuery {
    pub as_of: Option<String>,
}

/// Management status for the rotating Atom alert feed token.
///
/// This response never contains the raw token or its hash.
#[derive(Debug, Clone, Serialize)]
pub struct WatchdogFeedTokenStatus {
    pub enabled: bool,
    pub created_at: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
}

/// The one-time response from creating or rotating the Atom feed token.
///
/// `token` is the raw bearer secret and is returned only here. Debug output
/// redacts it so accidental logging cannot leak the secret.
#[derive(Clone, Serialize)]
pub struct WatchdogFeedTokenCreated {
    pub token: String,
    pub feed_path: String,
    pub created_at: DateTime<Utc>,
}

impl std::fmt::Debug for WatchdogFeedTokenCreated {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WatchdogFeedTokenCreated")
            .field("token", &"<redacted>")
            .field("feed_path", &"/api/v1/feeds/watchdogs/<redacted>.atom")
            .field("created_at", &self.created_at)
            .finish()
    }
}

/// One watchdog as returned by the API.
///
/// `target_endpoint` is sensitive: it is populated only when the caller owns
/// the watchdog. Other admins receive `None` and `target_masked: true`.
#[derive(Clone, Serialize)]
pub struct WatchdogSummary {
    pub id: Uuid,
    pub name: String,
    pub channel_type: String,
    pub target_endpoint: Option<String>,
    pub target_masked: bool,
    pub center: Option<GeoPoint>,
    pub radius_meters: Option<i32>,
    pub teryt_code: Option<String>,
    pub station_id: Option<Uuid>,
    pub station_name: Option<String>,
    pub bts_site_key: Option<String>,
    pub bts_operator_key: Option<String>,
    pub satellite_norad_id: Option<i64>,
    pub satellite_name: Option<String>,
    pub satellite_min_elevation_deg: i16,
    pub satellite_notify_before_min: i16,
    pub freq_min_hz: Option<i64>,
    pub freq_max_hz: Option<i64>,
    pub event_types: Vec<String>,
    pub is_active: bool,
    pub quiet_hours_start_min: Option<i16>,
    pub quiet_hours_end_min: Option<i16>,
    pub quiet_hours_timezone: String,
    pub digest_enabled: bool,
    pub digest_hour: i16,
    pub last_digest_at: Option<DateTime<Utc>>,
    pub last_fired_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl std::fmt::Debug for WatchdogSummary {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WatchdogSummary")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("channel_type", &self.channel_type)
            .field(
                "target_endpoint",
                &self.target_endpoint.as_ref().map(|_| "<redacted>"),
            )
            .field("target_masked", &self.target_masked)
            .field("center", &self.center)
            .field("radius_meters", &self.radius_meters)
            .field("teryt_code", &self.teryt_code)
            .field("station_id", &self.station_id)
            .field("station_name", &self.station_name)
            .field("bts_site_key", &self.bts_site_key)
            .field("bts_operator_key", &self.bts_operator_key)
            .field("satellite_norad_id", &self.satellite_norad_id)
            .field("satellite_name", &self.satellite_name)
            .field(
                "satellite_min_elevation_deg",
                &self.satellite_min_elevation_deg,
            )
            .field(
                "satellite_notify_before_min",
                &self.satellite_notify_before_min,
            )
            .field("freq_min_hz", &self.freq_min_hz)
            .field("freq_max_hz", &self.freq_max_hz)
            .field("event_types", &self.event_types)
            .field("is_active", &self.is_active)
            .field("quiet_hours_start_min", &self.quiet_hours_start_min)
            .field("quiet_hours_end_min", &self.quiet_hours_end_min)
            .field("quiet_hours_timezone", &self.quiet_hours_timezone)
            .field("digest_enabled", &self.digest_enabled)
            .field("digest_hour", &self.digest_hour)
            .field("last_digest_at", &self.last_digest_at)
            .field("last_fired_at", &self.last_fired_at)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

#[derive(Deserialize)]
pub struct WatchdogCreateRequest {
    pub name: String,
    pub channel_type: String,
    /// Empty/omitted for `WEBPUSH` (subscriptions are managed separately);
    /// required for Discord/Telegram and validated in the route.
    #[serde(default)]
    pub target_endpoint: String,
    pub center: Option<GeoPoint>,
    pub radius_meters: Option<i32>,
    pub teryt_code: Option<String>,
    pub station_id: Option<Uuid>,
    pub bts_site_key: Option<String>,
    pub satellite_norad_id: Option<i64>,
    pub satellite_min_elevation_deg: Option<i16>,
    pub satellite_notify_before_min: Option<i16>,
    pub freq_min_hz: Option<i64>,
    pub freq_max_hz: Option<i64>,
    #[serde(default)]
    pub event_types: Vec<String>,
    pub is_active: Option<bool>,
    pub quiet_hours_start_min: Option<i16>,
    pub quiet_hours_end_min: Option<i16>,
    pub quiet_hours_timezone: Option<String>,
    pub digest_enabled: Option<bool>,
    pub digest_hour: Option<i16>,
}

impl std::fmt::Debug for WatchdogCreateRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WatchdogCreateRequest")
            .field("name", &self.name)
            .field("channel_type", &self.channel_type)
            .field("target_endpoint", &"<redacted>")
            .field("center", &self.center)
            .field("radius_meters", &self.radius_meters)
            .field("teryt_code", &self.teryt_code)
            .field("station_id", &self.station_id)
            .field("bts_site_key", &self.bts_site_key)
            .field("satellite_norad_id", &self.satellite_norad_id)
            .field(
                "satellite_min_elevation_deg",
                &self.satellite_min_elevation_deg,
            )
            .field(
                "satellite_notify_before_min",
                &self.satellite_notify_before_min,
            )
            .field("freq_min_hz", &self.freq_min_hz)
            .field("freq_max_hz", &self.freq_max_hz)
            .field("event_types", &self.event_types)
            .field("is_active", &self.is_active)
            .field("quiet_hours_start_min", &self.quiet_hours_start_min)
            .field("quiet_hours_end_min", &self.quiet_hours_end_min)
            .field("quiet_hours_timezone", &self.quiet_hours_timezone)
            .field("digest_enabled", &self.digest_enabled)
            .field("digest_hour", &self.digest_hour)
            .finish()
    }
}

/// A partial watchdog update.
///
/// Nullable fields use a double option so a JSON `null` can clear a value while
/// an omitted key leaves it unchanged.
#[derive(Deserialize)]
pub struct WatchdogUpdateRequest {
    pub name: Option<String>,
    pub channel_type: Option<String>,
    pub target_endpoint: Option<String>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub center: Option<Option<GeoPoint>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub radius_meters: Option<Option<i32>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub teryt_code: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub station_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub bts_site_key: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub satellite_norad_id: Option<Option<i64>>,
    pub satellite_min_elevation_deg: Option<i16>,
    pub satellite_notify_before_min: Option<i16>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub freq_min_hz: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub freq_max_hz: Option<Option<i64>>,
    pub event_types: Option<Vec<String>>,
    pub is_active: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub quiet_hours_start_min: Option<Option<i16>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub quiet_hours_end_min: Option<Option<i16>>,
    pub quiet_hours_timezone: Option<String>,
    pub digest_enabled: Option<bool>,
    pub digest_hour: Option<i16>,
}

impl std::fmt::Debug for WatchdogUpdateRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WatchdogUpdateRequest")
            .field("name", &self.name)
            .field("channel_type", &self.channel_type)
            .field(
                "target_endpoint",
                &self.target_endpoint.as_ref().map(|_| "<redacted>"),
            )
            .field("center", &self.center)
            .field("radius_meters", &self.radius_meters)
            .field("teryt_code", &self.teryt_code)
            .field("station_id", &self.station_id)
            .field("bts_site_key", &self.bts_site_key)
            .field("satellite_norad_id", &self.satellite_norad_id)
            .field(
                "satellite_min_elevation_deg",
                &self.satellite_min_elevation_deg,
            )
            .field(
                "satellite_notify_before_min",
                &self.satellite_notify_before_min,
            )
            .field("freq_min_hz", &self.freq_min_hz)
            .field("freq_max_hz", &self.freq_max_hz)
            .field("event_types", &self.event_types)
            .field("is_active", &self.is_active)
            .field("quiet_hours_start_min", &self.quiet_hours_start_min)
            .field("quiet_hours_end_min", &self.quiet_hours_end_min)
            .field("quiet_hours_timezone", &self.quiet_hours_timezone)
            .field("digest_enabled", &self.digest_enabled)
            .field("digest_hour", &self.digest_hour)
            .finish()
    }
}

impl WatchdogUpdateRequest {
    pub fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.channel_type.is_none()
            && self.target_endpoint.is_none()
            && self.center.is_none()
            && self.radius_meters.is_none()
            && self.teryt_code.is_none()
            && self.station_id.is_none()
            && self.bts_site_key.is_none()
            && self.satellite_norad_id.is_none()
            && self.satellite_min_elevation_deg.is_none()
            && self.satellite_notify_before_min.is_none()
            && self.freq_min_hz.is_none()
            && self.freq_max_hz.is_none()
            && self.event_types.is_none()
            && self.is_active.is_none()
            && self.quiet_hours_start_min.is_none()
            && self.quiet_hours_end_min.is_none()
            && self.quiet_hours_timezone.is_none()
            && self.digest_enabled.is_none()
            && self.digest_hour.is_none()
    }
}

/// One alert outbox row as exposed to the owner or an admin.
///
/// `payload` and `dedupe_key` are internal and never selected.
#[derive(Debug, Clone, Serialize)]
pub struct AlertEventSummary {
    pub id: Uuid,
    pub watchdog_id: Uuid,
    pub user_id: Uuid,
    pub event_type: String,
    pub entity_type: String,
    pub entity_id: String,
    pub title: String,
    pub body: String,
    pub status: String,
    pub attempts: i32,
    pub sent_at: Option<DateTime<Utc>>,
    pub error: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// One alert notification parsed from the `rf_alert_events` PostgreSQL NOTIFY
/// payload.
///
/// The trigger sends only this small envelope; `body`, `payload`, `dedupe_key`,
/// and watchdog endpoints are never part of the channel payload. `user_id` is
/// used for in-memory fan-out filtering and is removed before serialization to
/// SSE clients.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertNotification {
    pub id: Uuid,
    pub user_id: Uuid,
    pub watchdog_id: Uuid,
    pub event_type: String,
    pub entity_type: String,
    pub entity_id: String,
    pub status: String,
    pub title: String,
    pub created_at: DateTime<Utc>,
}

/// The public per-user SSE alert event shape.
///
/// Deliberately omits `user_id`, `body`, `payload`, `dedupe_key`, and any
/// watchdog endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertStreamEvent {
    pub id: Uuid,
    pub watchdog_id: Uuid,
    pub event_type: String,
    pub entity_type: String,
    pub entity_id: String,
    pub status: String,
    pub title: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct WatchdogQuery {
    pub all: Option<bool>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct AlertEventQuery {
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

/// WebPush availability and public VAPID key exposed to signed-in clients.
/// The public key is present only while WebPush is fully configured.
#[derive(Debug, Serialize)]
pub struct PushConfigResponse {
    pub enabled: bool,
    pub vapid_public_key: Option<String>,
}

/// One safe WebPush subscription summary. The full endpoint, p256dh, and auth
/// values are never returned by the API.
#[derive(Debug, Clone, Serialize)]
pub struct PushSubscriptionSummary {
    pub id: Uuid,
    pub endpoint_host: String,
    pub created_at: DateTime<Utc>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub last_failure_at: Option<DateTime<Utc>>,
    pub failure_count: i32,
}

#[derive(Debug, Serialize)]
pub struct PushSubscriptionsResponse {
    pub items: Vec<PushSubscriptionSummary>,
}

#[derive(Deserialize)]
pub struct PushKeysRequest {
    pub p256dh: String,
    pub auth: String,
}

impl std::fmt::Debug for PushKeysRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PushKeysRequest")
            .field("p256dh", &"<redacted>")
            .field("auth", &"<redacted>")
            .finish()
    }
}

#[derive(Deserialize)]
pub struct PushSubscriptionCreateRequest {
    pub endpoint: String,
    pub keys: PushKeysRequest,
    pub user_agent: Option<String>,
}

impl std::fmt::Debug for PushSubscriptionCreateRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PushSubscriptionCreateRequest")
            .field("endpoint", &"<redacted>")
            .field("keys", &self.keys)
            .field("user_agent", &self.user_agent)
            .finish()
    }
}

#[derive(Deserialize)]
pub struct PushUnsubscribeRequest {
    pub endpoint: String,
}

impl std::fmt::Debug for PushUnsubscribeRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PushUnsubscribeRequest")
            .field("endpoint", &"<redacted>")
            .finish()
    }
}

#[derive(Debug, Deserialize)]
pub struct ListAlertEventsQuery {
    pub status: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

// ---------------------------------------------------------------------------
// Phase C9a NOAA SWPC propagation API
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct PropagationObservationsQuery {
    pub product: Option<String>,
    pub component: Option<String>,
    pub hours: Option<i64>,
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct PropagationAlertsQuery {
    pub limit: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct PropagationDrapQuery {
    pub lat: Option<f64>,
    pub lon: Option<f64>,
}

#[derive(Debug, Deserialize)]
pub struct PropagationGridQuery {
    pub bbox: Option<String>,
    pub step: Option<u32>,
}

/// One scalar observation in a propagation time series.
///
/// `raw` is internal and never selected by the API.
#[derive(Debug, Clone, Serialize)]
pub struct PropagationObservation {
    pub id: i64,
    pub product: String,
    pub component: String,
    pub valid_at: DateTime<Utc>,
    pub value: Option<f64>,
    pub unit: String,
    pub quality: String,
    pub issued_at: Option<DateTime<Utc>>,
    pub fetched_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationSeriesResponse {
    pub source_key: String,
    pub generated_at: DateTime<Utc>,
    pub product: String,
    /// Selected channel; `null` for scalar products.
    pub component: Option<String>,
    pub hours: i64,
    pub limit: i64,
    pub returned: i64,
    pub truncated: bool,
    pub as_of: Option<DateTime<Utc>>,
    pub stale: bool,
    pub items: Vec<PropagationObservation>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationAlert {
    pub id: i64,
    pub product_id: String,
    pub issue_datetime: DateTime<Utc>,
    pub message_code: Option<String>,
    pub serial_number: Option<String>,
    pub message: String,
    pub fetched_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationAlertsResponse {
    pub source_key: String,
    pub generated_at: DateTime<Utc>,
    pub as_of: Option<DateTime<Utc>>,
    pub stale: bool,
    pub alerts: Vec<PropagationAlert>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationGeomagneticCard {
    pub source_key: String,
    pub as_of: Option<DateTime<Utc>>,
    pub stale: bool,
    pub kp_estimated: Option<f64>,
    pub kp_estimated_at: Option<DateTime<Utc>>,
    pub kp_3h: Option<f64>,
    pub kp_3h_valid_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationScalesCard {
    pub source_key: String,
    pub as_of: Option<DateTime<Utc>>,
    pub stale: bool,
    pub valid_on: Option<NaiveDate>,
    pub lead_day: Option<i16>,
    pub r_scale: Option<i16>,
    pub r_text: Option<String>,
    pub s_scale: Option<i16>,
    pub s_text: Option<String>,
    pub g_scale: Option<i16>,
    pub g_text: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationSolarWindCard {
    pub source_key: String,
    pub as_of: Option<DateTime<Utc>>,
    pub stale: bool,
    pub speed_kms: Option<f64>,
    pub density_pcm3: Option<f64>,
    pub bt_nt: Option<f64>,
    pub bz_nt: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationXrayCard {
    pub source_key: String,
    pub as_of: Option<DateTime<Utc>>,
    pub stale: bool,
    pub class: Option<String>,
    pub flux_wm2: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationProtonCard {
    pub source_key: String,
    pub as_of: Option<DateTime<Utc>>,
    pub stale: bool,
    pub ge10mev_pfu: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationDrapCard {
    pub source_key: String,
    pub as_of: Option<DateTime<Utc>>,
    pub stale: bool,
    pub poland_haf_max_mhz: Option<f64>,
    pub poland_haf_mean_mhz: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationF107Card {
    pub source_key: String,
    pub as_of: Option<DateTime<Utc>>,
    pub stale: bool,
    pub sfu: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationAlertsCard {
    pub source_key: String,
    pub as_of: Option<DateTime<Utc>>,
    pub stale: bool,
    pub alerts: Vec<PropagationAlert>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationSummary {
    pub source_key: String,
    pub generated_at: DateTime<Utc>,
    pub geomagnetic: PropagationGeomagneticCard,
    pub scales: PropagationScalesCard,
    pub solar_wind: PropagationSolarWindCard,
    pub xray: PropagationXrayCard,
    pub proton: PropagationProtonCard,
    pub drap: PropagationDrapCard,
    pub f107: PropagationF107Card,
    pub alerts: PropagationAlertsCard,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct PropagationPoint {
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct PropagationDrapCell {
    pub lat: f64,
    pub lon: f64,
    pub haf_mhz: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationDrapResponse {
    pub source_key: String,
    pub generated_at: DateTime<Utc>,
    pub as_of: Option<DateTime<Utc>>,
    pub stale: bool,
    pub requested: PropagationPoint,
    pub cell: Option<PropagationDrapCell>,
    pub poland_haf_max_mhz: Option<f64>,
    pub poland_haf_mean_mhz: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationGridGeometry {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub coordinates: Vec<Vec<[f64; 2]>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationGridProperties {
    pub haf_mhz: f64,
    pub lat: f64,
    pub lon: f64,
    pub valid_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationGridFeature {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub geometry: PropagationGridGeometry,
    pub properties: PropagationGridProperties,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationGridResponse {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub source_key: String,
    pub generated_at: DateTime<Utc>,
    pub as_of: Option<DateTime<Utc>>,
    pub stale: bool,
    pub bbox: Option<[f64; 4]>,
    pub step: u32,
    pub count: usize,
    pub features: Vec<PropagationGridFeature>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationSourceProduct {
    pub product: String,
    pub last_success_at: Option<DateTime<Utc>>,
    pub last_attempt_at: Option<DateTime<Utc>>,
    pub last_valid_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub expected_interval_secs: i32,
    pub stale_after_secs: i32,
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationSource {
    pub key: String,
    pub name: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub terms_url: Option<String>,
    pub data_freshness: String,
    pub enabled: bool,
    pub license_status: String,
    pub refresh_interval_secs: Option<i32>,
    pub stale_after_secs: Option<i32>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub last_attempt_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub stale: bool,
    pub products: Vec<PropagationSourceProduct>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PropagationSourcesResponse {
    pub generated_at: DateTime<Utc>,
    pub sources: Vec<PropagationSource>,
}

/// GIOŚ source metadata and feed freshness for the air-quality API.
#[derive(Debug, Clone, Serialize)]
pub struct EnvironmentSource {
    pub key: String,
    pub name: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub terms_url: Option<String>,
    pub data_freshness: String,
    pub enabled: bool,
    pub license_status: String,
    pub refresh_interval_secs: Option<i32>,
    pub stale_after_secs: Option<i32>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub last_attempt_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub stale: bool,
}

/// Aggregate air-quality state for the current live sweep.
#[derive(Debug, Clone, Serialize)]
pub struct EnvironmentSummary {
    pub source_key: String,
    pub generated_at: DateTime<Utc>,
    pub station_count: i64,
    pub station_with_aqi_count: i64,
    pub worst_aqi: Option<f64>,
    pub worst_category: Option<String>,
    pub mean_aqi: Option<f64>,
    pub as_of: Option<DateTime<Utc>>,
    pub stale: bool,
    pub source: Option<EnvironmentSource>,
}

/// One station plus its current overall AQI, when available.
#[derive(Debug, Clone, Serialize)]
pub struct EnvironmentStation {
    pub id: Uuid,
    pub source_key: String,
    pub external_id: String,
    pub name: String,
    pub city: Option<String>,
    pub voivodeship: Option<String>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub location_precision: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub aqi: Option<f64>,
    pub category: Option<String>,
    pub observed_at: Option<DateTime<Utc>>,
    pub stale: bool,
}

/// One latest `env_current` variable: overall AQI or a pollutant sub-index.
#[derive(Debug, Clone, Serialize)]
pub struct EnvironmentCurrent {
    pub variable: String,
    pub value: Option<f64>,
    pub unit: String,
    pub observed_at: Option<DateTime<Utc>>,
    pub fetched_at: DateTime<Utc>,
    pub quality: String,
    pub category: Option<String>,
    pub critical: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EnvironmentStationDetail {
    pub station: EnvironmentStation,
    pub current: Vec<EnvironmentCurrent>,
}

#[derive(Debug, Deserialize)]
pub struct AirQualityStationQuery {
    pub q: Option<String>,
    pub bbox: Option<String>,
    pub aqi: Option<u32>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

/// UKE broadcast source metadata and feed freshness.
#[derive(Debug, Clone, Serialize)]
pub struct BroadcastSource {
    pub key: String,
    pub name: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub terms_url: Option<String>,
    pub data_freshness: String,
    pub enabled: bool,
    pub license_status: String,
    pub refresh_interval_secs: Option<i32>,
    pub stale_after_secs: Option<i32>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub last_attempt_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub stale: bool,
}

/// Aggregate broadcast network/multiplex/site counts and current transmitter
/// count for one service (`dab` or `dvb`).
#[derive(Debug, Clone, Serialize)]
pub struct BroadcastSummary {
    pub service: String,
    pub source_key: String,
    pub generated_at: DateTime<Utc>,
    pub network_count: i64,
    pub multiplex_count: i64,
    pub site_count: i64,
    pub transmitter_count: i64,
    pub as_of: Option<DateTime<Utc>>,
    pub stale: bool,
    pub source: Option<BroadcastSource>,
}

/// One broadcast network with current site/transmitter counts.
#[derive(Debug, Clone, Serialize)]
pub struct BroadcastNetwork {
    pub id: i64,
    pub key: String,
    pub label: String,
    pub standard: String,
    pub scope: String,
    pub operator: Option<String>,
    pub is_experimental: bool,
    pub multiplex_count: i64,
    pub site_count: i64,
    pub transmitter_count: i64,
    pub first_seen: DateTime<Utc>,
    pub last_seen: DateTime<Utc>,
}

/// One block layer of a broadcast network. A MUXR3 block layer is not an
/// ensemble: one block can span several regions, and the official ensemble ID
/// stays null.
#[derive(Debug, Clone, Serialize)]
pub struct BroadcastMultiplex {
    pub id: i64,
    pub key: String,
    pub block: String,
    pub frequency_hz: i64,
    pub bandwidth_hz: i32,
    pub region_label: Option<String>,
    pub status: String,
    pub official_ensemble_id: Option<i32>,
    pub official_network_id: Option<i32>,
    pub official_transport_stream_id: Option<i32>,
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
    pub site_count: i64,
    pub transmitter_count: i64,
    pub transmitters: Vec<BroadcastTransmitter>,
}

/// One network with every block layer and transmitter permit.
#[derive(Debug, Clone, Serialize)]
pub struct BroadcastNetworkDetail {
    pub network: BroadcastNetwork,
    pub multiplexes: Vec<BroadcastMultiplex>,
}

/// One broadcast site as exposed by the list and detail endpoints.
#[derive(Debug, Clone, Serialize)]
pub struct BroadcastSite {
    pub id: i64,
    pub source_key: String,
    pub external_id: String,
    pub name: String,
    pub city: Option<String>,
    pub address: Option<String>,
    pub voivodeship: Option<String>,
    pub site_type: Option<String>,
    pub height_amsl_m: Option<f64>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub transmitter_count: i64,
    pub networks: Vec<String>,
    pub blocks: Vec<String>,
    pub license: Option<String>,
    pub attribution: Option<String>,
}

/// One site with its current transmitters.
#[derive(Debug, Clone, Serialize)]
pub struct BroadcastSiteDetail {
    pub site: BroadcastSite,
    pub transmitters: Vec<BroadcastTransmitter>,
}

/// One broadcast transmitter permit row, joined to its site, multiplex, and
/// network.
///
/// `radiation_pattern` is the source's 36-point horizontal pattern (or null
/// for an omnidirectional antenna). Official EId/SId/ONID/NID/TSID values are
/// never inferred and live on the multiplex as nullable fields.
#[derive(Debug, Clone, Serialize)]
pub struct BroadcastTransmitter {
    pub id: i64,
    pub site_id: i64,
    pub site_external_id: String,
    pub site_name: String,
    pub network: BroadcastTransmitterNetwork,
    pub multiplex_id: i64,
    pub multiplex_key: String,
    pub block: String,
    pub frequency_hz: i64,
    pub bandwidth_hz: i32,
    pub decision_number: String,
    pub decision_date: Option<NaiveDate>,
    pub permit_status: String,
    pub is_experimental: bool,
    pub is_current: bool,
    pub erp_watts: Option<f64>,
    pub erp_dbw: Option<f64>,
    pub antenna_height_agl_m: Option<f64>,
    pub site_height_amsl_m: Option<f64>,
    pub polarization: Option<String>,
    pub antenna_type: Option<String>,
    pub antenna_configuration: Option<String>,
    pub radiation_pattern: Option<Value>,
    pub system: String,
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
    pub first_seen: DateTime<Utc>,
    pub last_seen: DateTime<Utc>,
}

/// Network identity embedded in a transmitter row.
#[derive(Debug, Clone, Serialize)]
pub struct BroadcastTransmitterNetwork {
    pub id: i64,
    pub key: String,
    pub label: String,
}

#[derive(Debug, Deserialize)]
pub struct BroadcastNetworkQuery {
    pub q: Option<String>,
    pub scope: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct BroadcastSiteQuery {
    pub q: Option<String>,
    pub bbox: Option<String>,
    pub voivodeship: Option<String>,
    pub network: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

/// One amateur network in the catalogue. `enabled` is the effective gate:
/// the network must be enabled and its source must be enabled and
/// licence-approved. Counts are zero while the gate is closed, but the row is
/// still listed so the UI can show a pending source.
#[derive(Debug, Clone, Serialize)]
pub struct AmateurNetwork {
    pub network_id: String,
    pub name: String,
    pub mode: String,
    pub operator: Option<String>,
    pub homepage: Option<String>,
    pub source_key: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub terms_url: Option<String>,
    pub auth_mode: String,
    pub enabled: bool,
    pub license_status: String,
    pub data_freshness: String,
    pub last_success_at: Option<DateTime<Utc>>,
    pub stale: bool,
    pub node_count: i64,
    pub talkgroup_count: i64,
    pub reflector_count: i64,
}

/// A node count for one decoded mode (a multi-mode PZK row counts once per
/// mode).
#[derive(Debug, Clone, Serialize)]
pub struct AmateurModeCount {
    pub mode: String,
    pub node_count: i64,
}

/// Aggregate amateur counts, per-network state, and per-mode node totals.
#[derive(Debug, Clone, Serialize)]
pub struct AmateurSummary {
    pub generated_at: DateTime<Utc>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub stale: bool,
    pub total_nodes: i64,
    pub total_talkgroups: i64,
    pub total_reflectors: i64,
    pub networks: Vec<AmateurNetwork>,
    pub modes: Vec<AmateurModeCount>,
}

/// One talkgroup row. The internal `raw` column is never selected.
#[derive(Debug, Clone, Serialize)]
pub struct AmateurTalkgroup {
    pub id: i64,
    pub network_id: String,
    pub network_name: String,
    pub tgid: i32,
    pub name: String,
    pub description: Option<String>,
    pub country_code: Option<String>,
    pub language: Option<String>,
    pub timeslot: Option<i16>,
    pub bridge: Option<String>,
    pub external_id: String,
    pub source_key: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub fetched_at: DateTime<Utc>,
}

/// One repeater/node row with its provenance. `lat`/`lon` are null for
/// sources that publish no coordinates (AllStar).
#[derive(Debug, Clone, Serialize)]
pub struct AmateurNode {
    pub id: i64,
    pub network_id: String,
    pub network_name: String,
    pub external_id: String,
    pub callsign: Option<String>,
    pub name: Option<String>,
    pub modes: Vec<String>,
    pub freq_hz: Option<i64>,
    pub offset_hz: Option<i64>,
    pub color_code: Option<i16>,
    pub ran: Option<i16>,
    pub nac: Option<i16>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub location_text: Option<String>,
    pub country_code: Option<String>,
    pub status: Option<String>,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub source_key: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub confidence: String,
    pub fetched_at: DateTime<Utc>,
}

/// One reflector row with its provenance. `host` is the public reflector
/// hostname or address; no owner data is stored.
#[derive(Debug, Clone, Serialize)]
pub struct AmateurReflector {
    pub id: i64,
    pub network_id: String,
    pub network_name: String,
    pub external_id: String,
    pub designator: Option<String>,
    pub name: Option<String>,
    pub modules: Vec<String>,
    pub host: Option<String>,
    pub port: Option<i32>,
    pub country_code: Option<String>,
    pub sponsor: Option<String>,
    pub last_verified_at: Option<DateTime<Utc>>,
    pub source_key: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub fetched_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct AmateurSummaryQuery {
    pub country: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AmateurNetworkQuery {
    pub country: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct AmateurTalkgroupQuery {
    pub network: Option<String>,
    pub q: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct AmateurNodeQuery {
    pub network: Option<String>,
    pub mode: Option<String>,
    pub bbox: Option<String>,
    pub q: Option<String>,
    pub status: Option<String>,
    pub country: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct AmateurReflectorQuery {
    pub network: Option<String>,
    pub q: Option<String>,
    pub country: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

/// One current maritime feature from SIPAM or EMODnet Human Activities.
///
/// `properties` is the factual `attributes` object with the SIPAM CC BY-NC-SA
/// free-text keys (`description`, `comments`, `notes`,
/// `additional_description`) and any `raw` key removed. `geometry` is GeoJSON
/// and `bbox` is `[min_lon, min_lat, max_lon, max_lat]`; both are null when the
/// row has no geometry.
#[derive(Debug, Clone, Serialize)]
pub struct MaritimeFeature {
    pub id: Uuid,
    pub source: String,
    pub dataset: String,
    pub external_id: String,
    pub name: Option<String>,
    pub name_short: Option<String>,
    pub feature_type: String,
    pub status: Option<String>,
    pub country: Option<String>,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_to: Option<DateTime<Utc>>,
    pub license: String,
    pub attribution: String,
    pub source_url: String,
    pub confidence: String,
    pub fetched_at: DateTime<Utc>,
    pub properties: Value,
    pub geometry: Option<Value>,
    pub bbox: Option<[f64; 4]>,
}

/// One current EMODnet bathymetry contour. The surface is not for navigation;
/// the list response carries that warning in its metadata.
#[derive(Debug, Clone, Serialize)]
pub struct MaritimeContour {
    pub id: i64,
    pub source: String,
    pub dataset: String,
    pub external_id: String,
    pub elevation_m: i32,
    pub license: String,
    pub attribution: String,
    pub source_url: String,
    pub fetched_at: DateTime<Utc>,
    pub geometry: Value,
    pub bbox: [f64; 4],
}

/// One current EUSeaMap seabed-habitat polygon. The map is modelled, not a
/// survey.
#[derive(Debug, Clone, Serialize)]
pub struct MaritimeHabitat {
    pub id: i64,
    pub source: String,
    pub dataset: String,
    pub external_id: String,
    pub eunis2019_code: Option<String>,
    pub eunis2019_description: Option<String>,
    pub eunis_level2: Option<String>,
    pub substrate: Option<String>,
    pub biozone: Option<String>,
    pub energy_class: Option<String>,
    pub salinity: Option<String>,
    pub oxygen: Option<String>,
    pub msfd_bbht: Option<String>,
    pub license: String,
    pub attribution: String,
    pub source_url: String,
    pub confidence: String,
    pub fetched_at: DateTime<Utc>,
    pub geometry: Value,
    pub bbox: [f64; 4],
}

/// Bathymetry list response with the mandatory navigation warning.
#[derive(Debug, Clone, Serialize)]
pub struct MaritimeBathymetryPage {
    pub items: Vec<MaritimeContour>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
    pub source: String,
    pub not_for_navigation: bool,
    pub notice: String,
}

#[derive(Debug, Deserialize)]
pub struct MaritimeZoneQuery {
    #[serde(rename = "type")]
    pub feature_type: Option<String>,
    pub bbox: Option<String>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct MaritimePortQuery {
    #[serde(rename = "type")]
    pub feature_type: Option<String>,
    pub q: Option<String>,
    pub bbox: Option<String>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct MaritimeFeatureQuery {
    #[serde(rename = "type")]
    pub feature_type: Option<String>,
    pub q: Option<String>,
    pub bbox: Option<String>,
    pub status: Option<String>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct MaritimeBathymetryQuery {
    pub bbox: Option<String>,
    pub min_elevation_m: Option<i32>,
    pub max_elevation_m: Option<i32>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct MaritimeHabitatQuery {
    pub bbox: Option<String>,
    pub eunis2019: Option<String>,
    pub substrate: Option<String>,
    pub biozone: Option<String>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct MaritimeHumanActivityQuery {
    #[serde(rename = "type")]
    pub feature_type: Option<String>,
    pub q: Option<String>,
    pub bbox: Option<String>,
    pub status: Option<String>,
    pub as_of: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

/// Query parameters for the unified search endpoint.
#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    pub q: Option<String>,
    pub limit: Option<u32>,
}

/// One broadcast site match tagged with the service that owns it.
#[derive(Debug, Clone, Serialize)]
pub struct SearchBroadcastSite {
    /// `"DAB"` or `"DVB"`.
    pub service: String,
    pub site: BroadcastSite,
}

/// Unified authenticated search response across the visible data groups.
#[derive(Debug, Clone, Serialize)]
pub struct SearchResponse {
    pub query: String,
    pub stations: Vec<StationSummary>,
    pub bts_sites: Vec<BtsSiteSummary>,
    pub operators: Vec<ExternalOperator>,
    pub equipment: Vec<Equipment>,
    pub broadcast_sites: Vec<SearchBroadcastSite>,
    pub amateur_nodes: Vec<AmateurNode>,
}

/// One row of the append-only BTS site-event feed.
///
/// The stored `summary` JSONB and any raw source payload are never selected or
/// serialized by the API.
#[derive(Debug, Clone, Serialize)]
pub struct BtsSiteEventSummary {
    pub id: i64,
    pub event_type: String,
    pub site_key: String,
    pub operator_key: String,
    pub match_state: String,
    pub confidence: i16,
    pub match_method: Option<String>,
    pub location: Option<GeoPoint>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct BtsEventsQuery {
    pub event_type: Option<String>,
    pub site_key: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub struct StationDiffQuery {
    pub from: Option<String>,
    pub to: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

/// Aggregate counts over every station state at `from` versus `to`.
#[derive(Debug, Clone, Copy, Default, Serialize, sqlx::FromRow)]
pub struct StationDiffTotals {
    pub added: i64,
    pub removed: i64,
    pub changed: i64,
    pub unchanged: i64,
}

/// One changed, added, or removed station in a historical diff response.
///
/// `station_name`, `teryt_code`, `operator_id`, and `source_type` come from the
/// `to` snapshot for ADDED/CHANGED items and from the `from` snapshot for
/// REMOVED items. `changed_fields` is empty for ADDED/REMOVED and lists the
/// snake_case field names that differ for CHANGED items.
#[derive(Debug, Clone, Serialize)]
pub struct StationDiffItem {
    pub station_id: Uuid,
    pub station_name: Option<String>,
    pub change_kind: String,
    pub changed_fields: Vec<String>,
    pub from_status: Option<String>,
    pub to_status: Option<String>,
    pub from_location: Option<GeoPoint>,
    pub to_location: Option<GeoPoint>,
    pub teryt_code: Option<String>,
    pub operator_id: Option<i32>,
    pub source_type: Option<String>,
}

/// Historical station diff between two snapshot dates.
///
/// `items` excludes UNCHANGED stations, is sorted by `station_id`, and is
/// paginated by `limit`/`offset`; `total` is `added + removed + changed`.
#[derive(Debug, Clone, Serialize)]
pub struct StationDiffResponse {
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub totals: StationDiffTotals,
    pub items: Vec<StationDiffItem>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

/// The authenticated universal dataset export manifest.
#[derive(Debug, Clone, Serialize)]
pub struct ExportManifestResponse {
    pub generated_at: DateTime<Utc>,
    pub resources: Vec<ExportResource>,
}

/// One allowlisted export resource advertised by the manifest.
#[derive(Debug, Clone, Serialize)]
pub struct ExportResource {
    pub key: String,
    /// Polish display label.
    pub label: String,
    pub formats: Vec<String>,
    pub max_rows: i64,
    pub default_rows: i64,
    pub params: Vec<ExportParam>,
    pub geometry: bool,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub available: bool,
    pub unavailable_reason: Option<String>,
}

/// One allowed query parameter for an export resource.
#[derive(Debug, Clone, Serialize)]
pub struct ExportParam {
    pub name: String,
    /// One of `string`, `number`, `date`, `enum`, or `bbox`.
    pub kind: String,
    pub required: bool,
    pub values: Vec<String>,
}

/// One saved map view owned by the current user. `query` is the map query
/// string without a leading `?`.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct SavedMapView {
    pub id: Uuid,
    pub name: String,
    pub query: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct SavedMapViewsResponse {
    pub items: Vec<SavedMapView>,
}

#[derive(Debug, Deserialize)]
pub struct CreateSavedMapViewRequest {
    pub name: String,
    pub query: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateSavedMapViewRequest {
    pub name: Option<String>,
    pub query: Option<String>,
}

/// One favorite owned by the current user. `label`, `subtitle`, and
/// `available` are resolved at read time from the current entity; `raw` source
/// payloads are never selected.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct FavoriteItem {
    pub entity_type: String,
    pub entity_key: String,
    pub label: Option<String>,
    pub subtitle: Option<String>,
    pub available: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct FavoritesResponse {
    pub items: Vec<FavoriteItem>,
}

#[derive(Debug, Deserialize)]
pub struct FavoritesQuery {
    pub entity_type: Option<String>,
}

// ---------------------------------------------------------------------------
// Wave 5 personal notification center and preferences
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct NotificationListQuery {
    pub status: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

/// One alert as exposed by the owner's notification center.
///
/// `status` is derived from the timestamps: `DISMISSED` when `dismissed_at`
/// is set, otherwise `READ` when `read_at` is set, otherwise `UNREAD`.
/// Internal payload, dedupe keys, delivery attempts, and watchdog endpoints
/// are never selected.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NotificationSummary {
    pub id: Uuid,
    pub watchdog_id: Uuid,
    pub watchdog_name: Option<String>,
    pub event_type: String,
    pub entity_type: String,
    pub entity_id: String,
    pub title: String,
    pub body: String,
    pub status: String,
    pub read_at: Option<DateTime<Utc>>,
    pub dismissed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct UnreadCountResponse {
    pub unread: i64,
}

#[derive(Debug, Serialize)]
pub struct MarkAllReadResponse {
    pub updated: i64,
}

/// Per-user notification and map/measurement preferences.
///
/// When no row exists, `GET` returns synthetic defaults (`toast_enabled=true`,
/// `sound_enabled=false`, `default_map_query=null`, `frequency_unit='auto'`,
/// `distance_unit='km'`) with `updated_at=now()` without writing a row.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct UserPreferences {
    pub toast_enabled: bool,
    pub sound_enabled: bool,
    pub default_map_query: Option<String>,
    pub frequency_unit: String,
    pub distance_unit: String,
    pub updated_at: DateTime<Utc>,
}

/// Partial preferences update. Unknown fields are rejected by serde (422).
///
/// Every field is doubly optional so an explicit JSON `null` (`Some(None)`) is
/// distinguishable from an omitted field (`None`). Only `default_map_query`
/// is nullable and clears on `null`; the route rejects `null` for every other
/// field with 422. An explicit empty string for `default_map_query` is also
/// rejected with 422; use `null` to clear.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdatePreferencesRequest {
    #[serde(default, deserialize_with = "deserialize_present")]
    pub toast_enabled: Option<Option<bool>>,
    #[serde(default, deserialize_with = "deserialize_present")]
    pub sound_enabled: Option<Option<bool>>,
    #[serde(default, deserialize_with = "deserialize_present")]
    pub default_map_query: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_present")]
    pub frequency_unit: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_present")]
    pub distance_unit: Option<Option<String>>,
}

/// Keep three states for a present field: absent (serde default `None`),
/// explicit JSON `null` (`Some(None)`), or a value (`Some(Some(value))`).
/// Serde's derived `Option<Option<T>>` would collapse `null` into `None`.
fn deserialize_present<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// Read-only SLO/data-health snapshot for `GET /api/v1/admin/slo`.
///
/// Sources include every enabled, license-approved catalog entry; untried
/// sources stay in `total` and are also reported separately. Worker health
/// mirrors `/admin/workers`. Ingest counters cover the trailing 24 hours and
/// expose only the same `error` field as `/admin/ingest-runs`; no new sensitive
/// fields are added. Backup status comes from the append-only `backup_runs`
/// table (migration 0057): the latest SUCCESS per kind, a 24 h RPO with a
/// 26 h stale tolerance, and the ten newest runs.
#[derive(Debug, Clone, Serialize)]
pub struct SloResponse {
    pub generated_at: DateTime<Utc>,
    pub sources: SloSources,
    pub workers: SloWorkers,
    pub ingest: SloIngest,
    pub backups: SloBackups,
}

#[derive(Debug, Clone, Serialize)]
pub struct SloSources {
    pub total: i64,
    pub fresh: i64,
    pub stale: i64,
    pub untried: i64,
    /// `fresh / total * 100`, or `None` when no sources are monitored.
    pub fresh_percent: Option<f64>,
    pub rows: Vec<SloSourceRow>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SloSourceRow {
    pub source_key: String,
    pub name: String,
    pub last_success_at: Option<DateTime<Utc>>,
    pub age_seconds: Option<i64>,
    /// Effective threshold: runtime freshness, then catalog, then 30 days.
    pub stale_after_secs: i64,
    /// `FRESH`, `STALE`, or `UNTRIED`.
    pub state: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SloWorkers {
    pub total: i64,
    pub healthy: i64,
    pub unhealthy: i64,
    /// Unknown health plus workers that have never run.
    pub unknown: i64,
    /// `healthy / total * 100`, or `None` when there are no workers.
    pub healthy_percent: Option<f64>,
    pub rows: Vec<SloWorkerRow>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SloWorkerRow {
    pub worker: String,
    pub last_success_at: Option<DateTime<Utc>>,
    pub expected_interval_secs: i64,
    pub age_seconds: Option<i64>,
    pub healthy: Option<bool>,
    /// `HEALTHY`, `UNHEALTHY`, `UNKNOWN`, or `NEVER_RUN`.
    pub state: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SloIngest {
    pub window_hours: i64,
    pub total_runs: i64,
    pub succeeded: i64,
    pub failed: i64,
    pub running: i64,
    /// `succeeded / (succeeded + failed) * 100`, or `None` without finished runs.
    pub success_percent: Option<f64>,
    pub recent_failures: Vec<SloIngestFailure>,
}

/// One recent failed ingest run. Only the fields already exposed by the admin
/// ingest list are selected; `resource_url` and `file_sha256` stay internal.
#[derive(Debug, Clone, Serialize)]
pub struct SloIngestFailure {
    pub id: i64,
    pub source_type: String,
    pub snapshot_date: Option<NaiveDate>,
    pub finished_at: Option<DateTime<Utc>>,
    pub error: Option<String>,
}

/// Backup SLO summary embedded in [`SloResponse`].
#[derive(Debug, Clone, Serialize)]
pub struct SloBackups {
    /// Recovery point objective in hours (24 h for both backup kinds).
    pub rpo_hours: i64,
    /// Latest successful PostGIS backup, or `None` when none was recorded.
    pub postgis: Option<BackupSloRow>,
    /// Latest successful SeaweedFS backup, or `None` when none was recorded.
    pub seaweedfs: Option<BackupSloRow>,
    /// Age above which a backup is stale (26 h = 24 h RPO + 2 h tolerance).
    pub stale_after_secs: i64,
    /// Ten newest backup runs across both kinds, newest first.
    pub recent_runs: Vec<BackupRunSummary>,
}

/// Latest successful backup row shown on the SLO dashboard.
#[derive(Debug, Clone, Serialize)]
pub struct BackupSloRow {
    /// `POSTGIS` or `SEAWEEDFS`.
    pub kind: String,
    pub status: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub age_seconds: i64,
    pub size_bytes: Option<i64>,
    /// `age_seconds > stale_after_secs` (exact boundary stays fresh).
    pub stale: bool,
    /// Bounded, redacted error text (normally `None` for a SUCCESS row).
    pub error: Option<String>,
}

/// One entry in the recent backup-runs table.
#[derive(Debug, Clone, Serialize)]
pub struct BackupRunSummary {
    pub id: i64,
    /// `POSTGIS` or `SEAWEEDFS`.
    pub kind: String,
    pub status: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub size_bytes: Option<i64>,
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENDPOINT: &str = "https://discord.com/api/webhooks/123456789012345678/secret-token";

    fn assert_redacted(debug: &str) {
        assert!(
            !debug.contains(ENDPOINT),
            "Debug must not expose target_endpoint: {debug}"
        );
        assert!(
            debug.contains("<redacted>"),
            "Debug must mark target_endpoint as redacted: {debug}"
        );
    }

    #[test]
    fn watchdog_debug_impls_redact_target_endpoint() {
        let now = Utc::now();
        let summary = WatchdogSummary {
            id: Uuid::nil(),
            name: "Watchdog".to_string(),
            channel_type: "DISCORD_WEBHOOK".to_string(),
            target_endpoint: Some(ENDPOINT.to_string()),
            target_masked: false,
            center: None,
            radius_meters: None,
            teryt_code: None,
            station_id: None,
            station_name: None,
            bts_site_key: None,
            bts_operator_key: None,
            satellite_norad_id: None,
            satellite_name: None,
            satellite_min_elevation_deg: 10,
            satellite_notify_before_min: 15,
            freq_min_hz: None,
            freq_max_hz: None,
            event_types: vec!["STATION_NEW".to_string()],
            is_active: true,
            quiet_hours_start_min: None,
            quiet_hours_end_min: None,
            quiet_hours_timezone: "Europe/Warsaw".to_string(),
            digest_enabled: false,
            digest_hour: 8,
            last_digest_at: None,
            last_fired_at: None,
            created_at: now,
            updated_at: now,
        };
        assert_redacted(&format!("{summary:?}"));

        let create = WatchdogCreateRequest {
            name: "Watchdog".to_string(),
            channel_type: "DISCORD_WEBHOOK".to_string(),
            target_endpoint: ENDPOINT.to_string(),
            center: None,
            radius_meters: None,
            teryt_code: None,
            station_id: None,
            bts_site_key: None,
            satellite_norad_id: None,
            satellite_min_elevation_deg: None,
            satellite_notify_before_min: None,
            freq_min_hz: Some(145_000_000),
            freq_max_hz: None,
            event_types: vec!["STATION_NEW".to_string()],
            is_active: None,
            quiet_hours_start_min: None,
            quiet_hours_end_min: None,
            quiet_hours_timezone: None,
            digest_enabled: None,
            digest_hour: None,
        };
        assert_redacted(&format!("{create:?}"));

        let update = WatchdogUpdateRequest {
            name: None,
            channel_type: None,
            target_endpoint: Some(ENDPOINT.to_string()),
            center: None,
            radius_meters: None,
            teryt_code: None,
            station_id: None,
            bts_site_key: None,
            satellite_norad_id: None,
            satellite_min_elevation_deg: None,
            satellite_notify_before_min: None,
            freq_min_hz: None,
            freq_max_hz: None,
            event_types: None,
            is_active: None,
            quiet_hours_start_min: None,
            quiet_hours_end_min: None,
            quiet_hours_timezone: None,
            digest_enabled: None,
            digest_hour: None,
        };
        assert_redacted(&format!("{update:?}"));
    }
}

/// Query parameters accepted by every network data route. The current-only
/// routes reject `as_of` with the standard 400 message.
#[derive(Debug, Deserialize)]
pub struct NetworkAsOfQuery {
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkCityDetailQuery {
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkCitiesQuery {
    pub country: Option<String>,
    pub q: Option<String>,
    pub bbox: Option<String>,
    pub has_facilities: Option<bool>,
    pub has_ixps: Option<bool>,
    pub operator: Option<String>,
    pub min_population: Option<i64>,
    pub traffic_class: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkFacilitiesQuery {
    pub country: Option<String>,
    pub city_id: Option<i64>,
    pub operator: Option<String>,
    #[serde(rename = "type")]
    pub facility_type: Option<String>,
    pub status: Option<String>,
    pub source: Option<String>,
    pub bbox: Option<String>,
    pub q: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkIxpsQuery {
    pub country: Option<String>,
    pub city_id: Option<i64>,
    pub operator: Option<String>,
    pub status: Option<String>,
    pub source: Option<String>,
    pub bbox: Option<String>,
    pub q: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkOperatorsQuery {
    pub country: Option<String>,
    pub city_id: Option<i64>,
    pub operator_type: Option<String>,
    pub traffic_class: Option<String>,
    pub scope: Option<String>,
    pub q: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    pub as_of: Option<String>,
}

/// `/api/infra/v1/network/sources` response.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkSourcesResponse {
    pub generated_at: DateTime<Utc>,
    pub sources: Vec<NetworkSource>,
}

/// One source relevant to the network-city layer. Internal consent evidence
/// (`consent_reference`/`consent_date`) is never selected or serialized.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkSource {
    pub key: String,
    pub name: String,
    pub category: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub terms_url: Option<String>,
    pub enabled: bool,
    pub license_status: String,
    pub consent_required: bool,
    pub data_freshness: String,
    pub last_success_at: Option<DateTime<Utc>>,
    pub stale: bool,
    pub record_count: i64,
    pub data_available: bool,
}

/// One gated active city with gated child counters and declared IXP capacity.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkCitySummary {
    pub id: i64,
    pub city_key: String,
    pub name: String,
    pub country_code: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub population: Option<i32>,
    pub population_year: Option<i16>,
    pub timezone: Option<String>,
    pub facility_count: i64,
    pub ixp_count: i64,
    pub operator_count: i64,
    pub boundary_count: i64,
    pub declared_ixp_speed_mbps: i64,
    pub declared_ixp_port_count: i64,
    pub sources: Vec<String>,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkCityBoundarySummary {
    pub id: i64,
    pub name: String,
    pub boundary_type: String,
    pub country_code: String,
    pub admin_code: Option<String>,
    pub nuts_code: Option<String>,
    pub lau_code: Option<String>,
    pub teryt_code: Option<String>,
    pub population: Option<i32>,
    pub area_km2: Option<f64>,
    pub source_key: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkFacilitySummary {
    pub id: i64,
    pub name: String,
    pub operator_name: Option<String>,
    pub city_id: Option<i64>,
    pub city_name: Option<String>,
    pub country_code: Option<String>,
    pub facility_type: String,
    pub status: String,
    pub location_precision: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub net_count: Option<i32>,
    pub ix_count: Option<i32>,
    pub carrier_count: Option<i32>,
    pub declared_ixp_speed_mbps: i64,
    pub operational_ixp_speed_mbps: i64,
    pub declared_ixp_port_count: i64,
    pub source_key: String,
    pub fetched_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkIxpSummary {
    pub id: i64,
    pub name: String,
    pub operator_name: Option<String>,
    pub city_id: Option<i64>,
    pub city_name: Option<String>,
    pub country_code: Option<String>,
    pub status: String,
    pub location_precision: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub net_count: Option<i32>,
    pub fac_count: Option<i32>,
    pub declared_speed_mbps: i64,
    pub operational_speed_mbps: i64,
    pub declared_port_count: i64,
    pub operational_port_count: i64,
    pub rs_peer_port_count: i64,
    pub source_key: String,
    pub fetched_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkOperatorSummary {
    pub id: i64,
    pub name: String,
    pub asn: Option<i64>,
    pub operator_type: String,
    pub country_code: Option<String>,
    pub info_traffic: Option<String>,
    pub info_scope: Option<String>,
    pub info_types: Vec<String>,
    pub info_prefixes4: Option<i32>,
    pub info_prefixes6: Option<i32>,
    pub facility_count: i64,
    pub ixp_count: i64,
    pub declared_ixp_speed_mbps: i64,
    pub source_key: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkCityDetail {
    pub city: NetworkCitySummary,
    pub boundaries: Vec<NetworkCityBoundarySummary>,
    pub facilities: Vec<NetworkFacilitySummary>,
    pub ixps: Vec<NetworkIxpSummary>,
    pub operators: Vec<NetworkOperatorSummary>,
    pub sources: Vec<String>,
}

/// Query parameters accepted by `GET /api/v1/analytics/network`. The endpoint
/// is current-only and rejects `as_of` with the shared current-data message.
#[derive(Debug, Deserialize)]
pub struct NetworkAnalyticsQuery {
    pub country: Option<String>,
    pub traffic_class: Option<String>,
    pub as_of: Option<String>,
}

/// Gated current-state aggregate for the Wave 6 Europe network layer.
///
/// `query.traffic_class` is additive only: it narrows `traffic_classes` to the
/// requested PeeringDB class while `totals`, `by_country` and `top_cities`
/// remain unfiltered by traffic class.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkAnalyticsResponse {
    pub generated_at: DateTime<Utc>,
    pub gated: bool,
    pub totals: NetworkTotals,
    pub traffic_classes: Vec<NetworkTrafficClassStats>,
    pub by_country: Vec<NetworkCountryStats>,
    pub top_cities: Vec<NetworkCitySummary>,
    pub by_source: Vec<NetworkSourceStats>,
    pub freshness: Vec<NetworkSource>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct NetworkTotals {
    pub cities: i64,
    pub boundaries: i64,
    pub facilities: i64,
    pub ixps: i64,
    pub operators: i64,
    pub facility_operators: i64,
    pub ixp_members: i64,
    pub declared_ixp_speed_mbps: i64,
    pub operational_ixp_speed_mbps: i64,
    pub declared_ixp_port_count: i64,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkTrafficClassStats {
    pub info_traffic: String,
    pub networks: i64,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkCountryStats {
    pub country_code: String,
    pub country_name_pl: String,
    pub cities: i64,
    pub boundaries: i64,
    pub facilities: i64,
    pub ixps: i64,
    pub operators: i64,
    pub declared_ixp_speed_mbps: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkSourceStats {
    pub source_key: String,
    pub record_count: i64,
    pub data_available: bool,
    pub stale: bool,
}

#[derive(Debug, Deserialize)]
pub struct NetworkRoutesQuery {
    pub country: Option<String>,
    pub route_type: Option<String>,
    pub status: Option<String>,
    pub owner: Option<String>,
    pub cross_border: Option<String>,
    pub year: Option<i16>,
    pub source: Option<String>,
    pub bbox: Option<String>,
    pub q: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkRouteDetailQuery {
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkLandingsQuery {
    pub scope: Option<String>,
    pub country: Option<String>,
    pub external_country: Option<String>,
    pub city_id: Option<i64>,
    pub status: Option<String>,
    pub source: Option<String>,
    pub bbox: Option<String>,
    pub q: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkCityConnectivityQuery {
    pub as_of: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkRouteSummary {
    pub id: i64,
    pub source_key: String,
    pub external_id: String,
    pub name: String,
    pub route_type: String,
    pub status: String,
    pub cross_border: bool,
    pub owners: Vec<String>,
    pub length_km: Option<f64>,
    pub capacity_gbps: Option<f64>,
    pub fiber_pairs: Option<i16>,
    pub rfs_year: Option<i16>,
    pub confidence: String,
    pub has_approximate_segments: bool,
    pub segment_count: i64,
    pub landing_count: i64,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkRouteSegmentSummary {
    pub id: i64,
    pub external_id: Option<String>,
    pub from_city_id: Option<i64>,
    pub from_city_name: Option<String>,
    pub to_city_id: Option<i64>,
    pub to_city_name: Option<String>,
    pub from_landing_id: Option<i64>,
    pub from_landing_name: Option<String>,
    pub to_landing_id: Option<i64>,
    pub to_landing_name: Option<String>,
    pub from_country_code: Option<String>,
    pub to_country_code: Option<String>,
    pub geometry_kind: String,
    pub is_approximate: bool,
    pub confidence: String,
    pub geometry: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkLandingPointSummary {
    pub id: i64,
    pub name: String,
    pub scope: String,
    pub city_id: Option<i64>,
    pub city_name: Option<String>,
    pub country_code: Option<String>,
    pub external_country_code: Option<String>,
    pub external_country_name: Option<String>,
    pub location_precision: String,
    pub status: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub source_key: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RouteAttribution {
    pub source_key: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub terms_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkRouteDetail {
    pub route: NetworkRouteSummary,
    pub segments: Vec<NetworkRouteSegmentSummary>,
    pub landings: Vec<NetworkLandingPointSummary>,
    pub attribution: RouteAttribution,
}

#[derive(Debug, Clone, Serialize)]
pub struct CityRouteConnection {
    pub segment_id: i64,
    pub route_id: i64,
    pub route_name: String,
    pub route_type: String,
    pub status: String,
    pub cross_border: bool,
    pub is_approximate: bool,
    pub geometry_kind: Option<String>,
    pub confidence: String,
    pub other_city_id: Option<i64>,
    pub other_city_name: Option<String>,
    pub other_country_code: Option<String>,
    pub other_landing_id: Option<i64>,
    pub other_landing_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CityConnectivityResponse {
    pub city_id: i64,
    pub routes: Vec<CityRouteConnection>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkBackboneAnalyticsQuery {
    pub country: Option<String>,
    pub route_type: Option<String>,
    pub status: Option<String>,
    pub as_of: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkBackboneAnalyticsResponse {
    pub generated_at: DateTime<Utc>,
    pub gated: bool,
    pub totals: BackboneTotals,
    pub known_length_km: Option<f64>,
    pub by_country: Vec<BackboneCountryStats>,
    pub by_status: Vec<BackboneStatusStats>,
    pub by_type: Vec<BackboneTypeStats>,
    pub top_owners: Vec<BackboneOwnerStats>,
    pub by_source: Vec<BackboneSourceStats>,
    pub freshness: Vec<NetworkSource>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct BackboneTotals {
    pub routes: i64,
    pub active_routes: i64,
    pub cross_border_routes: i64,
    pub submarine_cables: i64,
    pub terrestrial_fiber: i64,
    pub landing_points: i64,
    pub segments: i64,
    pub approximate_segments: i64,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct BackboneCountryStats {
    pub country_code: String,
    pub country_name_pl: String,
    pub routes: i64,
    pub submarine_cables: i64,
    pub cross_border_routes: i64,
    pub landings: i64,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct BackboneStatusStats {
    pub status: String,
    pub routes: i64,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct BackboneTypeStats {
    pub route_type: String,
    pub routes: i64,
    pub known_length_km: Option<f64>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct BackboneOwnerStats {
    pub owner: String,
    pub routes: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackboneSourceStats {
    pub source_key: String,
    pub routes: i64,
    pub landings: i64,
    pub data_available: bool,
}

#[derive(Debug, Deserialize)]
pub struct NetworkBandwidthQuery {
    pub country: Option<String>,
    pub city_id: Option<i64>,
    pub source: Option<String>,
    pub network_kind: Option<String>,
    pub year: Option<i16>,
    pub limit: Option<u32>,
    pub as_of: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkBandwidthAnalyticsResponse {
    pub generated_at: DateTime<Utc>,
    pub gated: bool,
    pub declared_ixp_available: bool,
    pub country_bandwidth_available: bool,
    pub measured_available: bool,
    pub declared_ixp: DeclaredIxpCapacity,
    pub country_bandwidth: Vec<CountryBandwidthPoint>,
    pub measured: Vec<MeasuredPerformanceSample>,
    pub by_source: Vec<NetworkBandwidthSourceStats>,
    pub freshness: Vec<NetworkSource>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct DeclaredIxpCapacity {
    pub total_declared_speed_mbps: i64,
    pub total_operational_speed_mbps: i64,
    pub total_declared_port_count: i64,
    pub total_operational_port_count: i64,
    pub ixp_count: i64,
    pub top_ixps: Vec<DeclaredIxpCapacityRow>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct DeclaredIxpCapacityRow {
    pub ixp_id: i64,
    pub name: String,
    pub city_name: Option<String>,
    pub country_code: Option<String>,
    pub declared_speed_mbps: i64,
    pub operational_speed_mbps: i64,
    pub declared_port_count: i64,
    pub operational_port_count: i64,
    pub source_key: String,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct CountryBandwidthPoint {
    pub country_code: String,
    pub country_name_pl: String,
    pub year: i16,
    pub indicator: String,
    pub value: f64,
    pub unit: String,
    pub source_key: String,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct MeasuredPerformanceSample {
    pub source_key: String,
    pub country_code: String,
    pub city_id: Option<i64>,
    pub city_name: Option<String>,
    pub operator_id: Option<i64>,
    pub operator_name: Option<String>,
    pub network_kind: String,
    pub period_start: NaiveDate,
    pub period_end: NaiveDate,
    pub sample_count: i64,
    pub median_download_mbps: Option<f64>,
    pub median_upload_mbps: Option<f64>,
    pub median_latency_ms: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkBandwidthSourceStats {
    pub source_key: String,
    pub records: i64,
    pub data_available: bool,
}

#[derive(Debug, Deserialize)]
pub struct NetworkAsnsQuery {
    pub country: Option<String>,
    pub q: Option<String>,
    pub has_ixp: Option<String>,
    pub has_prefix: Option<String>,
    pub relationship: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkAsnDetailQuery {
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkPrefixesQuery {
    pub prefix: Option<String>,
    pub origin_asn: Option<i64>,
    pub country: Option<String>,
    pub rpki_status: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkPeeringQuery {
    pub asn: Option<i64>,
    pub relationship: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkRoutingAnalyticsQuery {
    pub country: Option<String>,
    pub as_of: Option<String>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkAsnSummary {
    pub id: i64,
    pub asn: i64,
    pub name: String,
    pub country_code: Option<String>,
    pub operator_id: Option<i64>,
    pub operator_name: Option<String>,
    pub ixp_count: i64,
    pub city_count: i64,
    pub prefix_count_v4: i64,
    pub prefix_count_v6: i64,
    pub prefix_count_invalid_rpki: i64,
    pub sources: Vec<String>,
    pub observed_at: Option<NaiveDate>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkAsnDetail {
    pub asn: NetworkAsnSummary,
    pub prefixes: Vec<NetworkPrefixSummary>,
    pub edges: Vec<NetworkPeeringEdgeSummary>,
    pub ixps: Vec<NetworkAsnIxpPresence>,
    pub logical_notice: String,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkAsnIxpPresence {
    pub ix_name: String,
    pub city_name: Option<String>,
    pub country_code: Option<String>,
    pub location_precision: String,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkPrefixSummary {
    pub prefix: String,
    pub af: i16,
    pub origin_asn: Option<i64>,
    pub origin_name: Option<String>,
    pub country_code: Option<String>,
    pub rpki_status: String,
    pub observed_at: NaiveDate,
    pub source_key: String,
}

/// A paginated routing list response with the mandatory logical-topology
/// notice. Serializes the same `items/total/limit/offset` fields as `Page<T>`
/// plus `logical_notice`.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkRoutingPage<T> {
    #[serde(flatten)]
    pub page: Page<T>,
    pub logical_notice: String,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkPeeringEdgeSummary {
    pub from_asn: i64,
    pub from_name: String,
    pub to_asn: i64,
    pub to_name: String,
    pub relationship: String,
    pub collectors_count: i32,
    pub observed_at: NaiveDate,
    pub source_key: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkRoutingAnalyticsResponse {
    pub generated_at: DateTime<Utc>,
    pub gated: bool,
    pub logical_notice: String,
    pub totals: NetworkRoutingTotals,
    pub by_country: Vec<NetworkRoutingCountryStats>,
    pub by_relationship: Vec<NetworkRoutingRelationshipStats>,
    pub by_source: Vec<NetworkRoutingSourceStats>,
    pub freshness: Vec<NetworkSource>,
}

#[derive(Debug, Clone, Serialize, Default, sqlx::FromRow)]
pub struct NetworkRoutingTotals {
    pub asns: i64,
    pub prefixes_v4: i64,
    pub prefixes_v6: i64,
    pub edges: i64,
    pub peering_edges: i64,
    pub observations: i64,
    pub collectors: i64,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkRoutingCountryStats {
    pub country_code: String,
    pub country_name_pl: String,
    pub asns: i64,
    pub prefixes_v4: i64,
    pub prefixes_v6: i64,
    pub edges: i64,
    pub observations: i64,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkRoutingRelationshipStats {
    pub relationship: String,
    pub edges: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkRoutingSourceStats {
    pub source_key: String,
    pub asns: i64,
    pub prefixes: i64,
    pub edges: i64,
    pub observations: i64,
    pub data_available: bool,
}

#[derive(Debug, Deserialize)]
pub struct NetworkOutagesQuery {
    pub country: Option<String>,
    pub asn: Option<String>,
    pub scope: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub limit: Option<String>,
    pub offset: Option<String>,
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkOutagesAnalyticsQuery {
    pub country: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkIxpTrafficQuery {
    pub ixp_id: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub limit: Option<String>,
    pub as_of: Option<String>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkOutageEventSummary {
    pub id: i64,
    pub source_key: String,
    pub external_id: String,
    pub title: String,
    pub scope: String,
    pub country_code: Option<String>,
    pub asn: Option<i64>,
    pub city_id: Option<i64>,
    pub city_name: Option<String>,
    pub ixp_id: Option<i64>,
    pub severity: Option<String>,
    pub started_at: Option<DateTime<Utc>>,
    pub ended_at: Option<DateTime<Utc>>,
    pub detected_at: DateTime<Utc>,
    pub source_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkOutagesAnalyticsResponse {
    pub generated_at: DateTime<Utc>,
    pub gated: bool,
    pub outages_available: bool,
    pub metrics_available: bool,
    pub ixp_traffic_available: bool,
    pub notices: Vec<String>,
    pub totals: NetworkOutagesTotals,
    pub by_country: Vec<NetworkOutageCountryStats>,
    pub by_metric: Vec<NetworkMetricSummary>,
    pub outages: Vec<NetworkOutageEventSummary>,
    pub ixp_samples: Vec<NetworkIxpTrafficSummary>,
    pub by_source: Vec<NetworkOutageSourceStats>,
    pub freshness: Vec<NetworkSource>,
}

#[derive(Debug, Clone, Serialize, Default, sqlx::FromRow)]
pub struct NetworkOutagesTotals {
    pub outages: i64,
    pub countries: i64,
    pub asns: i64,
    pub metric_points: i64,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkOutageCountryStats {
    pub country_code: String,
    pub country_name_pl: String,
    pub outages: i64,
    pub asns: i64,
    pub metric_points: i64,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkMetricSummary {
    pub metric: String,
    pub unit: String,
    pub points: i64,
    pub latest_value: f64,
    pub latest_period_end: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkIxpTrafficSummary {
    pub source_key: String,
    pub ixp_id: Option<i64>,
    pub ixp_external_id: String,
    pub ixp_name: Option<String>,
    pub metric: String,
    pub period_start: NaiveDate,
    pub period_end: NaiveDate,
    pub value: f64,
    pub unit: String,
    pub sample_kind: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkOutageSourceStats {
    pub source_key: String,
    pub outages: i64,
    pub metrics: i64,
    pub ixp_samples: i64,
    pub data_available: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkIxpTrafficResponse {
    pub generated_at: DateTime<Utc>,
    pub available: bool,
    pub gated: bool,
    pub notice: String,
    pub samples: Vec<NetworkIxpTrafficSummary>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkCoverageQuery {
    pub country: Option<String>,
    pub technology: Option<String>,
    pub metric: Option<String>,
    pub level: Option<String>,
    pub geography_type: Option<String>,
    pub source: Option<String>,
    pub period_date: Option<String>,
    pub limit: Option<String>,
    pub offset: Option<String>,
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkCoverageAnalyticsQuery {
    pub country: Option<String>,
    pub technology: Option<String>,
    pub as_of: Option<String>,
}

/// One current gated coverage unit statistic. No address, postcode or point
/// geometry is serialized; `has_geometry` is derived from `geom IS NOT NULL`.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkCoverageUnitSummary {
    pub unit_id: i64,
    pub unit_code: String,
    pub unit_name: String,
    pub country_code: String,
    pub level: String,
    pub technology: String,
    pub metric: String,
    pub value: f64,
    pub unit: String,
    pub period_date: NaiveDate,
    pub geography_type: String,
    pub source_key: String,
    pub has_geometry: bool,
}

/// One approved+enabled coverage source pack with license/attribution metadata,
/// latest dataset version and gated active unit count.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkCoveragePackSummary {
    pub source_key: String,
    pub country_code: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub terms_url: Option<String>,
    pub dataset_version: Option<String>,
    pub latest_period: Option<NaiveDate>,
    pub unit_count: i64,
    pub data_available: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkCoverageAnalyticsResponse {
    pub generated_at: DateTime<Utc>,
    pub gated: bool,
    pub available: bool,
    pub country_code: Option<String>,
    pub packs: Vec<NetworkCoveragePackSummary>,
    pub by_country: Vec<NetworkCoverageCountryStats>,
    pub by_technology: Vec<NetworkCoverageTechStats>,
    pub by_source: Vec<NetworkCoverageSourceStats>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkCoverageCountryStats {
    pub country_code: String,
    pub country_name_pl: String,
    pub units: i64,
    pub latest_period: NaiveDate,
    pub technology_breakdown: Vec<NetworkCoverageTechStats>,
}

/// Explicit metric/unit aggregate with SQL median. No unweighted average is
/// computed or serialized.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkCoverageTechStats {
    pub technology: String,
    pub metric: String,
    pub unit: String,
    pub units: i64,
    pub min_value: f64,
    pub median_value: f64,
    pub max_value: f64,
    pub period_max: NaiveDate,
    pub source_key: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkCoverageSourceStats {
    pub source_key: String,
    pub units: i64,
    pub stats: i64,
    pub latest_period: Option<NaiveDate>,
    pub data_available: bool,
}

#[derive(Debug, Deserialize)]
pub struct NetworkFacilityDetailQuery {
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkFacilityDepthAnalyticsQuery {
    pub country: Option<String>,
    pub metric: Option<String>,
    pub as_of: Option<String>,
}

/// One gated active facility energy row with provenance and safe external URL.
/// No raw payloads, contacts, notes or PII columns exist on the source table.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkFacilityEnergy {
    pub metric: String,
    pub value: f64,
    pub unit: String,
    pub period_year: i16,
    pub provenance: String,
    pub source_key: String,
    pub source_url: Option<String>,
}

/// One gated active facility context row (grid/water/solar/wind/power-plant
/// proximity). `period_year` may be NULL in storage and stays NULL in JSON.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkFacilityContext {
    pub context_type: String,
    pub value: f64,
    pub unit: String,
    pub period_year: Option<i16>,
    pub provenance: String,
    pub source_key: String,
}

/// Gated facility detail: summary, up to 100 energy rows, up to 50 context
/// rows, deduplicated source attributions and Polish context notices.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkFacilityDetail {
    pub facility: NetworkFacilitySummary,
    pub energy: Vec<NetworkFacilityEnergy>,
    pub context: Vec<NetworkFacilityContext>,
    pub attributions: Vec<RouteAttribution>,
    pub notices: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkFacilityDepthAnalyticsResponse {
    pub generated_at: DateTime<Utc>,
    pub gated: bool,
    pub available: bool,
    pub reported_facilities: i64,
    pub energy_metrics: Vec<NetworkFacilityMetricStats>,
    pub context_metrics: Vec<NetworkFacilityMetricStats>,
    pub by_country: Vec<NetworkFacilityCountryStats>,
    pub by_source: Vec<NetworkFacilitySourceStats>,
    pub notices: Vec<String>,
}

/// Explicit metric/unit aggregate with SQL median, min/max, period_max and a
/// per-source count breakdown. No unweighted average is computed.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkFacilityMetricStats {
    pub metric: String,
    pub unit: String,
    pub count: i64,
    pub min: f64,
    pub median: f64,
    pub max: f64,
    pub period_max: Option<i16>,
    pub source_breakdown: Vec<NetworkFacilityMetricSourceBreakdown>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkFacilityMetricSourceBreakdown {
    pub source_key: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkFacilityCountryStats {
    pub country_code: String,
    pub country_name_pl: String,
    pub reported_facilities: i64,
    pub energy_values: i64,
    pub context_values: i64,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkFacilitySourceStats {
    pub source_key: String,
    pub energy_values: i64,
    pub context_values: i64,
    pub data_available: bool,
}

/// Response for `GET /api/infra/v1/network/graph/paths`: gated source-derived
/// multi-hop paths between two cities with the mandatory logical-path notice.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkPathSearchResponse {
    pub generated_at: DateTime<Utc>,
    pub gated: bool,
    pub from_city_id: i64,
    pub to_city_id: i64,
    pub max_hops: i64,
    pub logical_notice: String,
    pub paths: Vec<NetworkPath>,
}

/// One simple path (max 6 hops) built from source-gated active segments.
/// `total_length_km` is present only when every segment has a known route
/// length; `bottleneck_capacity_gbps` is present only when every segment has a
/// known route capacity (minimum capacity). No partial sums are fabricated.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkPath {
    pub hops: i64,
    pub segments: Vec<NetworkPathSegment>,
    pub total_length_km: Option<f64>,
    pub bottleneck_capacity_gbps: Option<f64>,
    pub has_approximate_segment: bool,
    pub complete_capacity: bool,
    pub source_keys: Vec<String>,
}

/// One active gated segment on a path. Route-level length/capacity/fiber pairs
/// are attached to each segment; geometry is the simplified GeoJSON LineString.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkPathSegment {
    pub segment_id: i64,
    pub route_id: i64,
    pub route_name: String,
    pub route_type: String,
    pub from_city_id: Option<i64>,
    pub from_landing_id: Option<i64>,
    pub from_name: String,
    pub to_city_id: Option<i64>,
    pub to_landing_id: Option<i64>,
    pub to_name: String,
    pub from_country_code: Option<String>,
    pub to_country_code: Option<String>,
    pub length_km: Option<f64>,
    pub capacity_gbps: Option<f64>,
    pub fiber_pairs: Option<i16>,
    pub is_approximate: bool,
    pub geometry_kind: String,
    pub geometry: Value,
}

/// Response for `GET /api/infra/v1/network/graph/resilience`: a logical
/// failure simulation over the source-gated graph (not a real outage forecast).
#[derive(Debug, Clone, Serialize)]
pub struct NetworkResilienceResponse {
    pub generated_at: DateTime<Utc>,
    pub gated: bool,
    pub removed: NetworkResilienceRemoved,
    pub before: NetworkResilienceBefore,
    pub after: NetworkResilienceAfter,
    pub affected_routes: Vec<NetworkResilienceRoute>,
    pub isolated_cities: Vec<NetworkIsolatedCity>,
    pub logical_notice: String,
}

/// The simulated failure target. `kind` is one of `CITY`, `LANDING`, `ROUTE`
/// or `COUNTRY`; `id_code` is the numeric id as text or the ISO2 country code.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkResilienceRemoved {
    pub kind: String,
    pub id_code: String,
    pub name: String,
}

/// Graph counts before the simulated failure plus the number of unordered
/// city pairs connected through the gated segment graph.
#[derive(Debug, Clone, Serialize, Default)]
pub struct NetworkResilienceBefore {
    pub routes: i64,
    pub landings: i64,
    pub connected_pairs: i64,
}

/// Counts after the simulated failure: unaffected routes/landings and the
/// number of affected routes/landings.
#[derive(Debug, Clone, Serialize, Default)]
pub struct NetworkResilienceAfter {
    pub routes: i64,
    pub landings: i64,
    pub affected_routes: i64,
    pub affected_landings: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkResilienceRoute {
    pub route_id: i64,
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkIsolatedCity {
    pub city_id: i64,
    pub city_name: String,
    pub country_code: String,
}

/// Admin network data-quality overview.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkAdminOverview {
    pub generated_at: DateTime<Utc>,
    pub sources: Vec<NetworkSourceHealth>,
    pub import_runs_recent: Vec<NetworkImportRunSummary>,
    pub conflicts_count: i64,
    pub rules_count: i64,
}

/// One network source health row with deterministic freshness metadata.
/// Internal consent evidence and secret env values are never selected.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkSourceHealth {
    pub key: String,
    pub name: String,
    pub category: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub terms_url: Option<String>,
    pub enabled: bool,
    pub license_status: String,
    pub consent_required: bool,
    pub data_freshness: String,
    pub last_success_at: Option<DateTime<Utc>>,
    pub stale_after_secs: Option<i64>,
    pub freshness_status: String,
    pub age_seconds: Option<i64>,
    pub record_count: i64,
    pub data_available: bool,
    pub notes: Option<String>,
}

/// One network import run summary with sanitized error text.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkImportRunSummary {
    pub id: i64,
    pub source_key: String,
    pub import_kind: String,
    pub dataset_name: String,
    pub dataset_version: Option<String>,
    pub file_sha256: Option<String>,
    pub record_counts: Value,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
pub struct NetworkImportRunsQuery {
    pub source: Option<String>,
    pub status: Option<String>,
    pub limit: Option<String>,
    pub offset: Option<String>,
}

/// One deterministic duplicate/conflict candidate for admin review.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkConflictCandidate {
    pub conflict_key: String,
    pub entity_type: String,
    pub reason: String,
    pub entities: Vec<NetworkConflictEntity>,
}

/// Safe public fields of one entity taking part in a conflict candidate.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkConflictEntity {
    pub entity_type: String,
    pub id: i64,
    pub name: String,
    pub country_code: Option<String>,
    pub city_name: Option<String>,
    pub location_precision: Option<String>,
    pub status: Option<String>,
    pub source_key: Option<String>,
    pub facility_type: Option<String>,
    pub route_type: Option<String>,
    pub distance_m: Option<f64>,
}

/// One persisted admin curation rule.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkCurationRule {
    pub id: i64,
    pub action: String,
    pub entity_type: String,
    pub entity_id: Option<i64>,
    pub target_id: Option<i64>,
    pub conflict_key: Option<String>,
    pub reason: String,
    pub actor_user_id: Option<Uuid>,
    pub active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Body for `POST /api/admin/network/curation`.
#[derive(Debug, Deserialize)]
pub struct NetworkCurationCreateRequest {
    pub action: String,
    pub entity_type: String,
    pub entity_id: Option<i64>,
    pub target_id: Option<i64>,
    pub conflict_key: Option<String>,
    pub reason: String,
}

/// Query for `GET /api/admin/network/export`.
#[derive(Debug, Deserialize)]
pub struct NetworkExportQuery {
    pub dataset: Option<String>,
    pub format: Option<String>,
    pub source: Option<String>,
    pub country: Option<String>,
}

/// Query for `GET /api/infra/v1/network/changes`.
#[derive(Debug, Deserialize)]
pub struct NetworkChangesQuery {
    pub entity_type: Option<String>,
    pub entity_key: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub limit: Option<String>,
    pub offset: Option<String>,
    pub as_of: Option<String>,
}

/// Query for `GET /api/v1/analytics/network/trends`.
#[derive(Debug, Deserialize)]
pub struct NetworkTrendsQuery {
    pub metric: Option<String>,
    pub entity_type: Option<String>,
    pub entity_key: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub as_of: Option<String>,
}

/// One source-gated network change event with sanitized safe JSON snapshots.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkChangeEventSummary {
    pub id: i64,
    pub entity_type: String,
    pub entity_id: i64,
    pub entity_key: Option<String>,
    pub source_key: String,
    pub change_kind: String,
    pub changed_fields: Vec<String>,
    pub before: Value,
    pub after: Value,
    pub snapshot_date: NaiveDate,
    pub created_at: DateTime<Utc>,
}

/// Source-gated network trend analytics response.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkTrendsResponse {
    pub generated_at: DateTime<Utc>,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub metrics: Vec<NetworkTrendSeries>,
    pub available: bool,
    pub gated: bool,
    pub notices: Vec<String>,
}

/// One trend series with its explicit unit and period-ascending points.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkTrendSeries {
    pub metric: String,
    pub entity_type: String,
    pub entity_key: String,
    pub unit: String,
    pub points: Vec<NetworkTrendPoint>,
}

/// One dated trend point.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkTrendPoint {
    pub period_date: NaiveDate,
    pub value: f64,
}

/// Body for `POST /api/infra/v1/network/watchlist`.
///
/// Fields are optional strings so semantic validation consistently returns
/// `400 bad_request` envelopes instead of extractor-specific errors.
#[derive(Debug, Deserialize)]
pub struct NetworkWatchlistCreateRequest {
    #[serde(default)]
    pub watchdog_id: Option<String>,
    #[serde(default)]
    pub entity_type: Option<String>,
    #[serde(default)]
    pub entity_key: Option<String>,
    #[serde(default)]
    pub change_filter: Option<String>,
}

/// One active user watchlist entry (never includes user or channel secrets).
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NetworkWatchlistItem {
    pub id: i64,
    pub watchdog_id: Uuid,
    pub entity_type: String,
    pub entity_key: String,
    pub change_filter: String,
    pub active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
