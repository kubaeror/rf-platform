import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { Route, Routes } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { RequireAdmin } from '@/features/auth/RequireAdmin'
import { RequireAuth } from '@/features/auth/RequireAuth'
import { AlertEventsPage as AdminAlertEventsPage } from '@/features/admin/alerts/AlertEventsPage'
import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type { AlertEventSummary, Role } from '@/types/api'

const requests: URL[] = []

beforeAll(() => {
  // Radix Select uses pointer-capture and scroll APIs that jsdom does not
  // implement.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  requests.length = 0
})

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

function makeAlert(
  overrides: Partial<AlertEventSummary> = {},
): AlertEventSummary {
  return {
    id: 'alert-1',
    watchdog_id: 'watchdog-1',
    user_id: 'user-1',
    event_type: 'STATION_NEW',
    entity_type: 'STATION',
    entity_id: 'station-1',
    title: 'Nowa stacja SP1ABC',
    body: 'Stacja SP1ABC została dodana.',
    status: 'PENDING',
    attempts: 0,
    sent_at: null,
    error: null,
    created_at: '2026-11-02T12:00:00Z',
    ...overrides,
  }
}

function meHandler(role: Role) {
  return http.get('/api/v1/auth/me', () =>
    HttpResponse.json({
      user: { id: 'admin-1', username: 'admin', role },
    }),
  )
}

function alertsHandler(alerts: AlertEventSummary[]) {
  return http.get('/api/v1/admin/alert-events', ({ request }) => {
    const url = new URL(request.url)
    requests.push(url)

    const status = url.searchParams.get('status')
    const filtered = status
      ? alerts.filter((alert) => alert.status === status)
      : alerts

    return HttpResponse.json({
      items: filtered,
      total: filtered.length,
      limit: Number(url.searchParams.get('limit') ?? 20),
      offset: Number(url.searchParams.get('offset') ?? 0),
    })
  })
}

function renderPage(route = '/admin/alerts') {
  return renderWithProviders(
    <Routes>
      <Route element={<RequireAuth />}>
        <Route element={<RequireAdmin />}>
          <Route path="*" element={<AdminAlertEventsPage />} />
        </Route>
      </Route>
    </Routes>,
    { route },
  )
}

function installMobileMatchMedia() {
  const mediaQuery = {
    matches: true,
    media: '(max-width: 767px)',
    onchange: null,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    addListener: vi.fn(),
    removeListener: vi.fn(),
    dispatchEvent: vi.fn(() => false),
  }
  vi.stubGlobal('matchMedia', vi.fn(() => mediaQuery))
}

async function chooseStatus(
  user: ReturnType<typeof userEvent.setup>,
  status: string,
) {
  await user.click(screen.getByRole('combobox', { name: 'Status' }))
  await user.click(await screen.findByRole('option', { name: status }))
}

/**
 * The refetch interval is faked, so Testing Library's `waitFor` cannot poll
 * with its own (also faked) interval. Poll with a real timeout instead.
 */
async function waitForRequestCount(expected: number) {
  const deadline = Date.now() + 2_000

  while (requests.length < expected && Date.now() < deadline) {
    await new Promise((resolve) => setTimeout(resolve, 10))
  }

  expect(requests.length).toBe(expected)
}

