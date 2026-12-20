import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import { RouteDetailPanel } from './RouteDetailPanel'
import {
  APPROXIMATE_ROUTE_WARNING,
  LANDING_PRECISION_NOTE,
  ROUTE_CAPACITY_NOTE,
} from './network'
import {
  makeLanding,
  makeRoute,
  makeRouteDetail,
  makeRouteSegment,
} from './testFixtures'

function LocationProbe() {
  const location = useLocation()
  return <output data-testid="route-location">{location.search}</output>
}

function detailHandler(
  response: unknown = makeRouteDetail({
    route: makeRoute({
      id: 4,
      name: 'Test Cable 4',
      route_type: 'SUBMARINE_CABLE',
      capacity_gbps: 1.2,
      fiber_pairs: 48,
      rfs_year: 2022,
      length_km: 123.4,
      has_approximate_segments: true,
    }),
    segments: [
      makeRouteSegment({
        id: 601,
        from_city_id: 1,
        from_city_name: 'Warszawa',
        from_country_code: 'PL',
        to_city_id: null,
        to_city_name: null,
        to_landing_id: 41,
        to_landing_name: 'Test Landing A',
        to_country_code: 'DE',
        geometry_kind: 'STRAIGHT_APPROX',
        is_approximate: true,
        confidence: 'MEDIUM',
      }),
      makeRouteSegment({
        id: 602,
        from_city_id: 2,
        from_city_name: 'Kraków',
        to_city_id: 3,
        to_city_name: 'Gdańsk',
        geometry_kind: 'SOURCE_GEOMETRY',
        is_approximate: false,
        confidence: 'HIGH',
      }),
    ],
    landings: [
      makeLanding(),
      makeLanding({
        id: 42,
        name: 'Test External Landing',
        scope: 'EXTERNAL',
        city_id: null,
        city_name: null,
        country_code: null,
        external_country_code: 'US',
        external_country_name: 'United States',
        location_precision: 'APPROXIMATE',
      }),
    ],
  }),
) {
  return http.get('/api/infra/v1/network/routes/:id', () =>
    HttpResponse.json(response as Parameters<typeof HttpResponse.json>[0]),
  )
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

afterEach(() => {
  vi.restoreAllMocks()
})

describe('RouteDetailPanel', () => {
  it('renders route data, segments, landings, attribution and the approximate warning', async () => {
    const rawResponse = {
      ...makeRouteDetail({
        route: makeRoute({
          id: 4,
          name: 'Test Cable 4',
          route_type: 'SUBMARINE_CABLE',
          capacity_gbps: 1.2,
          fiber_pairs: 48,
          rfs_year: 2022,
          length_km: 123.4,
          has_approximate_segments: true,
        }),
        segments: [
          makeRouteSegment({
            id: 601,
            from_city_id: 1,
            from_city_name: 'Warszawa',
            from_country_code: 'PL',
            to_city_id: null,
            to_city_name: null,
            to_landing_id: 41,
            to_landing_name: 'Test Landing A',
            to_country_code: 'DE',
            geometry_kind: 'STRAIGHT_APPROX',
            is_approximate: true,
            confidence: 'MEDIUM',
          }),
          makeRouteSegment({
            id: 602,
            from_city_id: 2,
            from_city_name: 'Kraków',
            to_city_id: 3,
            to_city_name: 'Gdańsk',
            geometry_kind: 'SOURCE_GEOMETRY',
            is_approximate: false,
            confidence: 'HIGH',
          }),
        ],
        landings: [
          makeLanding(),
          makeLanding({
            id: 42,
            name: 'Test External Landing',
            scope: 'EXTERNAL',
            city_id: null,
            city_name: null,
            country_code: null,
            external_country_code: 'US',
            external_country_name: 'United States',
            location_precision: 'APPROXIMATE',
          }),
        ],
      }),
      raw: { contact_email: 'secret@example.test' },
      email: 'person@example.test',
      ipaddr4: '198.51.100.7',
    }
    server.use(detailHandler(rawResponse))

    renderWithProviders(
      <>
        <RouteDetailPanel />
        <LocationProbe />
      </>,
      { route: '/network?tab=routes&route=4' },
    )

    expect(
      await screen.findByRole('heading', { name: 'Test Cable 4' }),
    ).toBeInTheDocument()
    expect(screen.getByText('Kabel podmorski')).toBeInTheDocument()
    expect(screen.getByText('Aktywny')).toBeInTheDocument()
    expect(screen.getByText('Test Operator A')).toBeInTheDocument()
    expect(screen.getByText('Test Operator B')).toBeInTheDocument()
    expect(screen.getByText('Długość (dane źródłowe)')).toBeInTheDocument()
    expect(screen.getByText('123,4 km')).toBeInTheDocument()
    expect(
      screen.getByText('Deklarowana przepustowość (dane źródłowe)'),
    ).toBeInTheDocument()
    expect(screen.getByText('1,2 Gb/s')).toBeInTheDocument()
    expect(screen.getByText('48')).toBeInTheDocument()
    expect(screen.getByText('2022')).toBeInTheDocument()
    const capacityNote = screen.getByText(ROUTE_CAPACITY_NOTE)
    expect(capacityNote).toBeInTheDocument()
    expect(capacityNote).toHaveAttribute('role', 'note')
    const warning = screen.getByText(APPROXIMATE_ROUTE_WARNING)
    expect(warning.closest('[role="note"]')).not.toBeNull()

    expect(screen.getAllByText('Geometria źródłowa').length).toBeGreaterThan(0)
    expect(
      screen.getAllByText('Przybliżenie proste (miasto–miasto)').length,
    ).toBeGreaterThan(0)
    expect(screen.getAllByText('Średnia').length).toBeGreaterThan(0)
    expect(screen.getAllByText('Wysoka').length).toBeGreaterThan(0)
    expect(screen.getAllByText('Przybliżona').length).toBeGreaterThan(0)
    expect(screen.getAllByText('Dokładna publiczna').length).toBeGreaterThan(0)
    expect(
      screen.getAllByText('Punkt zewnętrzny — poza Europą').length,
    ).toBeGreaterThan(0)
    expect(screen.getByText('United States')).toBeInTheDocument()
    expect(screen.getByText(LANDING_PRECISION_NOTE)).toBeInTheDocument()

    const cityLink = screen.getAllByRole('link', { name: 'Warszawa' })[0]
    expect(cityLink).toHaveAttribute('href', '/network?city=1')
    expect(cityLink?.className).toContain('pointer-coarse:min-h-11')
    expect(cityLink?.className).toContain('pointer-coarse:min-w-11')
    expect(cityLink?.className).toContain('pointer-coarse:items-center')
    const terms = screen.getByRole('link', {
      name: 'Warunki użycia źródła',
    })
    expect(terms).toHaveAttribute(
      'href',
      'https://www.openstreetmap.org/copyright',
    )
    expect(terms).toHaveAttribute('rel', 'noopener noreferrer')
    expect(screen.getByText('ODbL')).toBeInTheDocument()
    expect(screen.getByText('© OpenStreetMap contributors')).toBeInTheDocument()

    expect(screen.queryByText('secret@example.test')).not.toBeInTheDocument()
    expect(screen.queryByText('person@example.test')).not.toBeInTheDocument()
    expect(screen.queryByText('198.51.100.7')).not.toBeInTheDocument()
    expect(screen.queryByText('SUBMARINE_CABLE')).not.toBeInTheDocument()
    expect(screen.queryByText('STRAIGHT_APPROX')).not.toBeInTheDocument()
  })

  it('shows Brak danych for missing route values and omits the approximate warning', async () => {
    server.use(
      detailHandler(
        makeRouteDetail({
          route: makeRoute({
            id: 4,
            name: 'Test Missing Route',
            length_km: null,
            capacity_gbps: null,
            fiber_pairs: null,
            rfs_year: null,
            has_approximate_segments: false,
          }),
          segments: [],
          landings: [],
        }),
      ),
    )

    renderWithProviders(<RouteDetailPanel routeId={4} />, {
      route: '/network?tab=routes&route=4',
    })

    expect(
      await screen.findByRole('heading', { name: 'Test Missing Route' }),
    ).toBeInTheDocument()
    expect(screen.getAllByText('Brak danych').length).toBeGreaterThanOrEqual(4)
    expect(screen.getByText(ROUTE_CAPACITY_NOTE)).toBeInTheDocument()
    expect(
      screen.queryByText(APPROXIMATE_ROUTE_WARNING),
    ).not.toBeInTheDocument()
    expect(screen.getByText('Brak segmentów w danych.')).toBeInTheDocument()
    expect(
      screen.getByText('Brak punktów lądowania w danych.'),
    ).toBeInTheDocument()
  })

  it('does not render unsafe terms links', async () => {
    server.use(
      detailHandler(
        makeRouteDetail({
          attribution: {
            source_key: 'OSM',
            license: null,
            attribution: null,
            terms_url: 'javascript:alert(1)',
          },
        }),
      ),
    )

    renderWithProviders(<RouteDetailPanel />, {
      route: '/network?tab=routes&route=4',
    })

    expect(
      await screen.findByRole('heading', { name: 'Test Fiber A–B' }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('link', { name: 'Warunki użycia źródła' }),
    ).not.toBeInTheDocument()
    expect(screen.getAllByText('Brak danych').length).toBeGreaterThan(0)
  })

  it('clears only the route parameter when closed', async () => {
    const user = userEvent.setup()
    const onClose = vi.fn()
    server.use(detailHandler())
    renderWithProviders(
      <>
        <RouteDetailPanel onClose={onClose} />
        <LocationProbe />
      </>,
      { route: '/network?tab=routes&country=PL&route=4' },
    )
    await screen.findByRole('heading', { name: 'Test Cable 4' })

    await user.click(screen.getByRole('button', { name: 'Zamknij panel' }))
    expect(onClose).toHaveBeenCalledTimes(1)
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('route-location').textContent ?? '',
      )
      expect(params.get('route')).toBeNull()
      expect(params.get('tab')).toBe('routes')
      expect(params.get('country')).toBe('PL')
    })
  })

  it('shows Polish 404 and error/retry states without leaking the API error', async () => {
    const user = userEvent.setup()
    server.use(
      http.get('/api/infra/v1/network/routes/:id', () =>
        HttpResponse.json(
          { error: { code: 'not_found', message: 'route row missing' } },
          { status: 404 },
        ),
      ),
    )
    const { unmount } = renderWithProviders(
      <RouteDetailPanel routeId={999} />,
      { route: '/network?tab=routes&route=999' },
    )
    expect(
      await screen.findByText('Nie znaleziono trasy.'),
    ).toBeInTheDocument()
    expect(screen.queryByText('route row missing')).not.toBeInTheDocument()
    unmount()

    let calls = 0
    server.use(
      http.get('/api/infra/v1/network/routes/:id', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'boom route' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeRouteDetail())
      }),
    )
    renderWithProviders(<RouteDetailPanel routeId={4} />, {
      route: '/network?tab=routes&route=4',
    })
    const alert = await screen.findByRole('alert')
    expect(alert).not.toHaveTextContent('boom route')
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    expect(
      await screen.findByRole('heading', { name: 'Test Fiber A–B' }),
    ).toBeInTheDocument()
  })
})
