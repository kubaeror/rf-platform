import { keepPreviousData, useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type {
  BtsAnalyticsResponse,
  CoverageResponse,
  CoverageTrendsResponse,
  RegionChoroplethResponse,
} from '@/types/api'

import {
  BTS_ANALYTICS_QUERY_KEY,
  COVERAGE_QUERY_KEY,
  COVERAGE_REGIONS_QUERY_KEY,
  COVERAGE_TRENDS_QUERY_KEY,
} from './analytics'
import {
  normalizeCoverageFilters,
  type CoverageFilters,
} from './analyticsSearch'

export interface CoverageQueryOptions {
  enabled?: boolean
}

function withoutRegionLevel(filters: CoverageFilters): CoverageFilters {
  const normalized = normalizeCoverageFilters(filters)
  const queryFilters: CoverageFilters = { ...normalized }
  delete queryFilters.regionLevel
  return queryFilters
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
  const normalized = withoutRegionLevel(filters)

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
    placeholderData: keepPreviousData,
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

/**
 * Voivodeship (level 1) or county (level 2) choropleth features over the same
 * filtered coverage set as `useCoverage`; the level and normalized filter
 * object are part of the query key. Level 1 keeps the legacy request shape
 * without a `level` parameter.
 */
export function useCoverageRegions(
  filters: CoverageFilters = {},
  level: 1 | 2 = 1,
) {
  const normalized = withoutRegionLevel(filters)

  return useQuery({
    queryKey: [...COVERAGE_REGIONS_QUERY_KEY, level, normalized],
    queryFn: ({ signal }) =>
      apiFetch<RegionChoroplethResponse>(
        '/api/v1/analytics/coverage/regions',
        {
          query: {
            band: normalized.band,
            region: normalized.region,
            operator: normalized.operator,
            source: normalized.source,
            ...(level === 2 ? { level } : {}),
          },
          signal,
        },
      ),
    placeholderData: keepPreviousData,
  })
}

/** Derived BTS analytics snapshot (gated by the BTS_MATCH source). */
export function useBtsAnalytics() {
  return useQuery({
    queryKey: [...BTS_ANALYTICS_QUERY_KEY],
    queryFn: ({ signal }) =>
      apiFetch<BtsAnalyticsResponse>('/api/v1/analytics/bts', {
        signal,
      }),
  })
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
