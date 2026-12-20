import {
  fireEvent,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { expectHeadingHierarchy } from '@/test/accessibility'
import { server } from '@/test/msw'
import { renderApp } from '@/test/render'

import {
  DECLARED_IXP_CAPACITY_NOTE,
  NETWORK_ATTRIBUTION,
  NETWORK_NONCOMMERCIAL_NOTE,
  NETWORK_PENDING_NOTE,
} from './network'
import {
  FUTURE_SOURCE,
  GISCO_SOURCE,
  PEERINGDB_SOURCE,
  makeAnalytics,
  makeAsnDetail,
  makeAsnSummary,
  makeBackboneAnalytics,
  makeBandwidthAnalytics,
  makeChangeEvent,
  makeChangePage,
  makeCityConnectivity,
  makeCityDetail,
  makeCitySummary,
  makeCoverageAnalytics,
  makeCoveragePacks,
  makeCoverageUnit,
  makeFacility,
  makeFacilityDetail,
  makeIxp,
  makeIxpTrafficResponse,
  makeLanding,
  makeNetworkPath,
  makeOutageAnalytics,
  makeOutageEvent,
  makePage,
  makePeeringEdge,
  makePathSearchResponse,
  makePrefix,
  makeResilienceResponse,
  makeRoute,
  makeRouteDetail,
  makeRoutingAnalytics,
  makeTrendSeries,
  makeTrendsResponse,
  makeWatchdogSummary,
  makeWatchlistItem,
} from './testFixtures'

const requests = {
  cities: [] as URL[],
  cityDetails: [] as string[],
  facilities: [] as URL[],
  facilityDetails: [] as string[],
  ixps: [] as URL[],
  analytics: [] as URL[],
  sources: [] as URL[],
  outages: [] as URL[],
  outageAnalytics: [] as URL[],
  ixpTraffic: [] as URL[],
  coverage: [] as URL[],
  coveragePacks: [] as URL[],
  coverageAnalytics: [] as URL[],
  historyTrends: [] as URL[],
  historyChanges: [] as URL[],
  graphPaths: [] as URL[],
  graphResilience: [] as URL[],
}

function citiesHandler(
  items = [
    makeCitySummary(),
    makeCitySummary({
      id: 2,
      city_key: 'de:testburg-2',
      name: 'Testburg',
      country_code: 'DE',
      population: 123_456,
      facility_count: 4,
      ixp_count: 1,
      operator_count: 7,
      boundary_count: 1,
      declared_ixp_speed_mbps: 40_000,
      declared_ixp_port_count: 1,
      sources: ['GEONAMES'],
    }),
  ],
  total = 120,
) {
  return http.get('/api/infra/v1/network/cities', ({ request }) => {
    const url = new URL(request.url)
    requests.cities.push(url)
    const offset = Number(url.searchParams.get('offset') ?? 0)
    return HttpResponse.json(
      makePage(
        offset === 0
          ? items
          : [makeCitySummary({ id: 3, name: 'Offset City', country_code: 'PL' })],
        total,
        offset,
      ),
    )
  })
}

function cityDetailHandler() {
  const detail = makeCityDetail({
    city: makeCitySummary(),
    // Simulate unexpected raw fields; the UI must never surface them.
    ...({
      raw: { email: 'raw@example.test' },
      email: 'raw@example.test',
      phone: '+48 500 000 000',
      notes: 'raw notes',
      ipaddr4: '198.51.100.4',
      ipaddr6: '2001:db8::5',
    } as object),
  })
  return http.get('/api/infra/v1/network/cities/:id', ({ params }) => {
    requests.cityDetails.push(String(params.id))
    return HttpResponse.json(detail)
  })
}

function facilitiesHandler(items = [makeFacility()], total = items.length) {
  return http.get('/api/infra/v1/network/facilities', ({ request }) => {
    const url = new URL(request.url)
    requests.facilities.push(url)
    return HttpResponse.json(makePage(items, total, Number(url.searchParams.get('offset') ?? 0)))
  })
}

function facilityDetailHandler(response = makeFacilityDetail()) {
  return http.get('/api/infra/v1/network/facilities/:id', ({ params }) => {
    requests.facilityDetails.push(String(params.id))
    return HttpResponse.json(response)
  })
}

function ixpsHandler(items = [makeIxp()], total = items.length) {
  return http.get('/api/infra/v1/network/ixps', ({ request }) => {
    const url = new URL(request.url)
    requests.ixps.push(url)
    return HttpResponse.json(makePage(items, total, Number(url.searchParams.get('offset') ?? 0)))
  })
}

function analyticsHandler(response = makeAnalytics()) {
  return http.get('/api/v1/analytics/network', ({ request }) => {
    requests.analytics.push(new URL(request.url))
    return HttpResponse.json(response)
  })
}

function sourcesHandler(
  sources = [GISCO_SOURCE, PEERINGDB_SOURCE, FUTURE_SOURCE],
) {
  return http.get('/api/infra/v1/network/sources', ({ request }) => {
    requests.sources.push(new URL(request.url))
    return HttpResponse.json({
      generated_at: '2026-12-01T03:00:00Z',
      sources,
    })
  })
}

function routingAnalyticsHandler() {
  return http.get('/api/v1/analytics/network/routing', () =>
    HttpResponse.json(makeRoutingAnalytics()),
  )
}

function routingAsnsHandler() {
  return http.get('/api/infra/v1/network/asns', () =>
    HttpResponse.json({
      ...makePage([
        makeAsnSummary(),
        makeAsnSummary({
          id: 2,
          asn: 64501,
          name: 'Test Peer',
          country_code: 'DE',
          operator_id: null,
          operator_name: null,
          ixp_count: 0,
          city_count: 0,
          prefix_count_v4: 0,
          prefix_count_v6: 0,
        }),
      ]),
      logical_notice:
        'Logiczna topologia BGP — nie oznacza fizycznego przebiegu trasy ani pojemności łącza.',
    }),
  )
}

function routingAsnDetailHandler() {
  return http.get('/api/infra/v1/network/asns/:asn', () =>
    HttpResponse.json(makeAsnDetail()),
  )
}

function routingPrefixesHandler() {
  return http.get('/api/infra/v1/network/prefixes', () =>
    HttpResponse.json({
      ...makePage([makePrefix()]),
      logical_notice:
        'Logiczna topologia BGP — nie oznacza fizycznego przebiegu trasy ani pojemności łącza.',
    }),
  )
}

function routingPeeringHandler() {
  return http.get('/api/infra/v1/network/peering', () =>
    HttpResponse.json({
      ...makePage([makePeeringEdge()]),
      logical_notice:
        'Logiczna topologia BGP — nie oznacza fizycznego przebiegu trasy ani pojemności łącza.',
    }),
  )
}

function outagesHandler() {
  return http.get('/api/infra/v1/network/outages', ({ request }) => {
    requests.outages.push(new URL(request.url))
    return HttpResponse.json(
      makePage([
        makeOutageEvent(),
        makeOutageEvent({
          id: 902,
          scope: 'ASN',
          asn: 64500,
          title: 'Testowa awaria sieci AS64500 (dane syntetyczne)',
        }),
      ]),
    )
  })
}

function outageAnalyticsHandler() {
  return http.get('/api/v1/analytics/network/outages', ({ request }) => {
    requests.outageAnalytics.push(new URL(request.url))
    return HttpResponse.json(makeOutageAnalytics())
  })
}

function ixpTrafficHandler() {
  return http.get('/api/v1/analytics/network/ixp-traffic', ({ request }) => {
    requests.ixpTraffic.push(new URL(request.url))
    return HttpResponse.json(makeIxpTrafficResponse())
  })
}

function coverageHandler() {
  return http.get('/api/infra/v1/network/coverage', ({ request }) => {
    const url = new URL(request.url)
    requests.coverage.push(url)
    const country = url.searchParams.get('country')
    const technology = url.searchParams.get('technology')
    const metric = url.searchParams.get('metric')
    const level = url.searchParams.get('level')
    const period = url.searchParams.get('period_date')
    const items = [makeCoverageUnit()].filter((unit) => {
      if (country && unit.country_code !== country) return false
      if (technology && unit.technology !== technology) return false
      if (metric && unit.metric !== metric) return false
      if (level && unit.level !== level) return false
      if (period && unit.period_date !== period) return false
      return true
    })
    return HttpResponse.json(makePage(items, items.length))
  })
}

function coveragePacksHandler() {
  return http.get('/api/infra/v1/network/coverage/packs', ({ request }) => {
    requests.coveragePacks.push(new URL(request.url))
    return HttpResponse.json(makeCoveragePacks())
  })
}

function coverageAnalyticsHandler() {
  return http.get('/api/v1/analytics/network/coverage', ({ request }) => {
    requests.coverageAnalytics.push(new URL(request.url))
    return HttpResponse.json(makeCoverageAnalytics())
  })
}

function historyTrendsHandler() {
  return http.get('/api/v1/analytics/network/trends', ({ request }) => {
    requests.historyTrends.push(new URL(request.url))
    return HttpResponse.json(
      makeTrendsResponse({
        metrics: [makeTrendSeries()],
      }),
    )
  })
}

function historyChangesHandler() {
  return http.get('/api/infra/v1/network/changes', ({ request }) => {
    requests.historyChanges.push(new URL(request.url))
    return HttpResponse.json(makeChangePage([makeChangeEvent()], 1, 0))
  })
}

function graphPathsHandler() {
  return http.get('/api/infra/v1/network/graph/paths', ({ request }) => {
    requests.graphPaths.push(new URL(request.url))
    return HttpResponse.json(
      makePathSearchResponse({ paths: [makeNetworkPath()] }),
    )
  })
}

function graphResilienceHandler() {
  return http.get('/api/infra/v1/network/graph/resilience', ({ request }) => {
    requests.graphResilience.push(new URL(request.url))
    return HttpResponse.json(makeResilienceResponse())
  })
}

function historyWatchlistHandlers() {
  return [
    http.get('/api/v1/watchdogs', () =>
      HttpResponse.json({
        items: [makeWatchdogSummary()],
        total: 1,
        limit: 50,
        offset: 0,
      }),
    ),
    http.get('/api/infra/v1/network/watchlist', () =>
      HttpResponse.json([makeWatchlistItem()]),
    ),
  ]
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  requests.cities.length = 0
  requests.cityDetails.length = 0
  requests.facilities.length = 0
  requests.facilityDetails.length = 0
  requests.ixps.length = 0
  requests.analytics.length = 0
  requests.sources.length = 0
  requests.outages.length = 0
  requests.outageAnalytics.length = 0
  requests.ixpTraffic.length = 0
  requests.coverage.length = 0
  requests.coveragePacks.length = 0
  requests.coverageAnalytics.length = 0
  requests.historyTrends.length = 0
  requests.historyChanges.length = 0
  requests.graphPaths.length = 0
  requests.graphResilience.length = 0
  server.use(
    citiesHandler(),
    cityDetailHandler(),
    facilitiesHandler(),
    facilityDetailHandler(),
    ixpsHandler(),
    analyticsHandler(),
    sourcesHandler(),
    routingAnalyticsHandler(),
    routingAsnsHandler(),
    routingAsnDetailHandler(),
    routingPrefixesHandler(),
    routingPeeringHandler(),
    outagesHandler(),
    outageAnalyticsHandler(),
    ixpTrafficHandler(),
    coverageHandler(),
    coveragePacksHandler(),
    coverageAnalyticsHandler(),
    historyTrendsHandler(),
    historyChangesHandler(),
    graphPathsHandler(),
    graphResilienceHandler(),
    ...historyWatchlistHandlers(),
    http.get('/api/infra/v1/network/cities/:id/connectivity', ({ params }) =>
      HttpResponse.json(
        makeCityConnectivity({ city_id: Number(params.id), routes: [] }),
      ),
    ),
  )
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  combobox: string,
  option: string,
) {
  await user.click(screen.getByRole('combobox', { name: combobox }))
  await user.click(await screen.findByRole('option', { name: option }))
}

describe('NetworkPage', () => {
  it('renders the title, tabs, heading hierarchy and city table with hidden raw fields absent', async () => {
    renderApp({ route: '/network' })

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Sieć i miasta' }),
    ).toBeInTheDocument()
    expect(screen.getByRole('tab', { name: 'Miasta' })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    expect(screen.getByRole('tab', { name: 'Obiekty' })).toBeInTheDocument()
    expect(screen.getByRole('tab', { name: 'IXP' })).toBeInTheDocument()
    expect(screen.getByRole('tab', { name: 'Analityka' })).toBeInTheDocument()
    expect(screen.getByRole('tab', { name: 'Źródła' })).toBeInTheDocument()
    expect(
      await screen.findByRole('heading', { level: 2, name: 'Miasta' }),
    ).toBeInTheDocument()
    expectHeadingHierarchy()

    const rows = await screen.findAllByTestId('network-city-row')
    expect(rows).toHaveLength(2)
    expect(within(rows[0]!).getByText('Warszawa')).toBeInTheDocument()
    expect(within(rows[0]!).getByText('PL')).toBeInTheDocument()
    expect(within(rows[0]!).getByText(/1\s860\s281/)).toBeInTheDocument()
    expect(within(rows[0]!).getByText('12')).toBeInTheDocument()
    expect(within(rows[0]!).getByText('21')).toBeInTheDocument()
    expect(screen.getByText('140 Gb/s')).toBeInTheDocument()
    expect(screen.getByText(DECLARED_IXP_CAPACITY_NOTE)).toBeInTheDocument()
    expect(screen.getByText(NETWORK_ATTRIBUTION)).toBeInTheDocument()

    const headers = screen.getAllByRole('columnheader').map((cell) => cell.textContent)
    expect(headers).toEqual(
      expect.arrayContaining([
        'Miasto',
        'Kraj',
        'Populacja',
        'Obiekty',
        'IXP',
        'Operatorzy',
        'Źródła',
        'Deklarowana pojemność portów IXP (PeeringDB)',
        'Akcje',
      ]),
    )

    expect(requests.cities[0]?.searchParams.get('limit')).toBe('50')
    expect(requests.cities[0]?.searchParams.get('offset')).toBe('0')
    expect(screen.queryByText('raw@example.test')).not.toBeInTheDocument()
  })

  it('canonicalizes the country field to uppercase and updates the URL and API request', async () => {
    const user = userEvent.setup()
    const { router } = renderApp({ route: '/network' })
    await screen.findAllByTestId('network-city-row')

    const country = screen.getByLabelText('Kraj (ISO2)')
    expect(country).toHaveAttribute('placeholder', 'np. PL, DE')
    await user.type(country, 'pl')

    await waitFor(() => {
      expect(new URLSearchParams(router.state.location.search).get('country')).toBe('PL')
      expect(requests.cities.at(-1)?.searchParams.get('country')).toBe('PL')
      expect(requests.cities.at(-1)?.searchParams.get('offset')).toBe('0')
    })
    expect(country).toHaveValue('PL')
  })

  it('commits debounced search and resets the page', async () => {
    const { router } = renderApp({ route: '/network?page=2' })
    await screen.findByTestId('network-city-row')
    await waitFor(() =>
      expect(requests.cities.at(-1)?.searchParams.get('offset')).toBe('50'),
    )

    const searchbox = screen.getByRole('searchbox', { name: 'Szukaj miasta' })
    fireEvent.change(searchbox, { target: { value: 'Testowo ' } })
    expect(router.state.location.search).toContain('page=2')

    await waitFor(() => {
      const params = new URLSearchParams(router.state.location.search)
      expect(params.get('q')).toBe('Testowo')
      expect(params.get('page')).toBeNull()
      expect(requests.cities.at(-1)?.searchParams.get('q')).toBe('Testowo')
      expect(requests.cities.at(-1)?.searchParams.get('offset')).toBe('0')
    })
  })

  it('paginates through cities and restores URL state', async () => {
    const user = userEvent.setup()
    const { router } = renderApp({ route: '/network' })
    await screen.findAllByTestId('network-city-row')
    expect(screen.getByText('Strona 1 z 3')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Następna strona' }))
    await waitFor(() => {
      expect(new URLSearchParams(router.state.location.search).get('page')).toBe('2')
      expect(requests.cities.at(-1)?.searchParams.get('offset')).toBe('50')
    })
    expect(await screen.findByText('Offset City')).toBeInTheDocument()
  })

  it('opens city details from the URL and closing keeps the remaining parameters', async () => {
    const user = userEvent.setup()
    const { router } = renderApp({
      route: '/network?country=PL&q=War&page=1',
    })
    const rows = await screen.findAllByTestId('network-city-row')

    await user.click(within(rows[0]!).getByRole('button', { name: 'Szczegóły' }))

    await waitFor(() =>
      expect(new URLSearchParams(router.state.location.search).get('city')).toBe('1'),
    )
    expect(
      await screen.findByRole('heading', { name: 'Warszawa' }),
    ).toBeInTheDocument()
    expect(requests.cityDetails).toContain('1')
    expect(screen.queryByText('raw@example.test')).not.toBeInTheDocument()
    expect(screen.queryByText('raw notes')).not.toBeInTheDocument()

    const dialog = screen.getByRole('dialog')
    await user.click(within(dialog).getByRole('button', { name: 'Zamknij' }))
    await waitFor(() => {
      const params = new URLSearchParams(router.state.location.search)
      expect(params.get('city')).toBeNull()
      expect(params.get('country')).toBe('PL')
      expect(params.get('q')).toBe('War')
    })
  })

  it('adds up to three cities to compare, disables invalid additions and clears the comparison', async () => {
    const user = userEvent.setup()
    server.use(
      citiesHandler(
        [
          makeCitySummary({ id: 1, name: 'Warszawa' }),
          makeCitySummary({ id: 2, name: 'Kraków', city_key: 'pl:krakow-2' }),
          makeCitySummary({ id: 3, name: 'Gdańsk', city_key: 'pl:gdansk-3' }),
          makeCitySummary({ id: 4, name: 'Poznań', city_key: 'pl:poznan-4' }),
        ],
        4,
      ),
    )
    const { router } = renderApp({ route: '/network' })
    const rows = await screen.findAllByTestId('network-city-row')

    await user.click(within(rows[0]!).getByRole('button', { name: 'Porównaj' }))
    await user.click(within(rows[1]!).getByRole('button', { name: 'Porównaj' }))
    await waitFor(() => {
      const compare = new URLSearchParams(router.state.location.search).get('compare')
      expect(compare?.split(',')).toEqual(['1', '2'])
    })
    expect(within(rows[0]!).getByRole('button', { name: 'Porównaj' })).toBeDisabled()
    expect(
      await screen.findByRole('heading', { name: 'Porównanie miast' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('table', { name: 'Porównanie miast' }),
    ).toBeInTheDocument()

    await user.click(within(rows[2]!).getByRole('button', { name: 'Porównaj' }))
    await waitFor(() =>
      expect(
        new URLSearchParams(router.state.location.search)
          .get('compare')
          ?.split(','),
      ).toEqual(['1', '2', '3']),
    )
    expect(within(rows[3]!).getByRole('button', { name: 'Porównaj' })).toBeDisabled()

    await user.click(screen.getByRole('link', { name: 'Wyczyść porównanie' }))
    await waitFor(() => {
      expect(
        new URLSearchParams(router.state.location.search).get('compare'),
      ).toBeNull()
    })
    expect(
      screen.queryByRole('heading', { name: 'Porównanie miast' }),
    ).not.toBeInTheDocument()
  })

  it('filter and pagination state for facilities and IXPs is URL-owned and rendered', async () => {
    const user = userEvent.setup()
    const { router } = renderApp({ route: '/network' })
    await screen.findAllByTestId('network-city-row')

    await user.click(screen.getByRole('tab', { name: 'Obiekty' }))
    await waitFor(() =>
      expect(new URLSearchParams(router.state.location.search).get('tab')).toBe(
        'facilities',
      ),
    )
    expect(
      await screen.findByRole('heading', { level: 2, name: 'Obiekty' }),
    ).toBeInTheDocument()
    expect(await screen.findByText('Test Data Center A')).toBeInTheDocument()
    expect(screen.getByText('Centrum danych')).toBeInTheDocument()
    expect(screen.getByText('Aktywne')).toBeInTheDocument()
    expect(screen.getAllByText(DECLARED_IXP_CAPACITY_NOTE).length).toBeGreaterThan(0)

    await selectOption(user, 'Filtr typu obiektu', 'Centrum danych')
    await waitFor(() => {
      const params = new URLSearchParams(router.state.location.search)
      expect(params.get('type')).toBe('DATACENTER')
      expect(requests.facilities.at(-1)?.searchParams.get('type')).toBe('DATACENTER')
    })

    await selectOption(user, 'Filtr statusu obiektu', 'Planowane')
    await waitFor(() => {
      expect(requests.facilities.at(-1)?.searchParams.get('status')).toBe('PLANNED')
    })

    await user.click(screen.getByRole('tab', { name: 'IXP' }))
    await waitFor(() =>
      expect(new URLSearchParams(router.state.location.search).get('tab')).toBe('ixps'),
    )
    expect(
      await screen.findByRole('heading', { level: 2, name: 'IXP' }),
    ).toBeInTheDocument()
    expect(await screen.findByText('TEST-IX-A')).toBeInTheDocument()
    expect(
      within(screen.getByTestId('network-ixp-row')).getByText('Miasto'),
    ).toBeInTheDocument()
    expect(within(screen.getByTestId('network-ixp-row')).getByText('140 Gb/s')).toBeInTheDocument()
    expect(within(screen.getByTestId('network-ixp-row')).getByText('Porty: 2 (operacyjne: 1)')).toBeInTheDocument()
    expect(within(screen.getByTestId('network-ixp-row')).getByText('100 Gb/s')).toBeInTheDocument()
    expect(screen.getByText(DECLARED_IXP_CAPACITY_NOTE)).toBeInTheDocument()
    expect(requests.ixps.at(-1)?.searchParams.get('limit')).toBe('50')
  })

  it('opens facility details from the facilities list action and closing keeps filters and page', async () => {
    const user = userEvent.setup()
    server.use(facilitiesHandler([makeFacility()], 120))
    const { router } = renderApp({
      route:
        '/network?tab=facilities&country=PL&q=Test&operator=Test&type=DATACENTER&status=ACTIVE&page=2',
    })
    const row = await screen.findByTestId('network-facility-row')

    await user.click(within(row).getByRole('button', { name: 'Szczegóły' }))
    await waitFor(() => {
      const params = new URLSearchParams(router.state.location.search)
      expect(params.get('facility')).toBe('100')
      expect(params.get('tab')).toBe('facilities')
    })
    expect(
      await screen.findByRole('heading', { name: 'Test Data Center A' }),
    ).toBeInTheDocument()
    expect(screen.getByTestId('facility-detail-panel')).toBeInTheDocument()
    expect(requests.facilityDetails).toContain('100')

    await user.click(
      within(screen.getByRole('dialog')).getByRole('button', {
        name: 'Zamknij panel',
      }),
    )
    await waitFor(() => {
      const params = new URLSearchParams(router.state.location.search)
      expect(params.get('facility')).toBeNull()
      expect(params.get('tab')).toBe('facilities')
      expect(params.get('country')).toBe('PL')
      expect(params.get('q')).toBe('Test')
      expect(params.get('operator')).toBe('Test')
      expect(params.get('type')).toBe('DATACENTER')
      expect(params.get('status')).toBe('ACTIVE')
      expect(params.get('page')).toBe('2')
    })
  })

  it('opens the facility detail panel from url and closing clears facility preserving tab and filters', async () => {
    const user = userEvent.setup()
    const { router } = renderApp({
      route: '/network?tab=facilities&country=PL&facility=100',
    })

    expect(
      await screen.findByRole('heading', { name: 'Test Data Center A' }),
    ).toBeInTheDocument()
    expect(screen.getByRole('dialog')).toBeInTheDocument()
    expect(requests.facilityDetails).toContain('100')

    await user.click(
      within(screen.getByRole('dialog')).getByRole('button', {
        name: 'Zamknij panel',
      }),
    )
    await waitFor(() => {
      const params = new URLSearchParams(router.state.location.search)
      expect(params.get('tab')).toBe('facilities')
      expect(params.get('facility')).toBeNull()
      expect(params.get('country')).toBe('PL')
    })
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('clears the open facility detail when switching tabs', async () => {
    const { router } = renderApp({
      route: '/network?tab=facilities&country=PL&facility=100',
    })

    expect(
      await screen.findByRole('heading', { name: 'Test Data Center A' }),
    ).toBeInTheDocument()
    expect(screen.getByTestId('facility-detail-panel')).toBeInTheDocument()

    const citiesTab = screen.getByRole('tab', {
      name: 'Miasta',
      hidden: true,
    })
    fireEvent.mouseDown(citiesTab, { button: 0 })
    fireEvent.click(citiesTab)
    await waitFor(() => {
      const params = new URLSearchParams(router.state.location.search)
      expect(params.get('facility')).toBeNull()
      expect(params.get('tab')).toBeNull()
      expect(params.get('country')).toBe('PL')
    })
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(
      await screen.findAllByTestId('network-city-row'),
    ).toHaveLength(2)
  })

  it('shows friendly city source labels and documents filter scope', async () => {
    renderApp({ route: '/network' })
    const row = (await screen.findAllByTestId('network-city-row'))[0]!
    expect(within(row).getByText('GeoNames')).toBeInTheDocument()
    expect(within(row).getByText('OpenStreetMap')).toBeInTheDocument()
    expect(within(row).getByText('PeeringDB')).toBeInTheDocument()
    expect(within(row).queryByText('GEONAMES')).not.toBeInTheDocument()
    expect(
      screen.getByTestId('network-filter-scope-note'),
    ).toHaveTextContent(/operatora/i)
  })

  it('renders analytics and sources tabs including the pending FUTURE_SOURCE note', async () => {
    const user = userEvent.setup()
    renderApp({ route: '/network' })
    await screen.findAllByTestId('network-city-row')

    await user.click(screen.getByRole('tab', { name: 'Analityka' }))
    expect(
      await screen.findByRole('heading', { level: 2, name: 'Analityka sieci' }),
    ).toBeInTheDocument()
    expect(await screen.findByTestId('network-kpi-declared-ixp')).toHaveTextContent(
      '140 Gb/s',
    )
    expect(requests.analytics.length).toBeGreaterThan(0)

    await user.click(screen.getByRole('tab', { name: 'Źródła' }))
    expect(
      await screen.findByRole('heading', { level: 2, name: 'Źródła danych' }),
    ).toBeInTheDocument()
    expect(await screen.findByText('Future research source')).toBeInTheDocument()
    expect(screen.getByText('Oczekuje na zgodę')).toBeInTheDocument()
    expect(screen.getByText('Wymagana pisemna zgoda')).toBeInTheDocument()
    expect(screen.getByText(NETWORK_PENDING_NOTE)).toBeInTheDocument()
    expect(screen.getByText(NETWORK_NONCOMMERCIAL_NOTE)).toBeInTheDocument()
    expect(
      screen.getAllByText(/© EuroGeographics for the administrative boundaries/).length,
    ).toBeGreaterThan(0)
    expect(
      screen.getByText('PeeringDB — AUP, użycie badawcze/niekomercyjne'),
    ).toBeInTheDocument()
    expect(requests.sources.length).toBe(1)
  })

  it('shows loading, empty and error/retry states', async () => {
    const user = userEvent.setup()
    let calls = 0
    let release: (() => void) | undefined
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    server.use(
      http.get('/api/infra/v1/network/cities', async () => {
        calls += 1
        if (calls === 1) {
          await pending
          return HttpResponse.json(makePage([]))
        }
        if (calls === 2) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw backend error' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makePage([makeCitySummary()], 1))
      }),
    )

    const { unmount } = renderApp({ route: '/network' })
    expect(await screen.findByTestId('network-page')).toBeInTheDocument()
    await waitFor(() =>
      expect(
        document.querySelector(
          '[data-slot="loading-state"][data-variant="table"]',
        ),
      ).not.toBeNull(),
    )
    release?.()
    expect(
      await screen.findByText(/Brak danych/),
    ).toBeInTheDocument()
    unmount()

    renderApp({ route: '/network?page=2' })
    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('Wystąpił błąd serwera')
    expect(alert).not.toHaveTextContent('raw backend error')
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    expect(await screen.findByText('Warszawa')).toBeInTheDocument()
  })

  it('restores malformed URL parameters to defaults and canonicalizes valid ones', async () => {
    const { router } = renderApp({
      route: '/network?tab=bogus&country=pl&page=0',
    })

    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    expect(await screen.findAllByTestId('network-city-row')).toHaveLength(2)
    expect(requests.cities.at(-1)?.searchParams.get('country')).toBeNull()
  })

  it('renders all Wave 7 tabs in canonical order and switches URL-owned tabs', async () => {
    const user = userEvent.setup()
    server.use(
      http.get('/api/infra/v1/network/routes', () =>
        HttpResponse.json(makePage([makeRoute()], 1)),
      ),
      http.get('/api/infra/v1/network/landings', () =>
        HttpResponse.json(makePage([makeLanding()], 1)),
      ),
      http.get('/api/v1/analytics/network/backbone', () =>
        HttpResponse.json(makeBackboneAnalytics()),
      ),
      http.get('/api/v1/analytics/network/bandwidth', () =>
        HttpResponse.json(makeBandwidthAnalytics()),
      ),
    )
    const { router } = renderApp({ route: '/network' })
    await screen.findAllByTestId('network-city-row')

    expect(
      screen.getAllByRole('tab').map((tab) => tab.textContent),
    ).toEqual([
      'Miasta',
      'Obiekty',
      'IXP',
      'Trasy',
      'Punkty lądowania',
      'Łączność',
      'Przepustowość',
      'Analityka',
      'ASN i routing',
      'Awarie i ruch',
      'Pokrycie',
      'Źródła',
      'Historia i trendy',
      'Ścieżki i odporność',
    ])

    await user.click(screen.getByRole('tab', { name: 'Trasy' }))
    await waitFor(() =>
      expect(new URLSearchParams(router.state.location.search).get('tab')).toBe(
        'routes',
      ),
    )
    expect(
      await screen.findByRole('heading', { level: 2, name: 'Trasy' }),
    ).toBeInTheDocument()
    expect(await screen.findByText('Test Fiber A–B')).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: 'Punkty lądowania' }))
    await waitFor(() =>
      expect(new URLSearchParams(router.state.location.search).get('tab')).toBe(
        'landings',
      ),
    )
    expect(await screen.findByText('Test Landing A')).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: 'Łączność' }))
    await waitFor(() =>
      expect(new URLSearchParams(router.state.location.search).get('tab')).toBe(
        'connectivity',
      ),
    )
    expect(await screen.findByTestId('network-backbone-kpi-routes')).toHaveTextContent(
      '12',
    )

    await user.click(screen.getByRole('tab', { name: 'Przepustowość' }))
    await waitFor(() =>
      expect(new URLSearchParams(router.state.location.search).get('tab')).toBe(
        'bandwidth',
      ),
    )
    expect(
      await screen.findByRole('heading', {
        level: 3,
        name: 'Deklarowana pojemność portów IXP (PeeringDB)',
      }),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: 'ASN i routing' }))
    await waitFor(() =>
      expect(new URLSearchParams(router.state.location.search).get('tab')).toBe(
        'routing',
      ),
    )
    expect(
      await screen.findByRole('heading', { level: 2, name: 'ASN i routing' }),
    ).toBeInTheDocument()
    expect((await screen.findAllByText('AS64500')).length).toBeGreaterThan(0)

    await user.click(screen.getByRole('tab', { name: 'Awarie i ruch' }))
    await waitFor(() =>
      expect(new URLSearchParams(router.state.location.search).get('tab')).toBe(
        'outages',
      ),
    )
    expect(
      await screen.findByRole('heading', { level: 2, name: 'Awarie i ruch' }),
    ).toBeInTheDocument()
    expect(await screen.findAllByTestId('network-outage-row')).toHaveLength(2)

    await user.click(screen.getByRole('tab', { name: 'Pokrycie' }))
    await waitFor(() =>
      expect(new URLSearchParams(router.state.location.search).get('tab')).toBe(
        'coverage',
      ),
    )
    expect(
      await screen.findByRole('heading', { level: 2, name: 'Pokrycie' }),
    ).toBeInTheDocument()
    expect(
      await screen.findAllByTestId('network-coverage-unit-row'),
    ).toHaveLength(1)
  })

  it('opens coverage deep link and applies URL filters to list and analytics requests, preserving them on tab switches', async () => {
    const user = userEvent.setup()
    const { router } = renderApp({
      route:
        '/network?tab=coverage&country=FR&coverage_tech=FTTH&coverage_metric=COVERAGE_PCT&coverage_level=LAU&coverage_period=2026-09-30',
    })
    expect(
      await screen.findByRole('heading', { level: 2, name: 'Pokrycie' }),
    ).toBeInTheDocument()
    expect(screen.getByRole('tab', { name: 'Pokrycie' })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    expect(
      await screen.findAllByTestId('network-coverage-unit-row'),
    ).toHaveLength(1)
    await waitFor(() => {
      const list = requests.coverage.at(-1)
      expect(list?.searchParams.get('country')).toBe('FR')
      expect(list?.searchParams.get('technology')).toBe('FTTH')
      expect(list?.searchParams.get('metric')).toBe('COVERAGE_PCT')
      expect(list?.searchParams.get('level')).toBe('LAU')
      expect(list?.searchParams.get('period_date')).toBe('2026-09-30')
      expect(list?.searchParams.get('limit')).toBe('50')
      expect(list?.searchParams.get('offset')).toBe('0')
      const analytics = requests.coverageAnalytics.at(-1)
      expect(analytics?.searchParams.get('country')).toBe('FR')
      expect(analytics?.searchParams.get('technology')).toBe('FTTH')
      expect(analytics?.searchParams.get('metric')).toBeNull()
    })
    expect(requests.coveragePacks.length).toBeGreaterThan(0)
    expect(new URLSearchParams(router.state.location.search).get('tab')).toBe(
      'coverage',
    )

    await user.click(screen.getByRole('tab', { name: 'Miasta' }))
    await waitFor(() =>
      expect(screen.getByRole('tab', { name: 'Miasta' })).toHaveAttribute(
        'aria-selected',
        'true',
      ),
    )
    expect(
      new URLSearchParams(router.state.location.search).get('tab'),
    ).toBeNull()
    await user.click(screen.getByRole('tab', { name: 'Pokrycie' }))
    await waitFor(() => {
      const params = new URLSearchParams(router.state.location.search)
      expect(params.get('tab')).toBe('coverage')
      expect(params.get('country')).toBe('FR')
      expect(params.get('coverage_tech')).toBe('FTTH')
      expect(params.get('coverage_metric')).toBe('COVERAGE_PCT')
      expect(params.get('coverage_level')).toBe('LAU')
      expect(params.get('coverage_period')).toBe('2026-09-30')
    })
    expect(
      await screen.findAllByTestId('network-coverage-unit-row'),
    ).toHaveLength(1)
  })

  it('open outages deep link applies URL filters to list, analytics and IXP requests', async () => {
    const { router } = renderApp({
      route:
        '/network?tab=outages&outages_country=PL&outages_asn=64500&outages_from=2026-12-01&outages_to=2026-12-31',
    })
    expect(
      await screen.findByRole('heading', { level: 2, name: 'Awarie i ruch' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('tab', { name: 'Awarie i ruch' }),
    ).toHaveAttribute('aria-selected', 'true')
    expect(await screen.findAllByTestId('network-outage-row')).toHaveLength(2)

    await waitFor(() => {
      const list = requests.outages.at(-1)
      expect(list?.searchParams.get('country')).toBe('PL')
      expect(list?.searchParams.get('asn')).toBe('64500')
      expect(list?.searchParams.get('from')).toBe('2026-12-01')
      expect(list?.searchParams.get('to')).toBe('2026-12-31')
      const analytics = requests.outageAnalytics.at(-1)
      expect(analytics?.searchParams.get('country')).toBe('PL')
      expect(analytics?.searchParams.get('from')).toBe('2026-12-01')
      expect(analytics?.searchParams.get('to')).toBe('2026-12-31')
      const traffic = requests.ixpTraffic.at(-1)
      expect(traffic?.searchParams.get('from')).toBe('2026-12-01')
      expect(traffic?.searchParams.get('to')).toBe('2026-12-31')
    })
    expect(new URLSearchParams(router.state.location.search).get('tab')).toBe(
      'outages',
    )
  })

  it('opens the ASN detail panel from tab=routing&asn= deep link and closing preserves filters', async () => {
    const user = userEvent.setup()
    const { router } = renderApp({
      route: '/network?tab=routing&routing_country=PL&asn=64500',
    })

    expect(
      await screen.findByRole('heading', { name: 'AS64500 — Test AS' }),
    ).toBeInTheDocument()
    expect(screen.getByRole('dialog')).toBeInTheDocument()
    await user.click(
      within(screen.getByRole('dialog')).getByRole('button', {
        name: 'Zamknij panel',
      }),
    )
    await waitFor(() => {
      const params = new URLSearchParams(router.state.location.search)
      expect(params.get('asn')).toBeNull()
      expect(params.get('tab')).toBe('routing')
      expect(params.get('routing_country')).toBe('PL')
    })
  })

  it('opens the route detail panel from tab=routes&route= deep link and closing preserves filters', async () => {
    const user = userEvent.setup()
    server.use(
      http.get('/api/infra/v1/network/routes', () =>
        HttpResponse.json(makePage([makeRoute()], 1)),
      ),
      http.get('/api/infra/v1/network/routes/:id', () =>
        HttpResponse.json(
          makeRouteDetail({ route: makeRoute({ id: 4, name: 'Test Cable 4' }) }),
        ),
      ),
    )
    const { router } = renderApp({
      route: '/network?tab=routes&country=PL&route=4',
    })

    expect(
      await screen.findByRole('heading', { name: 'Test Cable 4' }),
    ).toBeInTheDocument()
    expect(screen.getByRole('dialog')).toBeInTheDocument()
    const close = within(screen.getByRole('dialog')).getByRole('button', {
      name: 'Zamknij panel',
    })
    await user.click(close)
    await waitFor(() => {
      const params = new URLSearchParams(router.state.location.search)
      expect(params.get('route')).toBeNull()
      expect(params.get('tab')).toBe('routes')
      expect(params.get('country')).toBe('PL')
    })
  })

  it('keeps the city list and detail usable on mobile cards', async () => {
    vi.stubGlobal(
      'matchMedia',
      vi.fn((query: string) => ({
        matches: query === '(max-width: 767px)',
        media: query,
        onchange: null,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
        addListener: vi.fn(),
        removeListener: vi.fn(),
        dispatchEvent: vi.fn(),
      })),
    )
    const user = userEvent.setup()
    renderApp({ route: '/network' })

    expect((await screen.findAllByTestId('network-city-row')).length).toBeGreaterThan(0)
    expect(
      document.querySelector('[data-slot="data-table-cards"]'),
    ).not.toBeNull()
    expect(screen.queryByRole('table')).not.toBeInTheDocument()

    await user.click(
      within(screen.getAllByTestId('network-city-row')[0]!).getByRole('button', {
        name: 'Szczegóły',
      }),
    )
    expect(
      await screen.findByRole('heading', { name: 'Warszawa' }),
    ).toBeInTheDocument()
  })

  it('opens the history deep link, applies URL-owned params and preserves them across tab switches', async () => {
    const user = userEvent.setup()
    const { router } = renderApp({
      route:
        '/network?tab=history&history_range=7d&history_metric=declared_ixp_speed_mbps&history_entity_type=IXP&history_entity_key=10',
    })

    expect(
      await screen.findByRole('heading', {
        level: 2,
        name: 'Historia i trendy',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('tab', { name: 'Historia i trendy' }),
    ).toHaveAttribute('aria-selected', 'true')
    expectHeadingHierarchy()

    await waitFor(() => expect(requests.historyTrends).toHaveLength(1))
    const trends = requests.historyTrends[0]
    expect(trends?.searchParams.get('metric')).toBe('declared_ixp_speed_mbps')
    expect(trends?.searchParams.get('entity_type')).toBe('IXP')
    expect(trends?.searchParams.get('entity_key')).toBe('10')
    expect(trends?.searchParams.get('from')).toMatch(/^\d{4}-\d{2}-\d{2}$/)
    expect(trends?.searchParams.get('to')).toMatch(/^\d{4}-\d{2}-\d{2}$/)

    await waitFor(() => expect(requests.historyChanges).toHaveLength(1))
    const changes = requests.historyChanges[0]
    expect(changes?.searchParams.get('from')).toBe(
      trends?.searchParams.get('from'),
    )
    expect(changes?.searchParams.get('to')).toBe(trends?.searchParams.get('to'))
    expect(changes?.searchParams.get('limit')).toBe('50')
    expect(changes?.searchParams.get('offset')).toBe('0')

    expect(await screen.findByRole('img', { name: /Deklarowana prędkość IXP/ })).toBeInTheDocument()
    expect(
      await screen.findByTestId('network-watchlist-count'),
    ).toHaveTextContent('Aktywnych wpisów: 1 / 50')

    await user.click(screen.getByRole('tab', { name: 'Miasta' }))
    await waitFor(() =>
      expect(
        new URLSearchParams(router.state.location.search).get('tab'),
      ).toBeNull(),
    )
    await user.click(screen.getByRole('tab', { name: 'Historia i trendy' }))
    await waitFor(() => {
      const params = new URLSearchParams(router.state.location.search)
      expect(params.get('tab')).toBe('history')
      expect(params.get('history_range')).toBe('7d')
      expect(params.get('history_metric')).toBe('declared_ixp_speed_mbps')
      expect(params.get('history_entity_type')).toBe('IXP')
      expect(params.get('history_entity_key')).toBe('10')
    })
    expect(
      await screen.findByRole('heading', {
        level: 2,
        name: 'Historia i trendy',
      }),
    ).toBeInTheDocument()
  })
  it('opens the graph deep link, requests paths with URL parameters and preserves tab switching', async () => {
    const user = userEvent.setup()
    const { router } = renderApp({
      route:
        '/network?tab=graph&graph_from=1&graph_to=2&graph_max_hops=2&avoid_countries=DE&avoid_routes=31&avoid_landings=42',
    })
    expect(
      await screen.findByRole('heading', {
        level: 2,
        name: 'Ścieżki i odporność',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('tab', { name: 'Ścieżki i odporność' }),
    ).toHaveAttribute('aria-selected', 'true')
    await waitFor(() => expect(requests.graphPaths).toHaveLength(1))
    const params = requests.graphPaths[0]!.searchParams
    expect(params.get('from_city_id')).toBe('1')
    expect(params.get('to_city_id')).toBe('2')
    expect(params.get('max_hops')).toBe('2')
    expect(params.get('avoid_country')).toBe('DE')
    expect(params.get('avoid_route_id')).toBe('31')
    expect(params.get('avoid_landing_id')).toBe('42')
    expect(
      await screen.findAllByTestId('network-graph-path-card'),
    ).toHaveLength(1)
    expect(requests.graphResilience).toHaveLength(0)

    await user.click(screen.getByRole('tab', { name: 'Miasta' }))
    await waitFor(() =>
      expect(
        new URLSearchParams(router.state.location.search).get('tab'),
      ).toBeNull(),
    )
    expect(
      new URLSearchParams(router.state.location.search).get('graph_from'),
    ).toBe('1')
    expect(
      new URLSearchParams(router.state.location.search).get('avoid_countries'),
    ).toBe('DE')
  })

})
