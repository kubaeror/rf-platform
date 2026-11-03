import { act, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  formatWorkerAge,
  formatWorkerInterval,
  workerHealthLabel,
} from '@/features/admin/workers/useWorkers'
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
          worker: 'no-interval',
          expected_interval_secs: 0,
          age_seconds: 30,
          healthy: null,
        }),
        makeWorker({
          worker: 'running-fresh',
          status: 'RUNNING',
          age_seconds: 10,
          healthy: true,
        }),
        makeWorker({
          worker: 'running-stale',
          status: 'RUNNING',
          age_seconds: 600,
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
          healthy: null,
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
    expect(rows).toHaveLength(7)

    const healthy = rows[0]
    expect(within(healthy).getByText('brandmeister')).toBeInTheDocument()
    expect(within(healthy).getByText('Działa')).toHaveAttribute(
      'data-variant',
      'success',
    )
    expect(within(healthy).getByText('Zdrowy')).toHaveAttribute(
      'data-variant',
      'success',
    )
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

    const noInterval = rows[3]
    expect(within(noInterval).getByText('Działa')).toBeInTheDocument()
    expect(within(noInterval).getByText('Nieznany')).toHaveAttribute(
      'data-variant',
      'outline',
    )
    expect(within(noInterval).getByText('30 s temu')).toBeInTheDocument()

    const runningFresh = rows[4]
    expect(within(runningFresh).getByText('W toku')).toBeInTheDocument()
    expect(within(runningFresh).getByText('Zdrowy')).toBeInTheDocument()
    expect(within(runningFresh).getByText('10 s temu')).toBeInTheDocument()

    const runningStale = rows[5]
    expect(within(runningStale).getByText('W toku')).toBeInTheDocument()
    expect(within(runningStale).getByText('Niesprawny')).toBeInTheDocument()
    expect(within(runningStale).getByText('10 min temu')).toBeInTheDocument()

    const unknown = rows[6]
    expect(within(unknown).getAllByText('Nieznany')).toHaveLength(2)
    expect(within(unknown).queryByText('0 s')).not.toBeInTheDocument()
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

  it('stops polling after unmount', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
    server.use(workersHandler([makeWorker()]))

    const { unmount } = renderPage()

    expect(await screen.findByText('brandmeister')).toBeInTheDocument()
    expect(requests).toHaveLength(1)

    unmount()

    await act(async () => {
      await vi.advanceTimersByTimeAsync(60_000)
    })

    expect(requests).toHaveLength(1)
  })

  it('keeps the last known table when a background refetch fails', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
    let calls = 0

    server.use(
      http.get('/api/v1/admin/workers', ({ request }) => {
        requests.push(new URL(request.url))
        calls += 1

        if (calls === 1) {
          return HttpResponse.json({ workers: [makeWorker()] })
        }

        return HttpResponse.json(
          { error: { code: 'internal', message: 'baza danych niedostępna' } },
          { status: 500 },
        )
      }),
    )

    renderPage()

    expect(await screen.findByTestId('workers-table')).toBeInTheDocument()
    expect(screen.getByText('brandmeister')).toBeInTheDocument()

    await act(async () => {
      await vi.advanceTimersByTimeAsync(15_000)
    })
    await waitForRequestCount(2)

    expect(
      await screen.findByText(
        'Nie udało się odświeżyć statusu workerów. Pokazuję ostatnie znane dane.',
      ),
    ).toBeInTheDocument()
    expect(screen.getByTestId('workers-table')).toBeInTheDocument()
    expect(screen.getByText('brandmeister')).toBeInTheDocument()
  })

  it('retries after an initial failure', async () => {
    let calls = 0

    server.use(
      http.get('/api/v1/admin/workers', () => {
        calls += 1

        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'baza danych niedostępna' } },
            { status: 500 },
          )
        }

        return HttpResponse.json({ workers: [makeWorker()] })
      }),
    )

    const user = userEvent.setup()
    renderPage()

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Nie udało się pobrać statusu workerów.',
    )

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))

    expect(await screen.findByTestId('workers-table')).toBeInTheDocument()
    expect(screen.getByText('brandmeister')).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('formats heartbeat ages and missing intervals', () => {
    expect(workerHealthLabel(true)).toBe('Zdrowy')
    expect(workerHealthLabel(false)).toBe('Niesprawny')
    expect(workerHealthLabel(null)).toBe('Nieznany')
    expect(formatWorkerAge(null)).toBe('—')
    expect(formatWorkerAge(undefined)).toBe('—')
    expect(formatWorkerAge(Number.NaN)).toBe('—')
    expect(formatWorkerAge(-5)).toBe('0 s temu')
    expect(formatWorkerAge(59)).toBe('59 s temu')
    expect(formatWorkerAge(60)).toBe('1 min temu')
    expect(formatWorkerAge(3_599)).toBe('59 min temu')
    expect(formatWorkerAge(3_600)).toBe('1 godz. temu')
    expect(formatWorkerAge(7_200)).toBe('2 godz. temu')
    expect(formatWorkerAge(86_400)).toBe('1 dzień temu')
    expect(formatWorkerAge(172_800)).toBe('2 dni temu')
    expect(formatWorkerInterval(0)).toBe('—')
    expect(formatWorkerInterval(null)).toBe('—')
    expect(formatWorkerInterval(60)).toBe('60 s')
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
