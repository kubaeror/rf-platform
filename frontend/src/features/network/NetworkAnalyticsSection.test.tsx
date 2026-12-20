import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import { useLocation } from 'react-router-dom'

import { NetworkAnalyticsSection } from './NetworkAnalyticsSection'
import {
  DECLARED_IXP_CAPACITY_NOTE,
  NETWORK_ANALYTICS_PORT_COUNT_NOTE,
  TRAFFIC_CLASS_LABELS,
} from './network'
import { makeAnalytics } from './testFixtures'

function analyticsHandler(response = makeAnalytics()) {
  return http.get('/api/v1/analytics/network', ({ request }) => {
    analyticsRequests.push(new URL(request.url))
    return HttpResponse.json(response)
  })
}

const analyticsRequests: URL[] = []

function LocationProbe() {
  const location = useLocation()
  return <output data-testid="analytics-location">{location.search}</output>
}



beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

afterEach(() => {
  analyticsRequests.length = 0
  vi.restoreAllMocks()
})

describe('NetworkAnalyticsSection', () => {
  it('renders KPI cards, traffic classes and source freshness', async () => {
    server.use(analyticsHandler())

    renderWithProviders(<NetworkAnalyticsSection />, {
      route: '/network?tab=analytics',
    })

    expect(
      await screen.findByRole('heading', { name: 'Analityka sieci' }),
    ).toBeInTheDocument()
    expect(await screen.findByText('140 Gb/s')).toBeInTheDocument()
    expect(screen.getAllByText('100 Gb/s').length).toBeGreaterThanOrEqual(1)
    expect(screen.getByTestId('network-kpi-cities')).toHaveTextContent('10')
    expect(screen.getByTestId('network-kpi-boundaries')).toHaveTextContent('8')
    expect(screen.getByTestId('network-kpi-facilities')).toHaveTextContent('25')
    expect(screen.getByTestId('network-kpi-ixps')).toHaveTextContent('6')
    expect(screen.getByTestId('network-kpi-operators')).toHaveTextContent('40')
    expect(
      screen.getByTestId('network-kpi-declared-ixp'),
    ).toHaveTextContent('140 Gb/s')
    expect(screen.getByTestId('network-kpi-declared-ports')).toHaveTextContent(
      '2',
    )
    expect(screen.getByText(DECLARED_IXP_CAPACITY_NOTE)).toBeInTheDocument()
    expect(
      screen.getByTestId('network-analytics-port-count-note'),
    ).toHaveTextContent(NETWORK_ANALYTICS_PORT_COUNT_NOTE)
    expect(
      screen.getByTestId('network-kpi-declared-ixp'),
    ).toHaveTextContent('Deklarowana pojemność portów IXP')
    expect(
      screen.getByTestId('network-kpi-operational-ixp'),
    ).toHaveTextContent('Operacyjna pojemność portów IXP')
    expect(screen.getAllByText(TRAFFIC_CLASS_LABELS['1-5Gbps']).length).toBeGreaterThan(0)
    expect(screen.getByText('Polska')).toBeInTheDocument()
    expect(screen.getByText('Warszawa')).toBeInTheDocument()
    expect(screen.getByText('GeoNames')).toBeInTheDocument()
    expect(screen.getByText('PeeringDB')).toBeInTheDocument()
  })

  it('shows a gated empty state with the licence note when all sources are disabled', async () => {
    server.use(
      analyticsHandler(
        makeAnalytics({
          gated: true,
          totals: {
            cities: 0,
            boundaries: 0,
            facilities: 0,
            ixps: 0,
            operators: 0,
            facility_operators: 0,
            ixp_members: 0,
            declared_ixp_speed_mbps: 0,
            operational_ixp_speed_mbps: 0,
            declared_ixp_port_count: 0,
          },
          traffic_classes: [],
          by_country: [],
          top_cities: [],
          by_source: [],
          freshness: [],
        }),
      ),
    )

    renderWithProviders(<NetworkAnalyticsSection />, {
      route: '/network?tab=analytics',
    })

    expect(
      await screen.findByText('Dane sieciowe są niedostępne'),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/źródła sieciowe nie są aktywne/i),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('network-kpi-cities')).not.toBeInTheDocument()
  })

  it('sends the country filter and shows an error retry state', async () => {
    const user = userEvent.setup()
    let calls = 0
    server.use(
      http.get('/api/v1/analytics/network', ({ request }) => {
        analyticsRequests.push(new URL(request.url))
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw failure' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeAnalytics())
      }),
    )
    renderWithProviders(
      <>
        <NetworkAnalyticsSection />
        <LocationProbe />
      </>,
      { route: '/network?tab=analytics&country=PL' },
    )

    await waitFor(() => expect(analyticsRequests.length).toBeGreaterThan(0))
    expect(analyticsRequests[0]?.searchParams.get('country')).toBe('PL')
    const alert = await screen.findByRole('alert')
    expect(alert).not.toHaveTextContent('raw failure')
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    await waitFor(() => expect(screen.getByTestId('network-kpi-cities')).toBeInTheDocument())
    expect(screen.getByTestId('analytics-location')).toHaveTextContent('tab=analytics')
  })
})
