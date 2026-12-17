import { keepPreviousData, useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type { BtsEventsResponse, StationDiffResponse } from '@/types/api'

/** Rows requested per page on both `/changes` tabs. */
export const CHANGES_PAGE_SIZE = 50

export interface StationDiffParams {
  from: string
  to: string
  limit?: number
  offset?: number
}

export interface BtsEventsParams {
  eventType?: string
  siteKey?: string
  limit?: number
  offset?: number
}

function pageFromOffset(offset: number, limit: number): number {
  if (!Number.isFinite(offset) || !Number.isFinite(limit) || limit <= 0) {
    return 1
  }

  return Math.max(1, Math.floor(offset / limit) + 1)
}

/** Historical station diff between two snapshot dates. */
export function useStationDiff(
  params: StationDiffParams,
  options: { enabled?: boolean } = {},
) {
  const limit = params.limit ?? CHANGES_PAGE_SIZE
  const offset = params.offset ?? 0
  const page = pageFromOffset(offset, limit)

  return useQuery<StationDiffResponse>({
    queryKey: ['station-diff', params.from, params.to, page],
    queryFn: ({ signal }) =>
      apiFetch<StationDiffResponse>('/api/v1/stations/diff', {
        query: {
          from: params.from,
          to: params.to,
          limit,
          offset,
        },
        signal,
      }),
    placeholderData: keepPreviousData,
    enabled: options.enabled ?? true,
  })
}

/** Paginated BTS site-event feed, newest first. */
export function useBtsEvents(
  params: BtsEventsParams,
  options: { enabled?: boolean } = {},
) {
  const limit = params.limit ?? CHANGES_PAGE_SIZE
  const offset = params.offset ?? 0
  const page = pageFromOffset(offset, limit)

  return useQuery<BtsEventsResponse>({
    queryKey: [
      'bts-events',
      params.eventType ?? null,
      params.siteKey ?? null,
      page,
    ],
    queryFn: ({ signal }) =>
      apiFetch<BtsEventsResponse>('/api/v1/bts/events', {
        query: {
          event_type: params.eventType,
          site_key: params.siteKey,
          limit,
          offset,
        },
        signal,
      }),
    placeholderData: keepPreviousData,
    enabled: options.enabled ?? true,
  })
}
