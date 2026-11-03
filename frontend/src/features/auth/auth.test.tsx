import { act, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { Route, Routes, useLocation } from 'react-router-dom'
import { afterEach, describe, expect, it } from 'vitest'

import { UNAUTHORIZED_EVENT } from '@/lib/api'
import { server } from '../../test/msw'
import { renderWithProviders } from '../../test/render'
import { ME_QUERY_KEY } from './AuthProvider'
import { ChangePasswordDialog } from './ChangePasswordDialog'
import { LoginPage } from './LoginPage'
import { ProtectedRoute } from './ProtectedRoute'
import { useAuth } from './useAuth'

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
        <Route element={<ProtectedRoute />}>
          <Route path="/map" element={<div>Mapa</div>} />
        </Route>
        <Route element={<ProtectedRoute adminOnly />}>
          <Route path="/admin/users" element={<div>Panel administratora</div>} />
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
})

describe('ProtectedRoute', () => {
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

  it('toggles password visibility', async () => {
    server.use(unauthorizedHandler())

    renderApp('/login')
    const user = userEvent.setup()
    const password = screen.getByLabelText('Hasło')

    expect(password).toHaveAttribute('type', 'password')
    await user.click(screen.getByRole('button', { name: 'Pokaż hasło' }))
    expect(password).toHaveAttribute('type', 'text')
    await user.click(screen.getByRole('button', { name: 'Ukryj hasło' }))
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

  it('does not submit when the new passwords differ', async () => {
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
    expect(requestCount).toBe(0)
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
      expect(unauthorizedEvents).toBe(0)
      expect(screen.getByRole('dialog')).toBeInTheDocument()
    } finally {
      window.removeEventListener(UNAUTHORIZED_EVENT, onUnauthorized)
    }
  })
})

describe('AuthProvider session cache', () => {
  const CACHED_KEYS = [
    ['stations', { q: 'alpha' }],
    ['scan', { lat: 52.2, lon: 21 }],
    ['admin', 'users'],
  ] as const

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

  it('clears cached app data on logout while keeping the auth state', async () => {
    const { queryClient } = renderWithProviders(<AuthProbe />)

    expect(await screen.findByText('tester')).toBeInTheDocument()
    seedSessionCache(queryClient)

    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Test logout' }))

    expect(await screen.findByText('anonymous')).toBeInTheDocument()
    expect(queryClient.getQueryData(ME_QUERY_KEY)).toBeNull()
    assertSessionCacheCleared(queryClient)
  })

  it('clears cached app data when the API reports a 401', async () => {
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
