import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useEffect, useState } from 'react'

import { apiFetch } from '@/lib/api'
import type {
  LiveRepeaterDetail,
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

/** Live list page size, matching the station list contract. */
export const LIVE_PAGE_SIZE = 50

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

/** One live repeater with its descriptive fields. */
export function useLiveRepeaterDetail(id: string | null) {
  return useQuery({
    queryKey: ['live-repeater', id],
    queryFn: ({ signal }) =>
      apiFetch<LiveRepeaterDetail>(
        `/api/v1/live/repeaters/${encodeURIComponent(id ?? '')}`,
        { signal },
      ),
    enabled: Boolean(id),
    refetchInterval: 60_000,
  })
}

/**
 * The curated WebSDR list has no detail endpoint. Fetch one page (the list is
 * admin-curated and small) and pick the selected receiver by id.
 */
export function useLiveWebSdrDetail(id: string | null) {
  return useQuery({
    queryKey: ['live-web-sdr', id],
    queryFn: async ({ signal }) => {
      const page = await apiFetch<Page<WebSdrSummary>>(
        '/api/v1/live/web-sdrs',
        { query: { limit: 200 }, signal },
      )

      return page.items.find((item) => item.id === id) ?? null
    },
    enabled: Boolean(id),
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

interface PagedListState<T> {
  key: string
  pages: Page<T>[]
}

/**
 * Accumulate "load more" pages for a live list. A changed filter key starts a
 * fresh accumulation; the direct response is rendered until the merge effect
 * catches up, so a successful fetch never paints an empty state for a frame.
 */
export function useLivePagedList<T>(
  data: Page<T> | undefined,
  isPlaceholderData: boolean,
  filterKey: string,
): { items: T[]; total: number } {
  const [state, setState] = useState<PagedListState<T>>({ key: '', pages: [] })

  useEffect(() => {
    if (!data || isPlaceholderData) {
      return
    }

    setState((previous) => {
      const base = previous.key === filterKey ? previous.pages : []
      const index = base.findIndex((page) => page.offset === data.offset)
      const pages =
        index >= 0
          ? base.map((page, pageIndex) => (pageIndex === index ? data : page))
          : [...base, data]

      pages.sort((left, right) => left.offset - right.offset)

      return { key: filterKey, pages }
    })
  }, [data, filterKey, isPlaceholderData])

  const accumulated =
    state.key === filterKey ? state.pages.flatMap((page) => page.items) : []
  const items =
    accumulated.length > 0
      ? accumulated
      : data && !isPlaceholderData
        ? data.items
        : []

  return { items, total: data?.total ?? 0 }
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
