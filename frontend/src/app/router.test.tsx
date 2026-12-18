import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { QueryClient, useQueryClient } from '@tanstack/react-query'
import { http, HttpResponse } from 'msw'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { AppProviders } from '@/app/AppProviders'
import { RouteErrorPage } from '@/app/RouteErrorPage'
import { RootErrorBoundary } from '@/app/RootErrorBoundary'
import { expectHeadingHierarchy } from '@/test/accessibility'
import { server } from '@/test/msw'
import { FakeEventSource } from '@/test/fakeEventSource'
import { renderApp, renderWithProviders } from '@/test/render'
import { useTheme } from '@/theme/ThemeProvider'
import type { AuthUser } from '@/types/api'

const sonnerMocks = vi.hoisted(() => ({
  info: vi.fn(),
  success: vi.fn(),
  error: vi.fn(),
}))

vi.mock('sonner', () => ({ toast: sonnerMocks }))

vi.mock('@/features/propagation/PropagationPage', () => ({
  PropagationPage: () => {
    throw new Error('wewnętrzny błąd renderowania')
  },
}))

vi.mock('@/features/open-data/sections/OperatorsTab', () => ({
  OperatorsTab: () => {
    throw new Error('sekcja danych otwartych eksplodowała')
  },
}))

const ADMIN: AuthUser = {
  id: 'admin-1',
  username: 'admin',
  role: 'admin',
}

const USER: AuthUser = {
  id: 'user-1',
  username: 'anna',
  role: 'user',
}

afterEach(() => {
  document.title = 'RF Platform'
  window.history.replaceState(null, '', '/')
  vi.restoreAllMocks()
})

function ThrowingChild({ shouldThrow }: { shouldThrow: boolean }) {
  const { theme } = useTheme()
  const queryClient = useQueryClient()

  if (shouldThrow) {
    throw new Error('sekretny błąd providera')
  }

  return (
    <div data-testid="recovered">
      Odzyskano widok ({theme}, {queryClient ? 'query' : 'no-query'})
    </div>
  )
}

describe('app router guards', () => {
  it('redirects an anonymous visit to login with an encoded returnTo', async () => {
    const { router } = renderApp({
      route: '/map?station=abc&live=repeater:1',
      user: null,
    })

    await waitFor(() => {
      expect(router.state.location.pathname).toBe('/login')
    })

    expect(router.state.location.search).toBe(
      '?returnTo=%2Fmap%3Fstation%3Dabc%26live%3Drepeater%3A1',
    )
    expect(
      await screen.findByRole('heading', { name: 'Zaloguj się' }),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('auth-error')).not.toBeInTheDocument()
  })

  it('shows access denied with a map link for a non-admin on an admin route', async () => {
    let adminRequests = 0

    server.use(
      http.get('/api/v1/admin/users', () => {
        adminRequests += 1
        return HttpResponse.json({ users: [], total: 0 })
      }),
    )

    renderApp({ route: '/admin/users', user: USER })

    const denied = await screen.findByTestId('access-denied')
    expect(denied).toHaveTextContent('Brak dostępu')
    expect(
      within(denied).getByRole('heading', { level: 1, name: 'Brak dostępu' }),
    ).toBeInTheDocument()
    expect(
      within(denied).getByRole('link', { name: 'Wróć do mapy' }),
    ).toHaveAttribute('href', '/map')
    expect(screen.getAllByRole('main')).toHaveLength(1)
    expect(adminRequests).toBe(0)
  })
})

