import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import { LandingsList } from './LandingsList'
import {
  LANDING_PRECISION_NOTE,
  NETWORK_ROUTES_ATTRIBUTION,
} from './network'
import { makeLanding, makePage } from './testFixtures'

const landingRequests: URL[] = []

function LocationProbe() {
  const location = useLocation()
  return <output data-testid="landings-location">{location.search}</output>
}

const EXTERNAL_LANDING = makeLanding({
  id: 42,
  name: 'Test External Landing',
  scope: 'EXTERNAL',
  city_id: null,
  city_name: null,
  country_code: null,
  external_country_code: 'US',
  external_country_name: 'United States',
  location_precision: 'APPROXIMATE',
  status: 'PLANNED',
  source_key: 'WIKIDATA',
})

function landingsHandler(
  byScope: Record<string, ReturnType<typeof makeLanding>[]> = {
    EUROPE: [makeLanding()],
    EXTERNAL: [EXTERNAL_LANDING],
    ALL: [makeLanding(), EXTERNAL_LANDING],
  },
  total?: number,
) {
  return http.get('/api/infra/v1/network/landings', ({ request }) => {
    const url = new URL(request.url)
    landingRequests.push(url)
    const scope = url.searchParams.get('scope') ?? 'EUROPE'
    const items = byScope[scope] ?? []
    const offset = Number(url.searchParams.get('offset') ?? 0)
    return HttpResponse.json(makePage(items, total ?? items.length, offset))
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
  landingRequests.length = 0
  server.use(landingsHandler())
})

afterEach(() => {
  vi.restoreAllMocks()
})

describe('LandingsList', () => {
  it('defaults to Europe, renders Polish columns and shows precision and attribution notes', async () => {
    renderWithProviders(
      <>
        <LandingsList />
        <LocationProbe />
      </>,
      { route: '/network?tab=landings' },
    )

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Punkty lądowania' }),
    ).toBeInTheDocument()
    const rows = await screen.findAllByTestId('network-landing-row')
    expect(rows).toHaveLength(1)
    expect(within(rows[0]!).getByText('Test Landing A')).toBeInTheDocument()
    expect(within(rows[0]!).getByText('PL')).toBeInTheDocument()
    expect(within(rows[0]!).getByText('Warszawa')).toBeInTheDocument()
    expect(within(rows[0]!).getByText('Dokładna publiczna')).toBeInTheDocument()
    expect(within(rows[0]!).getByText('Aktywny')).toBeInTheDocument()
    expect(within(rows[0]!).getByText('OSM')).toBeInTheDocument()
    expect(screen.getByText(LANDING_PRECISION_NOTE)).toBeInTheDocument()
    expect(
      screen.getByText(/punkty lądowania poza Europą/i),
    ).toBeInTheDocument()
    expect(screen.getByText(NETWORK_ROUTES_ATTRIBUTION)).toBeInTheDocument()
    expect(landingRequests[0]?.searchParams.get('scope')).toBe('EUROPE')
    expect(landingRequests[0]?.searchParams.get('limit')).toBe('50')
    expect(screen.queryByText('Test External Landing')).not.toBeInTheDocument()
  })

  it('lets the user switch scope to external and all, showing the external label', async () => {
    const user = userEvent.setup()
    renderWithProviders(
      <>
        <LandingsList />
        <LocationProbe />
      </>,
      { route: '/network?tab=landings' },
    )
    await screen.findAllByTestId('network-landing-row')

    await selectOption(
      user,
      'Filtr zakresu punktów lądowania',
      'Poza Europą',
    )
    await waitFor(() => {
      expect(landingRequests.at(-1)?.searchParams.get('scope')).toBe(
        'EXTERNAL',
      )
    })
    expect(await screen.findByText('Test External Landing')).toBeInTheDocument()
    expect(screen.getByText('United States')).toBeInTheDocument()
    expect(
      screen.getAllByText('Punkt zewnętrzny — poza Europą').length,
    ).toBeGreaterThan(0)
    expect(screen.getByText('Przybliżona')).toBeInTheDocument()

    await selectOption(
      user,
      'Filtr zakresu punktów lądowania',
      'Wszystkie',
    )
    await waitFor(() => {
      expect(landingRequests.at(-1)?.searchParams.get('scope')).toBe('ALL')
    })
    expect(await screen.findByText('Test Landing A')).toBeInTheDocument()
    expect(await screen.findByText('Test External Landing')).toBeInTheDocument()
  })

  it('maps the country filter to external_country for external and all scopes', async () => {
    const user = userEvent.setup()
    renderWithProviders(
      <>
        <LandingsList />
        <LocationProbe />
      </>,
      { route: '/network?tab=landings&country=US' },
    )
    await screen.findAllByTestId('network-landing-row')

    await waitFor(() => {
      const request = landingRequests.at(-1)
      expect(request?.searchParams.get('scope')).toBe('EUROPE')
      expect(request?.searchParams.get('country')).toBe('US')
      expect(request?.searchParams.get('external_country')).toBeNull()
    })

    await selectOption(
      user,
      'Filtr zakresu punktów lądowania',
      'Poza Europą',
    )
    await waitFor(() => {
      const request = landingRequests.at(-1)
      expect(request?.searchParams.get('scope')).toBe('EXTERNAL')
      expect(request?.searchParams.get('external_country')).toBe('US')
      expect(request?.searchParams.get('country')).toBeNull()
    })

    await selectOption(
      user,
      'Filtr zakresu punktów lądowania',
      'Wszystkie',
    )
    await waitFor(() => {
      const request = landingRequests.at(-1)
      expect(request?.searchParams.get('scope')).toBe('ALL')
      expect(request?.searchParams.get('external_country')).toBe('US')
      expect(request?.searchParams.get('country')).toBeNull()
    })
  })

  it('writes country, status and search filters to the URL and request and paginates', async () => {
    const user = userEvent.setup()
    server.use(landingsHandler({ EUROPE: [makeLanding()] }, 120))
    renderWithProviders(
      <>
        <LandingsList />
        <LocationProbe />
      </>,
      { route: '/network?tab=landings' },
    )
    await screen.findAllByTestId('network-landing-row')

    expect(screen.getByText('Strona 1 z 3')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Następna strona' }))
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('landings-location').textContent ?? '',
      )
      expect(params.get('page')).toBe('2')
      expect(landingRequests.at(-1)?.searchParams.get('offset')).toBe('50')
    })

    await user.type(screen.getByLabelText('Kraj (ISO2)'), 'pl')
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('landings-location').textContent ?? '',
      )
      expect(params.get('country')).toBe('PL')
      expect(params.get('page')).toBeNull()
      expect(landingRequests.at(-1)?.searchParams.get('country')).toBe('PL')
      expect(landingRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await selectOption(user, 'Filtr statusu punktu lądowania', 'Planowany')
    await waitFor(() => {
      expect(landingRequests.at(-1)?.searchParams.get('status')).toBe(
        'PLANNED',
      )
    })

    await user.type(
      screen.getByRole('searchbox', { name: 'Szukaj punktu lądowania' }),
      'Test',
    )
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('landings-location').textContent ?? '',
      )
      expect(params.get('q')).toBe('Test')
      expect(landingRequests.at(-1)?.searchParams.get('q')).toBe('Test')
    })
  })

  it('owns the landing scope in the URL and restores it from a deep link', async () => {
    const user = userEvent.setup()
    renderWithProviders(
      <>
        <LandingsList />
        <LocationProbe />
      </>,
      { route: '/network?tab=landings&scope=EXTERNAL' },
    )

    expect(
      await screen.findByText('Test External Landing'),
    ).toBeInTheDocument()
    expect(landingRequests.at(-1)?.searchParams.get('scope')).toBe('EXTERNAL')
    expect(
      screen.getByTestId('landings-location').textContent,
    ).toContain('scope=EXTERNAL')

    await selectOption(
      user,
      'Filtr zakresu punktów lądowania',
      'Wszystkie',
    )
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('landings-location').textContent ?? '',
      )
      expect(params.get('scope')).toBe('ALL')
      expect(landingRequests.at(-1)?.searchParams.get('scope')).toBe('ALL')
    })

    await user.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('landings-location').textContent ?? '',
      )
      expect(params.get('scope')).toBeNull()
      expect(landingRequests.at(-1)?.searchParams.get('scope')).toBe('EUROPE')
    })
  })

  it('shows empty, loading and safe error states', async () => {
    const user = userEvent.setup()
    server.use(
      http.get('/api/infra/v1/network/landings', () =>
        HttpResponse.json(makePage([], 0)),
      ),
    )
    const { unmount } = renderWithProviders(<LandingsList />, {
      route: '/network?tab=landings&country=PL',
    })
    expect(
      await screen.findByText('Brak punktów lądowania w wybranych filtrach'),
    ).toBeInTheDocument()
    unmount()

    let calls = 0
    server.use(
      http.get('/api/infra/v1/network/landings', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'secret landing error' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makePage([makeLanding()], 1))
      }),
    )
    renderWithProviders(<LandingsList />, { route: '/network?tab=landings' })
    const alert = await screen.findByRole('alert')
    expect(alert).not.toHaveTextContent('secret landing error')
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    expect(await screen.findByText('Test Landing A')).toBeInTheDocument()
  })
})
