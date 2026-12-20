import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { UNAUTHORIZED_EVENT } from '@/lib/api'
import {
  getOfflineCacheStats,
  setOfflineCacheBackendForTests,
  writeCachedResponse,
} from '@/lib/offlineCache'
import { createMemoryOfflineCacheBackend } from '@/test/memoryOfflineCacheBackend'
import { server } from '../../test/msw'
import {
  getRenderedMapUi,
  renderWithProviders,
  resetRenderedMapUi,
} from '../../test/render'
import { AuthContext, ME_QUERY_KEY } from './AuthProvider'
import { ChangePasswordDialog } from './ChangePasswordDialog'
import { LoginPage } from './LoginPage'
import { RequireAdmin } from './RequireAdmin'
import { RequireAuth } from './RequireAuth'
import { useAuth } from './useAuth'

const pushMocks = vi.hoisted(() => ({
  unsubscribeFromPush: vi.fn(async () => undefined),
}))

vi.mock('@/features/push/push', async (importOriginal) => {
  const actual =
    await importOriginal<typeof import('@/features/push/push')>()
  return {
    ...actual,
    unsubscribeFromPush: pushMocks.unsubscribeFromPush,
  }
})

function LocationDisplay() {
  const location = useLocation()

  return (
    <div data-testid="location">{location.pathname + location.search}</div>
  )
}

function AuthProbe() {
  const { user, logout } = useAuth()

  return (
    <div>
      <span>{user?.username ?? 'anonymous'}</span>
      <button type="button" onClick={() => void logout()}>
        Test logout
      </button>
    </div>
  )
}


function meHandler(role: 'admin' | 'user') {
  return http.get('/api/v1/auth/me', () =>
    HttpResponse.json({
      user: { id: 'user-1', username: 'anna', role },
    }),
  )
}

function unauthorizedHandler() {
  return http.get('/api/v1/auth/me', () =>
    HttpResponse.json(
      { error: { code: 'unauthorized', message: 'authentication required' } },
      { status: 401 },
    ),
  )
}

function renderApp(route: string) {
  return renderWithProviders(
    <>
      <Routes>
        <Route path="/login" element={<LoginPage />} />
        <Route element={<RequireAuth />}>
          <Route path="/map" element={<div>Mapa</div>} />
          <Route element={<RequireAdmin />}>
            <Route
              path="/admin/users"
              element={<div>Panel administratora</div>}
            />
          </Route>
        </Route>
        <Route path="*" element={<div>Nie znaleziono strony</div>} />
      </Routes>
      <LocationDisplay />
    </>,
    { route },
  )
}

async function submitLogin(username: string, password: string) {
  const user = userEvent.setup()

  await user.type(screen.getByLabelText('Nazwa użytkownika'), username)
  await user.type(screen.getByLabelText('Hasło'), password)
  await user.click(screen.getByRole('button', { name: 'Zaloguj się' }))

  return user
}

afterEach(() => {
  document.cookie = 'rf_csrf=; Max-Age=0; path=/'
  window.localStorage.removeItem('ui-theme')
  window.history.replaceState(null, '', '/')
})

beforeEach(() => {
  pushMocks.unsubscribeFromPush.mockClear()
})

describe('route guards', () => {
  it('renders the protected child when /auth/me succeeds', async () => {
    server.use(meHandler('admin'))

    renderApp('/map')

    expect(await screen.findByText('Mapa')).toBeInTheDocument()
  })

  it('redirects to login with the encoded returnTo when /auth/me is 401', async () => {
    server.use(unauthorizedHandler())

    renderApp('/map?station=abc')

    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/login?returnTo=%2Fmap%3Fstation%3Dabc',
      )
    })
    expect(
      screen.getByRole('heading', { name: 'Zaloguj się' }),
    ).toBeInTheDocument()
  })

  it('shows the access-denied state for a non-admin on an admin-only route', async () => {
    server.use(meHandler('user'))

    renderApp('/admin/users')

    expect(await screen.findByTestId('access-denied')).toHaveTextContent(
      'Brak dostępu',
    )
    expect(screen.queryByText('Panel administratora')).not.toBeInTheDocument()
  })

  it('builds returnTo from the router location, not window.location', async () => {
    // The router is the single URL owner; a stale browser address bar must not
    // drop the deep link from the login return target.
    window.history.replaceState(null, '', '/map')
    const noop = async () => {}

    render(
      <MemoryRouter initialEntries={['/map?as_of=2026-09-30&station=stale']}>
        <AuthContext.Provider
          value={{
            user: null,
            isLoading: false,
            isError: false,
            isFetching: false,
            refetch: noop,
            login: noop,
            logout: noop,
          }}
        >
          <Routes>
            <Route path="/login" element={<LocationDisplay />} />
            <Route element={<RequireAuth />}>
              <Route path="/map" element={<div>Mapa</div>} />
            </Route>
          </Routes>
        </AuthContext.Provider>
      </MemoryRouter>,
    )

    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).toBe(
        '/login?returnTo=%2Fmap%3Fas_of%3D2026-09-30%26station%3Dstale',
      )
    })
  })
})

