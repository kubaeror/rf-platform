import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { Route, Routes } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { RequireAdmin } from '@/features/auth/RequireAdmin'
import { RequireAuth } from '@/features/auth/RequireAuth'
import {
  formatWorkerAge,
  formatWorkerInterval,
  formatWorkerRetention,
  groupWorkersByCategory,
  workerFetchModeLabel,
  workerHealthLabel,
  workerKindBadgeLabel,
  WORKER_CATEGORY_ORDER,
  WORKER_DATA_CATEGORIES,
} from '@/features/admin/workers/useWorkers'
import { WorkersPage as AdminWorkersPage } from '@/features/admin/workers/WorkersPage'
import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type {
  Role,
  WorkerRunSummary,
  WorkerStatus,
} from '@/types/api'

const requests: URL[] = []
const detailRequests: URL[] = []

beforeAll(() => {
  // Radix Dialog, Sheet, and Select use pointer-capture and scroll APIs that
  // jsdom does not implement.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  requests.length = 0
  detailRequests.length = 0
})

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  document.cookie = 'rf_csrf=; Max-Age=0; path=/'
})

function makeWorker(overrides: Partial<WorkerStatus> = {}): WorkerStatus {
  const base: WorkerStatus = {
    worker: 'brandmeister',
    source_key: 'BRANDMEISTER',
    source_name: 'BrandMeister',
    category: 'LIVE_RF',
    data_category: 'LIVE_NODES',
    worker_kind: 'LIVE_POLL',
    fetch_mode: 'HTTP_JSON',
    deployment_kind: 'interval',
    health_mode: 'interval',
    endpoint: 'https://api.example.test/v2/device?***',
    schedule: 'every 90s',
    priority: 10,
    enabled: true,
    needs_network: true,
    needs_secrets: false,
    secret_env_prefix: null,
    retention_days: 7,
    status: 'OK',
    expected_interval_secs: 90,
    last_started_at: '2026-11-30T11:58:00Z',
    last_finished_at: '2026-11-30T11:58:30Z',
    last_success_at: '2026-11-30T11:58:30Z',
    last_error: null,
    items_seen: 120,
    items_changed: 4,
    age_seconds: 30,
    healthy: true,
    has_run: true,
    has_catalog: true,
  }

  return Object.assign(base, overrides)
}

