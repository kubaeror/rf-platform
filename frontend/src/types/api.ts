/**
 * Wire models returned by the Step 4 Rust API.
 *
 * Field names deliberately mirror the snake_case JSON payloads; do not rename
 * them to camelCase without changing the backend contract.
 */

import type {
  BBox,
  Feature,
  FeatureCollection,
  Geometry,
  MultiPolygon,
  LineString,
  Polygon,
} from 'geojson'

export type Role = 'admin' | 'user'

export type Audibility = 'AUDIBLE' | 'MARGINAL' | 'OUT_OF_RANGE'

export interface AuthUser {
  id: string
  username: string
  role: Role
}

export interface MeResponse {
  user: AuthUser
}

export interface LoginResponse {
  user: {
    username: string
    role: Role
  }
}

export interface UserSummary {
  id: string
  username: string
  role: Role
  is_active: boolean
  last_login_at: string | null
  created_at: string
}

export interface UserResponse {
  user: UserSummary
}

export interface UsersResponse {
  users: UserSummary[]
  total: number
}

/** Allowlisted orderings of the admin worker catalog. */
export type WorkerSort =
  | 'worker'
  | 'category'
  | 'data_category'
  | 'kind'
  | 'status'
  | 'last_success_at'
  | 'items_seen'
  | 'priority'
  | 'expected_interval_secs'
  | 'items_changed'

/**
 * One catalog worker joined with its latest heartbeat, plus derived freshness
 * and health. Heartbeat-only workers use the `UNCATEGORIZED` fallback.
 */
export interface WorkerStatus {
  worker: string
  source_key: string | null
  source_name: string | null
  category: string
  data_category: string
  worker_kind: string
  fetch_mode: string
  deployment_kind: string
  health_mode: string
  /** Sensitive query keys and URL userinfo are stripped by the API. */
  endpoint: string | null
  schedule: string | null
  priority: number
  enabled: boolean
  needs_network: boolean
  needs_secrets: boolean
  secret_env_prefix: string | null
  retention_days: number | null
  status: string
  expected_interval_secs: number
  last_started_at: string | null
  last_finished_at: string | null
  last_success_at: string | null
  last_error: string | null
  items_seen: number
  items_changed: number
  age_seconds: number | null
  /** `null` when the worker has no declared cadence, so health is unknown. */
  healthy: boolean | null
  /** `false` for a catalog row that has never written a heartbeat. */
  has_run: boolean
  /** `false` for a heartbeat-only row with no `worker_catalog` entry. */
  has_catalog: boolean
}

export interface WorkersResponse {
  workers: WorkerStatus[]
}

/** One recorded worker run from `worker_runs`. */
export interface WorkerRunSummary {
  id: number
  worker: string
  started_at: string
  finished_at: string | null
  status: string
  items_seen: number
  items_changed: number
  error: string | null
}

/** A catalog worker plus its newest recorded runs. */
export interface WorkerDetailResponse {
  worker: WorkerStatus
  runs: WorkerRunSummary[]
}

export interface GeoPoint {
  lat: number
  lon: number
}

export interface StationSummary {
  id: string
  station_name: string | null
  callsign: string | null
  station_kind: string
  network_type: string | null
  source_type: string
  status: string
  location: GeoPoint | null
  location_name: string | null
  location_precision: string
  valid_to: string | null
  data_quality: string
}

export interface ChannelSummary {
  channel_key: string
  freq_tx_hz: number
  freq_rx_hz: number | null
  bandwidth_hz: number | null
  emission_code: string | null
  modulation: string
  is_digital: boolean | null
  erp_dbw: number | null
  erp_watts: number | null
  eirp_dbm: number | null
  antenna_height_agl: number | null
  azimuth_deg: number | null
  elevation_deg: number | null
  antenna_gain_db: number | null
  polarization: string | null
  channel_role: string
  status: string
  valid_from: string | null
  valid_to: string | null
}

export interface SourceSummary {
  source_type: string
  source_record_id: string | null
  source_dataset: string | null
  source_file: string | null
  source_url: string | null
  source_license: string | null
  retrieved_at: string | null
}

export interface StationDetail extends StationSummary {
  permit_number: string | null
  permit_status: string | null
  operator_name: string | null
  teryt_code: string | null
  coverage_radius_km: number | null
  point_b_location: GeoPoint | null
  link_group_key: string | null
  link_length_km: number | null
  link_bearing_deg: number | null
  first_seen_snapshot: string | null
  last_seen_snapshot: string | null
  channels: ChannelSummary[]
  sources: SourceSummary[]
}

export interface HistoryItem {
  id: number
  snapshot_date: string
  action: string
  diff: Record<string, unknown>
  created_at: string
}

/** One current external feature near a UKE station. */
export interface NearbyItem {
  id: string
  name: string | null
  distance_m: number
  source_url: string | null
  license: string | null
  attribution: string | null
  precision: string | null
  range_m: number | null
  samples: number | null
}

/** One external source group inside the nearby radius. */
export interface NearbyGroup {
  kind: string
  source: string
  license: string
  attribution: string
  /** Pre-cap group total. */
  count: number
  truncated: boolean
  items: NearbyItem[]
}

/** Current nearby cross-reference for one UKE station. */
export interface NearbyResponse {
  station_id: string
  radius_m: number
  station_location: GeoPoint | null
  groups: NearbyGroup[]
}

export interface Page<T> {
  items: T[]
  total: number
  limit: number
  offset: number
}

/** Current-state UKE coverage aggregate from `/api/v1/analytics/coverage`. */
export interface CoverageResponse {
  generated_at: string
  totals: CoverageTotals
  by_source: SourceCoverage[]
  by_band: BandCoverage[]
  by_operator: OperatorCoverage[]
  by_region: RegionCoverage[]
  quality: QualityCoverage
  freshness: SourceFreshness[]
}

export interface CoverageTotals {
  stations: number
  geolocated: number
  channels: number
  operators: number
  sources: number
}

export interface SourceCoverage {
  source: string
  stations: number
  geolocated: number
  channels: number
}

export interface BandCoverage {
  band: string
  stations: number
  channels: number
}

export interface OperatorCoverage {
  operator: string
  stations: number
  channels: number
}

export interface RegionCoverage {
  teryt_code: string | null
  name: string
  stations: number
  geolocated: number
}

export interface QualityCoverage {
  missing_location: number
  missing_operator: number
  unknown_quality: number
  stale_sources: number
}

export interface SourceFreshness {
  source: string
  data_freshness: string
  last_success_at: string | null
  stale: boolean
}

/** One monthly point from `/api/v1/analytics/coverage/trends`. */
export interface CoverageTrendPoint {
  /** Calendar month formatted as `YYYY-MM`. */
  month: string
  /** Snapshot date selected inside that month (`YYYY-MM-DD`). */
  snapshot_date: string
  stations: number
  geolocated: number
  channels: number
}

/** Monthly historical coverage counts from `/analytics/coverage/trends`. */
export interface CoverageTrendsResponse {
  generated_at: string
  points: CoverageTrendPoint[]
}

export type GeoPosition = [number, number]

export interface PolygonGeometry {
  type: 'Polygon'
  coordinates: GeoPosition[][]
}

export interface MultiPolygonGeometry {
  type: 'MultiPolygon'
  coordinates: GeoPosition[][][]
}

export type ChoroplethGeometry = PolygonGeometry | MultiPolygonGeometry

/** One voivodeship or county feature from `/analytics/coverage/regions`. */
export interface RegionChoroplethFeature {
  teryt_code: string
  name: string
  stations: number
  geolocated: number
  channels: number
  geometry: ChoroplethGeometry
}

/** Voivodeship (level 1) or county (level 2) choropleth features. */
export interface RegionChoroplethResponse {
  generated_at: string
  level: 1 | 2
  features: RegionChoroplethFeature[]
}

/** Derived BTS analytics snapshot from `/api/v1/analytics/bts`. */
export interface BtsAnalyticsResponse {
  generated_at: string
  gated: boolean
  totals: BtsAnalyticsTotals
  by_operator: BtsOperatorAnalytics[]
  by_match_state: BtsMatchStateAnalytics[]
  by_member_source: BtsMemberSourceAnalytics[]
  by_location_precision: BtsLocationPrecisionAnalytics[]
  freshness: SourceFreshness | null
}

export interface BtsAnalyticsTotals {
  sites: number
  matched: number
  uke_only: number
  opencellid_only: number
  ambiguous: number
  uke_permits: number
  opencellid_cells: number
}

export interface BtsOperatorAnalytics {
  operator_key: string
  operator_name: string | null
  sites: number
  matched: number
}

export interface BtsMatchStateAnalytics {
  match_state: string
  sites: number
}

export interface BtsMemberSourceAnalytics {
  source_key: string
  members: number
}

export interface BtsLocationPrecisionAnalytics {
  location_precision: string
  sites: number
}

export interface ScanItem {
  station: StationSummary
  channel: ChannelSummary
  distance_km: number
  bearing_deg: number
  eirp_dbm: number
  path_loss_db: number
  received_power_dbm: number
  audibility: Audibility
}

export interface LosResponse {
  station_id: string
  channel_id: number | null
  distance_km: number
  bearing_deg: number
  eirp_dbm: number
  path_loss_db: number
  received_power_dbm: number
  audibility: Audibility
  curvature_drop_m: number
  fresnel_radius_m: number
  los_clear: boolean
}

export type IngestPhase = 'DOWNLOAD' | 'PARSE' | 'WRITE' | 'DONE'

/** Direction used by list endpoints that expose an explicit `order` parameter. */
export type SortDirection = 'asc' | 'desc'

/** Allowlisted orderings of the admin ingest-run history. */
export type IngestRunSort =
  | 'started_at'
  | 'source_type'
  | 'status'
  | 'rows_read'

export interface IngestRunSummary {
  id: number
  source_type: string
  dataset_id: string | null
  snapshot_date: string | null
  status: string
  phase: IngestPhase
  rows_read: number
  rows_skipped: number | null
  rows_deduplicated: number | null
  rows_total: number | null
  rows_processed: number
  rows_inserted: number
  rows_updated: number
  rows_expired: number
  error: string | null
  started_at: string
  finished_at: string | null
  last_progress_at: string
}

/** Allowlisted orderings of the station list. */
export type StationSort =
  | 'name'
  | 'name_desc'
  | 'status'
  | 'source_type'
  | 'kind'
  | 'valid_to'

export interface StationListParams {
  bbox?: string
  q?: string
  kind?: string
  status?: string
  source_type?: string
  sort?: StationSort
  as_of?: string
  limit?: number
  offset?: number
}

export interface ScanParams {
  lat: number
  lon: number
  radius_km?: number
  freq_min_hz?: number
  freq_max_hz?: number
  modulation?: string
  status?: string
  source_type?: string
  as_of?: string
  sensitivity_dbm?: number
  gain_dbi?: number
  loss_db?: number
  limit?: number
  offset?: number
}

export interface ChirpParams {
  bbox?: string
  station_ids?: string
  freq_min_hz?: number
  freq_max_hz?: number
  as_of?: string
  limit?: number
  lat?: number
  lon?: number
  radius_km?: number
  modulation?: string
  status?: string
  source_type?: string
}

export interface LosParams {
  station_id: string
  channel_key: string
  lat: number
  lon: number
  target_height_m: number
  sensitivity_dbm?: number
  gain_dbi?: number
  loss_db?: number
  as_of?: string
}

/** Current state of a BrandMeister or FM Poland repeater/hotspot. */
export interface LiveRepeaterSummary {
  id: string
  source_type: string
  source_id: string
  callsign: string | null
  name: string | null
  repeater_kind: string
  location: GeoPoint | null
  location_name: string | null
  freq_tx_hz: number | null
  freq_rx_hz: number | null
  color_code: number | null
  ctcss_tenths_hz: number | null
  mode: string | null
  status: string
  last_seen_at: string | null
  updated_at: string
}

/** A live repeater plus its descriptive fields. */
export interface LiveRepeaterDetail extends LiveRepeaterSummary {
  description: string | null
  website: string | null
  first_seen_at: string
  last_changed_at: string | null
}