describe('AdminAlertEventsPage', () => {
  it('shows the alert delivery table to an admin', async () => {
    server.use(
      alertsHandler([
        makeAlert(),
        makeAlert({
          id: 'alert-2',
          event_type: 'TEST',
          entity_type: 'TEST',
          entity_id: 'watchdog-1',
          title: 'Testowy alert watchdoga',
          status: 'FAILED',
          attempts: 3,
          error: 'Discord zwrócił 500',
          created_at: '2026-11-02T11:00:00Z',
        }),
      ]),
    )

    renderPage()

    expect(
      await screen.findByRole('heading', { name: 'Alerty' }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(
        'Kolejka dostarczania alertów odświeżana co 15 sekund. Widok tylko do odczytu.',
      ),
    ).toBeInTheDocument()
    expect(await screen.findByTestId('alert-events-table')).toBeInTheDocument()

    for (const column of [
      'Czas',
      'Zdarzenie',
      'Tytuł',
      'Status',
      'Próby',
      'Błąd',
    ]) {
      expect(
        screen.getByRole('columnheader', { name: column }),
      ).toBeInTheDocument()
    }

    const rows = screen.getAllByTestId('alert-event-row')
    expect(rows).toHaveLength(2)

    const pending = rows[0]
    expect(within(pending).getByText(/02\.11\.2026/)).toBeInTheDocument()
    expect(within(pending).getByText('Nowa stacja')).toBeInTheDocument()
    expect(
      within(pending).getByText('Nowa stacja SP1ABC'),
    ).toBeInTheDocument()
    expect(within(pending).getByText('Oczekuje')).toBeInTheDocument()
    expect(within(pending).getByText('0')).toBeInTheDocument()
    expect(within(pending).getByText('—')).toBeInTheDocument()

    const failed = rows[1]
    expect(within(failed).getByText('Test')).toBeInTheDocument()
    expect(within(failed).getByText('Błąd')).toBeInTheDocument()
    expect(within(failed).getByText('3')).toBeInTheDocument()
    expect(within(failed).getByText('Discord zwrócił 500')).toBeInTheDocument()
  })

  it('sends the status filter to the alert-events endpoint', async () => {
    const user = userEvent.setup()
    server.use(
      meHandler('admin'),
      alertsHandler([
        makeAlert(),
        makeAlert({
          id: 'alert-2',
          event_type: 'TEST',
          title: 'Testowy alert watchdoga',
          status: 'SENT',
          attempts: 1,
          sent_at: '2026-11-02T12:01:00Z',
          created_at: '2026-11-02T11:00:00Z',
        }),
      ]),
    )

    renderPage()

    expect(await screen.findAllByTestId('alert-event-row')).toHaveLength(2)

    await chooseStatus(user, 'Wysłany')

    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('status')).toBe('SENT')
    })
    await waitFor(() => {
      expect(screen.getAllByTestId('alert-event-row')).toHaveLength(1)
    })
    expect(
      within(screen.getByTestId('alert-event-row')).getByText('Wysłany'),
    ).toBeInTheDocument()
    expect(
      screen.queryByText('Nowa stacja SP1ABC'),
    ).not.toBeInTheDocument()
  })

  it('shows access denied to a normal user', async () => {
    server.use(meHandler('user'), alertsHandler([makeAlert()]))

    renderPage()

    expect(await screen.findByTestId('access-denied')).toHaveTextContent(
      'Brak dostępu',
    )
    expect(screen.queryByTestId('alert-events-table')).not.toBeInTheDocument()
    expect(requests).toHaveLength(0)
  })

  it('refetches every 15 seconds', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
    server.use(alertsHandler([makeAlert()]))

    renderPage()

    expect(await screen.findByText('Nowa stacja SP1ABC')).toBeInTheDocument()
    const initial = requests.length
    expect(initial).toBe(1)

    await act(async () => {
      await vi.advanceTimersByTimeAsync(14_999)
    })
    await waitForRequestCount(initial)

    await act(async () => {
      await vi.advanceTimersByTimeAsync(1)
    })
    await waitForRequestCount(initial + 1)

    await act(async () => {
      await vi.advanceTimersByTimeAsync(15_000)
    })
    await waitForRequestCount(initial + 2)
  })

  it('keeps the last known table when a background refetch fails', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
    let calls = 0

    server.use(
      http.get('/api/v1/admin/alert-events', ({ request }) => {
        requests.push(new URL(request.url))
        calls += 1

        if (calls === 1) {
          return HttpResponse.json({
            items: [makeAlert()],
            total: 1,
            limit: 20,
            offset: 0,
          })
        }

        return HttpResponse.json(
          { error: { code: 'internal', message: 'baza danych niedostępna' } },
          { status: 500 },
        )
      }),
    )

    renderPage()

    expect(await screen.findByTestId('alert-events-table')).toBeInTheDocument()
    expect(screen.getByText('Nowa stacja SP1ABC')).toBeInTheDocument()

    await act(async () => {
      await vi.advanceTimersByTimeAsync(15_000)
    })
    await waitForRequestCount(2)

    expect(
      await screen.findByText(
        'Nie udało się odświeżyć alertów. Pokazuję ostatnie znane dane.',
      ),
    ).toBeInTheDocument()
    expect(screen.getByTestId('alert-events-table')).toBeInTheDocument()
    expect(screen.getByText('Nowa stacja SP1ABC')).toBeInTheDocument()
  })

  it('renders a provider error with a URL or token as plain text', async () => {
    const errorText =
      'POST https://discord.com/api/webhooks/123/token-secret failed token=abc123'

    server.use(
      alertsHandler([
        makeAlert({
          id: 'alert-error',
          status: 'FAILED',
          attempts: 1,
          error: errorText,
        }),
      ]),
    )

    renderPage()

    const row = await screen.findByTestId('alert-event-row')
    expect(within(row).getByText(errorText)).toBeInTheDocument()
    expect(within(row).queryByRole('link')).not.toBeInTheDocument()
    expect(row.querySelector('a')).toBeNull()
    expect(row.innerHTML).not.toContain('href=')
  })

  it('shows an alert when the alert-events request fails', async () => {
    server.use(
      http.get('/api/v1/admin/alert-events', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'baza danych niedostępna' } },
          { status: 500 },
        ),
      ),
    )

    renderPage()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('baza danych niedostępna')
    expect(screen.queryByTestId('alert-events-table')).not.toBeInTheDocument()
    expect(
      screen.queryByText('Brak alertów do wyświetlenia.'),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
    expect(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeInTheDocument()
  })

  it('shows a clear empty state', async () => {
    server.use(alertsHandler([]))

    renderPage()

    expect(
      await screen.findByText('Brak alertów do wyświetlenia.'),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('alert-events-table')).not.toBeInTheDocument()
  })

  it('restores status and page from the URL, resets page on filter change and follows back navigation', async () => {
    const user = userEvent.setup()
    const alerts = Array.from({ length: 20 }, (_, index) =>
      makeAlert({ id: `alert-${index}`, status: 'SENT' }),
    )
    let lastTotal = 45

    server.use(
      http.get('/api/v1/admin/alert-events', ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)
        return HttpResponse.json({
          items: alerts,
          total: lastTotal,
          limit: Number(url.searchParams.get('limit') ?? 20),
          offset: Number(url.searchParams.get('offset') ?? 0),
        })
      }),
    )

    const { router } = renderApp({
      route: '/admin/alerts?status=FAILED&page=2',
    })

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('status')).toBe('FAILED')
      expect(last?.searchParams.get('offset')).toBe('20')
      expect(last?.searchParams.get('limit')).toBe('20')
    })
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()

    await chooseStatus(user, 'Wszystkie statusy')

    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('status')).toBeNull()
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    await act(async () => {
      await router.navigate(-1)
    })

    await waitFor(() => {
      expect(router.state.location.search).toBe('?status=FAILED&page=2')
    })
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('status')).toBe('FAILED')
      expect(last?.searchParams.get('offset')).toBe('20')
    })
    lastTotal = 45
  })

  it('drops invalid params, omits defaults with replace, and clears the status filter', async () => {
    const user = userEvent.setup()
    server.use(alertsHandler([makeAlert()]))
    const { router } = renderApp({
      route: '/admin/alerts?status=NOPE&page=0&extra=1',
    })

    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('status')).toBeNull()
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    await chooseStatus(user, 'Wysłany')
    await waitFor(() =>
      expect(router.state.location.search).toBe('?status=SENT'),
    )

    await user.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))
    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    await waitFor(() =>
      expect(requests.at(-1)?.searchParams.get('status')).toBeNull(),
    )
  })

  it('shows Polish event and status labels and keeps unknown codes secondary', async () => {
    server.use(
      alertsHandler([
        makeAlert({ id: 'alert-1', status: 'PENDING' }),
        makeAlert({
          id: 'alert-2',
          status: 'UNKNOWN_STATUS',
          event_type: 'UNKNOWN_EVENT',
          title: 'Nieznane zdarzenie',
        }),
      ]),
    )

    renderPage()

    const rows = await screen.findAllByTestId('alert-event-row')
    expect(within(rows[0]).getByText('Oczekuje')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Nowa stacja')).toBeInTheDocument()
    expect(within(rows[0]).queryByText('PENDING')).not.toBeInTheDocument()
    expect(within(rows[0]).queryByText('STATION_NEW')).not.toBeInTheDocument()

    expect(
      within(rows[1]).getAllByText('Nieznana wartość').length,
    ).toBeGreaterThanOrEqual(2)
    expect(within(rows[1]).getByText('UNKNOWN_STATUS')).toBeInTheDocument()
    expect(within(rows[1]).getByText('UNKNOWN_EVENT')).toBeInTheDocument()
  })

  it('uses touch-friendly pagination and filter controls', async () => {
    const user = userEvent.setup()
    const alerts = Array.from({ length: 20 }, (_, index) =>
      makeAlert({ id: `alert-${index}` }),
    )

    server.use(
      http.get('/api/v1/admin/alert-events', ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)
        return HttpResponse.json({
          items: alerts,
          total: 45,
          limit: 20,
          offset: Number(url.searchParams.get('offset') ?? 0),
        })
      }),
    )

    renderPage()

    const status = await screen.findByRole('combobox', { name: 'Status' })
    expect(status).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
    const next = await screen.findByRole('button', {
      name: 'Następna strona',
    })
    expect(next).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
    expect(next).toBeEnabled()

    await user.click(next)
    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('offset')).toBe('20')
    })
  })

  it('replaces an out-of-range page with the last valid page, preserving the status filter', async () => {
    const alerts = Array.from({ length: 45 }, (_, index) =>
      makeAlert({
        id: `alert-${index}`,
        title: `Alert ${index}`,
        status: 'SENT',
      }),
    )
    server.use(
      http.get('/api/v1/admin/alert-events', ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        const limit = Number(url.searchParams.get('limit') ?? 20)
        return HttpResponse.json({
          items: alerts.slice(offset, offset + limit),
          total: alerts.length,
          limit,
          offset,
        })
      }),
    )

    const { router } = renderApp({
      route: '/admin/alerts?status=SENT&page=99',
    })

    expect(await screen.findByText('Alert 40')).toBeInTheDocument()
    expect(router.state.location.search).toBe('?status=SENT&page=3')
    expect(await screen.findByText('Strona 3 z 3')).toBeInTheDocument()
    expect(
      screen.queryByText('Brak alertów do wyświetlenia.'),
    ).not.toBeInTheDocument()
    await waitFor(() => {
      expect(requests.map((url) => url.searchParams.get('offset'))).toEqual([
        String((99 - 1) * 20),
        String((3 - 1) * 20),
      ])
    })
    await new Promise((resolve) => setTimeout(resolve, 30))
    expect(requests).toHaveLength(2)

    await act(async () => {
      await router.navigate(-1)
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe('?status=SENT&page=3')
    })
  })

  it('keeps the URL and empty state when an out-of-range page has total=0', async () => {
    server.use(alertsHandler([]))
    const { router } = renderApp({
      route: '/admin/alerts?status=SENT&page=4',
    })

    expect(
      await screen.findByText('Brak alertów do wyświetlenia.'),
    ).toBeInTheDocument()
    expect(router.state.location.search).toBe('?status=SENT&page=4')
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
    await new Promise((resolve) => setTimeout(resolve, 30))
    expect(requests).toHaveLength(1)
    expect(router.state.location.search).toBe('?status=SENT&page=4')
  })

  it('renders alerts as mobile cards with Polish labels', async () => {
    installMobileMatchMedia()
    server.use(
      alertsHandler([
        makeAlert({
          id: 'alert-1',
          status: 'FAILED',
          attempts: 3,
          error: 'Discord zwrócił 500',
          title: 'Testowy alert',
        }),
      ]),
    )

    renderPage()

    const wrapper = await screen.findByTestId('alert-events-table')
    expect(
      wrapper.querySelector('[data-slot="data-table"]'),
    ).toHaveAttribute('data-mode', 'cards')
    expect(screen.queryByRole('table')).not.toBeInTheDocument()

    const card = await screen.findByTestId('alert-event-row')
    expect(within(card).getByText('Testowy alert')).toBeInTheDocument()
    expect(within(card).getAllByText('Błąd').length).toBeGreaterThan(0)
    expect(within(card).getByText('Nowa stacja')).toBeInTheDocument()
    expect(within(card).getByText('Discord zwrócił 500')).toBeInTheDocument()
    expect(within(card).queryByText('FAILED')).not.toBeInTheDocument()
  })
})
