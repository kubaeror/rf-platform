import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse, type JsonBodyType } from 'msw'
import { Route, Routes } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { RequireAdmin } from '@/features/auth/RequireAdmin'
import { RequireAuth } from '@/features/auth/RequireAuth'
import { UserMenu } from '@/features/shell/UserMenu'
import { AdminDataStatusPage } from '@/routes/AdminDataStatusPage'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type {
  ActiveIngestRun,
  DataStatusResponse,
  DataStatusRunRef,
  DataStatusSource,
  IngestRunSummary,
  Role,
  WorkerStatus,
} from '@/types/api'

const requests = {
  dataStatus: [] as URL[],
  ingestRuns: [] as URL[],
}

beforeAll(() => {
  // Radix DropdownMenu uses pointer-capture and scroll APIs that jsdom does not
  // implement.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  requests.dataStatus.length = 0
  requests.ingestRuns.length = 0
})

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

function makeRunRef(
  overrides: Partial<DataStatusRunRef> = {},
): DataStatusRunRef {
  return {
    id: 1,
    status: 'SUCCEEDED',
    phase: 'DONE',
    snapshot_date: '2026-11-29',
    started_at: '2026-11-30T10:00:00Z',
    finished_at: '2026-11-30T10:05:00Z',
    rows_read: 100,
    rows_skipped: 3,
    rows_deduplicated: 4,
    rows_inserted: 10,
    rows_updated: 5,
    rows_expired: 2,
    error: null,
    age_seconds: 3600,
    ...overrides,
  }
}

function makeSource(
  overrides: Partial<DataStatusSource> = {},
): DataStatusSource {
  return {
    source_type: 'RRL',
    expected: true,
    last_success: makeRunRef(),
    last_attempt: makeRunRef(),
    stale: false,
    ...overrides,
  }
}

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
    expected_interval_secs: 60,
    last_started_at: '2026-11-30T11:59:00Z',
    last_finished_at: '2026-11-30T11:59:30Z',
    last_success_at: '2026-11-30T11:59:30Z',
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

function makeIngestRun(
  overrides: Partial<IngestRunSummary> = {},
): IngestRunSummary {
  return {
    id: 1,
    source_type: 'RRL',
    dataset_id: 'rrl-2026-11-30',
    snapshot_date: '2026-11-30',
    status: 'RUNNING',
    phase: 'WRITE',
    rows_read: 1000,
    rows_skipped: 0,
    rows_deduplicated: 0,
    rows_total: 1000,
    rows_processed: 250,
    rows_inserted: 20,
    rows_updated: 5,
    rows_expired: 1,
    error: null,
    started_at: '2026-11-30T11:50:00Z',
    finished_at: null,
    last_progress_at: '2026-11-30T11:55:00Z',
    ...overrides,
  }
}

function makeActiveRun(
  overrides: Partial<ActiveIngestRun> = {},
): ActiveIngestRun {
  return {
    id: 99,
    source_type: 'SENTINEL_DATA_STATUS',
    phase: 'WRITE',
    rows_total: 10,
    rows_processed: 5,
    rows_inserted: 1,
    rows_updated: 1,
    rows_expired: 0,
    started_at: '2026-11-30T11:00:00Z',
    last_progress_at: '2026-11-30T11:59:00Z',
    elapsed_seconds: 3600,
    progress_pct: 50,
    stalled: false,
    ...overrides,
  }
}

