import { useCallback, useEffect, useRef } from 'react'
import { useLocation } from 'react-router-dom'

import { MAP_MAX_ZOOM } from '@/features/map/mapConfig'
import {
  DEFAULT_MAP_VIEW,
  sameLiveSelection,
  useUiStore,
  type LiveSelection,
  type MapView,
  type PanelTab,
} from '@/stores/ui'

export const STATION_PARAM = 'station'
export const LIVE_PARAM = 'live'
/** The unified-BTS map selection: the raw `site_key`, current-only. */
export const BTS_PARAM = 'bts'
export const PANEL_PARAM = 'panel'
export const LAT_PARAM = 'lat'
export const LON_PARAM = 'lon'
export const ZOOM_PARAM = 'z'
/** The BTS page detail selection; stripped on logout like the map params. */
export const BTS_SITE_PARAM = 'site'

/** URL params owned by the map/deep-link state, cleared when a session ends. */
export const DEEP_LINK_PARAMS = [
  STATION_PARAM,
  LIVE_PARAM,
  BTS_PARAM,
  PANEL_PARAM,
  LAT_PARAM,
  LON_PARAM,
  ZOOM_PARAM,
  BTS_SITE_PARAM,
] as const

const PANEL_TABS: readonly PanelTab[] = ['stations', 'live', 'scanner', 'los']

interface UrlMapView {
  lat: number
  lon: number
  zoom: number
}

