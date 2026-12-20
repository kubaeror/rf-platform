import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { Route, Routes } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { RequireAdmin } from '@/features/auth/RequireAdmin'
import { RequireAuth } from '@/features/auth/RequireAuth'
import { SloPage } from '@/features/admin/slo/SloPage'
import { SLO_BACKUP_STATUS_NOTE, SLO_SOURCES_NOTE } from '@/features/admin/slo/slo'
import { formatDateTime } from '@/lib/format'
import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type { SloResponse, SloSourceRow, SloWorkerRow } from '@/types/api'

const requests: URL[] = []

beforeAll(() => {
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

function makeSource(overrides: Partial<SloSourceRow> = {}): SloSourceRow {
  return {
    source_key: 'RRL',
    name: 'Rejestr RRL',
    last_success_at: '2026-12-14T06:00:00Z',
    age_seconds: 21_600,
    stale_after_secs: 172_800,
    state: 'FRESH',
    ...overrides,
  }
}

function makeWorker(overrides: Partial<SloWorkerRow> = {}): SloWorkerRow {
  return {
    worker: 'brandmeister',
    last_success_at: '2026-12-14T11:59:30Z',
    expected_interval_secs: 60,
    age_seconds: 30,
    healthy: true,
    state: 'HEALTHY',
    ...overrides,
  }
}

function makeSlo(overrides: Partial<SloResponse> = {}): SloResponse {
  return {
    generated_at: '2026-12-14T12:00:00Z',
    sources: {
      total: 4,
      fresh: 2,
      stale: 1,
      untried: 1,
      fresh_percent: 50,
      rows: [
        makeSource(),
        makeSource({
          source_key: 'BROADCAST_RADIO',
          name: 'Radiofonia UKE',
          last_success_at: '2026-12-14T05:30:00Z',
          age_seconds: 23_400,
          state: 'FRESH',
        }),
        makeSource({
          source_key: 'PWP',
          name: 'Pozwolenia PWP',
          last_success_at: '2026-11-10T12:00:00Z',
          age_seconds: 2_937_600,
          stale_after_secs: 2_592_000,
          state: 'STALE',
        }),
        makeSource({
          source_key: 'UKE_NUMBERING',
          name: 'Plan numeracji UKE',
          last_success_at: null,
          age_seconds: null,
          stale_after_secs: 2_592_000,
          state: 'UNTRIED',
        }),
      ],
    },
    workers: {
      total: 5,
      healthy: 2,
      unhealthy: 1,
      unknown: 2,
      healthy_percent: 40,
      rows: [
        makeWorker(),
        makeWorker({
          worker: 'bts-matcher',
          expected_interval_secs: 3600,
          age_seconds: 120,
          last_success_at: '2026-12-14T11:58:00Z',
        }),
        makeWorker({
          worker: 'sondehub',
          last_success_at: '2026-12-14T11:50:00Z',
          expected_interval_secs: 120,
          age_seconds: 600,
          healthy: false,
          state: 'UNHEALTHY',
        }),
        makeWorker({
          worker: 'repeaterbook',
          last_success_at: null,
          expected_interval_secs: 0,
          age_seconds: null,
          healthy: null,
          state: 'NEVER_RUN',
        }),
        makeWorker({
          worker: 'legacy-worker',
          last_success_at: '2026-12-14T11:59:30Z',
          expected_interval_secs: 0,
          age_seconds: 30,
          healthy: null,
          state: 'UNKNOWN',
        }),
      ],
    },
    ingest: {
      window_hours: 24,
      total_runs: 5,
      succeeded: 3,
      failed: 1,
      running: 1,
      success_percent: 75,
      recent_failures: [
        {
          id: 99,
          source_type: 'RRL',
          snapshot_date: '2026-12-13',
          finished_at: '2026-12-13T11:55:00Z',
          error: 'download failed',
        },
      ],
    },
    backups: {
      rpo_hours: 24,
      stale_after_secs: 93_600,
      postgis: {
        kind: 'POSTGIS',
        status: 'SUCCESS',
        started_at: '2026-12-14T10:55:00Z',
        finished_at: '2026-12-14T11:00:00Z',
        age_seconds: 3600,
        size_bytes: 1_073_741_824,
        stale: false,
        error: null,
      },
      seaweedfs: {
        kind: 'SEAWEEDFS',
        status: 'SUCCESS',
        started_at: '2026-12-13T04:30:00Z',
        finished_at: '2026-12-13T05:00:00Z',
        age_seconds: 111_600,
        size_bytes: 524_288_000,
        stale: true,
        error: null,
      },
      recent_runs: [
        {
          id: 103,
          kind: 'POSTGIS',
          status: 'FAILED',
          started_at: '2026-12-14T11:30:00Z',
          finished_at: '2026-12-14T11:31:00Z',
          size_bytes: null,
          error: 'upload failed',
        },
        {
          id: 102,
          kind: 'POSTGIS',
          status: 'SUCCESS',
          started_at: '2026-12-14T10:55:00Z',
          finished_at: '2026-12-14T11:00:00Z',
          size_bytes: 1_073_741_824,
          error: null,
        },
        {
          id: 101,
          kind: 'SEAWEEDFS',
          status: 'SUCCESS',
          started_at: '2026-12-13T04:30:00Z',
          finished_at: '2026-12-13T05:00:00Z',
          size_bytes: 524_288_000,
          error: null,
        },
      ],
    },
    ...overrides,
  }
}

function sloHandler(payload: SloResponse = makeSlo()) {
  return http.get('/api/v1/admin/slo', ({ request }) => {
    requests.push(new URL(request.url))
    return HttpResponse.json(payload)
  })
}

function emptySlo(): SloResponse {
  return {
    generated_at: '2026-12-14T12:00:00Z',
    sources: {
      total: 0,
      fresh: 0,
      stale: 0,
      untried: 0,
      fresh_percent: null,
      rows: [],
    },
    workers: {
      total: 0,
      healthy: 0,
      unhealthy: 0,
      unknown: 0,
      healthy_percent: null,
      rows: [],
    },
    ingest: {
      window_hours: 24,
      total_runs: 0,
      succeeded: 0,
      failed: 0,
      running: 0,
      success_percent: null,
      recent_failures: [],
    },
    backups: {
      rpo_hours: 24,
      stale_after_secs: 93_600,
      postgis: null,
      seaweedfs: null,
      recent_runs: [],
    },
  }
}

function renderPage() {
  return renderWithProviders(
    <Routes>
      <Route element={<RequireAuth />}>
        <Route element={<RequireAdmin />}>
          <Route path="*" element={<SloPage />} />
        </Route>
      </Route>
    </Routes>,
    { route: '/admin/slo' },
  )
}

describe('SloPage', () => {
  it('renders summary cards, detail tables, Polish state labels, links, and notes', async () => {
    server.use(sloHandler())

    renderPage()

    expect(
      await screen.findByRole('heading', { level: 1, name: 'SLO i zdrowie' }),
    ).toBeInTheDocument()
    expect(await screen.findByTestId('slo-card-sources')).toBeInTheDocument()
    expect(screen.getByTestId('slo-generated-at')).toHaveTextContent(
      '14.12.2026',
    )
    expect(requests[0]?.pathname).toBe('/api/v1/admin/slo')

    const sourcesCard = screen.getByTestId('slo-card-sources')
    expect(sourcesCard).toHaveAttribute('data-tone', 'danger')
    expect(screen.getByTestId('slo-card-sources-value')).toHaveTextContent(
      '50,0%',
    )
    expect(within(sourcesCard).getByText('Świeże: 2')).toBeInTheDocument()
    expect(within(sourcesCard).getByText('Nieaktualne: 1')).toBeInTheDocument()
    expect(within(sourcesCard).getByText('Nietestowane: 1')).toBeInTheDocument()

    const workersCard = screen.getByTestId('slo-card-workers')
    expect(workersCard).toHaveAttribute('data-tone', 'danger')
    expect(screen.getByTestId('slo-card-workers-value')).toHaveTextContent(
      '40,0%',
    )
    expect(within(workersCard).getByText('Zdrowe: 2')).toBeInTheDocument()
    expect(within(workersCard).getByText('Niesprawne: 1')).toBeInTheDocument()
    expect(within(workersCard).getByText('Nieznane / bez uruchomienia: 2')).toBeInTheDocument()

    const ingestCard = screen.getByTestId('slo-card-ingest')
    expect(ingestCard).toHaveAttribute('data-tone', 'danger')
    expect(screen.getByTestId('slo-card-ingest-value')).toHaveTextContent(
      '75,0%',
    )
    expect(within(ingestCard).getByText('Zakończone: 3')).toBeInTheDocument()
    expect(within(ingestCard).getByText('Nieudane: 1')).toBeInTheDocument()
    expect(within(ingestCard).getByText('W toku: 1')).toBeInTheDocument()

    expect(screen.getByTestId('slo-sources-section')).toHaveTextContent(
      'Stan włączonych źródeł danych z zatwierdzoną licencją według progu świeżości.',
    )
    expect(screen.getByTestId('slo-sources-section')).not.toHaveTextContent(
      /enabled|approved/i,
    )
    expect(screen.getByTestId('slo-sources-note')).toHaveTextContent(
      SLO_SOURCES_NOTE,
    )
    expect(screen.getByTestId('slo-backup-note')).toHaveTextContent(
      SLO_BACKUP_STATUS_NOTE,
    )
    expect(SLO_BACKUP_STATUS_NOTE).toContain('26 h')
    expect(SLO_BACKUP_STATUS_NOTE).toContain('restore drill')

    for (const link of [
      ['slo-sources-link', '/admin/data-status'],
      ['slo-workers-link', '/admin/workers'],
      ['slo-ingest-link', '/admin/ingest-runs'],
    ] as const) {
      const element = screen.getByTestId(link[0])
      expect(element).toHaveAttribute('href', link[1])
      expect(element).toHaveTextContent('Zobacz szczegóły')
    }

    const sourceTable = screen.getByTestId('slo-sources-table')
    for (const column of ['Źródło', 'Stan', 'Ostatni sukces', 'Wiek', 'Próg']) {
      expect(
        within(sourceTable).getByRole('columnheader', { name: column }),
      ).toBeInTheDocument()
    }
    const sourceRows = screen.getAllByTestId('slo-source-row')
    expect(sourceRows).toHaveLength(4)
    const rrl = sourceRows[0]
    expect(rrl).toHaveTextContent('Rejestr RRL')
    expect(rrl).toHaveTextContent('RRL')
    expect(rrl).toHaveTextContent('Świeże')
    expect(rrl).toHaveTextContent('2 dni')
    expect(sourceRows[2]).toHaveTextContent('Nieaktualne')
    expect(sourceRows[2]).toHaveTextContent('30 dni')
    expect(sourceRows[3]).toHaveTextContent('Nietestowane')
    expect(sourceRows[3]).toHaveTextContent('Brak')

    const workerTable = screen.getByTestId('slo-workers-table')
    for (const column of [
      'Nazwa workera',
      'Stan',
      'Ostatni sukces',
      'Interwał',
      'Wiek',
    ]) {
      expect(
        within(workerTable).getByRole('columnheader', { name: column }),
      ).toBeInTheDocument()
    }
    const workerRows = screen.getAllByTestId('slo-worker-row')
    expect(workerRows).toHaveLength(5)
    expect(workerRows[0]).toHaveTextContent('brandmeister')
    expect(workerRows[0]).toHaveTextContent('Zdrowy')
    expect(workerRows[0]).toHaveTextContent('1 min')
    expect(workerRows[0]).toHaveTextContent('30 s temu')
    expect(workerRows[2]).toHaveTextContent('Niesprawny')
    expect(workerRows[2]).toHaveTextContent('2 min')
    expect(workerRows[3]).toHaveTextContent('Jeszcze nie uruchomiono')
    expect(workerRows[4]).toHaveTextContent('Nieznany')
    expect(workerRows[4]).toHaveTextContent('—')

    const ingestSummary = screen.getByTestId('slo-ingest-summary')
    expect(ingestSummary).toHaveTextContent('Łącznie: 5')
    expect(ingestSummary).toHaveTextContent('Zakończone: 3')
    expect(ingestSummary).toHaveTextContent('Nieudane: 1')
    expect(ingestSummary).toHaveTextContent('W toku: 1')
    const failureRows = screen.getAllByTestId('slo-ingest-failure-row')
    expect(failureRows).toHaveLength(1)
    expect(failureRows[0]).toHaveTextContent('RRL')
    expect(failureRows[0]).toHaveTextContent('13.12.2026')
    expect(failureRows[0]).toHaveTextContent('download failed')

    const postgisCard = screen.getByTestId('slo-backup-postgis')
    expect(postgisCard).toHaveAttribute('data-stale', 'false')
    expect(
      within(postgisCard).getByRole('heading', { name: 'Backup PostGIS' }),
    ).toBeInTheDocument()
    expect(postgisCard).toHaveTextContent(
      formatDateTime('2026-12-14T11:00:00Z'),
    )
    expect(postgisCard).toHaveTextContent('1 godz. temu')
    expect(postgisCard).toHaveTextContent('1 GB')
    expect(within(postgisCard).getByText('Aktualny')).toBeInTheDocument()

    const seaweedfsCard = screen.getByTestId('slo-backup-seaweedfs')
    expect(seaweedfsCard).toHaveAttribute('data-stale', 'true')
    expect(
      within(seaweedfsCard).getByRole('heading', {
        name: 'Backup SeaweedFS',
      }),
    ).toBeInTheDocument()
    expect(seaweedfsCard).toHaveTextContent(
      formatDateTime('2026-12-13T05:00:00Z'),
    )
    expect(seaweedfsCard).toHaveTextContent('1 dzień temu')
    expect(seaweedfsCard).toHaveTextContent('500 MB')
    expect(
      within(seaweedfsCard).getByText('Nieaktualny'),
    ).toBeInTheDocument()

    const backupRunsTable = screen.getByTestId('slo-backup-runs-table')
    for (const column of [
      'Rodzaj',
      'Status',
      'Rozpoczęto',
      'Zakończono',
      'Rozmiar',
      'Błąd',
    ]) {
      expect(
        within(backupRunsTable).getByRole('columnheader', { name: column }),
      ).toBeInTheDocument()
    }
    const backupRunRows = screen.getAllByTestId('slo-backup-run-row')
    expect(backupRunRows).toHaveLength(3)
    expect(backupRunRows[0]).toHaveAttribute('data-status', 'FAILED')
    expect(backupRunRows[0]).toHaveTextContent('Backup PostGIS')
    expect(backupRunRows[0]).toHaveTextContent('Błąd')
    expect(backupRunRows[0]).toHaveTextContent('upload failed')
    expect(backupRunRows[1]).toHaveTextContent('Sukces')
    expect(backupRunRows[1]).toHaveTextContent('1 GB')
    expect(backupRunRows[2]).toHaveTextContent('Backup SeaweedFS')
  })

  it('renders neutral Brak danych cards, empty states, and no stale failure rows', async () => {
    server.use(sloHandler(emptySlo()))

    renderPage()

    expect(await screen.findByTestId('slo-card-sources')).toHaveAttribute(
      'data-tone',
      'neutral',
    )
    const sourcesCard = screen.getByTestId('slo-card-sources')
    expect(screen.getByTestId('slo-card-sources-value')).toHaveTextContent(
      'Brak danych',
    )
    expect(within(sourcesCard).getAllByText('Brak danych')).toHaveLength(1)
    expect(screen.getByTestId('slo-card-workers')).toHaveAttribute(
      'data-tone',
      'neutral',
    )
    expect(screen.getByTestId('slo-card-workers-value')).toHaveTextContent(
      'Brak danych',
    )
    expect(
      within(screen.getByTestId('slo-card-workers')).getAllByText(
        'Brak danych',
      ),
    ).toHaveLength(1)
    expect(screen.getByTestId('slo-card-ingest')).toHaveAttribute(
      'data-tone',
      'neutral',
    )
    expect(screen.getByTestId('slo-card-ingest-value')).toHaveTextContent(
      'Brak danych',
    )
    expect(
      within(screen.getByTestId('slo-card-ingest')).getAllByText(
        'Brak danych',
      ),
    ).toHaveLength(1)

    expect(screen.getByText('Brak monitorowanych źródeł')).toBeInTheDocument()
    expect(screen.getByText('Brak workerów')).toBeInTheDocument()
    expect(
      screen.getByText('Brak nieudanych importów w ostatnich 24 godzinach.'),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('slo-sources-table')).not.toBeInTheDocument()
    expect(screen.queryByTestId('slo-workers-table')).not.toBeInTheDocument()
    expect(
      screen.queryByTestId('slo-ingest-failures-table'),
    ).not.toBeInTheDocument()

    expect(screen.getByTestId('slo-backup-postgis')).toHaveTextContent(
      'Brak zapisu backupu',
    )
    expect(screen.getByTestId('slo-backup-seaweedfs')).toHaveTextContent(
      'Brak zapisu backupu',
    )
    expect(
      screen.getByText('Brak zarejestrowanych przebiegów backupu.'),
    ).toBeInTheDocument()
    expect(
      screen.queryByTestId('slo-backup-runs-table'),
    ).not.toBeInTheDocument()
  })

  it('uses the success and warning thresholds for valid percentages', async () => {
    const warning = makeSlo({
      sources: {
        ...makeSlo().sources,
        fresh_percent: 80,
      },
      workers: {
        ...makeSlo().workers,
        healthy_percent: 95,
      },
      ingest: {
        ...makeSlo().ingest,
        success_percent: 79.9,
      },
    })
    server.use(sloHandler(warning))

    renderPage()

    expect(await screen.findByTestId('slo-card-sources')).toHaveAttribute(
      'data-tone',
      'warning',
    )
    expect(screen.getByTestId('slo-card-workers')).toHaveAttribute(
      'data-tone',
      'success',
    )
    expect(screen.getByTestId('slo-card-ingest')).toHaveAttribute(
      'data-tone',
      'danger',
    )
  })

  it('shows the loading state while the request is pending', async () => {
    let release!: () => void
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    server.use(
      http.get('/api/v1/admin/slo', async () => {
        await pending
        return HttpResponse.json(makeSlo())
      }),
    )

    renderPage()

    expect(
      await screen.findByRole('status', { name: 'Ładowanie…' }),
    ).toBeInTheDocument()

    await act(async () => {
      release()
    })

    expect(await screen.findByTestId('slo-card-sources')).toBeInTheDocument()
  })

  it('shows a Polish error without raw backend text and retries successfully', async () => {
    const user = userEvent.setup()
    let calls = 0
    server.use(
      http.get('/api/v1/admin/slo', () => {
        calls += 1

        if (calls === 1) {
          return HttpResponse.json(
            {
              error: {
                code: 'internal',
                message: 'secret backend explosion',
              },
            },
            { status: 500 },
          )
        }

        return HttpResponse.json(makeSlo())
      }),
    )

    renderPage()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(/Nie udało się|Wystąpił błąd serwera/)
    expect(screen.queryByText(/secret backend explosion/)).not.toBeInTheDocument()

    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(await screen.findByTestId('slo-card-sources')).toBeInTheDocument()
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('loads through the guarded /admin/slo route with title and breadcrumb', async () => {
    server.use(sloHandler())

    renderApp({ route: '/admin/slo' })

    expect(
      await screen.findByRole('heading', { level: 1, name: 'SLO i zdrowie' }),
    ).toBeInTheDocument()
    expect(await screen.findByTestId('slo-card-sources')).toBeInTheDocument()

    await waitFor(() => {
      expect(document.title).toBe('SLO i zdrowie — RF Platform')
    })
    const breadcrumbs = screen.getByRole('navigation', {
      name: 'Ścieżka nawigacji',
    })
    expect(within(breadcrumbs).getByText('SLO i zdrowie')).toHaveAttribute(
      'aria-current',
      'page',
    )
  })

  it('blocks a regular user before requesting SLO data', async () => {
    server.use(sloHandler())

    renderApp({
      route: '/admin/slo',
      user: { id: 'user-1', username: 'anna', role: 'user' },
    })

    expect(await screen.findByTestId('access-denied')).toBeInTheDocument()
    expect(requests).toEqual([])
  })
})
