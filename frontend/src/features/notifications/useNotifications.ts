import {
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'
import { toast } from 'sonner'

import { apiFetch, type ApiError } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import type {
  MarkAllReadResponse,
  NotificationFilter,
  NotificationSummary,
  Page,
  UnreadCountResponse,
} from '@/types/api'

export const NOTIFICATIONS_QUERY_KEY = ['notifications'] as const
export const NOTIFICATIONS_PAGE_SIZE = 20

/** Page of notifications for one tab status, newest first. */
export function useNotifications(
  status: NotificationFilter = 'unread',
  page = 1,
) {
  return useQuery<Page<NotificationSummary>>({
    queryKey: ['notifications', status, page],
    queryFn: ({ signal }) =>
      apiFetch<Page<NotificationSummary>>('/api/v1/notifications', {
        query: {
          status,
          limit: NOTIFICATIONS_PAGE_SIZE,
          offset: Math.max(0, page - 1) * NOTIFICATIONS_PAGE_SIZE,
        },
        signal,
      }),
  })
}

/** Global unread count for the notification bell. */
export function useUnreadCount() {
  return useQuery<UnreadCountResponse>({
    queryKey: ['notifications', 'unread'],
    queryFn: ({ signal }) =>
      apiFetch<UnreadCountResponse>('/api/v1/notifications/unread-count', {
        signal,
      }),
  })
}

function useInvalidateNotifications() {
  const queryClient = useQueryClient()

  return () =>
    queryClient.invalidateQueries({ queryKey: NOTIFICATIONS_QUERY_KEY })
}

/** Mark one notification as read (idempotent). */
export function useMarkNotificationRead() {
  const invalidate = useInvalidateNotifications()

  return useMutation<NotificationSummary, ApiError, string>({
    mutationFn: (id) =>
      apiFetch<NotificationSummary>(
        `/api/v1/notifications/${encodeURIComponent(id)}/read`,
        { method: 'POST' },
      ),
    onSuccess: () => invalidate(),
    onError: (error) => {
      toast.error(
        apiErrorMessage(
          error,
          'Nie udało się oznaczyć powiadomienia jako przeczytane.',
        ),
      )
    },
  })
}

/** Mark every unread, non-dismissed notification as read. */
export function useMarkAllNotificationsRead() {
  const invalidate = useInvalidateNotifications()

  return useMutation<MarkAllReadResponse, ApiError, void>({
    mutationFn: () =>
      apiFetch<MarkAllReadResponse>('/api/v1/notifications/read-all', {
        method: 'POST',
      }),
    onSuccess: () => invalidate(),
    onError: (error) => {
      toast.error(
        apiErrorMessage(
          error,
          'Nie udało się oznaczyć wszystkich powiadomień jako przeczytane.',
        ),
      )
    },
  })
}

/** Dismiss one notification (sets read_at too; idempotent). */
export function useDismissNotification() {
  const invalidate = useInvalidateNotifications()

  return useMutation<NotificationSummary, ApiError, string>({
    mutationFn: (id) =>
      apiFetch<NotificationSummary>(
        `/api/v1/notifications/${encodeURIComponent(id)}/dismiss`,
        { method: 'POST' },
      ),
    onSuccess: () => invalidate(),
    onError: (error) => {
      toast.error(
        apiErrorMessage(error, 'Nie udało się ukryć powiadomienia.'),
      )
    },
  })
}
