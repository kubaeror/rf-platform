import { useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type { CoverageResponse, CoverageTrendsResponse } from '@/types/api'

import {
  COVERAGE_QUERY_KEY,
  COVERAGE_TRENDS_QUERY_KEY,
} from './analytics'
import {
  normalizeCoverageFilters,
  type CoverageFilters,
} from './analyticsSearch'

export interface CoverageQueryOptions {
  enabled?: boolean
}

/**
 * Current-state UKE coverage aggregates for the authenticated analytics page.
 * The filter object is part of the query key; `{}` is the unfiltered snapshot
 * and is shared with `useCoverageOptions` so the dashboard/options query is
 * not fetched twice.
 */
export function useCoverage(
  filters: CoverageFilters = {},
  options: CoverageQueryOptions = {},
) {
  const normalized = normalizeCoverageFilters(filters)

  return useQuery({
    queryKey: [...COVERAGE_QUERY_KEY, normalized],
    queryFn: ({ signal }) =>
      apiFetch<CoverageResponse>('/api/v1/analytics/coverage', {
        query: {
          band: normalized.band,
          region: normalized.region,
          operator: normalized.operator,
          source: normalized.source,
        },
        signal,
      }),
    enabled: options.enabled ?? true,
  })
}

/**
 * Unfiltered base query used to populate operator/source select options while
 * a filtered coverage snapshot is displayed. It shares the
 * `['analytics','coverage',{}]` cache entry with the unfiltered page query, so
 * it adds at most one fetch when filters are active.
 */
export function useCoverageOptions(options: CoverageQueryOptions = {}) {
  return useCoverage({}, options)
}

/** Historical monthly coverage counters for the trend chart. */
export function useCoverageTrends(months: number) {
  return useQuery({
    queryKey: [...COVERAGE_TRENDS_QUERY_KEY, months],
    queryFn: ({ signal }) =>
      apiFetch<CoverageTrendsResponse>('/api/v1/analytics/coverage/trends', {
        query: { months },
        signal,
      }),
  })
}
