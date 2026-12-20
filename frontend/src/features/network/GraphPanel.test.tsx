import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { expectHeadingHierarchy } from '@/test/accessibility'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import { GraphPanel } from './GraphPanel'
import {
  NETWORK_ROUTING_NONCOMMERCIAL_NOTE,
  NETWORK_ROUTES_ATTRIBUTION,
  PATH_COMPLETE_CAPACITY_NOTE,
  PATH_INCOMPLETE_CAPACITY_NOTE,
  PATH_LOGICAL_NOTICE,
  RESILIENCE_LOGICAL_NOTICE,
} from './network'
import {
  makeCityDetail,
  makeCitySummary,
  makeNetworkPath,
  makeNetworkPathSegment,
  makePathSearchResponse,
  makePage,
  makeResilienceResponse,
} from './testFixtures'

function GraphLocationProbe() {
  const location = useLocation()
  return <div data-testid="graph-test-location">{location.search}</div>
}

function citiesHandler() {
  return http.get('/api/infra/v1/network/cities', () =>
    HttpResponse.json(
      makePage(
        [
          makeCitySummary({
            name: 'Testowo',
            city_key: 'pl:testowo-1',
          }),
          makeCitySummary({
            id: 2,
            city_key: 'de:testburg-2',
            name: 'Testburg',
            country_code: 'DE',
          }),
        ],
        2,
        0,
      ),
    ),
  )
}

function defaultPathsResponse(overrides = {}) {
  return makePathSearchResponse({
    logical_notice: PATH_LOGICAL_NOTICE,
    paths: [
      makeNetworkPath({
        hops: 1,
        total_length_km: 123.4,
        bottleneck_capacity_gbps: 1.2,
        has_approximate_segment: false,
        complete_capacity: true,
        source_keys: ['GEONAMES', 'OSM'],
        segments: [
          makeNetworkPathSegment({
            segment_id: 501,
            route_id: 31,
            route_name: 'TEST-CABLE-1',
            route_type: 'SUBMARINE_CABLE',
            from_city_id: 1,
            from_name: 'Testowo',
            to_city_id: 2,
            to_name: 'Testburg',
            from_country_code: 'PL',
            to_country_code: 'DE',
            length_km: 123.4,
            capacity_gbps: 1.2,
            fiber_pairs: 48,
            is_approximate: false,
            geometry_kind: 'SOURCE_GEOMETRY',
            geometry: {
              type: 'LineString',
              coordinates: [
                [21.0122, 52.2297],
                [13.405, 52.52],
              ],
            },
          }),
        ],
      }),
      makeNetworkPath({
        hops: 2,
        total_length_km: null,
        bottleneck_capacity_gbps: null,
        has_approximate_segment: true,
        complete_capacity: false,
        source_keys: ['EMODNET_HA', 'GEONAMES', 'OSM'],
        segments: [
          makeNetworkPathSegment({
            segment_id: 503,
            route_id: 32,
            route_name: 'TEST-EMODNET-1',
            route_type: 'SUBMARINE_CABLE',
            from_city_id: 1,
            from_name: 'Testowo',
            to_landing_id: 42,
            to_name: 'Test Landing B',
            from_country_code: 'PL',
            to_country_code: 'DE',
            length_km: null,
            capacity_gbps: null,
            fiber_pairs: null,
            is_approximate: true,
            geometry_kind: 'STRAIGHT_APPROX',
            geometry: {
              type: 'LineString',
              coordinates: [
                [21.0122, 52.2297],
                [10.0, 54.0],
              ],
            },
          }),
          makeNetworkPathSegment({
            segment_id: 505,
            route_id: 33,
            route_name: 'Test Fiber A–B',
            route_type: 'TERRESTRIAL_FIBER',
            from_landing_id: 42,
            from_name: 'Test Landing B',
            to_city_id: 2,
            to_name: 'Testburg',
            from_country_code: 'DE',
            to_country_code: 'DE',
            length_km: 456.7,
            capacity_gbps: 10,
            fiber_pairs: 96,
            is_approximate: false,
            geometry_kind: 'SOURCE_GEOMETRY',
            geometry: {
              type: 'LineString',
              coordinates: [
                [10.0, 54.0],
                [13.405, 52.52],
              ],
            },
          }),
        ],
      }),
    ],
    ...overrides,
  })
}

