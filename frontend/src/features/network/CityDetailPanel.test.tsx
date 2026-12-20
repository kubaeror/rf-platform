import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import { CityDetailPanel } from './CityDetailPanel'
import {
  DECLARED_IXP_CAPACITY_NOTE,
  NETWORK_ATTRIBUTION,
} from './network'
import {
  makeCityConnectivity,
  makeCityDetail,
  makeCitySummary,
} from './testFixtures'

function makeCitySummaryBoundary(
  overrides: Partial<ReturnType<typeof makeCityDetail>['boundaries'][number]> = {},
) {
  const base = makeCityDetail().boundaries[0]!
  return { ...base, ...overrides }
}

const RAW_DETAIL = {
  ...makeCityDetail(),
  raw: { contact_email: 'secret@example.test' },
  email: 'person@example.test',
  phone: '+48 555 123 456',
  notes: 'private notes',
  ipaddr4: '192.0.2.10',
  ipaddr6: '2001:db8::1',
}

function detailHandler(response: unknown = RAW_DETAIL) {
  return http.get('/api/infra/v1/network/cities/:id', () =>
    HttpResponse.json(response as Parameters<typeof HttpResponse.json>[0]),
  )
}

function connectivityHandler(
  response = makeCityConnectivity({ city_id: 1, routes: [] }),
) {
  return http.get('/api/infra/v1/network/cities/:id/connectivity', () =>
    HttpResponse.json(response),
  )
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  server.use(connectivityHandler())
})

afterEach(() => {
  vi.restoreAllMocks()
})

