import {
  createContext,
  useContext,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  type ReactNode,
} from 'react'
import { toast } from 'sonner'

import { haversineMeters } from '@/lib/geo'
import type { GeoPoint } from '@/types/api'

import {
  DEFAULT_MAP_LAYERS,
  filtersFromLayers,
  type MapSearch,
} from './mapSearch'
import type { CoverageMetric } from './mapConfig'
import {
  createDefaultMapFilters,
  createDefaultMapUiState,
  DEFAULT_MAP_VIEW,
  MAX_COMPARE_STATIONS,
  type LiveSelection,
  type LosLine,
  type MapFilters,
  type MapTool,
  type MapUiState,
  type MapView,
  type MapViewRequest,
  type MeasureMode,
  type MeasureState,
  type PanelTab,
} from './mapUiState'

export type {
  LiveSelection,
  LosLine,
  MapFilters,
  MapTool,
  MapUiState,
  MapView,
  MapViewRequest,
  MeasureMode,
  MeasureState,
  PanelTab,
} from './mapUiState'
export {
  createDefaultMapFilters,
  createDefaultMapUiState,
  DEFAULT_MAP_VIEW,
  MAX_COMPARE_STATIONS,
  sameLiveSelection,
} from './mapUiState'

export interface MapUiActions {
  /** Restore every client-only UI field to its initial value. */
  resetUiState: () => void
  setAsOf: (asOf: string | null) => void
  setPanel: (panel: PanelTab) => void
  setPanelOpen: (open: boolean) => void
  setSelectedStationId: (stationId: string | null) => void
  setLiveSelection: (selection: LiveSelection | null) => void
  setSelectedBtsSiteKey: (siteKey: string | null) => void
  setFilters: (filters: Partial<MapFilters>) => void
  setMapView: (mapView: MapView) => void
  requestMapView: (view: { lat: number; lon: number; zoom: number }) => void
  clearMapViewRequest: (seq: number) => void
  setScanPoint: (point: GeoPoint | null) => void
  setScanRadiusKm: (radiusKm: number) => void
  setLosTarget: (target: GeoPoint | null) => void
  setLosStationId: (stationId: string | null) => void
  setLosChannelKey: (channelKey: string | null) => void
  setLosLine: (line: LosLine | null) => void
  startMeasure: (mode: MeasureMode) => void
  addMeasurePoint: (point: GeoPoint) => void
  setMeasureRadiusKm: (radiusKm: number) => void
  clearMeasure: () => void
  setMapTool: (tool: MapTool) => void
  requestSearchFocus: () => void
  setLayersOpen: (open: boolean) => void
  toggleLayers: () => void
  toggleCompareStation: (stationId: string, label?: string) => void
  clearCompareStations: () => void
  /**
   * Apply the durable fields parsed from the map URL. Used by MapPage when
   * the router URL is the source of truth (deep links, back/forward).
   */
  applyUrlSearch: (value: MapSearch, firstApplication: boolean) => void
}

export type MapUiContextValue = MapUiState & MapUiActions

/** Durable selection, panel and time-travel slice. */
export type MapUiSelection = Pick<
  MapUiState,
  | 'asOf'
  | 'panel'
  | 'panelOpen'
  | 'selectedStationId'
  | 'liveSelection'
  | 'selectedBtsSiteKey'
>

/** Map camera state and the latest imperative camera request. */
export type MapUiCamera = Pick<MapUiState, 'mapView' | 'mapViewRequest'>

/** Scanner point and radius mirrored between the map overlay and the form. */
export type MapUiScan = Pick<MapUiState, 'scanPoint' | 'scanRadiusKm'>

/** LOS form selections that are independent from the map overlay line. */
export type MapUiLosForm = Pick<
  MapUiState,
  'losTarget' | 'losStationId' | 'losChannelKey'
>

/** Ephemeral station comparison selection and its display labels. */
export type MapUiCompare = {
  ids: string[]
  labels: Record<string, string>
}

