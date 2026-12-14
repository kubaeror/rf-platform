import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { delay, http, HttpResponse } from 'msw'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { AdminBtsPage } from '@/routes/AdminBtsPage'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { BtsOverviewResponse } from '@/types/api'

const OVERVIEW_URI = '/api/v1/admin/bts/overview'

beforeEach(() => {
  vi.clearAllMocks()
})

afterEach(() => {
  vi.restoreAllMocks()
})

function makeOverview(
  overrides: Partial<BtsOverviewResponse> = {},
): BtsOverviewResponse {
  return {
    source: { key: 'BTS_MATCH', enabled: true, license_status: 'approved' },
    opencellid_source: {
      key: 'OPENCELLID',
      enabled: true,
      license_status: 'approved',
    },
    worker: {
      worker: 'bts-matcher',
      status: 'FAILED',
      enabled: true,
      has_run: true,
      last_started_at: '2026-12-09T10:00:00Z',
      last_finished_at: '2026-12-09T10:05:00Z',
      last_success_at: '2026-12-08T10:05:00Z',
      last_error: 'matcher boom',
    },
    counts: {
      bts_canonical_sites: 3,
      bts_matched_sites: 1,
      bts_ambiguous_sites: 1,
      opencellid_cells: 2,
    },
    active_overrides: 1,
    active_operator_aliases: 1,
    last_matcher_success_at: '2026-12-08T10:04:00Z',
    last_matcher_failure_at: '2026-12-09T10:05:00Z',
    ...overrides,
  }
}

function renderPage() {
  return renderWithProviders(<AdminBtsPage />, {
    route: '/admin/bts',
  })
}

