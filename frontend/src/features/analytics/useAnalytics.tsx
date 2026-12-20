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

function withoutRegionLevel(filters: CoverageFilters): CoverageFilters {
  const normalized = normalizeCoverageFilters(filters)
  const queryFilters: CoverageFilters = { ...normalized }
  delete queryFilters.regionLevel
  return queryFilters
}

/** Shared filter-to-API query mapping for snapshots and region features. */
function coverageQueryParams(
  filters: CoverageFilters,
  level?: 1 | 2,
): {
  band?: string
  region?: string
  operator?: string
  source?: string
  level?: 2
} {
  return {
    band: filters.band,
    region: filters.region,
    operator: filters.operator,
    source: filters.source,
    ...(level === 2 ? { level } : {}),
  }
}

/**
 * Current-state UKE coverage aggregates for the authenticated analytics page.
 * The filter object is part of the query key; `{}` is the unfiltered snapshot
 * and is shared with `useCoverageOptions` so the dashboard/options query is
 * not fetched twice.
 */
export function useCoverage(filters: CoverageFilters = {}) {
  const normalized = withoutRegionLevel(filters)

  return useQuery({
    queryKey: [...COVERAGE_QUERY_KEY, normalized],
    queryFn: ({ signal }) =>
      apiFetch<CoverageResponse>('/api/v1/analytics/coverage', {
        query: coverageQueryParams(normalized),
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/**
 * Unfiltered base query used to populate operator/source select options while
 * a filtered coverage snapshot is displayed. It shares the
 * `['analytics','coverage',{}]` cache entry with the unfiltered page query, so
 * it adds at most one fetch when filters are active.
 */
export function useCoverageOptions() {
  return useCoverage({})
}

/**
 * Voivodeship (level 1) or county (level 2) choropleth features over the same
 * filtered coverage set as `useCoverage`; the level and normalized filter
 * object are part of the query key. Level 1 keeps the legacy request shape
 * without a `level` parameter. Cached features are only kept as placeholder
 * data for the same level so previous-level boundaries never render under the
 * newly selected level while its request is pending.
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
          query: coverageQueryParams(normalized, level),
          signal,
        },
      ),
    placeholderData: (previousData) =>
      previousData?.level === level ? previousData : undefined,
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
