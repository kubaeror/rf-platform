import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useLocation, useNavigate } from 'react-router-dom'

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
  buildMapSearch,
  emptyMapSearch,
  filtersFromLayers,
  LAYER_FILTERS,
  layersFromFilters,
  parseMapSearch,
  type MapLayerKey,
  type MapSearch,
} from '@/features/map/mapSearch'
import { MapView, type MapHandle } from '@/features/map/MapView'
import { useDrapGrid } from '@/features/propagation/usePropagation'
import { useStationDetail } from '@/features/stations/useStations'
import {
  DEFAULT_MAP_VIEW,
  sameLiveSelection,
  useUiStore,
  type LiveSelection,
  type MapFilters,
  type PanelTab,
  type UiState,
} from '@/stores/ui'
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
}

const INITIAL_FILTERS = useUiStore.getInitialState().filters
const DEFAULT_LAYERS = layersFromFilters(INITIAL_FILTERS)

function layersParamKey(layers: MapLayerKey[] | null): string {
  return layers === null ? 'null' : layers.join(',')
}

function urlLayersFromFilters(filters: MapFilters): MapLayerKey[] | null {
  const active = layersFromFilters(filters)

  if (
    active.length === DEFAULT_LAYERS.length &&
    active.every((key, index) => key === DEFAULT_LAYERS[index])
  ) {
    return null
  }

  return active
}

