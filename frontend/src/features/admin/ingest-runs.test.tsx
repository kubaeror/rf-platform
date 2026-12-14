import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse, type JsonBodyType } from 'msw'
import { Route, Routes } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { RequireAdmin } from '@/features/auth/RequireAdmin'
import { RequireAuth } from '@/features/auth/RequireAuth'
import { AdminIngestRunsPage } from '@/routes/AdminIngestRunsPage'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { IngestRunSummary, Role } from '@/types/api'

const INGEST_RUNS_PAGE_SIZE = 20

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

function makeRun(overrides: Partial<IngestRunSummary> = {}): IngestRunSummary {
  return {
    id: 1,
    source_type: 'wykaz',
    dataset_id: 'wykaz-2026-03-01',
    snapshot_date: '2026-03-01',
    status: 'SUCCEEDED',
    phase: 'DONE',
    rows_read: 100,
    rows_skipped: 0,
    rows_deduplicated: 0,
    rows_total: 100,
    rows_processed: 100,
    rows_inserted: 10,
    rows_updated: 5,
    rows_expired: 2,
    error: null,
    started_at: '2026-03-01T10:00:00Z',
    finished_at: '2026-03-01T10:05:00Z',
    last_progress_at: '2026-03-01T10:05:00Z',
    ...overrides,
  }
}

function pagePayload(
  items: IngestRunSummary[],
  total = items.length,
  limit = INGEST_RUNS_PAGE_SIZE,
  offset = 0,
) {
  return { items, total, limit, offset }
}

function meHandler(role: Role) {
  return http.get('/api/v1/auth/me', () =>
    HttpResponse.json({
      user: { id: 'admin-1', username: 'admin', role },
    }),
  )
}

function ingestHandler(payload: () => JsonBodyType) {
  return http.get('/api/v1/admin/ingest-runs', ({ request }) => {
    requests.push(new URL(request.url))

    return HttpResponse.json(payload())
  })
}

function renderPage() {
  return renderWithProviders(
    <Routes>
      <Route element={<RequireAuth />}>
        <Route element={<RequireAdmin />}>
          <Route path="*" element={<AdminIngestRunsPage />} />
        </Route>
      </Route>
    </Routes>,
    { route: '/admin/ingest-runs' },
  )
}

async function chooseStatus(
  user: ReturnType<typeof userEvent.setup>,
  status: string,
) {
  await user.click(screen.getByRole('combobox', { name: 'Status' }))
  await user.click(await screen.findByRole('option', { name: status }))
}

