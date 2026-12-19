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

import { resetAlertAudioForTests, useAlertStream } from './useAlertStream'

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
  resetAlertAudioForTests()
  FakeEventSource.reset()
  toastMock.info.mockClear()
  toastMock.success.mockClear()
  toastMock.error.mockClear()
  vi.stubGlobal('EventSource', FakeEventSource)
  vi.stubEnv('VITE_FIXTURE_MODE', '')
})

afterEach(() => {
  resetAlertAudioForTests()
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

  it('never exposes a transient connected status across a user switch', () => {
    const queryClient = createQueryClient()
    const authState: AuthState = { user: USER }
    const statuses: Array<'connected' | 'disconnected'> = []

    function useStatusProbe() {
      const status = useAlertStream()
      statuses.push(status)
      return status
    }

    const { result, rerender } = renderHook(useStatusProbe, {
      wrapper: makeWrapper(queryClient, authState),
    })
    const first = FakeEventSource.instances[0]
    act(() => first.emitOpen())
    expect(result.current).toBe('connected')

    statuses.length = 0
    authState.user = OTHER_USER
    rerender()

    expect(statuses[0]).toBe('disconnected')
    expect(statuses).not.toContain('connected')
    expect(result.current).toBe('disconnected')
    const second = FakeEventSource.instances[1]
    act(() => second.emitOpen())
    expect(result.current).toBe('connected')
  })

  it('clears seen alert ids on user switch and logout so reused ids notify again', () => {
    const queryClient = createQueryClient()
    const authState: AuthState = { user: USER }
    const alert = makeAlert()

    const { rerender } = renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    const first = FakeEventSource.instances[0]
    act(() => first.emitAlert(alert))
    expect(toastMock.info).toHaveBeenCalledTimes(1)

    authState.user = OTHER_USER
    rerender()
    const second = FakeEventSource.instances[1]
    act(() => second.emitAlert(alert))
    expect(toastMock.info).toHaveBeenCalledTimes(2)

    authState.user = null
    rerender()
    authState.user = OTHER_USER
    rerender()
    const third = FakeEventSource.instances.at(-1)
    expect(third).toBeDefined()
    expect(third).not.toBe(second)
    act(() => third?.emitAlert(alert))
    expect(toastMock.info).toHaveBeenCalledTimes(3)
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

  function installMockAudioContext(
    options: {
      initialState?: 'suspended' | 'running'
      resumeRejects?: boolean
      resumeResults?: Array<'running' | 'suspended' | 'reject'>
      throwOnCreate?: boolean
    } = {},
  ) {
    const created: MockAudioContext[] = []

    class MockAudioContext {
      state: 'suspended' | 'running' | 'closed'
      currentTime = 0.25
      destination = {}
      oscillator = {
        type: 'sine',
        frequency: { value: 0 },
        connect: vi.fn(),
        start: vi.fn(),
        stop: vi.fn(),
      }
      gainNode = {
        gain: {
          setValueAtTime: vi.fn(),
          exponentialRampToValueAtTime: vi.fn(),
        },
        connect: vi.fn(),
      }
      resume = vi.fn(() => {
        const result = options.resumeResults?.shift()
        if (
          result === 'reject' ||
          (result === undefined && options.resumeRejects)
        ) {
          return Promise.reject(new Error('audio blocked'))
        }
        if (result !== 'suspended') {
          this.state = 'running'
        }
        return Promise.resolve()
      })
      close = vi.fn(() => {
        this.state = 'closed'
        return Promise.resolve()
      })
      createOscillator = vi.fn(() => this.oscillator)
      createGain = vi.fn(() => this.gainNode)

      constructor() {
        if (options.throwOnCreate) {
          throw new Error('audio blocked')
        }
        this.state = options.initialState ?? 'suspended'
        created.push(this)
      }
    }

    vi.stubGlobal('AudioContext', MockAudioContext)
    return { created }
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

  it('does not create or play audio on an alert before a user gesture, then plays after pointerdown arms it', async () => {
    server.use(
      http.get('/api/v1/me/preferences', () =>
        preferencesResponse({ toast_enabled: false, sound_enabled: true }),
      ),
    )
    const { created } = installMockAudioContext({ initialState: 'suspended' })
    const queryClient = createQueryClient()
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')
    const authState: AuthState = { user: USER }

    renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    await waitForPreferences(queryClient)
    const source = FakeEventSource.instances[0]

    // Alert before any interaction: queries still invalidate, toast suppressed,
    // but the AudioContext is never created from the SSE handler.
    act(() => source.emitAlert(makeAlert()))
    expect(invalidateSpy).toHaveBeenCalledTimes(5)
    expect(toastMock.info).not.toHaveBeenCalled()
    expect(created).toHaveLength(0)

    act(() => {
      document.dispatchEvent(new Event('pointerdown'))
    })
    expect(created).toHaveLength(1)
    const context = created[0]
    expect(context.resume).toHaveBeenCalledTimes(1)
    expect(context.state).toBe('running')

    // Listeners are one-time: a later keydown must not create/resume again.
    act(() => {
      document.dispatchEvent(new Event('keydown'))
    })
    expect(created).toHaveLength(1)
    expect(context.resume).toHaveBeenCalledTimes(1)

    act(() => source.emitAlert(makeAlert({ id: 'alert-2' })))
    expect(invalidateSpy).toHaveBeenCalledTimes(10)
    expect(toastMock.info).not.toHaveBeenCalled()
    expect(context.createOscillator).toHaveBeenCalledTimes(1)
    expect(context.createGain).toHaveBeenCalledTimes(1)
    expect(context.oscillator.frequency.value).toBe(880)
    expect(context.oscillator.type).toBe('sine')
    expect(context.oscillator.connect).toHaveBeenCalledWith(context.gainNode)
    expect(context.gainNode.connect).toHaveBeenCalledWith(context.destination)
    expect(context.gainNode.gain.setValueAtTime).toHaveBeenCalled()
    expect(context.gainNode.gain.exponentialRampToValueAtTime).toHaveBeenCalled()
    expect(context.oscillator.start).toHaveBeenCalledTimes(1)
    expect(context.oscillator.stop).toHaveBeenCalledTimes(1)
  })

  it('arms from a keydown gesture too and plays subsequent alerts while running', async () => {
    server.use(
      http.get('/api/v1/me/preferences', () =>
        preferencesResponse({ toast_enabled: true, sound_enabled: true }),
      ),
    )
    const { created } = installMockAudioContext({ initialState: 'suspended' })
    const queryClient = createQueryClient()
    const authState: AuthState = { user: USER }

    renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    await waitForPreferences(queryClient)
    const source = FakeEventSource.instances[0]

    act(() => {
      document.dispatchEvent(new Event('keydown'))
    })
    expect(created).toHaveLength(1)
    const context = created[0]
    expect(context.resume).toHaveBeenCalledTimes(1)
    expect(context.state).toBe('running')

    act(() => source.emitAlert(makeAlert()))
    expect(context.createOscillator).toHaveBeenCalledTimes(1)
    expect(context.oscillator.start).toHaveBeenCalledTimes(1)
    expect(toastMock.info).toHaveBeenCalledTimes(1)
  })

  it('stays silent when the armed context remains suspended or resume rejects', async () => {
    server.use(
      http.get('/api/v1/me/preferences', () =>
        preferencesResponse({ toast_enabled: false, sound_enabled: true }),
      ),
    )
    const { created } = installMockAudioContext({
      initialState: 'suspended',
      resumeRejects: true,
    })
    const queryClient = createQueryClient()
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')
    const authState: AuthState = { user: USER }

    renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    await waitForPreferences(queryClient)
    const source = FakeEventSource.instances[0]

    await act(async () => {
      document.dispatchEvent(new Event('pointerdown'))
      await Promise.resolve()
    })
    expect(created).toHaveLength(1)
    expect(created[0].resume).toHaveBeenCalledTimes(1)
    expect(created[0].state).toBe('suspended')

    act(() => source.emitAlert(makeAlert()))
    expect(invalidateSpy).toHaveBeenCalledTimes(5)
    expect(created[0].createOscillator).not.toHaveBeenCalled()
    expect(toastMock.info).not.toHaveBeenCalled()
  })

  it('keeps gesture listeners armed when resume rejects or stays suspended, then retries on the next gesture', async () => {
    server.use(
      http.get('/api/v1/me/preferences', () =>
        preferencesResponse({ toast_enabled: false, sound_enabled: true }),
      ),
    )
    const { created } = installMockAudioContext({
      initialState: 'suspended',
      resumeResults: ['reject', 'suspended', 'running'],
    })
    const queryClient = createQueryClient()
    const authState: AuthState = { user: USER }

    renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    await waitForPreferences(queryClient)
    const source = FakeEventSource.instances[0]

    await act(async () => {
      document.dispatchEvent(new Event('pointerdown'))
      await Promise.resolve()
      await Promise.resolve()
    })
    expect(created).toHaveLength(1)
    const context = created[0]
    expect(context.resume).toHaveBeenCalledTimes(1)
    expect(context.state).toBe('suspended')

    // Listener stayed armed after the rejected resume; the next gesture retries
    // and still keeps listening because the context remains suspended.
    await act(async () => {
      document.dispatchEvent(new Event('keydown'))
      await Promise.resolve()
      await Promise.resolve()
    })
    expect(context.resume).toHaveBeenCalledTimes(2)
    expect(context.state).toBe('suspended')

    await act(async () => {
      document.dispatchEvent(new Event('pointerdown'))
      await Promise.resolve()
      await Promise.resolve()
    })
    expect(context.resume).toHaveBeenCalledTimes(3)
    expect(context.state).toBe('running')

    // Once running, listeners are dropped: later gestures do not resume again.
    await act(async () => {
      document.dispatchEvent(new Event('keydown'))
      await Promise.resolve()
      await Promise.resolve()
    })
    expect(context.resume).toHaveBeenCalledTimes(3)

    act(() => source.emitAlert(makeAlert()))
    expect(context.createOscillator).toHaveBeenCalledTimes(1)
    expect(context.oscillator.start).toHaveBeenCalledTimes(1)
  })

  it('does not arm listeners, create or play audio when sound_enabled is false', async () => {
    server.use(
      http.get('/api/v1/me/preferences', () =>
        preferencesResponse({ sound_enabled: false }),
      ),
    )
    const { created } = installMockAudioContext()
    const addListenerSpy = vi.spyOn(document, 'addEventListener')
    const queryClient = createQueryClient()
    const authState: AuthState = { user: USER }

    renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    await waitForPreferences(queryClient)
    const source = FakeEventSource.instances[0]

    for (const eventName of ['pointerdown', 'keydown']) {
      expect(
        addListenerSpy.mock.calls.some(([type]) => type === eventName),
      ).toBe(false)
    }

    act(() => {
      document.dispatchEvent(new Event('pointerdown'))
      document.dispatchEvent(new Event('keydown'))
    })
    act(() => source.emitAlert(makeAlert()))

    expect(created).toHaveLength(0)
    expect(toastMock.info).toHaveBeenCalledTimes(1)
  })

  it('closes the AudioContext and removes armed listeners on user change/logout, then re-arms the new session', async () => {
    server.use(
      http.get('/api/v1/me/preferences', () =>
        preferencesResponse({ toast_enabled: false, sound_enabled: true }),
      ),
    )
    const { created } = installMockAudioContext({ initialState: 'suspended' })
    const queryClient = createQueryClient()
    const authState: AuthState = { user: USER }

    const { rerender } = renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    await waitForPreferences(queryClient)
    const source = FakeEventSource.instances[0]

    act(() => {
      document.dispatchEvent(new Event('pointerdown'))
    })
    expect(created).toHaveLength(1)
    const firstContext = created[0]
    act(() => source.emitAlert(makeAlert()))
    expect(firstContext.oscillator.start).toHaveBeenCalledTimes(1)

    // Changing the signed-in user closes the previous context and re-arms only
    // for the new session (old listeners must not leak).
    authState.user = OTHER_USER
    rerender()
    expect(firstContext.close).toHaveBeenCalledTimes(1)
    expect(firstContext.state).toBe('closed')
    expect(created).toHaveLength(1)

    const nextSource = FakeEventSource.instances.at(-1)
    expect(nextSource).toBeDefined()
    act(() => nextSource?.emitAlert(makeAlert({ id: 'alert-after-user-change' })))
    // Even if the context was closed before the new gesture, alerts stay silent.
    expect(firstContext.oscillator.start).toHaveBeenCalledTimes(1)

    act(() => {
      document.dispatchEvent(new Event('pointerdown'))
    })
    expect(created).toHaveLength(2)
    const secondContext = created[1]
    expect(secondContext.resume).toHaveBeenCalledTimes(1)
    expect(secondContext.state).toBe('running')

    act(() =>
      nextSource?.emitAlert(makeAlert({ id: 'alert-second-session' })),
    )
    expect(secondContext.oscillator.start).toHaveBeenCalledTimes(1)

    // Logout closes the new session's context and removes the armed listeners.
    authState.user = null
    rerender()
    expect(secondContext.close).toHaveBeenCalledTimes(1)
    expect(secondContext.state).toBe('closed')

    act(() => {
      document.dispatchEvent(new Event('pointerdown'))
      document.dispatchEvent(new Event('keydown'))
    })
    expect(created).toHaveLength(2)
  })

  it('closes the context and removes still-armed listeners when AuthProvider logs the user out', async () => {
    server.use(
      http.get('/api/v1/me/preferences', () =>
        preferencesResponse({ toast_enabled: false, sound_enabled: true }),
      ),
    )
    const { created } = installMockAudioContext({
      initialState: 'suspended',
      resumeRejects: true,
    })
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

    await waitForPreferences(queryClient)
    await waitFor(() => {
      expect(result.current.auth.user).not.toBeNull()
    })
    expect(FakeEventSource.instances).toHaveLength(1)

    await act(async () => {
      document.dispatchEvent(new Event('pointerdown'))
      await Promise.resolve()
      await Promise.resolve()
    })
    expect(created).toHaveLength(1)
    const context = created[0]
    expect(context.state).toBe('suspended')
    expect(context.resume).toHaveBeenCalledTimes(1)

    await act(async () => {
      await result.current.auth.logout()
    })

    expect(result.current.auth.user).toBeNull()
    expect(context.close).toHaveBeenCalledTimes(1)
    expect(context.state).toBe('closed')

    // Logout removed the retained gesture listeners: no further arm attempts.
    await act(async () => {
      document.dispatchEvent(new Event('pointerdown'))
      document.dispatchEvent(new Event('keydown'))
      await Promise.resolve()
      await Promise.resolve()
    })
    expect(created).toHaveLength(1)
    expect(context.resume).toHaveBeenCalledTimes(1)
  })

  it('closes the context and removes still-armed listeners when sound is disabled', async () => {
    server.use(
      http.get('/api/v1/me/preferences', () =>
        preferencesResponse({ toast_enabled: false, sound_enabled: true }),
      ),
    )
    const { created } = installMockAudioContext({
      initialState: 'suspended',
      resumeRejects: true,
    })
    const queryClient = createQueryClient()
    const authState: AuthState = { user: USER }

    renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    await waitForPreferences(queryClient)
    const source = FakeEventSource.instances[0]

    await act(async () => {
      document.dispatchEvent(new Event('pointerdown'))
      await Promise.resolve()
      await Promise.resolve()
    })
    expect(created).toHaveLength(1)
    const context = created[0]
    expect(context.state).toBe('suspended')

    await act(async () => {
      queryClient.setQueryData(['me', 'preferences'], {
        toast_enabled: false,
        sound_enabled: false,
        default_map_query: null,
        frequency_unit: 'auto',
        distance_unit: 'km',
        updated_at: '2026-12-14T12:30:00Z',
      })
      await Promise.resolve()
    })

    await waitFor(() => {
      expect(context.close).toHaveBeenCalledTimes(1)
    })
    expect(context.state).toBe('closed')

    // Disabling sound dropped the listener that was retained after failure.
    await act(async () => {
      document.dispatchEvent(new Event('pointerdown'))
      document.dispatchEvent(new Event('keydown'))
      await Promise.resolve()
      await Promise.resolve()
    })
    expect(created).toHaveLength(1)
    expect(context.resume).toHaveBeenCalledTimes(1)
    expect(() => act(() => source.emitAlert(makeAlert()))).not.toThrow()
  })

  it('removes armed gesture listeners and closes the context on unmount', async () => {
    server.use(
      http.get('/api/v1/me/preferences', () =>
        preferencesResponse({ sound_enabled: true }),
      ),
    )
    const { created } = installMockAudioContext({ initialState: 'suspended' })
    const queryClient = createQueryClient()
    const authState: AuthState = { user: USER }

    const { unmount } = renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    await waitForPreferences(queryClient)

    act(() => {
      document.dispatchEvent(new Event('pointerdown'))
    })
    expect(created).toHaveLength(1)
    const context = created[0]

    unmount()
    expect(context.close).toHaveBeenCalledTimes(1)
    expect(context.state).toBe('closed')

    act(() => {
      document.dispatchEvent(new Event('pointerdown'))
      document.dispatchEvent(new Event('keydown'))
    })
    expect(created).toHaveLength(1)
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

    expect(() =>
      act(() => {
        document.dispatchEvent(new Event('pointerdown'))
      }),
    ).not.toThrow()
    expect(() => act(() => source.emitAlert(makeAlert()))).not.toThrow()
    expect(invalidateSpy).toHaveBeenCalledTimes(5)
    expect(toastMock.info).not.toHaveBeenCalled()
    unmount()
  })

  it('stays silent when AudioContext is unavailable', async () => {
    server.use(
      http.get('/api/v1/me/preferences', () =>
        preferencesResponse({ sound_enabled: true }),
      ),
    )
    vi.stubGlobal('AudioContext', undefined)
    const queryClient = createQueryClient()
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')
    const authState: AuthState = { user: USER }

    renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    await waitForPreferences(queryClient)
    const source = FakeEventSource.instances[0]

    expect(() =>
      act(() => {
        document.dispatchEvent(new Event('pointerdown'))
      }),
    ).not.toThrow()
    expect(() => act(() => source.emitAlert(makeAlert()))).not.toThrow()
    expect(invalidateSpy).toHaveBeenCalledTimes(5)
    expect(toastMock.info).toHaveBeenCalledTimes(1)
  })

  it('labels SATELLITE_PASS toasts instead of showing the unknown fallback', async () => {
    const queryClient = createQueryClient()
    const authState: AuthState = { user: USER }

    renderHook(() => useAlertStream(), {
      wrapper: makeWrapper(queryClient, authState),
    })
    const source = FakeEventSource.instances[0]

    act(() =>
      source.emitAlert(
        makeAlert({
          id: 'alert-satellite',
          event_type: 'SATELLITE_PASS',
          entity_type: 'SATELLITE',
          title: 'Przelot ISS',
        }),
      ),
    )

    expect(toastMock.info).toHaveBeenCalledWith(
      'Przelot ISS',
      expect.objectContaining({ description: 'Przelot satelity' }),
    )
    expect(toastMock.info).not.toHaveBeenCalledWith(
      expect.anything(),
      expect.objectContaining({ description: 'Nieznana wartość' }),
    )
  })
})
