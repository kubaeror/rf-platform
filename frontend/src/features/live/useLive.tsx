import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useEffect, useState } from 'react'

import { apiFetch } from '@/lib/api'
import type {
  LiveRepeaterParams,
  LiveRepeaterSummary,
  LiveSondeDetail,
  LiveSondeParams,
  LiveSondeSummary,
  Page,
  WebSdrParams,
  WebSdrSummary,
} from '@/types/api'

/** Live MVT tiles are refetched on the same cadence as the API cache. */
export const LIVE_TILE_REFRESH_MS = 30_000

/** Paginated live repeater list; keeps the previous page visible while loading. */
export function useLiveRepeaters(params: LiveRepeaterParams) {
  return useQuery({
    queryKey: ['live-repeaters', params],
    queryFn: ({ signal }) =>
      apiFetch<Page<LiveRepeaterSummary>>('/api/v1/live/repeaters', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
    refetchInterval: 60_000,
  })
}

/** Paginated live radiosonde list; the source updates faster than repeaters. */
export function useLiveSondes(params: LiveSondeParams) {
  return useQuery({
    queryKey: ['live-sondes', params],
    queryFn: ({ signal }) =>
      apiFetch<Page<LiveSondeSummary>>('/api/v1/live/sondes', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
    refetchInterval: 15_000,
  })
}

/** Paginated curated WebSDR receiver list. */
export function useLiveWebSdrs(params: WebSdrParams) {
  return useQuery({
    queryKey: ['live-web-sdrs', params],
    queryFn: ({ signal }) =>
      apiFetch<Page<WebSdrSummary>>('/api/v1/live/web-sdrs', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
    refetchInterval: 60_000,
  })
}

/** One sonde with its recent track; disabled until a serial is selected. */
export function useSondeDetail(serial: string | null, hours = 2) {
  return useQuery({
    queryKey: ['live-sonde', serial, hours],
    queryFn: ({ signal }) =>
      apiFetch<LiveSondeDetail>(
        `/api/v1/live/sondes/${encodeURIComponent(serial ?? '')}`,
        { query: { hours }, signal },
      ),
    enabled: Boolean(serial),
    refetchInterval: 15_000,
  })
}

/**
 * A cache-busting token for the live MVT templates. Incrementing it every
 * `LIVE_TILE_REFRESH_MS` makes MapLibre request fresh tiles on the polling
 * cadence while the API still answers 304 when nothing changed.
 */
export function useLiveTileVersion(): number {
  const [version, setVersion] = useState(0)

  useEffect(() => {
    const timer = window.setInterval(() => {
      setVersion((current) => current + 1)
    }, LIVE_TILE_REFRESH_MS)

    return () => window.clearInterval(timer)
  }, [])

  return version
}