/** Current state of one live radiosonde. */
export interface LiveSondeSummary {
  serial: string
  sonde_type: string | null
  manufacturer: string | null
  frequency_hz: number | null
  status: string
  latest_position: GeoPoint | null
  latest_alt_m: number | null
  latest_vel_v_mps: number | null
  latest_vel_h_mps: number | null
  latest_heading_deg: number | null
  last_seen_at: string | null
}

/** One `sonde_positions` track point. */
export interface SondePosition {
  observed_at: string
  location: GeoPoint | null
  alt_m: number | null
  vel_v_mps: number | null
  vel_h_mps: number | null
  heading_deg: number | null
  temperature_c: number | null
  humidity_pct: number | null
  pressure_hpa: number | null
  snr_db: number | null
}

/** A live radiosonde plus its recent track. */
export interface LiveSondeDetail extends LiveSondeSummary {
  positions: SondePosition[]
}

/** APRS symbol table identifier and code. */
export interface AprsSymbol {
  table: string
  code: string
}

/** One current APRS station as returned by the list endpoint. */
export interface LiveAprsSummary {
  callsign: string
  base_callsign: string
  ssid: string | null
  packet_type: string
  position: GeoPoint | null
  altitude_m: number | null
  speed_kmh: number | null
  course_deg: number | null
  symbol: AprsSymbol | null
  comment: string | null
  weather: Record<string, number | null> | null
  telemetry: Record<string, unknown> | null
  last_seen_at: string
  confidence: string
  attribution: string
}

/** One current APRS station plus its first-seen/provenance fields. */
export interface LiveAprsDetail extends LiveAprsSummary {
  observed_at: string | null
  first_seen_at: string
  packet_count: number
  license: string
}

/** One curated WebSDR receiver. */
export interface WebSdrSummary {
  id: string
  name: string
  url: string
  location: GeoPoint | null
  location_name: string | null
  bands: string | null
  bands_hz: number[][] | null
  sdr_type: string
  status: string
  users: number | null
  users_max: number | null
  ext_api: number | null
  last_checked_at: string | null
  last_online_at: string | null
  attribution: string | null
  stale: boolean
}

/** One receiver in the admin list, including inactive receivers. */
export interface AdminWebSdrSummary {
  id: string
  name: string
  url: string
  location: GeoPoint | null
  location_name: string | null
  bands: string | null
  bands_hz: number[][] | null
  sdr_type: string
  status: string
  users: number | null
  users_max: number | null
  ext_api: number | null
  source: string
  attribution: string | null
  last_imported_at: string | null
  health_fail_count: number
  last_error: string | null
  notes: string | null
  is_active: boolean
  last_checked_at: string | null
  last_online_at: string | null
}

export interface WebSdrsResponse {
  receivers: AdminWebSdrSummary[]
}

export interface WebSdrCreateInput {
  name: string
  url: string
  lat?: number
  lon?: number
  location_name?: string
  bands?: string
  notes?: string
}

export interface WebSdrUpdateInput {
  name?: string
  url?: string
  lat?: number | null
  lon?: number | null
  location_name?: string | null
  bands?: string | null
  notes?: string | null
  is_active?: boolean
}

/** One current Meshtastic or MeshCore node. */
export interface MeshNodeSummary {
  id: number
  source: 'MESHTASTIC' | 'MESHCORE'
  node_id: string
  node_id_native: string | null
  long_name: string | null
  short_name: string | null
  role: string | null
  hardware: string | null
  firmware: string | null
  region: string | null
  modem_preset: string | null
  radio_params: Record<string, number> | null
  lat: number | null
  lon: number | null
  altitude_m: number | null
  precision_bits: number | null
  battery_pct: number | null
  voltage_v: number | null
  snr: number | null
  rssi: number | null
  hops: number | null
  last_seen_at: string
  first_seen_at: string
  confidence: number
  license: string
  attribution: string
}

/** A mesh node plus source-position provenance. */
export interface MeshNodeDetail extends MeshNodeSummary {
  last_position_at: string | null
  source_updated_at: string | null
  updated_at: string
}

export interface MeshNodeParams {
  source?: string
  role?: string
  q?: string
  bbox?: string
  limit?: number
  offset?: number
}

/** Visible mesh counts in the live summary. */
export interface MeshNodesSummary {
  total: number
  meshtastic: number
  meshcore: number
}

/** One local mesh opt-out in the admin view. */
export interface MeshOptoutSummary {
  id: number
  source: string
  node_id: string
  reason: string | null
  requested_at: string
  status: 'ACTIVE' | 'REVOKED'
  revoked_at: string | null
  revoked_by: string | null
  revoked_by_username: string | null
  evidence_url: string | null
  notes: string | null
  created_by: string | null
  created_by_username: string | null
  created_at: string
}

export interface MeshOptoutsResponse {
  optouts: MeshOptoutSummary[]
}

/** Counts and freshness timestamps for the live feeds. */
export interface LiveSummary {
  repeaters: number
  sondes: number
  web_sdrs: number
  mesh_nodes: MeshNodesSummary
  last_repeater_update: string | null
  last_sonde_update: string | null
  last_web_sdr_check: string | null
}

export interface LiveRepeaterParams {
  bbox?: string
  q?: string
  source_type?: string
  status?: string
  limit?: number
  offset?: number
}

export interface LiveSondeParams {
  bbox?: string
  q?: string
  status?: string
  limit?: number
  offset?: number
}

export interface LiveAprsParams {
  bbox?: string
  q?: string
  packet_type?: string
  since?: number
  limit?: number
  offset?: number
}

export interface WebSdrParams {
  bbox?: string
  status?: string
  sdr_type?: string
  limit?: number
  offset?: number
}

export type WatchdogChannelType = 'DISCORD_WEBHOOK' | 'TELEGRAM' | 'WEBPUSH'

export type WatchdogEventType =
  | 'STATION_NEW'
  | 'STATION_CHANGED'
  | 'STATION_EXPIRED'
  | 'CHANNEL_NEW'
  | 'CHANNEL_CHANGED'
  | 'CHANNEL_EXPIRED'
  | 'REPEATER_NEW'
  | 'REPEATER_CHANGED'
  | 'REPEATER_STATUS'
  | 'BTS_NEW'
  | 'BTS_CHANGED'
  | 'BTS_MATCH_CHANGED'
  | 'BTS_EXPIRED'
  | 'SATELLITE_PASS'

/** One watchdog owned by the current user. */
export interface WatchdogSummary {
  id: string
  name: string
  channel_type: string
  target_endpoint: string | null
  target_masked: boolean
  center: GeoPoint | null
  radius_meters: number | null
  teryt_code: string | null
  station_id: string | null
  station_name: string | null
  bts_site_key: string | null
  bts_operator_key: string | null
  satellite_norad_id: number | null
  satellite_name: string | null
  satellite_min_elevation_deg: number
  satellite_notify_before_min: number
  freq_min_hz: number | null
  freq_max_hz: number | null
  event_types: string[]
  is_active: boolean
  quiet_hours_start_min: number | null
  quiet_hours_end_min: number | null
  quiet_hours_timezone: string
  digest_enabled: boolean
  digest_hour: number
  last_digest_at: string | null
  last_fired_at: string | null
  created_at: string
  updated_at: string
}

export interface WatchdogCreateInput {
  name: string
  channel_type: WatchdogChannelType
  target_endpoint: string
  center: GeoPoint | null
  radius_meters: number | null
  teryt_code: string | null
  station_id: string | null
  bts_site_key: string | null
  satellite_norad_id?: number | null
  satellite_min_elevation_deg?: number
  satellite_notify_before_min?: number
  freq_min_hz: number | null
  freq_max_hz: number | null
  event_types: WatchdogEventType[]
  is_active: boolean
  quiet_hours_start_min: number | null
  quiet_hours_end_min: number | null
  quiet_hours_timezone: string
  digest_enabled: boolean
  digest_hour: number
}

/**
 * A partial watchdog update. Explicit `null` clears a nullable filter; an
 * omitted key leaves the stored value unchanged.
 */
export interface WatchdogUpdateInput {
  name?: string
  channel_type?: WatchdogChannelType
  target_endpoint?: string
  center?: GeoPoint | null
  radius_meters?: number | null
  teryt_code?: string | null
  station_id?: string | null
  bts_site_key?: string | null
  satellite_norad_id?: number | null
  satellite_min_elevation_deg?: number
  satellite_notify_before_min?: number
  freq_min_hz?: number | null
  freq_max_hz?: number | null
  event_types?: WatchdogEventType[]
  is_active?: boolean
  quiet_hours_start_min?: number | null
  quiet_hours_end_min?: number | null
  quiet_hours_timezone?: string
  digest_enabled?: boolean
  digest_hour?: number
}

/** WebPush availability and public VAPID key exposed to signed-in clients. */
export interface PushConfigResponse {
  enabled: boolean
  vapid_public_key: string | null
}

/** One safe WebPush subscription summary; full endpoint/keys are never sent. */
export interface PushSubscriptionSummary {
  id: string
  endpoint_host: string
  created_at: string
  last_success_at: string | null
  last_failure_at: string | null
  failure_count: number
}

export interface PushSubscriptionsResponse {
  items: PushSubscriptionSummary[]
}

/** One row from the alert outbox as exposed to its owner or an admin. */
export interface AlertEventSummary {
  id: string
  watchdog_id: string
  user_id: string
  event_type: string
  entity_type: string
  entity_id: string
  title: string
  body: string
  status: string
  attempts: number
  sent_at: string | null
  error: string | null
  created_at: string
}

/**
 * One public SSE alert frame from `/api/v1/events/stream`. Deliberately omits
 * `user_id`, `body`, `payload`, `dedupe_key`, and watchdog endpoints.
 */
export interface AlertStreamEvent {
  id: string
  watchdog_id: string
  event_type: string
  entity_type: string
  entity_id: string
  status: string
  title: string
  created_at: string
}

/** Status of the rotating per-user Atom alert feed token (never the token). */
export interface WatchdogFeedTokenStatus {
  enabled: boolean
  created_at: string | null
  last_used_at: string | null
}

/** One-time response from creating or rotating the Atom feed token. */
export interface WatchdogFeedTokenCreated {
  token: string
  feed_path: string
  created_at: string
}

export type WatchdogsResponse = Page<WatchdogSummary>

export type AlertEventsResponse = Page<AlertEventSummary>

/** One append-only admin audit row from `GET /api/v1/admin/audit`. */
export interface AdminAuditEntry {
  id: number
  actor_user_id: string | null
  actor_username: string
  action: string
  target_type: string
  target_id: string | null
  /** `SUCCESS`, `DENIED`, or `ERROR`; rendered through Polish labels. */
  outcome: string
  /** Small JSON object stored by the API (never HTML). */
  detail: unknown
  source_ip: string | null
  created_at: string
}

export type AdminAuditResponse = Page<AdminAuditEntry>

/** One API request log row from `GET /api/v1/admin/request-log`. */
export interface RequestLogEntry {
  id: number
  created_at: string
  user_id: string | null
  username: string | null
  method: string
  route: string
  query: string | null
  query_keys: string[]
  status: number
  duration_ms: number
  response_bytes: number | null
  source_ip: string | null
  user_agent: string | null
}

export type RequestLogResponse = Page<RequestLogEntry>

/** Applied filters echoed in JSON log exports. */
export interface RequestLogExportFilters {
  username: string | null
  method: string | null
  route: string | null
  status: number | null
  from: string | null
  to: string | null
}

/** JSON payload of `GET /api/v1/admin/request-log/export?format=json`. */
export interface RequestLogExportResponse {
  generated_at: string
  filters: RequestLogExportFilters
  row_count: number
  limit: number
  truncated: boolean
  items: RequestLogEntry[]
}

/**
 * One telecom-operator register entry. `services` and `networks` are opaque
 * JSONB arrays in the source and must be rendered without assuming a shape.
 */