function makeDataStatus(
  overrides: Partial<DataStatusResponse> = {},
): DataStatusResponse {
  return {
    generated_at: '2026-11-30T12:00:00Z',
    database: {
      postgres_version: '16.4',
      postgis_version: '3.4.2',
      schema_version: 42,
      size_bytes: 1_073_741_824,
    },
    counts: {
      stations: 100,
      stations_active: 90,
      stations_expired: 8,
      stations_confirmed_dead: 2,
      channels: 300,
      network_sites: 12,
      bts_sites: 10,
      opencellid_cells: 240,
      bts_canonical_sites: 7,
      bts_matched_sites: 5,
      bts_ambiguous_sites: 2,
      registry_entries: 5,
      reference_channels: 40,
      live_repeaters: 7,
      live_sondes: 3,
      web_sdrs: 4,
    },
    source_counts: [{ source_type: 'RRL', stations: 100, channels: 300 }],
    quality: {
      stations_missing_location: 6,
      stations_unknown_precision: 4,
      stations_without_channels: 2,
      sources_failing: 3,
      failed_runs_7d: 1,
    },
    active_runs: [makeActiveRun()],
    sources: [
      makeSource(),
      makeSource({
        source_type: 'PWP',
        last_success: null,
        last_attempt: null,
        stale: true,
      }),
    ],
    workers: [
      makeWorker(),
      makeWorker({
        worker: 'sondehub',
        source_key: 'SONDEHUB',
        source_name: 'SondeHub',
        data_category: 'LIVE_AIRCRAFT',
        worker_kind: 'LIVE_STREAM',
        fetch_mode: 'WEBSOCKET',
        status: 'FAILED',
        healthy: false,
        age_seconds: 600,
        items_seen: 7,
        items_changed: 0,
        last_error: 'connection refused',
      }),
    ],
    ...overrides,
  }
}

function pagePayload(items: IngestRunSummary[]) {
  return { items, total: items.length, limit: 20, offset: 0 }
}

function dataStatusHandler(payload: () => DataStatusResponse) {
  return http.get('/api/v1/admin/data-status', ({ request }) => {
    requests.dataStatus.push(new URL(request.url))

    return HttpResponse.json(payload())
  })
}

function ingestRunsHandler(payload: () => JsonBodyType) {
  return http.get('/api/v1/admin/ingest-runs', ({ request }) => {
    requests.ingestRuns.push(new URL(request.url))

    return HttpResponse.json(payload())
  })
}

function meHandler(role: Role) {
  return http.get('/api/v1/auth/me', () =>
    HttpResponse.json({
      user: { id: 'admin-1', username: 'tester', role },
    }),
  )
}

