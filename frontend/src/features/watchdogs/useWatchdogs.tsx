import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { apiFetch, ApiError } from '@/lib/api'
import type {
  AlertEventsResponse,
  WatchdogCreateInput,
  WatchdogsResponse,
  WatchdogSummary,
  WatchdogUpdateInput,
} from '@/types/api'

export const WATCHDOGS_QUERY_KEY = ['watchdogs'] as const
export const WATCHDOG_EVENTS_QUERY_KEY = ['watchdog-events'] as const

export const DEFAULT_RADIUS_METERS = 50_000

export const WATCHDOG_EVENT_TYPES = [
  'STATION_NEW',
  'STATION_CHANGED',
  'STATION_EXPIRED',
  'CHANNEL_NEW',
  'CHANNEL_CHANGED',
  'CHANNEL_EXPIRED',
  'REPEATER_NEW',
  'REPEATER_CHANGED',
  'REPEATER_STATUS',
] as const

export const WATCHDOG_EVENT_LABELS: Record<string, string> = {
  STATION_NEW: 'Nowa stacja',
  STATION_CHANGED: 'Zmiana stacji',
  STATION_EXPIRED: 'Wygaśnięcie stacji',
  CHANNEL_NEW: 'Nowy kanał',
  CHANNEL_CHANGED: 'Zmiana kanału',
  CHANNEL_EXPIRED: 'Wygaśnięcie kanału',
  REPEATER_NEW: 'Nowy przemiennik',
  REPEATER_CHANGED: 'Zmiana przemiennika',
  REPEATER_STATUS: 'Zmiana statusu przemiennika',
  TEST: 'Test',
}

export const WATCHDOG_CHANNEL_LABELS: Record<string, string> = {
  DISCORD_WEBHOOK: 'Discord',
  TELEGRAM: 'Telegram',
}

export const ALERT_EVENT_STATUS_LABELS: Record<string, string> = {
  PENDING: 'Oczekuje',
  SENT: 'Wysłany',
  FAILED: 'Błąd',
  SKIPPED: 'Pominięty',
}

export function watchdogEventLabel(eventType: string): string {
  return WATCHDOG_EVENT_LABELS[eventType] ?? eventType
}

export function watchdogChannelLabel(channelType: string): string {
  return WATCHDOG_CHANNEL_LABELS[channelType] ?? channelType
}

export function alertEventStatusLabel(status: string): string {
  return ALERT_EVENT_STATUS_LABELS[status] ?? status
}

/** Keep the API's Polish error message when it is available. */
export function watchdogErrorMessage(error: unknown, fallback: string): string {
  return error instanceof ApiError ? error.message : fallback
}

/** Every watchdog owned by the current user. */
export function useWatchdogs() {
  return useQuery<WatchdogsResponse>({
    queryKey: WATCHDOGS_QUERY_KEY,
    queryFn: () => apiFetch<WatchdogsResponse>('/api/v1/watchdogs'),
  })
}

/** Recent alert events across all of the user's watchdogs, or for one. */
export function useWatchdogEvents(id?: string) {
  return useQuery<AlertEventsResponse>({
    queryKey: ['watchdog-events', id],
    queryFn: () =>
      apiFetch<AlertEventsResponse>(
        id
          ? `/api/v1/watchdogs/${id}/events`
          : '/api/v1/watchdogs/events',
      ),
  })
}

function useInvalidateWatchdogData() {
  const queryClient = useQueryClient()

  return () => {
    void queryClient.invalidateQueries({ queryKey: WATCHDOGS_QUERY_KEY })
    void queryClient.invalidateQueries({ queryKey: WATCHDOG_EVENTS_QUERY_KEY })
  }
}

export function useCreateWatchdog() {
  const invalidate = useInvalidateWatchdogData()

  return useMutation<WatchdogSummary, ApiError, WatchdogCreateInput>({
    mutationFn: (input) =>
      apiFetch<WatchdogSummary>('/api/v1/watchdogs', {
        method: 'POST',
        body: input,
      }),
    onSuccess: invalidate,
  })
}

export function useUpdateWatchdog() {
  const invalidate = useInvalidateWatchdogData()

  return useMutation<
    WatchdogSummary,
    ApiError,
    { id: string; input: WatchdogUpdateInput }
  >({
    mutationFn: ({ id, input }) =>
      apiFetch<WatchdogSummary>(`/api/v1/watchdogs/${id}`, {
        method: 'PATCH',
        body: input,
      }),
    onSuccess: invalidate,
  })
}

export function useDeleteWatchdog() {
  const invalidate = useInvalidateWatchdogData()

  return useMutation<void, ApiError, string>({
    mutationFn: (id) =>
      apiFetch<void>(`/api/v1/watchdogs/${id}`, {
        method: 'DELETE',
      }),
    onSuccess: invalidate,
  })
}

export function useTestWatchdog() {
  const invalidate = useInvalidateWatchdogData()

  return useMutation<{ queued: boolean }, ApiError, string>({
    mutationFn: (id) =>
      apiFetch<{ queued: boolean }>(`/api/v1/watchdogs/${id}/test`, {
        method: 'POST',
      }),
    onSuccess: invalidate,
  })
}