function defaultResilienceResponse(overrides = {}) {
  return makeResilienceResponse({
    generated_at: '2026-12-14T12:00:00Z',
    gated: false,
    removed: { kind: 'CITY', id_code: '1', name: 'Testowo' },
    before: { routes: 3, landings: 3, connected_pairs: 1 },
    after: {
      routes: 1,
      landings: 2,
      affected_routes: 2,
      affected_landings: 1,
    },
    affected_routes: [
      { route_id: 31, name: 'TEST-CABLE-1', reason: 'CITY_REMOVED' },
      { route_id: 33, name: 'Test Fiber A–B', reason: 'CITY_REMOVED' },
    ],
    isolated_cities: [
      { city_id: 2, city_name: 'Testburg', country_code: 'DE' },
    ],
    logical_notice: RESILIENCE_LOGICAL_NOTICE,
    ...overrides,
  })
}

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  comboboxName: string,
  optionName: string,
) {
  await user.click(screen.getByRole('combobox', { name: comboboxName }))
  await user.click(await screen.findByRole('option', { name: optionName }))
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  server.use(citiesHandler())
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

describe('GraphPanel', () => {
  it('renders logical notices, form controls and heading hierarchy without results until cities are chosen', async () => {
    renderWithProviders(
      <>
        <h1>Sieć i miasta</h1>
        <GraphPanel />
        <GraphLocationProbe />
      </>,
      { route: '/network?tab=graph' },
    )

    expect(
      await screen.findByRole('heading', {
        level: 2,
        name: 'Ścieżki i odporność',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 3, name: 'Wyszukiwanie ścieżek' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 3, name: 'Wyniki ścieżek' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 3, name: 'Symulacja uszkodzenia' }),
    ).toBeInTheDocument()
    expectHeadingHierarchy()
    expect(screen.getByTestId('network-graph-logical-notice')).toHaveTextContent(
      PATH_LOGICAL_NOTICE,
    )
    expect(
      screen.getByTestId('network-resilience-logical-notice'),
    ).toHaveTextContent(RESILIENCE_LOGICAL_NOTICE)
    expect(
      screen.getByTestId('network-graph-attribution'),
    ).toHaveTextContent(NETWORK_ROUTES_ATTRIBUTION)
    expect(screen.getByTestId('network-graph-attribution')).toHaveTextContent(
      NETWORK_ROUTING_NONCOMMERCIAL_NOTE,
    )
    expect(
      await screen.findByRole('combobox', { name: 'Miasto początkowe' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('combobox', { name: 'Miasto końcowe' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('combobox', { name: 'Maksymalna liczba przeskoków' }),
    ).toBeInTheDocument()
    expect(screen.getByLabelText('Unikane kraje (ISO2)')).toBeInTheDocument()
    expect(screen.getByLabelText('Unikane trasy (ID)')).toBeInTheDocument()
    expect(
      screen.getByLabelText('Unikane punkty lądowania (ID)'),
    ).toBeInTheDocument()
    expect(screen.getByTestId('network-graph-select-prompt')).toBeVisible()
    expect(
      screen.getByTestId('network-resilience-prompt'),
    ).toBeVisible()
  })

  it('renders path cards with metrics, capacity notes, approximate warning, segments and exact map links', async () => {
    const requests: URL[] = []
    server.use(
      http.get('/api/infra/v1/network/graph/paths', ({ request }) => {
        requests.push(new URL(request.url))
        return HttpResponse.json(defaultPathsResponse())
      }),
    )
    renderWithProviders(
      <>
        <GraphPanel />
        <GraphLocationProbe />
      </>,
      {
        route:
          '/network?tab=graph&graph_from=1&graph_to=2&graph_max_hops=4&avoid_countries=DE&avoid_routes=31&avoid_landings=42',
      },
    )

    const cards = await screen.findAllByTestId('network-graph-path-card')
    expect(cards).toHaveLength(2)
    expect(requests).toHaveLength(1)
    expect(Object.fromEntries(requests[0]!.searchParams)).toEqual({
      from_city_id: '1',
      to_city_id: '2',
      max_hops: '4',
      avoid_country: 'DE',
      avoid_route_id: '31',
      avoid_landing_id: '42',
    })

    const complete = cards[0]!
    expect(complete).toHaveTextContent('Ścieżka 1')
    expect(complete).toHaveTextContent('Liczba przeskoków: 1')
    expect(complete).toHaveTextContent('123,4 km')
    expect(complete).toHaveTextContent('1,2 Gb/s')
    expect(complete).toHaveTextContent(PATH_COMPLETE_CAPACITY_NOTE)
    expect(complete).toHaveTextContent('OpenStreetMap')
    expect(complete).toHaveTextContent('GeoNames')
    expect(complete).toHaveTextContent('TEST-CABLE-1')
    expect(complete).toHaveTextContent('Kabel podmorski')
    expect(complete).toHaveTextContent('Testowo (PL) → Testburg (DE)')
    expect(complete).toHaveTextContent('Geometria źródłowa · 2 pkt')
    expect(complete).toHaveTextContent(/Pary światłowodowe\s*48/)
    expect(
      complete.querySelector('[data-testid="network-graph-approximate-warning"]'),
    ).toBeNull()
    expect(within(complete).getByRole('link', { name: 'Pokaż na mapie' })).toHaveAttribute(
      'href',
      '/map?layers=path-highlight&pathFrom=1&pathTo=2&pathMinHops=4&pathIndex=0',
    )

    const approximate = cards[1]!
    expect(approximate).toHaveTextContent('Ścieżka 2')
    expect(approximate).toHaveTextContent('Liczba przeskoków: 2')
    expect(approximate).toHaveTextContent('Brak danych')
    expect(approximate).toHaveTextContent(PATH_INCOMPLETE_CAPACITY_NOTE)
    expect(
      approximate.querySelector(
        '[data-testid="network-graph-approximate-warning"]',
      ),
    ).toHaveTextContent(/przybliż/i)
    expect(approximate).toHaveTextContent('EMODnet Human Activities')
    expect(approximate).toHaveTextContent('TEST-EMODNET-1')
    expect(approximate).toHaveTextContent('Przybliżenie proste (miasto–miasto) · 2 pkt')
    expect(approximate).toHaveTextContent('Odcinek przybliżony')
    expect(approximate).toHaveTextContent('Testowo (PL) → Test Landing B (DE)')
    expect(approximate).toHaveTextContent('Brak danych')
    expect(within(approximate).getByRole('link', { name: 'Pokaż na mapie' })).toHaveAttribute(
      'href',
      '/map?layers=path-highlight&pathFrom=1&pathTo=2&pathMinHops=4&pathIndex=1',
    )

    const bodyText = document.body.textContent ?? ''
    for (const raw of [
      'SUBMARINE_CABLE',
      'TERRESTRIAL_FIBER',
      'SOURCE_GEOMETRY',
      'STRAIGHT_APPROX',
      'CITY_REMOVED',
    ]) {
      expect(bodyText).not.toContain(raw)
    }
  })

  it('updates URL parameters from selects and validates avoid inputs before applying', async () => {
    const user = userEvent.setup()
    const requests: URL[] = []
    server.use(
      http.get('/api/infra/v1/network/graph/paths', ({ request }) => {
        requests.push(new URL(request.url))
        return HttpResponse.json(defaultPathsResponse())
      }),
    )
    renderWithProviders(
      <>
        <GraphPanel />
        <GraphLocationProbe />
      </>,
      { route: '/network?tab=graph' },
    )

    await screen.findByRole('combobox', { name: 'Miasto początkowe' })
    await selectOption(user, 'Miasto początkowe', 'Testowo (PL)')
    await selectOption(user, 'Miasto końcowe', 'Testburg (DE)')
    await waitFor(() =>
      expect(screen.getByTestId('graph-test-location')).toHaveTextContent(
        'graph_from=1',
      ),
    )
    expect(screen.getByTestId('graph-test-location')).toHaveTextContent(
      'graph_to=2',
    )
    await waitFor(() => expect(requests).toHaveLength(1))
    expect(requests[0]!.searchParams.get('from_city_id')).toBe('1')
    expect(requests[0]!.searchParams.get('to_city_id')).toBe('2')
    expect(requests[0]!.searchParams.get('max_hops')).toBe('4')

    await selectOption(user, 'Maksymalna liczba przeskoków', '2 przeskoki')
    await waitFor(() =>
      expect(screen.getByTestId('graph-test-location')).toHaveTextContent(
        'graph_max_hops=2',
      ),
    )
    await waitFor(() => expect(requests).toHaveLength(2))
    expect(requests[1]!.searchParams.get('max_hops')).toBe('2')

    fireEvent.change(screen.getByLabelText('Unikane kraje (ISO2)'), {
      target: { value: 'de, BAD' },
    })
    await user.click(screen.getByRole('button', { name: 'Zastosuj filtry' }))
    expect(
      await screen.findByText(/Kody krajów muszą być dwuliterowymi kodami ISO2/),
    ).toBeInTheDocument()
    expect(screen.getByTestId('graph-test-location')).not.toHaveTextContent(
      'avoid_countries',
    )

    fireEvent.change(screen.getByLabelText('Unikane kraje (ISO2)'), {
      target: { value: 'de, pl, de' },
    })
    fireEvent.change(screen.getByLabelText('Unikane trasy (ID)'), {
      target: { value: '31, 33' },
    })
    fireEvent.change(screen.getByLabelText('Unikane punkty lądowania (ID)'), {
      target: { value: '41' },
    })
    await user.click(screen.getByRole('button', { name: 'Zastosuj filtry' }))
    await waitFor(() =>
      expect(screen.getByTestId('graph-test-location')).toHaveTextContent(
        'avoid_countries=DE%2CPL',
      ),
    )
    expect(screen.getByTestId('graph-test-location')).toHaveTextContent(
      'avoid_routes=31%2C33',
    )
    expect(screen.getByTestId('graph-test-location')).toHaveTextContent(
      'avoid_landings=41',
    )
    await waitFor(() => expect(requests).toHaveLength(3))
    expect(requests[2]!.searchParams.get('avoid_country')).toBe('DE,PL')
    expect(requests[2]!.searchParams.get('avoid_route_id')).toBe('31,33')
    expect(requests[2]!.searchParams.get('avoid_landing_id')).toBe('41')

    // Invalid IDs are rejected without updating the URL.
    fireEvent.change(screen.getByLabelText('Unikane trasy (ID)'), {
      target: { value: '31, abc' },
    })
    await user.click(screen.getByRole('button', { name: 'Zastosuj filtry' }))
    expect(
      await screen.findByText(/Identyfikatory muszą być dodatnimi liczbami/),
    ).toBeInTheDocument()

    // Choosing the same city shows a validation hint and stops querying.
    await selectOption(user, 'Miasto końcowe', 'Testowo (PL)')
    expect(
      await screen.findByTestId('network-graph-same-city-error'),
    ).toHaveTextContent('różne')
    await waitFor(() => expect(requests).toHaveLength(3))

    await user.click(
      screen.getByRole('button', { name: 'Wyczyść filtry ścieżek' }),
    )
    await waitFor(() => {
      const location = screen.getByTestId('graph-test-location').textContent
      expect(location).toContain('tab=graph')
      expect(location).not.toContain('graph_from')
      expect(location).not.toContain('graph_to')
      expect(location).not.toContain('graph_max_hops')
      expect(location).not.toContain('avoid_')
    })
  })

  it('injects a deep-linked city option that is outside the first page', async () => {
    server.use(
      http.get('/api/infra/v1/network/cities', () =>
        HttpResponse.json(
          makePage(
            [makeCitySummary({ id: 1, name: 'Testowo', country_code: 'PL' })],
            120,
            0,
          ),
        ),
      ),
      http.get('/api/infra/v1/network/cities/:id', () =>
        HttpResponse.json(
          makeCityDetail({
            city: makeCitySummary({
              id: 999,
              name: 'Deep City',
              country_code: 'DE',
            }),
          }),
        ),
      ),
      http.get('/api/infra/v1/network/graph/paths', () =>
        HttpResponse.json(defaultPathsResponse()),
      ),
    )

    renderWithProviders(<GraphPanel />, {
      route: '/network?tab=graph&graph_from=999&graph_to=1',
    })

    await waitFor(() =>
      expect(
        screen.getByRole('combobox', { name: 'Miasto początkowe' }),
      ).toHaveTextContent('Deep City (DE)'),
    )
    expect(
      screen.getByRole('combobox', { name: 'Miasto końcowe' }),
    ).toHaveTextContent('Testowo (PL)')
  })

  it('shows gated, empty and retryable error states in Polish', async () => {
    let calls = 0
    server.use(
      http.get('/api/infra/v1/network/graph/paths', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json({ error: { code: 'internal_error', message: 'boom' } }, { status: 500 })
        }
        return HttpResponse.json(
          defaultPathsResponse({ gated: true, paths: [] }),
        )
      }),
    )
    const user = userEvent.setup()
    renderWithProviders(<GraphPanel />, {
      route: '/network?tab=graph&graph_from=1&graph_to=2',
    })
    expect(
      await screen.findByRole('button', { name: /Spróbuj ponownie/ }),
    ).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /Spróbuj ponownie/ }))
    expect(
      await screen.findByTestId('network-graph-gated'),
    ).toHaveTextContent(/wyłączone/)
  })

  it('shows empty path state when no route matches exclusions', async () => {
    server.use(
      http.get('/api/infra/v1/network/graph/paths', () =>
        HttpResponse.json(defaultPathsResponse({ paths: [] })),
      ),
    )
    renderWithProviders(<GraphPanel />, {
      route:
        '/network?tab=graph&graph_from=1&graph_to=2&avoid_countries=PL',
    })
    expect(await screen.findByText('Brak ścieżek')).toBeInTheDocument()
    expect(
      screen.getByText(/Nie znaleziono ścieżki/),
    ).toBeInTheDocument()
  })

  it('simulates a city failure and renders removed, before/after counts, affected routes and isolated cities with Polish labels', async () => {
    const user = userEvent.setup()
    const requests: URL[] = []
    server.use(
      http.get('/api/infra/v1/network/graph/resilience', ({ request }) => {
        requests.push(new URL(request.url))
        return HttpResponse.json(defaultResilienceResponse())
      }),
    )
    renderWithProviders(<GraphPanel />, { route: '/network?tab=graph' })

    await screen.findByRole('combobox', { name: 'Rodzaj uszkodzenia' })
    await user.type(screen.getByLabelText('ID miasta'), '1')
    await user.click(screen.getByRole('button', { name: 'Symuluj uszkodzenie' }))

    expect(
      await screen.findByTestId('network-resilience-result'),
    ).toBeInTheDocument()
    expect(requests).toHaveLength(1)
    expect(Object.fromEntries(requests[0]!.searchParams)).toEqual({
      fail_city_id: '1',
    })
    expect(screen.getByTestId('network-resilience-removed')).toHaveTextContent(
      'Miasto',
    )
    expect(screen.getByTestId('network-resilience-removed')).toHaveTextContent(
      'Testowo',
    )
    expect(screen.getByTestId('network-resilience-removed')).toHaveTextContent(
      '1',
    )
    expect(
      screen.getByTestId('network-resilience-before-routes'),
    ).toHaveTextContent('3')
    expect(
      screen.getByTestId('network-resilience-before-landings'),
    ).toHaveTextContent('3')
    expect(
      screen.getByTestId('network-resilience-before-connected-pairs'),
    ).toHaveTextContent('1')
    expect(
      screen.getByTestId('network-resilience-after-routes'),
    ).toHaveTextContent('1')
    expect(
      screen.getByTestId('network-resilience-after-landings'),
    ).toHaveTextContent('2')
    expect(
      screen.getByTestId('network-resilience-after-affected-routes'),
    ).toHaveTextContent('2')
    expect(
      screen.getByTestId('network-resilience-after-affected-landings'),
    ).toHaveTextContent('1')

    const affectedRows = screen.getAllByTestId(
      'network-resilience-affected-route-row',
    )
    expect(affectedRows).toHaveLength(2)
    expect(affectedRows[0]).toHaveTextContent('TEST-CABLE-1')
    expect(affectedRows[0]).toHaveTextContent('Usunięto miasto')
    expect(affectedRows[0]).not.toHaveTextContent('CITY_REMOVED')

    const isolatedRows = screen.getAllByTestId(
      'network-resilience-isolated-city-row',
    )
    expect(isolatedRows).toHaveLength(1)
    expect(isolatedRows[0]).toHaveTextContent('Testburg')
    expect(isolatedRows[0]).toHaveTextContent('DE')

    const bodyText = document.body.textContent ?? ''
    expect(bodyText).not.toContain('CITY_REMOVED')
    expect(bodyText).not.toContain('raw@example.test')
  })

  it('validates resilience target input, supports route/country selection and shows 404/gated Polish states', async () => {
    const user = userEvent.setup()
    const requests: URL[] = []
    let mode: 'ok' | '404' | 'gated' = 'ok'
    server.use(
      http.get('/api/infra/v1/network/graph/resilience', ({ request }) => {
        requests.push(new URL(request.url))
        if (mode === '404') {
          return HttpResponse.json(
            { error: { code: 'not_found', message: 'route not found' } },
            { status: 404 },
          )
        }
        if (mode === 'gated') {
          return HttpResponse.json(
            defaultResilienceResponse({
              gated: true,
              removed: { kind: 'COUNTRY', id_code: 'PL', name: 'Polska' },
              before: { routes: 0, landings: 0, connected_pairs: 0 },
              after: {
                routes: 0,
                landings: 0,
                affected_routes: 0,
                affected_landings: 0,
              },
              affected_routes: [],
              isolated_cities: [],
            }),
          )
        }
        return HttpResponse.json(defaultResilienceResponse())
      }),
    )
    renderWithProviders(<GraphPanel />, { route: '/network?tab=graph' })

    await screen.findByRole('combobox', { name: 'Rodzaj uszkodzenia' })
    await user.click(screen.getByRole('button', { name: 'Symuluj uszkodzenie' }))
    expect(
      await screen.findByText('Podaj dodatni identyfikator liczbowy.'),
    ).toBeInTheDocument()
    expect(requests).toHaveLength(0)

    await selectOption(user, 'Rodzaj uszkodzenia', 'Trasa')
    await user.type(screen.getByLabelText('ID trasy'), '0')
    await user.click(screen.getByRole('button', { name: 'Symuluj uszkodzenie' }))
    expect(requests).toHaveLength(0)

    fireEvent.change(screen.getByLabelText('ID trasy'), {
      target: { value: '31' },
    })
    mode = '404'
    await user.click(screen.getByRole('button', { name: 'Symuluj uszkodzenie' }))
    expect(requests).toHaveLength(1)
    expect(requests[0]!.searchParams.get('fail_route_id')).toBe('31')
    expect(
      await screen.findByText(/Nie znaleziono celu symulacji/),
    ).toBeInTheDocument()

    await selectOption(user, 'Rodzaj uszkodzenia', 'Kraj')
    const countryInput = screen.getByLabelText('Kod kraju (ISO2)')
    fireEvent.change(countryInput, { target: { value: 'pol' } })
    await user.click(screen.getByRole('button', { name: 'Symuluj uszkodzenie' }))
    expect(
      await screen.findByText('Podaj dwuliterowy kod kraju ISO2.'),
    ).toBeInTheDocument()
    fireEvent.change(countryInput, { target: { value: 'pl' } })
    mode = 'gated'
    await user.click(screen.getByRole('button', { name: 'Symuluj uszkodzenie' }))
    await waitFor(() => expect(requests).toHaveLength(2))
    expect(requests[1]!.searchParams.get('fail_country')).toBe('PL')
    expect(
      await screen.findByTestId('network-resilience-gated'),
    ).toBeInTheDocument()
    expect(
      screen.getByTestId('network-resilience-removed'),
    ).toHaveTextContent('Polska')
    expect(
      screen.getByTestId('network-resilience-removed'),
    ).toHaveTextContent('(Kod kraju: PL)')
    expect(
      screen.getByTestId('network-resilience-removed'),
    ).not.toHaveTextContent('(ID: PL)')
  })
})