function renderPage() {
  return renderWithProviders(
    <Routes>
      <Route element={<RequireAuth />}>
        <Route element={<RequireAdmin />}>
          <Route path="*" element={<AdminDataStatusPage />} />
        </Route>
      </Route>
    </Routes>,
    { route: '/admin/data-status' },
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
 * Refetch intervals are faked, so Testing Library's `waitFor` cannot poll with
 * its own (also faked) interval. Poll with a real timeout instead.
 */
async function waitForRequestCount(collected: URL[], expected: number) {
  const deadline = Date.now() + 2_000

  while (collected.length < expected && Date.now() < deadline) {
    await new Promise((resolve) => setTimeout(resolve, 10))
  }

  expect(collected.length).toBe(expected)
}

describe('AdminDataStatusPage', () => {
  it('renders counts and database versions', async () => {
    server.use(
      dataStatusHandler(() => makeDataStatus()),
      ingestRunsHandler(() => pagePayload([])),
    )

    renderPage()

    expect(
      await screen.findByRole('heading', { name: 'Status danych' }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(
        'Pełny widok odświeżany co 60 sekund. Aktywne importy co 5 sekund.',
      ),
    ).toBeInTheDocument()

    const stations = await screen.findByTestId('summary-stations')
    expect(within(stations).getByText('100')).toBeInTheDocument()
    expect(within(stations).getByText('Aktywne: 90')).toBeInTheDocument()
    expect(within(stations).getByText('Wygasłe: 8')).toBeInTheDocument()
    expect(
      within(stations).getByText('Potwierdzona likwidacja: 2'),
    ).toBeInTheDocument()
    expect(within(screen.getByTestId('summary-channels')).getByText('300')).toBeInTheDocument()
    expect(
      within(screen.getByTestId('summary-live')).getByText(/Przemienniki/),
    ).toBeInTheDocument()

    const database = screen.getByTestId('data-status-database')
    expect(within(database).getByText('16.4')).toBeInTheDocument()
    expect(within(database).getByText('3.4.2')).toBeInTheDocument()
    expect(within(database).getByText('42')).toBeInTheDocument()
    expect(within(database).getByText('1 GB')).toBeInTheDocument()
  })

  it('renders raw UKE BTS, canonical BTS and OpenCelliD cards separately', async () => {
    server.use(
      dataStatusHandler(() => makeDataStatus()),
      ingestRunsHandler(() => pagePayload([])),
    )

    renderPage()

    const uke = await screen.findByTestId('summary-bts-uke')
    expect(within(uke).getByText('BTS UKE')).toBeInTheDocument()
    expect(within(uke).getByText('10')).toBeInTheDocument()
    expect(within(uke).getByText('Wszystkie sieci: 12')).toBeInTheDocument()

    const canonical = screen.getByTestId('summary-bts-canonical')
    expect(within(canonical).getByText('BTS połączone')).toBeInTheDocument()
    expect(within(canonical).getByText('7')).toBeInTheDocument()
    expect(
      within(canonical).getByText('Dopasowane: 5 · Wymagają weryfikacji: 2'),
    ).toBeInTheDocument()

    const opencellid = screen.getByTestId('summary-opencellid')
    expect(within(opencellid).getByText('OpenCelliD')).toBeInTheDocument()
    expect(within(opencellid).getByText('240')).toBeInTheDocument()
    expect(
      within(opencellid).getByText('Komórki MCC 260 (szacowane)'),
    ).toBeInTheDocument()

    expect(screen.queryByText('BTS / stacje bazowe')).not.toBeInTheDocument()
    expect(screen.queryByTestId('summary-bts')).not.toBeInTheDocument()
  })

  it('renders zero counts as 0 and a missing count as an em dash', async () => {
    const base = makeDataStatus()
    server.use(
      dataStatusHandler(() =>
        makeDataStatus({
          counts: {
            ...base.counts,
            bts_sites: 0,
            opencellid_cells: 0,
            bts_canonical_sites: null as unknown as number,
            bts_matched_sites: 0,
            bts_ambiguous_sites: 0,
          },
        }),
      ),
      ingestRunsHandler(() => pagePayload([])),
    )

    renderPage()

    const uke = await screen.findByTestId('summary-bts-uke')
    const canonical = screen.getByTestId('summary-bts-canonical')
    const opencellid = screen.getByTestId('summary-opencellid')

    expect(within(uke).getByText('0')).toBeInTheDocument()
    expect(
      within(canonical).getByText('Dopasowane: 0 · Wymagają weryfikacji: 0'),
    ).toBeInTheDocument()
    expect(within(canonical).getByText('—')).toBeInTheDocument()
    expect(within(opencellid).getByText('0')).toBeInTheDocument()
  })

  it('renders active run progress and stalled badge', async () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(new Date('2026-11-30T12:00:00Z'))

    server.use(
      dataStatusHandler(() => makeDataStatus()),
      ingestRunsHandler(() =>
        pagePayload([
          makeIngestRun({
            last_progress_at: '2026-11-30T11:55:00Z',
          }),
        ]),
      ),
    )

    renderPage()

    const table = await screen.findByTestId('active-ingest-runs-table')
    const row = within(table).getByTestId('active-ingest-run-row')

    expect(within(row).getByText('RRL')).toBeInTheDocument()
    expect(
      within(row).getByText('Rejestr RRL (UKE)'),
    ).toBeInTheDocument()
    expect(within(row).getByText('Zapis')).toBeInTheDocument()
    expect(within(row).getByText('25%')).toBeInTheDocument()
    expect(within(row).getAllByText('250')).toHaveLength(2)
    expect(within(row).getByText('Zawieszony')).toHaveAttribute(
      'data-variant',
      'destructive',
    )
    expect(screen.queryByText('SENTINEL_DATA_STATUS')).not.toBeInTheDocument()
  })

  it('renders stale source and missing source', async () => {
    server.use(
      dataStatusHandler(() =>
        makeDataStatus({
          sources: [
            makeSource(),
            makeSource({
              source_type: 'PWP',
              last_success: null,
              last_attempt: null,
              stale: true,
            }),
          ],
        }),
      ),
      ingestRunsHandler(() => pagePayload([])),
    )

    renderPage()

    const table = await screen.findByTestId('data-status-sources-table')
    const rows = within(table).getAllByTestId('data-status-source-row')
    expect(rows).toHaveLength(2)

    expect(within(rows[0]).getByText('RRL')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Aktualna')).toHaveAttribute(
      'data-variant',
      'success',
    )
    expect(within(rows[0]).queryByText('OK')).not.toBeInTheDocument()
    expect(within(rows[0]).getByText('Odczytane: 100')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Pominięte: 3')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Scalone: 4')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Wstawione: 10')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Zaktualizowane: 5')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Wygaszone: 2')).toBeInTheDocument()

    expect(within(rows[1]).getByText('PWP')).toBeInTheDocument()
    expect(within(rows[1]).getByText('Nieaktualna')).toHaveAttribute(
      'data-variant',
      'destructive',
    )
    expect(within(rows[1]).queryByText('STALE')).not.toBeInTheDocument()
    expect(within(rows[1]).getAllByText('Brak')).toHaveLength(2)
  })

  it('uses the last success for snapshot and counts after a failed attempt', async () => {
    server.use(
      dataStatusHandler(() =>
        makeDataStatus({
          sources: [
            makeSource({
              source_type: 'RRL',
              last_success: makeRunRef({
                id: 1,
                snapshot_date: '2026-10-01',
                started_at: '2026-11-30T10:00:00',
                finished_at: '2026-11-30T10:05:00',
                rows_read: 55,
                rows_skipped: null,
                rows_deduplicated: null,
                rows_inserted: 6,
                rows_updated: 4,
                rows_expired: 1,
              }),
              last_attempt: makeRunRef({
                id: 3,
                status: 'FAILED',
                phase: 'DOWNLOAD',
                snapshot_date: '2026-11-30',
                started_at: '2026-11-30T11:00:00',
                finished_at: '2026-11-30T11:01:00',
                rows_read: 0,
                rows_skipped: 0,
                rows_deduplicated: 0,
                rows_inserted: 0,
                rows_updated: 0,
                rows_expired: 0,
                error: 'download failed',
              }),
            }),
            makeSource({
              source_type: 'GSM',
              last_success: makeRunRef({ id: 2 }),
              last_attempt: makeRunRef({ id: 2 }),
            }),
          ],
        }),
      ),
      ingestRunsHandler(() => pagePayload([])),
    )

    renderPage()

    const table = await screen.findByTestId('data-status-sources-table')
    const rows = within(table).getAllByTestId('data-status-source-row')

    expect(within(rows[0]).getByText('download failed')).toHaveAttribute(
      'title',
      'download failed',
    )
    expect(within(rows[0]).getByText('01.10.2026')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Odczytane: 55')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Pominięte: —')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Scalone: —')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Wstawione: 6')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Zaktualizowane: 4')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Wygaszone: 1')).toBeInTheDocument()
    expect(within(rows[0]).getByText('30.11.2026 10:05')).toBeInTheDocument()
    expect(within(rows[0]).getByText('30.11.2026 11:01')).toBeInTheDocument()
    expect(within(rows[0]).queryByText('Odczytane: 0')).not.toBeInTheDocument()
    expect(
      within(rows[1]).queryByText('download failed'),
    ).not.toBeInTheDocument()
  })

  it('shows no success age for a source with only a failed attempt', async () => {
    server.use(
      dataStatusHandler(() =>
        makeDataStatus({
          sources: [
            makeSource({
              source_type: 'AIRPORT',
              last_success: null,
              last_attempt: makeRunRef({
                id: 7,
                status: 'FAILED',
                phase: 'DOWNLOAD',
                snapshot_date: '2026-11-30',
                started_at: '2026-11-30T13:00:00',
                finished_at: '2026-11-30T13:01:00',
                age_seconds: 600,
                error: 'parse failed',
              }),
            }),
          ],
        }),
      ),
      ingestRunsHandler(() => pagePayload([])),
    )

    renderPage()

    const table = await screen.findByTestId('data-status-sources-table')
    const row = within(table).getAllByTestId('data-status-source-row')[0]
    const cells = within(row).getAllByRole('cell')

    expect(cells[1]).toHaveTextContent('Brak')
    expect(cells[2]).toHaveTextContent('30.11.2026 13:01')
    expect(cells[3]).toHaveTextContent('—')
    expect(cells[4]).toHaveTextContent('—')
    expect(cells[5]).toHaveTextContent('—')
    expect(cells[6]).toHaveTextContent('parse failed')
  })

  it('renders quality cards', async () => {
    server.use(
      dataStatusHandler(() => makeDataStatus()),
      ingestRunsHandler(() => pagePayload([])),
    )

    renderPage()

    const quality = await screen.findByTestId('data-quality')
    expect(
      within(quality).getByText(
        'Metryki jakości stacji dotyczą wyłącznie aktywnych stacji; błędy źródeł i importów liczone są osobno.',
      ),
    ).toBeInTheDocument()
    expect(
      within(quality).getByTestId('data-quality-bts-note'),
    ).toHaveTextContent(
      'Pozycje OpenCelliD są szacowane, a warstwa BTS połączonych zawiera dane CC BY-SA 4.0.',
    )
    expect(within(quality).getByText('6')).toBeInTheDocument()
    expect(within(quality).getByText('4')).toBeInTheDocument()
    expect(within(quality).getByText('2')).toBeInTheDocument()
    expect(within(quality).getByText('Źródła z błędem')).toBeInTheDocument()
    const sourcesFailing = within(quality).getByTestId('quality-sources-failing')
    expect(within(sourcesFailing).getByText('3')).toBeInTheDocument()
    expect(within(quality).getByText('1')).toBeInTheDocument()
  })

  it('renders empty state', async () => {
    server.use(
      dataStatusHandler(() =>
        makeDataStatus({ sources: [], workers: [] }),
      ),
      ingestRunsHandler(() => pagePayload([])),
    )

    renderPage()

    await screen.findByRole('heading', { name: 'Status danych' })
    expect(await screen.findAllByText('Brak danych.')).toHaveLength(3)
  })

  it('renders error state with retry', async () => {
    let calls = 0
    const user = userEvent.setup()

    server.use(
      http.get('/api/v1/admin/data-status', ({ request }) => {
        requests.dataStatus.push(new URL(request.url))
        calls += 1

        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'baza danych niedostępna' } },
            { status: 500 },
          )
        }

        return HttpResponse.json(makeDataStatus())
      }),
      ingestRunsHandler(() => pagePayload([])),
    )

    renderPage()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('baza danych niedostępna')
    expect(screen.queryByTestId('summary-stations')).not.toBeInTheDocument()

    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(await screen.findByTestId('summary-stations')).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('renders live worker health', async () => {
    server.use(
      dataStatusHandler(() => makeDataStatus()),
      ingestRunsHandler(() => pagePayload([])),
    )

    renderPage()

    const table = await screen.findByTestId('data-status-workers-table')
    const rows = within(table).getAllByTestId('data-status-worker-row')
    expect(rows).toHaveLength(2)

    expect(within(rows[0]).getByText('brandmeister')).toBeInTheDocument()
    expect(within(rows[0]).getByText('BrandMeister')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Włączony')).toBeInTheDocument()
    expect(
      within(rows[0]).getByText('Odpytywanie na żywo'),
    ).toBeInTheDocument()
    expect(within(rows[0]).getByText('HTTP (JSON)')).toBeInTheDocument()
    expect(within(rows[0]).getByText('Działa')).toHaveAttribute(
      'data-variant',
      'success',
    )
    expect(within(rows[0]).getByText('Zdrowy')).toHaveAttribute(
      'data-variant',
      'success',
    )
    expect(within(rows[0]).getByText('30 s temu')).toBeInTheDocument()
    expect(within(rows[0]).queryByText('FETCH')).not.toBeInTheDocument()
    expect(within(rows[0]).queryByText('LIVE_POLL')).not.toBeInTheDocument()

    expect(within(rows[1]).getByText('sondehub')).toBeInTheDocument()
    expect(within(rows[1]).getByText('SondeHub')).toBeInTheDocument()
    expect(
      within(rows[1]).getByText('Strumień na żywo'),
    ).toBeInTheDocument()
    expect(within(rows[1]).getByText('WebSocket')).toBeInTheDocument()
    expect(within(rows[1]).getByText('Nieudany')).toHaveAttribute(
      'data-variant',
      'destructive',
    )
    expect(within(rows[1]).getByText('Niesprawny')).toHaveAttribute(
      'data-variant',
      'destructive',
    )
    expect(within(rows[1]).getByText('10 min temu')).toBeInTheDocument()
  })

  it('groups workers in canonical category order and links to the workers page', async () => {
    server.use(
      dataStatusHandler(() =>
        makeDataStatus({
          workers: [
            makeWorker({
              worker: 'derived-worker',
              category: 'DERIVED',
              worker_kind: 'DERIVED',
              fetch_mode: 'COMPUTE',
            }),
            makeWorker({
              worker: 'catalog-only',
              category: 'UNCATEGORIZED',
              has_run: false,
            }),
            makeWorker({ worker: 'uke-worker', category: 'UKE_PL' }),
          ],
        }),
      ),
      ingestRunsHandler(() => pagePayload([])),
    )

    renderPage()

    const table = await screen.findByTestId('data-status-workers-table')
    expect(
      within(table)
        .getAllByTestId('data-status-worker-category-heading')
        .map((heading) => heading.getAttribute('data-category')),
    ).toEqual(['UKE_PL', 'DERIVED', 'UNCATEGORIZED'])

    const rows = within(table).getAllByTestId('data-status-worker-row')
    expect(rows).toHaveLength(3)
    expect(
      within(rows[2]).getAllByText('Jeszcze nie uruchomiono').length,
    ).toBeGreaterThan(0)

    expect(
      screen.getByRole('link', { name: 'Otwórz katalog workerów' }),
    ).toHaveAttribute('href', '/admin/workers')
  })

  it('refreshes both queries when Odśwież is clicked', async () => {
    server.use(
      dataStatusHandler(() => makeDataStatus()),
      ingestRunsHandler(() => pagePayload([makeIngestRun()])),
    )

    const user = userEvent.setup()
    renderPage()

    await screen.findByTestId('active-ingest-runs-table')
    const button = screen.getByRole('button', { name: 'Odśwież' })
    await waitFor(() => expect(button).toBeEnabled())

    const initialDataStatus = requests.dataStatus.length
    const initialIngestRuns = requests.ingestRuns.length

    await user.click(button)

    await waitForRequestCount(requests.dataStatus, initialDataStatus + 1)
    await waitForRequestCount(requests.ingestRuns, initialIngestRuns + 1)
  })

  it('keeps polling active runs while empty and discovers a new run', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
    let ingestCalls = 0

    server.use(
      dataStatusHandler(() => makeDataStatus()),
      http.get('/api/v1/admin/ingest-runs', ({ request }) => {
        requests.ingestRuns.push(new URL(request.url))
        ingestCalls += 1

        return HttpResponse.json(
          ingestCalls === 1
            ? pagePayload([])
            : pagePayload([makeIngestRun()]),
        )
      }),
    )

    renderPage()

    await screen.findAllByText('Brak danych.')
    const initialIngestRuns = requests.ingestRuns.length
    expect(initialIngestRuns).toBe(1)

    await act(async () => {
      await vi.advanceTimersByTimeAsync(5_000)
    })
    await waitForRequestCount(requests.ingestRuns, initialIngestRuns + 1)

    expect(
      await screen.findByTestId('active-ingest-runs-table'),
    ).toBeInTheDocument()
  })

  it('polls active runs every 5 s and full status every 60 s', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })

    server.use(
      dataStatusHandler(() => makeDataStatus()),
      ingestRunsHandler(() => pagePayload([makeIngestRun()])),
    )

    renderPage()

    expect(await screen.findByTestId('active-ingest-runs-table')).toBeInTheDocument()
    const initialDataStatus = requests.dataStatus.length
    const initialIngestRuns = requests.ingestRuns.length

    await act(async () => {
      await vi.advanceTimersByTimeAsync(5_000)
    })
    await waitForRequestCount(requests.ingestRuns, initialIngestRuns + 1)
    expect(requests.dataStatus).toHaveLength(initialDataStatus)

    await act(async () => {
      await vi.advanceTimersByTimeAsync(56_000)
    })
    await waitForRequestCount(requests.dataStatus, initialDataStatus + 1)
    expect(requests.ingestRuns.length).toBeGreaterThan(initialIngestRuns + 1)
  })

  it('does not mark download phase as stalled', async () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(new Date('2026-11-30T12:00:00Z'))

    server.use(
      dataStatusHandler(() => makeDataStatus()),
      ingestRunsHandler(() =>
        pagePayload([
          makeIngestRun({
            phase: 'DOWNLOAD',
            rows_total: null,
            rows_processed: 0,
            last_progress_at: '2026-11-30T11:55:00Z',
          }),
        ]),
      ),
    )

    renderPage()

    const table = await screen.findByTestId('active-ingest-runs-table')
    const row = within(table).getByTestId('active-ingest-run-row')

    expect(within(row).getByText('Pobieranie')).toBeInTheDocument()
    expect(within(row).queryByText('Zawieszony')).not.toBeInTheDocument()
  })

  it('shows access denied to a normal user', async () => {
    server.use(
      meHandler('user'),
      dataStatusHandler(() => makeDataStatus()),
      ingestRunsHandler(() => pagePayload([])),
    )

    renderPage()

    expect(await screen.findByTestId('access-denied')).toHaveTextContent(
      'Brak dostępu',
    )
    expect(screen.queryByTestId('admin-data-status-page')).not.toBeInTheDocument()
    expect(requests.dataStatus).toHaveLength(0)
    expect(requests.ingestRuns).toHaveLength(0)
  })
})