describe('app router auth failure', () => {
  it('shows a Polish error state on /me 500 and retries through refetch', async () => {
    let calls = 0

    server.use(
      http.get('/api/v1/auth/me', () => {
        calls += 1

        if (calls === 1) {
          return HttpResponse.json(
            {
              error: {
                code: 'internal_error',
                message: 'server exploded',
              },
            },
            { status: 500 },
          )
        }

        return HttpResponse.json({ user: ADMIN })
      }),
    )

    const { router } = renderApp({ route: '/map' })

    const errorState = await screen.findByTestId('auth-error')
    expect(errorState).toHaveTextContent('Nie udało się sprawdzić sesji')
    expect(errorState).not.toHaveTextContent('server exploded')
    expect(
      within(errorState).getByRole('heading', {
        level: 1,
        name: 'Nie udało się sprawdzić sesji',
      }),
    ).toBeInTheDocument()
    expect(screen.getAllByRole('main')).toHaveLength(1)
    expect(screen.getByRole('main')).toContainElement(errorState)
    expect(router.state.location.pathname).toBe('/map')
    expect(screen.queryByTestId('login-page')).not.toBeInTheDocument()
    expect(calls).toBe(1)

    fireEvent.click(
      within(errorState).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    await waitFor(() => {
      expect(calls).toBe(2)
    })
    expect(await screen.findByTestId('map-shell')).toBeInTheDocument()
  })

  it('disables the auth retry with a pending label while refetching', async () => {
    let calls = 0
    let release!: () => void
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })

    server.use(
      http.get('/api/v1/auth/me', async () => {
        calls += 1

        if (calls === 1) {
          return HttpResponse.json(
            {
              error: {
                code: 'internal_error',
                message: 'server exploded',
              },
            },
            { status: 500 },
          )
        }

        await pending
        return HttpResponse.json({ user: ADMIN })
      }),
    )

    renderApp({ route: '/map' })

    const errorState = await screen.findByTestId('auth-error')
    fireEvent.click(
      within(errorState).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    await waitFor(() => expect(calls).toBe(2))
    const pendingButton = within(errorState).getByRole('button', {
      name: 'Ponawianie…',
    })
    expect(pendingButton).toBeDisabled()
    expect(pendingButton).toHaveAttribute('aria-busy', 'true')

    fireEvent.click(pendingButton)
    expect(calls).toBe(2)

    await act(async () => {
      release()
    })

    expect(await screen.findByTestId('map-shell')).toBeInTheDocument()
  })
})

describe('app router error handling', () => {
  it('shows the route error page with a map link and no raw error message', async () => {
    renderApp({ route: '/propagation', user: ADMIN })

    const errorPage = await screen.findByTestId('route-error')
    expect(errorPage).toHaveTextContent('Nie udało się załadować strony')
    expect(errorPage).not.toHaveTextContent('wewnętrzny błąd renderowania')
    expect(
      within(errorPage).getByRole('heading', {
        level: 1,
        name: 'Nie udało się załadować strony',
      }),
    ).toBeInTheDocument()
    expect(screen.getAllByRole('main')).toHaveLength(1)
    expect(screen.getByRole('main')).toContainElement(errorPage)
    expect(
      within(errorPage).getByRole('link', { name: 'Wróć do mapy' }),
    ).toHaveAttribute('href', '/map')
    expect(
      within(errorPage).getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeInTheDocument()
  })

  it('renders a top-level route error with its own main landmark and single h1', () => {
    renderWithProviders(<RouteErrorPage />)

    const errorPage = screen.getByTestId('route-error')
    expect(errorPage).toHaveAttribute('role', 'alert')
    expect(screen.getAllByRole('main')).toHaveLength(1)
    expect(screen.getByRole('main')).toContainElement(errorPage)
    expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1)
    expect(
      within(errorPage).getByRole('heading', {
        level: 1,
        name: 'Nie udało się załadować strony',
      }),
    ).toBeInTheDocument()
    expectHeadingHierarchy()
  })

  it('supports a nested h2 route error without adding another h1', () => {
    renderWithProviders(<RouteErrorPage headingLevel={2} />)

    const errorPage = screen.getByTestId('route-error')
    expect(
      within(errorPage).getByRole('heading', {
        level: 2,
        name: 'Nie udało się załadować strony',
      }),
    ).toBeInTheDocument()
    expect(
      within(errorPage).queryByRole('heading', { level: 1 }),
    ).not.toBeInTheDocument()
    expect(screen.queryByRole('heading', { level: 1 })).not.toBeInTheDocument()
  })

  it('renders an open-data child route error as h2 under the layout h1', async () => {
    const consoleError = vi
      .spyOn(console, 'error')
      .mockImplementation(() => {})

    try {
      renderApp({ route: '/open-data/operators', user: ADMIN })

      const errorPage = await screen.findByTestId('route-error')
      expect(errorPage).not.toHaveTextContent(
        'sekcja danych otwartych eksplodowała',
      )
      expect(
        within(errorPage).getByRole('heading', {
          level: 2,
          name: 'Nie udało się załadować strony',
        }),
      ).toBeInTheDocument()
      expect(
        within(errorPage).queryByRole('heading', { level: 1 }),
      ).not.toBeInTheDocument()
      expect(screen.getByTestId('open-data-page')).toBeInTheDocument()
      expect(
        screen.getByRole('heading', { level: 1, name: 'Dane otwarte' }),
      ).toBeInTheDocument()
      expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1)
      expect(screen.getAllByRole('main')).toHaveLength(1)
      expectHeadingHierarchy()
    } finally {
      consoleError.mockRestore()
    }
  })

  it('RootErrorBoundary catches provider/render errors and can reset', () => {
    const consoleError = vi
      .spyOn(console, 'error')
      .mockImplementation(() => {})
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })

    const { rerender } = render(
      <RootErrorBoundary>
        <AppProviders queryClient={queryClient}>
          <ThrowingChild shouldThrow />
        </AppProviders>
      </RootErrorBoundary>,
    )

    const fallback = screen.getByTestId('root-error')
    expect(fallback).toHaveTextContent('Coś poszło nie tak')
    expect(fallback).not.toHaveTextContent('sekretny błąd providera')
    expect(screen.getAllByRole('main')).toHaveLength(1)
    expect(screen.getByRole('main')).toContainElement(fallback)
    expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1)
    expect(
      within(fallback).getByRole('link', { name: 'Wróć do mapy' }),
    ).toHaveAttribute('href', '/map')

    rerender(
      <RootErrorBoundary>
        <AppProviders queryClient={queryClient}>
          <ThrowingChild shouldThrow={false} />
        </AppProviders>
      </RootErrorBoundary>,
    )
    fireEvent.click(
      within(fallback).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(screen.getByTestId('recovered')).toBeInTheDocument()
    consoleError.mockRestore()
  })
})

