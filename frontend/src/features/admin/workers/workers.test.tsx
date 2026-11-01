import { screen, within } from '@testing-library/react'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { AdminWorkersPage } from '@/routes/AdminWorkersPage'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { Role, WorkerStatus } from '@/types/api'

const requests: URL[] = []

beforeAll(() => {
  // Radix DropdownMenu uses pointer-capture and scroll APIs that jsdom does not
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

function makeWorker(overrides: Partial<WorkerStatus> = {}): WorkerStatus {
  return {
    worker: 'brandmeister',
    status: 'OK',
    expected_interval_secs: 60,
    last_started_at: '2026-11-01T12:00:00Z',
    last_finished_at: '2026-11-01T12:00:30Z',
    last_success_at: '2026-11-01T12:00:30Z',
    last_error: null,
    items_seen: 120,
    items_changed: 4,
    age_seconds: 30,
    healthy: true,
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

function workersHandler(workers: WorkerStatus[]) {
  return http.get('/api/v1/admin/workers', ({ request }) => {
    requests.push(new URL(request.url))

    return HttpResponse.json({ workers })
  })
}

function renderPage() {
  return renderWithProviders(<AdminWorkersPage />, { route: '/admin/workers' })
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

describe('AdminWorkersPage', () => {
  it('shows the worker table to an admin', async () => {
    server.use(
      workersHandler([
        makeWorker(),
        makeWorker({
          worker: 'sondehub',
          status: 'FAILED',
          last_error: 'connection refused',
          items_seen: 7,
          items_changed: 0,
          age_seconds: 600,
          healthy: false,
        }),
        makeWorker({
          worker: 'web-sdr',
          last_success_at: '2026-11-01T11:45:00Z',
          age_seconds: 900,
          healthy: false,
        }),
        makeWorker({
          worker: 'unknown-worker',
          status: 'UNKNOWN',
          expected_interval_secs: 0,
          last_started_at: null,
          last_finished_at: null,
          last_success_at: null,
          items_seen: 0,
          items_changed: 0,
          age_seconds: null,
          healthy: false,
        }),
      ]),
    )

    renderPage()

    expect(
      await screen.findByRole('heading', { name: 'Workery' }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(
        'Status workerów odświeżany co 15 sekund. Widok tylko do odczytu.',
      ),
    ).toBeInTheDocument()
    expect(await screen.findByTestId('workers-table')).toBeInTheDocument()

    for (const column of [
      'Worker',
      'Status',
      'Zdrowie',
      'Ostatni sukces',
      'Interwał',
      'Widziane',
      'Zmienione',
      'Ostatni błąd',
    ]) {
      expect(
        screen.getByRole('columnheader', { name: column }),
      ).toBeInTheDocument()
    }

    const rows = screen.getAllByTestId('worker-row')
    expect(rows).toHaveLength(4)

    const healthy = rows[0]
    expect(within(healthy).getByText('brandmeister')).toBeInTheDocument()
    expect(within(healthy).getByText('Działa')).toBeInTheDocument()
    expect(within(healthy).getByText('Zdrowy')).toBeInTheDocument()
    expect(within(healthy).getByText('30 s temu')).toBeInTheDocument()
    expect(within(healthy).getByText(/01\.11\.2026/)).toBeInTheDocument()
    expect(within(healthy).getByText('60 s')).toBeInTheDocument()
    expect(within(healthy).getByText('120')).toBeInTheDocument()
    expect(within(healthy).getByText('4')).toBeInTheDocument()
    expect(within(healthy).getByText('—')).toBeInTheDocument()

    const failed = rows[1]
    expect(within(failed).getByText('Nieudany')).toBeInTheDocument()
    expect(within(failed).getByText('Niesprawny')).toBeInTheDocument()
    expect(within(failed).getByText('10 min temu')).toBeInTheDocument()
    expect(within(failed).getByText('connection refused')).toBeInTheDocument()

    const stale = rows[2]
    expect(within(stale).getByText('Działa')).toBeInTheDocument()
    expect(within(stale).getByText('Niesprawny')).toBeInTheDocument()
    expect(within(stale).getByText('15 min temu')).toBeInTheDocument()

    const unknown = rows[3]
    expect(within(unknown).getByText('Nieznany')).toBeInTheDocument()
    expect(within(unknown).getByText('0 s')).toBeInTheDocument()
    expect(within(unknown).getAllByText('—').length).toBeGreaterThan(0)
  })

  it('shows access denied to a normal user', async () => {
    server.use(meHandler('user'), workersHandler([makeWorker()]))

    renderPage()

    expect(await screen.findByTestId('access-denied')).toHaveTextContent(
      'Brak dostępu',
    )
    expect(screen.queryByTestId('workers-table')).not.toBeInTheDocument()
    expect(requests).toHaveLength(0)
  })

  it('refetches every 15 seconds', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
    server.use(workersHandler([makeWorker()]))

    renderPage()

    expect(await screen.findByText('brandmeister')).toBeInTheDocument()
    const initial = requests.length
    expect(initial).toBe(1)

    vi.advanceTimersByTime(15_000)
    await waitForRequestCount(initial + 1)

    vi.advanceTimersByTime(15_000)
    await waitForRequestCount(initial + 2)
  })

  it('shows an alert when the workers request fails', async () => {
    server.use(
      http.get('/api/v1/admin/workers', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'baza danych niedostępna' } },
          { status: 500 },
        ),
      ),
    )

    renderPage()

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Nie udało się pobrać statusu workerów.',
    )
    expect(
      screen.getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeInTheDocument()
  })

  it('shows a clear empty state', async () => {
    server.use(workersHandler([]))

    renderPage()

    expect(
      await screen.findByText('Brak danych o workerach.'),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('workers-table')).not.toBeInTheDocument()
  })
})
