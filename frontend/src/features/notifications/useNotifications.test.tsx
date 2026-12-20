import { renderHook, waitFor } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { http, HttpResponse } from 'msw'
import type { ReactNode } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import type { NotificationSummary } from '@/types/api'

import {
  useDismissNotification,
  useMarkAllNotificationsRead,
  useMarkNotificationRead,
  useNotifications,
  useUnreadCount,
} from './useNotifications'

const toastMock = vi.hoisted(() => ({
  error: vi.fn(),
  info: vi.fn(),
  success: vi.fn(),
}))

vi.mock('sonner', () => ({ toast: toastMock }))

function makeQueryClient() {
  return new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
}

function wrapperFor(queryClient: QueryClient) {
  return function Wrapper({ children }: { children: ReactNode }) {
    return (
      <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
    )
  }
}

function makeNotification(
  overrides: Partial<NotificationSummary> = {},
): NotificationSummary {
  return {
    id: 'notification-1',
    watchdog_id: 'watchdog-1',
    watchdog_name: 'Watchdog Warszawa',
    event_type: 'STATION_NEW',
    entity_type: 'STATION',
    entity_id: 'station-1',
    title: 'Nowa stacja: Warszawa RRL',
    body: 'Treść powiadomienia',
    status: 'UNREAD',
    read_at: null,
    dismissed_at: null,
    created_at: '2026-12-14T11:45:00Z',
    ...overrides,
  }
}

beforeEach(() => {
  vi.clearAllMocks()
})

describe('useNotifications queries', () => {
  it('requests the filtered page and keys it by status and page', async () => {
    const requests: URL[] = []
    server.use(
      http.get('/api/v1/notifications', ({ request }) => {
        requests.push(new URL(request.url))
        return HttpResponse.json({
          items: [makeNotification()],
          total: 21,
          limit: 20,
          offset: 20,
        })
      }),
    )
    const queryClient = makeQueryClient()

    const { result } = renderHook(() => useNotifications('all', 2), {
      wrapper: wrapperFor(queryClient),
    })

    await waitFor(() => {
      expect(result.current.isSuccess).toBe(true)
    })
    expect(result.current.data?.items).toHaveLength(1)
    expect(requests).toHaveLength(1)
    expect(requests[0].pathname).toBe('/api/v1/notifications')
    expect(requests[0].searchParams.get('status')).toBe('all')
    expect(requests[0].searchParams.get('limit')).toBe('20')
    expect(requests[0].searchParams.get('offset')).toBe('20')

    const query = queryClient
      .getQueryCache()
      .find({ queryKey: ['notifications', 'all', 2] })
    expect(query).toBeDefined()
  })

  it('uses the unread key and endpoint for the bell count', async () => {
    let calls = 0
    server.use(
      http.get('/api/v1/notifications/unread-count', () => {
        calls += 1
        return HttpResponse.json({ unread: 7 })
      }),
    )
    const queryClient = makeQueryClient()

    const { result } = renderHook(() => useUnreadCount(), {
      wrapper: wrapperFor(queryClient),
    })

    await waitFor(() => {
      expect(result.current.data).toEqual({ unread: 7 })
    })
    expect(calls).toBe(1)
    expect(
      queryClient
        .getQueryCache()
        .find({ queryKey: ['notifications', 'unread'] }),
    ).toBeDefined()
  })
})

describe('useNotifications mutations', () => {
  it('posts read/dismiss/read-all and invalidates the notifications prefix', async () => {
    const calls: Array<{ path: string; method: string }> = []
    server.use(
      http.post('/api/v1/notifications/:id/read', ({ params, request }) => {
        calls.push({ path: new URL(request.url).pathname, method: request.method })
        return HttpResponse.json(
          makeNotification({
            id: String(params.id),
            status: 'READ',
            read_at: '2026-12-14T12:00:00Z',
          }),
        )
      }),
      http.post('/api/v1/notifications/:id/dismiss', ({ params, request }) => {
        calls.push({ path: new URL(request.url).pathname, method: request.method })
        return HttpResponse.json(
          makeNotification({
            id: String(params.id),
            status: 'DISMISSED',
            read_at: '2026-12-14T12:00:00Z',
            dismissed_at: '2026-12-14T12:00:00Z',
          }),
        )
      }),
      http.post('/api/v1/notifications/read-all', ({ request }) => {
        calls.push({ path: new URL(request.url).pathname, method: request.method })
        return HttpResponse.json({ updated: 4 })
      }),
    )
    const queryClient = makeQueryClient()
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')

    const read = renderHook(() => useMarkNotificationRead(), {
      wrapper: wrapperFor(queryClient),
    })
    await read.result.current.mutateAsync('notification-1')
    expect(invalidateSpy).toHaveBeenLastCalledWith({
      queryKey: ['notifications'],
    })

    const dismiss = renderHook(() => useDismissNotification(), {
      wrapper: wrapperFor(queryClient),
    })
    await dismiss.result.current.mutateAsync('notification-2')
    expect(invalidateSpy).toHaveBeenLastCalledWith({
      queryKey: ['notifications'],
    })

    const readAll = renderHook(() => useMarkAllNotificationsRead(), {
      wrapper: wrapperFor(queryClient),
    })
    await readAll.result.current.mutateAsync()
    expect(invalidateSpy).toHaveBeenLastCalledWith({
      queryKey: ['notifications'],
    })

    expect(calls).toEqual([
      { path: '/api/v1/notifications/notification-1/read', method: 'POST' },
      { path: '/api/v1/notifications/notification-2/dismiss', method: 'POST' },
      { path: '/api/v1/notifications/read-all', method: 'POST' },
    ])
    expect(invalidateSpy).toHaveBeenCalledTimes(3)
  })

  it('maps mutation failures to a Polish toast without leaking raw text and skips invalidation', async () => {
    server.use(
      http.post('/api/v1/notifications/:id/read', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'RAW_BACKEND_FAILURE' } },
          { status: 500 },
        ),
      ),
    )
    const queryClient = makeQueryClient()
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')
    const read = renderHook(() => useMarkNotificationRead(), {
      wrapper: wrapperFor(queryClient),
    })

    await expect(
      read.result.current.mutateAsync('notification-1'),
    ).rejects.toThrow()

    await waitFor(() => {
      expect(toastMock.error).toHaveBeenCalledWith(
        'Wystąpił błąd serwera. Spróbuj ponownie później.',
      )
    })
    expect(
      toastMock.error.mock.calls.some(([message]) =>
        String(message).includes('RAW_BACKEND_FAILURE'),
      ),
    ).toBe(false)
    expect(invalidateSpy).not.toHaveBeenCalled()
  })
})
