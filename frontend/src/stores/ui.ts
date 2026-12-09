import { create } from 'zustand'

import type { GeoPoint } from '@/types/api'

export type PanelTab = 'stations' | 'live' | 'scanner' | 'los'
export type MapTool = 'none' | 'scan' | 'los'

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
  /** CelesTrak SGP4 positions; default off, current-state only, z >= 4. */
  showSatellitePositions: boolean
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

export interface UiState {
  asOf: string | null
  panel: PanelTab
  panelOpen: boolean
  selectedStationId: string | null
  liveSelection: LiveSelection | null
  /** The unified-BTS site whose map popover is open; current-only. */
  selectedBtsSiteKey: string | null
  /** A deep-linked live item that still needs a fly-to once its data loads. */
  deepLinkLiveFocus: LiveSelection | null
  filters: MapFilters
  mapView: MapView
  /** True when the first map view came from a valid `lat`/`lon`/`z` URL. */
  mapViewFromUrl: boolean
  /** The latest imperative camera request, distinguished by `seq`. */
  mapViewRequest: MapViewRequest | null
  /** Bumped on every UI reset so URL-sync hooks can drop stale bookkeeping. */
  resetNonce: number
  scanPoint: GeoPoint | null
  scanRadiusKm: number
  losTarget: GeoPoint | null
  losStationId: string | null
  losChannelKey: string | null
  losLine: LosLine | null
  mapTool: MapTool
  /** Bumped by the top-bar search trigger so the station list can focus. */
  searchFocusNonce: number
  /** Whether the map's layer toggles are expanded. */
  layersOpen: boolean
  /** Restore every client-only UI field to its initial value. */
  resetUiState: () => void
  setAsOf: (asOf: string | null) => void
  setPanel: (panel: PanelTab) => void
  setPanelOpen: (open: boolean) => void
  setSelectedStationId: (stationId: string | null) => void
  setLiveSelection: (selection: LiveSelection | null) => void
  setSelectedBtsSiteKey: (siteKey: string | null) => void
  setDeepLinkLiveFocus: (selection: LiveSelection | null) => void
  setFilters: (filters: Partial<MapFilters>) => void
  setMapView: (mapView: MapView) => void
  setMapViewFromUrl: (mapViewFromUrl: boolean) => void
  requestMapView: (view: { lat: number; lon: number; zoom: number }) => void
  clearMapViewRequest: (seq: number) => void
  setScanPoint: (point: GeoPoint | null) => void
  setScanRadiusKm: (radiusKm: number) => void
  setLosTarget: (target: GeoPoint | null) => void
  setLosStationId: (stationId: string | null) => void
  setLosChannelKey: (channelKey: string | null) => void
  setLosLine: (line: LosLine | null) => void
  setMapTool: (tool: MapTool) => void
  requestSearchFocus: () => void
  toggleLayers: () => void
}

const initialUiState = {
  asOf: null,
  panel: 'stations',
  panelOpen: false,
  selectedStationId: null,
  liveSelection: null,
  selectedBtsSiteKey: null,
  deepLinkLiveFocus: null,
  filters: {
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
    showSatellitePositions: false,
    showLabels: true,
  },
  mapView: DEFAULT_MAP_VIEW,
  mapViewFromUrl: false,
  mapViewRequest: null,
  resetNonce: 0,
  scanPoint: null,
  scanRadiusKm: 50,
  losTarget: null,
  losStationId: null,
  losChannelKey: null,
  losLine: null,
  mapTool: 'none',
  searchFocusNonce: 0,
  layersOpen: true,
} satisfies Omit<
  UiState,
  | 'resetUiState'
  | 'setAsOf'
  | 'setPanel'
  | 'setPanelOpen'
  | 'setSelectedStationId'
  | 'setLiveSelection'
  | 'setSelectedBtsSiteKey'
  | 'setDeepLinkLiveFocus'
  | 'setFilters'
  | 'setMapView'
  | 'setMapViewFromUrl'
  | 'requestMapView'
  | 'clearMapViewRequest'
  | 'setScanPoint'
  | 'setScanRadiusKm'
  | 'setLosTarget'
  | 'setLosStationId'
  | 'setLosChannelKey'
  | 'setLosLine'
  | 'setMapTool'
  | 'requestSearchFocus'
  | 'toggleLayers'
>

/**
 * Build a fresh copy of the defaults. The whole tree is deep-cloned so a reset
 * cannot hand callers the shared literals (and any future nested filter/map
 * field is cloned too), which they could then mutate.
 */
