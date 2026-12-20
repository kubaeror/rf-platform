import { useQuery } from '@tanstack/react-query'

import { useCoverage } from '@/features/analytics/useAnalytics'
import { useFavorites } from '@/features/favorites/useFavorites'
import { usePropagationSummary } from '@/features/propagation/usePropagation'
import { useWatchdogEvents } from '@/features/watchdogs/useWatchdogs'
import { apiFetch } from '@/lib/api'
import type { LiveSummary } from '@/types/api'

export const LIVE_SUMMARY_QUERY_KEY = ['live-summary'] as const
export const DASHBOARD_ALERTS_LIMIT = 5

/** Counts and freshness timestamps for the current live feeds. */
export function useLiveSummary() {
  return useQuery<LiveSummary>({
    queryKey: LIVE_SUMMARY_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<LiveSummary>('/api/v1/live/summary', { signal }),
  })
}

/** Everything the start page summarises from existing read-only APIs. */
export function useDashboardSummary() {
  const coverage = useCoverage()
  const propagation = usePropagationSummary()
  const liveSummary = useLiveSummary()
  const watchdogEvents = useWatchdogEvents(undefined, DASHBOARD_ALERTS_LIMIT)
  const favorites = useFavorites()

  return { coverage, propagation, liveSummary, watchdogEvents, favorites }
}
