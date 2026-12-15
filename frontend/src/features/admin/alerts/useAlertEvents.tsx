import { useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import { labelOf } from '@/lib/labels'
import type { AlertEventsResponse } from '@/types/api'

export interface AlertEventsParams {
  status?: string
  limit?: number
  offset?: number
}

/** The admin alert outbox always refreshes on this cadence. */
export const ALERT_EVENTS_REFETCH_INTERVAL_MS = 15_000

/** Map an `alert_events.status` value to its Polish label. */
export function alertEventStatusLabel(status: string): string {
  return labelOf('alertEventStatus', status)
}

/** Map an `alert_events.event_type` value to its Polish label. */
export function alertEventTypeLabel(eventType: string): string {
  return labelOf('watchdogEvent', eventType)
}

/**
 * List the whole alert outbox for the admin delivery table.
 *
 * The query key includes every parameter, and the list polls every 15 seconds
 * because pending and failed deliveries can change without user action.
 */
export function useAlertEvents(params: AlertEventsParams) {
  return useQuery<AlertEventsResponse>({
    queryKey: ['admin-alert-events', params],
    queryFn: ({ signal }) =>
      apiFetch<AlertEventsResponse>('/api/v1/admin/alert-events', {
        query: params,
        signal,
      }),
    refetchInterval: ALERT_EVENTS_REFETCH_INTERVAL_MS,
  })
}