describe('AdminIngestRunsPage', () => {
  it('shows ingest runs to an admin', async () => {
    server.use(
      ingestHandler(() =>
        pagePayload([
          makeRun({
            id: 3,
            source_type: 'osm',
            dataset_id: 'osm-poland',
            snapshot_date: '2026-03-03',
            status: 'SUCCEEDED',
            rows_read: 42,
            rows_skipped: 4,
            rows_deduplicated: 5,
            rows_inserted: 1,
            rows_updated: 2,
            rows_expired: 3,
            started_at: '2026-03-03T10:00:00Z',
            finished_at: '2026-03-03T10:05:00Z',
          }),
          makeRun({
            id: 2,
            dataset_id: 'wykaz-2026-03-02',
            snapshot_date: '2026-03-02',
            status: 'FAILED',
            rows_read: 7,
            error: 'download failed',
            started_at: '2026-03-02T10:00:00Z',
            finished_at: '2026-03-02T10:00:30Z',
          }),
          makeRun({
            id: 1,
            dataset_id: 'wykaz-2026-03-01',
            status: 'RUNNING',
            finished_at: null,
            started_at: '2026-03-01T10:00:00Z',
          }),
        ]),
      ),
    )

    renderPage()

    expect(await screen.findByText('osm-poland')).toBeInTheDocument()
    expect(
      screen.getByText('Historia importów jest tylko do odczytu.'),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('columnheader', { name: /Rozpoczęto/ }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('columnheader', { name: 'Zakończono' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('columnheader', { name: 'Pominięte' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('columnheader', { name: 'Scalone' }),
    ).toBeInTheDocument()

    const rows = screen.getAllByTestId('ingest-run-row')
    expect(rows).toHaveLength(3)

    const succeeded = rows[0]
    expect(within(succeeded).getByText('Zakończony')).toBeInTheDocument()
    expect(within(succeeded).getByText('osm')).toBeInTheDocument()
    expect(within(succeeded).getByText('osm-poland')).toBeInTheDocument()
    expect(within(succeeded).getByText('03.03.2026')).toBeInTheDocument()
    expect(within(succeeded).getByText('42')).toBeInTheDocument()
    expect(within(succeeded).getByText('4')).toBeInTheDocument()
    expect(within(succeeded).getByText('5')).toBeInTheDocument()
    expect(within(succeeded).getByText('1')).toBeInTheDocument()
    expect(within(succeeded).getByText('2')).toBeInTheDocument()
    expect(within(succeeded).getByText('3')).toBeInTheDocument()

    const failed = rows[1]
    expect(within(failed).getByText('Nieudany')).toBeInTheDocument()

    const running = rows[2]
    expect(within(running).getByText('W toku')).toBeInTheDocument()
    expect(within(running).getAllByText('—').length).toBeGreaterThan(0)
  })

  it('renders an em dash for legacy NULL quality counters', async () => {
    server.use(
      ingestHandler(() =>
        pagePayload([
          makeRun({ rows_skipped: null, rows_deduplicated: null }),
        ]),
      ),
    )

    renderPage()

    const row = (await screen.findAllByTestId('ingest-run-row'))[0]
    const cells = within(row).getAllByRole('cell')
    expect(cells[7]).toHaveTextContent('—')
    expect(cells[8]).toHaveTextContent('—')
  })

  it('shows phase and progress for a running run', async () => {
    server.use(
      ingestHandler(() =>
        pagePayload([
          makeRun({
            id: 1,
            status: 'RUNNING',
            phase: 'WRITE',
            rows_total: 1000,
            rows_processed: 250,
            finished_at: null,
            last_progress_at: '2026-03-01T10:05:00Z',
          }),
        ]),
      ),
    )

    renderPage()

    const row = (await screen.findAllByTestId('ingest-run-row'))[0]
    expect(within(row).getByText('Zapis')).toBeInTheDocument()
    expect(within(row).getByText('25%')).toBeInTheDocument()
    expect(within(row).getByText('250')).toBeInTheDocument()

    const progress = within(row).getByRole('progressbar', {
      name: /postęp importu/i,
    })
    expect(progress).toHaveAttribute('aria-valuemin', '0')
    expect(progress).toHaveAttribute('aria-valuemax', '100')
    expect(progress).toHaveAttribute('aria-valuenow', '25')
  })

  it('shows indeterminate progress during download', async () => {
    server.use(
      ingestHandler(() =>
        pagePayload([
          makeRun({
            id: 1,
            status: 'RUNNING',
            phase: 'DOWNLOAD',
            rows_total: null,
            rows_processed: 0,
            finished_at: null,
          }),
        ]),
      ),
    )

    renderPage()

    const row = (await screen.findAllByTestId('ingest-run-row'))[0]
    expect(within(row).getByText('Pobieranie')).toBeInTheDocument()

    const progress = within(row).getByRole('progressbar', {
      name: /postęp importu/i,
    })
    expect(progress).not.toHaveAttribute('aria-valuenow')
  })

  it('shows stalled badge after two minutes without progress', async () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(new Date('2026-03-01T10:10:00Z'))

    server.use(
      ingestHandler(() =>
        pagePayload([
          makeRun({
            id: 1,
            status: 'RUNNING',
            phase: 'WRITE',
            rows_total: 1000,
            rows_processed: 250,
            finished_at: null,
            last_progress_at: '2026-03-01T10:07:00Z',
          }),
        ]),
      ),
    )

    renderPage()

    const row = (await screen.findAllByTestId('ingest-run-row'))[0]
    expect(within(row).getByText('Zawieszony')).toHaveAttribute(
      'data-variant',
      'destructive',
    )
  })

  it('does not show stalled during download or parse', async () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(new Date('2026-03-01T10:10:00Z'))

    server.use(
      ingestHandler(() =>
        pagePayload([
          makeRun({
            id: 1,
            status: 'RUNNING',
            phase: 'DOWNLOAD',
            rows_total: null,
            finished_at: null,
            last_progress_at: '2026-03-01T10:05:00Z',
          }),
          makeRun({
            id: 2,
            status: 'RUNNING',
            phase: 'PARSE',
            rows_total: null,
            finished_at: null,
            last_progress_at: '2026-03-01T10:05:00Z',
          }),
        ]),
      ),
    )

    renderPage()

    const rows = await screen.findAllByTestId('ingest-run-row')
    expect(within(rows[0]).getByText('Pobieranie')).toBeInTheDocument()
    expect(within(rows[1]).getByText('Parsowanie')).toBeInTheDocument()
    expect(screen.queryByText('Zawieszony')).not.toBeInTheDocument()
  })

  it('does not show stalled for a finished run', async () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(new Date('2026-03-01T10:10:00Z'))

    server.use(
      ingestHandler(() =>
        pagePayload([
          makeRun({
            status: 'SUCCEEDED',
            phase: 'DONE',
            last_progress_at: '2026-03-01T09:00:00Z',
          }),
        ]),
      ),
    )

    renderPage()

    const row = (await screen.findAllByTestId('ingest-run-row'))[0]
    expect(within(row).queryByText('Zawieszony')).not.toBeInTheDocument()
    expect(within(row).getByText('Zakończono')).toBeInTheDocument()
  })

  it('shows access denied to a normal user', async () => {
    server.use(
      meHandler('user'),
      ingestHandler(() => pagePayload([makeRun()])),
    )

    renderPage()

    expect(await screen.findByTestId('access-denied')).toHaveTextContent(
      'Brak dostępu',
    )
    expect(screen.queryByTestId('ingest-runs-table')).not.toBeInTheDocument()
    expect(requests).toHaveLength(0)
  })

  it('sends status and source filters and pagination to the ingest-runs endpoint', async () => {
    const runs = Array.from({ length: INGEST_RUNS_PAGE_SIZE }, (_, index) =>
      makeRun({ id: index + 1, dataset_id: `dataset-${index}` }),
    )
    server.use(ingestHandler(() => pagePayload(runs, 25)))

    const user = userEvent.setup()
    renderPage()

    await screen.findByText('dataset-0')
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('limit')).toBe(
        String(INGEST_RUNS_PAGE_SIZE),
      )
      expect(last?.searchParams.get('offset')).toBe('0')
      expect(last?.searchParams.get('status')).toBeNull()
      expect(last?.searchParams.get('source_type')).toBeNull()
    })

    await chooseStatus(user, 'Nieudany')

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('status')).toBe('FAILED')
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    await screen.findByText('dataset-0')
    await user.type(
      screen.getByRole('searchbox', { name: 'Źródło danych' }),
      'osm',
    )

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('source_type')).toBe('osm')
      expect(last?.searchParams.get('status')).toBe('FAILED')
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    await screen.findByText('dataset-0')
    await waitFor(() =>
      expect(
        screen.getByRole('button', { name: 'Następna strona' }),
      ).toBeEnabled(),
    )
    await user.click(screen.getByRole('button', { name: 'Następna strona' }))

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('offset')).toBe(
        String(INGEST_RUNS_PAGE_SIZE),
      )
      expect(last?.searchParams.get('status')).toBe('FAILED')
      expect(last?.searchParams.get('source_type')).toBe('osm')
      expect(last?.searchParams.get('limit')).toBe(
        String(INGEST_RUNS_PAGE_SIZE),
      )
    })
  })

  it('sorts from column headers, toggles direction, resets offset, and sets aria-sort', async () => {
    const runs = Array.from({ length: INGEST_RUNS_PAGE_SIZE }, (_, index) =>
      makeRun({ id: index + 1, dataset_id: `dataset-${index}` }),
    )
    server.use(ingestHandler(() => pagePayload(runs, 25)))

    const user = userEvent.setup()
    renderPage()

    await screen.findByText('dataset-0')

    const startedHeader = screen.getByRole('columnheader', {
      name: /Rozpoczęto/,
    })
    const statusHeader = screen.getByRole('columnheader', {
      name: /Status/,
    })
    const readsHeader = screen.getByRole('columnheader', {
      name: /Odczytane/,
    })

    expect(startedHeader).toHaveAttribute('aria-sort', 'descending')
    expect(statusHeader).toHaveAttribute('aria-sort', 'none')
    expect(readsHeader).toHaveAttribute('aria-sort', 'none')
    expect(
      screen.getByRole('columnheader', { name: 'Zakończono' }),
    ).not.toHaveAttribute('aria-sort')

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('sort')).toBe('started_at')
      expect(last?.searchParams.get('order')).toBe('desc')
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    await user.click(screen.getByRole('button', { name: 'Następna strona' }))
    await waitFor(() =>
      expect(requests.at(-1)?.searchParams.get('offset')).toBe(
        String(INGEST_RUNS_PAGE_SIZE),
      ),
    )

    await user.click(
      screen.getByRole('button', { name: 'Status — sortuj' }),
    )

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('sort')).toBe('status')
      expect(last?.searchParams.get('order')).toBe('asc')
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    await screen.findByTestId('ingest-runs-table')
    expect(
      screen.getByRole('columnheader', { name: /Status/ }),
    ).toHaveAttribute('aria-sort', 'ascending')
    expect(
      screen.getByRole('columnheader', { name: /Rozpoczęto/ }),
    ).toHaveAttribute('aria-sort', 'none')

    await user.click(
      screen.getByRole('button', { name: 'Status — sortuj' }),
    )

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('sort')).toBe('status')
      expect(last?.searchParams.get('order')).toBe('desc')
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    await screen.findByTestId('ingest-runs-table')
    expect(
      screen.getByRole('columnheader', { name: /Status/ }),
    ).toHaveAttribute('aria-sort', 'descending')

    await user.click(
      screen.getByRole('button', { name: 'Źródło — sortuj' }),
    )

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('sort')).toBe('source_type')
      expect(last?.searchParams.get('order')).toBe('asc')
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    await screen.findByTestId('ingest-runs-table')
    expect(
      screen.getByRole('columnheader', { name: /Źródło/ }),
    ).toHaveAttribute('aria-sort', 'ascending')
    expect(
      screen.getByRole('columnheader', { name: /Status/ }),
    ).toHaveAttribute('aria-sort', 'none')

    await user.click(
      screen.getByRole('button', { name: 'Odczytane — sortuj' }),
    )

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('sort')).toBe('rows_read')
      expect(last?.searchParams.get('order')).toBe('asc')
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    await screen.findByTestId('ingest-runs-table')
    expect(
      screen.getByRole('columnheader', { name: /Odczytane/ }),
    ).toHaveAttribute('aria-sort', 'ascending')
    expect(
      screen.getByRole('columnheader', { name: /Status/ }),
    ).toHaveAttribute('aria-sort', 'none')

    await user.click(
      screen.getByRole('button', { name: 'Rozpoczęto — sortuj' }),
    )

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('sort')).toBe('started_at')
      expect(last?.searchParams.get('order')).toBe('desc')
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    await screen.findByTestId('ingest-runs-table')
    expect(
      screen.getByRole('columnheader', { name: /Rozpoczęto/ }),
    ).toHaveAttribute('aria-sort', 'descending')

    await user.click(
      screen.getByRole('button', { name: 'Rozpoczęto — sortuj' }),
    )

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('sort')).toBe('started_at')
      expect(last?.searchParams.get('order')).toBe('asc')
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    await screen.findByTestId('ingest-runs-table')
    expect(
      screen.getByRole('columnheader', { name: /Rozpoczęto/ }),
    ).toHaveAttribute('aria-sort', 'ascending')
  })

  it('polls every 5 seconds while a run is active and stops once it finishes', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })

    let payload = pagePayload([
      makeRun({
        id: 1,
        status: 'RUNNING',
        phase: 'WRITE',
        finished_at: null,
      }),
    ])
    server.use(ingestHandler(() => payload))

    renderPage()

    expect(await screen.findByText('W toku')).toBeInTheDocument()
    const initial = requests.length

    vi.advanceTimersByTime(5_000)
    await waitFor(() => expect(requests.length).toBe(initial + 1))

    payload = pagePayload([makeRun({ id: 1, status: 'SUCCEEDED' })])
    vi.advanceTimersByTime(5_000)
    expect(await screen.findByText('Zakończony')).toBeInTheDocument()
    await waitFor(() => expect(requests.length).toBe(initial + 2))

    const settled = requests.length
    vi.advanceTimersByTime(60_000)
    await new Promise((resolve) => setTimeout(resolve, 50))
    expect(requests.length).toBe(settled)
  })

  it.each(['SUCCEEDED', 'FAILED'])(
    'does not poll when all runs are finished (%s)',
    async (status) => {
      vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
      server.use(
        ingestHandler(() =>
          pagePayload([makeRun({ status, error: status === 'FAILED' ? 'boom' : null })]),
        ),
      )

      renderPage()

      await screen.findByTestId('ingest-runs-table')
      const initial = requests.length

      vi.advanceTimersByTime(60_000)
      await new Promise((resolve) => setTimeout(resolve, 50))
      expect(requests.length).toBe(initial)
    },
  )

  it('shows an alert when the ingest-runs request fails', async () => {
    server.use(
      http.get('/api/v1/admin/ingest-runs', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'baza danych niedostępna' } },
          { status: 500 },
        ),
      ),
    )

    renderPage()

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Nie udało się pobrać historii importów.',
    )
    expect(
      screen.getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeInTheDocument()
  })

  it('shows a clear empty state', async () => {
    server.use(ingestHandler(() => pagePayload([])))

    renderPage()

    expect(await screen.findByText('Brak importów do wyświetlenia.')).toBeInTheDocument()
    expect(screen.queryByTestId('ingest-runs-table')).not.toBeInTheDocument()
  })

  it('expands a run error on demand', async () => {
    server.use(
      ingestHandler(() =>
        pagePayload([
          makeRun({ id: 2, status: 'FAILED', error: 'download failed' }),
        ]),
      ),
    )

    const user = userEvent.setup()
    renderPage()

    await screen.findByText('Nieudany')
    expect(screen.queryByText('download failed')).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Pokaż błąd' }))

    expect(await screen.findByText('download failed')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Ukryj błąd' }))

    await waitFor(() =>
      expect(screen.queryByText('download failed')).not.toBeInTheDocument(),
    )
  })

  it('never renders resource_url or file_sha256', async () => {
    server.use(
      ingestHandler(() => ({
        ...pagePayload([makeRun()]),
        items: [
          {
            ...makeRun(),
            resource_url: 'https://example.test/secret.csv',
            file_sha256: 'a'.repeat(64),
          },
        ],
      })),
    )

    renderPage()

    expect(await screen.findByText('wykaz-2026-03-01')).toBeInTheDocument()
    expect(
      screen.queryByText('https://example.test/secret.csv'),
    ).not.toBeInTheDocument()
    expect(screen.queryByText('a'.repeat(64))).not.toBeInTheDocument()
    expect(
      screen.queryByRole('columnheader', { name: /resource|sha/i }),
    ).not.toBeInTheDocument()
    expect(screen.queryByText(/resource_url|file_sha256/)).not.toBeInTheDocument()
  })
})
