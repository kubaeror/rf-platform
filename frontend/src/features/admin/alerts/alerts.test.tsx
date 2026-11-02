import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { AdminAlertEventsPage } from '@/routes/AdminAlertEventsPage'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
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

function renderPage() {
  return renderWithProviders(<AdminAlertEventsPage />, { route: '/admin/alerts' })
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

    vi.advanceTimersByTime(15_000)
    await waitForRequestCount(initial + 1)

    vi.advanceTimersByTime(15_000)
    await waitForRequestCount(initial + 2)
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

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Nie udało się pobrać alertów.',
    )
    expect(
      screen.getByRole('button', { name: 'Spróbuj ponownie' }),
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
})
