import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import { RoutesList } from './RoutesList'
import {
  NETWORK_ROUTES_ATTRIBUTION,
  NETWORK_ROUTING_NONCOMMERCIAL_NOTE,
} from './network'
import { makePage, makeRoute } from './testFixtures'

const routeRequests: URL[] = []

function LocationProbe() {
  const location = useLocation()
  return <output data-testid="routes-location">{location.search}</output>
}

function routesHandler(
  items = [
    makeRoute(),
    makeRoute({
      id: 32,
      name: 'Test Cable 1',
      route_type: 'SUBMARINE_CABLE',
      status: 'PLANNED',
      cross_border: false,
      owners: ['Test Cable Owner'],
      length_km: null,
      capacity_gbps: null,
      fiber_pairs: null,
      rfs_year: null,
      has_approximate_segments: true,
      segment_count: 1,
      landing_count: 2,
    }),
  ],
  total = items.length,
) {
  return http.get('/api/infra/v1/network/routes', ({ request }) => {
    const url = new URL(request.url)
    routeRequests.push(url)
    return HttpResponse.json(
      makePage(items, total, Number(url.searchParams.get('offset') ?? 0)),
    )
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
  routeRequests.length = 0
  server.use(routesHandler())
})

afterEach(() => {
  vi.restoreAllMocks()
})

describe('RoutesList', () => {
  it('renders routes with Polish labels, metrics, approximate badge and map links', async () => {
    renderWithProviders(
      <>
        <RoutesList />
        <LocationProbe />
      </>,
      { route: '/network?tab=routes' },
    )

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Trasy' }),
    ).toBeInTheDocument()
    const rows = await screen.findAllByTestId('network-route-row')
    expect(rows).toHaveLength(2)
    expect(screen.getByText(NETWORK_ROUTING_NONCOMMERCIAL_NOTE)).toBeInTheDocument()
    expect(screen.getByText(NETWORK_ROUTES_ATTRIBUTION)).toBeInTheDocument()

    expect(within(rows[0]!).getByText('Test Fiber A–B')).toBeInTheDocument()
    expect(within(rows[0]!).getByText('Światłowód lądowy')).toBeInTheDocument()
    expect(within(rows[0]!).getByText('Aktywny')).toBeInTheDocument()
    expect(
      within(rows[0]!).getByText('Test Operator A, Test Operator B'),
    ).toBeInTheDocument()
    expect(within(rows[0]!).getByText('123,4 km')).toBeInTheDocument()
    expect(within(rows[0]!).getByText('2022')).toBeInTheDocument()
    expect(within(rows[0]!).queryByText('Przybliżona')).not.toBeInTheDocument()
    expect(
      within(rows[0]!).getByRole('link', { name: 'Pokaż na mapie' }),
    ).toHaveAttribute('href', '/map?layers=fiber-routes,submarine-landings')

    expect(within(rows[1]!).getByText('Test Cable 1')).toBeInTheDocument()
    expect(within(rows[1]!).getByText('Kabel podmorski')).toBeInTheDocument()
    expect(within(rows[1]!).getByText('Planowany')).toBeInTheDocument()
    expect(within(rows[1]!).getByText('Przybliżona')).toBeInTheDocument()
    expect(within(rows[1]!).getAllByText('Brak danych').length).toBeGreaterThanOrEqual(2)
    expect(
      within(rows[1]!).getByRole('link', { name: 'Pokaż na mapie' }),
    ).toHaveAttribute(
      'href',
      '/map?layers=submarine-cables,submarine-landings',
    )

    expect(screen.queryByText('TERRESTRIAL_FIBER')).not.toBeInTheDocument()
    expect(screen.queryByText('SUBMARINE_CABLE')).not.toBeInTheDocument()
    expect(screen.queryByText('UNDER_CONSTRUCTION')).not.toBeInTheDocument()
    expect(routeRequests[0]?.searchParams.get('limit')).toBe('50')
    expect(routeRequests[0]?.searchParams.get('offset')).toBe('0')
  })

  it('writes every filter to the URL and API request', async () => {
    const user = userEvent.setup()
    renderWithProviders(
      <>
        <RoutesList />
        <LocationProbe />
      </>,
      { route: '/network?tab=routes' },
    )
    await screen.findAllByTestId('network-route-row')

    await selectOption(user, 'Filtr typu trasy', 'Kabel podmorski')
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('routes-location').textContent ?? '',
      )
      expect(params.get('route_type')).toBe('SUBMARINE_CABLE')
      expect(routeRequests.at(-1)?.searchParams.get('route_type')).toBe(
        'SUBMARINE_CABLE',
      )
    })

    await selectOption(user, 'Filtr statusu trasy', 'W budowie')
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('routes-location').textContent ?? '',
      )
      expect(params.get('route_status')).toBe('UNDER_CONSTRUCTION')
      expect(routeRequests.at(-1)?.searchParams.get('status')).toBe(
        'UNDER_CONSTRUCTION',
      )
    })

    await selectOption(
      user,
      'Filtr połączeń transgranicznych',
      'Tak',
    )
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('routes-location').textContent ?? '',
      )
      expect(params.get('cross_border')).toBe('true')
      expect(routeRequests.at(-1)?.searchParams.get('cross_border')).toBe(
        'true',
      )
    })

    await user.type(screen.getByLabelText('Kraj (ISO2)'), 'de')
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('routes-location').textContent ?? '',
      )
      expect(params.get('country')).toBe('DE')
      expect(routeRequests.at(-1)?.searchParams.get('country')).toBe('DE')
    })

    await user.type(screen.getByLabelText('Właściciel'), 'Orange')
    await waitFor(() => {
      expect(routeRequests.at(-1)?.searchParams.get('owner')).toBe('Orange')
    })

    await user.type(screen.getByLabelText('Rok'), '2024')
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('routes-location').textContent ?? '',
      )
      expect(params.get('year')).toBe('2024')
      expect(routeRequests.at(-1)?.searchParams.get('year')).toBe('2024')
    })

    await user.type(screen.getByRole('searchbox', { name: 'Szukaj tras' }), 'Test')
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('routes-location').textContent ?? '',
      )
      expect(params.get('q')).toBe('Test')
      expect(routeRequests.at(-1)?.searchParams.get('q')).toBe('Test')
      expect(params.get('page')).toBeNull()
    })
  })

  it('paginates routes and opens route details while preserving filters', async () => {
    const user = userEvent.setup()
    server.use(routesHandler([makeRoute()], 120))
    renderWithProviders(
      <>
        <RoutesList />
        <LocationProbe />
      </>,
      { route: '/network?tab=routes&country=PL' },
    )
    const rows = await screen.findAllByTestId('network-route-row')

    expect(screen.getByText('Strona 1 z 3')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Następna strona' }))
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('routes-location').textContent ?? '',
      )
      expect(params.get('page')).toBe('2')
      expect(routeRequests.at(-1)?.searchParams.get('offset')).toBe('50')
    })

    await user.click(within(rows[0]!).getByRole('button', { name: 'Szczegóły' }))
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('routes-location').textContent ?? '',
      )
      expect(params.get('route')).toBe('31')
      expect(params.get('tab')).toBe('routes')
      expect(params.get('country')).toBe('PL')
    })
  })

  it('shows the filtered empty state and a safe error/retry state', async () => {
    const user = userEvent.setup()
    server.use(routesHandler([], 0))
    const { unmount } = renderWithProviders(<RoutesList />, {
      route: '/network?tab=routes&country=PL',
    })
    expect(
      await screen.findByText('Brak tras w wybranych filtrach'),
    ).toBeInTheDocument()
    unmount()

    let calls = 0
    server.use(
      http.get('/api/infra/v1/network/routes', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw secret failure' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makePage([makeRoute()], 1))
      }),
    )
    renderWithProviders(<RoutesList />, { route: '/network?tab=routes' })
    const alert = await screen.findByRole('alert')
    expect(alert).not.toHaveTextContent('raw secret failure')
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    expect(await screen.findByText('Test Fiber A–B')).toBeInTheDocument()
  })
})