describe('LoginPage', () => {
  it('navigates to /map after a successful login', async () => {
    let authenticated = false

    server.use(
      http.get('/api/v1/auth/me', () =>
        authenticated
          ? HttpResponse.json({
              user: { id: 'user-1', username: 'anna', role: 'admin' },
            })
          : HttpResponse.json(
              {
                error: {
                  code: 'unauthorized',
                  message: 'authentication required',
                },
              },
              { status: 401 },
            ),
      ),
      http.post('/api/v1/auth/login', async ({ request }) => {
        const body = (await request.json()) as {
          username: string
          password: string
        }

        if (body.username === 'anna' && body.password === 'secret') {
          authenticated = true
          return HttpResponse.json({
            user: { username: 'anna', role: 'admin' },
          })
        }

        return HttpResponse.json(
          {
            error: {
              code: 'unauthorized',
              message: 'invalid username or password',
            },
          },
          { status: 401 },
        )
      }),
    )

    renderApp('/login')
    await submitLogin('anna', 'secret')

    expect(await screen.findByText('Mapa')).toBeInTheDocument()
  })

  it('shows the invalid-credentials message on 401', async () => {
    server.use(
      unauthorizedHandler(),
      http.post('/api/v1/auth/login', () =>
        HttpResponse.json(
          {
            error: {
              code: 'unauthorized',
              message: 'invalid username or password',
            },
          },
          { status: 401 },
        ),
      ),
    )

    renderApp('/login')
    await submitLogin('anna', 'wrong')

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Nieprawidłowa nazwa użytkownika lub hasło',
    )
  })

  it('shows a rate-limit message on 429', async () => {
    server.use(
      unauthorizedHandler(),
      http.post('/api/v1/auth/login', () =>
        HttpResponse.json(
          {
            error: {
              code: 'too_many_requests',
              message: 'too many login attempts',
            },
          },
          { status: 429 },
        ),
      ),
    )

    renderApp('/login')
    await submitLogin('anna', 'secret')

    expect(await screen.findByRole('alert')).toHaveTextContent(
      /zbyt wiele prób logowania/i,
    )
  })

  it('shows a mapped Polish message on 500 and never leaks backend English', async () => {
    server.use(
      unauthorizedHandler(),
      http.post('/api/v1/auth/login', () =>
        HttpResponse.json(
          {
            error: {
              code: 'internal_error',
              message: 'database connection exploded',
            },
          },
          { status: 500 },
        ),
      ),
    )

    renderApp('/login')
    await submitLogin('anna', 'secret')

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('database connection exploded')
  })

  it('shows a Polish network message instead of a raw fetch error', async () => {
    server.use(
      unauthorizedHandler(),
      http.post('/api/v1/auth/login', () => HttpResponse.error()),
    )

    renderApp('/login')
    await submitLogin('anna', 'secret')

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('Brak połączenia z serwerem')
    expect(alert).not.toHaveTextContent('Failed to fetch')
  })

  it('submits with Enter from the password field', async () => {
    let authenticated = false

    server.use(
      http.get('/api/v1/auth/me', () =>
        authenticated
          ? HttpResponse.json({
              user: { id: 'user-1', username: 'anna', role: 'admin' },
            })
          : HttpResponse.json(
              {
                error: {
                  code: 'unauthorized',
                  message: 'authentication required',
                },
              },
              { status: 401 },
            ),
      ),
      http.post('/api/v1/auth/login', () => {
        authenticated = true
        return HttpResponse.json({
          user: { username: 'anna', role: 'admin' },
        })
      }),
    )

    renderApp('/login')
    const user = userEvent.setup()

    await user.type(screen.getByLabelText('Nazwa użytkownika'), 'anna')
    await user.type(screen.getByLabelText('Hasło'), 'secret')
    await user.keyboard('{Enter}')

    expect(await screen.findByText('Mapa')).toBeInTheDocument()
  })

  it('shows a loading submit button and disables the form while login is pending', async () => {
    let release!: () => void
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })

    server.use(
      unauthorizedHandler(),
      http.post('/api/v1/auth/login', async () => {
        await pending
        return HttpResponse.json(
          {
            error: {
              code: 'unauthorized',
              message: 'invalid username or password',
            },
          },
          { status: 401 },
        )
      }),
    )

    renderApp('/login')
    const user = userEvent.setup()

    await user.type(screen.getByLabelText('Nazwa użytkownika'), 'anna')
    await user.type(screen.getByLabelText('Hasło'), 'wrong')
    await user.click(screen.getByRole('button', { name: 'Zaloguj się' }))

    const loadingButton = await screen.findByRole('button', {
      name: 'Logowanie…',
    })
    expect(loadingButton).toBeDisabled()
    expect(screen.getByLabelText('Nazwa użytkownika')).toBeDisabled()
    expect(screen.getByLabelText('Hasło')).toBeDisabled()

    await act(async () => {
      release()
    })

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Nieprawidłowa nazwa użytkownika lub hasło',
    )
  })

  it('renders a single main landmark, brand card, and accessible theme toggle', async () => {
    server.use(unauthorizedHandler())

    renderApp('/login')
    const user = userEvent.setup()

    const main = await screen.findByRole('main')
    expect(main).toHaveAttribute('data-testid', 'login-page')
    expect(
      within(main).getByRole('heading', { level: 1, name: 'Zaloguj się' }),
    ).toBeInTheDocument()
    expect(within(main).getAllByRole('heading', { level: 1 })).toHaveLength(1)
    expect(within(main).getByText('RF Platform')).toBeInTheDocument()

    const toggle = within(main).getByRole('button', {
      name: /Przełącz na (ciemny|jasny) motyw/,
    })
    expect(toggle).toBeVisible()
    await user.click(toggle)
    expect(
      within(main).getByRole('button', {
        name: /Przełącz na (ciemny|jasny) motyw/,
      }),
    ).toBeVisible()
  })

  it('toggles password visibility with a coarse-pointer 44px button', async () => {
    server.use(unauthorizedHandler())

    renderApp('/login')
    const user = userEvent.setup()
    const password = screen.getByLabelText('Hasło')
    const showButton = screen.getByRole('button', { name: 'Pokaż hasło' })

    expect(password).toHaveAttribute('type', 'password')
    expect(showButton).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
    await user.click(showButton)
    expect(password).toHaveAttribute('type', 'text')
    const hideButton = screen.getByRole('button', { name: 'Ukryj hasło' })
    expect(hideButton).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
    await user.click(hideButton)
    expect(password).toHaveAttribute('type', 'password')
  })

  it.each([
    ['/%5Cevil.com'],
    ['/%5C%5Cevil.com'],
    ['//evil.com'],
    ['https%3A%2F%2Fevil.com'],
  ])('falls back to /map for an unsafe returnTo=%s', async (returnTo) => {
    server.use(meHandler('admin'))

    renderApp(`/login?returnTo=${returnTo}`)

    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).toBe('/map')
    })
  })

  it('keeps a valid same-origin deep link in returnTo', async () => {
    server.use(meHandler('admin'))

    renderApp('/login?returnTo=/map?station=abc')

    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).toBe(
        '/map?station=abc',
      )
    })
  })
})

