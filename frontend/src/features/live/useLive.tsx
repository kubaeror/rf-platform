import {
  keepPreviousData,
  useQuery,
  useQueryClient,
  type QueryClient,
} from '@tanstack/react-query'
import { useCallback, useEffect, useState } from 'react'

import { apiFetch } from '@/lib/api'
import type {
  LiveAprsDetail,
  LiveAprsParams,
  LiveAprsSummary,
  LiveRepeaterDetail,
  LiveRepeaterParams,
  LiveRepeaterSummary,
  LiveSondeDetail,
  LiveSondeParams,
  LiveSondeSummary,
  MeshNodeDetail,
  MeshNodeParams,
  MeshNodeSummary,
  Page,
  WebSdrParams,
  WebSdrSummary,
} from '@/types/api'

/** Live MVT tiles are refetched on the same cadence as the API cache. */
export const LIVE_TILE_REFRESH_MS = 30_000

/** Live list page size, matching the station list contract. */
export const LIVE_PAGE_SIZE = 50

/** Shared debounce for live list search inputs. */
export const LIVE_SEARCH_DEBOUNCE_MS = 250

/** Live repeater rows change relatively slowly; poll once a minute. */
export const LIVE_REPEATER_REFRESH_MS = 60_000

/** Sondes report new positions far more often than repeaters change. */
export const LIVE_SONDE_REFRESH_MS = 15_000

/** The curated WebSDR receiver checks run once a minute. */
export const LIVE_WEB_SDR_REFRESH_MS = 60_000

/** APRS is a constant stream; poll the current-state API once a minute. */
export const LIVE_APRS_REFRESH_MS = 60_000

/** Mesh snapshots change slowly; poll the current-state API once a minute. */
export const LIVE_MESH_REFRESH_MS = 60_000

/**
 * The curated WebSDR list has no detail endpoint. Its administrative list is
 * expected to stay below this bound; the lookup reports when it does not.
 */
export const WEB_SDR_DETAIL_LIMIT = 200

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
    refetchInterval: LIVE_REPEATER_REFRESH_MS,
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
    refetchInterval: LIVE_SONDE_REFRESH_MS,
  })
}