/** URL-owned network view parameters shared with MapView/path fetching. */
export interface MapUiNetworkView {
  coverageMetric: CoverageMetric | null
  pathFrom: number | null
  pathTo: number | null
  pathMaxHops: number | null
  pathIndex: number | null
}

/** Short-lived interaction state (scan/LOS/tool/drawer/search focus). */
export type MapUiEphemeral = Pick<
  MapUiState,
  | 'scanPoint'
  | 'scanRadiusKm'
  | 'losTarget'
  | 'losStationId'
  | 'losChannelKey'
  | 'losLine'
  | 'measure'
  | 'mapTool'
  | 'searchFocusNonce'
  | 'layersOpen'
>

export type MapUiInitialState = Omit<Partial<MapUiState>, 'filters'> & {
  filters?: Partial<MapFilters>
}

interface InternalMapUiState extends MapUiState {
  /**
   * Monotonic per-provider request sequence so an older map instance can never
   * clear a newer URL camera request.
   */
  viewRequestSeq: number
}

type MapUiAction =
  | { type: 'reset' }
  | { type: 'setAsOf'; asOf: string | null }
  | { type: 'setPanel'; panel: PanelTab }
  | { type: 'setPanelOpen'; open: boolean }
  | { type: 'setSelectedStationId'; stationId: string | null }
  | { type: 'setLiveSelection'; selection: LiveSelection | null }
  | { type: 'setSelectedBtsSiteKey'; siteKey: string | null }
  | { type: 'setFilters'; filters: Partial<MapFilters> }
  | { type: 'setMapView'; mapView: MapView }
  | {
      type: 'requestMapView'
      view: { lat: number; lon: number; zoom: number }
    }
  | { type: 'clearMapViewRequest'; seq: number }
  | { type: 'setScanPoint'; point: GeoPoint | null }
  | { type: 'setScanRadiusKm'; radiusKm: number }
  | { type: 'setLosTarget'; target: GeoPoint | null }
  | { type: 'setLosStationId'; stationId: string | null }
  | { type: 'setLosChannelKey'; channelKey: string | null }
  | { type: 'setLosLine'; line: LosLine | null }
  | { type: 'startMeasure'; mode: MeasureMode }
  | { type: 'addMeasurePoint'; point: GeoPoint }
  | { type: 'setMeasureRadiusKm'; radiusKm: number }
  | { type: 'clearMeasure' }
  | { type: 'setMapTool'; tool: MapTool }
  | { type: 'requestSearchFocus' }
  | { type: 'setLayersOpen'; open: boolean }
  | { type: 'toggleLayers' }
  | { type: 'toggleCompareStation'; stationId: string; label?: string }
  | { type: 'clearCompareStations' }
  | {
      type: 'applyUrl'
      value: MapSearch
      firstApplication: boolean
    }

const DEFAULT_CAMERA = {
  lat: DEFAULT_MAP_VIEW.lat,
  lon: DEFAULT_MAP_VIEW.lon,
  zoom: DEFAULT_MAP_VIEW.zoom,
}

function sameCamera(
  left: { lat: number; lon: number; zoom: number },
  right: { lat: number; lon: number; zoom: number },
): boolean {
  return (
    left.lat === right.lat &&
    left.lon === right.lon &&
    left.zoom === right.zoom
  )
}

function requestViewInState(
  state: InternalMapUiState,
  view: { lat: number; lon: number; zoom: number },
): InternalMapUiState {
  const current = state.mapViewRequest

  // The router effect and the popstate listener can report the same URL view;
  // keep one request (and one jump) for it.
  if (current && sameCamera(current, view)) {
    return state
  }

  const seq = state.viewRequestSeq + 1
  return {
    ...state,
    mapViewRequest: { ...view, seq },
    viewRequestSeq: seq,
  }
}

/**
 * Pure URL -> UI application shared by the provider reducer and MapPage's
 * bridge bookkeeping. Durable fields are replaced from the parsed URL while
 * ephemeral session state (scan/LOS/tool/drawer) stays untouched.
 */
