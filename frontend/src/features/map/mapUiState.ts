import type { GeoPoint } from '@/types/api'

import type { CoverageMetric } from './mapConfig'

export type PanelTab = 'stations' | 'live' | 'scanner' | 'los'
export type MapTool = 'none' | 'scan' | 'los' | 'measure'

/** Maximum number of stations that can be compared side by side. */
export const MAX_COMPARE_STATIONS = 3

export type MeasureMode = 'distance' | 'radius'

/** Ephemeral measurement overlay state while the map measure tool is active. */
export interface MeasureState {
  mode: MeasureMode
  points: GeoPoint[]
  radiusKm: number | null
}

/** The live feature shown in the detail popover and highlighted on the map. */
export type LiveSelection =
  | { kind: 'repeater'; id: string }
  | { kind: 'sonde'; serial: string }
  | { kind: 'websdr'; id: string }
  | { kind: 'aprs'; callsign: string }

/** The station-to-target overlay line drawn after a LOS calculation. */
export interface LosLine {
  from: GeoPoint
  to: GeoPoint
  clear: boolean
}

export function sameLiveSelection(
  left: LiveSelection | null,
  right: LiveSelection | null,
): boolean {
  if (left === right) {
    return true
  }

  if (!left || !right) {
    return false
  }

  if (left.kind === 'repeater' && right.kind === 'repeater') {
    return left.id === right.id
  }

  if (left.kind === 'sonde' && right.kind === 'sonde') {
    return left.serial === right.serial
  }

  if (left.kind === 'websdr' && right.kind === 'websdr') {
    return left.id === right.id
  }

  if (left.kind === 'aprs' && right.kind === 'aprs') {
    return left.callsign === right.callsign
  }

  return false
}

export interface MapFilters {
  kinds: string[]
  statuses: string[]
  sourceTypes: string[]
  showStations: boolean
  showLinks: boolean
  showNetworkSites: boolean
  showLiveRepeaters: boolean
  showSondes: boolean
  showAprs: boolean
  showWebSdrs: boolean
  showMesh: boolean
  showMeshtastic: boolean
  showMeshcore: boolean
  showHotspots: boolean
  showBroadband: boolean
  showOsm: boolean
  showAirports: boolean
  showNavaids: boolean
  showAirspaces: boolean
  /** Default off while Packet Broker data-reuse permission is pending. */
  showLorawanGateways: boolean
  /** NOAA SWPC D-RAP HAF overlay; default off and current-state only. */
  showDrapHaf: boolean
  /** GIOŚ air-quality stations; default off and current-state only. */
  showAirQuality: boolean
  /** UKE DAB+ broadcast sites; default off and current-state only. */
  showBroadcastSites: boolean
  /** UKE DVB-T/T2 broadcast sites; default off and current-state only. */
  showBroadcastDvbSites: boolean
  /** PZK community repeater sites; default off and current-state only. */
  showAmateurNodes: boolean
  /** Phase C12a maritime layers; every sub-layer is default off. */
  showMaritimeZones: boolean
  showMaritimePorts: boolean
  showMaritimeFeatures: boolean
  showMaritimeBathymetry: boolean
  showSeabedHabitats: boolean
  showHumanActivities: boolean
  /** RIPE Atlas probes; default off, current-state only, PL-only tile. */
  showAtlasProbes: boolean
  /** OpenCelliD cells; default off, current-state only, z >= 10. */
  showCellSites: boolean
  /** Unified BTS layer; default off and current-state only. */
  showBtsSites: boolean
  /** Low-zoom BTS clusters; default off, current-state only, z5–9. */
  showBtsClusters: boolean
  /** BTS density heatmap on the unified BTS source; default off, current only. */
  showBtsHeatmap: boolean
  /** Wave 6 Europe network data layers; all default off and current-only. */
  showNetworkCities: boolean
  showNetworkCityBoundaries: boolean
  showNetworkFacilities: boolean
  showNetworkIxps: boolean
  /** Wave 7 Europe fiber routes, submarine cables and landing points; default off, current-only. */
  showFiberRoutes: boolean
  showSubmarineCables: boolean
  showSubmarineLandings: boolean
  /** Wave 7 enriched network layers; default off, current-only. */
  showNetworkPerformance: boolean
  showNetworkCoverage: boolean
  showNetworkAsnPresence: boolean
  showNetworkOutageEvents: boolean
  /** Client-side analytical path highlight; default off, current-only. */
  showPathHighlight: boolean
  /** CelesTrak SGP4 positions; default off, current-state only, z >= 4. */
  showSatellitePositions: boolean
  /** Data-independent Maidenhead locator overlay; default off, allowed in as_of. */
  showMaidenheadGrid: boolean
  showLabels: boolean
}