describe('app router dashboard route', () => {
  function installDashboardHandlers() {
    server.use(
      http.get('/api/v1/analytics/coverage', () =>
        HttpResponse.json({
          generated_at: '2026-12-14T12:00:00Z',
          totals: {
            stations: 12,
            geolocated: 9,
            channels: 20,
            operators: 3,
            sources: 2,
          },
          by_source: [],
          by_band: [],
          by_operator: [],
          by_region: [],
          quality: {
            missing_location: 3,
            missing_operator: 1,
            unknown_quality: 2,
            stale_sources: 1,
          },
          freshness: [
            {
              source: 'OPENCELLID',
              data_freshness: 'DAILY',
              last_success_at: '2026-12-14T12:00:00Z',
              stale: false,
            },
          ],
        }),
      ),
      http.get('/api/v1/propagation/summary', () =>
        HttpResponse.json({
          source_key: 'NOAA_SWPC',
          generated_at: '2026-12-14T12:00:00Z',
          geomagnetic: {
            source_key: 'NOAA_SWPC',
            as_of: '2026-12-14T12:00:00Z',
            stale: false,
            kp_estimated: 5.33,
            kp_estimated_at: '2026-12-14T12:00:00Z',
            kp_3h: 4.67,
            kp_3h_valid_at: '2026-12-14T06:00:00Z',
          },
          scales: {
            source_key: 'NOAA_SWPC',
            as_of: '2026-12-14T12:00:00Z',
            stale: false,
            valid_on: '2026-12-14',
            lead_day: 0,
            r_scale: 0,
            r_text: 'none',
            s_scale: 0,
            s_text: 'none',
            g_scale: 0,
            g_text: 'none',
          },
          solar_wind: {
            source_key: 'NOAA_SWPC',
            as_of: '2026-12-14T12:00:00Z',
            stale: false,
            speed_kms: 558,
            density_pcm3: 6.4,
            bt_nt: 10,
            bz_nt: -5.2,
          },
          xray: {
            source_key: 'NOAA_SWPC',
            as_of: '2026-12-14T12:00:00Z',
            stale: false,
            class: 'B7.6',
            flux_wm2: 6e-7,
          },
          proton: {
            source_key: 'NOAA_SWPC',
            as_of: '2026-12-14T12:00:00Z',
            stale: false,
            ge10mev_pfu: 0.228,
          },
          drap: {
            source_key: 'NOAA_SWPC',
            as_of: '2026-12-14T12:00:00Z',
            stale: false,
            poland_haf_max_mhz: 12.5,
            poland_haf_mean_mhz: 7.5,
          },
          f107: {
            source_key: 'NOAA_SWPC',
            as_of: '2026-12-13T20:00:00Z',
            stale: false,
            sfu: 127,
          },
          alerts: {
            source_key: 'NOAA_SWPC',
            as_of: '2026-12-14T12:00:00Z',
            stale: false,
            alerts: [],
          },
        }),
      ),
      http.get('/api/v1/live/summary', () =>
        HttpResponse.json({
          repeaters: 4,
          sondes: 2,
          web_sdrs: 7,
          mesh_nodes: { total: 9, meshtastic: 5, meshcore: 4 },
          last_repeater_update: '2026-12-14T12:00:00Z',
          last_sonde_update: '2026-12-14T12:00:00Z',
          last_web_sdr_check: '2026-12-14T12:00:00Z',
        }),
      ),
      http.get('/api/v1/watchdogs/events', () =>
        HttpResponse.json({ items: [], total: 0, limit: 5, offset: 0 }),
      ),
      http.get('/api/v1/me/favorites', () =>
        HttpResponse.json({ items: [] }),
      ),
    )
  }

  it('renders the Pulpit dashboard at / without redirecting to /map', async () => {
    installDashboardHandlers()
    const { router } = renderApp({ route: '/', user: USER })

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Pulpit' }),
    ).toBeInTheDocument()
    expect(await screen.findByTestId('dashboard-kpi-stations')).toBeInTheDocument()
    expect(router.state.location.pathname).toBe('/')
    await waitFor(() => {
      expect(document.title).toBe('Pulpit — RF Platform')
    })
  })

  it('keeps /map rendering the map shell', async () => {
    const { router } = renderApp({ route: '/map', user: USER })

    expect(await screen.findByTestId('map-shell')).toBeInTheDocument()
    expect(router.state.location.pathname).toBe('/map')
    await waitFor(() => {
      expect(document.title).toBe('Mapa — RF Platform')
    })
  })
})

