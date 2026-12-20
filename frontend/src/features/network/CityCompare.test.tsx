import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import { useLocation } from 'react-router-dom'

import { CityCompare } from './CityCompare'
import {
  DECLARED_IXP_CAPACITY_NOTE,
  NETWORK_ATTRIBUTION,
} from './network'
import {
  makeCityConnectivity,
  makeCityDetail,
  makeCitySummary,
} from './testFixtures'

function LocationProbe() {
  const location = useLocation()
  return <output data-testid="compare-location">{location.search}</output>
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  server.use(
    http.get('/api/infra/v1/network/cities/:id/connectivity', ({ params }) => {
      const id = Number(params.id)
      const routes =
        id === 1
          ? [
              ...makeCityConnectivity().routes,
              {
                ...makeCityConnectivity().routes[0]!,
                segment_id: 502,
                route_id: 32,
                route_name: 'TEST-FIBER-2',
              },
            ]
          : []
      return HttpResponse.json(makeCityConnectivity({ city_id: id, routes }))
    }),
  )
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

function detailHandler() {
  return http.get('/api/infra/v1/network/cities/:id', ({ params }) => {
    const id = Number(params.id)
    return HttpResponse.json(
      makeCityDetail({
        city: makeCitySummary({
          id,
          name: id === 1 ? 'Warszawa' : 'Kraków',
          city_key: id === 1 ? 'pl:warszawa-1' : 'pl:krakow-2',
          country_code: id === 1 ? 'PL' : 'DE',
          facility_count: id === 1 ? 12 : 7,
          ixp_count: id === 1 ? 3 : 1,
          operator_count: id === 1 ? 21 : 9,
          declared_ixp_speed_mbps: id === 1 ? 140_000 : 40_000,
          declared_ixp_port_count: id === 1 ? 2 : 1,
          boundary_count: id === 1 ? 2 : 1,
          sources: id === 1 ? ['GEONAMES', 'OSM'] : ['GHSL_UCDB'],
        }),
      }),
    )
  })
}

function installMobileMatchMedia() {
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
}

describe('CityCompare', () => {
  it('shows a comparison table for two cities and clears compare in the URL', async () => {
    const user = userEvent.setup()
    server.use(detailHandler())

    renderWithProviders(
      <>
        <CityCompare />
        <LocationProbe />
      </>,
      { route: '/network?compare=1,2&tab=cities&country=PL' },
    )

    expect(
      await screen.findByRole('heading', { name: 'Porównanie miast' }),
    ).toBeInTheDocument()
    expect(await screen.findByText('Warszawa')).toBeInTheDocument()
    expect(await screen.findByText('Kraków')).toBeInTheDocument()
    expect(screen.getByText('12')).toBeInTheDocument()
    expect(screen.getByText('140 Gb/s')).toBeInTheDocument()
    expect(screen.getByText(DECLARED_IXP_CAPACITY_NOTE)).toBeInTheDocument()
    expect(screen.getByText(NETWORK_ATTRIBUTION)).toBeInTheDocument()
    expect(screen.getByRole('table', { name: 'Porównanie miast' })).toBeInTheDocument()

    await user.click(
      screen.getByRole('link', { name: 'Wyczyść porównanie' }),
    )
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('compare-location').textContent ?? '',
      )
      expect(params.get('compare')).toBeNull()
      expect(params.get('country')).toBe('PL')
    })
  })

  it('renders an error in one column without hiding the other city', async () => {
    server.use(
      http.get('/api/infra/v1/network/cities/1', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'secret failure' } },
          { status: 500 },
        ),
      ),
      http.get('/api/infra/v1/network/cities/2', () =>
        HttpResponse.json(makeCityDetail({
          city: makeCitySummary({ id: 2, name: 'Kraków' }),
        })),
      ),
    )

    renderWithProviders(<CityCompare ids={[1, 2]} onClear={vi.fn()} />, {
      route: '/network?compare=1,2',
    })

    const table = await screen.findByRole('table', { name: 'Porównanie miast' })
    expect(await within(table).findByText('Kraków')).toBeInTheDocument()
    expect(
      within(table).getAllByText('Nie udało się pobrać danych miasta.')
        .length,
    ).toBeGreaterThan(0)
    expect(screen.queryByText('secret failure')).not.toBeInTheDocument()
  })

  it('renders stacked cards on mobile with no table', async () => {
    installMobileMatchMedia()
    server.use(detailHandler())

    renderWithProviders(<CityCompare ids={[1, 2]} onClear={vi.fn()} />, {
      route: '/network?compare=1,2',
    })

    expect(await screen.findByTestId('city-compare-cards')).toBeInTheDocument()
    expect(screen.queryByRole('table', { name: 'Porównanie miast' })).not.toBeInTheDocument()
    expect(await screen.findByText('Warszawa')).toBeInTheDocument()
    expect(await screen.findByText('Kraków')).toBeInTheDocument()
  })

  it('shows the connections count row for each compared city', async () => {
    server.use(detailHandler())
    renderWithProviders(<CityCompare ids={[1, 2]} onClear={vi.fn()} />, {
      route: '/network?compare=1,2',
    })
    const table = await screen.findByRole('table', { name: 'Porównanie miast' })
    expect(within(table).getByText('Połączenia')).toBeInTheDocument()
    expect(
      await screen.findByTestId('city-compare-connections-1'),
    ).toHaveTextContent('2')
    expect(screen.getByTestId('city-compare-connections-2')).toHaveTextContent(
      '0',
    )
  })

  it('shows connectivity loading/error in one column without hiding the other city', async () => {
    let release: (() => void) | undefined
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    server.use(
      detailHandler(),
      http.get('/api/infra/v1/network/cities/:id/connectivity', async ({ params }) => {
        const id = Number(params.id)
        if (id === 1) {
          await pending
          return HttpResponse.json(
            { error: { code: 'internal', message: 'secret connectivity' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(
          makeCityConnectivity({ city_id: id, routes: [] }),
        )
      }),
    )
    renderWithProviders(<CityCompare ids={[1, 2]} onClear={vi.fn()} />, {
      route: '/network?compare=1,2',
    })
    const table = await screen.findByRole('table', { name: 'Porównanie miast' })
    expect(
      await within(table).findByText('Kraków'),
    ).toBeInTheDocument()
    await waitFor(() => {
      const cell = screen.getByTestId('city-compare-connections-1')
      expect(cell.querySelector('[data-slot="loading-state"]')).not.toBeNull()
    })
    release?.()
    await waitFor(() => {
      expect(
        screen.getByTestId('city-compare-connections-1'),
      ).toHaveTextContent('Nie udało się pobrać połączeń miasta.')
    })
    expect(
      screen.getByTestId('city-compare-connections-1'),
    ).not.toHaveTextContent('secret connectivity')
    expect(screen.getByTestId('city-compare-connections-2')).toHaveTextContent(
      '0',
    )
  })

  it('renders nothing with fewer than two cities', () => {
    const { container } = renderWithProviders(
      <CityCompare ids={[1]} onClear={vi.fn()} />,
      { route: '/network?compare=1' },
    )

    expect(container).toBeEmptyDOMElement()
  })
})
