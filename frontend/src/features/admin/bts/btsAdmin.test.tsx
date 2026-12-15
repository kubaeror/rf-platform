import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { delay, http, HttpResponse } from 'msw'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { BtsAdminPage as AdminBtsPage } from '@/features/admin/bts/BtsAdminPage'
import {
  isBtsSourceGated,
  isOpenCellIdSourceGated,
} from '@/features/admin/bts/btsOverview'
import { expectHeadingHierarchy } from '@/test/accessibility'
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

describe('BTS license gating', () => {
  it('treats approved license statuses case-insensitively', () => {
    for (const status of ['approved', 'Approved', 'APPROVED', ' approved ']) {
      expect(
        isBtsSourceGated({
          key: 'BTS_MATCH',
          enabled: true,
          license_status: status,
        }),
      ).toBe(false)
      expect(
        isOpenCellIdSourceGated({
          key: 'OPENCELLID',
          enabled: true,
          license_status: status,
        }),
      ).toBe(false)
    }
  })

  it('keeps disabled or non-approved sources gated', () => {
    expect(
      isBtsSourceGated({
        key: 'BTS_MATCH',
        enabled: false,
        license_status: 'approved',
      }),
    ).toBe(true)
    expect(
      isBtsSourceGated({
        key: 'BTS_MATCH',
        enabled: true,
        license_status: 'pending',
      }),
    ).toBe(true)
    expect(
      isOpenCellIdSourceGated({
        key: 'OPENCELLID',
        enabled: true,
        license_status: 'rejected',
      }),
    ).toBe(true)
  })
})

