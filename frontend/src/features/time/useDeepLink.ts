import { useCallback, useEffect, useRef } from 'react'
import { useLocation } from 'react-router-dom'

import {
  sameLiveSelection,
  useUiStore,
  type LiveSelection,
} from '@/stores/ui'

export const STATION_PARAM = 'station'
export const LIVE_PARAM = 'live'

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
    case 'websdr':
      return `websdr:${selection.id}`
  }
}

interface DeepLinkState {
  station: string | null
  live: LiveSelection | null
}

/**
 * The URL carries at most one selection. A valid `live` value wins over a
 * stale `station` value, so switching from a station to a live item never
 * leaves both params behind.
 */
function readDeepLink(search: string): DeepLinkState {
  const params = new URLSearchParams(search)
  const live = parseLiveParam(params.get(LIVE_PARAM))
  const station = params.get(STATION_PARAM)?.trim() || null

  return live ? { station: null, live } : { station, live: null }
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

/**
 * Keep the `station` and `live` query parameters in sync with the selection
 * store without a router navigation. The URL is the entry point; store
 * changes are written back with `history.replaceState` so the back button is
 * not polluted.
 */
export function useDeepLink(): void {
  const location = useLocation()
  const selectedStationId = useUiStore((state) => state.selectedStationId)
  const liveSelection = useUiStore((state) => state.liveSelection)
  const setSelectedStationId = useUiStore(
    (state) => state.setSelectedStationId,
  )
  const setLiveSelection = useUiStore((state) => state.setLiveSelection)
  const setPanel = useUiStore((state) => state.setPanel)
  const setPanelOpen = useUiStore((state) => state.setPanelOpen)
  const setDeepLinkLiveFocus = useUiStore(
    (state) => state.setDeepLinkLiveFocus,
  )

  // Values the store has not caught up with yet. While a URL sync is pending,
  // the stale store value must not be written back to the URL.
  const pendingStation = useRef<string | null | undefined>(undefined)
  const pendingLive = useRef<LiveSelection | null | undefined>(undefined)

  const onMap = location.pathname.startsWith('/map')

  const applySearch = useCallback(
    (search: string) => {
      const next = readDeepLink(search)
      const state = useUiStore.getState()
      const stationMatches = state.selectedStationId === next.station
      const liveMatches = sameLiveSelection(state.liveSelection, next.live)

      if (stationMatches && liveMatches) {
        // No re-render will clear the pending values below, so clear them now;
        // otherwise the next store change would be mistaken for a stale value.
        pendingStation.current = undefined
        pendingLive.current = undefined
        writeStationToLocation(next.station)
        writeLiveToLocation(next.live)
      } else {
        // Only the selection that is actually changing gets a pending value.
        // The matched selection's effect will not re-run, so leaving its ref
        // set would suppress every later URL write for that param.
        pendingStation.current = stationMatches ? undefined : next.station
        pendingLive.current = liveMatches ? undefined : next.live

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
        setPanel('live')
        // On mobile and tablet the panel lives in a modal sheet, which stays
        // closed unless the deep link explicitly opens it.
        setPanelOpen(true)
      } else if (next.station) {
        setPanel('stations')
        setPanelOpen(true)
      }
    },
    [
      setDeepLinkLiveFocus,
      setLiveSelection,
      setPanel,
      setPanelOpen,
      setSelectedStationId,
    ],
  )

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
}