export interface ExternalOperator {
  id: string
  source: string
  external_id: string
  name: string
  nip: string | null
  legal_form: string | null
  region: string | null
  status: string | null
  services: unknown
  networks: unknown
  website: string | null
  entry_date: string | null
  removal_date: string | null
  license: string | null
  attribution: string | null
  confidence: string | null
  fetched_at: string
}

export type ExternalOperatorsResponse = Page<ExternalOperator>

/** One unlicensed-equipment register entry as returned by the list endpoint. */
export interface Equipment {
  id: string
  source: string
  external_id: string
  entity_name: string
  entity_address: string | null
  legal_form: string | null
  status: string | null
  decision_text: string | null
  application_no: string | null
  entry_date: string | null
  planned_use_start_date: string | null
  station_count: number
  license: string | null
  attribution: string | null
  confidence: string
  fetched_at: string
}

export type EquipmentResponse = Page<Equipment>

/** One `Warunki wykorzystania` station row attached to an equipment entry. */
export interface EquipmentStation {
  id: number
  station_id: string | null
  station_name: string | null
  city: string | null
  street: string | null
  house_no: string | null
  system_type: string | null
  cell_type: string | null
  erp: number | null
  latitude: number | null
  longitude: number | null
  frequency_specs: unknown
  equipment: unknown
}

/** One equipment entry plus up to 500 station conditions. */
export interface EquipmentDetail {
  equipment: Equipment
  stations: EquipmentStation[]
}

/**
 * One numbering-plan row. `number_raw` is returned verbatim; the UI must never
 * reformat it, so leading zeroes and range syntax such as `12(5,7)` survive.
 */
export interface NumberingPlan {
  id: number
  source: string
  external_id: string
  category: string
  number_raw: string
  number_prefix: string | null
  number_pattern: string | null
  number_kind: string | null
  provider_id: string | null
  provider_name: string | null
  zone_ab: string | null
  zone_name: string | null
  zone_symbol: string | null
  numbering_area: string | null
  number_type: string | null
  service_code: string | null
  service_description: string | null
  service_entity: string | null
  network: string | null
  location: string | null
  date_added: string | null
  date_deleted: string | null
  modified_at: string | null
  license: string | null
  attribution: string | null
  confidence: string
}

export type NumberingPlansResponse = Page<NumberingPlan>

/**
 * One CelesTrak/SatNOGS satellite catalog row. `categories` contains CelesTrak
 * group memberships; positions are not part of C4.
 */
export interface SatelliteSummary {
  id: string
  norad_cat_id: number
  name: string
  alt_names: string | null
  status: string
  categories: string[]
  tle_epoch: string | null
  tle_age_hours: number | null
  active_transponder_count: number
  has_transponders: boolean
}

export type SatellitesResponse = Page<SatelliteSummary>

/**
 * One visible Packet Broker Mapper gateway. `source_updated_at` is the source
 * registry update time, not a last-seen time. Owner/contact/raw fields are not
 * part of the API contract.
 */
export interface LorawanGateway {
  id: number
  source: string
  external_id: string
  net_id: string
  tenant_id: string
  gateway_id: string
  eui: string | null
  cluster_id: string | null
  lat: number
  lon: number
  altitude_m: number | null
  altitude_known: boolean
  accuracy_m: number | null
  online: boolean | null
  antenna_placement: string | null
  antenna_count: number | null
  fine_timestamps: boolean | null
  frequency_plan: string | null
  frequency_plan_source: string
  source_updated_at: string
  first_seen_at: string
  last_synced_at: string
  license: string | null
  attribution: string
  confidence: string
}

/**
 * One list row: the representative registration plus its physical-gateway
 * group metadata. The detail endpoint intentionally returns the bare
 * `LorawanGateway` shape without these grouping fields.
 */
export interface LorawanGatewayGroup extends LorawanGateway {
  registration_count: number
  registration_ids: string[]
}

export type LorawanGatewaysResponse = Page<LorawanGatewayGroup>

export interface LorawanGatewayParams {
  q?: string
  bbox?: string
  online?: boolean
  tenant?: string
  placement?: string
  limit?: number
  offset?: number
}

/**
 * GIOŚ source metadata returned alongside the air-quality summary. The
 * environment API is current-only; `stale` is derived from the latest AQI
 * observation and the source's `stale_after_secs`.
 */
export interface EnvironmentSource {
  key: string
  name: string
  license: string | null
  attribution: string | null
  terms_url: string | null
  data_freshness: string
  enabled: boolean
  license_status: string
  refresh_interval_secs: number | null
  stale_after_secs: number | null
  last_success_at: string | null
  last_attempt_at: string | null
  last_error: string | null
  stale: boolean
}

/** Aggregate air-quality state for the current hourly GIOŚ sweep. */
export interface AirQualitySummary {
  source_key: string
  generated_at: string
  station_count: number
  station_with_aqi_count: number
  worst_aqi: number | null
  worst_category: string | null
  mean_aqi: number | null
  as_of: string | null
  stale: boolean
  source: EnvironmentSource | null
}

/**
 * One air-quality station with its current overall AQI. Partial data is
 * normal: a station without an overall index has null `aqi`/`category` and
 * `stale` true even when sub-indices exist.
 */
export interface AirQualityStation {
  id: string
  source_key: string
  external_id: string
  name: string
  city: string | null
  voivodeship: string | null
  lat: number | null
  lon: number | null
  location_precision: string
  license: string | null
  attribution: string | null
  aqi: number | null
  category: string | null
  observed_at: string | null
  stale: boolean
}

/** One latest `env_current` row: the overall AQI or a pollutant sub-index. */
export interface AirQualityCurrent {
  variable: string
  value: number | null
  unit: string
  observed_at: string | null
  fetched_at: string
  quality: string
  category: string | null
  critical: string | null
}

export interface AirQualityStationDetail {
  station: AirQualityStation
  current: AirQualityCurrent[]
}

export type AirQualityStationsResponse = Page<AirQualityStation>

export interface AirQualityStationsParams {
  bbox?: string
  q?: string
  aqi?: number
  limit?: number
  offset?: number
}

/**
 * UKE broadcast source metadata. The broadcast API is current-only and derives
 * `stale` from the latest snapshot plus the source's `stale_after_secs`.
 */
export interface BroadcastSource {
  key: string
  name: string
  license: string | null
  attribution: string | null
  terms_url: string | null
  data_freshness: string
  enabled: boolean
  license_status: string
  refresh_interval_secs: number | null
  stale_after_secs: number | null
  last_success_at: string | null
  last_attempt_at: string | null
  last_error: string | null
  stale: boolean
}

/** Aggregate broadcast network/multiplex/site and current-transmitter counts. */
export interface BroadcastSummary {
  service: string
  source_key: string
  generated_at: string
  network_count: number
  multiplex_count: number
  site_count: number
  transmitter_count: number
  as_of: string | null
  stale: boolean
  source: BroadcastSource | null
}

/** Backwards-compatible DAB alias; the API shape is service-neutral. */
export type BroadcastDabSummary = BroadcastSummary

/** One broadcast network (multiplex brand) with current site/transmitter counts. */
export interface BroadcastNetwork {
  id: number
  key: string
  label: string
  standard: string
  scope: string
  operator: string | null
  is_experimental: boolean
  multiplex_count: number
  site_count: number
  transmitter_count: number
  first_seen: string
  last_seen: string
}

export type BroadcastNetworksResponse = Page<BroadcastNetwork>

/**
 * One physical broadcast site. `networks` and `blocks` are presentation
 * summaries of the current transmitters; a block layer is not an ensemble.
 */
export interface BroadcastSite {
  id: number
  source_key: string
  external_id: string
  name: string
  city: string | null
  address: string | null
  voivodeship: string | null
  site_type: string | null
  height_amsl_m: number | null
  lat: number | null
  lon: number | null
  transmitter_count: number
  networks: string[]
  blocks: string[]
  license: string | null
  attribution: string | null
}

/** One current UKE transmitter permit, joined to its site/network/multiplex. */
export interface BroadcastTransmitter {
  id: number
  site_id: number
  site_external_id: string
  site_name: string
  network: {
    id: number
    key: string
    label: string
  }
  multiplex_id: number
  multiplex_key: string
  block: string
  frequency_hz: number
  bandwidth_hz: number
  decision_number: string
  decision_date: string | null
  permit_status: string
  is_experimental: boolean
  is_current: boolean
  erp_watts: number | null
  erp_dbw: number | null
  antenna_height_agl_m: number | null
  site_height_amsl_m: number | null
  polarization: string | null
  antenna_type: string | null
  antenna_configuration: string | null
  radiation_pattern: unknown
  system: string
  valid_from: string | null
  valid_to: string | null
  first_seen: string
  last_seen: string
}

export interface BroadcastSiteDetail {
  site: BroadcastSite
  transmitters: BroadcastTransmitter[]
}

export type BroadcastSitesResponse = Page<BroadcastSite>

export interface BroadcastSitesParams {
  q?: string
  bbox?: string
  voivodeship?: string
  network?: string
  limit?: number
  offset?: number
}

export interface BroadcastNetworksParams {
  q?: string
  scope?: string
  limit?: number
  offset?: number
}

/**
 * Phase C8a amateur-network catalogue. `enabled` is the effective gate:
 * network enabled AND source enabled AND licence approved. DVRef therefore
 * appears as a pending, disabled network and never as data.
 */
export interface AmateurNetwork {
  network_id: string
  name: string
  mode: string
  operator: string | null
  homepage: string | null
  source_key: string
  license: string | null
  attribution: string | null
  terms_url: string | null
  auth_mode: string
  enabled: boolean
  license_status: string
  data_freshness: string
  last_success_at: string | null
  stale: boolean
  node_count: number
  talkgroup_count: number
  reflector_count: number
}

/** One BrandMeister talkgroup; the internal `raw` payload is never exposed. */
export interface AmateurTalkgroup {
  id: number
  network_id: string
  network_name: string
  tgid: number
  name: string
  description: string | null
  country_code: string | null
  language: string | null
  timeslot: number | null
  bridge: string | null
  external_id: string
  source_key: string
  license: string | null
  attribution: string | null
  fetched_at: string
}

/** One PZK/AllStar node; AllStar publishes no coordinates or frequencies. */
export interface AmateurNode {
  id: number
  network_id: string
  network_name: string
  external_id: string
  callsign: string | null
  name: string | null
  modes: string[]
  freq_hz: number | null
  offset_hz: number | null
  color_code: number | null
  ran: number | null
  nac: number | null
  lat: number | null
  lon: number | null
  location_text: string | null
  country_code: string | null
  status: string | null
  last_seen_at: string | null
  source_key: string
  license: string | null
  attribution: string | null
  confidence: string
  fetched_at: string
}

export type AmateurTalkgroupsResponse = Page<AmateurTalkgroup>
export type AmateurNodesResponse = Page<AmateurNode>
export type AmateurReflectorsResponse = Page<AmateurReflector>
export type AmateurNetworksResponse = Page<AmateurNetwork>

export interface AmateurTalkgroupsParams {
  network?: string
  q?: string
  limit?: number
  offset?: number
}

export interface AmateurNodesParams {
  network?: string
  mode?: string
  bbox?: string
  q?: string
  status?: string
  country?: string
  limit?: number
  offset?: number
}

export interface AmateurReflectorsParams {
  network?: string
  q?: string
  country?: string
  limit?: number
  offset?: number
}

export interface AmateurNetworksParams {
  country?: string
  limit?: number
  offset?: number
}

/** One M17 reflector; the pending DVRef source returns no rows. */
export interface AmateurReflector {
  id: number
  network_id: string
  network_name: string
  external_id: string
  designator: string | null
  name: string | null
  modules: string[]
  host: string | null
  port: number | null
  country_code: string | null
  sponsor: string | null
  last_verified_at: string | null
  source_key: string
  license: string | null
  attribution: string | null
  fetched_at: string
}

