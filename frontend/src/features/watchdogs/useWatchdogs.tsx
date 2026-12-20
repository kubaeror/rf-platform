import {
  keepPreviousData,
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'

import { apiFetch, ApiError } from '@/lib/api'
import type {
  AlertEventsResponse,
  WatchdogCreateInput,
  WatchdogsResponse,
  WatchdogFeedTokenCreated,
  WatchdogFeedTokenStatus,
  WatchdogSummary,
  WatchdogUpdateInput,
} from '@/types/api'

export {
  ALERT_EVENT_STATUS_LABELS,
  WATCHDOG_CHANNEL_LABELS,
  WATCHDOG_EVENT_LABELS,
  WATCHDOG_EVENT_TYPES,
  alertEventStatusLabel,
  watchdogChannelLabel,
  watchdogEventLabel,
} from '@/lib/watchdogLabels'

export const WATCHDOGS_QUERY_KEY = ['watchdogs'] as const
export const WATCHDOG_EVENTS_QUERY_KEY = ['watchdog-events'] as const
export const WATCHDOG_FEED_TOKEN_QUERY_KEY = [
  ...WATCHDOGS_QUERY_KEY,
  'feed-token',
] as const

export const DEFAULT_RADIUS_METERS = 50_000

/**
 * Every watchdog owned by the current user. Admins can opt into the API's
 * documented `?all=true` view, which lists watchdogs owned by every user.
 */
export function useWatchdogs(all = false) {
  return useQuery<WatchdogsResponse>({
    queryKey: [...WATCHDOGS_QUERY_KEY, { all }],
    queryFn: ({ signal }) =>
      apiFetch<WatchdogsResponse>('/api/v1/watchdogs', {
        query: all ? { all: true } : undefined,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/** Recent alert events across all of the user's watchdogs, or for one. */
export function useWatchdogEvents(id?: string, limit?: number) {
  return useQuery<AlertEventsResponse>({
    queryKey:
      limit === undefined
        ? [...WATCHDOG_EVENTS_QUERY_KEY, id]
        : [...WATCHDOG_EVENTS_QUERY_KEY, id, { limit }],
    queryFn: ({ signal }) =>
      apiFetch<AlertEventsResponse>(
        id
          ? `/api/v1/watchdogs/${id}/events`
          : '/api/v1/watchdogs/events',
        { query: limit === undefined ? undefined : { limit }, signal },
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

/** Metadata for the user's Atom feed token; the API never returns the token. */
export function useWatchdogFeedToken() {
  return useQuery<WatchdogFeedTokenStatus>({
    queryKey: WATCHDOG_FEED_TOKEN_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<WatchdogFeedTokenStatus>('/api/v1/watchdogs/feed-token', {
        signal,
      }),
  })
}

export function useCreateWatchdogFeedToken() {
  const queryClient = useQueryClient()

  return useMutation<WatchdogFeedTokenCreated, ApiError, void>({
    mutationFn: () =>
      apiFetch<WatchdogFeedTokenCreated>('/api/v1/watchdogs/feed-token', {
        method: 'POST',
      }),
    onSuccess: (created) => {
      // Cache only public metadata: the raw token in the response is never
      // stored in the query cache and cannot be recovered after a reload.
      queryClient.setQueryData<WatchdogFeedTokenStatus>(
        WATCHDOG_FEED_TOKEN_QUERY_KEY,
        {
          enabled: true,
          created_at: created.created_at,
          last_used_at: null,
        },
      )
    },
  })
}

export function useDeleteWatchdogFeedToken() {
  const queryClient = useQueryClient()

  return useMutation<void, ApiError, void>({
    mutationFn: () =>
      apiFetch<void>('/api/v1/watchdogs/feed-token', {
        method: 'DELETE',
      }),
    onSuccess: () => {
      queryClient.setQueryData<WatchdogFeedTokenStatus>(
        WATCHDOG_FEED_TOKEN_QUERY_KEY,
        {
          enabled: false,
          created_at: null,
          last_used_at: null,
        },
      )
    },
  })
}