export interface MapView {
  lat: number
  lon: number
  zoom: number
  bbox: string
}

/** The camera used before the map reports anything, and after a URL reset. */
export const DEFAULT_MAP_VIEW: MapView = {
  lat: 52.0,
  lon: 19.0,
  zoom: 5,
  bbox: '',
}

/** An explicit request to move the map camera, e.g. from a URL popstate. */
export interface MapViewRequest {
  lat: number
  lon: number
  zoom: number
  seq: number
}

export interface MapUiState {
  asOf: string | null
  panel: PanelTab
  panelOpen: boolean
  selectedStationId: string | null
  liveSelection: LiveSelection | null
  /** The unified-BTS site whose map popover is open; current-only. */
  selectedBtsSiteKey: string | null
  filters: MapFilters
  mapView: MapView
  /** URL-owned coverage metric for the network-coverage fill; null = gigabit. */
  coverageMetric: CoverageMetric | null
  /** URL-owned path-highlight parameters (0-based pathIndex, max hops 1–6). */
  pathFrom: number | null
  pathTo: number | null
  pathMaxHops: number | null
  pathIndex: number | null
  /** The latest imperative camera request, distinguished by `seq`. */
  mapViewRequest: MapViewRequest | null
  scanPoint: GeoPoint | null
  scanRadiusKm: number
  losTarget: GeoPoint | null
  losStationId: string | null
  losChannelKey: string | null
  losLine: LosLine | null
  measure: MeasureState | null
  mapTool: MapTool
  /** Bumped by the map search trigger so the station list can focus. */
  searchFocusNonce: number
  /** Whether the map's layer toggles are expanded. */
  layersOpen: boolean
  /** Ephemeral station comparison selection, capped at MAX_COMPARE_STATIONS. */
  compareStationIds: string[]
  /** Display labels kept with the comparison selection without extra fetches. */
  compareStationLabels: Record<string, string>
}

/**
 * Build a fresh copy of the default filter set. The arrays are cloned so a
 * caller mutating `kinds`/`statuses`/`sourceTypes` cannot poison the defaults
 * of another provider instance.
 */
export function createDefaultMapFilters(): MapFilters {
  return {
    kinds: [],
    statuses: [],
    sourceTypes: [],
    showStations: true,
    showLinks: true,
    showNetworkSites: true,
    showLiveRepeaters: true,
    showSondes: true,
    showAprs: false,
    showWebSdrs: true,
    showMesh: false,
    showMeshtastic: true,
    showMeshcore: false,
    showHotspots: true,
    showBroadband: true,
    showOsm: true,
    showAirports: true,
    showNavaids: true,
    showAirspaces: false,
    showLorawanGateways: false,
    showDrapHaf: false,
    showAirQuality: false,
    showBroadcastSites: false,
    showBroadcastDvbSites: false,
    showAmateurNodes: false,
    showMaritimeZones: false,
    showMaritimePorts: false,
    showMaritimeFeatures: false,
    showMaritimeBathymetry: false,
    showSeabedHabitats: false,
    showHumanActivities: false,
    showAtlasProbes: false,
    showCellSites: false,
    showBtsSites: false,
    showBtsClusters: false,
    showBtsHeatmap: false,
    showNetworkCities: false,
    showNetworkCityBoundaries: false,
    showNetworkFacilities: false,
    showNetworkIxps: false,
    showFiberRoutes: false,
    showSubmarineCables: false,
    showSubmarineLandings: false,
    showNetworkPerformance: false,
    showNetworkCoverage: false,
    showNetworkAsnPresence: false,
    showNetworkOutageEvents: false,
    showPathHighlight: false,
    showSatellitePositions: false,
    showMaidenheadGrid: false,
    showLabels: true,
  }
}

export function createDefaultMapUiState(): MapUiState {
  return {
    asOf: null,
    panel: 'stations',
    panelOpen: false,
    selectedStationId: null,
    liveSelection: null,
    selectedBtsSiteKey: null,
    filters: createDefaultMapFilters(),
    coverageMetric: null,
    pathFrom: null,
    pathTo: null,
    pathMaxHops: null,
    pathIndex: null,
    mapView: { ...DEFAULT_MAP_VIEW },
    mapViewRequest: null,
    scanPoint: null,
    scanRadiusKm: 50,
    losTarget: null,
    losStationId: null,
    losChannelKey: null,
    losLine: null,
    measure: null,
    mapTool: 'none',
    searchFocusNonce: 0,
    layersOpen: false,
    compareStationIds: [],
    compareStationLabels: {},
  }
}
