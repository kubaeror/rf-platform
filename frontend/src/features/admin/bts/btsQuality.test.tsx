import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { delay, http, HttpResponse } from 'msw'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import App from '@/App'
import { formatDateTime } from '@/lib/format'
import { BtsQualityPage } from '@/features/admin/bts/BtsQualityPage'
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
})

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

    expect(
      await screen.findByRole('heading', { name: 'Jakość warstwy BTS' }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(
        'Bieżący obraz warstwy pochodnej BTS: dopasowania, pewność, różnice położenia i świeżość danych. Widok nie zawiera surowych danych źródłowych.',
      ),
    ).toBeInTheDocument()

    const totals = await screen.findByTestId('bts-quality-totals')

    const canonical = within(totals).getByTestId(
      'bts-quality-card-canonical',
    )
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
      within(runs).getByText('Ostatnie uruchomienia matchera'),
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
  })

  it('shows the empty state and zero buckets when the derived layer is empty', async () => {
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

    expect(await screen.findByTestId('bts-quality-empty')).toHaveTextContent(
      'Brak danych o jakości BTS — matcher nie ma jeszcze danych.',
    )

    const totals = screen.getByTestId('bts-quality-totals')
    for (const testId of [
      'bts-quality-card-canonical',
      'bts-quality-card-matched',
      'bts-quality-card-ambiguous',
      'bts-quality-card-unmatched',
      'bts-quality-card-opencellid',
    ]) {
      expect(
        within(within(totals).getByTestId(testId)).getByText('0'),
      ).toBeInTheDocument()
    }

    const confidence = screen.getByTestId('bts-quality-confidence')
    for (const label of CONFIDENCE_LABELS) {
      expect(within(confidence).getByText(label)).toBeInTheDocument()
    }
    for (const bar of within(confidence).getAllByTestId(
      'bts-confidence-bar',
    )) {
      expect(bar.style.width).toBe('0%')
    }

    const location = screen.getByTestId('bts-quality-location')
    for (const label of LOCATION_LABELS) {
      expect(within(location).getByText(label)).toBeInTheDocument()
    }

    expect(screen.getByTestId('bts-quality-freshness')).toBeInTheDocument()
    expect(screen.getByTestId('bts-quality-runs')).toBeInTheDocument()
  })

  it('shows a Polish error state and recovers on retry', async () => {
    let calls = 0
    server.use(
      http.get(QUALITY_URI, () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'boom' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeQuality())
      }),
    )

    const user = userEvent.setup()
    renderPage()

    expect(
      await screen.findByText('Nie udało się pobrać jakości BTS.'),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))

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
        'Źródło BTS_MATCH jest wyłączone lub niezatwierdzone — widok pokazuje ostatnią warstwę pochodną.',
      ),
    ).toBeInTheDocument()

    const totals = screen.getByTestId('bts-quality-totals')
    expect(within(totals).getByText('Zespoły BTS')).toBeInTheDocument()
    expect(within(totals).getByText('10')).toBeInTheDocument()
  })

  it('shows the loading state', async () => {
    server.use(
      http.get(QUALITY_URI, async () => {
        await delay(100)
        return HttpResponse.json(makeQuality())
      }),
    )

    renderPage()

    expect(
      await screen.findByText('Ładowanie jakości BTS…'),
    ).toBeInTheDocument()
    expect(await screen.findByTestId('bts-quality-totals')).toBeInTheDocument()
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
