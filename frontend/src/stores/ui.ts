import { create } from 'zustand'

import type { GeoPoint } from '@/types/api'

export type PanelTab = 'stations' | 'scanner' | 'los'
export type MapTool = 'none' | 'scan' | 'los'

/** The station-to-target overlay line drawn after a LOS calculation. */
export interface LosLine {
  from: GeoPoint
  to: GeoPoint
  clear: boolean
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
  showWebSdrs: boolean
  showLabels: boolean
}

export interface MapView {
  lat: number
  lon: number
  zoom: number
  bbox: string
}

export interface UiState {
  asOf: string | null
  panel: PanelTab
  panelOpen: boolean
  selectedStationId: string | null
  filters: MapFilters
  mapView: MapView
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
  setAsOf: (asOf: string | null) => void
  setPanel: (panel: PanelTab) => void
  setPanelOpen: (open: boolean) => void
  setSelectedStationId: (stationId: string | null) => void
  setFilters: (filters: Partial<MapFilters>) => void
  setMapView: (mapView: MapView) => void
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
  filters: {
    kinds: [],
    statuses: [],
    sourceTypes: [],
    showStations: true,
    showLinks: true,
    showNetworkSites: true,
    showLiveRepeaters: true,
    showSondes: true,
    showWebSdrs: true,
    showLabels: true,
  },
  mapView: { lat: 52.0, lon: 19.0, zoom: 5, bbox: '' },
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
  | 'setAsOf'
  | 'setPanel'
  | 'setPanelOpen'
  | 'setSelectedStationId'
  | 'setFilters'
  | 'setMapView'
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

export const useUiStore = create<UiState>()((set) => ({
  ...initialUiState,
  filters: { ...initialUiState.filters },
  mapView: { ...initialUiState.mapView },
  setAsOf: (asOf) => set({ asOf }),
  setPanel: (panel) => set({ panel }),
  setPanelOpen: (panelOpen) => set({ panelOpen }),
  setSelectedStationId: (selectedStationId) => set({ selectedStationId }),
  setFilters: (filters) =>
    set((state) => ({ filters: { ...state.filters, ...filters } })),
  setMapView: (mapView) => set({ mapView }),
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