describe('ChangePasswordDialog', () => {
  it('sends the current and new password with the CSRF header', async () => {
    document.cookie = 'rf_csrf=csrf-123'
    let captured: Request | null = null

    server.use(
      http.post('/api/v1/auth/change-password', ({ request }) => {
        captured = request.clone()
        return new HttpResponse(null, { status: 204 })
      }),
    )

    renderWithProviders(<ChangePasswordDialog />)
    const user = userEvent.setup()

    await user.click(screen.getByRole('button', { name: 'Zmień hasło' }))
    await user.type(screen.getByLabelText('Obecne hasło'), 'old-pass')
    await user.type(screen.getByLabelText('Nowe hasło'), 'new-pass')
    await user.type(screen.getByLabelText('Potwierdź nowe hasło'), 'new-pass')
    await user.click(
      screen.getByRole('button', { name: 'Zapisz nowe hasło' }),
    )

    await waitFor(() => {
      expect(captured).not.toBeNull()
    })

    expect(captured!.headers.get('x-csrf-token')).toBe('csrf-123')
    expect(await captured!.json()).toEqual({
      current_password: 'old-pass',
      new_password: 'new-pass',
    })
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
  })

  it('does not submit when the new passwords differ and links the field error', async () => {
    let requestCount = 0

    server.use(
      http.post('/api/v1/auth/change-password', () => {
        requestCount += 1
        return new HttpResponse(null, { status: 204 })
      }),
    )

    renderWithProviders(<ChangePasswordDialog />)
    const user = userEvent.setup()

    await user.click(screen.getByRole('button', { name: 'Zmień hasło' }))
    await user.type(screen.getByLabelText('Obecne hasło'), 'old-pass')
    await user.type(screen.getByLabelText('Nowe hasło'), 'new-pass')
    await user.type(screen.getByLabelText('Potwierdź nowe hasło'), 'other-pass')
    await user.click(
      screen.getByRole('button', { name: 'Zapisz nowe hasło' }),
    )

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Nowe hasła nie są takie same',
    )
    const confirm = screen.getByLabelText('Potwierdź nowe hasło')
    expect(confirm).toHaveAttribute('aria-invalid', 'true')
    expect(confirm).toHaveAttribute(
      'aria-describedby',
      'change-confirm-password-error',
    )
    await waitFor(() => {
      expect(confirm).toHaveFocus()
    })
    expect(requestCount).toBe(0)
  })

  it('shows field-level errors and focuses the first missing password field', async () => {
    renderWithProviders(<ChangePasswordDialog />)
    const user = userEvent.setup()

    await user.click(screen.getByRole('button', { name: 'Zmień hasło' }))
    await user.click(
      screen.getByRole('button', { name: 'Zapisz nowe hasło' }),
    )

    const current = screen.getByLabelText('Obecne hasło')
    const next = screen.getByLabelText('Nowe hasło')
    const confirm = screen.getByLabelText('Potwierdź nowe hasło')
    expect(current).toHaveAttribute('aria-invalid', 'true')
    expect(next).toHaveAttribute('aria-invalid', 'true')
    expect(confirm).toHaveAttribute('aria-invalid', 'true')
    expect(current).toHaveAttribute(
      'aria-describedby',
      'change-current-password-error',
    )
    expect(screen.getByText('Podaj obecne hasło.')).toBeInTheDocument()
    expect(screen.getByText('Podaj nowe hasło.')).toBeInTheDocument()
    expect(screen.getByText('Potwierdź nowe hasło.')).toBeInTheDocument()
    await waitFor(() => {
      expect(current).toHaveFocus()
    })
  })

  it('submits with Enter and shows a loading state while saving', async () => {
    let captured: Request | null = null
    let release!: () => void
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })

    server.use(
      http.post('/api/v1/auth/change-password', async ({ request }) => {
        captured = request.clone()
        await pending
        return new HttpResponse(null, { status: 204 })
      }),
    )

    renderWithProviders(<ChangePasswordDialog />)
    const user = userEvent.setup()

    await user.click(screen.getByRole('button', { name: 'Zmień hasło' }))
    await user.type(screen.getByLabelText('Obecne hasło'), 'old-pass')
    await user.type(screen.getByLabelText('Nowe hasło'), 'new-pass')
    await user.type(screen.getByLabelText('Potwierdź nowe hasło'), 'new-pass')
    await user.keyboard('{Enter}')

    const loading = await screen.findByRole('button', {
      name: 'Zapisywanie…',
    })
    expect(loading).toBeDisabled()
    expect(screen.getByLabelText('Obecne hasło')).toBeDisabled()
    await waitFor(() => {
      expect(captured).not.toBeNull()
    })

    await act(async () => {
      release()
    })

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(await captured!.json()).toEqual({
      current_password: 'old-pass',
      new_password: 'new-pass',
    })
  })

  it('shows the current-password error and stays open when the API returns 422', async () => {
    let unauthorizedEvents = 0
    const onUnauthorized = () => {
      unauthorizedEvents += 1
    }
    window.addEventListener(UNAUTHORIZED_EVENT, onUnauthorized)

    try {
      server.use(
        http.post('/api/v1/auth/change-password', () =>
          HttpResponse.json(
            {
              error: {
                code: 'unprocessable',
                message: 'current password is incorrect',
              },
            },
            { status: 422 },
          ),
        ),
      )

      renderWithProviders(<ChangePasswordDialog />)
      const user = userEvent.setup()

      await user.click(screen.getByRole('button', { name: 'Zmień hasło' }))
      await user.type(screen.getByLabelText('Obecne hasło'), 'wrong-pass')
      await user.type(screen.getByLabelText('Nowe hasło'), 'new-pass')
      await user.type(screen.getByLabelText('Potwierdź nowe hasło'), 'new-pass')
      await user.click(
        screen.getByRole('button', { name: 'Zapisz nowe hasło' }),
      )

      expect(await screen.findByRole('alert')).toHaveTextContent(
        'Obecne hasło jest nieprawidłowe',
      )
      const current = screen.getByLabelText('Obecne hasło')
      expect(current).toHaveAttribute('aria-invalid', 'true')
      expect(current).toHaveAttribute(
        'aria-describedby',
        'change-current-password-error',
      )
      await waitFor(() => {
        expect(current).toHaveFocus()
      })
      expect(screen.queryByText('current password is incorrect')).not.toBeInTheDocument()
      expect(unauthorizedEvents).toBe(0)
      expect(screen.getByRole('dialog')).toBeInTheDocument()
    } finally {
      window.removeEventListener(UNAUTHORIZED_EVENT, onUnauthorized)
    }
  })

  it('maps a 400 change-password failure to the new-password field and focuses it', async () => {
    server.use(
      http.post('/api/v1/auth/change-password', () =>
        HttpResponse.json(
          {
            error: {
              code: 'weak_password',
              message: 'new password does not meet requirements',
            },
          },
          { status: 400 },
        ),
      ),
    )

    renderWithProviders(<ChangePasswordDialog />)
    const user = userEvent.setup()

    await user.click(screen.getByRole('button', { name: 'Zmień hasło' }))
    await user.type(screen.getByLabelText('Obecne hasło'), 'old-pass')
    await user.type(screen.getByLabelText('Nowe hasło'), 'new-pass')
    await user.type(screen.getByLabelText('Potwierdź nowe hasło'), 'new-pass')
    await user.click(
      screen.getByRole('button', { name: 'Zapisz nowe hasło' }),
    )

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('Nowe hasło nie spełnia wymagań')
    expect(alert).not.toHaveTextContent(
      'new password does not meet requirements',
    )

    const next = screen.getByLabelText('Nowe hasło')
    const confirm = screen.getByLabelText('Potwierdź nowe hasło')
    const current = screen.getByLabelText('Obecne hasło')
    expect(next).toHaveAttribute('aria-invalid', 'true')
    expect(next).toHaveAttribute('aria-required', 'true')
    expect(next).toHaveAttribute(
      'aria-describedby',
      'change-new-password-error',
    )
    expect(current).not.toHaveAttribute('aria-invalid')
    expect(confirm).not.toHaveAttribute('aria-invalid')
    expect(screen.queryByText(/Obecne hasło jest nieprawidłowe/)).not.toBeInTheDocument()
    await waitFor(() => {
      expect(next).toHaveFocus()
    })
    expect(screen.getByRole('dialog')).toBeInTheDocument()
  })

  it('maps a 500 change-password failure to Polish without raw backend English', async () => {
    server.use(
      http.post('/api/v1/auth/change-password', () =>
        HttpResponse.json(
          {
            error: {
              code: 'internal_error',
              message: 'password backend exploded',
            },
          },
          { status: 500 },
        ),
      ),
    )

    renderWithProviders(<ChangePasswordDialog />)
    const user = userEvent.setup()

    await user.click(screen.getByRole('button', { name: 'Zmień hasło' }))
    await user.type(screen.getByLabelText('Obecne hasło'), 'old-pass')
    await user.type(screen.getByLabelText('Nowe hasło'), 'new-pass')
    await user.type(screen.getByLabelText('Potwierdź nowe hasło'), 'new-pass')
    await user.click(
      screen.getByRole('button', { name: 'Zapisz nowe hasło' }),
    )

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('password backend exploded')
    expect(screen.getByRole('dialog')).toBeInTheDocument()
  })
})

