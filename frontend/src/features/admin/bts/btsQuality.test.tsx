import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { delay, http, HttpResponse } from 'msw'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import App from '@/App'
import { formatDateTime } from '@/lib/format'
import { BtsQualityPage } from '@/features/admin/bts/BtsQualityPage'
import { expectHeadingHierarchy } from '@/test/accessibility'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { BtsQualityResponse } from '@/types/api'

const QUALITY_URI = '/api/v1/admin/bts/quality'

const CONFIDENCE_LABELS = ['0–19', '20–39', '40–59', '60–79', '80–100']
const LOCATION_LABELS = [
  'poniżej 100 m',
  '100–499 m',
  '500–999 m',
  '1000 m i więcej',
  'brak punktu',
]

beforeEach(() => {
  vi.clearAllMocks()
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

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

function makeQuality(
  overrides: Partial<BtsQualityResponse> = {},
): BtsQualityResponse {
  return {
    generated_at: '2026-12-13T12:00:00Z',
    source: { key: 'BTS_MATCH', enabled: true, license_status: 'approved' },
    opencellid_source: {
      key: 'OPENCELLID',
      enabled: true,
      license_status: 'approved',
    },
    totals: {
      canonical_sites: 10,
      matched_sites: 6,
      ambiguous_sites: 2,
      uke_only_sites: 1,
      opencellid_only_sites: 1,
      opencellid_cells_active: 12,
    },
    ratios: {
      matched_pct: 60.0,
      ambiguous_pct: 20.0,
      unmatched_pct: 20.0,
      uke_only_pct: 10.0,
      opencellid_only_pct: 10.0,
    },
    confidence: {
      under_20: 0,
      from_20_to_39: 1,
      from_40_to_59: 0,
      from_60_to_79: 2,
      from_80_to_100: 3,
    },
    location_delta: {
      under_100_m: 3,
      from_100_to_499_m: 2,
      from_500_to_999_m: 1,
      at_least_1000_m: 0,
      unknown: 0,
    },
    freshness: {
      bts_refreshed_at: '2026-12-13T11:30:00Z',
      bts_stale: false,
      bts_stale_after_secs: 7200,
      opencellid_last_success_at: '2026-12-13T02:00:00Z',
      opencellid_stale: true,
      opencellid_stale_cells: 4,
    },
    recent_runs: [
      {
        status: 'OK',
        started_at: '2026-12-13T11:00:00Z',
        finished_at: '2026-12-13T11:00:04Z',
        duration_ms: 4000,
        items_seen: 120,
        items_changed: 98,
        error: null,
      },
      {
        status: 'RUNNING',
        started_at: '2026-12-13T10:00:00Z',
        finished_at: null,
        duration_ms: null,
        items_seen: 0,
        items_changed: 0,
        error: null,
      },
    ],
    ...overrides,
  }
}

function qualityHandler(payload: BtsQualityResponse) {
  return http.get(QUALITY_URI, () => HttpResponse.json(payload))
}

function renderPage() {
  return renderWithProviders(<BtsQualityPage />, {
    route: '/admin/bts/quality',
  })
}

describe('BtsQualityPage', () => {
  it('shows totals, percentages, freshness, confidence, location and recent runs', async () => {
    server.use(qualityHandler(makeQuality()))

    renderPage()

    const heading = await screen.findByRole('heading', {
      name: 'Jakość warstwy BTS',
    })
    expect(heading).toHaveProperty('tagName', 'H1')
    expect(
      screen.getByText(
        'Bieżący obraz warstwy pochodnej BTS: dopasowania, pewność, różnice położenia i świeżość danych. Widok nie zawiera surowych danych źródłowych.',
      ),
    ).toBeInTheDocument()

    const totals = await screen.findByTestId('bts-quality-totals')

    const canonical = within(totals).getByTestId(
      'bts-quality-card-canonical',
    )
    expect(
      within(canonical).getByRole('heading', {
        level: 2,
        name: 'Zespoły BTS',
      }),
    ).toBeInTheDocument()
    expect(
      within(
        within(totals).getByTestId('bts-quality-card-matched'),
      ).getByRole('heading', { level: 2, name: 'Dopasowane' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 2,
        name: 'Rozkład pewności dopasowań',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 2,
        name: 'Różnice położenia UKE–OpenCelliD',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 2,
        name: 'Ostatnie uruchomienia dopasowywania BTS',
      }),
    ).toBeInTheDocument()
    expectHeadingHierarchy()
    expect(within(canonical).getByText('Zespoły BTS')).toBeInTheDocument()
    expect(within(canonical).getByText('10')).toBeInTheDocument()

    const matched = within(totals).getByTestId('bts-quality-card-matched')
    expect(within(matched).getByText('Dopasowane')).toBeInTheDocument()
    expect(within(matched).getByText('6')).toBeInTheDocument()
    expect(within(matched).getByText('60,0%')).toBeInTheDocument()

    const ambiguous = within(totals).getByTestId(
      'bts-quality-card-ambiguous',
    )
    expect(within(ambiguous).getByText('Niejednoznaczne')).toBeInTheDocument()
    expect(within(ambiguous).getByText('2')).toBeInTheDocument()
    expect(within(ambiguous).getByText('20,0%')).toBeInTheDocument()

    const unmatched = within(totals).getByTestId('bts-quality-card-unmatched')
    expect(within(unmatched).getByText('Niedopasowane')).toBeInTheDocument()
    expect(within(unmatched).getByText('2')).toBeInTheDocument()
    expect(within(unmatched).getByText('20,0%')).toBeInTheDocument()

    const opencellid = within(totals).getByTestId(
      'bts-quality-card-opencellid',
    )
    expect(within(opencellid).getByText('Komórki OpenCelliD')).toBeInTheDocument()
    expect(within(opencellid).getByText('12')).toBeInTheDocument()
    expect(
      within(opencellid).getByText('Nieaktualne komórki: 4'),
    ).toBeInTheDocument()

    const freshness = screen.getByTestId('bts-quality-freshness')
    expect(
      within(freshness).getByText('Warstwa BTS odświeżona'),
    ).toBeInTheDocument()
    expect(
      within(freshness).getByText(
        formatDateTime('2026-12-13T11:30:00Z'),
      ),
    ).toBeInTheDocument()
    expect(within(freshness).getByText('Aktualna')).toBeInTheDocument()
    expect(
      within(freshness).getByText('OpenCelliD — ostatni sukces'),
    ).toBeInTheDocument()
    expect(
      within(freshness).getByText(
        formatDateTime('2026-12-13T02:00:00Z'),
      ),
    ).toBeInTheDocument()
    expect(within(freshness).getByText('Nieaktualny')).toBeInTheDocument()

    const confidence = screen.getByTestId('bts-quality-confidence')
    expect(
      within(confidence).getByText('Rozkład pewności dopasowań'),
    ).toBeInTheDocument()
    for (const label of CONFIDENCE_LABELS) {
      expect(within(confidence).getByText(label)).toBeInTheDocument()
    }
    const confidenceBars = within(confidence).getAllByTestId(
      'bts-confidence-bar',
    )
    expect(confidenceBars).toHaveLength(5)
    expect(confidenceBars[0].style.width).toBe('0%')
    expect(confidenceBars[4].style.width).toBe('50%')
    expect(within(confidence).getByText('3')).toBeInTheDocument()
    expect(within(confidence).getByText('2')).toBeInTheDocument()
    expect(within(confidence).getByText('1')).toBeInTheDocument()

    const location = screen.getByTestId('bts-quality-location')
    expect(
      within(location).getByText('Różnice położenia UKE–OpenCelliD'),
    ).toBeInTheDocument()
    for (const label of LOCATION_LABELS) {
      expect(within(location).getByText(label)).toBeInTheDocument()
    }
    expect(within(location).getByText('3')).toBeInTheDocument()
    expect(within(location).getByText('2')).toBeInTheDocument()
    expect(within(location).getByText('1')).toBeInTheDocument()

    const runs = screen.getByTestId('bts-quality-runs')
    expect(
      within(runs).getByText('Ostatnie uruchomienia dopasowywania BTS'),
    ).toBeInTheDocument()
    for (const header of [
      'Status',
      'Start',
      'Czas',
      'Widziane',
      'Zmienione',
      'Błąd',
    ]) {
      expect(
        within(runs).getByRole('columnheader', { name: header }),
      ).toBeInTheDocument()
    }
    const runRows = within(runs).getAllByTestId('bts-quality-run-row')
    expect(runRows).toHaveLength(2)

    const [newestRun, runningRun] = runRows
    expect(within(newestRun).getByText('Działa')).toBeInTheDocument()
    expect(
      within(newestRun).getByText(
        formatDateTime('2026-12-13T11:00:00Z'),
      ),
    ).toBeInTheDocument()
    expect(within(newestRun).getByText('4 s')).toBeInTheDocument()
    expect(within(newestRun).getByText('120')).toBeInTheDocument()
    expect(within(newestRun).getByText('98')).toBeInTheDocument()
    expect(within(newestRun).getByText('—')).toBeInTheDocument()

    expect(within(runningRun).getByText('W toku')).toBeInTheDocument()
    expect(within(runningRun).getAllByText('—')).toHaveLength(2)

    expect(screen.queryByText(/matcher/i)).not.toBeInTheDocument()
    expect(screen.queryByText('BTS_MATCH')).not.toBeInTheDocument()
  })

  it('shows only the empty state (never zero cards or tables) when the derived layer is empty', async () => {
    server.use(
      qualityHandler(
        makeQuality({
          totals: {
            canonical_sites: 0,
            matched_sites: 0,
            ambiguous_sites: 0,
            uke_only_sites: 0,
            opencellid_only_sites: 0,
            opencellid_cells_active: 0,
          },
          ratios: {
            matched_pct: 0,
            ambiguous_pct: 0,
            unmatched_pct: 0,
            uke_only_pct: 0,
            opencellid_only_pct: 0,
          },
          confidence: {
            under_20: 0,
            from_20_to_39: 0,
            from_40_to_59: 0,
            from_60_to_79: 0,
            from_80_to_100: 0,
          },
          location_delta: {
            under_100_m: 0,
            from_100_to_499_m: 0,
            from_500_to_999_m: 0,
            at_least_1000_m: 0,
            unknown: 0,
          },
          freshness: {
            bts_refreshed_at: null,
            bts_stale: true,
            bts_stale_after_secs: 7200,
            opencellid_last_success_at: null,
            opencellid_stale: true,
            opencellid_stale_cells: 0,
          },
          recent_runs: [],
        }),
      ),
    )

    renderPage()

    const empty = await screen.findByTestId('bts-quality-empty')
    expect(empty).toHaveTextContent(/Brak danych o jakości BTS/i)
    expect(empty).toHaveTextContent(
      /Dopasowywanie BTS nie ma jeszcze danych/i,
    )
    expect(screen.queryByText(/matcher/i)).not.toBeInTheDocument()

    for (const testId of [
      'bts-quality-totals',
      'bts-quality-freshness',
      'bts-quality-confidence',
      'bts-quality-location',
      'bts-quality-runs',
    ]) {
      expect(screen.queryByTestId(testId)).not.toBeInTheDocument()
    }
  })

  it('shows a mapped error state without empty data and recovers on retry', async () => {
    let calls = 0
    server.use(
      http.get(QUALITY_URI, () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'boom raw backend' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeQuality())
      }),
    )

    const user = userEvent.setup()
    renderPage()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('boom raw backend')
    expect(screen.queryByTestId('bts-quality-empty')).not.toBeInTheDocument()
    expect(screen.queryByTestId('bts-quality-totals')).not.toBeInTheDocument()

    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(await screen.findByTestId('bts-quality-totals')).toBeInTheDocument()
    expect(calls).toBeGreaterThan(1)
  })

  it('shows a source warning when BTS_MATCH is gated', async () => {
    server.use(
      qualityHandler(
        makeQuality({
          source: {
            key: 'BTS_MATCH',
            enabled: false,
            license_status: 'pending',
          },
        }),
      ),
    )

    renderPage()

    expect(
      await screen.findByText(
        'Źródło dopasowania BTS jest wyłączone lub niezatwierdzone — widok pokazuje ostatnią warstwę pochodną.',
      ),
    ).toBeInTheDocument()
    expect(screen.queryByText('BTS_MATCH')).not.toBeInTheDocument()

    const totals = screen.getByTestId('bts-quality-totals')
    expect(within(totals).getByText('Zespoły BTS')).toBeInTheDocument()
    expect(within(totals).getByText('10')).toBeInTheDocument()
  })

  it('treats approved license statuses case-insensitively', async () => {
    server.use(
      qualityHandler(
        makeQuality({
          source: {
            key: 'BTS_MATCH',
            enabled: true,
            license_status: 'APPROVED',
          },
        }),
      ),
    )

    renderPage()

    expect(await screen.findByTestId('bts-quality-totals')).toBeInTheDocument()
    expect(
      screen.queryByText(
        'Źródło dopasowania BTS jest wyłączone lub niezatwierdzone — widok pokazuje ostatnią warstwę pochodną.',
      ),
    ).not.toBeInTheDocument()
    expect(screen.queryByText('BTS_MATCH')).not.toBeInTheDocument()
  })

  it('shows the shared loading skeleton', async () => {
    server.use(
      http.get(QUALITY_URI, async () => {
        await delay(100)
        return HttpResponse.json(makeQuality())
      }),
    )

    renderPage()

    expect(
      await screen.findByRole('status', { name: 'Ładowanie…' }),
    ).toHaveAttribute('data-slot', 'loading-state')
    expect(screen.queryByTestId('bts-quality-totals')).not.toBeInTheDocument()
    expect(await screen.findByTestId('bts-quality-totals')).toBeInTheDocument()
  })

  it('renders buckets and runs as mobile cards with Polish labels', async () => {
    installMobileMatchMedia()
    server.use(qualityHandler(makeQuality()))

    renderPage()

    const confidence = await screen.findByTestId('bts-quality-confidence')
    const confidenceTable = confidence.querySelector('[data-slot="data-table"]')
    expect(confidenceTable).toHaveAttribute('data-mode', 'cards')
    const location = screen.getByTestId('bts-quality-location')
    expect(
      location.querySelector('[data-slot="data-table"]'),
    ).toHaveAttribute('data-mode', 'cards')
    const runs = screen.getByTestId('bts-quality-runs')
    expect(
      runs.querySelector('[data-slot="data-table"]'),
    ).toHaveAttribute('data-mode', 'cards')
    expect(screen.queryByRole('table')).not.toBeInTheDocument()
    expect(within(confidence).getAllByTestId('bts-confidence-bar')).toHaveLength(
      5,
    )

    const runCards = within(runs).getAllByTestId('bts-quality-run-row')
    expect(runCards).toHaveLength(2)
    expect(within(runCards[0]).getByText('Działa')).toBeInTheDocument()
    expect(within(runCards[0]).getByText('4 s')).toBeInTheDocument()
    expect(within(runCards[1]).getByText('W toku')).toBeInTheDocument()
  })

  it('keeps run errors in collapsible secondary details and unknown codes secondary', async () => {
    const longError = `Błąd-${'x'.repeat(220)}`
    server.use(
      qualityHandler(
        makeQuality({
          recent_runs: [
            {
              status: 'WEIRD_STATUS',
              started_at: '2026-12-13T11:00:00Z',
              finished_at: null,
              duration_ms: null,
              items_seen: 5,
              items_changed: 0,
              error: longError,
            },
          ],
        }),
      ),
    )

    renderPage()

    const runs = await screen.findByTestId('bts-quality-runs')
    const row = within(runs).getByTestId('bts-quality-run-row')
    expect(within(row).getByText('Nieznana wartość')).toBeInTheDocument()
    expect(within(row).getByText('WEIRD_STATUS').tagName).toBe('CODE')
    const errorText = within(row).getByText(longError)
    expect(errorText).toHaveClass('break-words')
    expect(errorText.closest('details')).not.toBeNull()
  })

  it('shows an empty runs message without hiding populated quality data', async () => {
    server.use(qualityHandler(makeQuality({ recent_runs: [] })))

    renderPage()

    expect(await screen.findByTestId('bts-quality-totals')).toBeInTheDocument()
    const runs = screen.getByTestId('bts-quality-runs')
    expect(
      within(runs).getByText('Brak uruchomień dopasowywania BTS.'),
    ).toBeInTheDocument()
  })

  it('is admin-only', async () => {
    server.use(
      http.get('/api/v1/auth/me', () =>
        HttpResponse.json({
          user: { id: 'user-1', username: 'anna', role: 'user' },
        }),
      ),
    )

    renderWithProviders(<App />, { route: '/admin/bts/quality' })

    expect(await screen.findByTestId('access-denied')).toHaveTextContent(
      'Brak dostępu',
    )
    expect(
      screen.queryByRole('heading', { name: 'Jakość warstwy BTS' }),
    ).not.toBeInTheDocument()
  })
})