describe('AdminBtsPage', () => {
  it('shows source, worker, run, and count cards with links to aliases and the review queue', async () => {
    server.use(
      http.get(OVERVIEW_URI, () => HttpResponse.json(makeOverview())),
    )

    renderPage()

    expect(
      await screen.findByRole('heading', { name: 'Przegląd BTS' }),
    ).toBeInTheDocument()

    // Links to the operator-alias and review-queue admin pages.
    for (const link of screen.getAllByRole('link', {
      name: 'Aliasy operatorów',
    })) {
      expect(link).toHaveAttribute('href', '/admin/bts/operator-aliases')
    }
    for (const link of screen.getAllByRole('link', {
      name: 'Kolejka przeglądu',
    })) {
      expect(link).toHaveAttribute('href', '/admin/bts/review-queue')
    }
    for (const link of screen.getAllByRole('link', {
      name: 'Jakość dopasowań',
    })) {
      expect(link).toHaveAttribute('href', '/admin/bts/quality')
    }

    const sourceCard = await screen.findByTestId('bts-overview-source-card')
    expect(within(sourceCard).getByText('Włączone')).toBeInTheDocument()
    expect(within(sourceCard).getByText(/Zatwierdzona/)).toBeInTheDocument()

    const workerCard = screen.getByTestId('bts-overview-worker-card')
    expect(within(workerCard).getByText('Nieudany')).toBeInTheDocument()

    const runsCard = screen.getByTestId('bts-overview-runs-card')
    expect(within(runsCard).getByText(/matcher boom/)).toBeInTheDocument()
    expect(
      within(runsCard).getByText(/Ostatnia awaria matchera/),
    ).toBeInTheDocument()
    expect(
      within(runsCard).getByText(/Ostatni sukces matchera/),
    ).toBeInTheDocument()

    const countsCard = screen.getByTestId('bts-overview-counts-card')
    expect(within(countsCard).getByText('3')).toBeInTheDocument()
    expect(within(countsCard).getByText(/Dopasowane/)).toBeInTheDocument()
    expect(
      within(countsCard).getByText(/Wymagają weryfikacji/),
    ).toBeInTheDocument()
    expect(
      within(countsCard).getByText(/Komórki OpenCelliD/),
    ).toBeInTheDocument()

    const adminCard = screen.getByTestId('bts-overview-admin-card')
    expect(
      within(adminCard).getByText(/Aktywne nadpisania/),
    ).toBeInTheDocument()
    expect(
      within(adminCard).getByText(/Aktywne aliasy \(MCC 260\)/),
    ).toBeInTheDocument()

    expect(screen.queryByText(/raw/i)).not.toBeInTheDocument()
  })

  it('does not show a plain enabled badge when the licence is pending', async () => {
    server.use(
      http.get(OVERVIEW_URI, () =>
        HttpResponse.json(
          makeOverview({
            source: {
              key: 'BTS_MATCH',
              enabled: true,
              license_status: 'pending',
            },
          }),
        ),
      ),
    )

    renderPage()

    const sourceCard = await screen.findByTestId('bts-overview-source-card')
    expect(
      within(sourceCard).getByText('Włączone, oczekuje na licencję'),
    ).toBeInTheDocument()
    expect(within(sourceCard).queryByText('Włączone')).not.toBeInTheDocument()
    expect(within(sourceCard).getByText(/Oczekująca/)).toBeInTheDocument()
  })

  it('does not show a plain enabled badge when the licence is rejected', async () => {
    server.use(
      http.get(OVERVIEW_URI, () =>
        HttpResponse.json(
          makeOverview({
            source: {
              key: 'BTS_MATCH',
              enabled: true,
              license_status: 'rejected',
            },
          }),
        ),
      ),
    )

    renderPage()

    const sourceCard = await screen.findByTestId('bts-overview-source-card')
    expect(
      within(sourceCard).getByText('Włączone, licencja odrzucona'),
    ).toBeInTheDocument()
    expect(within(sourceCard).queryByText('Włączone')).not.toBeInTheDocument()
  })

  it('shows the loading state while the overview is fetched', async () => {
    server.use(
      http.get(OVERVIEW_URI, async () => {
        await delay(100)
        return HttpResponse.json(makeOverview())
      }),
    )

    renderPage()

    expect(
      await screen.findByText('Ładowanie przeglądu BTS…'),
    ).toBeInTheDocument()
    expect(
      await screen.findByTestId('bts-overview-counts-card'),
    ).toBeInTheDocument()
  })

  it('shows the empty state when the matcher has never run and every count is zero', async () => {
    server.use(
      http.get(OVERVIEW_URI, () =>
        HttpResponse.json(
          makeOverview({
            worker: {
              worker: 'bts-matcher',
              status: 'UNKNOWN',
              enabled: true,
              has_run: false,
              last_started_at: null,
              last_finished_at: null,
              last_success_at: null,
              last_error: null,
            },
            counts: {
              bts_canonical_sites: 0,
              bts_matched_sites: 0,
              bts_ambiguous_sites: 0,
              opencellid_cells: 0,
            },
            active_overrides: 0,
            active_operator_aliases: 0,
            last_matcher_success_at: null,
            last_matcher_failure_at: null,
          }),
        ),
      ),
    )

    renderPage()

    expect(
      await screen.findByTestId('bts-overview-empty'),
    ).toBeInTheDocument()
    expect(
      screen.getAllByRole('link', { name: 'Kolejka przeglądu' }).length,
    ).toBeGreaterThan(0)
    expect(
      screen.getByTestId('bts-overview-counts-card'),
    ).toBeInTheDocument()
  })

  it('shows an error state and recovers on retry', async () => {
    let calls = 0
    server.use(
      http.get(OVERVIEW_URI, () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'boom' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeOverview())
      }),
    )

    const user = userEvent.setup()
    renderPage()

    expect(
      await screen.findByText('Nie udało się pobrać przeglądu BTS.'),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))

    await waitFor(() => {
      expect(screen.getByTestId('bts-overview-counts-card')).toBeInTheDocument()
    })
    expect(calls).toBeGreaterThan(1)
  })
})