describe('AuthProvider session cache', () => {
  const CACHED_KEYS = [
    ['stations', { q: 'alpha' }],
    ['scan', { lat: 52.2, lon: 21 }],
    ['admin', 'users'],
    ['me', 'map-views'],
    ['me', 'favorites', 'all'],
    ['me', 'favorites', 'STATION'],
    ['me', 'preferences'],
  ] as const

  const SEEDED_FILTERS = {
    kinds: ['repeater'],
    statuses: ['active'],
    sourceTypes: ['community'],
    showStations: false,
    showLinks: false,
    showNetworkSites: false,
    showNetworkCities: false,
    showNetworkCityBoundaries: false,
    showNetworkFacilities: false,
    showNetworkIxps: false,
    showFiberRoutes: false,
    showSubmarineCables: false,
    showSubmarineLandings: false,
    showNetworkPerformance: false,
    showNetworkCoverage: false,
    showNetworkAsnPresence: false,
    showNetworkOutageEvents: false,
    showPathHighlight: false,
    showLiveRepeaters: false,
    showSondes: false,
    showAprs: false,
    showMesh: false,
    showMeshtastic: true,
    showMeshcore: true,
    showWebSdrs: false,
    showHotspots: false,
    showBroadband: false,
    showOsm: false,
    showAirports: false,
    showNavaids: false,
    showAirspaces: false,
    showLorawanGateways: false,
    showDrapHaf: false,
    showAirQuality: false,
    showBroadcastSites: false,
    showBroadcastDvbSites: false,
    showAmateurNodes: false,
    showMaritimeZones: false,
    showMaritimePorts: false,
    showMaritimeFeatures: false,
    showMaritimeBathymetry: false,
    showSeabedHabitats: false,
    showHumanActivities: false,
    showAtlasProbes: false,
    showCellSites: false,
    showBtsSites: true,
    showBtsClusters: false,
    showBtsHeatmap: false,
    showSatellitePositions: false,
    showMaidenheadGrid: false,
    showLabels: false,
  }

  const SEEDED_MAP_VIEW = {
    lat: 50.0614,
    lon: 19.9366,
    zoom: 12,
    bbox: '19.8,50.0,20.1,50.1',
  }

  beforeEach(() => {
    resetRenderedMapUi()
    window.history.replaceState(null, '', '/')
  })

  function seedSessionCache(
    queryClient: ReturnType<typeof renderWithProviders>['queryClient'],
  ) {
    for (const key of CACHED_KEYS) {
      queryClient.setQueryData([...key], { items: ['old-session'] })
    }
  }

  function assertSessionCacheCleared(
    queryClient: ReturnType<typeof renderWithProviders>['queryClient'],
  ) {
    for (const key of CACHED_KEYS) {
      expect(queryClient.getQueryData([...key])).toBeUndefined()
    }
  }

  function seedUiState() {
    return {
      asOf: '2026-01-02T03:04:05.000Z',
      panel: 'scanner' as const,
      panelOpen: true,
      selectedStationId: 'station-selected',
      liveSelection: { kind: 'repeater' as const, id: 'repeater-1' },
      selectedBtsSiteKey: 'uke:63003583b7e061f6',
      filters: SEEDED_FILTERS,
      mapView: SEEDED_MAP_VIEW,
      scanPoint: { lat: 52.2297, lon: 21.0122 },
      scanRadiusKm: 120,
      losTarget: { lat: 50.0647, lon: 19.945 },
      losStationId: 'station-los',
      losChannelKey: 'channel-1',
      losLine: {
        from: { lat: 52.2297, lon: 21.0122 },
        to: { lat: 50.0647, lon: 19.945 },
        clear: true,
      },
      mapTool: 'los' as const,
      searchFocusNonce: 4,
      layersOpen: true,
    }
  }

  it('login_does_not_reset_ui_state', async () => {
    let authenticated = false

    server.use(
      http.get('/api/v1/auth/me', () =>
        authenticated
          ? HttpResponse.json({
              user: { id: 'user-1', username: 'anna', role: 'admin' },
            })
          : HttpResponse.json(
              {
                error: {
                  code: 'unauthorized',
                  message: 'authentication required',
                },
              },
              { status: 401 },
            ),
      ),
      http.post('/api/v1/auth/login', () => {
        authenticated = true
        return HttpResponse.json({
          user: { username: 'anna', role: 'admin' },
        })
      }),
    )

    const seeded = seedUiState()
    const { queryClient } = renderWithProviders(
      <>
        <Routes>
          <Route path="/login" element={<LoginPage />} />
          <Route element={<RequireAuth />}>
            <Route path="/map" element={<div>Mapa</div>} />
          </Route>
        </Routes>
        <LocationDisplay />
      </>,
      { route: '/login', mapUi: seeded },
    )
    // Let the initial 401 fully settle (not just its unauthorized event)
    // before logging in; otherwise its rejection can race the post-login
    // refetch and clear the user again.
    await waitFor(() => {
      const state = queryClient.getQueryState(ME_QUERY_KEY)
      expect(state?.fetchStatus).toBe('idle')
      expect(queryClient.getQueryData(ME_QUERY_KEY)).toBeNull()
    })
    await screen.findByRole('heading', { name: 'Zaloguj się' })

    await submitLogin('anna', 'secret')

    // Query fresh inside waitFor: the route transition replaces the node, so a
    // captured element from findByText can be detached by assertion time.
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent('/map')
      expect(screen.getByText('Mapa')).toBeInTheDocument()
    })

    const state = getRenderedMapUi()

    expect(state.asOf).toBe(seeded.asOf)
    expect(state.panel).toBe(seeded.panel)
    expect(state.panelOpen).toBe(seeded.panelOpen)
    expect(state.selectedStationId).toBe(seeded.selectedStationId)
    expect(state.liveSelection).toEqual(seeded.liveSelection)
    expect(state.filters).toEqual(seeded.filters)
    expect(state.mapView).toEqual(seeded.mapView)
    expect(state.scanPoint).toEqual(seeded.scanPoint)
    expect(state.scanRadiusKm).toBe(seeded.scanRadiusKm)
    expect(state.losTarget).toEqual(seeded.losTarget)
    expect(state.losStationId).toBe(seeded.losStationId)
    expect(state.losChannelKey).toBe(seeded.losChannelKey)
    expect(state.losLine).toEqual(seeded.losLine)
    expect(state.mapTool).toBe(seeded.mapTool)
    expect(state.searchFocusNonce).toBe(seeded.searchFocusNonce)
    expect(state.layersOpen).toBe(seeded.layersOpen)
    expect(state.filters).toEqual(SEEDED_FILTERS)
    expect(state.mapView).toEqual(SEEDED_MAP_VIEW)
  })

  it('logout_clears_query_cache_and_session_owned_url_state', async () => {
    const { queryClient } = renderWithProviders(<AuthProbe />)

    expect(await screen.findByText('tester')).toBeInTheDocument()
    seedSessionCache(queryClient)

    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Test logout' }))

    expect(await screen.findByText('anonymous')).toBeInTheDocument()
    expect(queryClient.getQueryData(ME_QUERY_KEY)).toBeNull()
    assertSessionCacheCleared(queryClient)
  })

  it('logout_clears_deep_link_params_and_login_does_not_restore_them', async () => {
    server.use(meHandler('admin'))
    const route =
      '/map?as_of=2026-09-30&station=station-1&bts=uke%3A63003583b7e061f6&site=cell%3A123&panel=los&lat=50.1&lon=19.9&z=9&layers=stations&keep=1'

    renderWithProviders(
      <>
        <Routes>
          <Route path="/login" element={<LoginPage />} />
          <Route element={<RequireAuth />}>
            <Route path="/map" element={<AuthProbe />} />
          </Route>
        </Routes>
        <LocationDisplay />
      </>,
      { route },
    )

    expect(await screen.findByText('anna')).toBeInTheDocument()

    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Test logout' }))

    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).toMatch(
        /^\/login\?returnTo=/,
      )
    })

    const locationText = screen.getByTestId('location').textContent ?? ''
    const returnTo = decodeURIComponent(
      new URLSearchParams(locationText.split('?')[1]).get('returnTo') ?? '',
    )
    const returnToParams = new URLSearchParams(returnTo.split('?')[1] ?? '')

    for (const key of [
      'station',
      'live',
      'bts',
      'site',
      'panel',
      'lat',
      'lon',
      'z',
      'layers',
    ]) {
      expect(returnToParams.has(key)).toBe(false)
    }
    expect(returnToParams.get('as_of')).toBe('2026-09-30')
    expect(returnToParams.get('keep')).toBe('1')

    await submitLogin('anna', 'secret')

    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).not.toContain(
        '/login',
      )
    })

    expect(screen.getByTestId('location').textContent).toBe(
      '/map?as_of=2026-09-30&keep=1',
    )
  })

  it('logout_uses_the_router_location_without_writing_window_history', async () => {
    server.use(meHandler('admin'))
    const route = '/map?as_of=2026-09-30&station=station-1&lat=50.1&lon=19.9&z=9&layers=stations'
    window.history.replaceState(null, '', route)

    const replaceSpy = vi.spyOn(window.history, 'replaceState')

    renderWithProviders(
      <>
        <Routes>
          <Route path="/login" element={<LoginPage />} />
          <Route element={<RequireAuth />}>
            <Route path="/map" element={<AuthProbe />} />
          </Route>
        </Routes>
        <LocationDisplay />
      </>,
      { route },
    )

    expect(await screen.findByText('anna')).toBeInTheDocument()

    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Test logout' }))

    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).toMatch(
        /^\/login\?returnTo=/,
      )
    })

    const locationText = screen.getByTestId('location').textContent ?? ''
    const returnTo = decodeURIComponent(
      new URLSearchParams(locationText.split('?')[1]).get('returnTo') ?? '',
    )
    const returnToParams = new URLSearchParams(returnTo.split('?')[1] ?? '')

    expect(returnToParams.get('as_of')).toBe('2026-09-30')
    for (const key of ['station', 'live', 'panel', 'lat', 'lon', 'z', 'layers']) {
      expect(returnToParams.has(key)).toBe(false)
    }
    expect(replaceSpy).not.toHaveBeenCalled()
  })

  it('preserves_as_of_when_only_time_is_in_the_router_url', async () => {
    server.use(meHandler('admin'))
    const route = '/map?as_of=2026-09-30'

    renderWithProviders(
      <>
        <Routes>
          <Route path="/login" element={<LoginPage />} />
          <Route element={<RequireAuth />}>
            <Route path="/map" element={<AuthProbe />} />
          </Route>
        </Routes>
        <LocationDisplay />
      </>,
      { route },
    )

    expect(await screen.findByText('anna')).toBeInTheDocument()

    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Test logout' }))

    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).toMatch(
        /^\/login\?returnTo=/,
      )
    })

    const locationText = screen.getByTestId('location').textContent ?? ''
    const returnTo = decodeURIComponent(
      new URLSearchParams(locationText.split('?')[1]).get('returnTo') ?? '',
    )
    const returnToParams = new URLSearchParams(returnTo.split('?')[1] ?? '')

    expect(returnToParams.get('as_of')).toBe('2026-09-30')
    for (const key of ['station', 'live', 'panel', 'lat', 'lon', 'z']) {
      expect(returnToParams.has(key)).toBe(false)
    }
  })

  it('unauthorized_clears_session_cache_and_auth_state', async () => {
    const { queryClient } = renderWithProviders(<AuthProbe />)

    expect(await screen.findByText('tester')).toBeInTheDocument()
    seedSessionCache(queryClient)

    act(() => {
      window.dispatchEvent(new Event(UNAUTHORIZED_EVENT))
    })

    expect(await screen.findByText('anonymous')).toBeInTheDocument()
    expect(queryClient.getQueryData(ME_QUERY_KEY)).toBeNull()
    assertSessionCacheCleared(queryClient)
  })
})

