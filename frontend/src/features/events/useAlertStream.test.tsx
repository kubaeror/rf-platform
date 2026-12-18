import type { ReactNode } from 'react'
import { act, renderHook, waitFor } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { http, HttpResponse } from 'msw'

import {
  AuthContext,
  AuthProvider,
  type AuthContextValue,
} from '@/features/auth/AuthProvider'
import { useAuth } from '@/features/auth/useAuth'
import { FakeEventSource } from '@/test/fakeEventSource'
import { server } from '@/test/msw'
import type { AlertStreamEvent, AuthUser } from '@/types/api'

import { useAlertStream } from './useAlertStream'

const toastMock = vi.hoisted(() => ({
  info: vi.fn(),
  success: vi.fn(),
  error: vi.fn(),
}))

vi.mock('sonner', () => ({ toast: toastMock }))

const USER: AuthUser = { id: 'user-1', username: 'anna', role: 'user' }
const OTHER_USER: AuthUser = {
  id: 'user-2',
  username: 'bartek',
  role: 'user',
}

const STATION_ID = '11111111-2222-3333-4444-555555555555'

function makeAlert(
  overrides: Partial<AlertStreamEvent> = {},
): AlertStreamEvent {
  return {
    id: 'alert-1',
    watchdog_id: 'watchdog-1',
    event_type: 'STATION_NEW',
    entity_type: 'STATION',
    entity_id: STATION_ID,
    status: 'PENDING',
    title: 'Nowa stacja: SP1ABC',
    created_at: '2026-12-18T01:02:03Z',
    ...overrides,
  }
}

interface AuthState {
  user: AuthUser | null
}

function makeAuthValue(user: AuthUser | null): AuthContextValue {
  return {
    user,
    isLoading: false,
    isError: false,
    isFetching: false,
    refetch: async () => {},
    login: async () => {},
    logout: async () => {},
    sessionEnded: false,
  }
}

function makeWrapper(queryClient: QueryClient, authState: AuthState) {
  return function Wrapper({ children }: { children: ReactNode }) {
    return (
      <QueryClientProvider client={queryClient}>
        <AuthContext.Provider value={makeAuthValue(authState.user)}>
          {children}
        </AuthContext.Provider>
      </QueryClientProvider>
    )
  }
}

function createQueryClient() {
  return new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
}

beforeEach(() => {
  FakeEventSource.reset()
  toastMock.info.mockClear()
  toastMock.success.mockClear()
  toastMock.error.mockClear()
  vi.stubGlobal('EventSource', FakeEventSource)
  vi.stubEnv('VITE_FIXTURE_MODE', '')
})

afterEach(() => {
  vi.unstubAllGlobals()
  vi.unstubAllEnvs()
  vi.restoreAllMocks()
})

