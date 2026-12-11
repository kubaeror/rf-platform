import { useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type { BtsOverviewResponse } from '@/types/api'

export const BTS_OVERVIEW_QUERY_KEY = ['admin-bts-overview'] as const

const OVERVIEW_URI = '/api/v1/admin/bts/overview'

/** The read-only D19 overview snapshot shared by the admin BTS pages. */
export function useBtsOverview() {
  return useQuery<BtsOverviewResponse>({
    queryKey: BTS_OVERVIEW_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<BtsOverviewResponse>(OVERVIEW_URI, { signal }),
  })
}

/**
 * `true` when the BTS layer is not gated-visible: the source is disabled or
 * its licence is not approved. The ambiguous API intentionally returns `[]`
 * in that state, so the queue must not read it as “matched everything”.
 */
export function isBtsSourceGated(
  source: BtsOverviewResponse['source'],
): boolean {
  return !source.enabled || source.license_status !== 'approved'
}

/**
 * `true` when the physical OpenCelliD source is not gated-visible. The
 * ambiguous queue requires both sources, so disabling or unapproving only
 * OpenCelliD still empties the API response.
 */
export function isOpenCellIdSourceGated(
  source: BtsOverviewResponse['opencellid_source'],
): boolean {
  return !source.enabled || source.license_status !== 'approved'
}

/**
 * `true` when the matcher is enabled but has not completed a run yet, so an
 * empty queue only means the derived layer is still empty.
 */
export function isBtsMatcherNotRun(
  worker: BtsOverviewResponse['worker'],
): boolean {
  return !worker.enabled || !worker.has_run
}