describe('AdminBtsPage', () => {
  it('shows source, worker, run, and count cards with Polish labels and secondary raw keys', async () => {
    server.use(
      http.get(OVERVIEW_URI, () => HttpResponse.json(makeOverview())),
    )

    renderPage()

    const headings = await screen.findAllByRole('heading', {
      name: 'Przegląd BTS',
    })
    expect(headings).toHaveLength(1)
    expect(headings[0]).toHaveProperty('tagName', 'H1')

    // Links to the operator-alias, review-queue, and quality admin pages.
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
    expect(
      within(sourceCard).getByRole('heading', {
        level: 2,
        name: 'Źródło dopasowania BTS',
      }),
    ).toBeInTheDocument()
    expect(
      within(screen.getByTestId('bts-overview-worker-card')).getByRole(
        'heading',
        { level: 2, name: 'Dopasowywanie BTS' },
      ),
    ).toBeInTheDocument()
    expect(
      within(screen.getByTestId('bts-overview-runs-card')).getByRole(
        'heading',
        { level: 2, name: 'Uruchomienia dopasowywania BTS' },
      ),
    ).toBeInTheDocument()
    expect(
      within(screen.getByTestId('bts-overview-counts-card')).getByRole(
        'heading',
        { level: 2, name: 'Warstwa BTS' },
      ),
    ).toBeInTheDocument()
    expect(
      within(screen.getByTestId('bts-overview-admin-card')).getByRole(
        'heading',
        { level: 2, name: 'Decyzje administratora' },
      ),
    ).toBeInTheDocument()
    expectHeadingHierarchy()
    expect(within(sourceCard).getByText('Włączone')).toBeInTheDocument()
    expect(within(sourceCard).getByText(/Zatwierdzona/)).toBeInTheDocument()
    expect(within(sourceCard).getByText('Dopasowanie BTS')).toBeInTheDocument()
    const sourceCode = within(sourceCard).getByText('BTS_MATCH')
    expect(sourceCode.tagName).toBe('CODE')

    const workerCard = screen.getByTestId('bts-overview-worker-card')
    expect(
      within(workerCard).getByText('Dopasowywanie BTS'),
    ).toBeInTheDocument()
    expect(within(workerCard).getByText('Nieudany')).toBeInTheDocument()
    const workerCode = within(workerCard).getByText('bts-matcher')
    expect(workerCode.tagName).toBe('CODE')
    expect(
      screen.queryByText('Matcher BTS (bts-matcher)'),
    ).not.toBeInTheDocument()

    const runsCard = screen.getByTestId('bts-overview-runs-card')
    const lastError = within(runsCard).getByText(/matcher boom/)
    expect(lastError).toHaveClass('break-words')
    expect(lastError.closest('details')).not.toBeNull()
    expect(
      within(runsCard).getByText(/Ostatnia awaria dopasowywania BTS/),
    ).toBeInTheDocument()
    expect(
      within(runsCard).getByText(/Ostatni sukces dopasowywania BTS/),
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

    expect(screen.queryByText(/matcher BTS/i)).not.toBeInTheDocument()
    expect(screen.queryByText('AMBIGUOUS')).not.toBeInTheDocument()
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
    expect(within(sourceCard).getByText(/Odrzucona/)).toBeInTheDocument()
  })

  it('shows unknown enum codes only as secondary raw detail', async () => {
    server.use(
      http.get(OVERVIEW_URI, () =>
        HttpResponse.json(
          makeOverview({
            source: {
              key: 'BTS_MATCH',
              enabled: true,
              license_status: 'mystery-license',
            },
            worker: {
              ...makeOverview().worker,
              status: 'MYSTERY_STATUS',
            },
          }),
        ),
      ),
    )

    renderPage()

    const sourceCard = await screen.findByTestId('bts-overview-source-card')
    expect(within(sourceCard).getAllByText('Nieznana wartość')).toHaveLength(1)
    expect(within(sourceCard).getByText('mystery-license').tagName).toBe(
      'CODE',
    )

    const workerCard = screen.getByTestId('bts-overview-worker-card')
    expect(within(workerCard).getByText('MYSTERY_STATUS').tagName).toBe('CODE')
  })

  it('shows the shared loading skeleton while the overview is fetched', async () => {
    server.use(
      http.get(OVERVIEW_URI, async () => {
        await delay(100)
        return HttpResponse.json(makeOverview())
      }),
    )

    renderPage()

    expect(
      await screen.findByRole('status', { name: 'Ładowanie…' }),
    ).toHaveAttribute('data-slot', 'loading-state')
    expect(
      screen.queryByTestId('bts-overview-counts-card'),
    ).not.toBeInTheDocument()
    expect(
      await screen.findByTestId('bts-overview-counts-card'),
    ).toBeInTheDocument()
  })

  it('shows only the empty state (never zero cards) when the matcher has never run', async () => {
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

    const empty = await screen.findByTestId('bts-overview-empty')
    expect(empty).toHaveTextContent(
      /Dopasowywanie BTS nie wykonało jeszcze żadnego przebiegu/i,
    )
    expect(within(empty).getByText(/Warstwa BTS jest pusta/i)).toBeInTheDocument()
    expect(
      screen.getAllByRole('link', { name: 'Kolejka przeglądu' }).length,
    ).toBeGreaterThan(0)

    for (const testId of [
      'bts-overview-source-card',
      'bts-overview-worker-card',
      'bts-overview-runs-card',
      'bts-overview-counts-card',
      'bts-overview-admin-card',
    ]) {
      expect(screen.queryByTestId(testId)).not.toBeInTheDocument()
    }
  })

  it('shows a mapped error state without empty state and recovers on retry', async () => {
    let calls = 0
    server.use(
      http.get(OVERVIEW_URI, () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'boom raw backend' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeOverview())
      }),
    )

    const user = userEvent.setup()
    renderPage()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('boom raw backend')
    expect(screen.queryByTestId('bts-overview-empty')).not.toBeInTheDocument()
    expect(
      screen.queryByTestId('bts-overview-counts-card'),
    ).not.toBeInTheDocument()

    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    await waitFor(() => {
      expect(screen.getByTestId('bts-overview-counts-card')).toBeInTheDocument()
    })
    expect(calls).toBeGreaterThan(1)
  })

  it('wraps long error details in a collapsible secondary section', async () => {
    const longError = `Błąd-${'x'.repeat(240)}`
    server.use(
      http.get(OVERVIEW_URI, () =>
        HttpResponse.json(
          makeOverview({
            worker: { ...makeOverview().worker, last_error: longError },
          }),
        ),
      ),
    )

    renderPage()

    const runsCard = await screen.findByTestId('bts-overview-runs-card')
    const errorText = within(runsCard).getByText(longError)
    expect(errorText).toHaveClass('break-words')
    expect(errorText.closest('details')).not.toBeNull()
    expect(within(runsCard).getByText(/szczegóły/i)).toBeInTheDocument()
  })
})
