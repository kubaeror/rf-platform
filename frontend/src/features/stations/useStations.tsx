import { keepPreviousData, useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type {
  HistoryItem,
  Page,
  StationDetail,
  StationListParams,
  StationSummary,
} from '@/types/api'

export interface HistoryPageParams {
  limit: number
  offset: number
}

/** Paginated station list; keeps the previous page visible while loading. */
export function useStationList(
  params: StationListParams,
  options: { enabled?: boolean } = {},
) {
  return useQuery({
    queryKey: ['stations', params],
    queryFn: ({ signal }) =>
      apiFetch<Page<StationSummary>>('/api/v1/stations', {
        query: params,
        signal,
      }),
    enabled: options.enabled ?? true,
    placeholderData: keepPreviousData,
  })
}

/** One station at the selected snapshot; disabled until an id is selected. */
export function useStationDetail(id: string | null, asOf: string | null) {
  return useQuery({
    queryKey: ['station', id, asOf],
    queryFn: ({ signal }) =>
      apiFetch<StationDetail>(`/api/v1/stations/${id}`, {
        query: { as_of: asOf },
        signal,
      }),
    enabled: Boolean(id),
  })
}

/** A station's change log; the query key follows the requested page. */
export function useStationHistory(
  id: string | null,
  page: HistoryPageParams,
) {
  return useQuery({
    queryKey: ['station-history', id, page.limit, page.offset],
    queryFn: ({ signal }) =>
      apiFetch<Page<HistoryItem>>(`/api/v1/stations/${id}/history`, {
        query: page,
        signal,
      }),
    enabled: Boolean(id),
  })
}