describe('AuthProvider browser push cleanup', () => {
  it('unsubscribes browser push on this device before explicit logout', async () => {
    const events: string[] = []
    pushMocks.unsubscribeFromPush.mockImplementationOnce(async () => {
      events.push('unsubscribe')
    })
    let logoutCalls = 0
    server.use(
      http.post('/api/v1/auth/logout', () => {
        logoutCalls += 1
        events.push('logout')
        return new HttpResponse(null, { status: 204 })
      }),
    )

    const { queryClient } = renderWithProviders(<AuthProbe />)
    expect(await screen.findByText('tester')).toBeInTheDocument()
    seedSessionCacheForCleanup(queryClient)

    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Test logout' }))

    expect(await screen.findByText('anonymous')).toBeInTheDocument()
    expect(pushMocks.unsubscribeFromPush).toHaveBeenCalledWith({
      deleteServer: true,
    })
    expect(logoutCalls).toBe(1)
    expect(events).toEqual(['unsubscribe', 'logout'])
    expect(
      queryClient.getQueryData(['me', 'favorites', 'all']),
    ).toBeUndefined()
  })

  it('does not block logout when browser push cleanup fails', async () => {
    pushMocks.unsubscribeFromPush.mockRejectedValueOnce(
      new Error('push unavailable'),
    )
    let logoutCalls = 0
    server.use(
      http.post('/api/v1/auth/logout', () => {
        logoutCalls += 1
        return new HttpResponse(null, { status: 204 })
      }),
    )

    const { queryClient } = renderWithProviders(<AuthProbe />)
    expect(await screen.findByText('tester')).toBeInTheDocument()
    seedSessionCacheForCleanup(queryClient)

    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Test logout' }))

    expect(await screen.findByText('anonymous')).toBeInTheDocument()
    expect(logoutCalls).toBe(1)
    expect(queryClient.getQueryData(ME_QUERY_KEY)).toBeNull()
    expect(
      queryClient.getQueryData(['me', 'favorites', 'all']),
    ).toBeUndefined()
  })

  it('unsubscribes only locally when a session expires with UNAUTHORIZED_EVENT', async () => {
    const { queryClient } = renderWithProviders(<AuthProbe />)
    expect(await screen.findByText('tester')).toBeInTheDocument()
    seedSessionCacheForCleanup(queryClient)

    act(() => {
      window.dispatchEvent(new Event(UNAUTHORIZED_EVENT))
    })

    expect(await screen.findByText('anonymous')).toBeInTheDocument()
    await waitFor(() => {
      expect(pushMocks.unsubscribeFromPush).toHaveBeenCalledWith({
        deleteServer: false,
      })
    })
    expect(pushMocks.unsubscribeFromPush).not.toHaveBeenCalledWith({
      deleteServer: true,
    })
    expect(
      queryClient.getQueryData(['me', 'favorites', 'all']),
    ).toBeUndefined()
  })
})