describe('useAlertStream connection lifecycle', () => {
  it('opens the same-origin stream for a signed-in user and tracks open/error', () => {
    const queryClient = createQueryClient()
    const authState: AuthState = { user: USER }

    const { result } = renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })

    expect(result.current).toBe('disconnected')
    expect(FakeEventSource.instances).toHaveLength(1)
    const source = FakeEventSource.instances[0]
    expect(source.url).toBe('/api/v1/events/stream')
    expect(source.withCredentials).toBe(false)

    act(() => source.emitOpen())
    expect(result.current).toBe('connected')

    act(() => source.emitError())
    expect(result.current).toBe('disconnected')
    // EventSource reconnects on its own; the hook must not create a second
    // connection or close the source on a transient error.
    expect(source.closed).toBe(false)
    expect(FakeEventSource.instances).toHaveLength(1)

    act(() => source.emitOpen())
    expect(result.current).toBe('connected')
  })

  it('does not connect when the user is anonymous', () => {
    const queryClient = createQueryClient()
    const authState: AuthState = { user: null }

    const { result } = renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })

    expect(result.current).toBe('disconnected')
    expect(FakeEventSource.instances).toHaveLength(0)
  })

  it('does not connect when EventSource is unavailable', () => {
    vi.unstubAllGlobals()
    const queryClient = createQueryClient()
    const authState: AuthState = { user: USER }

    expect(() =>
      renderHook(() => useAlertStream(), {
        wrapper: makeWrapper(queryClient, authState),
      }),
    ).not.toThrow()
  })

  it('does not connect in fixture mode', () => {
    vi.stubEnv('VITE_FIXTURE_MODE', 'true')
    const queryClient = createQueryClient()
    const authState: AuthState = { user: USER }

    const { result } = renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })

    expect(result.current).toBe('disconnected')
    expect(FakeEventSource.instances).toHaveLength(0)
  })

  it('does not connect when explicitly disabled', () => {
    const queryClient = createQueryClient()
    const authState: AuthState = { user: USER }

    const { result } = renderHook(() => useAlertStream({ enabled: false }), {
      wrapper: makeWrapper(queryClient, authState),
    })

    expect(result.current).toBe('disconnected')
    expect(FakeEventSource.instances).toHaveLength(0)
  })

  it('closes the connection on unmount', () => {
    const queryClient = createQueryClient()
    const authState: AuthState = { user: USER }

    const { unmount } = renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    const source = FakeEventSource.instances[0]
    expect(source).toBeDefined()

    unmount()

    expect(source.closed).toBe(true)
    expect(source.closeCalls).toBe(1)
  })

  it('closes and recreates the stream when the user changes, and on logout', () => {
    const queryClient = createQueryClient()
    const authState: AuthState = { user: USER }

    const { result, rerender } = renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    const first = FakeEventSource.instances[0]

    authState.user = OTHER_USER
    rerender()

    expect(first.closed).toBe(true)
    expect(first.closeCalls).toBe(1)
    expect(FakeEventSource.instances).toHaveLength(2)
    const second = FakeEventSource.instances[1]
    expect(result.current).toBe('disconnected')

    act(() => second.emitOpen())
    expect(result.current).toBe('connected')

    authState.user = null
    rerender()

    expect(second.closed).toBe(true)
    expect(second.closeCalls).toBe(1)
    expect(FakeEventSource.instances).toHaveLength(2)
    expect(result.current).toBe('disconnected')
  })

  it('closes the stream when AuthProvider logs the user out', async () => {
    const queryClient = createQueryClient()
    FakeEventSource.reset()

    function useProbe() {
      return { stream: useAlertStream(), auth: useAuth() }
    }

    const { result } = renderHook(useProbe, {
      wrapper: ({ children }) => (
        <QueryClientProvider client={queryClient}>
          <MemoryRouter initialEntries={['/']}>
            <AuthProvider>{children}</AuthProvider>
          </MemoryRouter>
        </QueryClientProvider>
      ),
    })

    await waitFor(() => {
      expect(result.current.auth.user).not.toBeNull()
    })
    expect(FakeEventSource.instances).toHaveLength(1)
    const source = FakeEventSource.instances[0]

    await act(async () => {
      await result.current.auth.logout()
    })

    expect(result.current.auth.user).toBeNull()
    expect(result.current.stream).toBe('disconnected')
    expect(source.closed).toBe(true)
  })
})