function parsePanelParam(value: string | null): PanelTab | null {
  if (!value) {
    return null
  }

  return PANEL_TABS.includes(value as PanelTab) ? (value as PanelTab) : null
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

/**
 * The map view is restored only when `lat`, `lon`, and `z` are all present and
 * inside their valid ranges; a partial or malformed view is ignored entirely.
 */
function parseMapViewParam(search: string): UrlMapView | null {
  const params = new URLSearchParams(search)
  const lat = parseNumberParam(params.get(LAT_PARAM))
  const lon = parseNumberParam(params.get(LON_PARAM))
  const zoom = parseNumberParam(params.get(ZOOM_PARAM))

  if (lat === null || lon === null || zoom === null) {
    return null
  }

  if (lat < -90 || lat > 90) {
    return null
  }

  if (lon < -180 || lon > 180) {
    return null
  }

  if (zoom < 0 || zoom > MAP_MAX_ZOOM) {
    return null
  }

  return { lat, lon, zoom }
}

function sameMapViewport(left: MapView, right: UrlMapView): boolean {
  return (
    left.lat === right.lat &&
    left.lon === right.lon &&
    left.zoom === right.zoom
  )
}

/**
 * Params that are present in the URL but cannot be applied. A malformed panel
 * is dropped on its own; an incomplete or out-of-range `lat`/`lon`/`z` trio is
 * dropped as a set so a half-restored camera never lingers in the address bar.
 */
function invalidUrlParams(search: string): string[] {
  const params = new URLSearchParams(search)
  const invalid: string[] = []
  const panel = params.get(PANEL_PARAM)

  if (panel !== null && parsePanelParam(panel) === null) {
    invalid.push(PANEL_PARAM)
  }

  if (params.has(BTS_PARAM) && !params.get(BTS_PARAM)?.trim()) {
    invalid.push(BTS_PARAM)
  }

  const hasMapParam =
    params.has(LAT_PARAM) || params.has(LON_PARAM) || params.has(ZOOM_PARAM)

  if (hasMapParam && parseMapViewParam(search) === null) {
    for (const key of [LAT_PARAM, LON_PARAM, ZOOM_PARAM]) {
      if (params.has(key)) {
        invalid.push(key)
      }
    }
  }

  return invalid
}

function formatNumber(value: number): string {
  return String(Number(value.toFixed(6)))
}

/**
 * Parse the `live` query parameter. The format is `repeater:<id>`,
 * `sonde:<serial>`, or `websdr:<id>`; anything else is ignored. Values are
 * trimmed and IDs may not contain another separator.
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

interface DeepLinkState {
  station: string | null
  live: LiveSelection | null
  bts: string | null
}

/**
 * The URL carries at most one selection. Precedence is explicit and stable:
 * `live` wins over `station`, which wins over the unified-BTS `bts` key. A
 * lower-precedence param is stripped instead of leaving two selections live.
 */
function readDeepLink(search: string): DeepLinkState {
  const params = new URLSearchParams(search)
  const live = parseLiveParam(params.get(LIVE_PARAM))
  const station = params.get(STATION_PARAM)?.trim() || null
  const bts = params.get(BTS_PARAM)?.trim() || null

  if (live) {
    return { station: null, live, bts: null }
  }

  return { station, live: null, bts: station ? null : bts }
}

function updateLocation(mutate: (params: URLSearchParams) => void): void {
  if (typeof window === 'undefined') {
    return
  }

  const url = new URL(window.location.href)
  mutate(url.searchParams)

  window.history.replaceState(
    window.history.state,
    '',
    `${url.pathname}${url.search}${url.hash}`,
  )
}

/**
 * The query string with every map/deep-link param removed. Used when a session
 * ends so a later login cannot reopen the previous user's selection or camera.
 * Unrelated params (`as_of`) are left to their own hook.
 */
export function stripDeepLinkParams(search: string): string {
  const params = new URLSearchParams(search)

  for (const key of DEEP_LINK_PARAMS) {
    params.delete(key)
  }

  return params.toString()
}

function writeStationToLocation(station: string | null): void {
  updateLocation((params) => {
    if (station) {
      params.set(STATION_PARAM, station)
    } else {
      params.delete(STATION_PARAM)
    }
  })
}

function writeLiveToLocation(live: LiveSelection | null): void {
  updateLocation((params) => {
    if (live) {
      params.set(LIVE_PARAM, formatLiveParam(live))
    } else {
      params.delete(LIVE_PARAM)
    }
  })
}

function writeBtsToLocation(siteKey: string | null): void {
  updateLocation((params) => {
    if (siteKey) {
      params.set(BTS_PARAM, siteKey)
    } else {
      params.delete(BTS_PARAM)
    }
  })
}

function writePanelToLocation(panel: PanelTab): void {
  updateLocation((params) => {
    params.set(PANEL_PARAM, panel)
  })
}

/**
 * Only real viewports are persisted: the default store view never reached the
 * map, so writing it on mount would add params for a map the user has not
 * moved yet.
 */
function writeMapViewToLocation(mapView: MapView): void {
  updateLocation((params) => {
    params.set(LAT_PARAM, formatNumber(mapView.lat))
    params.set(LON_PARAM, formatNumber(mapView.lon))
    params.set(ZOOM_PARAM, formatNumber(mapView.zoom))
  })
}

/**
 * Keep the map query parameters (`station`, `live`, `bts`, `panel`, `lat`,
 * `lon`, `z`) in sync with the UI store without a router navigation. The URL
 * is the entry point; store changes are written back with `replaceState` so
 * the back button is not polluted. A `bts` value is the raw canonical
 * `site_key` and is current-only.
 */
export function useDeepLink(): void {
  const location = useLocation()
  const selectedStationId = useUiStore((state) => state.selectedStationId)
  const liveSelection = useUiStore((state) => state.liveSelection)
  const selectedBtsSiteKey = useUiStore(
    (state) => state.selectedBtsSiteKey,
  )
  const panel = useUiStore((state) => state.panel)
  const resetNonce = useUiStore((state) => state.resetNonce)
  const setSelectedStationId = useUiStore(
    (state) => state.setSelectedStationId,
  )
  const setLiveSelection = useUiStore((state) => state.setLiveSelection)
  const setSelectedBtsSiteKey = useUiStore(
    (state) => state.setSelectedBtsSiteKey,
  )
  const setFilters = useUiStore((state) => state.setFilters)
  const setPanel = useUiStore((state) => state.setPanel)
  const setPanelOpen = useUiStore((state) => state.setPanelOpen)
  const setMapView = useUiStore((state) => state.setMapView)
  const setMapViewFromUrl = useUiStore((state) => state.setMapViewFromUrl)
  const requestMapView = useUiStore((state) => state.requestMapView)
  const setDeepLinkLiveFocus = useUiStore(
    (state) => state.setDeepLinkLiveFocus,
  )

  // Values the store has not caught up with yet. While a URL sync is pending,
  // the stale store value must not be written back to the URL.
  const pendingStation = useRef<string | null | undefined>(undefined)
  const pendingLive = useRef<LiveSelection | null | undefined>(undefined)
  const pendingBts = useRef<string | null | undefined>(undefined)
  const pendingPanel = useRef<PanelTab | undefined>(undefined)
  const pendingMapView = useRef<UrlMapView | undefined>(undefined)
  // Do not add the default panel to an otherwise clean URL on mount; only an
  // actual tab change is persisted.
  const writtenPanel = useRef(panel)
  // The router location effect and the native popstate listener can report the
  // same URL; applying it twice would issue a second map request after the
  // first one was consumed. Deduplicate at this shared boundary.
  const lastAppliedSearch = useRef<string | undefined>(undefined)
  // A first application (initial `/map` entry) must not move the camera: the
  // map constructs itself at the default view. Later URL applications without
  // a map view reset an already-mounted map instead.
  const hasAppliedSearch = useRef(false)
  // While a URL without a map view is being applied, the store briefly reports
  // the default camera and the map echoes it back. Neither may be written into
  // the now-bare URL; the first genuinely different view re-enables writes.
  const suppressedMapView = useRef<UrlMapView | undefined>(undefined)
  const viewBeforeReset = useRef<UrlMapView | undefined>(undefined)
  // Skip the reset handler's first run: mounting is not a session reset.
  const lastResetNonce = useRef(resetNonce)

  const onMap = location.pathname.startsWith('/map')

  const applySearch = useCallback(
    (search: string) => {
      if (lastAppliedSearch.current === search) {
        return
      }

      lastAppliedSearch.current = search
      const firstApplication = !hasAppliedSearch.current
      hasAppliedSearch.current = true

      const next = readDeepLink(search)
      const params = new URLSearchParams(search)
      const state = useUiStore.getState()

      // The unified BTS layer is default-off. A `bts` deep link (direct URL,
      // refresh, bookmark) must reveal the canonical site it selects; this is
      // the only place the URL forces the toggle, and a later user toggle-off
      // stays untouched because it does not re-apply the search.
      if (next.bts && !state.filters.showBtsSites) {
        setFilters({ showBtsSites: true })
      }

      // The address bar must not keep params the app cannot apply. Only the
      // offending keys are removed; unrelated params (`as_of`, `station`,
      // `live`) are preserved.
      const removals = new Set(invalidUrlParams(search))

      // A selection owns the visible tab, so a `panel` beside `station`/`live`
      // can never win. Drop it instead of leaving a conflicting value to be
      // restored on the next visit. A unified-BTS selection has no tab, so a
      // `panel` beside `bts` remains a genuine user choice.
      if ((next.station || next.live) && params.has(PANEL_PARAM)) {
        removals.add(PANEL_PARAM)
      }

      if (removals.size > 0) {
        updateLocation((locationParams) => {
          for (const key of removals) {
            locationParams.delete(key)
          }
        })
      }

      const stationMatches = state.selectedStationId === next.station
      const liveMatches = sameLiveSelection(state.liveSelection, next.live)
      const btsMatches = state.selectedBtsSiteKey === next.bts

      // A selection owns the panel; a bare `panel` only applies without one.
      const urlPanel =
        next.live || next.station
          ? null
          : parsePanelParam(params.get(PANEL_PARAM))
      const urlMapView = parseMapViewParam(search)

      if (stationMatches && liveMatches && btsMatches) {
        // No re-render will clear the pending values below, so clear them now;
        // otherwise the next store change would be mistaken for a stale value.
        pendingStation.current = undefined
        pendingLive.current = undefined
        pendingBts.current = undefined
        writeStationToLocation(next.station)
        writeLiveToLocation(next.live)
        writeBtsToLocation(next.bts)
      } else {
        // Only the selection that is actually changing gets a pending value.
        // The matched selection's effect will not re-run, so leaving its ref
        // set would suppress every later URL write for that param.
        pendingStation.current = stationMatches ? undefined : next.station
        pendingLive.current = liveMatches ? undefined : next.live
        pendingBts.current = btsMatches ? undefined : next.bts

        // Apply low-precedence selections first: the higher-precedence setter
        // clears the lower one, so the final store matches `readDeepLink`.
        if (!btsMatches) {
          setSelectedBtsSiteKey(next.bts)
        }

        if (!stationMatches) {
          setSelectedStationId(next.station)
        }

        if (!liveMatches) {
          setLiveSelection(next.live)
        }
      }

      // MapPage waits for the detail query before flying, so a deep link
      // still lands correctly when the map or its data is not ready yet.
      setDeepLinkLiveFocus(next.live)

      if (next.live) {
        pendingPanel.current = undefined
        setPanel('live')
        // On mobile and tablet the panel lives in a modal sheet, which stays
        // closed unless the deep link explicitly opens it.
        setPanelOpen(true)
      } else if (next.station) {
        pendingPanel.current = undefined
        setPanel('stations')
        setPanelOpen(true)
      } else if (urlPanel) {
        const panelMatches = state.panel === urlPanel
        pendingPanel.current = panelMatches ? undefined : urlPanel

        if (!panelMatches) {
          setPanel(urlPanel)
        }

        // A bare `?panel=` still needs to open the mobile/tablet sheet.
        setPanelOpen(true)
      }

      if (urlMapView) {
        const viewMatches = sameMapViewport(state.mapView, urlMapView)
        // Preserve the bbox: it belongs to the live map, not to the URL.
        pendingMapView.current = viewMatches ? undefined : urlMapView
        suppressedMapView.current = undefined
        viewBeforeReset.current = undefined
        setMapView({ ...urlMapView, bbox: state.mapView.bbox })

        // The store update alone cannot move an already-mounted map, so an
        // explicit request (with a fresh seq) drives `jumpTo` on popstate.
        requestMapView(urlMapView)
        setMapViewFromUrl(true)
      } else {
        // The URL no longer describes a camera. Clear the "restored from URL"
        // marker so a later map mount uses the default view again.
        setMapViewFromUrl(false)

        // The first application is the initial `/map` entry: the map is
        // constructed at the default view, so requesting it would be a
        // redundant jump. Every later application (a popstate, a re-entry,
        // or a URL change) must move an already-mounted map back to default.
        if (!firstApplication) {
          pendingMapView.current = DEFAULT_MAP_VIEW
          suppressedMapView.current = DEFAULT_MAP_VIEW
          viewBeforeReset.current = {
            lat: state.mapView.lat,
            lon: state.mapView.lon,
            zoom: state.mapView.zoom,
          }
          setMapView({ ...DEFAULT_MAP_VIEW, bbox: state.mapView.bbox })
          requestMapView({
            lat: DEFAULT_MAP_VIEW.lat,
            lon: DEFAULT_MAP_VIEW.lon,
            zoom: DEFAULT_MAP_VIEW.zoom,
          })
        }
      }
    },
    [
      requestMapView,
      setDeepLinkLiveFocus,
      setFilters,
      setLiveSelection,
      setMapView,
      setMapViewFromUrl,
      setPanel,
      setPanelOpen,
      setSelectedBtsSiteKey,
      setSelectedStationId,
    ],
  )

  // A session reset (logout / 401) replaces the store wholesale. Drop every
  // ref that described the old URL state so the defaults cannot be written
  // back as if they were user choices and the next URL application is not
  // mistaken for one we already applied. The first run only records the
  // current nonce: mounting is not a reset.
  useEffect(() => {
    if (lastResetNonce.current === resetNonce) {
      return
    }
    lastResetNonce.current = resetNonce

    const state = useUiStore.getState()

    writtenPanel.current = state.panel
    pendingStation.current = undefined
    pendingLive.current = undefined
    pendingBts.current = undefined
    pendingPanel.current = undefined
    pendingMapView.current = undefined
    suppressedMapView.current = undefined
    viewBeforeReset.current = undefined
    lastAppliedSearch.current = undefined
    hasAppliedSearch.current = false
  }, [resetNonce])

  // The map writes its own viewport through `setMapView` on every debounced
  // pan. Subscribe outside React so the shell does not re-render for each one;
  // `applySearch` still reads the latest store snapshot directly.
  useEffect(() => {
    if (!onMap) {
      return
    }

    return useUiStore.subscribe((state, previousState) => {
      if (state.mapView === previousState.mapView) {
        return
      }

      const pending = pendingMapView.current
      if (pending !== undefined) {
        pendingMapView.current = undefined

        // The map view that came from the URL is already in the address bar.
        if (sameMapViewport(state.mapView, pending)) {
          return
        }
      }

      // Until the map reports a real viewport, the store still holds the
      // default view and writing it would invent params the URL never had.
      if (!state.mapView.bbox) {
        return
      }

      // A URL without a map view just reset the camera; neither the default
      // view nor a late echo of the previous URL view may be written back to
      // the now-bare URL. The first genuinely different view re-enables
      // writes.
      const suppressed = suppressedMapView.current
      if (
        suppressed !== undefined &&
        (sameMapViewport(state.mapView, suppressed) ||
          (viewBeforeReset.current !== undefined &&
            sameMapViewport(state.mapView, viewBeforeReset.current)))
      ) {
        return
      }
      suppressedMapView.current = undefined
      viewBeforeReset.current = undefined

      writeMapViewToLocation(state.mapView)
    })
  }, [onMap])

  useEffect(() => {
    if (onMap) {
      return
    }

    // Leaving `/map` ends the URL's ownership of this view. Returning to the
    // same search is a fresh entry and must apply again, otherwise the camera
    // and panel from the previous visit would silently stay deduplicated.
    lastAppliedSearch.current = undefined
  }, [onMap])

  useEffect(() => {
    if (!onMap) {
      return
    }

    applySearch(location.search)
  }, [applySearch, location.search, onMap])

  useEffect(() => {
    if (!onMap) {
      return
    }

    const syncFromWindow = () => {
      if (!window.location.pathname.startsWith('/map')) {
        return
      }

      applySearch(window.location.search)
    }

    window.addEventListener('popstate', syncFromWindow)

    return () => {
      window.removeEventListener('popstate', syncFromWindow)
    }
  }, [applySearch, onMap])

  useEffect(() => {
    if (!onMap) {
      return
    }

    if (pendingStation.current !== undefined) {
      if (selectedStationId !== pendingStation.current) {
        return
      }

      pendingStation.current = undefined
    }

    writeStationToLocation(selectedStationId)
  }, [onMap, selectedStationId])

  useEffect(() => {
    if (!onMap) {
      return
    }

    if (pendingLive.current !== undefined) {
      if (!sameLiveSelection(liveSelection, pendingLive.current)) {
        return
      }

      pendingLive.current = undefined
    }

    writeLiveToLocation(liveSelection)
  }, [liveSelection, onMap])

  useEffect(() => {
    if (!onMap) {
      return
    }

    if (pendingBts.current !== undefined) {
      if (selectedBtsSiteKey !== pendingBts.current) {
        return
      }

      pendingBts.current = undefined
    }

    writeBtsToLocation(selectedBtsSiteKey)
  }, [onMap, selectedBtsSiteKey])

  useEffect(() => {
    if (!onMap) {
      return
    }

    // A selection owns the panel: the tab it opens is derived, not a URL
    // choice, so it must never be written into the address bar.
    if (selectedStationId !== null || liveSelection !== null) {
      writtenPanel.current = panel
      pendingPanel.current = undefined
      return
    }

    if (pendingPanel.current !== undefined) {
      if (panel !== pendingPanel.current) {
        return
      }

      pendingPanel.current = undefined
    }

    if (panel === writtenPanel.current) {
      return
    }

    writtenPanel.current = panel
    writePanelToLocation(panel)
  }, [liveSelection, onMap, panel, selectedStationId])
}
