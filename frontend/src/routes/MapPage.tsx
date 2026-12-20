import {
  createContext,
  forwardRef,
  memo,
  useCallback,
  useContext,
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react'
import { useLocation, useNavigate } from 'react-router-dom'
import { toast } from 'sonner'

import { BtsMapPopover } from '@/features/bts/BtsMapPopover'
import { useBtsDetail } from '@/features/bts/useBts'
import { LiveDetailPopover } from '@/features/live/LiveDetailPopover'
import {
  useLiveRepeaterDetail,
  useLiveTileVersion,
  useLiveWebSdrDetail,
  useSondeDetail,
} from '@/features/live/useLive'
import { AnalysisPanel } from '@/features/map/AnalysisPanel'
import { MapShellControls } from '@/features/map/MapShellControls'
import { registerMapHandle } from '@/features/map/mapHandle'
import {
  DEFAULT_MAP_LAYERS,
  buildMapSearch,
  emptyMapSearch,
  layersFromFilters,
  parseMapSearch,
  type MapLayerKey,
  type MapSearch,
} from '@/features/map/mapSearch'
import {
  applyMapSearchState,
  MapUiProvider,
  useMapUiActions,
  useMapUiFilters,
  useMapUiLosLine,
  useMapUiMeasure,
  useMapUiNetworkView,
  useMapUiScan,
  useMapUiSelection,
  useMapUiState,
  useMapUiTool,
  useMapUiViewRequest,
  type InternalMapUiState,
  type MapUiInitialState,
  type MapUiState,
} from '@/features/map/MapUiProvider'
import {
  DEFAULT_MAP_VIEW,
  sameLiveSelection,
  type LiveSelection,
  type PanelTab,
} from '@/features/map/mapUiState'
import {
  MapView,
  type MapHandle,
  type MapPathHighlightState,
  type MapViewState,
} from '@/features/map/MapView'
import { DEFAULT_COVERAGE_METRIC } from '@/features/map/networkLayers'
import { useNetworkGraphPaths } from '@/features/network/useNetwork'
import { usePreferencesContext } from '@/features/preferences/PreferencesProvider'
import { useDrapGrid } from '@/features/propagation/usePropagation'
import { useStationDetail } from '@/features/stations/useStations'
import type { GeoPoint, PropagationDrapFeatureCollection } from '@/types/api'

interface CameraView {
  lat: number
  lon: number
  zoom: number
}

interface DurableSnapshot {
  asOf: string | null
  station: string | null
  live: LiveSelection | null
  bts: string | null
  panel: PanelTab
  panelOpen: boolean
  layers: MapLayerKey[] | null
  coverageMetric: MapUiState['coverageMetric']
  pathFrom: number | null
  pathTo: number | null
  pathMaxHops: number | null
  pathIndex: number | null
}

const DEFAULT_LAYERS = DEFAULT_MAP_LAYERS

function layersParamKey(layers: MapLayerKey[] | null): string {
  return layers === null ? 'null' : layers.join(',')
}

function urlLayersFromFilters(
  filters: MapUiState['filters'],
): MapLayerKey[] | null {
  const active = layersFromFilters(filters)

  if (
    active.length === DEFAULT_LAYERS.length &&
    active.every((key, index) => key === DEFAULT_LAYERS[index])
  ) {
    return null
  }

  return active
}

function sameDurable(
  left: DurableSnapshot,
  right: DurableSnapshot,
): boolean {
  return (
    left.asOf === right.asOf &&
    left.station === right.station &&
    sameLiveSelection(left.live, right.live) &&
    left.bts === right.bts &&
    left.panel === right.panel &&
    left.panelOpen === right.panelOpen &&
    layersParamKey(left.layers) === layersParamKey(right.layers) &&
    left.coverageMetric === right.coverageMetric &&
    left.pathFrom === right.pathFrom &&
    left.pathTo === right.pathTo &&
    left.pathMaxHops === right.pathMaxHops &&
    left.pathIndex === right.pathIndex
  )
}

function captureDurable(state: MapUiState): DurableSnapshot {
  return {
    asOf: state.asOf,
    station: state.selectedStationId,
    live: state.liveSelection,
    bts: state.selectedBtsSiteKey,
    panel: state.panel,
    panelOpen: state.panelOpen,
    layers: urlLayersFromFilters(state.filters),
    coverageMetric: state.coverageMetric,
    pathFrom: state.pathFrom,
    pathTo: state.pathTo,
    pathMaxHops: state.pathMaxHops,
    pathIndex: state.pathIndex,
  }
}

function cameraFromMapView(view: {
  lat: number
  lon: number
  zoom: number
}): CameraView {
  return { lat: view.lat, lon: view.lon, zoom: view.zoom }
}

function sameCamera(left: CameraView, right: CameraView): boolean {
  return (
    left.lat === right.lat &&
    left.lon === right.lon &&
    left.zoom === right.zoom
  )
}

function stripQuestion(search: string): string {
  return search.startsWith('?') ? search.slice(1) : search
}

export interface MapPageProps {
  /** Optional initial session state for tests and embedded map views. */
  initialState?: MapUiInitialState
}

const InitialMapViewContext = createContext<CameraView | undefined>(undefined)

function parseInitialView(search: string): CameraView | undefined {
  const parsed = parseMapSearch(search).value
  if (parsed.lat === null || parsed.lon === null || parsed.z === null) {
    return undefined
  }

  return { lat: parsed.lat, lon: parsed.lon, zoom: parsed.z }
}

/**
 * Seed the one-time initial camera from the router URL without subscribing
 * the map tree to later URL rewrites (e.g. camera `replace` updates).
 */
function MapRouteSeed({ children }: { children: ReactNode }) {
  const location = useLocation()
  const [initialView] = useState(() => parseInitialView(location.search))

  return (
    <InitialMapViewContext.Provider value={initialView}>
      {children}
    </InitialMapViewContext.Provider>
  )
}

export const MapPage = Object.assign(
  function MapPage({ initialState }: MapPageProps = {}) {
    const { preferences, isLoading } = usePreferencesContext()
    const location = useLocation()
    const navigate = useNavigate()
    const appliedDefaultQueryRef = useRef(false)

    useEffect(() => {
      if (appliedDefaultQueryRef.current) {
        return
      }

      if (location.search !== '' && location.search !== '?') {
        // An explicit deep link/query owns the URL; never override it. Leave
        // the guard unset so a later in-app navigation to a bare /map can
        // still apply the default once; only applying sets the loop guard.
        return
      }

      if (isLoading) {
        return
      }

      const rawQuery = preferences.default_map_query?.trim()
      if (!rawQuery) {
        return
      }

      appliedDefaultQueryRef.current = true
      const query = rawQuery.startsWith('?') ? rawQuery.slice(1) : rawQuery
      navigate(`/map?${query}`, { replace: true })
    }, [
      isLoading,
      location.search,
      navigate,
      preferences.default_map_query,
    ])

    return (
      <MapUiProvider initialState={initialState}>
        <MapRouteSeed>
          <MapPageContent />
        </MapRouteSeed>
      </MapUiProvider>
    )
  },
  { ownsMapUiProvider: true as const },
)

interface MapUrlBridgeHandle {
  syncCamera: (view: MapViewState) => void
}

interface MapUrlBridgeProps {
  onPendingLiveFocus: (selection: LiveSelection | null) => void
}

/**
 * URL <-> MapUiProvider bridge.
 *
 * React Router search params are the source of truth for durable map state
 * (as_of, station/live/bts selection, panel, camera, active layers).
 * MapPage mirrors URL -> provider on mount/back/forward and provider ->
 * router on user changes. Camera/time/layer changes use `replace`;
 * selection/panel changes push so back/forward restores them.
 *
 * This component renders nothing and is the only part of MapPage that
 * subscribes to router location and the full provider state, so camera
 * updates can never rerender the map tree.
 */
const MapUrlBridge = forwardRef<MapUrlBridgeHandle, MapUrlBridgeProps>(
  function MapUrlBridge({ onPendingLiveFocus }, ref) {
    const location = useLocation()
    const navigate = useNavigate()
    const ui = useMapUiState()
    const uiRef = useRef(ui)
    const { applyUrlSearch } = useMapUiActions()
    const {
      asOf,
      filters,
      liveSelection,
      panel,
      panelOpen,
      selectedBtsSiteKey,
      selectedStationId,
      coverageMetric,
      pathFrom,
      pathTo,
      pathMaxHops,
      pathIndex,
    } = ui

    const navigateRef = useRef(navigate)
    const locationRef = useRef(location)
    const currentUrlValueRef = useRef<MapSearch>(emptyMapSearch())
    const pendingSearchesRef = useRef<string[]>([])
    const hasAppliedUrlRef = useRef(false)
    const prevDurableRef = useRef<DurableSnapshot | null>(null)
    const pendingAppliedDurableRef = useRef<DurableSnapshot | null>(null)
    const pendingAppliedWaitRef = useRef(0)
    const lastSyncedCameraRef = useRef<CameraView | null>(null)
    const suppressedCamerasRef = useRef<CameraView[] | null>(null)

    const writeSearch = useCallback((value: MapSearch, replace: boolean) => {
      const params = buildMapSearch(value)
      const targetRaw = params.toString()
      const currentRaw = stripQuestion(locationRef.current.search)

      currentUrlValueRef.current = value

      if (
        targetRaw === currentRaw &&
        pendingSearchesRef.current.length === 0
      ) {
        return
      }

      pendingSearchesRef.current.push(targetRaw)
      navigateRef.current(
        {
          pathname: locationRef.current.pathname,
          search: targetRaw ? `?${targetRaw}` : '',
          hash: locationRef.current.hash,
        },
        { replace },
      )
    }, [])

    const applySearch = useCallback(
      (search: string) => {
        const parsed = parseMapSearch(search)
        const value = parsed.value
        const firstApplication = !hasAppliedUrlRef.current
        hasAppliedUrlRef.current = true

        const current = uiRef.current
        const defaultView: CameraView = {
          lat: DEFAULT_MAP_VIEW.lat,
          lon: DEFAULT_MAP_VIEW.lon,
          zoom: DEFAULT_MAP_VIEW.zoom,
        }

        if (
          value.lat !== null &&
          value.lon !== null &&
          value.z !== null
        ) {
          const view: CameraView = {
            lat: value.lat,
            lon: value.lon,
            zoom: value.z,
          }
          // On first mount MapView is constructed at the URL camera, so the
          // placeholder default camera was never active on the map. Suppressing
          // it would ignore the user's first pan back to the default view.
          suppressedCamerasRef.current = firstApplication
            ? null
            : [cameraFromMapView(current.mapView)]
          lastSyncedCameraRef.current = view
        } else if (!firstApplication) {
          suppressedCamerasRef.current = [
            cameraFromMapView(current.mapView),
          ]
          lastSyncedCameraRef.current = defaultView
        } else {
          lastSyncedCameraRef.current = defaultView
          if (
            current.mapView.bbox ||
            !sameCamera(cameraFromMapView(current.mapView), defaultView)
          ) {
            suppressedCamerasRef.current = [defaultView]
          }
        }

        applyUrlSearch(value, firstApplication)

        // Predict the reducer's durable snapshot so the provider -> URL effect
        // neither echoes the applied URL nor writes stale defaults while React
        // commits the dispatch.
        const nextInternal: InternalMapUiState = applyMapSearchState(
          {
            ...current,
            viewRequestSeq: current.mapViewRequest?.seq ?? 0,
          },
          value,
          firstApplication,
        )
        const expectedDurable = captureDurable(nextInternal)
        prevDurableRef.current = expectedDurable
        pendingAppliedDurableRef.current = expectedDurable
        pendingAppliedWaitRef.current = 0

        onPendingLiveFocus(value.live)

        // Drop invalid/conflicting params and canonicalize the URL once.
        const canonical = buildMapSearch(value).toString()
        const currentCanonical = new URLSearchParams(search).toString()
        currentUrlValueRef.current = value

        if (canonical !== currentCanonical) {
          pendingSearchesRef.current.push(canonical)
          navigateRef.current(
            {
              pathname: locationRef.current.pathname,
              search: canonical ? `?${canonical}` : '',
              hash: locationRef.current.hash,
            },
            { replace: true },
          )
        }
      },
      [applyUrlSearch, onPendingLiveFocus],
    )

    // Keep the latest router primitives available to stable callbacks without
    // reading them during render.
    useEffect(() => {
      uiRef.current = ui
    }, [ui])

    useEffect(() => {
      navigateRef.current = navigate
      locationRef.current = location
    }, [location, navigate])

    // URL -> provider on mount and every external navigation (back/forward,
    // links). Track location.key as well as search so a no-op navigation with
    // unchanged search still consumes its pending marker instead of leaking a
    // stale entry into a later history navigation.
    useEffect(() => {
      const raw = stripQuestion(location.search)
      const pending = pendingSearchesRef.current
      const matchIndex = pending.lastIndexOf(raw)

      if (matchIndex !== -1) {
        pendingSearchesRef.current = pending.slice(matchIndex + 1)
        return
      }

      pendingSearchesRef.current = []
      applySearch(location.search)
    }, [applySearch, location.key, location.search])

    // Provider -> URL for durable fields. Changes are batched through React, so
    // multi-setter actions (e.g. select + open panel) produce one navigation.
    useEffect(() => {
      const state = uiRef.current
      const previous = prevDurableRef.current
      const current = captureDurable(state)

      const pendingApplied = pendingAppliedDurableRef.current
      if (pendingApplied !== null) {
        if (sameDurable(current, pendingApplied)) {
          pendingAppliedDurableRef.current = null
          pendingAppliedWaitRef.current = 0
          prevDurableRef.current = current
          return
        }
        // React commits the URL application dispatch after this effect runs.
        // Wait one follow-up render for it, but if the state still does not
        // match (for example due to an intervening durable action or reducer
        // normalization), stop blocking provider -> URL syncing and reconcile
        // against the actual state below.
        if (pendingAppliedWaitRef.current === 0) {
          pendingAppliedWaitRef.current = 1
          return
        }
        pendingAppliedDurableRef.current = null
        pendingAppliedWaitRef.current = 0
      }

      if (previous === null) {
        prevDurableRef.current = current
        return
      }

      if (sameDurable(current, previous)) {
        return
      }

      const next: MapSearch = { ...currentUrlValueRef.current }
      let changed = false
      let push = false
      let asOfChanged = false

      if (state.asOf !== previous.asOf) {
        next.asOf = state.asOf
        changed = true
        asOfChanged = true
      }

      if (
        layersParamKey(current.layers) !== layersParamKey(previous.layers)
      ) {
        next.layers = current.layers
        changed = true
      }

      const selectionChanged =
        state.selectedStationId !== previous.station ||
        !sameLiveSelection(state.liveSelection, previous.live) ||
        state.selectedBtsSiteKey !== previous.bts

      if (selectionChanged) {
        let station = state.selectedStationId
        const live = state.liveSelection
        let bts = state.selectedBtsSiteKey

        if (live) {
          station = null
          bts = null
        } else if (station) {
          bts = null
        }

        next.station = station
        next.live = live
        next.bts = bts
        changed = true
        push = true
      }

      const panelChanged =
        state.panel !== previous.panel ||
        state.panelOpen !== previous.panelOpen

      if (selectionChanged || panelChanged) {
        // The visible panel/tab is represented in the URL even when a station
        // or live selection is active. An absent `panel` param is a fresh deep
        // link (auto-open); an explicitly closed selection panel is marked with
        // `panel_closed=1` so reload/forward stay closed and back reopens it.
        const desiredPanel = state.panelOpen ? state.panel : null
        if (next.panel !== desiredPanel) {
          next.panel = desiredPanel
          changed = true
        }

        const correspondsToSelection = Boolean(next.station || next.live)
        const desiredPanelClosed =
          !state.panelOpen && correspondsToSelection
        const currentPanelClosed = next.panelClosed === true
        if (desiredPanelClosed !== currentPanelClosed) {
          if (desiredPanelClosed) {
            next.panelClosed = true
          } else {
            delete next.panelClosed
          }
          changed = true
        }

        if (panelChanged) {
          push = true
        }
      }

      if (state.coverageMetric !== previous.coverageMetric) {
        next.coverageMetric = state.coverageMetric
        changed = true
      }
      if (state.pathFrom !== previous.pathFrom) {
        next.pathFrom = state.pathFrom
        changed = true
      }
      if (state.pathTo !== previous.pathTo) {
        next.pathTo = state.pathTo
        changed = true
      }
      if (state.pathMaxHops !== previous.pathMaxHops) {
        next.pathMaxHops = state.pathMaxHops
        changed = true
      }
      if (state.pathIndex !== previous.pathIndex) {
        next.pathIndex = state.pathIndex
        changed = true
      }

      prevDurableRef.current = current

      if (!changed) {
        return
      }

      if (next.panelClosed && !(next.station || next.live)) {
        delete next.panelClosed
      }

      writeSearch(next, asOfChanged ? true : !push)
    }, [
      asOf,
      filters,
      liveSelection,
      panel,
      panelOpen,
      selectedBtsSiteKey,
      selectedStationId,
      coverageMetric,
      pathFrom,
      pathTo,
      pathMaxHops,
      pathIndex,
      writeSearch,
    ])

    // Camera updates come from the map itself on pan/zoom; write them with
    // replace so history is not polluted. Suppressed cameras are consumed once
    // (so returning to a previously suppressed camera later updates the URL),
    // and seeing the URL-synced target camera ends the suppression window.
    useImperativeHandle(
      ref,
      () => ({
        syncCamera(view: MapViewState) {
          if (!view.bbox) {
            return
          }

          const camera = cameraFromMapView(view)
          const last = lastSyncedCameraRef.current
          if (last && sameCamera(camera, last)) {
            suppressedCamerasRef.current = null
            return
          }

          const suppressed = suppressedCamerasRef.current
          if (suppressed) {
            const matchIndex = suppressed.findIndex((candidate) =>
              sameCamera(candidate, camera),
            )
            if (matchIndex !== -1) {
              const remaining = suppressed.filter(
                (_, index) => index !== matchIndex,
              )
              suppressedCamerasRef.current =
                remaining.length > 0 ? remaining : null
              return
            }
            suppressedCamerasRef.current = null
          }

          lastSyncedCameraRef.current = camera
          const next: MapSearch = {
            ...currentUrlValueRef.current,
            lat: camera.lat,
            lon: camera.lon,
            z: camera.zoom,
          }
          writeSearch(next, true)
        },
      }),
      [writeSearch],
    )

    return null
  },
)

export const MapPageContent = memo(function MapPageContent() {
  const initialView = useContext(InitialMapViewContext)
  const { asOf, selectedStationId, liveSelection, selectedBtsSiteKey } =
    useMapUiSelection()
  const filters = useMapUiFilters()
  const { coverageMetric, pathFrom, pathTo, pathMaxHops, pathIndex } =
    useMapUiNetworkView()
  const mapTool = useMapUiTool()
  const { scanPoint, scanRadiusKm } = useMapUiScan()
  const losLine = useMapUiLosLine()
  const measure = useMapUiMeasure()
  const mapViewRequest = useMapUiViewRequest()
  const {
    setAsOf,
    setMapView,
    setSelectedStationId,
    setLiveSelection,
    setSelectedBtsSiteKey,
    setScanPoint,
    setLosTarget,
    addMeasurePoint,
    setMapTool,
    setPanel,
    setPanelOpen,
  } = useMapUiActions()

  const mapRef = useRef<MapHandle>(null)
  const urlBridgeRef = useRef<MapUrlBridgeHandle>(null)
  const [pendingLiveFocus, setPendingLiveFocus] =
    useState<LiveSelection | null>(null)
  const clearPendingLiveFocus = useCallback(() => {
    // Defer the state clear out of the effect commit; a deep-link focus is
    // consumed exactly once and there is nothing to fly to on later polls.
    queueMicrotask(() => setPendingLiveFocus(null))
  }, [])

  const handleViewChange = useCallback(
    (view: MapViewState) => {
      setMapView(view)
      urlBridgeRef.current?.syncCamera(view)
    },
    [setMapView],
  )

  const liveTileVersion = useLiveTileVersion()
  const effectivePathMaxHops = pathMaxHops ?? 4
  const pathParamsValid =
    pathFrom !== null &&
    pathTo !== null &&
    pathFrom > 0 &&
    pathTo > 0 &&
    pathFrom !== pathTo
  const pathFetchEnabled =
    asOf === null && filters.showPathHighlight && pathParamsValid
  const pathQuery = useNetworkGraphPaths(
    {
      from_city_id: pathFrom ?? 0,
      to_city_id: pathTo ?? 0,
      max_hops: effectivePathMaxHops,
      limit: 10,
      offset: 0,
    },
    { enabled: pathFetchEnabled },
  )
  useEffect(() => {
    if (!pathFetchEnabled || !pathQuery.isError) {
      return
    }
    toast.error('Nie udało się pobrać ścieżki. Spróbuj ponownie.', {
      id: 'map-path-highlight-error',
    })
  }, [pathFetchEnabled, pathQuery.error, pathQuery.isError])

  const pathHighlightView = useMemo<MapPathHighlightState | null>(() => {
    const effectiveIndex = pathIndex ?? 0
    const base = {
      pathIndex: effectiveIndex,
      maxHops: effectivePathMaxHops,
      fromCityId: pathFrom,
      toCityId: pathTo,
    }
    if (asOf !== null || !filters.showPathHighlight) {
      return null
    }
    if (!pathParamsValid) {
      return {
        ...base,
        status: 'invalid',
        selectedPath: null,
        pathsCount: 0,
      }
    }
    if (pathQuery.isError) {
      return {
        ...base,
        status: 'error',
        selectedPath: null,
        pathsCount: 0,
      }
    }
    if (
      pathQuery.isPending ||
      pathQuery.isPlaceholderData ||
      pathQuery.isFetching && !pathQuery.data
    ) {
      return {
        ...base,
        status: 'loading',
        selectedPath: null,
        pathsCount: 0,
      }
    }
    const data = pathQuery.data
    if (!data || data.gated) {
      return {
        ...base,
        status: 'gated',
        selectedPath: null,
        pathsCount: 0,
      }
    }
    if (data.paths.length === 0) {
      return {
        ...base,
        status: 'empty',
        selectedPath: null,
        pathsCount: 0,
      }
    }
    if (effectiveIndex < 0 || effectiveIndex >= data.paths.length) {
      return {
        ...base,
        status: 'out-of-range',
        selectedPath: null,
        pathsCount: data.paths.length,
      }
    }
    return {
      ...base,
      status: 'ready',
      selectedPath: data.paths[effectiveIndex] ?? null,
      pathsCount: data.paths.length,
    }
  }, [
    asOf,
    effectivePathMaxHops,
    filters.showPathHighlight,
    pathFrom,
    pathIndex,
    pathParamsValid,
    pathQuery.data,
    pathQuery.isError,
    pathQuery.isFetching,
    pathQuery.isPending,
    pathQuery.isPlaceholderData,
    pathTo,
  ])

  const { data: selectedStation } = useStationDetail(
    selectedStationId,
    asOf,
  )
  const { data: drapGridData } = useDrapGrid(
    asOf === null && filters.showDrapHaf,
  )
  const drapGrid = useMemo<PropagationDrapFeatureCollection | null>(
    () =>
      drapGridData
        ? { type: 'FeatureCollection', features: drapGridData.features }
        : null,
    [drapGridData],
  )

  const selectedSondeSerial =
    asOf === null && liveSelection?.kind === 'sonde'
      ? liveSelection.serial
      : null
  const { data: selectedSonde } = useSondeDetail(selectedSondeSerial)
  const sondeTrack = useMemo(
    () =>
      selectedSonde
        ? { serial: selectedSonde.serial, positions: selectedSonde.positions }
        : null,
    [selectedSonde],
  )

  const deepLinkRepeaterId =
    pendingLiveFocus?.kind === 'repeater' ? pendingLiveFocus.id : null
  const deepLinkWebSdrId =
    pendingLiveFocus?.kind === 'websdr' ? pendingLiveFocus.id : null
  const { data: deepLinkRepeater } =
    useLiveRepeaterDetail(deepLinkRepeaterId)
  const { data: deepLinkWebSdr } = useLiveWebSdrDetail(deepLinkWebSdrId)
  // The popover fetches the same query key, so this detail is shared. It is
  // only enabled in the present: a BTS site is never a historical selection.
  const { data: selectedBtsDetail } = useBtsDetail(selectedBtsSiteKey, {
    enabled: asOf === null,
  })
  // A deep link or click flies once per selected site; polling/refetches must
  // not keep re-centring the camera.
  const flownBtsSiteRef = useRef<string | null>(null)

  function handleSelectStation(stationId: string) {
    setLiveSelection(null)
    setSelectedStationId(stationId)
    setPanel('stations')
    setPanelOpen(true)
  }

  function handleSelectLive(selection: LiveSelection) {
    setSelectedStationId(null)
    setLiveSelection(selection)
  }

  function handleSelectBts(siteKey: string) {
    // The provider setter clears the station and live selections.
    setSelectedBtsSiteKey(siteKey)
  }

  // The unified BTS layer is current-only. A stale historical view must never
  // paint a canonical BTS popover; a `bts` deep link returns to live first.
  useEffect(() => {
    if (asOf !== null && selectedBtsSiteKey !== null) {
      setAsOf(null)
    }
  }, [asOf, selectedBtsSiteKey, setAsOf])

  // Fly once the detail (and its location) resolves. `keepPreviousData` can
  // expose the previous site while the new one loads, so the key must match.
  useEffect(() => {
    if (selectedBtsSiteKey === null) {
      flownBtsSiteRef.current = null
      return
    }

    if (asOf !== null || flownBtsSiteRef.current === selectedBtsSiteKey) {
      return
    }

    if (
      !selectedBtsDetail ||
      selectedBtsDetail.site.site_key !== selectedBtsSiteKey
    ) {
      return
    }

    flownBtsSiteRef.current = selectedBtsSiteKey

    if (selectedBtsDetail.site.location) {
      // The handle defaults to `max(currentZoom, 12)`, so a click at a high
      // zoom never zooms the user out; a deep link from the country view
      // still lands at a readable zoom.
      mapRef.current?.flyTo(selectedBtsDetail.site.location)
    }
  }, [asOf, selectedBtsDetail, selectedBtsSiteKey])

  // A deep link arrives before the item's detail query resolves. Fly once the
  // detail is available, then clear the pending focus so polling never
  // re-centres the map.
  useEffect(() => {
    if (!pendingLiveFocus) {
      return
    }

    if (!liveSelection) {
      clearPendingLiveFocus()
      return
    }

    const matches =
      (pendingLiveFocus.kind === 'repeater' &&
        liveSelection.kind === 'repeater' &&
        pendingLiveFocus.id === liveSelection.id) ||
      (pendingLiveFocus.kind === 'sonde' &&
        liveSelection.kind === 'sonde' &&
        pendingLiveFocus.serial === liveSelection.serial) ||
      (pendingLiveFocus.kind === 'websdr' &&
        liveSelection.kind === 'websdr' &&
        pendingLiveFocus.id === liveSelection.id)

    if (!matches) {
      clearPendingLiveFocus()
      return
    }

    let point: GeoPoint | null = null
    let resolved = false
    let zoom = 12

    if (
      pendingLiveFocus.kind === 'repeater' &&
      deepLinkRepeater?.id === pendingLiveFocus.id
    ) {
      resolved = true
      point = deepLinkRepeater.location
    } else if (
      pendingLiveFocus.kind === 'sonde' &&
      selectedSonde?.serial === pendingLiveFocus.serial
    ) {
      resolved = true
      point = selectedSonde.latest_position
      zoom = 11
    } else if (
      pendingLiveFocus.kind === 'websdr' &&
      deepLinkWebSdr?.receiver?.id === pendingLiveFocus.id
    ) {
      resolved = true
      point = deepLinkWebSdr.receiver.location
      zoom = 11
    }

    if (!resolved) {
      return
    }

    // Clear the pending focus even when the item has no coordinates; there is
    // nothing to fly to and polling must not keep retrying.
    if (!point) {
      clearPendingLiveFocus()
      return
    }

    mapRef.current?.flyTo(point, zoom)
    clearPendingLiveFocus()
  }, [
    clearPendingLiveFocus,
    deepLinkRepeater,
    deepLinkWebSdr,
    liveSelection,
    pendingLiveFocus,
    selectedSonde,
  ])

  useEffect(() => {
    registerMapHandle(mapRef.current)

    return () => {
      registerMapHandle(null)
    }
  }, [])

  return (
    <section
      data-testid="map-page"
      aria-label="Mapa"
      className="relative h-full w-full overflow-hidden"
    >
      <MapUrlBridge
        ref={urlBridgeRef}
        onPendingLiveFocus={setPendingLiveFocus}
      />
      <MapView
        ref={mapRef}
        asOf={asOf}
        initialView={initialView}
        viewRequest={mapViewRequest}
        filters={filters}
        coverageMetric={coverageMetric ?? DEFAULT_COVERAGE_METRIC}
        pathHighlight={pathHighlightView}
        liveTileVersion={liveTileVersion}
        liveSelection={liveSelection}
        selectedStation={selectedStation ?? null}
        sondeTrack={sondeTrack}
        drapGrid={drapGrid}
        scanArea={
          scanPoint ? { ...scanPoint, radiusKm: scanRadiusKm } : null
        }
        losLine={losLine}
        measure={measure}
        tool={mapTool}
        onSelectStation={handleSelectStation}
        onSelectLive={handleSelectLive}
        onSelectBts={handleSelectBts}
        onMapPoint={(point) => {
          if (mapTool === 'scan') {
            setScanPoint(point)
            // A single map click picks the receiver point; disarm the tool so
            // the next click selects stations again.
            setMapTool('none')
          } else if (mapTool === 'los') {
            setLosTarget(point)
            // The LOS target is a single point too; re-arm to pick another.
            setMapTool('none')
          } else if (mapTool === 'measure') {
            // The measure tool stays armed so a second click completes the
            // distance or radius gesture.
            addMeasurePoint(point)
          }
        }}
        onViewChange={handleViewChange}
        showBuiltInControls={false}
      />

      <MapShellControls />
      <AnalysisPanel />

      {asOf === null && liveSelection ? (
        <LiveDetailPopover
          selection={liveSelection}
          onClose={() => setLiveSelection(null)}
        />
      ) : null}

      {asOf === null && selectedBtsSiteKey ? (
        <BtsMapPopover
          siteKey={selectedBtsSiteKey}
          onClose={() => setSelectedBtsSiteKey(null)}
        />
      ) : null}
    </section>
  )
})