/** One non-withdrawn SatNOGS transmitter, transceiver, or transponder. */
export interface SatelliteTransponder {
  id: string
  description: string
  transmitter_type: string
  mode: string | null
  mode_id: number | null
  uplink_low_hz: number | null
  uplink_high_hz: number | null
  downlink_low_hz: number | null
  downlink_high_hz: number | null
  baud: number | null
  invert: boolean
  status: string
  service: string | null
  frequency_violation: boolean
  unconfirmed: boolean
  license: string
  attribution: string
  citation: string | null
  updated_at: string | null
}

/** One satellite plus its metadata and current transponders. */
export interface SatelliteDetail {
  id: string
  norad_cat_id: number
  name: string
  alt_names: string | null
  status: string
  categories: string[]
  launched: string | null
  decayed: string | null
  operator: string | null
  countries: string | null
  website: string | null
  tle_epoch: string | null
  tle_age_hours: number | null
  tle_license: string | null
  tle_attribution: string | null
  metadata_license: string | null
  metadata_attribution: string | null
  transponders: SatelliteTransponder[]
}

/** One predicted SGP4 pass above the observer's minimum elevation. */
export interface SatellitePass {
  aos_at: string
  los_at: string
  max_elevation_at: string
  max_elevation_deg: number
  aos_azimuth_deg: number
  los_azimuth_deg: number
  max_azimuth_deg: number
  duration_secs: number
}

/** SGP4 pass predictions for one satellite and observer window. */
export interface SatellitePassesResponse {
  norad_cat_id: number
  observer: GeoPoint
  generated_at: string
  hours: number
  min_elevation_deg: number
  passes: SatellitePass[]
}

/** Database versions and size shown on the admin data-status page. */
export interface DataStatusDatabase {
  postgres_version: string
  postgis_version: string
  schema_version: number
  size_bytes: number
}

/** Current row counts for the curated dataset. */
export interface DataStatusCounts {
  stations: number
  stations_active: number
  stations_expired: number
  stations_confirmed_dead: number
  channels: number
  network_sites: number
  bts_sites: number
  /** Active physical OpenCelliD rows, counted regardless of the source gate. */
  opencellid_cells: number
  /** All current derived BTS sites. */
  bts_canonical_sites: number
  /** Derived BTS sites with a confident UKE/OpenCelliD match. */
  bts_matched_sites: number
  /** Derived BTS sites that need operator review. */
  bts_ambiguous_sites: number
  registry_entries: number
  reference_channels: number
  live_repeaters: number
  live_sondes: number
  web_sdrs: number
}

/** Station and channel counts per source type. */
export interface DataStatusSourceCount {
  source_type: string
  stations: number
  channels: number
}

/** Active-only quality metrics, plus the current and recent failure counts. */
export interface DataStatusQuality {
  stations_missing_location: number
  stations_unknown_precision: number
  stations_without_channels: number
  /** Expected sources whose latest attempt failed. */
  sources_failing: number
  /** All failed ingest runs started in the last seven days. */
  failed_runs_7d: number
}

/** A compact ingest-run reference used in the per-source freshness view. */
export interface DataStatusRunRef {
  id: number
  status: string
  phase: IngestPhase
  snapshot_date: string | null
  started_at: string
  finished_at: string | null
  rows_read: number
  rows_skipped: number | null
  rows_deduplicated: number | null
  rows_inserted: number
  rows_updated: number
  rows_expired: number
  error: string | null
  age_seconds: number | null
}

/** Freshness of one expected ingest source. */
export interface DataStatusSource {
  source_type: string
  expected: boolean
  last_success: DataStatusRunRef | null
  last_attempt: DataStatusRunRef | null
  stale: boolean
}

/** A currently running ingest run with derived progress and stall state. */
export interface ActiveIngestRun {
  id: number
  source_type: string
  phase: IngestPhase
  rows_total: number | null
  rows_processed: number
  rows_inserted: number
  rows_updated: number
  rows_expired: number
  started_at: string
  last_progress_at: string
  elapsed_seconds: number
  progress_pct: number | null
  stalled: boolean
}

/** The complete admin data-status snapshot. */
export interface DataStatusResponse {
  generated_at: string
  database: DataStatusDatabase
  counts: DataStatusCounts
  source_counts: DataStatusSourceCount[]
  quality: DataStatusQuality
  active_runs: ActiveIngestRun[]
  sources: DataStatusSource[]
  workers: WorkerStatus[]
}

/** Allowlisted sort fields for the admin source list. */
export type SourceSort =
  | 'key'
  | 'name'
  | 'category'
  | 'data_freshness'
  | 'last_success_at'
  | 'enabled'
  | 'updated_at'

/** One curated source joined with runtime freshness and budget state. */
export interface SourceStatus {
  key: string
  name: string
  category: string
  license: string | null
  attribution: string | null
  enabled: boolean
  auth_mode: string
  key_free: boolean
  api_key_env: string | null
  terms_url: string | null
  license_status: string
  privacy_review: string | null
  data_freshness: string
  refresh_interval_secs: number | null
  daily_budget: number | null
  bulk_source_url: string | null
  stale_after_secs: number | null
  confidence: string
  acquisition_mode: string
  manual_file_types: string[] | null
  manual_max_bytes: number | null
  updated_at: string
  last_success_at: string | null
  last_attempt_at: string | null
  last_error: string | null
  stale: boolean
  last_snapshot_key: string | null
  budget_used_today: number
  budget_daily_limit: number | null
  budget_next_allowed_at: string | null
}

/** The admin source catalog response. */
export interface SourcesResponse {
  sources: SourceStatus[]
}

/** Inbox states exposed by the manual-import API. */
export type ManualImportStatus = 'UPLOADED' | 'PARSING' | 'SUCCEEDED' | 'FAILED'

/** One uploaded manual-import file and its processing state. */
export interface ManualImportSummary {
  id: number
  source_key: string
  filename: string
  content_sha256: string
  bytes: number
  content_type: string | null
  uploaded_by: string
  uploaded_by_username: string
  uploaded_at: string
  status: ManualImportStatus
  error: string | null
  processed_at: string | null
  license_confirmed: boolean
}

/** The admin manual-import history response. */
export interface ManualImportsResponse {
  imports: ManualImportSummary[]
  total: number
}

/** Properties emitted by the `airports` MVT layer. */
export interface AirportFeatureProperties {
  id: string
  ident: string | null
  icao: string | null
  iata: string | null
  name: string
  airport_type: string | null
  municipality: string | null
  elevation_m: number | null
  scheduled_service: boolean | null
  source: string
  license: string | null
  attribution: string | null
}

/** Properties emitted by the `navaids` MVT layer. */
export interface NavaidFeatureProperties {
  id: string
  ident: string | null
  name: string | null
  navaid_type: string | null
  frequency_hz: number
  elevation_m: number | null
  associated_airport: string | null
  source: string
  license: string | null
  attribution: string | null
}

/** Properties emitted by the `airspaces` MVT layer. */
export interface AirspaceFeatureProperties {
  id: string
  name: string
  airspace_class: string | null
  airspace_type: string | null
  lower_limit_m: number | null
  upper_limit_m: number | null
  source: string
  license: string | null
  attribution: string | null
}

// ---------------------------------------------------------------------------
// Phase C9a NOAA SWPC propagation API
// ---------------------------------------------------------------------------

/** Metadata carried by every propagation summary card. */
export interface PropagationCardMeta {
  source_key: string
  as_of: string | null
  stale: boolean
}

/** Current Kp values. Official 3-hour and estimated 1-minute stay separate. */
export interface PropagationGeomagneticCard extends PropagationCardMeta {
  kp_estimated: number | null
  kp_estimated_at: string | null
  kp_3h: number | null
  kp_3h_valid_at: string | null
}

/** Current NOAA R/S/G scale snapshot, including the text label per scale. */
export interface PropagationScalesCard extends PropagationCardMeta {
  valid_on: string | null
  lead_day: number | null
  r_scale: number | null
  r_text: string | null
  s_scale: number | null
  s_text: string | null
  g_scale: number | null
  g_text: string | null
}

export interface PropagationSolarWindCard extends PropagationCardMeta {
  speed_kms: number | null
  density_pcm3: number | null
  bt_nt: number | null
  bz_nt: number | null
}

export interface PropagationXrayCard extends PropagationCardMeta {
  class: string | null
  flux_wm2: number | null
}

export interface PropagationProtonCard extends PropagationCardMeta {
  ge10mev_pfu: number | null
}

export interface PropagationDrapCard extends PropagationCardMeta {
  poland_haf_max_mhz: number | null
  poland_haf_mean_mhz: number | null
}

export interface PropagationF107Card extends PropagationCardMeta {
  sfu: number | null
}

export interface PropagationAlert {
  id: number
  product_id: string
  issue_datetime: string
  message_code: string | null
  serial_number: string | null
  message: string
  fetched_at: string
}

export interface PropagationAlertsCard extends PropagationCardMeta {
  alerts: PropagationAlert[]
}

/** Current propagation cards; every product group has its own stale flag. */
export interface PropagationSummary {
  source_key: string
  generated_at: string
  geomagnetic: PropagationGeomagneticCard
  scales: PropagationScalesCard
  solar_wind: PropagationSolarWindCard
  xray: PropagationXrayCard
  proton: PropagationProtonCard
  drap: PropagationDrapCard
  f107: PropagationF107Card
  alerts: PropagationAlertsCard
}

/** One scalar observation in a propagation time series. */
export interface PropagationObservation {
  id: number
  product: string
  component: string
  valid_at: string
  value: number | null
  unit: string
  quality: string
  issued_at: string | null
  fetched_at: string
}

export interface PropagationSeriesResponse {
  source_key: string
  generated_at: string
  product: string
  component: string | null
  hours: number
  limit: number
  returned: number
  truncated: boolean
  as_of: string | null
  stale: boolean
  items: PropagationObservation[]
}

export interface PropagationAlertsResponse {
  source_key: string
  generated_at: string
  as_of: string | null
  stale: boolean
  alerts: PropagationAlert[]
}

export interface PropagationPoint {
  lat: number
  lon: number
}

export interface PropagationDrapCell extends PropagationPoint {
  haf_mhz: number
}

export interface PropagationDrapResponse {
  source_key: string
  generated_at: string
  as_of: string | null
  stale: boolean
  requested: PropagationPoint
  cell: PropagationDrapCell | null
  poland_haf_max_mhz: number | null
  poland_haf_mean_mhz: number | null
}

/** Properties on one D-RAP HAF grid cell. */
export interface PropagationDrapCellProperties {
  haf_mhz: number
  lat: number
  lon: number
  valid_at: string
}

/** Clipped/downsampled D-RAP HAF cells as GeoJSON polygons. */
export interface PropagationDrapGridResponse {
  type: 'FeatureCollection'
  source_key: string
  generated_at: string
  as_of: string | null
  stale: boolean
  bbox: BBox | null
  step: number
  count: number
  features: Feature<Polygon, PropagationDrapCellProperties>[]
}

/** `features` is ready to hand to a MapLibre GeoJSON source. */
export type PropagationDrapFeatureCollection = FeatureCollection<
  Polygon,
  PropagationDrapCellProperties
>

export interface PropagationSourceProduct {
  product: string
  last_success_at: string | null
  last_attempt_at: string | null
  last_valid_at: string | null
  last_error: string | null
  expected_interval_secs: number
  stale_after_secs: number
  stale: boolean
}

export interface PropagationSource {
  key: string
  name: string
  license: string | null
  attribution: string | null
  terms_url: string | null
  data_freshness: string
  enabled: boolean
  license_status: string
  refresh_interval_secs: number | null
  stale_after_secs: number | null
  last_success_at: string | null
  last_attempt_at: string | null
  last_error: string | null
  stale: boolean
  products: PropagationSourceProduct[]
}

export interface PropagationSourcesResponse {
  generated_at: string
  sources: PropagationSource[]
}

/**
 * Phase C12a maritime open data. Every item is current-only; SIPAM NC-SA
 * free text (`description`, `comments`, `notes`, `additional_description`) is
 * removed server-side and must never be rendered here.
 */
