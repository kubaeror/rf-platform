import { act, renderHook, waitFor } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { http, HttpResponse } from 'msw'
import type { ReactNode } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import type { UserPreferences } from '@/types/api'

import { usePreferences, useUpdatePreferences } from './usePreferences'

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

const DEFAULTS: UserPreferences = {
  toast_enabled: true,
  sound_enabled: false,
  default_map_query: null,
  frequency_unit: 'auto',
  distance_unit: 'km',
  updated_at: '2026-12-14T12:00:00Z',
}

beforeEach(() => {
  vi.clearAllMocks()
})

describe('usePreferences', () => {
  it('loads GET /api/v1/me/preferences under the [me, preferences] key', async () => {
    let calls = 0
    server.use(
      http.get('/api/v1/me/preferences', () => {
        calls += 1
        return HttpResponse.json(DEFAULTS)
      }),
    )
    const queryClient = makeQueryClient()

    const { result } = renderHook(() => usePreferences(), {
      wrapper: wrapperFor(queryClient),
    })

    await waitFor(() => {
      expect(result.current.data).toEqual(DEFAULTS)
    })
    expect(calls).toBe(1)
    expect(queryClient.getQueryData(['me', 'preferences'])).toEqual(DEFAULTS)
  })

  it('does not request preferences while disabled', async () => {
    let calls = 0
    server.use(
      http.get('/api/v1/me/preferences', () => {
        calls += 1
        return HttpResponse.json(DEFAULTS)
      }),
    )
    const queryClient = makeQueryClient()

    const { result } = renderHook(() => usePreferences(false), {
      wrapper: wrapperFor(queryClient),
    })

    await act(async () => {
      await Promise.resolve()
    })
    expect(calls).toBe(0)
    expect(result.current.data).toBeUndefined()
  })

  it('PATCHes a partial update and writes the response into the cache', async () => {
    const patches: unknown[] = []
    const updated: UserPreferences = {
      ...DEFAULTS,
      sound_enabled: true,
      updated_at: '2026-12-14T12:30:00Z',
    }
    let gets = 0
    server.use(
      http.get('/api/v1/me/preferences', () => {
        gets += 1
        return HttpResponse.json(DEFAULTS)
      }),
      http.patch('/api/v1/me/preferences', async ({ request }) => {
        patches.push(await request.json())
        return HttpResponse.json(updated)
      }),
    )
    const queryClient = makeQueryClient()

    const query = renderHook(() => usePreferences(), {
      wrapper: wrapperFor(queryClient),
    })
    await waitFor(() => {
      expect(query.result.current.data).toEqual(DEFAULTS)
    })
    expect(gets).toBe(1)

    const mutation = renderHook(() => useUpdatePreferences(), {
      wrapper: wrapperFor(queryClient),
    })
    await mutation.result.current.mutateAsync({ sound_enabled: true })

    expect(patches).toEqual([{ sound_enabled: true }])
    expect(queryClient.getQueryData(['me', 'preferences'])).toEqual(updated)
    expect(gets).toBe(1)
  })

  it('propagates validation failures and keeps the cached preferences', async () => {
    server.use(
      http.get('/api/v1/me/preferences', () => HttpResponse.json(DEFAULTS)),
      http.patch('/api/v1/me/preferences', () =>
        HttpResponse.json(
          {
            error: {
              code: 'invalid_frequency_unit',
              message: 'frequency_unit must be one of auto, mhz, ghz',
            },
          },
          { status: 422 },
        ),
      ),
    )
    const queryClient = makeQueryClient()
    const query = renderHook(() => usePreferences(), {
      wrapper: wrapperFor(queryClient),
    })
    await waitFor(() => {
      expect(query.result.current.data).toEqual(DEFAULTS)
    })

    const mutation = renderHook(() => useUpdatePreferences(), {
      wrapper: wrapperFor(queryClient),
    })
    await expect(
      mutation.result.current.mutateAsync({
        frequency_unit: 'hz' as never,
      }),
    ).rejects.toThrow()

    expect(queryClient.getQueryData(['me', 'preferences'])).toEqual(DEFAULTS)
  })

  it('ignores an older out-of-order PATCH response when newer data is cached', async () => {
    const firstUpdated: UserPreferences = {
      ...DEFAULTS,
      toast_enabled: false,
      updated_at: '2026-12-14T12:10:00Z',
    }
    const secondUpdated: UserPreferences = {
      ...DEFAULTS,
      toast_enabled: false,
      sound_enabled: true,
      updated_at: '2026-12-14T12:20:00Z',
    }
    let releaseFirst!: () => void
    const firstGate = new Promise<void>((resolve) => {
      releaseFirst = resolve
    })
    let releaseSecond!: () => void
    const secondGate = new Promise<void>((resolve) => {
      releaseSecond = resolve
    })
    server.use(
      http.get('/api/v1/me/preferences', () => HttpResponse.json(DEFAULTS)),
      http.patch('/api/v1/me/preferences', async ({ request }) => {
        const body = (await request.json()) as Record<string, unknown>
        if ('toast_enabled' in body) {
          await firstGate
          return HttpResponse.json(firstUpdated)
        }
        await secondGate
        return HttpResponse.json(secondUpdated)
      }),
    )
    const queryClient = makeQueryClient()
    const query = renderHook(() => usePreferences(), {
      wrapper: wrapperFor(queryClient),
    })
    await waitFor(() => {
      expect(query.result.current.data).toEqual(DEFAULTS)
    })

    const mutation = renderHook(() => useUpdatePreferences(), {
      wrapper: wrapperFor(queryClient),
    })
    let firstPromise!: Promise<UserPreferences>
    let secondPromise!: Promise<UserPreferences>
    act(() => {
      firstPromise = mutation.result.current.mutateAsync({
        toast_enabled: false,
      })
      secondPromise = mutation.result.current.mutateAsync({
        sound_enabled: true,
      })
    })
    await act(async () => {
      releaseSecond()
    })
    await expect(secondPromise).resolves.toEqual(secondUpdated)
    await waitFor(() => {
      expect(queryClient.getQueryData(['me', 'preferences'])).toEqual(
        secondUpdated,
      )
    })

    await act(async () => {
      releaseFirst()
    })
    await expect(firstPromise).resolves.toEqual(firstUpdated)
    expect(queryClient.getQueryData(['me', 'preferences'])).toEqual(
      secondUpdated,
    )
  })

  it('keeps the latest issued response when timestamps are equal or non-monotonic', async () => {
    const firstUpdated: UserPreferences = {
      ...DEFAULTS,
      toast_enabled: false,
      updated_at: '2026-12-14T12:00:00Z',
    }
    const secondUpdated: UserPreferences = {
      ...DEFAULTS,
      toast_enabled: false,
      sound_enabled: true,
      updated_at: '2026-12-14T12:00:00Z',
    }
    let releaseFirst!: () => void
    const firstGate = new Promise<void>((resolve) => {
      releaseFirst = resolve
    })
    let releaseSecond!: () => void
    const secondGate = new Promise<void>((resolve) => {
      releaseSecond = resolve
    })
    server.use(
      http.get('/api/v1/me/preferences', () => HttpResponse.json(DEFAULTS)),
      http.patch('/api/v1/me/preferences', async ({ request }) => {
        const body = (await request.json()) as Record<string, unknown>
        if ('toast_enabled' in body) {
          await firstGate
          return HttpResponse.json(firstUpdated)
        }
        await secondGate
        return HttpResponse.json(secondUpdated)
      }),
    )
    const queryClient = makeQueryClient()
    const query = renderHook(() => usePreferences(), {
      wrapper: wrapperFor(queryClient),
    })
    await waitFor(() => {
      expect(query.result.current.data).toEqual(DEFAULTS)
    })

    const mutation = renderHook(() => useUpdatePreferences(), {
      wrapper: wrapperFor(queryClient),
    })
    let firstPromise!: Promise<UserPreferences>
    let secondPromise!: Promise<UserPreferences>
    act(() => {
      firstPromise = mutation.result.current.mutateAsync({
        toast_enabled: false,
      })
      secondPromise = mutation.result.current.mutateAsync({
        sound_enabled: true,
      })
    })
    await act(async () => {
      releaseSecond()
    })
    await expect(secondPromise).resolves.toEqual(secondUpdated)
    await waitFor(() => {
      expect(queryClient.getQueryData(['me', 'preferences'])).toEqual(
        secondUpdated,
      )
    })

    await act(async () => {
      releaseFirst()
    })
    await expect(firstPromise).resolves.toEqual(firstUpdated)
    expect(queryClient.getQueryData(['me', 'preferences'])).toEqual(
      secondUpdated,
    )
  })

  it('ignores a later-resolving older PATCH even when its timestamp is newer', async () => {
    const firstUpdated: UserPreferences = {
      ...DEFAULTS,
      toast_enabled: false,
      updated_at: '2026-12-14T12:20:00Z',
    }
    const secondUpdated: UserPreferences = {
      ...DEFAULTS,
      toast_enabled: false,
      sound_enabled: true,
      updated_at: '2026-12-14T12:10:00Z',
    }
    let releaseFirst!: () => void
    const firstGate = new Promise<void>((resolve) => {
      releaseFirst = resolve
    })
    let releaseSecond!: () => void
    const secondGate = new Promise<void>((resolve) => {
      releaseSecond = resolve
    })
    server.use(
      http.get('/api/v1/me/preferences', () => HttpResponse.json(DEFAULTS)),
      http.patch('/api/v1/me/preferences', async ({ request }) => {
        const body = (await request.json()) as Record<string, unknown>
        if ('toast_enabled' in body) {
          await firstGate
          return HttpResponse.json(firstUpdated)
        }
        await secondGate
        return HttpResponse.json(secondUpdated)
      }),
    )
    const queryClient = makeQueryClient()
    const query = renderHook(() => usePreferences(), {
      wrapper: wrapperFor(queryClient),
    })
    await waitFor(() => {
      expect(query.result.current.data).toEqual(DEFAULTS)
    })

    const mutation = renderHook(() => useUpdatePreferences(), {
      wrapper: wrapperFor(queryClient),
    })
    let firstPromise!: Promise<UserPreferences>
    let secondPromise!: Promise<UserPreferences>
    act(() => {
      firstPromise = mutation.result.current.mutateAsync({
        toast_enabled: false,
      })
      secondPromise = mutation.result.current.mutateAsync({
        sound_enabled: true,
      })
    })
    await act(async () => {
      releaseSecond()
    })
    await expect(secondPromise).resolves.toEqual(secondUpdated)
    await waitFor(() => {
      expect(queryClient.getQueryData(['me', 'preferences'])).toEqual(
        secondUpdated,
      )
    })

    await act(async () => {
      releaseFirst()
    })
    await expect(firstPromise).resolves.toEqual(firstUpdated)
    expect(queryClient.getQueryData(['me', 'preferences'])).toEqual(
      secondUpdated,
    )
  })

  it('still applies an earlier success when the newer overlapping PATCH fails', async () => {
    const firstUpdated: UserPreferences = {
      ...DEFAULTS,
      toast_enabled: false,
      updated_at: '2026-12-14T12:10:00Z',
    }
    let releaseFirst!: () => void
    const firstGate = new Promise<void>((resolve) => {
      releaseFirst = resolve
    })
    server.use(
      http.get('/api/v1/me/preferences', () => HttpResponse.json(DEFAULTS)),
      http.patch('/api/v1/me/preferences', async ({ request }) => {
        const body = (await request.json()) as Record<string, unknown>
        if ('toast_enabled' in body) {
          await firstGate
          return HttpResponse.json(firstUpdated)
        }
        return HttpResponse.json(
          {
            error: {
              code: 'invalid_sound_enabled',
              message: 'sound_enabled must be boolean',
            },
          },
          { status: 422 },
        )
      }),
    )
    const queryClient = makeQueryClient()
    const query = renderHook(() => usePreferences(), {
      wrapper: wrapperFor(queryClient),
    })
    await waitFor(() => {
      expect(query.result.current.data).toEqual(DEFAULTS)
    })

    const mutation = renderHook(() => useUpdatePreferences(), {
      wrapper: wrapperFor(queryClient),
    })
    let firstPromise!: Promise<UserPreferences>
    let secondPromise!: Promise<UserPreferences>
    act(() => {
      firstPromise = mutation.result.current.mutateAsync({
        toast_enabled: false,
      })
      secondPromise = mutation.result.current.mutateAsync({
        sound_enabled: true,
      })
    })
    await expect(secondPromise).rejects.toThrow()
    expect(queryClient.getQueryData(['me', 'preferences'])).toEqual(DEFAULTS)

    await act(async () => {
      releaseFirst()
    })
    await expect(firstPromise).resolves.toEqual(firstUpdated)
    expect(queryClient.getQueryData(['me', 'preferences'])).toEqual(
      firstUpdated,
    )
  })
})
