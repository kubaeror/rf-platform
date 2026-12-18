import { useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type { SloResponse } from '@/types/api'

/** The SLO snapshot refreshes on this cadence. */
export const SLO_REFETCH_INTERVAL_MS = 60_000

export const SLO_QUERY_KEY = ['admin', 'slo'] as const

/** Fetch the read-only aggregated SLO/data-health snapshot. */
export function useSlo() {
  return useQuery<SloResponse>({
    queryKey: SLO_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<SloResponse>('/api/v1/admin/slo', { signal }),
    refetchInterval: SLO_REFETCH_INTERVAL_MS,
    staleTime: 0,
  })
}
