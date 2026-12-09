import { useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type { CoverageResponse } from '@/types/api'

import { COVERAGE_QUERY_KEY } from './analytics'

/** Current-state UKE coverage aggregates for the authenticated analytics page. */
export function useCoverage() {
  return useQuery({
    queryKey: COVERAGE_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<CoverageResponse>('/api/v1/analytics/coverage', { signal }),
  })
}
