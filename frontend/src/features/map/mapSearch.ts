import { normalizeAsOf } from '@/features/time/date'

import { MAP_MAX_ZOOM, isCoverageMetric, type CoverageMetric } from './mapConfig'
import {
  createDefaultMapFilters,
  type LiveSelection,
  type MapFilters,
  type PanelTab,
} from './mapUiState'

export const AS_OF_PARAM = 'as_of'
export const PANEL_PARAM = 'panel'
/** Explicit marker for a selection whose analysis panel was closed by the user. */
export const PANEL_CLOSED_PARAM = 'panel_closed'
export const STATION_PARAM = 'station'
export const LIVE_PARAM = 'live'
export const BTS_PARAM = 'bts'
export const LAT_PARAM = 'lat'
export const LON_PARAM = 'lon'
export const ZOOM_PARAM = 'z'
export const LAYERS_PARAM = 'layers'
export const COVERAGE_METRIC_PARAM = 'coverageMetric'
export const PATH_FROM_PARAM = 'pathFrom'
export const PATH_TO_PARAM = 'pathTo'
export const PATH_MAX_HOPS_PARAM = 'pathMaxHops'
export const PATH_MIN_HOPS_PARAM = 'pathMinHops'
export const PATH_INDEX_PARAM = 'pathIndex'
/** The BTS page detail selection; stripped on logout like the map params. */
export const BTS_SITE_PARAM = 'site'
export const COVERAGE_METRIC_ERROR =
  'coverageMetric must be one of gigabit, ftth, 5g, fwa'

export const PANEL_TABS: readonly PanelTab[] = [
  'stations',
  'live',
  'scanner',
  'los',
]

export const MAP_SEARCH_PARAM_KEYS = [
  AS_OF_PARAM,
  PANEL_PARAM,
  STATION_PARAM,
  LIVE_PARAM,
  BTS_PARAM,
  LAT_PARAM,
  LON_PARAM,
  ZOOM_PARAM,
  LAYERS_PARAM,
  PANEL_CLOSED_PARAM,
  COVERAGE_METRIC_PARAM,
  PATH_FROM_PARAM,
  PATH_TO_PARAM,
  PATH_MAX_HOPS_PARAM,
  PATH_MIN_HOPS_PARAM,
  PATH_INDEX_PARAM,
] as const

/**
 * Parameters owned by the signed-in map selection/camera. `as_of` is
 * intentionally not included: historical time is a shared view preference,
 * while selections/camera belong to a session and are cleared on logout.
 */
export const MAP_SESSION_PARAM_KEYS = [
  STATION_PARAM,
  LIVE_PARAM,
  BTS_PARAM,
  PANEL_PARAM,
  PANEL_CLOSED_PARAM,
  LAT_PARAM,
  LON_PARAM,
  ZOOM_PARAM,
  LAYERS_PARAM,
  COVERAGE_METRIC_PARAM,
  PATH_FROM_PARAM,
  PATH_TO_PARAM,
  PATH_MAX_HOPS_PARAM,
  PATH_MIN_HOPS_PARAM,
  PATH_INDEX_PARAM,
  BTS_SITE_PARAM,
] as const

export type MapLayerKey = (
  typeof LAYER_FILTERS
)[number]['key']

/**
 * URL layer keys mapped to the boolean map filter fields. The URL is the
 * durable source of truth; MapUiProvider mirrors the parsed URL layers for
 * MapView and the layer manager.
 */
