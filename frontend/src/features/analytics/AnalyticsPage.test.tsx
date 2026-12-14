import { screen, within } from '@testing-library/react'
import { http, HttpResponse } from 'msw'
import { Route, Routes } from 'react-router-dom'
import { describe, expect, it } from 'vitest'

import { RequireAuth } from '@/features/auth/RequireAuth'
import { AnalyticsPage } from '@/routes/AnalyticsPage'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { CoverageResponse } from '@/types/api'

import { AnalyticsPage as AnalyticsView } from './AnalyticsPage'

const coverageRequests: URL[] = []

function makeCoverage(
  overrides: Partial<CoverageResponse> = {},
): CoverageResponse {
  return {
    generated_at: '2026-12-09T10:00:00Z',
    totals: {
      stations: 12,
      geolocated: 9,
      channels: 20,
      operators: 3,
      sources: 2,
    },
    by_source: [
      { source: 'RRL', stations: 8, geolocated: 6, channels: 14 },
      { source: 'SIIS', stations: 4, geolocated: 3, channels: 6 },
    ],
    by_band: [
      { band: 'HF', stations: 2, channels: 3 },
      { band: 'VHF', stations: 7, channels: 9 },
      { band: 'UHF', stations: 5, channels: 5 },
      { band: 'SHF', stations: 3, channels: 3 },
      { band: 'EHF', stations: 0, channels: 0 },
    ],
    by_operator: [
      { operator: 'Operator A', stations: 8, channels: 14 },
      { operator: 'Operator B', stations: 3, channels: 5 },
      { operator: 'Nieprzypisane', stations: 1, channels: 1 },
    ],
    by_region: [
      {
        teryt_code: '02',
        name: 'dolnośląskie',
        stations: 4,
        geolocated: 3,
      },
      {
        teryt_code: '14',
        name: 'mazowieckie',
        stations: 7,
        geolocated: 6,
      },
      {
        teryt_code: null,
        name: 'Nieprzypisane',
        stations: 1,
        geolocated: 0,
      },
    ],
    quality: {
      missing_location: 3,
      missing_operator: 1,
      unknown_quality: 2,
      stale_sources: 1,
    },
    freshness: [
      {
        source: 'OPENCELLID',
        data_freshness: 'DAILY',
        last_success_at: '2026-12-09T09:00:00Z',
        stale: false,
      },
      {
        source: 'OSM',
        data_freshness: 'WEEKLY',
        last_success_at: '2026-11-01T09:00:00Z',
        stale: true,
      },
    ],
    ...overrides,
  }
}

function coverageHandler(build: () => CoverageResponse = makeCoverage) {
  return http.get('/api/v1/analytics/coverage', ({ request }) => {
    coverageRequests.push(new URL(request.url))
    return HttpResponse.json(build())
  })
}

function renderPage() {
  return renderWithProviders(<AnalyticsView />, { route: '/analytics' })
}

describe('AnalyticsPage', () => {
  it('renders coverage cards and band, operator, region, and freshness tables', async () => {
    coverageRequests.length = 0
    server.use(coverageHandler())

    renderPage()

    expect(
      await screen.findByRole('heading', { name: 'Pokrycie' }),
    ).toBeInTheDocument()
    expect(coverageRequests).toHaveLength(1)

    const stations = await screen.findByTestId('analytics-card-stations')
    expect(within(stations).getByText('Stacje')).toBeInTheDocument()
    expect(within(stations).getByText('12')).toBeInTheDocument()

    expect(
      within(screen.getByTestId('analytics-card-geolocated')).getByText('75%'),
    ).toBeInTheDocument()
    expect(
      within(screen.getByTestId('analytics-card-channels')).getByText('20'),
    ).toBeInTheDocument()
    expect(
      within(screen.getByTestId('analytics-card-operators')).getByText('3'),
    ).toBeInTheDocument()
    expect(
      within(screen.getByTestId('analytics-card-sources')).getByText('2'),
    ).toBeInTheDocument()
    expect(
      within(screen.getByTestId('analytics-card-stale-sources')).getByText(
        '1',
      ),
    ).toBeInTheDocument()

    const bands = screen.getByTestId('analytics-bands')
    expect(within(bands).getByText('HF')).toBeInTheDocument()
    expect(within(bands).getByText('VHF')).toBeInTheDocument()
    expect(within(bands).getByText('EHF')).toBeInTheDocument()
    expect(within(bands).getAllByTestId('analytics-band-row')).toHaveLength(5)

    const operators = screen.getByTestId('analytics-operators')
    expect(within(operators).getByText('Operator A')).toBeInTheDocument()
    expect(within(operators).getByText('Operator B')).toBeInTheDocument()

    const regions = screen.getByTestId('analytics-regions')
    expect(within(regions).getByText('dolnośląskie')).toBeInTheDocument()
    expect(within(regions).getByText('mazowieckie')).toBeInTheDocument()
    expect(within(regions).getByText('Nieprzypisane')).toBeInTheDocument()

    const freshness = screen.getByTestId('analytics-freshness')
    expect(within(freshness).getByText('OPENCELLID')).toBeInTheDocument()
    expect(within(freshness).getByText('OSM')).toBeInTheDocument()
    expect(within(freshness).getByText('Nieaktualne')).toBeInTheDocument()
    expect(within(freshness).getByText('Aktualne')).toBeInTheDocument()
  })

  it('shows the empty state based on zero stations even when regions exist', async () => {
    server.use(
      coverageHandler(() =>
        makeCoverage({
          totals: {
            stations: 0,
            geolocated: 0,
            channels: 0,
            operators: 0,
            sources: 0,
          },
          by_band: [],
          by_operator: [],
          quality: {
            missing_location: 0,
            missing_operator: 0,
            unknown_quality: 0,
            stale_sources: 0,
          },
          freshness: [],
        }),
      ),
    )

    renderPage()

    expect(
      await screen.findByText('Brak danych do analizy'),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('analytics-bands')).not.toBeInTheDocument()
  })

  it('shows an error state with retry when the request fails', async () => {
    server.use(
      http.get('/api/v1/analytics/coverage', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'failed' } },
          { status: 500 },
        ),
      ),
    )

    renderPage()

    expect(
      await screen.findByRole('alert'),
    ).toHaveTextContent('Nie udało się pobrać analizy pokrycia.')
    expect(
      screen.getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeInTheDocument()
  })

  it('guards the analytics route with an authenticated session', async () => {
    coverageRequests.length = 0
    server.use(
      http.get('/api/v1/auth/me', () =>
        HttpResponse.json(
          { error: { code: 'unauthorized', message: 'unauthorized' } },
          { status: 401 },
        ),
      ),
      coverageHandler(),
    )

    renderWithProviders(
      <Routes>
        <Route element={<RequireAuth />}>
          <Route path="/analytics/*" element={<AnalyticsPage />} />
        </Route>
        <Route path="/login" element={<h1>Logowanie testowe</h1>} />
      </Routes>,
      { route: '/analytics' },
    )

    expect(
      await screen.findByRole('heading', { name: 'Logowanie testowe' }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('heading', { name: 'Pokrycie' }),
    ).not.toBeInTheDocument()
    expect(coverageRequests).toHaveLength(0)
  })
})
