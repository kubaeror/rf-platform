import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import { ConnectivitySection } from './ConnectivitySection'
import {
  NETWORK_GATED_NOTE,
  NETWORK_ROUTES_ATTRIBUTION,
  NETWORK_ROUTING_NONCOMMERCIAL_NOTE,
} from './network'
import { makeBackboneAnalytics } from './testFixtures'

const backboneRequests: URL[] = []

function LocationProbe() {
  const location = useLocation()
  return <output data-testid="connectivity-location">{location.search}</output>
}

function backboneHandler(response = makeBackboneAnalytics()) {
  return http.get('/api/v1/analytics/network/backbone', ({ request }) => {
    backboneRequests.push(new URL(request.url))
    return HttpResponse.json(response)
  })
}

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  combobox: string,
  option: string,
) {
  await user.click(screen.getByRole('combobox', { name: combobox }))
  await user.click(await screen.findByRole('option', { name: option }))
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  backboneRequests.length = 0
  server.use(backboneHandler())
})

afterEach(() => {
  vi.restoreAllMocks()
})

describe('ConnectivitySection', () => {
  it('renders KPI cards, known length, tables, notes, attribution and links', async () => {
    renderWithProviders(
      <>
        <ConnectivitySection />
        <LocationProbe />
      </>,
      { route: '/network?tab=connectivity' },
    )

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Łączność' }),
    ).toBeInTheDocument()
    expect(await screen.findByTestId('network-backbone-kpi-routes')).toHaveTextContent(
      '12',
    )
    expect(
      screen.getByTestId('network-backbone-kpi-active-routes'),
    ).toHaveTextContent('10')
    expect(
      screen.getByTestId('network-backbone-kpi-cross-border'),
    ).toHaveTextContent('6')
    expect(
      screen.getByTestId('network-backbone-kpi-submarine'),
    ).toHaveTextContent('4')
    expect(
      screen.getByTestId('network-backbone-kpi-terrestrial'),
    ).toHaveTextContent('8')
    expect(
      screen.getByTestId('network-backbone-kpi-landings'),
    ).toHaveTextContent('9')
    expect(
      screen.getByTestId('network-backbone-kpi-segments'),
    ).toHaveTextContent('20')
    expect(
      screen.getByTestId('network-backbone-kpi-approximate'),
    ).toHaveTextContent('3')
    expect(screen.getByText(/Znana długość: 1\s?234,5 km/)).toBeInTheDocument()

    expect(screen.getByText(NETWORK_ROUTING_NONCOMMERCIAL_NOTE)).toBeInTheDocument()
    expect(screen.getByText(NETWORK_ROUTES_ATTRIBUTION)).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Zobacz listę tras' }),
    ).toHaveAttribute('href', '/network?tab=routes')
    expect(
      screen.getByRole('link', { name: 'Pokaż na mapie' }),
    ).toHaveAttribute(
      'href',
      '/map?layers=fiber-routes,submarine-cables,submarine-landings',
    )

    const countryRow = screen.getByTestId('network-backbone-country-row')
    expect(within(countryRow).getByText('Polska')).toBeInTheDocument()
    expect(within(countryRow).getByText('PL')).toBeInTheDocument()
    expect(within(countryRow).getByText('8')).toBeInTheDocument()

    const statusRows = screen.getAllByTestId('network-backbone-status-row')
    expect(within(statusRows[0]!).getByText('Aktywny')).toBeInTheDocument()
    expect(within(statusRows[1]!).getByText('W budowie')).toBeInTheDocument()

    const typeRows = screen.getAllByTestId('network-backbone-type-row')
    expect(within(typeRows[0]!).getByText('Światłowód lądowy')).toBeInTheDocument()
    expect(within(typeRows[1]!).getByText('Kabel podmorski')).toBeInTheDocument()
    expect(within(typeRows[1]!).getByText('Brak danych')).toBeInTheDocument()

    const ownerRow = screen.getByTestId('network-backbone-owner-row')
    expect(within(ownerRow).getByText('Test Operator A')).toBeInTheDocument()
    const sourceRows = screen.getAllByTestId('network-backbone-source-row')
    expect(
      sourceRows.some((row) => row.textContent?.includes('OpenStreetMap')),
    ).toBe(true)
    expect(screen.getAllByText('Dane dostępne').length).toBeGreaterThan(0)

    expect(screen.queryByText('TERRESTRIAL_FIBER')).not.toBeInTheDocument()
    expect(screen.queryByText('ACTIVE')).not.toBeInTheDocument()
    expect(backboneRequests[0]?.searchParams.toString()).toBe('')
  })

  it('writes country, route type and status filters to the URL and API', async () => {
    const user = userEvent.setup()
    renderWithProviders(
      <>
        <ConnectivitySection />
        <LocationProbe />
      </>,
      { route: '/network?tab=connectivity' },
    )
    await screen.findByTestId('network-backbone-kpi-routes')

    await selectOption(user, 'Filtr typu trasy', 'Kabel podmorski')
    await waitFor(() => {
      expect(backboneRequests.at(-1)?.searchParams.get('route_type')).toBe(
        'SUBMARINE_CABLE',
      )
      expect(
        new URLSearchParams(
          screen.getByTestId('connectivity-location').textContent ?? '',
        ).get('route_type'),
      ).toBe('SUBMARINE_CABLE')
    })

    await selectOption(user, 'Filtr statusu trasy', 'W budowie')
    await waitFor(() => {
      expect(backboneRequests.at(-1)?.searchParams.get('status')).toBe(
        'UNDER_CONSTRUCTION',
      )
    })

    await user.type(screen.getByLabelText('Kraj (ISO2)'), 'de')
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('connectivity-location').textContent ?? '',
      )
      expect(params.get('country')).toBe('DE')
      expect(backboneRequests.at(-1)?.searchParams.get('country')).toBe('DE')
      expect(backboneRequests.at(-1)?.searchParams.get('route_type')).toBe(
        'SUBMARINE_CABLE',
      )
      expect(backboneRequests.at(-1)?.searchParams.get('status')).toBe(
        'UNDER_CONSTRUCTION',
      )
    })
  })

  it('shows Brak danych for a null known length', async () => {
    server.use(backboneHandler(makeBackboneAnalytics({ known_length_km: null })))
    renderWithProviders(<ConnectivitySection />, {
      route: '/network?tab=connectivity',
    })
    expect(
      await screen.findByText('Znana długość: Brak danych'),
    ).toBeInTheDocument()
  })

  it('shows a gated empty state with the disabled-sources note', async () => {
    server.use(
      backboneHandler(
        makeBackboneAnalytics({
          gated: true,
          totals: {
            routes: 0,
            active_routes: 0,
            cross_border_routes: 0,
            submarine_cables: 0,
            terrestrial_fiber: 0,
            landing_points: 0,
            segments: 0,
            approximate_segments: 0,
          },
          known_length_km: null,
          by_country: [],
          by_status: [],
          by_type: [],
          top_owners: [],
          by_source: [],
          freshness: [],
        }),
      ),
    )
    renderWithProviders(<ConnectivitySection />, {
      route: '/network?tab=connectivity',
    })
    expect(
      await screen.findByText('Dane tras i punktów lądowania są niedostępne'),
    ).toBeInTheDocument()
    expect(screen.getByText(NETWORK_GATED_NOTE)).toBeInTheDocument()
    expect(
      screen.queryByTestId('network-backbone-kpi-routes'),
    ).not.toBeInTheDocument()
  })

  it('never echoes an unknown raw source key when freshness has no entry', async () => {
    server.use(
      backboneHandler(
        makeBackboneAnalytics({
          by_source: [
            {
              source_key: 'MYSTERY_SOURCE',
              routes: 1,
              landings: 0,
              data_available: true,
            },
          ],
          freshness: [],
        }),
      ),
    )
    renderWithProviders(<ConnectivitySection />, {
      route: '/network?tab=connectivity',
    })

    const row = await screen.findByTestId('network-backbone-source-row')
    expect(row).toHaveTextContent('Nieznane źródło')
    expect(row).not.toHaveTextContent('MYSTERY_SOURCE')
  })

  it('shows a safe error and retries', async () => {
    const user = userEvent.setup()
    let calls = 0
    server.use(
      http.get('/api/v1/analytics/network/backbone', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw backbone failure' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeBackboneAnalytics())
      }),
    )
    renderWithProviders(<ConnectivitySection />, {
      route: '/network?tab=connectivity',
    })
    const alert = await screen.findByRole('alert')
    expect(alert).not.toHaveTextContent('raw backbone failure')
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    expect(
      await screen.findByTestId('network-backbone-kpi-routes'),
    ).toBeInTheDocument()
  })
})