export function applyMapSearchState(
  state: InternalMapUiState,
  value: MapSearch,
  firstApplication: boolean,
): InternalMapUiState {
  // Defensive precedence even if an unparsed target reaches the provider:
  // live beats station beats unified BTS.
  const liveSelection = value.live
  const selectedStationId = liveSelection ? null : value.station
  const selectedBtsSiteKey =
    liveSelection || selectedStationId ? null : value.bts

  // Layers are applied as a complete boolean set; invalid/absent layers fall
  // back to defaults. A BTS deep link still reveals its canonical site layer
  // so the selected popover is anchored to a visible marker.
  const baseLayers =
    value.layers !== null
      ? filtersFromLayers(state.filters, value.layers)
      : filtersFromLayers(state.filters, DEFAULT_MAP_LAYERS)
  const nextFilters =
    selectedBtsSiteKey && !baseLayers.showBtsSites
      ? { ...baseLayers, showBtsSites: true }
      : baseLayers

  const desiredPanel: PanelTab =
    value.panel ??
    (liveSelection ? 'live' : selectedStationId ? 'stations' : 'stations')
  const desiredOpen =
    !value.panelClosed &&
    Boolean(liveSelection || selectedStationId || value.panel)

  let next: InternalMapUiState = {
    ...state,
    filters: nextFilters,
    asOf: value.asOf,
    coverageMetric: value.coverageMetric,
    pathFrom: value.pathFrom,
    pathTo: value.pathTo,
    pathMaxHops: value.pathMaxHops,
    pathIndex: value.pathIndex,
    selectedStationId,
    liveSelection,
    selectedBtsSiteKey,
    panel: desiredPanel,
    panelOpen: desiredOpen,
  }

  if (value.lat !== null && value.lon !== null && value.z !== null) {
    const view = {
      lat: value.lat,
      lon: value.lon,
      zoom: value.z,
    }
    next = {
      ...next,
      mapView: { ...view, bbox: state.mapView.bbox },
    }
    next = requestViewInState(next, view)
  } else if (!firstApplication) {
    next = {
      ...next,
      mapView: { ...DEFAULT_MAP_VIEW, bbox: state.mapView.bbox },
    }
    next = requestViewInState(next, DEFAULT_CAMERA)
  } else if (
    state.mapView.bbox ||
    !sameCamera(state.mapView, DEFAULT_CAMERA)
  ) {
    next = {
      ...next,
      mapView: { ...DEFAULT_MAP_VIEW, bbox: '' },
    }
  }

  return next
}

function createInternalInitialState(
  initial?: MapUiInitialState,
): InternalMapUiState {
  const defaults = createDefaultMapUiState()
  const initialFilters = initial?.filters
  const filters: MapFilters = {
    ...createDefaultMapFilters(),
    ...initialFilters,
    ...(initialFilters?.kinds
      ? { kinds: [...initialFilters.kinds] }
      : {}),
    ...(initialFilters?.statuses
      ? { statuses: [...initialFilters.statuses] }
      : {}),
    ...(initialFilters?.sourceTypes
      ? { sourceTypes: [...initialFilters.sourceTypes] }
      : {}),
  }

  const compareStationIds = initial?.compareStationIds
    ? Array.from(new Set(initial.compareStationIds)).slice(
        0,
        MAX_COMPARE_STATIONS,
      )
    : defaults.compareStationIds
  const compareStationLabels = Object.fromEntries(
    compareStationIds.map((id) => [
      id,
      initial?.compareStationLabels?.[id]?.trim() || id,
    ]),
  )

  return {
    ...defaults,
    ...initial,
    filters: initial?.filters ? filters : defaults.filters,
    mapView: initial?.mapView
      ? { ...initial.mapView }
      : defaults.mapView,
    mapViewRequest: initial?.mapViewRequest
      ? { ...initial.mapViewRequest }
      : null,
    measure: initial?.measure
      ? { ...initial.measure, points: [...initial.measure.points] }
      : defaults.measure,
    compareStationIds,
    compareStationLabels,
    viewRequestSeq: initial?.mapViewRequest?.seq ?? 0,
  }
}