/** Paginated current APRS station list. */
export function useLiveAprs(params: LiveAprsParams) {
  return useQuery({
    queryKey: ['live-aprs', params],
    queryFn: ({ signal }) =>
      apiFetch<Page<LiveAprsSummary>>('/api/v1/live/aprs', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
    refetchInterval: LIVE_APRS_REFRESH_MS,
  })
}

/** Paginated current Meshtastic/MeshCore node list. */
export function useLiveMeshNodes(params: MeshNodeParams) {
  return useQuery({
    queryKey: ['live-mesh-nodes', params],
    queryFn: ({ signal }) =>
      apiFetch<Page<MeshNodeSummary>>('/api/v1/live/mesh-nodes', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
    refetchInterval: LIVE_MESH_REFRESH_MS,
  })
}

/** One mesh node with its typed provenance fields. */
export function useLiveMeshNodeDetail(id: number | null) {
  return useQuery({
    queryKey: ['live-mesh-node', id],
    queryFn: ({ signal }) =>
      apiFetch<MeshNodeDetail>(`/api/v1/live/mesh-nodes/${id}`, { signal }),
    enabled: id !== null,
    refetchInterval: LIVE_MESH_REFRESH_MS,
  })
}

/** One APRS station with weather/telemetry and provenance. */
export function useLiveAprsDetail(callsign: string | null) {
  return useQuery({
    queryKey: ['live-aprs-detail', callsign],
    queryFn: ({ signal }) =>
      apiFetch<LiveAprsDetail>(
        `/api/v1/live/aprs/${encodeURIComponent(callsign ?? '')}`,
        { signal },
      ),
    enabled: Boolean(callsign),
    refetchInterval: LIVE_APRS_REFRESH_MS,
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
    refetchInterval: LIVE_WEB_SDR_REFRESH_MS,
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
    refetchInterval: LIVE_REPEATER_REFRESH_MS,
  })
}

/**
 * The result of looking up a WebSDR receiver. `complete` is false when the
 * curated list is larger than the page that was searched, so an absent
 * receiver may simply live on a later page.
 */
export interface WebSdrLookup {
  receiver: WebSdrSummary | null
  complete: boolean
}

function findCachedWebSdr(
  queryClient: QueryClient,
  id: string,
): WebSdrSummary | null {
  const pages = queryClient.getQueriesData<Page<WebSdrSummary>>({
    queryKey: ['live-web-sdrs'],
  })

  for (const [, page] of pages) {
    const receiver = page?.items.find((item) => item.id === id)
    if (receiver) {
      return receiver
    }
  }

  return null
}

/**
 * The curated WebSDR list has no detail endpoint. Prefer any page the list has
 * already loaded, then fetch one bounded page and pick the selected receiver
 * by id.
 */
export function useLiveWebSdrDetail(id: string | null) {
  const queryClient = useQueryClient()

  return useQuery({
    queryKey: ['live-web-sdr', id],
    queryFn: async ({ signal }): Promise<WebSdrLookup> => {
      const requestedId = id ?? ''
      const cached = findCachedWebSdr(queryClient, requestedId)

      if (cached) {
        return { receiver: cached, complete: true }
      }

      const page = await apiFetch<Page<WebSdrSummary>>(
        '/api/v1/live/web-sdrs',
        { query: { limit: WEB_SDR_DETAIL_LIMIT }, signal },
      )

      return {
        receiver: page.items.find((item) => item.id === requestedId) ?? null,
        complete: page.items.length >= page.total,
      }
    },
    enabled: Boolean(id),
    refetchInterval: LIVE_WEB_SDR_REFRESH_MS,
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
    refetchInterval: LIVE_SONDE_REFRESH_MS,
  })
}


interface PagedListState<T> {
  key: string
  pages: Page<T>[]
}

/**
 * Accumulate "load more" pages for a live list. A changed filter key starts a
 * fresh accumulation. Pages merge during render, so the fetched response is
 * visible on that same render and a successful fetch never paints an empty
 * state for a frame.
 *
 * Live rows can shift between offset pages while a poll replaces an earlier
 * page, so the accumulated rows are deduplicated by their stable key before
 * rendering. `hasMore` follows the raw accumulated page-item count instead:
 * duplicates may hide unique rows, but the button must disappear once every
 * offset row has been fetched.
 */
export function useLivePagedList<T>(
  data: Page<T> | undefined,
  isPlaceholderData: boolean,
  filterKey: string,
  itemKey: (item: T) => string,
): { items: T[]; total: number; hasMore: boolean } {
  const [state, setState] = useState<PagedListState<T>>({ key: '', pages: [] })

  // Merge during render rather than in an effect: the merged pages are visible
  // on the first render after a fetch settles, and the update converges once
  // the page reference is stored.
  if (data && !isPlaceholderData) {
    const base = state.key === filterKey ? state.pages : []
    const index = base.findIndex((page) => page.offset === data.offset)

    if (state.key !== filterKey || index < 0 || base[index] !== data) {
      const pages =
        index >= 0
          ? base.map((page, pageIndex) =>
              pageIndex === index ? data : page,
            )
          : [...base, data]

      pages.sort((left, right) => left.offset - right.offset)

      setState({ key: filterKey, pages })
    }
  }

  const accumulated =
    state.key === filterKey ? state.pages.flatMap((page) => page.items) : []
  const rawItems =
    accumulated.length > 0
      ? accumulated
      : data && !isPlaceholderData
        ? data.items
        : []

  const seen = new Set<string>()
  const items = rawItems.filter((item) => {
    const key = itemKey(item)

    if (seen.has(key)) {
      return false
    }

    seen.add(key)
    return true
  })

  const total = data?.total ?? 0

  return { items, total, hasMore: rawItems.length < total }
}

/**
 * Page offset scoped to a filter key. The offset reads as zero as soon as the
 * filter changes, before the next render's query runs, so a bbox or filter
 * change cannot issue a wasted request with the old page offset.
 */
export function usePagedOffset(filterKey: string) {
  const [state, setState] = useState({ key: filterKey, offset: 0 })

  // Reset during render rather than in an effect: the query in this render
  // already sees offset 0, and returning to an earlier filter later cannot
  // resurrect its old offset.
  if (state.key !== filterKey) {
    setState({ key: filterKey, offset: 0 })
  }

  const offset = state.key === filterKey ? state.offset : 0

  const setOffset = useCallback(
    (nextOffset: number) => {
      setState((previous) =>
        previous.key === filterKey && previous.offset === nextOffset
          ? previous
          : { key: filterKey, offset: nextOffset },
      )
    },
    [filterKey],
  )

  return [offset, setOffset] as const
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