export const LAYER_FILTERS = [
  { key: 'stations', filter: 'showStations' },
  { key: 'links', filter: 'showLinks' },
  { key: 'bts', filter: 'showBtsSites' },
  { key: 'bts-clusters', filter: 'showBtsClusters' },
  { key: 'bts-heatmap', filter: 'showBtsHeatmap' },
  { key: 'network-sites', filter: 'showNetworkSites' },
  { key: 'network-cities', filter: 'showNetworkCities' },
  { key: 'network-city-boundaries', filter: 'showNetworkCityBoundaries' },
  { key: 'network-facilities', filter: 'showNetworkFacilities' },
  { key: 'network-ixps', filter: 'showNetworkIxps' },
  { key: 'fiber-routes', filter: 'showFiberRoutes' },
  { key: 'submarine-cables', filter: 'showSubmarineCables' },
  { key: 'submarine-landings', filter: 'showSubmarineLandings' },
  { key: 'network-performance', filter: 'showNetworkPerformance' },
  { key: 'network-coverage', filter: 'showNetworkCoverage' },
  { key: 'network-asn-presence', filter: 'showNetworkAsnPresence' },
  { key: 'network-outage-events', filter: 'showNetworkOutageEvents' },
  { key: 'path-highlight', filter: 'showPathHighlight' },
  { key: 'repeaters', filter: 'showLiveRepeaters' },
  { key: 'sondes', filter: 'showSondes' },
  { key: 'aprs', filter: 'showAprs' },
  { key: 'mesh', filter: 'showMesh' },
  { key: 'meshtastic', filter: 'showMeshtastic' },
  { key: 'meshcore', filter: 'showMeshcore' },
  { key: 'websdrs', filter: 'showWebSdrs' },
  { key: 'hotspots', filter: 'showHotspots' },
  { key: 'broadband', filter: 'showBroadband' },
  { key: 'osm', filter: 'showOsm' },
  { key: 'airports', filter: 'showAirports' },
  { key: 'navaids', filter: 'showNavaids' },
  { key: 'airspaces', filter: 'showAirspaces' },
  { key: 'lorawan', filter: 'showLorawanGateways' },
  { key: 'drap-haf', filter: 'showDrapHaf' },
  { key: 'air-quality', filter: 'showAirQuality' },
  { key: 'broadcast-dab', filter: 'showBroadcastSites' },
  { key: 'broadcast-dvb', filter: 'showBroadcastDvbSites' },
  { key: 'amateur-nodes', filter: 'showAmateurNodes' },
  { key: 'maritime-zones', filter: 'showMaritimeZones' },
  { key: 'maritime-ports', filter: 'showMaritimePorts' },
  { key: 'maritime-features', filter: 'showMaritimeFeatures' },
  { key: 'maritime-bathymetry', filter: 'showMaritimeBathymetry' },
  { key: 'seabed-habitats', filter: 'showSeabedHabitats' },
  { key: 'human-activities', filter: 'showHumanActivities' },
  { key: 'atlas-probes', filter: 'showAtlasProbes' },
  { key: 'cell-sites', filter: 'showCellSites' },
  { key: 'satellite-positions', filter: 'showSatellitePositions' },
  { key: 'maidenhead-grid', filter: 'showMaidenheadGrid' },
  { key: 'labels', filter: 'showLabels' },
] as const satisfies ReadonlyArray<{
  key: string
  filter: keyof MapFilters
}>

const LAYER_KEY_SET = new Set<string>(
  LAYER_FILTERS.map((entry) => entry.key),
)

export interface MapSearch {
  asOf: string | null
  panel: PanelTab | null
  /**
   * Selection-owned panel explicitly closed by the user. This distinguishes a
   * closed panel from a fresh `?station=`/`?live=` deep link, which opens the
   * panel automatically.
   */
  panelClosed?: boolean
  station: string | null
  live: LiveSelection | null
  bts: string | null
  lat: number | null
  lon: number | null
  z: number | null
  layers: string[] | null
  coverageMetric: CoverageMetric | null
  /** Parsed path-highlight params (pathMinHops is accepted as maxHops alias). */
  pathFrom: number | null
  pathTo: number | null
  pathMaxHops: number | null
  pathIndex: number | null
}

export interface ParsedMapSearch {
  value: MapSearch
  invalidKeys: string[]
}

export function emptyMapSearch(): MapSearch {
  return {
    asOf: null,
    panel: null,
    station: null,
    live: null,
    bts: null,
    lat: null,
    lon: null,
    z: null,
    layers: null,
    coverageMetric: null,
    pathFrom: null,
    pathTo: null,
    pathMaxHops: null,
    pathIndex: null,
  }
}

export function isPanelTab(value: string | null): value is PanelTab {
  return value !== null && (PANEL_TABS as readonly string[]).includes(value)
}

export function isMapLayerKey(value: string): value is MapLayerKey {
  return LAYER_KEY_SET.has(value)
}