function mapUiReducer(
  state: InternalMapUiState,
  action: MapUiAction,
): InternalMapUiState {
  switch (action.type) {
    case 'reset':
      return {
        ...createDefaultMapUiState(),
        // Keep the sequence monotonic for any map instance still mounted when
        // the reset happens so it cannot accept a reused request id.
        viewRequestSeq: state.viewRequestSeq,
      }
    case 'setAsOf':
      // Live and unified-BTS data have no historical view, so travelling in
      // time drops the live/BTS selection (and with them their popovers).
      return {
        ...state,
        asOf: action.asOf,
        liveSelection:
          action.asOf === null ? state.liveSelection : null,
        selectedBtsSiteKey:
          action.asOf === null ? state.selectedBtsSiteKey : null,
      }
    case 'setPanel':
      if (state.mapTool === 'measure' || state.measure !== null) {
        return {
          ...state,
          panel: action.panel,
          measure: null,
          mapTool: state.mapTool === 'measure' ? 'none' : state.mapTool,
        }
      }
      return { ...state, panel: action.panel }
    case 'setPanelOpen':
      return { ...state, panelOpen: action.open }
    case 'setSelectedStationId':
      // The URL carries at most one selection, so choosing a station clears
      // the live and unified-BTS selections (and vice versa).
      return {
        ...state,
        selectedStationId: action.stationId,
        liveSelection:
          action.stationId === null ? state.liveSelection : null,
        selectedBtsSiteKey:
          action.stationId === null ? state.selectedBtsSiteKey : null,
      }
    case 'setLiveSelection':
      return {
        ...state,
        liveSelection: action.selection,
        selectedStationId:
          action.selection === null ? state.selectedStationId : null,
        selectedBtsSiteKey:
          action.selection === null ? state.selectedBtsSiteKey : null,
      }
    case 'setSelectedBtsSiteKey':
      // Selecting a unified-BTS site owns the popover: it clears the station
      // and live selections so the URL can never hold two selections at once.
      return {
        ...state,
        selectedBtsSiteKey: action.siteKey,
        selectedStationId:
          action.siteKey === null ? state.selectedStationId : null,
        liveSelection:
          action.siteKey === null ? state.liveSelection : null,
      }
    case 'setFilters':
      return {
        ...state,
        filters: { ...state.filters, ...action.filters },
      }
    case 'setMapView':
      return { ...state, mapView: action.mapView }
    case 'requestMapView':
      return requestViewInState(state, action.view)
    case 'clearMapViewRequest':
      return state.mapViewRequest?.seq === action.seq
        ? { ...state, mapViewRequest: null }
        : state
    case 'setScanPoint':
      return { ...state, scanPoint: action.point }
    case 'setScanRadiusKm':
      return { ...state, scanRadiusKm: action.radiusKm }
    case 'setLosTarget':
      return { ...state, losTarget: action.target }
    case 'setLosStationId':
      return { ...state, losStationId: action.stationId }
    case 'setLosChannelKey':
      return { ...state, losChannelKey: action.channelKey }
    case 'setLosLine':
      return { ...state, losLine: action.line }
    case 'startMeasure':
      return {
        ...state,
        mapTool: 'measure',
        measure: { mode: action.mode, points: [], radiusKm: null },
      }
    case 'addMeasurePoint': {
      const current = state.measure
      if (!current) {
        return state
      }

      if (current.mode === 'distance') {
        if (current.points.length === 0) {
          return {
            ...state,
            measure: { ...current, points: [action.point] },
          }
        }
        if (current.points.length === 1) {
          return {
            ...state,
            measure: {
              ...current,
              points: [current.points[0]!, action.point],
            },
          }
        }
        // A third click starts a fresh A–B measurement.
        return {
          ...state,
          measure: { ...current, points: [action.point], radiusKm: null },
        }
      }

      if (current.points.length === 0 || current.radiusKm !== null) {
        // First click (or a click after a completed circle) picks the centre.
        return {
          ...state,
          measure: { ...current, points: [action.point], radiusKm: null },
        }
      }

      const centre = current.points[0]!
      return {
        ...state,
        measure: {
          ...current,
          points: [centre],
          radiusKm: haversineMeters(centre, action.point) / 1000,
        },
      }
    }
    case 'setMeasureRadiusKm':
      if (
        !state.measure ||
        state.measure.mode !== 'radius' ||
        !Number.isFinite(action.radiusKm) ||
        action.radiusKm < 0
      ) {
        return state
      }
      return {
        ...state,
        measure: { ...state.measure, radiusKm: action.radiusKm },
      }
    case 'clearMeasure':
      return {
        ...state,
        measure: null,
        mapTool: state.mapTool === 'measure' ? 'none' : state.mapTool,
      }
    case 'setMapTool':
      if (action.tool === 'measure') {
        return {
          ...state,
          mapTool: 'measure',
          measure: { mode: 'distance', points: [], radiusKm: null },
        }
      }
      return { ...state, mapTool: action.tool, measure: null }
    case 'requestSearchFocus':
      return {
        ...state,
        searchFocusNonce: state.searchFocusNonce + 1,
      }
    case 'setLayersOpen':
      return { ...state, layersOpen: action.open }
    case 'toggleLayers':
      return { ...state, layersOpen: !state.layersOpen }
    case 'toggleCompareStation': {
      if (state.compareStationIds.includes(action.stationId)) {
        const nextLabels = { ...state.compareStationLabels }
        delete nextLabels[action.stationId]
        return {
          ...state,
          compareStationIds: state.compareStationIds.filter(
            (id) => id !== action.stationId,
          ),
          compareStationLabels: nextLabels,
        }
      }

      if (state.compareStationIds.length >= MAX_COMPARE_STATIONS) {
        return state
      }

      return {
        ...state,
        compareStationIds: [
          ...state.compareStationIds,
          action.stationId,
        ],
        compareStationLabels: {
          ...state.compareStationLabels,
          [action.stationId]: action.label?.trim() || action.stationId,
        },
      }
    }
    case 'clearCompareStations':
      return {
        ...state,
        compareStationIds: [],
        compareStationLabels: {},
      }
    case 'applyUrl':
      return applyMapSearchState(
        state,
        action.value,
        action.firstApplication,
      )
  }
}

