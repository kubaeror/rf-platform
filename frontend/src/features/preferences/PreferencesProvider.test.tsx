import { act, renderHook, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { describe, expect, it } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { UserPreferences } from '@/types/api'

import {
  PreferencesProvider,
  usePreferencesContext,
} from './PreferencesProvider'

const SERVER_PREFERENCES: UserPreferences = {
  toast_enabled: false,
  sound_enabled: true,
  default_map_query: 'lat=52.2&lon=21&z=10&layers=stations',
  frequency_unit: 'ghz',
  distance_unit: 'mi',
  updated_at: '2026-12-14T12:30:00Z',
}

function Probe() {
  const {
    preferences,
    isLoading,
    isError,
    refetch,
    updatePreferences,
  } = usePreferencesContext()

  return (
    <div>
      <output data-testid="prefs-loading">{String(isLoading)}</output>
      <output data-testid="prefs-error">{String(isError)}</output>
      <output data-testid="prefs-toast">
        {String(preferences.toast_enabled)}
      </output>
      <output data-testid="prefs-sound">
        {String(preferences.sound_enabled)}
      </output>
      <output data-testid="prefs-map-query">
        {preferences.default_map_query ?? 'null'}
      </output>
      <output data-testid="prefs-frequency">
        {preferences.frequency_unit}
      </output>
      <output data-testid="prefs-distance">
        {preferences.distance_unit}
      </output>
      <button type="button" onClick={() => void refetch()}>
        Odśwież preferencje
      </button>
      <button
        type="button"
        onClick={() => {
          void updatePreferences({ frequency_unit: 'ghz' }).catch(() => {})
        }}
      >
        Zapisz GHz
      </button>
    </div>
  )
}

function renderProvider() {
  return renderWithProviders(
    <PreferencesProvider>
      <Probe />
    </PreferencesProvider>,
  )
}

describe('PreferencesProvider', () => {
  it('renders children immediately with fallback defaults while loading, then exposes server values', async () => {
    let release!: () => void
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    server.use(
      http.get('/api/v1/me/preferences', async () => {
        await pending
        return HttpResponse.json(SERVER_PREFERENCES)
      }),
    )

    renderProvider()

    expect(screen.getByTestId('prefs-toast')).toHaveTextContent('true')
    expect(screen.getByTestId('prefs-sound')).toHaveTextContent('false')
    expect(screen.getByTestId('prefs-map-query')).toHaveTextContent('null')
    expect(screen.getByTestId('prefs-frequency')).toHaveTextContent('auto')
    expect(screen.getByTestId('prefs-distance')).toHaveTextContent('km')

    await waitFor(() => {
      expect(screen.getByTestId('prefs-loading')).toHaveTextContent('true')
    })

    await act(async () => {
      release()
    })

    await waitFor(() => {
      expect(screen.getByTestId('prefs-loading')).toHaveTextContent('false')
      expect(screen.getByTestId('prefs-toast')).toHaveTextContent('false')
      expect(screen.getByTestId('prefs-sound')).toHaveTextContent('true')
      expect(screen.getByTestId('prefs-map-query')).toHaveTextContent(
        'lat=52.2&lon=21&z=10&layers=stations',
      )
      expect(screen.getByTestId('prefs-frequency')).toHaveTextContent('ghz')
      expect(screen.getByTestId('prefs-distance')).toHaveTextContent('mi')
      expect(screen.getByTestId('prefs-error')).toHaveTextContent('false')
    })
  })

  it('keeps fallback defaults on error, exposes isError and recovers through refetch', async () => {
    let calls = 0
    server.use(
      http.get('/api/v1/me/preferences', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'preferences exploded' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(SERVER_PREFERENCES)
      }),
    )
    const user = userEvent.setup()

    renderProvider()

    await waitFor(() => {
      expect(screen.getByTestId('prefs-error')).toHaveTextContent('true')
      expect(screen.getByTestId('prefs-loading')).toHaveTextContent('false')
    })
    expect(screen.getByTestId('prefs-toast')).toHaveTextContent('true')
    expect(screen.getByTestId('prefs-frequency')).toHaveTextContent('auto')
    expect(screen.getByTestId('prefs-map-query')).toHaveTextContent('null')

    await user.click(
      screen.getByRole('button', { name: 'Odśwież preferencje' }),
    )

    await waitFor(() => {
      expect(screen.getByTestId('prefs-error')).toHaveTextContent('false')
      expect(screen.getByTestId('prefs-frequency')).toHaveTextContent('ghz')
    })
    expect(calls).toBe(2)
  })

  it('PATCHes updates through the shared preferences cache', async () => {
    const patches: unknown[] = []
    server.use(
      http.get('/api/v1/me/preferences', () =>
        HttpResponse.json({
          ...SERVER_PREFERENCES,
          frequency_unit: 'auto',
        }),
      ),
      http.patch('/api/v1/me/preferences', async ({ request }) => {
        const body = await request.json()
        patches.push(body)
        return HttpResponse.json(SERVER_PREFERENCES)
      }),
    )
    const user = userEvent.setup()

    const { queryClient } = renderProvider()

    await waitFor(() => {
      expect(screen.getByTestId('prefs-frequency')).toHaveTextContent('auto')
    })

    await user.click(screen.getByRole('button', { name: 'Zapisz GHz' }))

    expect(patches).toEqual([{ frequency_unit: 'ghz' }])
    await waitFor(() => {
      expect(screen.getByTestId('prefs-frequency')).toHaveTextContent('ghz')
      expect(screen.getByTestId('prefs-distance')).toHaveTextContent('mi')
      expect(
        queryClient.getQueryData(['me', 'preferences']),
      ).toEqual(SERVER_PREFERENCES)
    })
  })

  it('does not request protected preferences while unauthenticated', async () => {
    let meCalls = 0
    let preferenceCalls = 0
    server.use(
      http.get('/api/v1/auth/me', () => {
        meCalls += 1
        return HttpResponse.json(
          { error: { code: 'unauthorized', message: 'authentication required' } },
          { status: 401 },
        )
      }),
      http.get('/api/v1/me/preferences', () => {
        preferenceCalls += 1
        return HttpResponse.json(SERVER_PREFERENCES)
      }),
    )

    renderProvider()

    await waitFor(() => {
      expect(meCalls).toBe(1)
      expect(screen.getByTestId('prefs-loading')).toHaveTextContent('false')
    })
    await act(async () => {
      await Promise.resolve()
    })

    expect(preferenceCalls).toBe(0)
    expect(screen.getByTestId('prefs-error')).toHaveTextContent('false')
    expect(screen.getByTestId('prefs-toast')).toHaveTextContent('true')
    expect(screen.getByTestId('prefs-frequency')).toHaveTextContent('auto')
  })

  it('does not issue a preferences request before the session check resolves', async () => {
    let releaseAuth!: () => void
    const pendingAuth = new Promise<void>((resolve) => {
      releaseAuth = resolve
    })
    let preferenceCalls = 0
    server.use(
      http.get('/api/v1/auth/me', async () => {
        await pendingAuth
        return HttpResponse.json({
          user: { id: 'test-user', username: 'tester', role: 'admin' },
        })
      }),
      http.get('/api/v1/me/preferences', () => {
        preferenceCalls += 1
        return HttpResponse.json(SERVER_PREFERENCES)
      }),
    )

    renderProvider()

    await act(async () => {
      await Promise.resolve()
    })
    expect(preferenceCalls).toBe(0)

    await act(async () => {
      releaseAuth()
    })

    await waitFor(() => {
      expect(preferenceCalls).toBe(1)
      expect(screen.getByTestId('prefs-frequency')).toHaveTextContent('ghz')
    })
  })

  it('rejects updates through the fallback context outside a provider', async () => {
    const { result } = renderHook(() => usePreferencesContext())

    await expect(
      result.current.updatePreferences({ frequency_unit: 'ghz' }),
    ).rejects.toThrow()
  })
})