/** Return layer keys in canonical order without duplicates/unknown keys. */
export function normalizeLayerKeys(values: readonly string[]): MapLayerKey[] {
  const selected = new Set(values.map((value) => value.trim()))
  return LAYER_FILTERS.map((entry) => entry.key).filter((key) =>
    selected.has(key),
  ) as MapLayerKey[]
}

export function layersFromFilters(filters: MapFilters): MapLayerKey[] {
  return LAYER_FILTERS.filter(
    (entry) => filters[entry.filter as keyof MapFilters] === true,
  ).map((entry) => entry.key) as MapLayerKey[]
}

/** The canonical active layers of a fresh map session. */
export const DEFAULT_MAP_LAYERS: readonly MapLayerKey[] =
  layersFromFilters(createDefaultMapFilters())

/**
 * Build the canonical layer set for a shared map link: the default active
 * layers plus explicitly requested layers. Content pages are outside `/map`
 * and no longer own a global layer store, so links must carry the complete
 * explicit layer set instead of mutating pre-navigation state.
 */
export function defaultMapLayersWith(
  ...requested: MapLayerKey[]
): MapLayerKey[] {
  return normalizeLayerKeys([...DEFAULT_MAP_LAYERS, ...requested])
}

/**
 * Build a filter patch from a URL layer list. Every layer boolean is set from
 * membership, so omitted keys explicitly turn their layer off.
 */
export function filtersFromLayers(
  base: MapFilters,
  layers: readonly string[],
): MapFilters {
  const active = new Set(normalizeLayerKeys(layers))
  const next = { ...base }

  for (const entry of LAYER_FILTERS) {
    ;(next as Record<string, unknown>)[entry.filter] = active.has(entry.key)
  }

  return next
}

/**
 * Parse the `live` query parameter. The format is `repeater:<id>`,
 * `sonde:<serial>`, `aprs:<callsign>`, or `websdr:<id>`; anything else is
 * ignored. Values are trimmed and IDs may not contain another separator.
 */
export function parseLiveParam(value: string | null): LiveSelection | null {
  if (!value) {
    return null
  }

  const trimmed = value.trim()
  if (!trimmed) {
    return null
  }

  const separator = trimmed.indexOf(':')
  if (separator <= 0 || separator === trimmed.length - 1) {
    return null
  }

  const kind = trimmed.slice(0, separator)
  const id = trimmed.slice(separator + 1).trim()
  if (!id || id.includes(':')) {
    return null
  }

  switch (kind) {
    case 'repeater':
      return { kind: 'repeater', id }
    case 'sonde':
      return { kind: 'sonde', serial: id }
    case 'aprs':
      return { kind: 'aprs', callsign: id }
    case 'websdr':
      return { kind: 'websdr', id }
    default:
      return null
  }
}

/** Serialize a live selection back into the `live` query parameter format. */
export function formatLiveParam(selection: LiveSelection): string {
  switch (selection.kind) {
    case 'repeater':
      return `repeater:${selection.id}`
    case 'sonde':
      return `sonde:${selection.serial}`
    case 'aprs':
      return `aprs:${selection.callsign}`
    case 'websdr':
      return `websdr:${selection.id}`
  }
}

function parseNumberParam(value: string | null): number | null {
  if (value === null) {
    return null
  }

  const trimmed = value.trim()
  if (!trimmed) {
    return null
  }

  const parsed = Number(trimmed)
  return Number.isFinite(parsed) ? parsed : null
}

function formatNumber(value: number): string {
  return String(Number(value.toFixed(6)))
}

function isValidLatitude(value: number): boolean {
  return value >= -90 && value <= 90
}

function isValidLongitude(value: number): boolean {
  return value >= -180 && value <= 180
}

function isValidZoom(value: number): boolean {
  return value >= 0 && value <= MAP_MAX_ZOOM
}

function parsePositiveIdParam(value: string | null): number | null {
  if (value === null) {
    return null
  }
  const trimmed = value.trim()
  if (!/^[1-9]\d*$/.test(trimmed)) {
    return null
  }
  const parsed = Number(trimmed)
  return Number.isSafeInteger(parsed) && parsed > 0 ? parsed : null
}

