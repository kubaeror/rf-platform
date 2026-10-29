import { useQuery } from '@tanstack/react-query'

import { ApiError, apiFetch } from '@/lib/api'
import type { LosParams, LosResponse } from '@/types/api'

/**
 * Station-to-point line of sight; disabled until the form is valid.
 *
 * Client errors (4xx) are final — retrying a missing location or an unknown
 * channel only repeats the same failure. Transient errors get one retry.
 */
export function useLos(params: LosParams | null) {
  return useQuery({
    queryKey: ['los', params],
    queryFn: ({ signal }) =>
      apiFetch<LosResponse>('/api/v1/los', {
        query: params ?? undefined,
        signal,
      }),
    enabled: params !== null,
    retry: (failureCount, error) => {
      if (
        error instanceof ApiError &&
        error.status >= 400 &&
        error.status < 500
      ) {
        return false
      }

      return failureCount < 1
    },
  })
}