const MapUiStateContext = createContext<MapUiState | null>(null)
const MapUiActionsContext = createContext<MapUiActions | null>(null)
const MapUiSelectionContext = createContext<MapUiSelection | null>(null)
const MapUiFiltersContext = createContext<MapFilters | null>(null)
const MapUiCameraContext = createContext<MapUiCamera | null>(null)
const MapUiViewRequestContext = createContext<MapViewRequest | null | undefined>(
  undefined,
)
const MapUiLayersContext = createContext<boolean | null>(null)
const MapUiSearchFocusContext = createContext<number | null>(null)
const MapUiToolContext = createContext<MapTool | null>(null)
const MapUiScanContext = createContext<MapUiScan | null>(null)
const MapUiLosFormContext = createContext<MapUiLosForm | null>(null)
const MapUiLosLineContext = createContext<LosLine | null | undefined>(undefined)
const MapUiMeasureContext = createContext<MeasureState | null | undefined>(
  undefined,
)
const MapUiCompareContext = createContext<MapUiCompare | null>(null)
const MapUiNetworkViewContext = createContext<MapUiNetworkView | null>(null)

export interface MapUiProviderProps {
  children: ReactNode
  /** Optional overrides used by tests and embeds. */
  initialState?: MapUiInitialState
}

/**
 * Map-scoped state provider. Durable map fields are mirrored from the router
 * URL by MapPage; ephemeral session state lives only for the lifetime of the
 * `/map` route mount, so leaving the map or logging out automatically resets
 * everything without any module-level state.
 */