function parseBoundedIntParam(
  value: string | null,
  min: number,
  max: number,
): number | null {
  if (value === null) {
    return null
  }
  const trimmed = value.trim()
  if (!/^[+-]?\d+$/.test(trimmed)) {
    return null
  }
  const parsed = Number(trimmed)
  return Number.isSafeInteger(parsed) && parsed >= min && parsed <= max
    ? parsed
    : null
}

/**
 * Parse the map query string into canonical state. Existing parameter names
 * and formats are preserved. Keys that are malformed or conflict with a
 * higher-precedence selection are reported in `invalidKeys` and dropped from
 * `value`; the page rewrites the URL once with the canonical form.
 */
export function parseMapSearch(search: string): ParsedMapSearch {
  const params = new URLSearchParams(search)
  const value = emptyMapSearch()
  const invalid = new Set<string>()

  if (params.has(AS_OF_PARAM)) {
    const raw = params.get(AS_OF_PARAM) ?? ''
    const normalized = normalizeAsOf(raw.trim())
    if (normalized === null) {
      invalid.add(AS_OF_PARAM)
    } else {
      value.asOf = normalized
    }
  }

  if (params.has(PANEL_PARAM)) {
    const raw = params.get(PANEL_PARAM)
    if (isPanelTab(raw)) {
      value.panel = raw
    } else {
      invalid.add(PANEL_PARAM)
    }
  }

  if (params.has(STATION_PARAM)) {
    const raw = params.get(STATION_PARAM)?.trim() ?? ''
    if (raw) {
      value.station = raw
    } else {
      invalid.add(STATION_PARAM)
    }
  }

  if (params.has(LIVE_PARAM)) {
    const parsed = parseLiveParam(params.get(LIVE_PARAM))
    if (parsed) {
      value.live = parsed
    } else {
      invalid.add(LIVE_PARAM)
    }
  }

  if (params.has(BTS_PARAM)) {
    const raw = params.get(BTS_PARAM)?.trim() ?? ''
    if (raw) {
      value.bts = raw
    } else {
      invalid.add(BTS_PARAM)
    }
  }

  // The URL carries at most one selection. Precedence is stable: `live` beats
  // `station`, which beats the unified-BTS `bts` key. `panel` is independent:
  // a selection can coexist with any visible analysis tab (or be explicitly
  // closed via `panel_closed`).
  if (value.live) {
    if (params.has(STATION_PARAM)) {
      invalid.add(STATION_PARAM)
    }
    if (params.has(BTS_PARAM)) {
      invalid.add(BTS_PARAM)
    }
    value.station = null
    value.bts = null
  } else if (value.station) {
    if (params.has(BTS_PARAM)) {
      invalid.add(BTS_PARAM)
    }
    value.bts = null
  }

  if (params.has(PANEL_CLOSED_PARAM)) {
    const raw = params.get(PANEL_CLOSED_PARAM)
    const autoOpenSelection = Boolean(value.station || value.live)
    if (raw === '1' && autoOpenSelection && value.panel === null) {
      value.panelClosed = true
    } else {
      invalid.add(PANEL_CLOSED_PARAM)
    }
  }

  const hasLat = params.has(LAT_PARAM)
  const hasLon = params.has(LON_PARAM)
  const hasZoom = params.has(ZOOM_PARAM)

  if (hasLat || hasLon || hasZoom) {
    const lat = parseNumberParam(params.get(LAT_PARAM))
    const lon = parseNumberParam(params.get(LON_PARAM))
    const zoom = parseNumberParam(params.get(ZOOM_PARAM))

    if (
      lat === null ||
      lon === null ||
      zoom === null ||
      !isValidLatitude(lat) ||
      !isValidLongitude(lon) ||
      !isValidZoom(zoom)
    ) {
      if (hasLat) invalid.add(LAT_PARAM)
      if (hasLon) invalid.add(LON_PARAM)
      if (hasZoom) invalid.add(ZOOM_PARAM)
    } else {
      value.lat = lat
      value.lon = lon
      value.z = zoom
    }
  }

  if (params.has(LAYERS_PARAM)) {
    const raw = params.get(LAYERS_PARAM) ?? ''
    if (raw.trim() === '') {
      value.layers = []
    } else {
      const parts = raw.split(',')
      const tokens = parts.map((part) => part.trim())
      if (
        parts.some((part) => part.trim() === '') ||
        tokens.some((token) => !isMapLayerKey(token))
      ) {
        invalid.add(LAYERS_PARAM)
      } else {
        value.layers = normalizeLayerKeys(tokens)
      }
    }
  }

  if (params.has(COVERAGE_METRIC_PARAM)) {
    const raw = params.get(COVERAGE_METRIC_PARAM)?.trim() ?? ''
    if (raw !== '') {
      if (isCoverageMetric(raw)) {
        value.coverageMetric = raw
      } else {
        invalid.add(COVERAGE_METRIC_PARAM)
      }
    }
  }

  if (params.has(PATH_FROM_PARAM)) {
    const parsed = parsePositiveIdParam(params.get(PATH_FROM_PARAM))
    if (parsed !== null) {
      value.pathFrom = parsed
    } else {
      invalid.add(PATH_FROM_PARAM)
    }
  }

  if (params.has(PATH_TO_PARAM)) {
    const parsed = parsePositiveIdParam(params.get(PATH_TO_PARAM))
    if (parsed !== null) {
      value.pathTo = parsed
    } else {
      invalid.add(PATH_TO_PARAM)
    }
  }

  if (params.has(PATH_MAX_HOPS_PARAM)) {
    const parsed = parseBoundedIntParam(params.get(PATH_MAX_HOPS_PARAM), 1, 6)
    if (parsed !== null) {
      value.pathMaxHops = parsed
    } else {
      invalid.add(PATH_MAX_HOPS_PARAM)
    }
  }

  if (params.has(PATH_MIN_HOPS_PARAM)) {
    const parsed = parseBoundedIntParam(params.get(PATH_MIN_HOPS_PARAM), 1, 6)
    if (parsed === null) {
      invalid.add(PATH_MIN_HOPS_PARAM)
    } else if (value.pathMaxHops === null) {
      // Task 21 link alias: pathMinHops carries the max_hops value and
      // canonicalizes to the Task 25 pathMaxHops key.
      value.pathMaxHops = parsed
    } else if (value.pathMaxHops !== parsed) {
      invalid.add(PATH_MIN_HOPS_PARAM)
    }
  }

  if (params.has(PATH_INDEX_PARAM)) {
    const parsed = parseBoundedIntParam(
      params.get(PATH_INDEX_PARAM),
      0,
      Number.MAX_SAFE_INTEGER,
    )
    if (parsed !== null) {
      value.pathIndex = parsed
    } else {
      invalid.add(PATH_INDEX_PARAM)
    }
  }

  return {
    value,
    invalidKeys: MAP_SEARCH_PARAM_KEYS.filter((key) => invalid.has(key)),
  }
}