function captureDurable(state: UiState): DurableSnapshot {
  return {
    asOf: state.asOf,
    station: state.selectedStationId,
    live: state.liveSelection,
    bts: state.selectedBtsSiteKey,
    panel: state.panel,
    panelOpen: state.panelOpen,
    layers: urlLayersFromFilters(state.filters),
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

function layerBooleans(filters: MapFilters): Partial<MapFilters> {
  const patch: Record<string, boolean> = {}

  for (const entry of LAYER_FILTERS) {
    patch[entry.filter] = filters[entry.filter] as boolean
  }

  return patch as Partial<MapFilters>
}

function sameLayerBooleans(left: MapFilters, right: MapFilters): boolean {
  return LAYER_FILTERS.every(
    (entry) => left[entry.filter] === right[entry.filter],
  )
}

export function MapPage() {
  const location = useLocation()
  const navigate = useNavigate()
  const asOf = useUiStore((state) => state.asOf)
  const filters = useUiStore((state) => state.filters)
  const mapTool = useUiStore((state) => state.mapTool)
  const scanPoint = useUiStore((state) => state.scanPoint)
  const scanRadiusKm = useUiStore((state) => state.scanRadiusKm)
  const losLine = useUiStore((state) => state.losLine)
  const selectedStationId = useUiStore((state) => state.selectedStationId)
  const liveSelection = useUiStore((state) => state.liveSelection)
  const selectedBtsSiteKey = useUiStore(
    (state) => state.selectedBtsSiteKey,
  )
  const panel = useUiStore((state) => state.panel)
  const panelOpen = useUiStore((state) => state.panelOpen)
  const mapViewRequest = useUiStore((state) => state.mapViewRequest)
  const setAsOf = useUiStore((state) => state.setAsOf)
  const setMapView = useUiStore((state) => state.setMapView)
  const setSelectedStationId = useUiStore(
    (state) => state.setSelectedStationId,
  )
  const setLiveSelection = useUiStore((state) => state.setLiveSelection)
  const setSelectedBtsSiteKey = useUiStore(
    (state) => state.setSelectedBtsSiteKey,
  )
  const setScanPoint = useUiStore((state) => state.setScanPoint)
  const setLosTarget = useUiStore((state) => state.setLosTarget)
  const setMapTool = useUiStore((state) => state.setMapTool)

  const mapRef = useRef<MapHandle>(null)
  const navigateRef = useRef(navigate)
  const locationRef = useRef(location)

  // The URL camera is only used to construct the map on mount. Later camera
  // moves are driven by explicit `requestMapView` calls.
  const [initialView] = useState<CameraView | undefined>(() => {
    const parsed = parseMapSearch(location.search).value
    if (parsed.lat === null || parsed.lon === null || parsed.z === null) {
      return undefined
    }

    return { lat: parsed.lat, lon: parsed.lon, zoom: parsed.z }
  })

  /**
   * Transitional URL <-> store bridge.
   *
   * React Router search params are the source of truth for durable map state
   * (as_of, station/live/bts selection, panel, camera, active layers). The
   * existing panels still read/write the Zustand store, so MapPage mirrors
   * URL -> store on mount/back/forward and store -> router on user changes.
   * Camera/time/layer changes use `replace`; selection/panel changes push so
   * back/forward restores them. Tasks 10/19 remove the remaining store bridge.
   */
  const currentUrlValueRef = useRef<MapSearch>(emptyMapSearch())
  const pendingSearchesRef = useRef<Set<string>>(new Set())
  const applyingUrlRef = useRef(false)
  const hasAppliedUrlRef = useRef(false)
  const prevDurableRef = useRef<DurableSnapshot | null>(null)
  const lastSyncedCameraRef = useRef<CameraView | null>(null)
  const suppressedCamerasRef = useRef<CameraView[] | null>(null)
  const [pendingLiveFocus, setPendingLiveFocus] =
    useState<LiveSelection | null>(null)
  const clearPendingLiveFocus = useCallback(() => {
    // Defer the state clear out of the effect commit; a deep-link focus is
    // consumed exactly once and there is nothing to fly to on later polls.
    queueMicrotask(() => setPendingLiveFocus(null))
  }, [])

  const writeSearch = useCallback((value: MapSearch, replace: boolean) => {
    const params = buildMapSearch(value)
    const targetRaw = params.toString()
    const currentRaw = stripQuestion(locationRef.current.search)

    currentUrlValueRef.current = value

    if (
      targetRaw === currentRaw &&
      pendingSearchesRef.current.size === 0
    ) {
      return
    }

    pendingSearchesRef.current.add(targetRaw)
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

      applyingUrlRef.current = true
      try {
        const initial = useUiStore.getState()

        // Layers are applied as a complete boolean set; invalid/absent layers
        // fall back to defaults. A BTS deep link still reveals its canonical
        // site layer so the selected popover is anchored to a visible marker.
        const baseLayers =
          value.layers !== null
            ? filtersFromLayers(initial.filters, value.layers)
            : filtersFromLayers(initial.filters, DEFAULT_LAYERS)
        const nextFilters =
          value.bts && !baseLayers.showBtsSites
            ? { ...baseLayers, showBtsSites: true }
            : baseLayers

        if (!sameLayerBooleans(initial.filters, nextFilters)) {
          initial.setFilters(layerBooleans(nextFilters))
        }

        const beforeAsOf = useUiStore.getState()
        if (beforeAsOf.asOf !== value.asOf) {
          beforeAsOf.setAsOf(value.asOf)
        }

        // Apply low-precedence selections first; store setters clear lower
        // precedence selections, so the final store matches parse precedence.
        let state = useUiStore.getState()
        if (state.selectedBtsSiteKey !== value.bts) {
          state.setSelectedBtsSiteKey(value.bts)
        }

        state = useUiStore.getState()
        if (state.selectedStationId !== value.station) {
          state.setSelectedStationId(value.station)
        }

        state = useUiStore.getState()
        if (!sameLiveSelection(state.liveSelection, value.live)) {
          state.setLiveSelection(value.live)
        }

        state = useUiStore.getState()
        const desiredPanel: PanelTab =
          value.panel ??
          (value.live ? 'live' : value.station ? 'stations' : 'stations')
        if (state.panel !== desiredPanel) {
          state.setPanel(desiredPanel)
        }

        const desiredOpen =
          !value.panelClosed &&
          Boolean(value.live || value.station || value.panel)
        if (state.panelOpen !== desiredOpen) {
          state.setPanelOpen(desiredOpen)
        }

        const cameraState = useUiStore.getState()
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
          suppressedCamerasRef.current = [
            cameraFromMapView(cameraState.mapView),
          ]
          lastSyncedCameraRef.current = view
          cameraState.setMapView({
            ...view,
            bbox: cameraState.mapView.bbox,
          })
          cameraState.requestMapView(view)
        } else if (!firstApplication) {
          suppressedCamerasRef.current = [
            defaultView,
            cameraFromMapView(cameraState.mapView),
          ]
          lastSyncedCameraRef.current = defaultView
          cameraState.setMapView({
            ...DEFAULT_MAP_VIEW,
            bbox: cameraState.mapView.bbox,
          })
          cameraState.requestMapView(defaultView)
        } else {
          lastSyncedCameraRef.current = defaultView
          if (
            cameraState.mapView.bbox ||
            !sameCamera(cameraFromMapView(cameraState.mapView), defaultView)
          ) {
            suppressedCamerasRef.current = [defaultView]
            cameraState.setMapView({ ...DEFAULT_MAP_VIEW, bbox: '' })
          }
        }
      } finally {
        applyingUrlRef.current = false
      }

      setPendingLiveFocus(value.live)

      // Drop invalid/conflicting params and canonicalize the URL once.
      const canonical = buildMapSearch(value).toString()
      const currentCanonical = new URLSearchParams(search).toString()
      currentUrlValueRef.current = value

      if (canonical !== currentCanonical) {
        pendingSearchesRef.current.add(canonical)
        navigateRef.current(
          {
            pathname: locationRef.current.pathname,
            search: canonical ? `?${canonical}` : '',
            hash: locationRef.current.hash,
          },
          { replace: true },
        )
      }

      prevDurableRef.current = captureDurable(useUiStore.getState())
    },
    [setPendingLiveFocus],
  )

  // Keep the latest router primitives available to stable callbacks and the
  // external store subscription without reading them during render.
  useEffect(() => {
    navigateRef.current = navigate
    locationRef.current = location
  }, [location, navigate])

  // URL -> store on mount and every external navigation (back/forward, links).
  useEffect(() => {
    const raw = stripQuestion(location.search)

    if (pendingSearchesRef.current.has(raw)) {
      pendingSearchesRef.current.delete(raw)
      return
    }

    pendingSearchesRef.current.clear()
    applySearch(location.search)
  }, [applySearch, location.search])

  // Store -> URL for durable fields. Changes are batched through React, so
  // multi-setter actions (e.g. select + open panel) produce one navigation.
  useEffect(() => {
    if (applyingUrlRef.current) {
      return
    }

    const state = useUiStore.getState()
    const previous = prevDurableRef.current
    const current = captureDurable(state)

    if (previous === null) {
      prevDurableRef.current = current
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
    writeSearch,
  ])

  // Camera updates come from the map itself on pan/zoom (potentially many
  // times); subscribe outside React so MapPage does not re-render for each
  // one and write them with replace so history is not polluted.
  useEffect(() => {
    return useUiStore.subscribe((state, previousState) => {
      if (state.mapView === previousState.mapView) {
        return
      }
      if (applyingUrlRef.current) {
        return
      }
      if (!state.mapView.bbox) {
        return
      }

      const view = cameraFromMapView(state.mapView)
      const last = lastSyncedCameraRef.current
      if (last && sameCamera(view, last)) {
        return
      }

      const suppressed = suppressedCamerasRef.current
      if (suppressed?.some((candidate) => sameCamera(candidate, view))) {
        return
      }

      suppressedCamerasRef.current = null
      lastSyncedCameraRef.current = view
      const next: MapSearch = {
        ...currentUrlValueRef.current,
        lat: view.lat,
        lon: view.lon,
        z: view.zoom,
      }
      writeSearch(next, true)
    })
  }, [writeSearch])

  const liveTileVersion = useLiveTileVersion()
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
    useUiStore.getState().setPanel('stations')
    useUiStore.getState().setPanelOpen(true)
  }

  function handleSelectLive(selection: LiveSelection) {
    setSelectedStationId(null)
    setLiveSelection(selection)
  }

  function handleSelectBts(siteKey: string) {
    // The store setter clears the station and live selections.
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
      <MapView
        ref={mapRef}
        asOf={asOf}
        initialView={initialView}
        viewRequest={mapViewRequest}
        filters={filters}
        liveTileVersion={liveTileVersion}
        liveSelection={liveSelection}
        selectedStation={selectedStation ?? null}
        sondeTrack={sondeTrack}
        drapGrid={drapGrid}
        scanArea={
          scanPoint ? { ...scanPoint, radiusKm: scanRadiusKm } : null
        }
        losLine={losLine}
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
          }
        }}
        onViewChange={setMapView}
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
}