describe('CityDetailPanel', () => {
  it('renders city data, boundaries, lists, sources and attribution', async () => {
    const onClose = vi.fn()
    server.use(detailHandler())

    renderWithProviders(
      <CityDetailPanel cityId={1} onClose={onClose} />,
      { route: '/network?city=1' },
    )

    expect(await screen.findByRole('heading', { name: 'Warszawa' })).toBeInTheDocument()
    expect(screen.getAllByText('PL').length).toBeGreaterThan(0)
    expect(screen.getByText(/1\s860\s281/)).toBeInTheDocument()
    expect(screen.getByText('Granica administracyjna')).toBeInTheDocument()
    expect(screen.getByText('Test Data Center A')).toBeInTheDocument()
    expect(screen.getByText('TEST-IX-A')).toBeInTheDocument()
    expect(screen.getByText('AS64500 Test Network')).toBeInTheDocument()
    expect(screen.getByText('140 Gb/s')).toBeInTheDocument()
    expect(screen.getByText(DECLARED_IXP_CAPACITY_NOTE)).toBeInTheDocument()
    expect(screen.getByText(NETWORK_ATTRIBUTION)).toBeInTheDocument()
    expect(screen.getByText('GeoNames')).toBeInTheDocument()
    expect(screen.getByText('OpenStreetMap')).toBeInTheDocument()
    expect(screen.getByText('PeeringDB')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Pokaż na mapie' })).toHaveAttribute(
      'href',
      '/map?lat=52.2297&lon=21.0122&z=10&layers=network-cities,network-facilities',
    )
    expect(screen.queryByText('secret@example.test')).not.toBeInTheDocument()
    expect(screen.queryByText('person@example.test')).not.toBeInTheDocument()
    expect(screen.queryByText('+48 555 123 456')).not.toBeInTheDocument()
    expect(screen.queryByText('private notes')).not.toBeInTheDocument()
    expect(screen.queryByText('192.0.2.10')).not.toBeInTheDocument()
    expect(screen.queryByText('2001:db8::1')).not.toBeInTheDocument()
    expect(screen.queryByText('contact_email')).not.toBeInTheDocument()
  })

  it('calls onClose from the sheet close control and supports adding to compare', async () => {
    const user = userEvent.setup()
    const onClose = vi.fn()
    const onAddCompare = vi.fn()
    server.use(detailHandler())

    renderWithProviders(
      <CityDetailPanel
        cityId={1}
        onClose={onClose}
        onAddCompare={onAddCompare}
      />,
      { route: '/network?city=1' },
    )

    const addButton = await screen.findByRole('button', {
      name: 'Dodaj do porównania',
    })
    await user.click(addButton)
    expect(onAddCompare).toHaveBeenCalledWith(1)

    await user.click(screen.getByRole('button', { name: 'Zamknij' }))
    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('disables adding to compare when three cities are already selected', async () => {
    server.use(detailHandler())

    renderWithProviders(
      <CityDetailPanel
        cityId={1}
        onClose={vi.fn()}
        onAddCompare={vi.fn()}
        compareDisabled
      />,
      { route: '/network?city=1' },
    )

    expect(
      await screen.findByRole('button', { name: 'Dodaj do porównania' }),
    ).toBeDisabled()
  })

  it('shows a Polish not-found message for a 404 without leaking the API error', async () => {
    server.use(
      http.get('/api/infra/v1/network/cities/:id', () =>
        HttpResponse.json(
          { error: { code: 'not_found', message: 'city row missing' } },
          { status: 404 },
        ),
      ),
    )

    renderWithProviders(
      <CityDetailPanel cityId={999} onClose={vi.fn()} />,
      { route: '/network?city=999' },
    )

    expect(
      await screen.findByText('Nie znaleziono miasta.'),
    ).toBeInTheDocument()
    expect(screen.queryByText('city row missing')).not.toBeInTheDocument()
  })

  it('shows loading and retries after an error', async () => {
    const user = userEvent.setup()
    let calls = 0
    const pending = new Promise<void>((resolve) => {
      setTimeout(resolve, 0)
    })
    server.use(
      http.get('/api/infra/v1/network/cities/:id', async () => {
        calls += 1
        if (calls === 1) {
          await pending
          return HttpResponse.json(
            { error: { code: 'internal', message: 'boom' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeCityDetail({ city: makeCitySummary() }))
      }),
    )

    renderWithProviders(
      <CityDetailPanel cityId={1} onClose={vi.fn()} />,
      { route: '/network?city=1' },
    )

    expect(screen.getByRole('status', { name: 'Ładowanie…' })).toBeInTheDocument()
    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('Wystąpił błąd serwera')
    expect(alert).not.toHaveTextContent('boom')

    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    await waitFor(() =>
      expect(screen.getByRole('heading', { name: 'Warszawa' })).toBeInTheDocument(),
    )
  })

  it('shows direct connections with Polish labels, approximate marker and route link', async () => {
    server.use(
      detailHandler(),
      connectivityHandler(
        makeCityConnectivity({
          city_id: 1,
          routes: [
            {
              segment_id: 501,
              route_id: 31,
              route_name: 'TEST-CABLE-1',
              route_type: 'SUBMARINE_CABLE',
              status: 'ACTIVE',
              cross_border: true,
              is_approximate: true,
              geometry_kind: 'STRAIGHT_APPROX',
              confidence: 'MEDIUM',
              other_city_id: 2,
              other_city_name: 'Kraków',
              other_country_code: 'PL',
              other_landing_id: null,
              other_landing_name: null,
            },
            {
              segment_id: 502,
              route_id: 32,
              route_name: 'TEST-CABLE-2',
              route_type: 'TERRESTRIAL_FIBER',
              status: 'UNDER_CONSTRUCTION',
              cross_border: false,
              is_approximate: false,
              geometry_kind: 'SOURCE_GEOMETRY',
              confidence: 'HIGH',
              other_city_id: null,
              other_city_name: null,
              other_country_code: 'DE',
              other_landing_id: 41,
              other_landing_name: 'Test Landing A',
            },
          ],
        }),
      ),
    )

    renderWithProviders(<CityDetailPanel cityId={1} onClose={vi.fn()} />, {
      route: '/network?city=1',
    })

    expect(
      await screen.findByRole('heading', { name: 'Połączenia' }),
    ).toBeInTheDocument()
    expect(await screen.findByText('TEST-CABLE-1')).toBeInTheDocument()
    expect(screen.getByText('Kabel podmorski')).toBeInTheDocument()
    expect(screen.getByText('Aktywny')).toBeInTheDocument()
    expect(screen.getByText('Przybliżona')).toBeInTheDocument()
    expect(screen.getByText('Kraków')).toBeInTheDocument()
    expect(screen.getByText('TEST-CABLE-2')).toBeInTheDocument()
    expect(screen.getByText('W budowie')).toBeInTheDocument()
    expect(screen.getByText('Test Landing A')).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'TEST-CABLE-1' }),
    ).toHaveAttribute('href', '/network?tab=routes&route=31')
    const otherCityLink = screen.getByRole('link', { name: 'Kraków' })
    expect(otherCityLink).toHaveAttribute('href', '/network?city=2')
    expect(otherCityLink.className).toContain('pointer-coarse:min-h-11')
    expect(otherCityLink.className).toContain('pointer-coarse:min-w-11')
    expect(otherCityLink.className).toContain('pointer-coarse:items-center')
    expect(screen.queryByText('SUBMARINE_CABLE')).not.toBeInTheDocument()
    expect(screen.queryByText('UNDER_CONSTRUCTION')).not.toBeInTheDocument()
  })

  it('shows the empty connections message and a safe connectivity error state', async () => {
    server.use(detailHandler(), connectivityHandler())
    const { unmount } = renderWithProviders(
      <CityDetailPanel cityId={1} onClose={vi.fn()} />,
      { route: '/network?city=1' },
    )
    expect(
      await screen.findByText(
        'Brak bezpośrednich połączeń w wybranych źródłach',
      ),
    ).toBeInTheDocument()
    unmount()

    server.use(
      detailHandler(),
      http.get('/api/infra/v1/network/cities/:id/connectivity', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'secret connectivity' } },
          { status: 500 },
        ),
      ),
    )
    renderWithProviders(<CityDetailPanel cityId={1} onClose={vi.fn()} />, {
      route: '/network?city=1',
    })
    expect(await screen.findByText('Warszawa')).toBeInTheDocument()
    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('Nie udało się pobrać połączeń miasta.')
    expect(alert).not.toHaveTextContent('secret connectivity')
  })

  it('maps unknown city and boundary source keys to a safe Polish fallback', async () => {
    const base = makeCityDetail()
    server.use(
      detailHandler(
        makeCityDetail({
          boundaries: [
            makeCitySummaryBoundary({
              source_key: 'MYSTERY_BOUNDARY_SOURCE',
            }),
          ],
          sources: ['MYSTERY_CITY_SOURCE'],
        }),
      ),
    )

    renderWithProviders(
      <CityDetailPanel cityId={1} onClose={vi.fn()} />,
      { route: '/network?city=1' },
    )

    expect(await screen.findByRole('heading', { name: 'Warszawa' })).toBeInTheDocument()
    expect(screen.getAllByText('Nieznane źródło').length).toBeGreaterThanOrEqual(2)
    expect(screen.queryByText('MYSTERY_CITY_SOURCE')).not.toBeInTheDocument()
    expect(screen.queryByText('MYSTERY_BOUNDARY_SOURCE')).not.toBeInTheDocument()
    expect(base.sources.length).toBeGreaterThan(0)
  })

  it('renders mobile-friendly content without raw null strings', async () => {
    server.use(
      detailHandler(
        makeCityDetail({
          city: makeCitySummary({ population: null, population_year: null }),
          boundaries: [],
          facilities: [],
          ixps: [],
          operators: [],
          sources: [],
        }),
      ),
    )

    renderWithProviders(
      <CityDetailPanel cityId={1} onClose={vi.fn()} />,
      { route: '/network?city=1' },
    )

    expect(await screen.findByRole('heading', { name: 'Warszawa' })).toBeInTheDocument()
    expect(screen.getByText('Brak granic w danych.')).toBeInTheDocument()
    expect(screen.getByText('Brak obiektów w danych.')).toBeInTheDocument()
    expect(screen.getByText('Brak IXP w danych.')).toBeInTheDocument()
    expect(screen.getByText('Brak operatorów w danych.')).toBeInTheDocument()
    expect(screen.queryByText(/null/)).not.toBeInTheDocument()
  })
})