/**
 * Serialize canonical map state, omitting unset/default fields. Unknown or
 * malformed values are omitted instead of producing an unparseable URL.
 */
export function buildMapSearch(state: MapSearch): URLSearchParams {
  const params = new URLSearchParams()
  const asOf = normalizeAsOf(state.asOf)

  if (asOf !== null) {
    params.set(AS_OF_PARAM, asOf)
  }

  if (isPanelTab(state.panel)) {
    params.set(PANEL_PARAM, state.panel)
  }

  const station = state.station?.trim()
  if (station) {
    params.set(STATION_PARAM, station)
  }

  if (state.live) {
    const formatted = formatLiveParam(state.live)
    if (parseLiveParam(formatted)) {
      params.set(LIVE_PARAM, formatted)
    }
  }

  const bts = state.bts?.trim()
  if (bts) {
    params.set(BTS_PARAM, bts)
  }

  if (
    state.lat !== null &&
    state.lon !== null &&
    state.z !== null &&
    Number.isFinite(state.lat) &&
    Number.isFinite(state.lon) &&
    Number.isFinite(state.z) &&
    isValidLatitude(state.lat) &&
    isValidLongitude(state.lon) &&
    isValidZoom(state.z)
  ) {
    params.set(LAT_PARAM, formatNumber(state.lat))
    params.set(LON_PARAM, formatNumber(state.lon))
    params.set(ZOOM_PARAM, formatNumber(state.z))
  }

  if (state.layers !== null) {
    const layers = normalizeLayerKeys(state.layers)
    if (layers.length > 0) {
      params.set(LAYERS_PARAM, layers.join(','))
    } else if (state.layers.length === 0) {
      // An explicit empty list means every layer is off; preserve it so it is
      // distinguishable from an absent param (which means the defaults).
      params.set(LAYERS_PARAM, '')
    }
  }

  if (
    state.panelClosed &&
    !isPanelTab(state.panel) &&
    Boolean(station || state.live)
  ) {
    params.set(PANEL_CLOSED_PARAM, '1')
  }

  if (state.coverageMetric && isCoverageMetric(state.coverageMetric)) {
    params.set(COVERAGE_METRIC_PARAM, state.coverageMetric)
  }

  const pathFrom = parsePositiveIdParam(
    state.pathFrom === null ? null : String(state.pathFrom),
  )
  if (pathFrom !== null) {
    params.set(PATH_FROM_PARAM, String(pathFrom))
  }
  const pathTo = parsePositiveIdParam(
    state.pathTo === null ? null : String(state.pathTo),
  )
  if (pathTo !== null) {
    params.set(PATH_TO_PARAM, String(pathTo))
  }
  const pathMaxHops = parseBoundedIntParam(
    state.pathMaxHops === null ? null : String(state.pathMaxHops),
    1,
    6,
  )
  if (pathMaxHops !== null) {
    params.set(PATH_MAX_HOPS_PARAM, String(pathMaxHops))
  }
  const pathIndex = parseBoundedIntParam(
    state.pathIndex === null ? null : String(state.pathIndex),
    0,
    Number.MAX_SAFE_INTEGER,
  )
  if (pathIndex !== null) {
    params.set(PATH_INDEX_PARAM, String(pathIndex))
  }

  return params
}