export interface MaritimeFeature {
  id: string
  source: string
  dataset: string
  external_id: string
  name: string | null
  name_short: string | null
  feature_type: string
  status: string | null
  country: string | null
  valid_from: string | null
  valid_to: string | null
  license: string
  attribution: string
  source_url: string
  confidence: string
  fetched_at: string
  /** Factual attributes only; numeric values may arrive as strings. */
  properties: Record<string, unknown>
  geometry: Geometry | null
  bbox: BBox | null
}

/** One EMODnet DTM 2024 contour; the surface is not for navigation. */
export interface MaritimeContour {
  id: number
  source: string
  dataset: string
  external_id: string
  elevation_m: number
  license: string
  attribution: string
  source_url: string
  fetched_at: string
  geometry: LineString
  bbox: BBox
}

/** One modelled EUSeaMap seabed-habitat polygon. */
export interface MaritimeHabitat {
  id: number
  source: string
  dataset: string
  external_id: string
  eunis2019_code: string | null
  eunis2019_description: string | null
  eunis_level2: string | null
  substrate: string | null
  biozone: string | null
  energy_class: string | null
  salinity: string | null
  oxygen: string | null
  msfd_bbht: string | null
  license: string
  attribution: string
  source_url: string
  confidence: string
  fetched_at: string
  geometry: MultiPolygon
  bbox: BBox
}

export type MaritimeFeaturesResponse = Page<MaritimeFeature>
export type MaritimeHabitatsResponse = Page<MaritimeHabitat>

/** Bathymetry page plus the mandatory navigation warning metadata. */
export interface MaritimeBathymetryResponse extends Page<MaritimeContour> {
  source: string
  not_for_navigation: boolean
  notice: string
}

export interface MaritimeZonesParams {
  type?: string
  bbox?: string
  limit?: number
  offset?: number
}

export interface MaritimePortsParams {
  type?: string
  q?: string
  bbox?: string
  limit?: number
  offset?: number
}

export interface MaritimeFeaturesParams {
  type?: string
  q?: string
  bbox?: string
  status?: string
  limit?: number
  offset?: number
}

export interface MaritimeBathymetryParams {
  bbox?: string
  min_elevation_m?: number
  max_elevation_m?: number
  limit?: number
  offset?: number
}

export interface MaritimeHabitatsParams {
  bbox?: string
  eunis2019?: string
  substrate?: string
  biozone?: string
  limit?: number
  offset?: number
}

export interface MaritimeHumanActivitiesParams {
  type?: string
  q?: string
  bbox?: string
  status?: string
  limit?: number
  offset?: number
}

/**
 * Phase C13a RIPE Atlas probe list. Coordinates are approximate: RIPE Atlas
 * publishes obfuscated locations, so the UI must label them as approximate.
 * A probe without geometry keeps null `lat`/`lon`/`geometry`/`bbox`.
 * `description` and owner free text are never part of this payload.
 */
export interface AtlasProbe {
  id: number
  status: string | null
  status_id: number | null
  country_code: string | null
  /** Convenience ASN: IPv4 when present, otherwise IPv6. */
  asn: number | null
  asn_v4: number | null
  asn_v6: number | null
  is_anchor: boolean | null
  is_public: boolean | null
  tags: string[]
  prefix_v4: string | null
  prefix_v6: string | null
  first_connected: string | null
  last_connected: string | null
  total_uptime: number | null
  lat: number | null
  lon: number | null
  precision: string
  source: string
  license: string
  attribution: string
  external_url: string
  geometry: Geometry | null
  bbox: BBox | null
}

export type AtlasProbesResponse = Page<AtlasProbe>

export interface AtlasProbesParams {
  status?:
    | 'connected'
    | 'disconnected'
    | 'abandoned'
    | 'never_connected'
    | 'written_off'
    | 'all'
  country?: string
  bbox?: string
  q?: string
  limit?: number
  offset?: number
}

/**
 * Phase C14a OpenCelliD cell observation. `precision` is always `"estimated"`:
 * the source publishes community-estimated positions, not exact tower
 * coordinates. A row without a usable Polish coordinate keeps null
 * `lat`/`lon`/`geometry`/`bbox` and is available by id only; the bbox list
 * cannot return it. `raw` is never part of the payload.
 */
export interface CellSite {
  id: number
  source: string
  external_id: string
  radio: string
  mcc: number
  mnc: number | null
  lac: number | null
  cid: number | null
  pci_psc: number | null
  range_m: number | null
  samples: number | null
  first_seen_at: string | null
  updated_at: string | null
  fetched_at: string
  precision: string
  license: string
  attribution: string
  lat: number | null
  lon: number | null
  geometry: Geometry | null
  bbox: BBox | null
}

export type CellSitesResponse = Page<CellSite>

export interface CellSitesParams {
  /** Required by the API: `minLon,minLat,maxLon,maxLat`. */
  bbox: string
  radio?: string
  mcc?: number
  mnc?: number
  limit?: number
  offset?: number
}

/** One per-source licence/attribution entry on a canonical BTS site. */
export interface BtsSourceLicense {
  source: string
  license: string
  attribution: string
}

/** One canonical BTS site from `GET /api/v1/bts`. */
export interface BtsSiteSummary {
  /** Stable `uke:<16 hex>` or `cell:<id>` identifier. */
  site_key: string
  operator_key: string
  operator_name: string | null
  /** `MATCHED`, `UKE_ONLY`, `OPENCELLID_ONLY`, or `AMBIGUOUS`. */
  match_state: string
  confidence: number
  network_types: string[]
  has_uke: boolean
  has_opencellid: boolean
  cell_count: number
  permit_count: number
  /** `ACTIVE`, `EXPIRED`, `CONFIRMED_DEAD`, `OBSERVED`, or `UNKNOWN`. */
  status: string
  location: GeoPoint | null
  /** `UKE_PERMIT`, `ESTIMATED`, or `UNKNOWN`. */
  location_precision: string
  location_name: string | null
  last_seen_at: string | null
  licenses: BtsSourceLicense[]
}

/** One visible UKE permit row attached to a canonical BTS site. */
export interface BtsUkeMember {
  network_site_id: string
  permit_number: string | null
  site_ref: string | null
  operator_name: string | null
  network_type: string
  band_min_hz: number | null
  band_max_hz: number | null
  center_hz: number | null
  status: string
  valid_from: string | null
  valid_to: string | null
  location: GeoPoint | null
  location_name: string | null
  teryt_code: string | null
  source_type: string
  source_dataset: string | null
  source_url: string | null
  source_license: string | null
  retrieved_at: string | null
}

/** One visible OpenCelliD observation attached to a canonical BTS site. */
export interface BtsCellMember {
  cell_site_id: number
  external_id: string
  radio: string
  mcc: number
  mnc: number | null
  lac: number | null
  cid: number | null
  pci_psc: number | null
  range_m: number | null
  samples: number | null
  first_seen_at: string | null
  updated_at: string | null
  fetched_at: string
  /** Always `estimated`; the coordinates are community observations. */
  precision: string
  location: GeoPoint | null
  license: string
  attribution: string
}

/** One canonical BTS site plus its visible raw UKE and OpenCelliD rows. */
export interface BtsSiteDetail {
  site: BtsSiteSummary
  uke: BtsUkeMember[]
  opencellid: BtsCellMember[]
  cell_count: number
  cells_truncated: boolean
}

/** The BTS list page plus the matcher-run signal. */
export interface BtsListResponse {
  items: BtsSiteSummary[]
  total: number
  limit: number
  offset: number
  /** Null until the matcher has written a derived snapshot. */
  refreshed_at: string | null
  /** False when `BTS_MATCH` is absent, disabled, or not licence-approved. */
  source_enabled: boolean
}

export interface BtsListParams {
  /** Required by the API: `minLon,minLat,maxLon,maxLat`. */
  bbox: string
  source?: string
  q?: string
  operator?: string
  network_type?: string
  status?: string
  limit?: number
  offset?: number
}

/** The only operator keys the matcher accepts; `unknown` is never stored. */
export type BtsOperatorKey = 'plus' | 't-mobile' | 'orange' | 'play'

/** One admin-curated MNC -> operator override used by the BTS matcher. */
export interface BtsOperatorAlias {
  mcc: number
  mnc: number
  operator_key: BtsOperatorKey
  operator_name: string | null
  source_key: string
  is_active: boolean
  created_by: string | null
  created_at: string
  updated_at: string
}

export interface BtsOperatorAliasesResponse {
  aliases: BtsOperatorAlias[]
}

export interface BtsOperatorAliasCreateInput {
  mcc?: number
  mnc: number
  operator_key: BtsOperatorKey
  operator_name?: string | null
  is_active?: boolean
}

export interface BtsOperatorAliasUpdateInput {
  operator_key?: BtsOperatorKey
  operator_name?: string | null
  is_active?: boolean
}

/** One admin match override applied by the matcher on its next run. */
export interface BtsMatchOverride {
  id: number
  cell_site_id: number
  action: BtsOverrideAction
  target_site_key: string | null
  reason: string
  created_by: string | null
  created_at: string
  revoked_at: string | null
  revoked_by: string | null
}

export type BtsOverrideAction = 'MATCH' | 'LEAVE_CELL_ONLY'

export interface BtsMatchOverridesResponse {
  overrides: BtsMatchOverride[]
}

export interface BtsMatchOverrideCreateInput {
  cell_site_id: number
  action: BtsOverrideAction
  target_site_key?: string | null
  reason: string
}

/** One candidate UKE site for an ambiguous cell, inside the matcher radius. */
export interface BtsAmbiguousCandidate {
  site_key: string
  operator_key: string
  distance_m: number
  network_types: string[]
  permit_number: string | null
  site_ref: string | null
}

/** One ambiguous OpenCelliD cell waiting for a review decision. */
export interface BtsAmbiguousCell {
  cell_site_id: number
  mcc: number
  mnc: number | null
  lac: number | null
  cid: number | null
  radio: string
  range_m: number | null
  samples: number | null
  location: GeoPoint | null
  active_override: BtsMatchOverride | null
  candidates: BtsAmbiguousCandidate[]
}

export interface BtsAmbiguousResponse {
  cells: BtsAmbiguousCell[]
}

/** The gating source rows behind the admin BTS overview. */
export interface BtsOverviewSource {
  key: string
  /** Raw catalog flag; gated-visible also requires an approved licence. */
  enabled: boolean
  license_status: string | null
}

/** The `bts-matcher` worker behind the admin BTS overview. */
export interface BtsOverviewWorker {
  worker: string
  status: string
  enabled: boolean
  /** `false` until the first heartbeat. */
  has_run: boolean
  last_started_at: string | null
  last_finished_at: string | null
  last_success_at: string | null
  last_error: string | null
}

/** Derived BTS counts with `DataStatusCounts` semantics. */
export interface BtsOverviewCounts {
  bts_canonical_sites: number
  bts_matched_sites: number
  bts_ambiguous_sites: number
  opencellid_cells: number
}

/** Read-only admin BTS overview: source/worker/run state and counts. */
export interface BtsOverviewResponse {
  source: BtsOverviewSource
  opencellid_source: BtsOverviewSource
  worker: BtsOverviewWorker
  counts: BtsOverviewCounts
  active_overrides: number
  active_operator_aliases: number
  last_matcher_success_at: string | null
  last_matcher_failure_at: string | null
}

/** D15 derived BTS totals over the current `bts_sites` snapshot. */
export interface BtsQualityTotals {
  canonical_sites: number
  matched_sites: number
  ambiguous_sites: number
  uke_only_sites: number
  opencellid_only_sites: number
  opencellid_cells_active: number
}

/**
 * D15 ratios over `canonical_sites`. `unmatched_pct` is
 * `(uke_only + opencellid_only) / canonical`; the two component ratios overlap
 * with it and are not additional disjoint categories.
 */
export interface BtsQualityRatios {
  matched_pct: number
  ambiguous_pct: number
  unmatched_pct: number
  uke_only_pct: number
  opencellid_only_pct: number
}

/** Confidence buckets over `MATCHED` sites; the five counts sum to matched. */
export interface BtsQualityConfidence {
  under_20: number
  from_20_to_39: number
  from_40_to_59: number
  from_60_to_79: number
  from_80_to_100: number
}

