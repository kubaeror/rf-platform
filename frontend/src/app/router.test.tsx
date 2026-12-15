import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { RouteErrorPage } from '@/app/RouteErrorPage'
import { RootErrorBoundary } from '@/app/RootErrorBoundary'
import { useUiStore } from '@/stores/ui'
import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type { AuthUser } from '@/types/api'

vi.mock('@/features/propagation/PropagationPage', () => ({
  PropagationPage: () => {
    throw new Error('wewnętrzny błąd renderowania')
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

beforeEach(() => {
  useUiStore.setState(useUiStore.getInitialState(), true)
})

afterEach(() => {
  document.title = 'RF Platform'
  window.history.replaceState(null, '', '/')
  vi.restoreAllMocks()
})

function ThrowingChild({ shouldThrow }: { shouldThrow: boolean }) {
  if (shouldThrow) {
    throw new Error('sekretny błąd providera')
  }

  return <div data-testid="recovered">Odzyskano widok</div>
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
    expect(screen.getAllByRole('main')).toHaveLength(1)
    expect(screen.getByRole('main')).toContainElement(errorPage)
    expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1)
    expect(
      within(errorPage).getByRole('heading', {
        level: 1,
        name: 'Nie udało się załadować strony',
      }),
    ).toBeInTheDocument()
  })

  it('RootErrorBoundary catches provider/render errors and can reset', () => {
    const consoleError = vi
      .spyOn(console, 'error')
      .mockImplementation(() => {})

    const { rerender } = render(
      <RootErrorBoundary>
        <ThrowingChild shouldThrow />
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
        <ThrowingChild shouldThrow={false} />
      </RootErrorBoundary>,
    )
    fireEvent.click(
      within(fallback).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(screen.getByTestId('recovered')).toBeInTheDocument()
    consoleError.mockRestore()
  })
})

describe('app router metadata and 404', () => {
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