describe('app router alert stream bridge', () => {
  it('opens the SSE stream for a signed-in route and navigates on the toast action', async () => {
    FakeEventSource.reset()
    sonnerMocks.info.mockClear()
    vi.stubGlobal('EventSource', FakeEventSource)
    vi.stubEnv('VITE_FIXTURE_MODE', '')
    server.use(
      http.get('/api/v1/watchdogs', () =>
        HttpResponse.json({ items: [], total: 0, limit: 50, offset: 0 }),
      ),
      http.get('/api/v1/watchdogs/events', () =>
        HttpResponse.json({ items: [], total: 0, limit: 50, offset: 0 }),
      ),
    )

    try {
      const { router } = renderApp({
        route: '/nie-istnieje',
        user: USER,
      })

      expect(await screen.findByTestId('not-found')).toBeInTheDocument()
      await waitFor(() => {
        expect(FakeEventSource.instances).toHaveLength(1)
      })
      const source = FakeEventSource.instances[0]
      expect(source.url).toBe('/api/v1/events/stream')

      act(() => {
        source.emitOpen()
        source.emitAlert({
          id: 'alert-test',
          watchdog_id: 'watchdog-1',
          event_type: 'TEST',
          entity_type: 'TEST',
          entity_id: 'test',
          status: 'PENDING',
          title: 'Testowy alert watchdoga',
          created_at: '2026-12-18T01:02:03Z',
        })
      })

      expect(sonnerMocks.info).toHaveBeenCalledTimes(1)
      expect(sonnerMocks.info).toHaveBeenCalledWith(
        'Testowy alert watchdoga',
        expect.objectContaining({
          description: 'Test',
          action: expect.objectContaining({ label: 'Pokaż' }),
        }),
      )
      const [, toastOptions] = sonnerMocks.info.mock.calls[0]
      await act(async () => {
        toastOptions.action.onClick()
      })

      await waitFor(() => {
        expect(router.state.location.pathname).toBe('/watchdogs')
      })
      expect(FakeEventSource.instances).toHaveLength(1)
      expect(source.closed).toBe(false)
    } finally {
      vi.unstubAllGlobals()
      vi.unstubAllEnvs()
    }
  })
})

describe('app router metadata and 404', () => {
  it('renders /changelog in the content shell with the Co nowego title', async () => {
    const { router } = renderApp({ route: '/changelog', user: USER })

    expect(await screen.findByTestId('app-shell')).toBeInTheDocument()
    expect(
      await screen.findByRole('heading', { level: 1, name: 'Co nowego' }),
    ).toBeInTheDocument()
    expect(router.state.location.pathname).toBe('/changelog')
    await waitFor(() => {
      expect(document.title).toBe('Co nowego — RF Platform')
    })
  })

  it('updates document.title on navigation using route handles', async () => {
    const { router } = renderApp({ route: '/admin/users', user: USER })

    await screen.findByTestId('access-denied')
    await waitFor(() => {
      expect(document.title).toBe('Użytkownicy — RF Platform')
    })

    await act(async () => {
      await router.navigate('/admin/data-status')
    })

    await waitFor(() => {
      expect(document.title).toBe('Status danych — RF Platform')
    })
  })

  it('shows the Polish 404 page with a map link for an invalid route', async () => {
    renderApp({ route: '/nie-istnieje', user: ADMIN })

    const notFound = await screen.findByTestId('not-found')
    expect(notFound).toHaveTextContent('Nie znaleziono strony')
    expect(
      within(notFound).getByRole('heading', {
        level: 1,
        name: 'Nie znaleziono strony',
      }),
    ).toBeInTheDocument()
    expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1)
    expect(screen.getAllByRole('main')).toHaveLength(1)
    expect(
      within(notFound).getByRole('link', { name: 'Wróć do mapy' }),
    ).toHaveAttribute('href', '/map')
  })
})
