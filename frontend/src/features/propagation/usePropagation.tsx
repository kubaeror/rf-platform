import { useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type {
  PropagationDrapGridResponse,
  PropagationSeriesResponse,
  PropagationSummary,
} from '@/types/api'

import { DRAP_POLAND_BBOX, DRAP_GRID_STEP, buildDrapGridUrl } from './drapLayer'

/** NOAA's fast products refresh every 5 minutes; the page follows that. */
export const PROPAGATION_REFRESH_MS = 300_000

/** Current dashboard cards. One failed product never blanks the page. */
export function usePropagationSummary() {
  return useQuery<PropagationSummary>({
    queryKey: ['propagation-summary'],
    queryFn: ({ signal }) =>
      apiFetch<PropagationSummary>('/api/v1/propagation/summary', { signal }),
    refetchInterval: PROPAGATION_REFRESH_MS,
  })
}

/** One scalar product's time series, oldest first. */
export function usePropagationSeries(
  product: string,
  hours: number,
  component?: string | null,
) {
  return useQuery<PropagationSeriesResponse>({
    queryKey: [
      'propagation-series',
      product,
      component ?? null,
      hours,
    ],
    queryFn: ({ signal }) =>
      apiFetch<PropagationSeriesResponse>(
        '/api/v1/propagation/observations',
        {
          query: { product, component, hours },
          signal,
        },
      ),
    refetchInterval: PROPAGATION_REFRESH_MS,
  })
}

/**
 * Clipped D-RAP HAF cells for the Poland map overlay. The layer is off by
 * default, so the query is disabled until the toggle (or the dashboard link)
 * turns it on.
 */
export function useDrapGrid(enabled: boolean) {
  return useQuery<PropagationDrapGridResponse>({
    queryKey: ['propagation-drap-grid', DRAP_POLAND_BBOX, DRAP_GRID_STEP],
    queryFn: ({ signal }) =>
      apiFetch<PropagationDrapGridResponse>(
        buildDrapGridUrl(DRAP_POLAND_BBOX, DRAP_GRID_STEP),
        { signal },
      ),
    enabled,
    refetchInterval: enabled ? PROPAGATION_REFRESH_MS : false,
  })
}
