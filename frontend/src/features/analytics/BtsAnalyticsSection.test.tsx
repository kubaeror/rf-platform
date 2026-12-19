import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { beforeEach, describe, expect, it } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { BtsAnalyticsResponse } from '@/types/api'

import { BtsAnalyticsSection } from './BtsAnalyticsSection'

const btsRequests: URL[] = []

beforeEach(() => {
  btsRequests.length = 0
})

function makeAnalytics(
  overrides: Partial<BtsAnalyticsResponse> = {},
): BtsAnalyticsResponse {
  return {
    generated_at: '2026-12-14T12:00:00Z',
    gated: false,
    totals: {
      sites: 12,
      matched: 5,
      uke_only: 3,
      opencellid_only: 2,
      ambiguous: 2,
      uke_permits: 9,
      opencellid_cells: 7,
    },
    by_operator: [
      { operator_key: 'orange', operator_name: 'Orange', sites: 6, matched: 4 },
      { operator_key: 'plus', operator_name: 'Plus', sites: 4, matched: 1 },
      { operator_key: 'play', operator_name: null, sites: 2, matched: 0 },
    ],
    by_match_state: [
      { match_state: 'MATCHED', sites: 5 },
      { match_state: 'UKE_ONLY', sites: 3 },
      { match_state: 'OPENCELLID_ONLY', sites: 2 },
      { match_state: 'AMBIGUOUS', sites: 2 },
    ],
    by_member_source: [
      { source_key: 'OPENCELLID', members: 7 },
      { source_key: 'UKE', members: 9 },
    ],
    by_location_precision: [
      { location_precision: 'ESTIMATED', sites: 4 },
      { location_precision: 'UKE_PERMIT', sites: 7 },
      { location_precision: 'UNKNOWN', sites: 1 },
    ],
    freshness: {
      source: 'BTS_MATCH',
      data_freshness: 'HOURLY',
      last_success_at: '2026-12-14T11:00:00Z',
      stale: false,
    },
    ...overrides,
  }
}

function btsHandler(build: () => BtsAnalyticsResponse = makeAnalytics) {
  return http.get('/api/v1/analytics/bts', ({ request }) => {
    btsRequests.push(new URL(request.url))
    return HttpResponse.json(build())
  })
}

describe('BtsAnalyticsSection', () => {
  it('renders KPI cards, operator/match-state/source/precision tables, freshness, attribution, and link', async () => {
    server.use(btsHandler())

    renderWithProviders(<BtsAnalyticsSection />)

    expect(
      await screen.findByRole('heading', {
        level: 2,
        name: 'BTS (warstwa pochodna)',
      }),
    ).toBeVisible()
    expect(btsRequests).toHaveLength(1)
    expect(btsRequests[0]?.pathname).toBe('/api/v1/analytics/bts')

    expect(await screen.findByTestId('bts-card-sites')).toBeInTheDocument()
    const card = (testId: string) => screen.getByTestId(testId)
    expect(within(card('bts-card-sites')).getByText('12')).toBeInTheDocument()
    expect(within(card('bts-card-matched')).getByText('5')).toBeInTheDocument()
    expect(within(card('bts-card-uke-only')).getByText('3')).toBeInTheDocument()
    expect(
      within(card('bts-card-opencellid-only')).getByText('2'),
    ).toBeInTheDocument()
    expect(
      within(card('bts-card-ambiguous')).getByText('2'),
    ).toBeInTheDocument()
    expect(
      within(card('bts-card-uke-permits')).getByText('9'),
    ).toBeInTheDocument()
    expect(
      within(card('bts-card-opencellid-cells')).getByText('7'),
    ).toBeInTheDocument()

    const operators = screen.getByTestId('bts-analytics-operators')
    expect(within(operators).getByText('Orange')).toBeInTheDocument()
    expect(within(operators).getByText('Plus')).toBeInTheDocument()
    expect(within(operators).getByText('Play')).toBeInTheDocument()
    expect(
      within(operators).getAllByTestId('bts-analytics-operator-row'),
    ).toHaveLength(3)

    const matchStates = screen.getByTestId('bts-analytics-match-states')
    expect(within(matchStates).getByText('Połączone')).toBeInTheDocument()
    expect(
      within(matchStates).getByText('Wymaga weryfikacji'),
    ).toBeInTheDocument()

    const sources = screen.getByTestId('bts-analytics-sources')
    expect(within(sources).getByText('Pozwolenia UKE')).toBeInTheDocument()
    expect(within(sources).getByText('OpenCelliD')).toBeInTheDocument()

    const precision = screen.getByTestId('bts-analytics-precision')
    expect(
      within(precision).getByText('Współrzędne z pozwolenia UKE'),
    ).toBeInTheDocument()
    expect(
      within(precision).getByText('Szacowana OpenCelliD'),
    ).toBeInTheDocument()

    const freshness = screen.getByTestId('bts-analytics-freshness')
    expect(freshness).toHaveTextContent('Dopasowanie BTS')
    expect(freshness).toHaveTextContent('Godzinowa')
    expect(freshness).toHaveTextContent('Aktualne')

    const attribution = screen.getByTestId('bts-analytics-attribution')
    expect(attribution).toHaveTextContent('pochodna')
    expect(attribution).toHaveTextContent('szacowane pozycje')
    expect(attribution).toHaveTextContent('CC BY 4.0')
    expect(attribution).toHaveTextContent('CC BY-SA 4.0')
    expect(attribution).toHaveTextContent(
      'Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0',
    )
    expect(attribution).toHaveTextContent(
      'Urząd Komunikacji Elektronicznej',
    )

    const link = screen.getByTestId('bts-analytics-link')
    expect(link).toHaveAttribute('href', '/bts')
  })

  it('shows an explicit disabled-source empty state when the BTS source is gated', async () => {
    server.use(
      btsHandler(() =>
        makeAnalytics({
          gated: true,
          totals: {
            sites: 0,
            matched: 0,
            uke_only: 0,
            opencellid_only: 0,
            ambiguous: 0,
            uke_permits: 0,
            opencellid_cells: 0,
          },
          by_operator: [],
          by_match_state: [],
          by_member_source: [],
          by_location_precision: [],
          freshness: null,
        }),
      ),
    )

    renderWithProviders(<BtsAnalyticsSection />)

    const gated = await screen.findByTestId('bts-analytics-gated')
    expect(gated).toHaveTextContent('BTS_MATCH')
    expect(gated).toHaveTextContent('wyłączone')
    expect(screen.queryByTestId('bts-card-sites')).not.toBeInTheDocument()
    expect(screen.queryByTestId('bts-analytics-operators')).not.toBeInTheDocument()
    expect(screen.getByTestId('bts-analytics-link')).toHaveAttribute(
      'href',
      '/bts',
    )
  })

  it('shows translated loading and error states with retry that recovers', async () => {
    let attempts = 0
    server.use(
      http.get('/api/v1/analytics/bts', () => {
        attempts += 1
        if (attempts === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw failure detail' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeAnalytics())
      }),
    )
    const user = userEvent.setup()

    renderWithProviders(<BtsAnalyticsSection />)

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('raw failure detail')

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))
    expect(await screen.findByTestId('bts-card-sites')).toBeInTheDocument()
    expect(attempts).toBe(2)
  })

  it('shows a loading status while the analytics request is pending', async () => {
    server.use(
      http.get(
        '/api/v1/analytics/bts',
        () => new Promise<Response>(() => {}),
      ),
    )

    renderWithProviders(<BtsAnalyticsSection />)

    expect(
      await screen.findByRole('status', { name: 'Ładowanie…' }),
    ).toBeInTheDocument()
  })
})