/** Remove session-owned map/BTS selection params while preserving others. */
export function stripMapSessionParams(search: string): string {
  const params = new URLSearchParams(search)

  for (const key of MAP_SESSION_PARAM_KEYS) {
    params.delete(key)
  }

  return params.toString()
}

const MAP_SEARCH_PARAM_KEY_SET = new Set<string>(MAP_SEARCH_PARAM_KEYS)

/**
 * Validate a raw durable map query string using the same allowlist rules as
 * the backend saved-view/default-map-query validator. Returns a safe reason
 * when invalid, or null when the query can be stored verbatim.
 */
export function mapQueryValidationError(raw: string): string | null {
  if (raw.startsWith('?')) {
    return "query must not start with a leading '?'"
  }

  if ([...raw].length > 2000) {
    return 'query must be at most 2000 characters'
  }

  const seen = new Set<string>()
  for (const [key, value] of new URLSearchParams(raw)) {
    if (!MAP_SEARCH_PARAM_KEY_SET.has(key)) {
      return 'query parameter is not allowed'
    }
    if (seen.has(key)) {
      return 'query parameters must not repeat'
    }
    seen.add(key)
    if (key === COVERAGE_METRIC_PARAM) {
      const metric = value.trim()
      if (metric !== '' && !isCoverageMetric(metric)) {
        return COVERAGE_METRIC_ERROR
      }
    }
  }

  return null
}

/**
 * Keep only durable map search params for a saved view. Values are preserved
 * as-is; BTS `site`, unknown keys, and duplicate keys are dropped because the
 * backend allowlist (`ALLOWED_VIEW_KEYS`) rejects them.
 */
export function savedViewQueryFromSearch(search: string): string {
  const params = new URLSearchParams(search)
  const seen = new Set<string>()
  const filtered = new URLSearchParams()

  for (const [key, value] of params) {
    if (!MAP_SEARCH_PARAM_KEY_SET.has(key) || seen.has(key)) {
      continue
    }
    if (key === COVERAGE_METRIC_PARAM) {
      const metric = value.trim()
      if (metric !== '' && !isCoverageMetric(metric)) {
        continue
      }
    }
    seen.add(key)
    filtered.append(key, value)
  }

  return filtered.toString()
}
