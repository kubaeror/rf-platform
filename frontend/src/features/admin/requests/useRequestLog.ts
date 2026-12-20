import { keepPreviousData, useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type { RequestLogResponse } from '@/types/api'

export interface RequestLogParams {
  username?: string
  method?: string
  route?: string
  status?: number
  /** Inclusive RFC3339 lower bound. */
  from?: string
  /** Inclusive RFC3339 upper bound. */
  to?: string
  limit?: number
  offset?: number
}

/**
 * Read the admin API request log newest-first. Previous rows stay visible
 * while a filter or page change loads so the table does not flash a loading
 * skeleton between pages.
 */
export function useRequestLog(params: RequestLogParams) {
  return useQuery<RequestLogResponse>({
    queryKey: ['admin', 'request-log', params],
    queryFn: ({ signal }) =>
      apiFetch<RequestLogResponse>('/api/v1/admin/request-log', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}