function makeRun(overrides: Partial<WorkerRunSummary> = {}): WorkerRunSummary {
  return {
    id: 1,
    worker: 'brandmeister',
    started_at: '2026-11-30T11:58:00Z',
    finished_at: '2026-11-30T11:58:30Z',
    status: 'OK',
    items_seen: 120,
    items_changed: 4,
    error: null,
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

function workersHandler(getWorkers: () => WorkerStatus[]) {
  return http.get('/api/v1/admin/workers', ({ request }) => {
    requests.push(new URL(request.url))

    return HttpResponse.json({ workers: getWorkers() })
  })
}

function workerDetailHandler(
  getWorker: (worker: string) => WorkerStatus | undefined,
  getRuns: (worker: string) => WorkerRunSummary[] = () => [],
) {
  return http.get('/api/v1/admin/workers/:worker', ({ params, request }) => {
    const name = String(params.worker)
    detailRequests.push(new URL(request.url))
    const worker = getWorker(name)

    if (!worker) {
      return HttpResponse.json(
        { error: { code: 'not_found', message: 'nie znaleziono workera' } },
        { status: 404 },
      )
    }

    return HttpResponse.json({ worker, runs: getRuns(name) })
  })
}

function renderPage(route = '/admin/workers') {
  return renderWithProviders(
    <Routes>
      <Route element={<RequireAuth />}>
        <Route element={<RequireAdmin />}>
          <Route path="*" element={<AdminWorkersPage />} />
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

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  combobox: string,
  option: string,
) {
  await user.click(screen.getByRole('combobox', { name: combobox }))
  await user.click(await screen.findByRole('option', { name: option }))
}

describe('groupWorkersByCategory', () => {
  it('orders categories canonically and keeps unknown categories last', () => {
    const groups = groupWorkersByCategory([
      makeWorker({ worker: 'unknown-b', category: 'UNCATEGORIZED' }),
      makeWorker({ worker: 'derived', category: 'DERIVED' }),
      makeWorker({ worker: 'unknown-a', category: 'SOMETHING_NEW' }),
      makeWorker({ worker: 'uke', category: 'UKE_PL' }),
      makeWorker({ worker: 'unknown-c', category: 'UNCATEGORIZED' }),
    ])

    expect(groups.map((group) => group.category)).toEqual([
      'UKE_PL',
      'DERIVED',
      'UNCATEGORIZED',
      'SOMETHING_NEW',
    ])
    expect(groups[2].workers.map((worker) => worker.worker)).toEqual([
      'unknown-b',
      'unknown-c',
    ])
  })

  it('keeps the rows inside a group in API order', () => {
    const groups = groupWorkersByCategory([
      makeWorker({ worker: 'z-worker', category: 'LIVE_RF' }),
      makeWorker({ worker: 'a-worker', category: 'LIVE_RF' }),
    ])

    expect(groups[0].workers.map((worker) => worker.worker)).toEqual([
      'z-worker',
      'a-worker',
    ])
  })

  it('reverses only the canonical groups for desc and keeps unknowns last', () => {
    const groups = groupWorkersByCategory(
      [
        makeWorker({ worker: 'unknown-b', category: 'UNCATEGORIZED' }),
        makeWorker({ worker: 'derived', category: 'DERIVED' }),
        makeWorker({ worker: 'new', category: 'SOMETHING_NEW' }),
        makeWorker({ worker: 'uke', category: 'UKE_PL' }),
      ],
      'desc',
    )

    expect(groups.map((group) => group.category)).toEqual([
      'DERIVED',
      'UKE_PL',
      'UNCATEGORIZED',
      'SOMETHING_NEW',
    ])
  })
})

describe('worker formatting helpers', () => {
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

  it('maps worker kinds and fetch modes to Polish labels', () => {
    expect(workerKindBadgeLabel('DERIVED')).toBe('Pochodny')
    expect(workerKindBadgeLabel('EXPORT')).toBe('Eksport')
    expect(workerKindBadgeLabel('BATCH_INGEST')).toBe('Import wsadowy')
    expect(workerKindBadgeLabel('UNKNOWN')).toBe('Nieznany')
    expect(workerFetchModeLabel('HTTP_JSON')).toBe('HTTP (JSON)')
    expect(workerFetchModeLabel('HTTP_PAGE')).toBe('HTTP (strona)')
    expect(workerFetchModeLabel('WEBSOCKET')).toBe('WebSocket')
    expect(workerFetchModeLabel('MQTT')).toBe('MQTT')
    expect(workerFetchModeLabel('DATABASE')).toBe('Baza danych')
    expect(workerFetchModeLabel('COMPUTE')).toBe('Obliczenia')
    expect(workerFetchModeLabel('FILE')).toBe('Plik')
    expect(workerFetchModeLabel('S3')).toBe('S3')
    expect(workerFetchModeLabel('MANUAL')).toBe('Ręczny')
    expect(workerFetchModeLabel('CUSTOM_MODE')).toBe('Nieznana wartość')
  })

  it('formats retention windows', () => {
    expect(formatWorkerRetention(1)).toBe('1 dzień')
    expect(formatWorkerRetention(7)).toBe('7 dni')
    expect(formatWorkerRetention(null)).toBe('—')
    expect(formatWorkerRetention(0)).toBe('—')
  })
})

describe('AdminWorkersPage', () => {
  it('groups workers by category in canonical order with UNCATEGORIZED last', async () => {
    const categories = [
      'DERIVED',
      'UKE_OPEN_DATA',
      'LIVE_RF',
      'UKE_PL',
      'GEOSPATIAL',
      'EXTERNAL_STATIC',
      'DMR_NETWORKS',
      'MESH_LORA',
      'ENVIRONMENT',
      'BROADCAST',
      'AMATEUR',
      'MARITIME',
      'SPECTRUM',
      'CELLULAR',
      'UNCATEGORIZED',
    ]

    server.use(
      workersHandler(() =>
        categories.map((category, index) =>
          makeWorker({ worker: `worker-${index}`, category }),
        ),
      ),
    )

    renderPage()

    expect(
      await screen.findByRole('heading', { name: 'Workery' }),
    ).toBeInTheDocument()
    expect(await screen.findByTestId('workers-table')).toBeInTheDocument()

    expect(
      screen.getAllByTestId('worker-category-heading').map((heading) =>
        heading.getAttribute('data-category'),
      ),
    ).toEqual([...WORKER_CATEGORY_ORDER, 'UNCATEGORIZED'])
    expect(screen.getAllByTestId('worker-row')).toHaveLength(15)
  })

  it('summarizes fleet health and lifecycle counts', async () => {
    server.use(
      workersHandler(() => [
        makeWorker({ worker: 'healthy-worker' }),
        makeWorker({
          worker: 'unhealthy-worker',
          status: 'FAILED',
          healthy: false,
          last_error: 'boom',
        }),
        makeWorker({
          worker: 'disabled-worker',
          enabled: false,
          has_run: false,
          healthy: null,
          status: 'NEVER',
        }),
      ]),
    )

    renderPage()

    await screen.findByTestId('workers-table')
    const summary = await screen.findByTestId('worker-fleet-summary')
    const metric = (key: string) =>
      summary.querySelector(`[data-metric="${key}"] dd`)

    expect(metric('total')).toHaveTextContent('3')
    expect(metric('enabled')).toHaveTextContent('2')
    expect(metric('healthy')).toHaveTextContent('1')
    expect(metric('unhealthy')).toHaveTextContent('1')
    expect(metric('notRun')).toHaveTextContent('1')
    expect(metric('disabled')).toHaveTextContent('1')
  })

  it('renders category groups in canonical order for asc and reversed for desc', async () => {
    const categories = [...WORKER_CATEGORY_ORDER, 'UNCATEGORIZED']

    server.use(
      workersHandler(() =>
        categories.map((category, index) =>
          makeWorker({ worker: `worker-${index}`, category }),
        ),
      ),
    )

    const user = userEvent.setup()
    renderPage()

    await screen.findByTestId('workers-table')

    const headings = () =>
      screen
        .getAllByTestId('worker-category-heading')
        .map((heading) => heading.getAttribute('data-category'))

    expect(headings()).toEqual([...WORKER_CATEGORY_ORDER, 'UNCATEGORIZED'])

    await user.click(
      screen.getByRole('button', { name: 'Kategoria — sortuj' }),
    )

    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('sort')).toBe('category')
      expect(requests.at(-1)?.searchParams.get('order')).toBe('asc')
    })
    await screen.findByTestId('workers-table')
    expect(headings()).toEqual([...WORKER_CATEGORY_ORDER, 'UNCATEGORIZED'])

    await user.click(
      screen.getByRole('button', { name: 'Kategoria — sortuj' }),
    )

    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('sort')).toBe('category')
      expect(requests.at(-1)?.searchParams.get('order')).toBe('desc')
    })
    await waitFor(() =>
      expect(headings()).toEqual([
        ...[...WORKER_CATEGORY_ORDER].reverse(),
        'UNCATEGORIZED',
      ]),
    )
  })

  it('offers the AMATEUR category in the worker category filter', async () => {
    server.use(workersHandler(() => [makeWorker({ category: 'AMATEUR' })]))

    const user = userEvent.setup()
    renderPage()

    await screen.findByTestId('workers-table')
    await selectOption(user, 'Filtr kategorii', 'Służba amatorska')

    await waitFor(() =>
      expect(requests.at(-1)?.searchParams.get('category')).toBe('AMATEUR'),
    )

    await selectOption(user, 'Filtr danych', 'Służba amatorska')

    await waitFor(() =>
      expect(requests.at(-1)?.searchParams.get('data_category')).toBe(
        'AMATEUR',
      ),
    )
  })

  it('keeps MARITIME, SPECTRUM, and CELLULAR in the worker category lists', () => {
    expect(WORKER_CATEGORY_ORDER).toContain('MARITIME')
    expect(WORKER_CATEGORY_ORDER).toContain('SPECTRUM')
    expect(WORKER_CATEGORY_ORDER).toContain('CELLULAR')
    expect(WORKER_DATA_CATEGORIES).toContain('MARITIME')
    expect(WORKER_DATA_CATEGORIES).toContain('SPECTRUM')
    expect(WORKER_DATA_CATEGORIES).toContain('CELL_SITES')
  })

  it('sends the selected filters and the debounced search to the API', async () => {
    server.use(workersHandler(() => [makeWorker()]))

    const user = userEvent.setup()
    renderPage()

    await screen.findByTestId('workers-table')

    await selectOption(user, 'Filtr kategorii', 'Rejestry UKE')
    await waitFor(() =>
      expect(requests.at(-1)?.searchParams.get('category')).toBe('UKE_PL'),
    )

    await selectOption(user, 'Filtr danych', 'Stacje')
    await waitFor(() =>
      expect(requests.at(-1)?.searchParams.get('data_category')).toBe(
        'STATIONS',
      ),
    )

    await selectOption(user, 'Filtr rodzaju', 'Import wsadowy')
    await waitFor(() =>
      expect(requests.at(-1)?.searchParams.get('kind')).toBe('BATCH_INGEST'),
    )

    await selectOption(user, 'Filtr statusu', 'Nieudany')
    await waitFor(() =>
      expect(requests.at(-1)?.searchParams.get('status')).toBe('FAILED'),
    )

    await selectOption(user, 'Filtr flagi', 'Wyłączone')
    await waitFor(() =>
      expect(requests.at(-1)?.searchParams.get('enabled')).toBe('false'),
    )

    await user.type(screen.getByLabelText('Szukaj workera'), 'brand')

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('q')).toBe('brand')
      expect(last?.searchParams.get('category')).toBe('UKE_PL')
      expect(last?.searchParams.get('data_category')).toBe('STATIONS')
      expect(last?.searchParams.get('kind')).toBe('BATCH_INGEST')
      expect(last?.searchParams.get('status')).toBe('FAILED')
      expect(last?.searchParams.get('enabled')).toBe('false')
      expect(last?.searchParams.get('sort')).toBeNull()
      expect(last?.searchParams.get('order')).toBeNull()
    })
  })

  it('sorts from column headers, toggles direction, and sets aria-sort', async () => {
    server.use(workersHandler(() => [makeWorker()]))

    const user = userEvent.setup()
    renderPage()

    await screen.findByTestId('workers-table')

    const workerHeader = screen.getByRole('columnheader', { name: /Nazwa workera/ })
    const categoryHeader = screen.getByRole('columnheader', {
      name: /Kategoria/,
    })
    const intervalHeader = screen.getByRole('columnheader', {
      name: /Interwał/,
    })
    const changedHeader = screen.getByRole('columnheader', {
      name: /Zmienione/,
    })

    expect(categoryHeader).toHaveAttribute('aria-sort', 'none')
    expect(workerHeader).toHaveAttribute('aria-sort', 'none')
    expect(intervalHeader).toHaveAttribute('aria-sort', 'none')
    expect(changedHeader).toHaveAttribute('aria-sort', 'none')

    await user.click(screen.getByRole('button', { name: 'Nazwa workera — sortuj' }))

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('sort')).toBe('worker')
      expect(last?.searchParams.get('order')).toBe('asc')
    })
    expect(
      screen.getByRole('columnheader', { name: /Nazwa workera/ }),
    ).toHaveAttribute('aria-sort', 'ascending')
    expect(
      screen.getByRole('columnheader', { name: /Kategoria/ }),
    ).toHaveAttribute('aria-sort', 'none')

    await user.click(screen.getByRole('button', { name: 'Nazwa workera — sortuj' }))

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('sort')).toBe('worker')
      expect(last?.searchParams.get('order')).toBe('desc')
    })
    expect(
      screen.getByRole('columnheader', { name: /Nazwa workera/ }),
    ).toHaveAttribute('aria-sort', 'descending')

    await user.click(
      screen.getByRole('button', { name: 'Ostatni sukces — sortuj' }),
    )

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('sort')).toBe('last_success_at')
      expect(last?.searchParams.get('order')).toBe('desc')
    })
    expect(
      screen.getByRole('columnheader', { name: /Ostatni sukces/ }),
    ).toHaveAttribute('aria-sort', 'descending')

    await user.click(screen.getByRole('button', { name: 'Widziane — sortuj' }))

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('sort')).toBe('items_seen')
      expect(last?.searchParams.get('order')).toBe('desc')
    })

    await user.click(screen.getByRole('button', { name: 'Interwał — sortuj' }))

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('sort')).toBe('expected_interval_secs')
      expect(last?.searchParams.get('order')).toBe('asc')
    })
    expect(
      screen.getByRole('columnheader', { name: /Interwał/ }),
    ).toHaveAttribute('aria-sort', 'ascending')

    await user.click(screen.getByRole('button', { name: 'Zmienione — sortuj' }))

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('sort')).toBe('items_changed')
      expect(last?.searchParams.get('order')).toBe('desc')
    })
    expect(
      screen.getByRole('columnheader', { name: /Zmienione/ }),
    ).toHaveAttribute('aria-sort', 'descending')

    await user.click(
      screen.getByRole('button', { name: 'Kategoria — sortuj' }),
    )

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('sort')).toBe('category')
      expect(last?.searchParams.get('order')).toBe('asc')
    })
  })

  it('shows FETCH and DERIVED badges plus compact fetch modes', async () => {
    server.use(
      workersHandler(() => [
        makeWorker({
          worker: 'fetch-worker',
          category: 'LIVE_RF',
          worker_kind: 'LIVE_POLL',
          fetch_mode: 'HTTP_JSON',
        }),
        makeWorker({
          worker: 'derived-worker',
          category: 'GEOSPATIAL',
          worker_kind: 'DERIVED',
          fetch_mode: 'COMPUTE',
        }),
      ]),
    )

    renderPage()

    const rows = await screen.findAllByTestId('worker-row')
    const fetchRow = rows.find(
      (row) => row.getAttribute('data-worker') === 'fetch-worker',
    )
    const derivedRow = rows.find(
      (row) => row.getAttribute('data-worker') === 'derived-worker',
    )

    expect(fetchRow).toBeDefined()
    expect(derivedRow).toBeDefined()

    expect(
      within(fetchRow!).getByText('Odpytywanie na żywo'),
    ).toBeInTheDocument()
    expect(within(fetchRow!).getByText('HTTP (JSON)')).toBeInTheDocument()
    expect(within(derivedRow!).getByText('Pochodny')).toBeInTheDocument()
    expect(within(derivedRow!).getByText('Obliczenia')).toBeInTheDocument()
    expect(within(fetchRow!).queryByText('FETCH')).not.toBeInTheDocument()
    expect(within(derivedRow!).queryByText('DERIVED')).not.toBeInTheDocument()
  })

  it('keeps not-yet-run catalog rows visible', async () => {
    server.use(
      workersHandler(() => [
        makeWorker({
          worker: 'catalog-only',
          status: 'UNKNOWN',
          expected_interval_secs: 0,
          last_started_at: null,
          last_finished_at: null,
          last_success_at: null,
          items_seen: 0,
          items_changed: 0,
          age_seconds: null,
          healthy: null,
          has_run: false,
        }),
      ]),
    )

    renderPage()

    const row = await screen.findByTestId('worker-row')
    expect(within(row).getByText('catalog-only')).toBeInTheDocument()
    expect(within(row).getAllByText('Jeszcze nie uruchomiono')).toHaveLength(2)
    expect(within(row).getAllByText('—').length).toBeGreaterThan(0)
  })

  it('labels a heartbeat-only row neutrally and hides the catalog toggle', async () => {
    const worker = makeWorker({
      worker: 'legacy-worker',
      source_key: null,
      source_name: null,
      category: 'UNCATEGORIZED',
      data_category: 'UNCATEGORIZED',
      worker_kind: 'UNKNOWN',
      fetch_mode: 'UNKNOWN',
      deployment_kind: 'UNKNOWN',
      health_mode: 'UNKNOWN',
      enabled: false,
      has_catalog: false,
      status: 'OK',
      healthy: true,
    })

    server.use(
      workersHandler(() => [worker]),
      workerDetailHandler(() => worker),
    )

    const user = userEvent.setup()
    renderPage()

    const row = await screen.findByTestId('worker-row')
    expect(within(row).getByText('Brak wpisu w katalogu')).toBeInTheDocument()
    expect(within(row).queryByText('Wyłączony')).not.toBeInTheDocument()
    expect(within(row).queryByText('FETCH')).not.toBeInTheDocument()
    expect(within(row).queryByText('UNKNOWN')).not.toBeInTheDocument()
    expect(within(row).getAllByText('Nieznany')).toHaveLength(2)

    await user.click(
      screen.getByRole('button', { name: 'Szczegóły workera legacy-worker' }),
    )

    const drawer = await screen.findByTestId('worker-detail-drawer')
    expect(
      within(drawer).getByTestId('worker-no-catalog-note'),
    ).toHaveTextContent('Proces nie ma wpisu w katalogu')
    expect(
      within(drawer).queryByTestId('worker-catalog-flag'),
    ).not.toBeInTheDocument()
    expect(
      within(drawer).queryByRole('button', { name: /flagę/ }),
    ).not.toBeInTheDocument()
    expect(within(drawer).getByText('Brak wpisu w katalogu')).toBeInTheDocument()
  })

  it('opens the detail drawer with a redacted endpoint and recent runs', async () => {
    const worker = makeWorker({
      worker: 'web-sdr',
      source_key: 'WEBSDR',
      source_name: 'WebSDR',
      endpoint: 'https://sdr.example.test/api?token=***',
      schedule: 'every 300s',
      retention_days: 14,
      last_error: 'connection refused',
    })
    const runs = [
      makeRun({
        id: 2,
        worker: 'web-sdr',
        status: 'FAILED',
        items_seen: 0,
        items_changed: 0,
        error: 'timeout',
        started_at: '2026-11-30T12:00:00Z',
        finished_at: '2026-11-30T12:01:00Z',
      }),
      makeRun({ id: 1, worker: 'web-sdr' }),
    ]

    server.use(
      workersHandler(() => [worker]),
      workerDetailHandler(() => worker, () => runs),
    )

    const user = userEvent.setup()
    renderPage()

    await screen.findByTestId('workers-table')
    await user.click(
      screen.getByRole('button', { name: 'Szczegóły workera web-sdr' }),
    )

    const drawer = await screen.findByTestId('worker-detail-drawer')
    expect(within(drawer).getByText('web-sdr')).toBeInTheDocument()
    expect(within(drawer).getAllByText('WebSDR').length).toBeGreaterThan(0)
    expect(within(drawer).getByText('WEBSDR')).toBeInTheDocument()
    expect(
      within(drawer).getByText('Punkt końcowy (zredagowany przez API)'),
    ).toBeInTheDocument()
    expect(
      within(drawer).queryByText('Endpoint (zredagowany przez API)'),
    ).not.toBeInTheDocument()
    expect(
      within(drawer).getByText('https://sdr.example.test/api?token=***'),
    ).toBeInTheDocument()
    expect(within(drawer).getByText('every 300s')).toBeInTheDocument()
    expect(within(drawer).getByText('14 dni')).toBeInTheDocument()
    expect(within(drawer).getByText('connection refused')).toBeInTheDocument()

    const runsTable = within(drawer).getByTestId('worker-runs-table')
    const runRows = within(runsTable).getAllByTestId('worker-run-row')
    expect(runRows).toHaveLength(2)
    expect(within(runRows[0]).getByText('Nieudany')).toBeInTheDocument()
    expect(within(runRows[0]).getByText('timeout')).toBeInTheDocument()
    expect(within(runRows[1]).getByText('Działa')).toBeInTheDocument()

    expect(detailRequests).toHaveLength(1)
    expect(detailRequests[0].pathname).toBe(
      '/api/v1/admin/workers/web-sdr',
    )
  })

  it('shows a not-yet-run worker in the detail drawer', async () => {
    const worker = makeWorker({
      worker: 'catalog-only',
      last_started_at: null,
      last_finished_at: null,
      last_success_at: null,
      age_seconds: null,
      healthy: null,
      has_run: false,
    })

    server.use(
      workersHandler(() => [worker]),
      workerDetailHandler(() => worker),
    )

    const user = userEvent.setup()
    renderPage()

    await screen.findByTestId('workers-table')
    await user.click(
      screen.getByRole('button', {
        name: 'Szczegóły workera catalog-only',
      }),
    )

    const drawer = await screen.findByTestId('worker-detail-drawer')
    expect(
      within(drawer).getByText('Proces jeszcze nie był uruchamiany.'),
    ).toBeInTheDocument()
    expect(
      within(drawer).getAllByText('Jeszcze nie uruchomiono').length,
    ).toBeGreaterThan(0)
    expect(
      within(drawer).queryByTestId('worker-runs-table'),
    ).not.toBeInTheDocument()
  })

  it('requires confirmation before toggling the catalog flag', async () => {
    let patchCalls = 0

    server.use(
      workersHandler(() => [makeWorker()]),
      workerDetailHandler(() => makeWorker()),
      http.patch('/api/v1/admin/workers/:worker', () => {
        patchCalls += 1

        return HttpResponse.json(makeWorker({ enabled: false }))
      }),
    )

    const user = userEvent.setup()
    renderPage()

    await screen.findByTestId('workers-table')
    await user.click(
      screen.getByRole('button', { name: 'Szczegóły workera brandmeister' }),
    )
    await screen.findByTestId('worker-detail-drawer')

    await user.click(screen.getByRole('button', { name: 'Wyłącz flagę' }))

    expect(
      await screen.findByTestId('worker-flag-confirm'),
    ).toBeInTheDocument()
    expect(patchCalls).toBe(0)

    expect(screen.getAllByRole('dialog')).toHaveLength(1)
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    await waitFor(() =>
      expect(screen.getByRole('button', { name: 'Anuluj' })).toHaveFocus(),
    )
    await user.click(screen.getByRole('button', { name: 'Anuluj' }))

    await waitFor(() =>
      expect(
        screen.queryByTestId('worker-flag-confirm'),
      ).not.toBeInTheDocument(),
    )
    expect(patchCalls).toBe(0)
    expect(screen.getByTestId('worker-detail-drawer')).toBeInTheDocument()
    await waitFor(() =>
      expect(
        screen.getByRole('button', { name: 'Wyłącz flagę' }),
      ).toHaveFocus(),
    )
  })

  it('sends the catalog flag PATCH with CSRF and updates after refetch', async () => {
    document.cookie = 'rf_csrf=csrf-123'
    let enabled = true
    let captured: Request | null = null

    const currentWorker = () => makeWorker({ enabled })

    server.use(
      workersHandler(() => [currentWorker()]),
      workerDetailHandler(() => currentWorker()),
      http.patch('/api/v1/admin/workers/:worker', async ({ request }) => {
        captured = request.clone()
        const body = (await request.json()) as { enabled: boolean }
        enabled = body.enabled

        return HttpResponse.json(currentWorker())
      }),
    )

    const user = userEvent.setup()
    renderPage()

    await screen.findByTestId('workers-table')
    await user.click(
      screen.getByRole('button', { name: 'Szczegóły workera brandmeister' }),
    )
    const drawer = await screen.findByTestId('worker-detail-drawer')
    expect(within(drawer).getByText('Włączony')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Wyłącz flagę' }))
    await screen.findByTestId('worker-flag-confirm')
    await user.click(screen.getByRole('button', { name: 'Zapisz flagę' }))

    await waitFor(() => expect(captured).not.toBeNull())
    expect(captured!.method).toBe('PATCH')
    expect(captured!.headers.get('x-csrf-token')).toBe('csrf-123')
    expect(await captured!.json()).toEqual({ enabled: false })

    await waitFor(() =>
      expect(
        within(screen.getByTestId('worker-detail-drawer')).getByText(
          'Wyłączony',
        ),
      ).toBeInTheDocument(),
    )

    await user.keyboard('{Escape}')

    await waitFor(() =>
      expect(
        within(screen.getByTestId('worker-row')).getByText('Wyłączony'),
      ).toBeInTheDocument(),
    )
  })

  it('disables the confirmation while the PATCH is pending', async () => {
    document.cookie = 'rf_csrf=csrf-123'
    let release: (() => void) | null = null
    const gate = new Promise<void>((resolve) => {
      release = resolve
    })
    let enabled = true

    const currentWorker = () => makeWorker({ enabled })

    server.use(
      workersHandler(() => [currentWorker()]),
      workerDetailHandler(() => currentWorker()),
      http.patch('/api/v1/admin/workers/:worker', async ({ request }) => {
        const body = (await request.json()) as { enabled: boolean }
        await gate
        enabled = body.enabled

        return HttpResponse.json(currentWorker())
      }),
    )

    const user = userEvent.setup()
    renderPage()

    await screen.findByTestId('workers-table')
    await user.click(
      screen.getByRole('button', { name: 'Szczegóły workera brandmeister' }),
    )
    await screen.findByTestId('worker-detail-drawer')
    await user.click(screen.getByRole('button', { name: 'Wyłącz flagę' }))
    await screen.findByTestId('worker-flag-confirm')
    await user.click(screen.getByRole('button', { name: 'Zapisz flagę' }))

    expect(
      await screen.findByRole('button', { name: 'Zapisywanie…' }),
    ).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Anuluj' })).toBeDisabled()

    release!()

    await waitFor(() =>
      expect(
        within(screen.getByTestId('worker-detail-drawer')).getByText(
          'Wyłączony',
        ),
      ).toBeInTheDocument(),
    )
  })

  it('shows access denied to a normal user', async () => {
    server.use(meHandler('user'), workersHandler(() => [makeWorker()]))

    renderPage()

    expect(await screen.findByTestId('access-denied')).toHaveTextContent(
      'Brak dostępu',
    )
    expect(screen.queryByTestId('workers-table')).not.toBeInTheDocument()
    expect(requests).toHaveLength(0)
  })

  it('refetches every 15 seconds', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
    server.use(workersHandler(() => [makeWorker()]))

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
    server.use(workersHandler(() => [makeWorker()]))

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
        'Nie udało się odświeżyć katalogu workerów. Pokazuję ostatnie znane dane.',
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

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('baza danych niedostępna')
    expect(screen.queryByTestId('workers-table')).not.toBeInTheDocument()
    expect(screen.queryByText('Katalog workerów jest pusty.')).not.toBeInTheDocument()

    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(await screen.findByTestId('workers-table')).toBeInTheDocument()
    expect(screen.getByText('brandmeister')).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('shows a loading state before the catalog arrives', async () => {
    let release: (() => void) | null = null
    const gate = new Promise<void>((resolve) => {
      release = resolve
    })

    server.use(
      http.get('/api/v1/admin/workers', async () => {
        await gate

        return HttpResponse.json({ workers: [] })
      }),
    )

    renderPage()

    expect(
      await screen.findByRole('status', { name: 'Ładowanie…' }),
    ).toBeInTheDocument()

    release!()

    expect(
      await screen.findByText('Katalog workerów jest pusty.'),
    ).toBeInTheDocument()
  })

  it('shows a clear empty state', async () => {
    server.use(workersHandler(() => []))

    renderPage()

    expect(
      await screen.findByText('Katalog workerów jest pusty.'),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('workers-table')).not.toBeInTheDocument()
  })

  it('shows a filtered empty state', async () => {
    server.use(workersHandler(() => []))

    const user = userEvent.setup()
    renderPage()

    await screen.findByText('Katalog workerów jest pusty.')
    await selectOption(user, 'Filtr kategorii', 'Rejestry UKE')

    expect(
      await screen.findByText('Brak workerów spełniających wybrane filtry.'),
    ).toBeInTheDocument()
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

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeInTheDocument()
  })

  it('restores filters, search and sort from the URL and debounces trimmed search', async () => {
    const user = userEvent.setup()
    server.use(workersHandler(() => [makeWorker()]))

    const { router } = renderApp({
      route: '/admin/workers?q=brand&category=UKE_PL&data_category=STATIONS&kind=BATCH_INGEST&status=FAILED&enabled=false&sort=worker&order=desc',
    })

    expect(
      await screen.findByRole('searchbox', { name: 'Szukaj workera' }),
    ).toHaveValue('brand')
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('q')).toBe('brand')
      expect(last?.searchParams.get('category')).toBe('UKE_PL')
      expect(last?.searchParams.get('data_category')).toBe('STATIONS')
      expect(last?.searchParams.get('kind')).toBe('BATCH_INGEST')
      expect(last?.searchParams.get('status')).toBe('FAILED')
      expect(last?.searchParams.get('enabled')).toBe('false')
      expect(last?.searchParams.get('sort')).toBe('worker')
      expect(last?.searchParams.get('order')).toBe('desc')
    })

    await selectOption(user, 'Filtr kategorii', 'Wszystkie kategorie')
    await waitFor(() =>
      expect(
        new URLSearchParams(router.state.location.search).has('category'),
      ).toBe(false),
    )

    await act(async () => {
      await router.navigate(-1)
    })
    await waitFor(() =>
      expect(router.state.location.search).toContain('category=UKE_PL'),
    )

    const requestCount = requests.length
    const searchbox = screen.getByRole('searchbox', { name: 'Szukaj workera' })
    fireEvent.change(searchbox, { target: { value: 'brandmeister ' } })
    expect(searchbox).toHaveValue('brandmeister ')
    expect(requests.length).toBe(requestCount)
    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('q')).toBe('brandmeister')
    })
    expect(searchbox).toHaveValue('brandmeister ')
  })

  it('drops invalid params, omits defaults, and clears filters', async () => {
    server.use(workersHandler(() => [makeWorker()]))
    const user = userEvent.setup()
    const { router } = renderApp({
      route: '/admin/workers?category=NOPE&status=bad&enabled=maybe&sort=nope&order=up&q=%20&extra=1',
    })

    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('category')).toBeNull()
      expect(last?.searchParams.get('status')).toBeNull()
      expect(last?.searchParams.get('sort')).toBeNull()
      expect(last?.searchParams.get('order')).toBeNull()
      expect(last?.searchParams.get('q')).toBeNull()
    })

    await selectOption(user, 'Filtr kategorii', 'Rejestry UKE')
    await waitFor(() =>
      expect(router.state.location.search).toBe('?category=UKE_PL'),
    )

    fireEvent.change(screen.getByRole('searchbox', { name: 'Szukaj workera' }), {
      target: { value: 'brand ' },
    })
    await waitFor(() =>
      expect(router.state.location.search).toBe(
        '?q=brand&category=UKE_PL',
      ),
    )

    await user.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))
    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    expect(
      screen.getByRole('searchbox', { name: 'Szukaj workera' }),
    ).toHaveValue('')
  })

  it('renders workers as mobile cards with Polish labels and touch actions', async () => {
    installMobileMatchMedia()
    server.use(
      workersHandler(() => [
        makeWorker({
          worker: 'brandmeister',
          category: 'LIVE_RF',
          data_category: 'LIVE_NODES',
          worker_kind: 'LIVE_POLL',
          fetch_mode: 'HTTP_JSON',
        }),
      ]),
    )

    renderPage()

    const wrapper = await screen.findByTestId('workers-table')
    expect(
      wrapper.querySelector('[data-slot="data-table"]'),
    ).toHaveAttribute('data-mode', 'cards')
    expect(screen.queryByRole('table')).not.toBeInTheDocument()

    const card = await screen.findByTestId('worker-row')
    expect(within(card).getByText('BrandMeister')).toBeInTheDocument()
    expect(within(card).getByText('brandmeister')).toBeInTheDocument()
    expect(within(card).getByText('Dane na żywo (RF)')).toBeInTheDocument()
    expect(within(card).getByText('Odpytywanie na żywo')).toBeInTheDocument()
    expect(within(card).getByText('HTTP (JSON)')).toBeInTheDocument()
    expect(within(card).getByText('Działa')).toBeInTheDocument()
    expect(within(card).getByText('Zdrowy')).toBeInTheDocument()
    expect(within(card).queryByText('LIVE_POLL')).not.toBeInTheDocument()

    const details = within(card).getByRole('button', {
      name: 'Szczegóły workera brandmeister',
    })
    expect(details).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
  })
})
