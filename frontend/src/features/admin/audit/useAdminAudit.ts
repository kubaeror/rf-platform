import { keepPreviousData, useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type { AdminAuditResponse } from '@/types/api'

export interface AdminAuditParams {
  action?: string
  actor?: string
  /** Inclusive RFC3339 lower bound. */
  from?: string
  /** Inclusive RFC3339 upper bound. */
  to?: string
  limit?: number
  offset?: number
}

/**
 * Read the append-only admin audit log newest-first. Previous rows stay
 * visible while a filter or page change loads so the table does not flash a
 * loading skeleton between pages.
 */
export function useAdminAudit(params: AdminAuditParams) {
  return useQuery<AdminAuditResponse>({
    queryKey: ['admin', 'audit', params],
    queryFn: ({ signal }) =>
      apiFetch<AdminAuditResponse>('/api/v1/admin/audit', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}