/** Distance buckets between nearest UKE and OpenCelliD member points. */
export interface BtsQualityLocationDelta {
  under_100_m: number
  from_100_to_499_m: number
  from_500_to_999_m: number
  at_least_1000_m: number
  unknown: number
}

/** Derived-layer and OpenCelliD ingest freshness for the quality view. */
export interface BtsQualityFreshness {
  bts_refreshed_at: string | null
  bts_stale: boolean
  bts_stale_after_secs: number
  opencellid_last_success_at: string | null
  opencellid_stale: boolean
  opencellid_stale_cells: number
}

/** One `bts-matcher` run in the quality snapshot. */
export interface BtsQualityRun {
  status: string
  started_at: string
  finished_at: string | null
  duration_ms: number | null
  items_seen: number
  items_changed: number
  error: string | null
}

/**
 * Read-only D15 BTS quality snapshot for the current derived layer. `source`
 * is `BTS_MATCH`; gating it does not empty the snapshot, it only reports the
 * raw catalog state. No raw source fields are exposed.
 */
export interface BtsQualityResponse {
  generated_at: string
  source: BtsOverviewSource
  opencellid_source: BtsOverviewSource
  totals: BtsQualityTotals
  ratios: BtsQualityRatios
  confidence: BtsQualityConfidence
  location_delta: BtsQualityLocationDelta
  freshness: BtsQualityFreshness
  recent_runs: BtsQualityRun[]
}

/**
 * One infrastructure source from `/api/infra/v1/sources`. PeeringDB is an
 * approved/enabled `NETWORK_INFRA` catalog entry with `record_count=0` until
 * snapshots are ingested; `consent_required` is additive catalog metadata and
 * the internal consent reference is never exposed.
 */
export interface InfraSource {
  key: string
  name: string
  license: string | null
  attribution: string | null
  terms_url: string | null
  enabled: boolean
  license_status: string
  consent_required?: boolean
  data_freshness: string
  last_success_at: string | null
  last_attempt_at: string | null
  stale: boolean
  record_count: number
  data_available: boolean
}

export interface InfraSourcesResponse {
  sources: InfraSource[]
}

/**
 * One public data-source catalog entry from `GET /api/v1/data-sources`.
 * Only the safe allowlist is exposed; internal env names, URLs, budgets, and
 * review fields never leave the API.
 */
export interface DataSourceInfo {
  key: string
  name: string
  category: string
  license: string | null
  attribution: string | null
  terms_url: string | null
  enabled: boolean
  license_status: string
  consent_required?: boolean
  data_freshness: string
  last_success_at: string | null
}

export interface DataSourcesResponse {
  generated_at: string
  sources: DataSourceInfo[]
}

/** Service tag on a unified search broadcast result. */
export type SearchBroadcastService = 'DAB' | 'DVB'

/** One broadcast site match tagged with its owning service. */
export interface SearchBroadcastSite {
  service: SearchBroadcastService
  site: BroadcastSite
}

/** Unified authenticated search response from `GET /api/v1/search`. */
export interface SearchResponse {
  query: string
  stations: StationSummary[]
  bts_sites: BtsSiteSummary[]
  operators: ExternalOperator[]
  equipment: Equipment[]
  broadcast_sites: SearchBroadcastSite[]
  amateur_nodes: AmateurNode[]
}

// ---------------------------------------------------------------------------
// Wave 2 changes feed and historical station diff
// ---------------------------------------------------------------------------

/** Classification of one station between the `from` and `to` snapshots. */
export type StationDiffChangeKind = 'ADDED' | 'REMOVED' | 'CHANGED'

/** Aggregate counts over every station state at `from` versus `to`. */
export interface StationDiffTotals {
  added: number
  removed: number
  changed: number
  unchanged: number
}

/**
 * One changed, added, or removed station in a historical diff response.
 *
 * `station_name`, `teryt_code`, `operator_id`, and `source_type` come from the
 * `to` snapshot for ADDED/CHANGED items and from the `from` snapshot for
 * REMOVED items. `changed_fields` is empty for ADDED/REMOVED and lists the
 * snake_case field names that differ for CHANGED items.
 */
export interface StationDiffItem {
  station_id: string
  station_name: string | null
  /** `ADDED`, `REMOVED`, or `CHANGED`; rendered with a Polish fallback. */
  change_kind: string
  changed_fields: string[]
  from_status: string | null
  to_status: string | null
  from_location: GeoPoint | null
  to_location: GeoPoint | null
  teryt_code: string | null
  operator_id: number | null
  source_type: string | null
}

/** Historical station diff between two snapshot dates. */
export interface StationDiffResponse {
  from: string
  to: string
  totals: StationDiffTotals
  /** Items excluding UNCHANGED stations, sorted by `station_id`. */
  items: StationDiffItem[]
  /** `added + removed + changed`. */
  total: number
  limit: number
  offset: number
}

/** One row of the append-only BTS site-event feed. */
export interface BtsSiteEventSummary {
  id: number
  event_type: string
  site_key: string
  operator_key: string
  match_state: string
  confidence: number
  match_method: string | null
  location: GeoPoint | null
  created_at: string
}

export type BtsEventsResponse = Page<BtsSiteEventSummary>

/** Allowed kind of a manifest-driven export filter input. */
export type ExportParamKind = 'string' | 'number' | 'date' | 'enum' | 'bbox'

export interface ExportParam {
  name: string
  kind: ExportParamKind
  required: boolean
  values: string[]
}

export interface ExportResource {
  key: string
  label: string
  formats: string[]
  max_rows: number
  default_rows: number
  params: ExportParam[]
  geometry: boolean
  license: string | null
  attribution: string | null
  available: boolean
  unavailable_reason: string | null
}

export interface ExportManifestResponse {
  generated_at: string
  resources: ExportResource[]
}

// ---------------------------------------------------------------------------
// Wave 3 personal saved map views and favorites
// ---------------------------------------------------------------------------

/** One saved map view owned by the current user. `query` has no leading `?`. */
export interface SavedMapView {
  id: string
  name: string
  query: string
  created_at: string
  updated_at: string
}

export interface SavedMapViewsResponse {
  items: SavedMapView[]
}

export interface CreateSavedMapViewInput {
  name: string
  query: string
}

export interface UpdateSavedMapViewInput {
  name?: string
  query?: string
}

/** Entity kinds that support personal favorites. */
export type FavoriteEntityType =
  | 'STATION'
  | 'BTS_SITE'
  | 'REPEATER'
  | 'NETWORK_CITY'
  | 'NETWORK_ROUTE'
  | 'NETWORK_IXP'
  | 'NETWORK_ASN'
  | 'NETWORK_LANDING'
  | 'NETWORK_FACILITY'

/**
 * One favorite owned by the current user. `label`, `subtitle`, and `available`
 * are resolved at read time from the current entity; raw source payloads are
 * never returned. An unavailable entity keeps its row until removed.
 */
export interface FavoriteItem {
  entity_type: FavoriteEntityType
  entity_key: string
  label: string | null
  subtitle: string | null
  available: boolean
  created_at: string
}

export interface FavoritesResponse {
  items: FavoriteItem[]
}

// ---------------------------------------------------------------------------
// Wave 4 admin SLO / data health dashboard
// ---------------------------------------------------------------------------

/** `FRESH`, `STALE`, or `UNTRIED`. */
export interface SloSourceRow {
  source_key: string
  name: string
  last_success_at: string | null
  age_seconds: number | null
  stale_after_secs: number
  state: string
}

export interface SloSources {
  total: number
  fresh: number
  stale: number
  untried: number
  /** `fresh / total * 100`; `null` when no sources are monitored. */
  fresh_percent: number | null
  rows: SloSourceRow[]
}

/** `HEALTHY`, `UNHEALTHY`, `UNKNOWN`, or `NEVER_RUN`. */
export interface SloWorkerRow {
  worker: string
  last_success_at: string | null
  expected_interval_secs: number
  age_seconds: number | null
  healthy: boolean | null
  state: string
}

export interface SloWorkers {
  total: number
  healthy: number
  unhealthy: number
  /** Unknown health plus workers that have never run. */
  unknown: number
  /** `healthy / total * 100`; `null` when there are no workers. */
  healthy_percent: number | null
  rows: SloWorkerRow[]
}

export interface SloIngestFailure {
  id: number
  source_type: string
  snapshot_date: string | null
  finished_at: string | null
  error: string | null
}

export interface SloIngest {
  window_hours: number
  total_runs: number
  succeeded: number
  failed: number
  running: number
  /** `succeeded / (succeeded + failed) * 100`; `null` without finished runs. */
  success_percent: number | null
  recent_failures: SloIngestFailure[]
}

export interface BackupSloRow {
  kind: string
  status: string
  started_at: string
  finished_at: string
  age_seconds: number
  size_bytes: number | null
  stale: boolean
  error: string | null
}

export interface BackupRunSummary {
  id: number
  kind: string
  status: string
  started_at: string
  finished_at: string | null
  size_bytes: number | null
  error: string | null
}

export interface SloBackups {
  rpo_hours: number
  postgis: BackupSloRow | null
  seaweedfs: BackupSloRow | null
  stale_after_secs: number
  recent_runs: BackupRunSummary[]
}

export interface SloResponse {
  generated_at: string
  sources: SloSources
  workers: SloWorkers
  ingest: SloIngest
  backups: SloBackups
}

// ---------------------------------------------------------------------------
// Wave 5 notification center and user preferences
// ---------------------------------------------------------------------------

/** Derived notification status: dismissed wins over read, otherwise unread. */
export type NotificationStatus = 'UNREAD' | 'READ' | 'DISMISSED'

/** Query filter for the notification center tabs. */
export type NotificationFilter = 'unread' | 'all' | 'dismissed'

/**
 * One alert in the owner's notification center. Internal payload, dedupe key,
 * delivery attempts, and watchdog endpoints are never returned by the API.
 */
export interface NotificationSummary {
  id: string
  watchdog_id: string
  watchdog_name: string | null
  event_type: string
  entity_type: string
  entity_id: string
  title: string
  body: string
  status: NotificationStatus
  read_at: string | null
  dismissed_at: string | null
  created_at: string
}

export interface UnreadCountResponse {
  unread: number
}

export interface MarkAllReadResponse {
  updated: number
}

export type FrequencyUnit = 'auto' | 'mhz' | 'ghz'
export type DistanceUnit = 'km' | 'mi'

/**
 * Per-user notification and map/measurement preferences. GET returns
 * synthetic defaults without writing a row; PATCH passes any subset.
 */
export interface UserPreferences {
  toast_enabled: boolean
  sound_enabled: boolean
  default_map_query: string | null
  frequency_unit: FrequencyUnit
  distance_unit: DistanceUnit
  updated_at: string
}

export interface UpdateUserPreferencesInput {
  toast_enabled?: boolean
  sound_enabled?: boolean
  default_map_query?: string | null
  frequency_unit?: FrequencyUnit
  distance_unit?: DistanceUnit
}

/** Public feature switches returned by `GET /api/v1/config`. */
export interface PublicFeatures {
  experimental_map_layers: boolean
}

/** Public, unauthenticated operational configuration for the SPA. */
export interface PublicConfigResponse {
  maintenance_mode: boolean
  read_only_mode: boolean
  features: PublicFeatures
  version: string | null
}

/** One row returned by `GET /api/v1/admin/flags`. */
export interface FeatureFlagRow {
  key: string
  enabled: boolean
  description: string
  updated_by_username: string | null
  updated_at: string
}

/** Admin feature flag list response. */
export interface FeatureFlagsResponse {
  flags: FeatureFlagRow[]
}

/** Body for `PATCH /api/v1/admin/flags/{key}`. */
export interface UpdateFeatureFlagInput {
  enabled: boolean
}

// ---------------------------------------------------------------------------
// Wave 6 network cities, facilities and IXP layer
// ---------------------------------------------------------------------------

/**
 * One source from `GET /api/infra/v1/network/sources` (NETWORK_INFRA + OSM).
 * `consent_required` is additive catalog metadata; the internal consent
 * reference is never exposed by the API or rendered by the UI.
 */