describe('useAlertStream alert handling', () => {
  it('invalidates alert query caches and shows a toast whose action opens the deep link', () => {
    const queryClient = createQueryClient()
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')
    const onOpen = vi.fn()
    const authState: AuthState = { user: USER }

    renderHook(() => useAlertStream({ onOpen }), {
      wrapper: makeWrapper(queryClient, authState),
    })
    const source = FakeEventSource.instances[0]
    const alert = makeAlert()

    act(() => source.emitAlert(alert))

    const invalidatedKeys = invalidateSpy.mock.calls.map(
      ([filters]) => filters?.queryKey,
    )
    expect(invalidatedKeys).toEqual(
      expect.arrayContaining([
        ['watchdogs'],
        ['watchdog-events'],
        ['admin-alert-events'],
        ['notifications'],
        ['notifications', 'unread'],
      ]),
    )

    expect(toastMock.info).toHaveBeenCalledTimes(1)
    expect(toastMock.info).toHaveBeenCalledWith(
      alert.title,
      expect.objectContaining({
        description: 'Nowa stacja',
        action: expect.objectContaining({ label: 'Pokaż' }),
      }),
    )
    const [, options] = toastMock.info.mock.calls[0]
    act(() => options.action.onClick())
    expect(onOpen).toHaveBeenCalledWith(
      `/map?station=${STATION_ID}&layers=stations`,
    )
  })

  it('ignores duplicate alert ids within the recent id window', () => {
    const queryClient = createQueryClient()
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')
    const authState: AuthState = { user: USER }

    renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    const source = FakeEventSource.instances[0]
    const alert = makeAlert()

    act(() => source.emitAlert(alert))
    act(() => source.emitAlert(alert))
    act(() => source.emitAlert({ ...alert, title: 'Powtórka' }))

    expect(toastMock.info).toHaveBeenCalledTimes(1)
    expect(invalidateSpy).toHaveBeenCalledTimes(5)

    const distinct = makeAlert({ id: 'alert-2', title: 'Druga stacja' })
    act(() => source.emitAlert(distinct))
    expect(toastMock.info).toHaveBeenCalledTimes(2)
  })

  it('keeps only the latest 50 ids so old alerts can appear after eviction', () => {
    const queryClient = createQueryClient()
    const authState: AuthState = { user: USER }

    renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    const source = FakeEventSource.instances[0]

    for (let index = 0; index < 51; index += 1) {
      act(() =>
        source.emitAlert(
          makeAlert({ id: `alert-${index}`, title: `Alert ${index}` }),
        ),
      )
    }
    expect(toastMock.info).toHaveBeenCalledTimes(51)

    // The first id was evicted by the 51st alert.
    act(() =>
      source.emitAlert(makeAlert({ id: 'alert-0', title: 'Alert 0 again' })),
    )
    expect(toastMock.info).toHaveBeenCalledTimes(52)
  })

  it('ignores malformed or invalid alert payloads without throwing', () => {
    const queryClient = createQueryClient()
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')
    const authState: AuthState = { user: USER }

    renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    const source = FakeEventSource.instances[0]

    const invalidPayloads: unknown[] = [
      '{not-json',
      '',
      'null',
      '[]',
      JSON.stringify({}),
      JSON.stringify({ ...makeAlert(), id: 123 }),
      JSON.stringify({ ...makeAlert(), title: null }),
      JSON.stringify({ ...makeAlert(), entity_id: undefined }),
    ]

    for (const payload of invalidPayloads) {
      expect(() => act(() => source.emitAlert(payload))).not.toThrow()
    }

    expect(toastMock.info).not.toHaveBeenCalled()
    expect(invalidateSpy).not.toHaveBeenCalled()
  })

  it('invalidates queries on lagged events without showing a toast', () => {
    const queryClient = createQueryClient()
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')
    const authState: AuthState = { user: USER }

    renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    const source = FakeEventSource.instances[0]

    act(() => source.emitLagged())

    expect(toastMock.info).not.toHaveBeenCalled()
    expect(invalidateSpy).toHaveBeenCalledTimes(5)
  })
})