export function MapUiProvider({
  children,
  initialState,
}: MapUiProviderProps) {
  const [state, dispatch] = useReducer(
    mapUiReducer,
    initialState,
    createInternalInitialState,
  )
  const stateRef = useRef(state)

  useEffect(() => {
    stateRef.current = state
  }, [state])

  const actions = useMemo<MapUiActions>(
    () => ({
      resetUiState: () => dispatch({ type: 'reset' }),
      setAsOf: (asOf) => dispatch({ type: 'setAsOf', asOf }),
      setPanel: (panel) => dispatch({ type: 'setPanel', panel }),
      setPanelOpen: (open) => dispatch({ type: 'setPanelOpen', open }),
      setSelectedStationId: (stationId) =>
        dispatch({ type: 'setSelectedStationId', stationId }),
      setLiveSelection: (selection) =>
        dispatch({ type: 'setLiveSelection', selection }),
      setSelectedBtsSiteKey: (siteKey) =>
        dispatch({ type: 'setSelectedBtsSiteKey', siteKey }),
      setFilters: (filters) => dispatch({ type: 'setFilters', filters }),
      setMapView: (mapView) => dispatch({ type: 'setMapView', mapView }),
      requestMapView: (view) =>
        dispatch({ type: 'requestMapView', view }),
      clearMapViewRequest: (seq) =>
        dispatch({ type: 'clearMapViewRequest', seq }),
      setScanPoint: (point) => dispatch({ type: 'setScanPoint', point }),
      setScanRadiusKm: (radiusKm) =>
        dispatch({ type: 'setScanRadiusKm', radiusKm }),
      setLosTarget: (target) => dispatch({ type: 'setLosTarget', target }),
      setLosStationId: (stationId) =>
        dispatch({ type: 'setLosStationId', stationId }),
      setLosChannelKey: (channelKey) =>
        dispatch({ type: 'setLosChannelKey', channelKey }),
      setLosLine: (line) => dispatch({ type: 'setLosLine', line }),
      startMeasure: (mode) => dispatch({ type: 'startMeasure', mode }),
      addMeasurePoint: (point) =>
        dispatch({ type: 'addMeasurePoint', point }),
      setMeasureRadiusKm: (radiusKm) =>
        dispatch({ type: 'setMeasureRadiusKm', radiusKm }),
      clearMeasure: () => dispatch({ type: 'clearMeasure' }),
      setMapTool: (tool) => dispatch({ type: 'setMapTool', tool }),
      requestSearchFocus: () => dispatch({ type: 'requestSearchFocus' }),
      setLayersOpen: (open) => dispatch({ type: 'setLayersOpen', open }),
      toggleLayers: () => dispatch({ type: 'toggleLayers' }),
      toggleCompareStation: (stationId, label) => {
        const current = stateRef.current
        if (
          !current.compareStationIds.includes(stationId) &&
          current.compareStationIds.length >= MAX_COMPARE_STATIONS
        ) {
          toast.error('Można porównać maksymalnie 3 stacje.')
          return
        }
        dispatch({ type: 'toggleCompareStation', stationId, label })
      },
      clearCompareStations: () => dispatch({ type: 'clearCompareStations' }),
      applyUrlSearch: (value, firstApplication) =>
        dispatch({ type: 'applyUrl', value, firstApplication }),
    }),
    [],
  )

  const stateValue = useMemo<MapUiState>(() => {
    const publicState: InternalMapUiState = { ...state }
    delete (publicState as Partial<InternalMapUiState>).viewRequestSeq
    return publicState
  }, [state])

  const {
    asOf,
    panel,
    panelOpen,
    selectedStationId,
    liveSelection,
    selectedBtsSiteKey,
    filters,
    coverageMetric,
    pathFrom,
    pathTo,
    pathMaxHops,
    pathIndex,
    mapView,
    mapViewRequest,
    scanPoint,
    scanRadiusKm,
    losTarget,
    losStationId,
    losChannelKey,
    losLine,
    measure,
    mapTool,
    searchFocusNonce,
    layersOpen,
    compareStationIds,
    compareStationLabels,
  } = state

  const selectionValue = useMemo<MapUiSelection>(
    () => ({
      asOf,
      panel,
      panelOpen,
      selectedStationId,
      liveSelection,
      selectedBtsSiteKey,
    }),
    [
      asOf,
      liveSelection,
      panel,
      panelOpen,
      selectedBtsSiteKey,
      selectedStationId,
    ],
  )

  const cameraValue = useMemo<MapUiCamera>(
    () => ({ mapView, mapViewRequest }),
    [mapView, mapViewRequest],
  )

  const scanValue = useMemo<MapUiScan>(
    () => ({ scanPoint, scanRadiusKm }),
    [scanPoint, scanRadiusKm],
  )

  const losFormValue = useMemo<MapUiLosForm>(
    () => ({ losTarget, losStationId, losChannelKey }),
    [losChannelKey, losStationId, losTarget],
  )

  const compareValue = useMemo<MapUiCompare>(
    () => ({
      ids: compareStationIds,
      labels: compareStationLabels,
    }),
    [compareStationIds, compareStationLabels],
  )

  const networkViewValue = useMemo<MapUiNetworkView>(
    () => ({
      coverageMetric,
      pathFrom,
      pathTo,
      pathMaxHops,
      pathIndex,
    }),
    [coverageMetric, pathFrom, pathMaxHops, pathIndex, pathTo],
  )

  return (
    <MapUiStateContext.Provider value={stateValue}>
      <MapUiActionsContext.Provider value={actions}>
        <MapUiSelectionContext.Provider value={selectionValue}>
          <MapUiFiltersContext.Provider value={filters}>
            <MapUiCameraContext.Provider value={cameraValue}>
              <MapUiViewRequestContext.Provider value={mapViewRequest}>
                <MapUiLayersContext.Provider value={layersOpen}>
                  <MapUiSearchFocusContext.Provider value={searchFocusNonce}>
                    <MapUiToolContext.Provider value={mapTool}>
                      <MapUiScanContext.Provider value={scanValue}>
                        <MapUiLosFormContext.Provider value={losFormValue}>
                          <MapUiLosLineContext.Provider value={losLine}>
                            <MapUiMeasureContext.Provider value={measure}>
                              <MapUiCompareContext.Provider
                                value={compareValue}
                              >
                                <MapUiNetworkViewContext.Provider
                                  value={networkViewValue}
                                >
                                  {children}
                                </MapUiNetworkViewContext.Provider>
                              </MapUiCompareContext.Provider>
                            </MapUiMeasureContext.Provider>
                          </MapUiLosLineContext.Provider>
                        </MapUiLosFormContext.Provider>
                      </MapUiScanContext.Provider>
                    </MapUiToolContext.Provider>
                  </MapUiSearchFocusContext.Provider>
                </MapUiLayersContext.Provider>
              </MapUiViewRequestContext.Provider>
            </MapUiCameraContext.Provider>
          </MapUiFiltersContext.Provider>
        </MapUiSelectionContext.Provider>
      </MapUiActionsContext.Provider>
    </MapUiStateContext.Provider>
  )
}