export interface NetworkSource {
  key: string
  name: string
  category: string
  license: string | null
  attribution: string | null
  terms_url: string | null
  enabled: boolean
  license_status: string
  consent_required?: boolean
  data_freshness: string
  last_success_at: string | null
  stale: boolean
  record_count: number
  data_available: boolean
}

export interface NetworkSourcesResponse {
  generated_at: string
  sources: NetworkSource[]
}

export interface NetworkCitySummary {
  id: number
  city_key: string
  name: string
  country_code: string
  lat: number | null
  lon: number | null
  population: number | null
  population_year: number | null
  timezone: string | null
  facility_count: number
  ixp_count: number
  operator_count: number
  boundary_count: number
  declared_ixp_speed_mbps: number
  declared_ixp_port_count: number
  sources: string[]
  active: boolean
}

export interface NetworkCityBoundarySummary {
  id: number
  name: string
  boundary_type: string
  country_code: string
  admin_code: string | null
  nuts_code: string | null
  lau_code: string | null
  teryt_code: string | null
  population: number | null
  area_km2: number | null
  source_key: string
}

export interface NetworkFacilitySummary {
  id: number
  name: string
  operator_name: string | null
  city_id: number | null
  city_name: string | null
  country_code: string | null
  facility_type: string
  status: string
  location_precision: string
  lat: number | null
  lon: number | null
  net_count: number | null
  ix_count: number | null
  carrier_count: number | null
  declared_ixp_speed_mbps: number
  operational_ixp_speed_mbps: number
  declared_ixp_port_count: number
  source_key: string
  fetched_at: string
}

export interface NetworkIxpSummary {
  id: number
  name: string
  operator_name: string | null
  city_id: number | null
  city_name: string | null
  country_code: string | null
  status: string
  location_precision: string
  lat: number | null
  lon: number | null
  net_count: number
  fac_count: number
  declared_speed_mbps: number
  operational_speed_mbps: number
  declared_port_count: number
  operational_port_count: number
  rs_peer_port_count: number
  source_key: string
  fetched_at: string
}

export interface NetworkOperatorSummary {
  id: number
  name: string
  asn: number | null
  operator_type: string
  country_code: string | null
  info_traffic: string | null
  info_scope: string | null
  info_types: string[]
  info_prefixes4: number | null
  info_prefixes6: number | null
  facility_count: number
  ixp_count: number
  declared_ixp_speed_mbps: number
  source_key: string
}

export interface NetworkCityDetail {
  city: NetworkCitySummary
  boundaries: NetworkCityBoundarySummary[]
  facilities: NetworkFacilitySummary[]
  ixps: NetworkIxpSummary[]
  operators: NetworkOperatorSummary[]
  sources: string[]
}

/** One gated facility energy/water metric from `GET /api/infra/v1/network/facilities/{id}`. */
export interface NetworkFacilityEnergy {
  metric: string
  value: number
  unit: string
  period_year: number
  provenance: string
  source_key: string
  source_url: string | null
}

/** One gated facility energy/water context row. `period_year` is nullable. */
export interface NetworkFacilityContext {
  context_type: string
  value: number
  unit: string
  period_year: number | null
  provenance: string
  source_key: string
}

/** Gated facility detail with summary, energy/context rows, attributions and notices. */
export interface NetworkFacilityDetail {
  facility: NetworkFacilitySummary
  energy: NetworkFacilityEnergy[]
  context: NetworkFacilityContext[]
  attributions: RouteAttribution[]
  notices: string[]
}

export interface NetworkFacilityMetricSourceBreakdown {
  source_key: string
  count: number
}

export interface NetworkFacilityMetricStats {
  metric: string
  unit: string
  count: number
  min: number
  median: number
  max: number
  period_max: number | null
  source_breakdown: NetworkFacilityMetricSourceBreakdown[]
}

export interface NetworkFacilityCountryStats {
  country_code: string
  country_name_pl: string
  reported_facilities: number
  energy_values: number
  context_values: number
}

export interface NetworkFacilitySourceStats {
  source_key: string
  energy_values: number
  context_values: number
  data_available: boolean
}

export interface NetworkFacilityDepthAnalyticsResponse {
  generated_at: string
  gated: boolean
  available: boolean
  reported_facilities: number
  energy_metrics: NetworkFacilityMetricStats[]
  context_metrics: NetworkFacilityMetricStats[]
  by_country: NetworkFacilityCountryStats[]
  by_source: NetworkFacilitySourceStats[]
  notices: string[]
}

export interface NetworkTotals {
  cities: number
  boundaries: number
  facilities: number
  ixps: number
  operators: number
  facility_operators: number
  ixp_members: number
  declared_ixp_speed_mbps: number
  operational_ixp_speed_mbps: number
  declared_ixp_port_count: number
}

export interface NetworkTrafficClassStats {
  info_traffic: string
  networks: number
}

export interface NetworkCountryStats {
  country_code: string
  country_name_pl: string
  cities: number
  boundaries: number
  facilities: number
  ixps: number
  operators: number
  declared_ixp_speed_mbps: number
}

export interface NetworkSourceStats {
  source_key: string
  record_count: number
  data_available: boolean
  stale: boolean
}

export interface NetworkAnalyticsResponse {
  generated_at: string
  gated: boolean
  totals: NetworkTotals
  traffic_classes: NetworkTrafficClassStats[]
  by_country: NetworkCountryStats[]
  top_cities: NetworkCitySummary[]
  by_source: NetworkSourceStats[]
  freshness: NetworkSource[]
}

// ---------------------------------------------------------------------------
// Wave 7 network routes, landing points, connectivity and bandwidth
// ---------------------------------------------------------------------------

export type RouteType = 'TERRESTRIAL_FIBER' | 'SUBMARINE_CABLE'

export interface NetworkRouteSummary {
  id: number
  source_key: string
  external_id: string
  name: string
  route_type: RouteType | string
  status: string
  cross_border: boolean
  owners: string[]
  length_km: number | null
  capacity_gbps: number | null
  fiber_pairs: number | null
  rfs_year: number | null
  confidence: string
  has_approximate_segments: boolean
  segment_count: number
  landing_count: number
  active: boolean
}

export interface NetworkRouteSegmentSummary {
  id: number
  external_id: string | null
  from_city_id: number | null
  from_city_name: string | null
  to_city_id: number | null
  to_city_name: string | null
  from_landing_id: number | null
  from_landing_name: string | null
  to_landing_id: number | null
  to_landing_name: string | null
  from_country_code: string | null
  to_country_code: string | null
  geometry_kind: string
  is_approximate: boolean
  confidence: string
  geometry: unknown
}

export interface NetworkLandingPointSummary {
  id: number
  name: string
  scope: 'EUROPE' | 'EXTERNAL' | string
  city_id: number | null
  city_name: string | null
  country_code: string | null
  external_country_code: string | null
  external_country_name: string | null
  location_precision: string
  status: string
  lat: number | null
  lon: number | null
  source_key: string
}

export interface RouteAttribution {
  source_key: string
  license: string | null
  attribution: string | null
  terms_url: string | null
}

export interface NetworkRouteDetail {
  route: NetworkRouteSummary
  segments: NetworkRouteSegmentSummary[]
  landings: NetworkLandingPointSummary[]
  attribution: RouteAttribution
}

export interface CityRouteConnection {
  segment_id: number
  route_id: number
  route_name: string
  route_type: RouteType | string
  status: string
  cross_border: boolean
  is_approximate: boolean
  geometry_kind: string | null
  confidence: string
  other_city_id: number | null
  other_city_name: string | null
  other_country_code: string | null
  other_landing_id: number | null
  other_landing_name: string | null
}

export interface CityConnectivityResponse {
  city_id: number
  routes: CityRouteConnection[]
}

export interface BackboneTotals {
  routes: number
  active_routes: number
  cross_border_routes: number
  submarine_cables: number
  terrestrial_fiber: number
  landing_points: number
  segments: number
  approximate_segments: number
}

export interface BackboneCountryStats {
  country_code: string
  country_name_pl: string
  routes: number
  submarine_cables: number
  cross_border_routes: number
  landings: number
}

export interface BackboneStatusStats {
  status: string
  routes: number
}

export interface BackboneTypeStats {
  route_type: string
  routes: number
  known_length_km: number | null
}

export interface BackboneOwnerStats {
  owner: string
  routes: number
}

export interface BackboneSourceStats {
  source_key: string
  routes: number
  landings: number
  data_available: boolean
}

export interface NetworkBackboneAnalyticsResponse {
  generated_at: string
  gated: boolean
  totals: BackboneTotals
  known_length_km: number | null
  by_country: BackboneCountryStats[]
  by_status: BackboneStatusStats[]
  by_type: BackboneTypeStats[]
  top_owners: BackboneOwnerStats[]
  by_source: BackboneSourceStats[]
  freshness: NetworkSource[]
}

export interface DeclaredIxpCapacityRow {
  ixp_id: number
  name: string
  city_name: string | null
  country_code: string | null
  declared_speed_mbps: number
  operational_speed_mbps: number
  declared_port_count: number
  operational_port_count: number
  source_key: string
}

export interface DeclaredIxpCapacity {
  total_declared_speed_mbps: number
  total_operational_speed_mbps: number
  total_declared_port_count: number
  total_operational_port_count: number
  ixp_count: number
  top_ixps: DeclaredIxpCapacityRow[]
}

export interface CountryBandwidthPoint {
  country_code: string
  country_name_pl: string
  year: number
  indicator: string
  value: number
  unit: string
  source_key: string
}

export interface MeasuredPerformanceSample {
  source_key: string
  country_code: string
  city_id: number | null
  city_name: string | null
  operator_id: number | null
  operator_name: string | null
  network_kind: string
  period_start: string
  period_end: string
  sample_count: number
  median_download_mbps: number | null
  median_upload_mbps: number | null
  median_latency_ms: number | null
}

export interface NetworkBandwidthSourceStats {
  source_key: string
  records: number
  data_available: boolean
}

export interface NetworkBandwidthAnalyticsResponse {
  generated_at: string
  gated: boolean
  declared_ixp_available: boolean
  country_bandwidth_available: boolean
  measured_available: boolean
  declared_ixp: DeclaredIxpCapacity
  country_bandwidth: CountryBandwidthPoint[]
  measured: MeasuredPerformanceSample[]
  by_source: NetworkBandwidthSourceStats[]
  freshness: NetworkSource[]
}

// ---------------------------------------------------------------------------
// Wave 7 logical ASN routing, prefixes, peering and routing analytics
// ---------------------------------------------------------------------------

export interface NetworkAsnSummary {
  id: number
  asn: number
  name: string
  country_code: string | null
  operator_id: number | null
  operator_name: string | null
  ixp_count: number
  city_count: number
  prefix_count_v4: number
  prefix_count_v6: number
  prefix_count_invalid_rpki: number
  sources: string[]
  observed_at: string | null
}

export interface NetworkPrefixSummary {
  prefix: string
  af: number
  origin_asn: number | null
  origin_name: string | null
  country_code: string | null
  rpki_status: 'VALID' | 'INVALID' | 'UNKNOWN'
  observed_at: string
  source_key: string
}

export interface NetworkPeeringEdgeSummary {
  from_asn: number
  from_name: string
  to_asn: number
  to_name: string
  relationship: 'UPSTREAM' | 'DOWNSTREAM' | 'PEER' | 'UNKNOWN'
  collectors_count: number
  observed_at: string
  source_key: string
}

export interface NetworkAsnIxpPresence {
  ix_name: string
  city_name: string | null
  country_code: string | null
  location_precision: 'CITY' | 'UNKNOWN'
}

export interface NetworkAsnDetail {
  asn: NetworkAsnSummary
  prefixes: NetworkPrefixSummary[]
  edges: NetworkPeeringEdgeSummary[]
  ixps: NetworkAsnIxpPresence[]
  logical_notice: string
}

/**
 * Routing list pages flatten `Page<T>` and add the mandatory logical-topology
 * notice (`NetworkRoutingPage<T>` on the Rust API side).
 */