describe('useAlertStream notification preferences', () => {
  function preferencesResponse(overrides: Record<string, unknown> = {}) {
    return HttpResponse.json({
      toast_enabled: true,
      sound_enabled: false,
      default_map_query: null,
      frequency_unit: 'auto',
      distance_unit: 'km',
      updated_at: '2026-12-14T12:00:00Z',
      ...overrides,
    })
  }

  async function waitForPreferences(queryClient: QueryClient) {
    await waitFor(() => {
      expect(queryClient.getQueryData(['me', 'preferences'])).toBeTruthy()
    })
  }

  it('suppresses the toast when toast_enabled is false but still invalidates queries', async () => {
    server.use(
      http.get('/api/v1/me/preferences', () =>
        preferencesResponse({ toast_enabled: false }),
      ),
    )
    const queryClient = createQueryClient()
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')
    const authState: AuthState = { user: USER }

    renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    await waitForPreferences(queryClient)
    const source = FakeEventSource.instances[0]

    act(() => source.emitAlert(makeAlert()))

    expect(toastMock.info).not.toHaveBeenCalled()
    expect(invalidateSpy).toHaveBeenCalledTimes(5)
    const invalidatedKeys = invalidateSpy.mock.calls.map(
      ([filters]) => filters?.queryKey,
    )
    expect(invalidatedKeys).toEqual(
      expect.arrayContaining([
        ['watchdogs'],
        ['watchdog-events'],
        ['admin-alert-events'],
        ['notifications'],
        ['notifications', 'unread'],
      ]),
    )
  })

  it('plays a short Web Audio sound when sound_enabled is true, independently of toast_enabled', async () => {
    server.use(
      http.get('/api/v1/me/preferences', () =>
        preferencesResponse({ toast_enabled: false, sound_enabled: true }),
      ),
    )
    const created: MockAudioContext[] = []
    const oscillator = {
      type: 'sine',
      frequency: { value: 0 },
      connect: vi.fn(),
      start: vi.fn(),
      stop: vi.fn(),
    }
    const gainNode = {
      gain: {
        setValueAtTime: vi.fn(),
        exponentialRampToValueAtTime: vi.fn(),
      },
      connect: vi.fn(),
    }
    class MockAudioContext {
      state = 'suspended'
      currentTime = 0.25
      destination = {}
      resume = vi.fn(() => Promise.resolve())
      close = vi.fn(() => Promise.resolve())
      createOscillator = vi.fn(() => oscillator)
      createGain = vi.fn(() => gainNode)

      constructor() {
        created.push(this)
      }
    }
    vi.stubGlobal('AudioContext', MockAudioContext)

    const queryClient = createQueryClient()
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')
    const authState: AuthState = { user: USER }

    renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    await waitForPreferences(queryClient)
    const source = FakeEventSource.instances[0]

    act(() => source.emitAlert(makeAlert()))

    expect(invalidateSpy).toHaveBeenCalledTimes(5)
    expect(toastMock.info).not.toHaveBeenCalled()
    expect(created).toHaveLength(1)
    const context = created[0]
    expect(context.resume).toHaveBeenCalledTimes(1)
    expect(context.createOscillator).toHaveBeenCalledTimes(1)
    expect(context.createGain).toHaveBeenCalledTimes(1)
    expect(oscillator.frequency.value).toBe(880)
    expect(oscillator.type).toBe('sine')
    expect(oscillator.connect).toHaveBeenCalledWith(gainNode)
    expect(gainNode.connect).toHaveBeenCalledWith(context.destination)
    expect(gainNode.gain.setValueAtTime).toHaveBeenCalled()
    expect(gainNode.gain.exponentialRampToValueAtTime).toHaveBeenCalled()
    expect(oscillator.start).toHaveBeenCalledTimes(1)
    expect(oscillator.stop).toHaveBeenCalledTimes(1)
  })

  it('does not create an AudioContext when sound_enabled is false', async () => {
    const createCalls = vi.fn()
    class MockAudioContext {
      constructor() {
        createCalls()
      }
    }
    vi.stubGlobal('AudioContext', MockAudioContext)
    const queryClient = createQueryClient()
    const authState: AuthState = { user: USER }

    renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    await waitForPreferences(queryClient)
    const source = FakeEventSource.instances[0]

    act(() => source.emitAlert(makeAlert()))

    expect(createCalls).not.toHaveBeenCalled()
    expect(toastMock.info).toHaveBeenCalledTimes(1)
  })

  it('ignores Web Audio errors and missing support without blocking SSE handling', async () => {
    server.use(
      http.get('/api/v1/me/preferences', () =>
        preferencesResponse({ toast_enabled: false, sound_enabled: true }),
      ),
    )
    class ThrowingAudioContext {
      state = 'running'
      currentTime = 0
      destination = {}
      resume = vi.fn(() => Promise.resolve())
      close = vi.fn(() => Promise.resolve())

      constructor() {
        throw new Error('audio blocked')
      }
    }
    vi.stubGlobal('AudioContext', ThrowingAudioContext)

    const queryClient = createQueryClient()
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')
    const authState: AuthState = { user: USER }

    const { unmount } = renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    await waitForPreferences(queryClient)
    const source = FakeEventSource.instances[0]

    expect(() => act(() => source.emitAlert(makeAlert()))).not.toThrow()
    expect(invalidateSpy).toHaveBeenCalledTimes(5)
    expect(toastMock.info).not.toHaveBeenCalled()
    unmount()
  })

  it('stays silent when AudioContext is unavailable', async () => {
    vi.stubGlobal('AudioContext', undefined)
    const queryClient = createQueryClient()
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')
    const authState: AuthState = { user: USER }

    renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    await waitForPreferences(queryClient)
    const source = FakeEventSource.instances[0]

    expect(() => act(() => source.emitAlert(makeAlert()))).not.toThrow()
    expect(invalidateSpy).toHaveBeenCalledTimes(5)
  })
})