export function useMapUiState(): MapUiState {
  const state = useContext(MapUiStateContext)

  if (!state) {
    throw new Error('useMapUiState must be used within a MapUiProvider')
  }

  return state
}

export function useMapUiActions(): MapUiActions {
  const actions = useContext(MapUiActionsContext)

  if (!actions) {
    throw new Error('useMapUiActions must be used within a MapUiProvider')
  }

  return actions
}

export function useMapUiSelection(): MapUiSelection {
  const selection = useContext(MapUiSelectionContext)

  if (!selection) {
    throw new Error('useMapUiSelection must be used within a MapUiProvider')
  }

  return selection
}

export function useMapUiFilters(): MapFilters {
  const filters = useContext(MapUiFiltersContext)

  if (!filters) {
    throw new Error('useMapUiFilters must be used within a MapUiProvider')
  }

  return filters
}

export function useMapUiCamera(): MapUiCamera {
  const camera = useContext(MapUiCameraContext)

  if (!camera) {
    throw new Error('useMapUiCamera must be used within a MapUiProvider')
  }

  return camera
}

export function useMapUiViewRequest(): MapViewRequest | null {
  const request = useContext(MapUiViewRequestContext)

  if (request === undefined) {
    throw new Error('useMapUiViewRequest must be used within a MapUiProvider')
  }

  return request
}

