import { keepPreviousData, useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type { BtsListParams, BtsListResponse, BtsSiteDetail } from '@/types/api'

/** Paginated canonical BTS sites inside the required bbox. */
export function useBtsList(
  params: BtsListParams,
  options: { enabled?: boolean } = {},
) {
  return useQuery<BtsListResponse>({
    queryKey: ['bts', params],
    queryFn: ({ signal }) =>
      apiFetch<BtsListResponse>('/api/v1/bts', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
    enabled: options.enabled ?? true,
  })
}

/** One canonical BTS site with its visible UKE and OpenCelliD provenance. */
export function useBtsDetail(
  siteKey: string | null,
  options: { enabled?: boolean } = {},
) {
  return useQuery<BtsSiteDetail>({
    queryKey: ['bts-detail', siteKey],
    queryFn: ({ signal }) =>
      apiFetch<BtsSiteDetail>(
        `/api/v1/bts/${encodeURIComponent(siteKey as string)}`,
        { signal },
      ),
    placeholderData: keepPreviousData,
    enabled: (options.enabled ?? true) && siteKey !== null,
  })
}