describe('data status navigation', () => {
  it('shows the status link to an admin', async () => {
    server.use(meHandler('admin'))
    const user = userEvent.setup()

    renderWithProviders(<UserMenu />)

    await user.click(await screen.findByRole('button', { name: /tester/ }))

    expect(
      await screen.findByRole('menuitem', { name: 'Status danych' }),
    ).toHaveAttribute('href', '/admin/data-status')
  })

  it('hides the status link from a normal user', async () => {
    server.use(meHandler('user'))
    const user = userEvent.setup()

    renderWithProviders(<UserMenu />)

    await user.click(await screen.findByRole('button', { name: /tester/ }))
    await screen.findByRole('menuitem', { name: 'Zmień hasło' })

    expect(
      screen.queryByRole('menuitem', { name: 'Status danych' }),
    ).not.toBeInTheDocument()
  })

  it('renders active runs, sources and workers as mobile cards with Polish labels', async () => {
    installMobileMatchMedia()
    server.use(
      dataStatusHandler(() => makeDataStatus()),
      ingestRunsHandler(() => pagePayload([makeIngestRun()])),
    )

    renderPage()

    const active = await screen.findByTestId('active-ingest-runs-table')
    expect(
      active.querySelector('[data-slot="data-table"]'),
    ).toHaveAttribute('data-mode', 'cards')
    expect(screen.queryByRole('table')).not.toBeInTheDocument()
    const runCard = await screen.findByTestId('active-ingest-run-row')
    expect(
      within(runCard).getByText('Rejestr RRL (UKE)'),
    ).toBeInTheDocument()
    expect(within(runCard).getByText('Zapis')).toBeInTheDocument()

    const sources = await screen.findByTestId('data-status-sources-table')
    expect(
      sources.querySelector('[data-slot="data-table"]'),
    ).toHaveAttribute('data-mode', 'cards')
    const sourceCard = within(sources).getAllByTestId(
      'data-status-source-row',
    )[0]
    expect(within(sourceCard).getByText('Aktualna')).toBeInTheDocument()
    expect(within(sourceCard).queryByText('OK')).not.toBeInTheDocument()

    const workers = await screen.findByTestId('data-status-workers-table')
    const workerCards = within(workers).getAllByTestId(
      'data-status-worker-row',
    )
    expect(workerCards).toHaveLength(2)
    expect(
      within(workerCards[0]).getByText('Odpytywanie na żywo'),
    ).toBeInTheDocument()
    expect(
      within(workerCards[0]).queryByText('LIVE_POLL'),
    ).not.toBeInTheDocument()
  })
})