function createInitialUiState(): typeof initialUiState {
  return structuredClone(initialUiState)
}

// A single monotonic counter keeps request ids unique across store resets and
// component remounts, so an old map instance can never clear a newer request.
let nextMapViewRequestSeq = 0

export const useUiStore = create<UiState>()((set) => ({
  ...createInitialUiState(),
  resetUiState: () =>
    set((state) => ({
      ...createInitialUiState(),
      resetNonce: state.resetNonce + 1,
    })),
  // Live and unified-BTS data have no historical view, so travelling in time
  // drops the live/BTS selection (and with them their popovers and tracks).
  setAsOf: (asOf) =>
    set((state) => ({
      asOf,
      liveSelection: asOf === null ? state.liveSelection : null,
      selectedBtsSiteKey:
        asOf === null ? state.selectedBtsSiteKey : null,
      deepLinkLiveFocus: asOf === null ? state.deepLinkLiveFocus : null,
    })),
  setPanel: (panel) => set({ panel }),
  setPanelOpen: (panelOpen) => set({ panelOpen }),
  // The URL carries at most one selection, so choosing a station clears the
  // live and unified-BTS selections (and vice versa). Either change also
  // cancels a deep-link fly that is still waiting for its detail query.
  setSelectedStationId: (selectedStationId) =>
    set((state) => ({
      selectedStationId,
      liveSelection: selectedStationId === null ? state.liveSelection : null,
      selectedBtsSiteKey:
        selectedStationId === null ? state.selectedBtsSiteKey : null,
      deepLinkLiveFocus:
        selectedStationId === null ? state.deepLinkLiveFocus : null,
    })),
  setLiveSelection: (liveSelection) =>
    set((state) => ({
      liveSelection,
      selectedStationId:
        liveSelection === null ? state.selectedStationId : null,
      selectedBtsSiteKey:
        liveSelection === null ? state.selectedBtsSiteKey : null,
      deepLinkLiveFocus:
        state.deepLinkLiveFocus &&
        sameLiveSelection(state.deepLinkLiveFocus, liveSelection)
          ? state.deepLinkLiveFocus
          : null,
    })),
  // Selecting a unified-BTS site owns the popover: it clears the station and
  // live selections (and any pending deep-link fly) so the URL can never hold
  // two selections at once.
  setSelectedBtsSiteKey: (selectedBtsSiteKey) =>
    set((state) => ({
      selectedBtsSiteKey,
      selectedStationId:
        selectedBtsSiteKey === null ? state.selectedStationId : null,
      liveSelection:
        selectedBtsSiteKey === null ? state.liveSelection : null,
      deepLinkLiveFocus:
        selectedBtsSiteKey === null ? state.deepLinkLiveFocus : null,
    })),
  setDeepLinkLiveFocus: (deepLinkLiveFocus) => set({ deepLinkLiveFocus }),
  setFilters: (filters) =>
    set((state) => ({ filters: { ...state.filters, ...filters } })),
  setMapView: (mapView) => set({ mapView }),
  setMapViewFromUrl: (mapViewFromUrl) => set({ mapViewFromUrl }),
  requestMapView: (view) =>
    set((state) => {
      const current = state.mapViewRequest

      // The router effect and the popstate listener can report the same URL
      // view; keep one request (and one jump) for it.
      if (
        current &&
        current.lat === view.lat &&
        current.lon === view.lon &&
        current.zoom === view.zoom
      ) {
        return {}
      }

      nextMapViewRequestSeq += 1

      return {
        mapViewRequest: { ...view, seq: nextMapViewRequestSeq },
      }
    }),
  clearMapViewRequest: (seq) =>
    set((state) =>
      state.mapViewRequest?.seq === seq ? { mapViewRequest: null } : {},
    ),
  setScanPoint: (scanPoint) => set({ scanPoint }),
  setScanRadiusKm: (scanRadiusKm) => set({ scanRadiusKm }),
  setLosTarget: (losTarget) => set({ losTarget }),
  setLosStationId: (losStationId) => set({ losStationId }),
  setLosChannelKey: (losChannelKey) => set({ losChannelKey }),
  setLosLine: (losLine) => set({ losLine }),
  setMapTool: (mapTool) => set({ mapTool }),
  requestSearchFocus: () =>
    set((state) => ({ searchFocusNonce: state.searchFocusNonce + 1 })),
  toggleLayers: () => set((state) => ({ layersOpen: !state.layersOpen })),
}))
