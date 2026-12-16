import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse, type JsonBodyType } from 'msw'
import { Route, Routes } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { RequireAdmin } from '@/features/auth/RequireAdmin'
import { RequireAuth } from '@/features/auth/RequireAuth'
import { IngestRunsPage as AdminIngestRunsPage } from '@/features/admin/IngestRunsPage'
import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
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
  vi.unstubAllGlobals()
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

function renderPage(route = '/admin/ingest-runs') {
  return renderWithProviders(
    <Routes>
      <Route element={<RequireAuth />}>
        <Route element={<RequireAdmin />}>
          <Route path="*" element={<AdminIngestRunsPage />} />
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
    expect(
      screen.getByRole('columnheader', { name: 'Zbiór danych' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('columnheader', { name: 'Migawka' }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('columnheader', { name: 'Dataset' }),
    ).not.toBeInTheDocument()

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

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('baza danych niedostępna')
    expect(screen.queryByTestId('ingest-runs-table')).not.toBeInTheDocument()
    expect(screen.queryByText('Brak importów do wyświetlenia.')).not.toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
    expect(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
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

  it('restores status, source, sort and page from the URL and follows back navigation', async () => {
    const runs = Array.from({ length: INGEST_RUNS_PAGE_SIZE }, (_, index) =>
      makeRun({ id: index + 1, dataset_id: `dataset-${index}` }),
    )
    server.use(ingestHandler(() => pagePayload(runs, 45)))

    const user = userEvent.setup()
    const { router } = renderApp({
      route: '/admin/ingest-runs?status=FAILED&source_type=osm&sort=status&order=asc&page=2',
    })

    expect(
      await screen.findByRole('searchbox', { name: 'Źródło danych' }),
    ).toHaveValue('osm')
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('status')).toBe('FAILED')
      expect(last?.searchParams.get('source_type')).toBe('osm')
      expect(last?.searchParams.get('sort')).toBe('status')
      expect(last?.searchParams.get('order')).toBe('asc')
      expect(last?.searchParams.get('offset')).toBe(
        String(INGEST_RUNS_PAGE_SIZE),
      )
    })
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()

    await chooseStatus(user, 'Zakończony')

    await waitFor(() => {
      expect(router.state.location.search).toContain('status=SUCCEEDED')
      expect(router.state.location.search).not.toContain('page=')
    })
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('status')).toBe('SUCCEEDED')
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    await act(async () => {
      await router.navigate(-1)
    })

    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?status=FAILED&source_type=osm&sort=status&order=asc&page=2',
      )
    })
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('status')).toBe('FAILED')
      expect(last?.searchParams.get('source_type')).toBe('osm')
      expect(last?.searchParams.get('offset')).toBe(
        String(INGEST_RUNS_PAGE_SIZE),
      )
    })
  })

  it('keeps spaces while typing and debounces the trimmed source filter', async () => {
    server.use(ingestHandler(() => pagePayload([makeRun()])))
    const { router } = renderApp({ route: '/admin/ingest-runs' })
    await screen.findByTestId('ingest-runs-table')
    const requestCount = requests.length
    const searchbox = screen.getByRole('searchbox', { name: 'Źródło danych' })

    fireEvent.change(searchbox, { target: { value: 'osm ' } })

    expect(searchbox).toHaveValue('osm ')
    expect(router.state.location.search).toBe('')
    expect(requests.length).toBe(requestCount)

    await waitFor(() => {
      expect(router.state.location.search).toBe('?source_type=osm')
    })
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('source_type')).toBe('osm')
      expect(last?.searchParams.get('offset')).toBe('0')
    })
    expect(searchbox).toHaveValue('osm ')
  })

  it('drops invalid params, omits defaults with replace, and clears filters', async () => {
    server.use(ingestHandler(() => pagePayload([makeRun()])))
    const user = userEvent.setup()
    const { router } = renderApp({
      route: '/admin/ingest-runs?status=NOPE&sort=bad&order=up&page=0&extra=1',
    })

    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('status')).toBeNull()
      expect(last?.searchParams.get('sort')).toBe('started_at')
      expect(last?.searchParams.get('order')).toBe('desc')
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    const statusCombo = screen.getByRole('combobox', { name: 'Status' })
    await user.click(statusCombo)
    await user.click(await screen.findByRole('option', { name: 'Nieudany' }))
    await waitFor(() =>
      expect(router.state.location.search).toBe('?status=FAILED'),
    )

    fireEvent.change(
      screen.getByRole('searchbox', { name: 'Źródło danych' }),
      { target: { value: 'osm ' } },
    )
    await waitFor(() =>
      expect(router.state.location.search).toContain('source_type=osm'),
    )

    await user.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))

    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    expect(
      screen.getByRole('searchbox', { name: 'Źródło danych' }),
    ).toHaveValue('')
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('status')).toBeNull()
      expect(last?.searchParams.get('source_type')).toBeNull()
      expect(last?.searchParams.get('offset')).toBe('0')
    })
  })

  it('renders ingest runs as mobile cards with priority fields and error details', async () => {
    installMobileMatchMedia()
    server.use(
      ingestHandler(() =>
        pagePayload([
          makeRun({
            id: 7,
            status: 'FAILED',
            phase: 'WRITE',
            error: 'download failed',
            started_at: '2026-03-02T10:00:00Z',
          }),
        ]),
      ),
    )

    const user = userEvent.setup()
    renderPage('/admin/ingest-runs?source_type=wykaz')

    const wrapper = await screen.findByTestId('ingest-runs-table')
    expect(
      wrapper.querySelector('[data-slot="data-table"]'),
    ).toHaveAttribute('data-mode', 'cards')
    expect(
      screen.queryByRole('table', { name: 'Historia importów' }),
    ).not.toBeInTheDocument()

    const card = await screen.findByTestId('ingest-run-row')
    expect(within(card).getByText('Nieudany')).toBeInTheDocument()
    expect(within(card).getByText('Zapis')).toBeInTheDocument()
    expect(within(card).getByText('Nieznana wartość')).toBeInTheDocument()
    expect(within(card).getByText('wykaz')).toBeInTheDocument()

    await user.click(within(card).getByRole('button', { name: 'Pokaż błąd' }))
    expect(
      within(card).getByTestId('ingest-run-error-details'),
    ).toHaveTextContent('download failed')
  })

  it('replaces an out-of-range page with the last valid page, preserving filters and sort', async () => {
    const runs = Array.from({ length: 45 }, (_, index) =>
      makeRun({ id: index + 1, dataset_id: `dataset-${index}` }),
    )
    server.use(
      http.get('/api/v1/admin/ingest-runs', ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        const limit = Number(
          url.searchParams.get('limit') ?? INGEST_RUNS_PAGE_SIZE,
        )
        return HttpResponse.json(
          pagePayload(runs.slice(offset, offset + limit), 45, limit, offset),
        )
      }),
    )

    const { router } = renderApp({
      route:
        '/admin/ingest-runs?status=FAILED&source_type=osm&sort=status&order=asc&page=99',
    })

    expect(await screen.findByText('dataset-40')).toBeInTheDocument()
    expect(router.state.location.search).toBe(
      '?status=FAILED&source_type=osm&sort=status&order=asc&page=3',
    )
    expect(await screen.findByText('Strona 3 z 3')).toBeInTheDocument()
    expect(
      screen.queryByText('Brak importów do wyświetlenia.'),
    ).not.toBeInTheDocument()
    await waitFor(() => {
      expect(requests.map((url) => url.searchParams.get('offset'))).toEqual([
        String((99 - 1) * INGEST_RUNS_PAGE_SIZE),
        String((3 - 1) * INGEST_RUNS_PAGE_SIZE),
      ])
    })
    await new Promise((resolve) => setTimeout(resolve, 30))
    expect(requests).toHaveLength(2)

    await act(async () => {
      await router.navigate(-1)
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?status=FAILED&source_type=osm&sort=status&order=asc&page=3',
      )
    })
  })

  it('keeps the URL and empty state when an out-of-range page has total=0', async () => {
    server.use(ingestHandler(() => pagePayload([], 0)))
    const { router } = renderApp({
      route: '/admin/ingest-runs?status=FAILED&page=4',
    })

    expect(
      await screen.findByText('Brak importów do wyświetlenia.'),
    ).toBeInTheDocument()
    expect(router.state.location.search).toBe(
      '?status=FAILED&page=4',
    )
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
    await new Promise((resolve) => setTimeout(resolve, 30))
    expect(requests).toHaveLength(1)
    expect(router.state.location.search).toBe(
      '?status=FAILED&page=4',
    )
  })

  it('keeps the last known table when a background refetch fails', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
    let calls = 0

    server.use(
      http.get('/api/v1/admin/ingest-runs', ({ request }) => {
        requests.push(new URL(request.url))
        calls += 1
        if (calls === 1) {
          return HttpResponse.json({
            ...pagePayload([
              makeRun({
                id: 1,
                status: 'RUNNING',
                phase: 'WRITE',
                finished_at: null,
              }),
            ]),
          })
        }
        return HttpResponse.json(
          { error: { code: 'internal', message: 'baza danych niedostępna' } },
          { status: 500 },
        )
      }),
    )

    renderPage()
    expect(await screen.findByTestId('ingest-runs-table')).toBeInTheDocument()
    expect(screen.getAllByText('W toku').length).toBeGreaterThan(0)

    await act(async () => {
      await vi.advanceTimersByTimeAsync(5_000)
    })

    expect(
      await screen.findByText(
        'Nie udało się odświeżyć historii importów. Pokazuję ostatnie znane dane.',
      ),
    ).toBeInTheDocument()
    expect(screen.getByTestId('ingest-runs-table')).toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
  })
})