export function useMapUiLayersOpen(): boolean {
  const layersOpen = useContext(MapUiLayersContext)

  if (layersOpen === null) {
    throw new Error('useMapUiLayersOpen must be used within a MapUiProvider')
  }

  return layersOpen
}

export function useMapUiSearchFocusNonce(): number {
  const searchFocusNonce = useContext(MapUiSearchFocusContext)

  if (searchFocusNonce === null) {
    throw new Error(
      'useMapUiSearchFocusNonce must be used within a MapUiProvider',
    )
  }

  return searchFocusNonce
}

export function useMapUiTool(): MapTool {
  const mapTool = useContext(MapUiToolContext)

  if (mapTool === null) {
    throw new Error('useMapUiTool must be used within a MapUiProvider')
  }

  return mapTool
}

export function useMapUiScan(): MapUiScan {
  const scan = useContext(MapUiScanContext)

  if (!scan) {
    throw new Error('useMapUiScan must be used within a MapUiProvider')
  }

  return scan
}

export function useMapUiLosForm(): MapUiLosForm {
  const losForm = useContext(MapUiLosFormContext)

  if (!losForm) {
    throw new Error('useMapUiLosForm must be used within a MapUiProvider')
  }

  return losForm
}

export function useMapUiLosLine(): LosLine | null {
  const losLine = useContext(MapUiLosLineContext)

  if (losLine === undefined) {
    throw new Error('useMapUiLosLine must be used within a MapUiProvider')
  }

  return losLine
}

export function useMapUiMeasure(): MeasureState | null {
  const measure = useContext(MapUiMeasureContext)

  if (measure === undefined) {
    throw new Error('useMapUiMeasure must be used within a MapUiProvider')
  }

  return measure
}

export function useMapUiCompare(): MapUiCompare {
  const compare = useContext(MapUiCompareContext)

  if (!compare) {
    throw new Error('useMapUiCompare must be used within a MapUiProvider')
  }

  return compare
}

export function useMapUiEphemeral(): MapUiEphemeral {
  const scan = useMapUiScan()
  const losForm = useMapUiLosForm()
  const losLine = useMapUiLosLine()
  const measure = useMapUiMeasure()
  const mapTool = useMapUiTool()
  const searchFocusNonce = useMapUiSearchFocusNonce()
  const layersOpen = useMapUiLayersOpen()

  return useMemo<MapUiEphemeral>(
    () => ({
      ...scan,
      ...losForm,
      losLine,
      measure,
      mapTool,
      searchFocusNonce,
      layersOpen,
    }),
    [
      layersOpen,
      losForm,
      losLine,
      mapTool,
      measure,
      scan,
      searchFocusNonce,
    ],
  )
}

export function useMapUi(): MapUiContextValue {
  const state = useMapUiState()
  const actions = useMapUiActions()

  return useMemo(() => ({ ...state, ...actions }), [state, actions])
}

export type { InternalMapUiState }

export function useMapUiNetworkView(): MapUiNetworkView {
  const networkView = useContext(MapUiNetworkViewContext)

  if (!networkView) {
    throw new Error('useMapUiNetworkView must be used within a MapUiProvider')
  }

  return networkView
}