describe('AuthProvider local offline cache cleanup', () => {
  beforeEach(() => {
    setOfflineCacheBackendForTests(createMemoryOfflineCacheBackend())
  })

  afterEach(() => {
    setOfflineCacheBackendForTests(null)
  })

  async function seedOfflineCache() {
    await writeCachedResponse(
      '/api/v1/stations',
      { path: '/api/v1/stations', url: '/api/v1/stations' },
      { items: [{ id: 'station-1' }] },
    )
    expect(await getOfflineCacheStats()).toMatchObject({ entries: 1 })
  }

  it('clears the local offline cache on explicit logout and still cleans browser push', async () => {
    server.use(
      http.post('/api/v1/auth/logout', () => new HttpResponse(null, { status: 204 })),
    )
    const { queryClient } = renderWithProviders(<AuthProbe />)
    expect(await screen.findByText('tester')).toBeInTheDocument()
    seedSessionCacheForCleanup(queryClient)
    await seedOfflineCache()

    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Test logout' }))

    expect(await screen.findByText('anonymous')).toBeInTheDocument()
    await waitFor(async () => {
      expect(await getOfflineCacheStats()).toEqual({
        supported: true,
        entries: 0,
        bytes: 0,
      })
    })
    expect(pushMocks.unsubscribeFromPush).toHaveBeenCalledWith({
      deleteServer: true,
    })
    expect(
      queryClient.getQueryData(['stations', { q: 'alpha' }]),
    ).toBeUndefined()
  })

  it('clears the local offline cache on UNAUTHORIZED_EVENT and still unsubscribes push locally', async () => {
    renderWithProviders(<AuthProbe />)
    expect(await screen.findByText('tester')).toBeInTheDocument()
    await seedOfflineCache()

    act(() => {
      window.dispatchEvent(new Event(UNAUTHORIZED_EVENT))
    })

    expect(await screen.findByText('anonymous')).toBeInTheDocument()
    await waitFor(async () => {
      expect(await getOfflineCacheStats()).toEqual({
        supported: true,
        entries: 0,
        bytes: 0,
      })
    })
    await waitFor(() => {
      expect(pushMocks.unsubscribeFromPush).toHaveBeenCalledWith({
        deleteServer: false,
      })
    })
  })
})

function seedSessionCacheForCleanup(
  queryClient: ReturnType<typeof renderWithProviders>['queryClient'],
) {
  queryClient.setQueryData(['me', 'favorites', 'all'], { items: ['old'] })
  queryClient.setQueryData(['stations', { q: 'alpha' }], { items: ['old'] })
}