export interface NetworkRoutingPage<T> extends Page<T> {
  logical_notice: string
}

export interface NetworkRoutingTotals {
  asns: number
  prefixes_v4: number
  prefixes_v6: number
  edges: number
  peering_edges: number
  observations: number
  collectors: number
}

export interface NetworkRoutingCountryStats {
  country_code: string
  country_name_pl: string
  asns: number
  prefixes_v4: number
  prefixes_v6: number
  edges: number
  observations: number
}

export interface NetworkRoutingRelationshipStats {
  relationship: 'UPSTREAM' | 'DOWNSTREAM' | 'PEER' | 'UNKNOWN'
  edges: number
}

export interface NetworkRoutingSourceStats {
  source_key: string
  asns: number
  prefixes: number
  edges: number
  observations: number
  data_available: boolean
}

export interface NetworkRoutingAnalyticsResponse {
  generated_at: string
  gated: boolean
  logical_notice: string
  totals: NetworkRoutingTotals
  by_country: NetworkRoutingCountryStats[]
  by_relationship: NetworkRoutingRelationshipStats[]
  by_source: NetworkRoutingSourceStats[]
  freshness: NetworkSource[]
}

// ---------------------------------------------------------------------------
// Wave 7 outages, network quality/metrics and IXP traffic analytics
// ---------------------------------------------------------------------------

export interface NetworkOutageEventSummary {
  id: number
  source_key: string
  external_id: string
  title: string
  scope: string
  country_code: string | null
  asn: number | null
  city_id: number | null
  city_name: string | null
  ixp_id: number | null
  severity: string | null
  started_at: string | null
  ended_at: string | null
  detected_at: string
  source_url: string | null
}

export interface NetworkOutagesTotals {
  outages: number
  countries: number
  asns: number
  metric_points: number
}

export interface NetworkOutageCountryStats {
  country_code: string
  country_name_pl: string
  outages: number
  asns: number
  metric_points: number
}

export interface NetworkMetricSummary {
  metric: string
  unit: string
  points: number
  latest_value: number
  latest_period_end: string
}

export interface NetworkIxpTrafficSummary {
  source_key: string
  ixp_id: number | null
  ixp_external_id: string
  ixp_name: string | null
  metric: string
  period_start: string
  period_end: string
  value: number
  unit: string
  sample_kind: string
}

export interface NetworkOutageSourceStats {
  source_key: string
  outages: number
  metrics: number
  ixp_samples: number
  data_available: boolean
}

export interface NetworkOutagesAnalyticsResponse {
  generated_at: string
  gated: boolean
  outages_available: boolean
  metrics_available: boolean
  ixp_traffic_available: boolean
  notices: string[]
  totals: NetworkOutagesTotals
  by_country: NetworkOutageCountryStats[]
  by_metric: NetworkMetricSummary[]
  outages: NetworkOutageEventSummary[]
  ixp_samples: NetworkIxpTrafficSummary[]
  by_source: NetworkOutageSourceStats[]
  freshness: NetworkSource[]
}

export interface NetworkIxpTrafficResponse {
  generated_at: string
  available: boolean
  gated: boolean
  notice: string
  samples: NetworkIxpTrafficSummary[]
}

// ---------------------------------------------------------------------------
// Wave 7 country coverage packs, unit summaries and analytics
// ---------------------------------------------------------------------------

export interface NetworkCoverageUnitSummary {
  unit_id: number
  unit_code: string
  unit_name: string
  country_code: string
  level: string
  technology: string
  metric: string
  value: number
  unit: string
  period_date: string
  geography_type: string
  source_key: string
  has_geometry: boolean
}

export interface NetworkCoveragePackSummary {
  source_key: string
  country_code: string
  license: string | null
  attribution: string | null
  terms_url: string | null
  dataset_version: string | null
  latest_period: string | null
  unit_count: number
  data_available: boolean
}

export interface NetworkCoverageTechStats {
  technology: string
  metric: string
  unit: string
  units: number
  min_value: number
  median_value: number
  max_value: number
  period_max: string
  source_key: string
}

export interface NetworkCoverageCountryStats {
  country_code: string
  country_name_pl: string
  units: number
  latest_period: string
  technology_breakdown: NetworkCoverageTechStats[]
}

export interface NetworkCoverageSourceStats {
  source_key: string
  units: number
  stats: number
  latest_period: string | null
  data_available: boolean
}

export interface NetworkCoverageAnalyticsResponse {
  generated_at: string
  gated: boolean
  available: boolean
  country_code: string | null
  packs: NetworkCoveragePackSummary[]
  by_country: NetworkCoverageCountryStats[]
  by_technology: NetworkCoverageTechStats[]
  by_source: NetworkCoverageSourceStats[]
}

// ---------------------------------------------------------------------------
// Wave 7 network history change events, trend series and user watchlist
// ---------------------------------------------------------------------------

/** One source-gated network change event with sanitized before/after JSON. */
export interface NetworkChangeEventSummary {
  id: number
  entity_type: string
  entity_id: number
  entity_key: string | null
  source_key: string
  change_kind: string
  changed_fields: string[]
  before: unknown
  after: unknown
  snapshot_date: string
  created_at: string
}

/** Server page wrapper for `/api/infra/v1/network/changes`. */
export type NetworkChangeEventPage = Page<NetworkChangeEventSummary>

/** One dated point in a network trend series. */
export interface NetworkTrendPoint {
  period_date: string
  value: number
}

/** One trend series with explicit unit and period-ascending points. */
export interface NetworkTrendSeries {
  metric: string
  entity_type: string
  entity_key: string
  unit: string
  points: NetworkTrendPoint[]
}

/** Source-gated response from `/api/v1/analytics/network/trends`. */
export interface NetworkTrendsResponse {
  generated_at: string
  from: string
  to: string
  metrics: NetworkTrendSeries[]
  available: boolean
  gated: boolean
  notices: string[]
}

/** One active network watchlist entry owned by the current user. */
export interface NetworkWatchlistItem {
  id: number
  watchdog_id: string
  entity_type: string
  entity_key: string
  change_filter: string
  active: boolean
  created_at: string
  updated_at: string
}

/** Body for `POST /api/infra/v1/network/watchlist`. */
export interface CreateNetworkWatchlistRequest {
  watchdog_id: string
  entity_type: string
  entity_key: string
  change_filter: string
}

// ---------------------------------------------------------------------------
// Wave 7 network graph paths, resilience simulation and synthetic path helpers
// ---------------------------------------------------------------------------

/** Simplified GeoJSON LineString geometry of one active network segment. */
export interface NetworkPathGeometry {
  type: string
  coordinates: number[][]
}

/** One active gated segment on a multi-hop network path. */
export interface NetworkPathSegment {
  segment_id: number
  route_id: number
  route_name: string
  route_type: string
  from_city_id: number | null
  from_landing_id: number | null
  from_name: string
  to_city_id: number | null
  to_landing_id: number | null
  to_name: string
  from_country_code: string | null
  to_country_code: string | null
  length_km: number | null
  capacity_gbps: number | null
  fiber_pairs: number | null
  is_approximate: boolean
  geometry_kind: string
  geometry: NetworkPathGeometry
}

/** One simple path between two cities with complete-only metrics. */
export interface NetworkPath {
  hops: number
  segments: NetworkPathSegment[]
  total_length_km: number | null
  bottleneck_capacity_gbps: number | null
  has_approximate_segment: boolean
  complete_capacity: boolean
  source_keys: string[]
}

/** Source-gated response from `/api/infra/v1/network/graph/paths`. */
export interface NetworkPathSearchResponse {
  generated_at: string
  gated: boolean
  from_city_id: number
  to_city_id: number
  max_hops: number
  logical_notice: string
  paths: NetworkPath[]
}

/** Simulated failure target metadata. */
export interface NetworkResilienceRemoved {
  kind: string
  id_code: string
  name: string
}

/** Graph counts before the simulated failure. */
export interface NetworkResilienceBefore {
  routes: number
  landings: number
  connected_pairs: number
}

/** Unaffected and affected counts after the simulated failure. */
export interface NetworkResilienceAfter {
  routes: number
  landings: number
  affected_routes: number
  affected_landings: number
}

/** One route affected by the simulated failure with an uppercase reason code. */
export interface NetworkResilienceRoute {
  route_id: number
  name: string
  reason: string
}

/** One city newly isolated by the simulated failure. */
export interface NetworkIsolatedCity {
  city_id: number
  city_name: string
  country_code: string
}

/** Source-gated response from `/api/infra/v1/network/graph/resilience`. */
export interface NetworkResilienceResponse {
  generated_at: string
  gated: boolean
  removed: NetworkResilienceRemoved
  before: NetworkResilienceBefore
  after: NetworkResilienceAfter
  affected_routes: NetworkResilienceRoute[]
  isolated_cities: NetworkIsolatedCity[]
  logical_notice: string
}

// ---------------------------------------------------------------------------
// Wave 7 admin network data quality, curation, rules and exports
// ---------------------------------------------------------------------------

/** Deterministic source freshness computed from `stale_after_secs`. */
export type NetworkFreshnessStatus = 'FRESH' | 'STALE' | 'UNKNOWN'

/** One network source health row without consent evidence or secrets. */
export interface NetworkSourceHealth {
  key: string
  name: string
  category: string
  license: string | null
  attribution: string | null
  terms_url: string | null
  enabled: boolean
  license_status: string
  consent_required: boolean
  data_freshness: string
  last_success_at: string | null
  stale_after_secs: number | null
  freshness_status: NetworkFreshnessStatus
  age_seconds: number | null
  record_count: number
  data_available: boolean
  notes: string | null
}

/** One sanitized network import run summary. */
export interface NetworkImportRunSummary {
  id: number
  source_key: string
  import_kind: string
  dataset_name: string
  dataset_version: string | null
  file_sha256: string | null
  record_counts: Record<string, unknown>
  status: string
  error?: string
  started_at: string
  finished_at: string | null
}

/** One safe entity row taking part in a conflict candidate. */
export interface NetworkConflictEntity {
  entity_type: string
  id: number
  name: string
  country_code: string | null
  city_name: string | null
  location_precision: string | null
  status: string | null
  source_key: string | null
  facility_type: string | null
  route_type: string | null
  distance_m: number | null
}

/** One deterministic duplicate/conflict candidate for admin review. */
export interface NetworkConflictCandidate {
  conflict_key: string
  entity_type: string
  reason: string
  entities: NetworkConflictEntity[]
}

/** Admin network overview envelope with sources, recent runs and counters. */
export interface NetworkAdminOverview {
  generated_at: string
  sources: NetworkSourceHealth[]
  import_runs_recent: NetworkImportRunSummary[]
  conflicts_count: number
  rules_count: number
}

export type NetworkCurationAction =
  | 'SUPPRESS'
  | 'MERGE'
  | 'APPROXIMATE'
  | 'DISMISS_CONFLICT'

export type NetworkCurationEntityType =
  | 'CITY'
  | 'FACILITY'
  | 'IXP'
  | 'OPERATOR'
  | 'ROUTE'
  | 'LANDING'
  | 'ASN'
  | 'CONFLICT'

/** One persisted admin curation rule. */
export interface NetworkCurationRule {
  id: number
  action: NetworkCurationAction | string
  entity_type: NetworkCurationEntityType | string
  entity_id: number | null
  target_id: number | null
  conflict_key: string | null
  reason: string
  actor_user_id: string | null
  active: boolean
  created_at: string
  updated_at: string
}

/** Body for `POST /api/admin/network/curation`. */
export interface NetworkCurationCreateRequest {
  action: NetworkCurationAction
  entity_type: NetworkCurationEntityType
  entity_id?: number
  target_id?: number
  conflict_key?: string
  reason: string
}

export type NetworkExportDataset =
  | 'routes'
  | 'landings'
  | 'facilities'
  | 'ixps'
  | 'operators'
  | 'coverage'

export type NetworkExportFormat = 'csv' | 'geojson'

export interface NetworkExportInput {
  dataset: NetworkExportDataset
  format: NetworkExportFormat
  source?: string
  country?: string
}
