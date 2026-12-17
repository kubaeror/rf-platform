import { useState } from 'react'
import { QueryClient } from '@tanstack/react-query'
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import {
  createMemoryRouter,
  Outlet,
  RouterProvider,
  useLocation,
  type RouteObject,
} from 'react-router-dom'
import { beforeAll, beforeEach, describe, expect, it } from 'vitest'

import { AppProviders } from '@/app/AppProviders'
import { RootErrorBoundary } from '@/app/RootErrorBoundary'
import { AppShell } from '@/components/layout/app-shell'
import { MapShell } from '@/components/layout/map-shell'
import { AuthProvider } from '@/features/auth/AuthProvider'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/msw'
import type {
  AmateurNode,
  BroadcastSite,
  BtsSiteSummary,
  Equipment,
  ExternalOperator,
  SearchResponse,
  StationSummary,
} from '@/types/api'

import { SearchPalette, useSearchPaletteShortcut } from './SearchPalette'

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  window.localStorage.clear()
})

function LocationDisplay() {
  const location = useLocation()

  return (
    <span data-testid="location">
      {location.pathname}
      {location.search}
    </span>
  )
}

function PaletteHarness() {
  const [open, setOpen] = useState(false)
  useSearchPaletteShortcut(() => setOpen(true))

  return (
    <>
      <button type="button" onClick={() => setOpen(true)}>
        Otwórz wyszukiwanie
      </button>
      <SearchPalette open={open} onOpenChange={setOpen} />
      <LocationDisplay />
    </>
  )
}

function emptySearchResponse(
  overrides: Partial<SearchResponse> = {},
): SearchResponse {
  return {
    query: '',
    stations: [],
    bts_sites: [],
    operators: [],
    equipment: [],
    broadcast_sites: [],
    amateur_nodes: [],
    ...overrides,
  }
}

const stationOne = {
  id: 'station-1',
  station_name: 'Warszawa RRL',
  callsign: 'SP5ABC',
  station_kind: 'FB',
  network_type: 'RRL',
  source_type: 'RRL',
  status: 'ACTIVE',
  location: { lat: 52.2297, lon: 21.0122 },
  location_name: 'Warszawa',
  location_precision: 'EXACT',
  valid_to: null,
  data_quality: 'HIGH',
} satisfies StationSummary

const stationTwo = {
  ...stationOne,
  id: 'station-2',
  station_name: 'Warszawa Druga',
  callsign: 'SP5XYZ',
} satisfies StationSummary

const btsSite = {
  site_key: 'uke:1111111111111111',
  operator_key: 'orange',
  operator_name: 'Orange',
  match_state: 'MATCHED',
  confidence: 99,
  network_types: ['LTE'],
  has_uke: true,
  has_opencellid: true,
  cell_count: 1,
  permit_count: 2,
  status: 'ACTIVE',
  location: { lat: 52.2, lon: 21.0 },
  location_precision: 'UKE_PERMIT',
  location_name: 'Warszawa',
  last_seen_at: null,
  licenses: [],
} satisfies BtsSiteSummary

const operator = {
  id: 'operator-1',
  source: 'UKE_TELECOM_OPERATORS',
  external_id: 'OP-1',
  name: 'Orange Polska',
  nip: '5261040828',
  legal_form: 'spółka akcyjna',
  region: 'mazowieckie',
  status: 'active',
  services: [],
  networks: [],
  website: null,
  entry_date: null,
  removal_date: null,
  license: null,
  attribution: null,
  confidence: 'HIGH',
  fetched_at: '2026-12-14T12:00:00Z',
} satisfies ExternalOperator

const equipment = {
  id: 'equipment-1',
  source: 'UKE_UNLICENSED_EQUIPMENT',
  external_id: 'EQ-1',
  entity_name: 'ACME Radio',
  entity_address: null,
  legal_form: null,
  status: 'aktualny',
  decision_text: null,
  application_no: null,
  entry_date: null,
  planned_use_start_date: null,
  station_count: 1,
  license: null,
  attribution: null,
  confidence: 'HIGH',
  fetched_at: '2026-12-14T12:00:00Z',
} satisfies Equipment

const broadcastSite = (
  externalId: string,
  name: string,
): BroadcastSite => ({
  id: 1,
  source_key: 'UKE_DAB',
  external_id: externalId,
  name,
  city: 'Warszawa',
  address: null,
  voivodeship: 'MAZOWIECKIE',
  site_type: 'RTCN',
  height_amsl_m: null,
  lat: null,
  lon: null,
  transmitter_count: 1,
  networks: [],
  blocks: [],
  license: null,
  attribution: null,
})

const amateurNode = {
  id: 1,
  network_id: 'PZK',
  network_name: 'PZK repeater map',
  external_id: '1906',
  callsign: 'SR5PZK',
  name: 'Warszawa Ursynów',
  modes: ['DMR'],
  freq_hz: 439400000,
  offset_hz: -7600000,
  color_code: 1,
  ran: null,
  nac: null,
  lat: 52.2,
  lon: 21.0,
  location_text: 'Warszawa Ursynów',
  country_code: 'PL',
  status: 'on_air',
  last_seen_at: null,
  source_key: 'PZK',
  license: null,
  attribution: null,
  confidence: 'HIGH',
  fetched_at: '2026-12-14T12:00:00Z',
} satisfies AmateurNode

function fullResponse(query: string): SearchResponse {
  return {
    query,
    stations: [stationOne, stationTwo],
    bts_sites: [btsSite],
    operators: [operator],
    equipment: [equipment],
    broadcast_sites: [
      { service: 'DAB', site: broadcastSite('DAB-42', 'RTCN Warszawa') },
      {
        service: 'DVB',
        site: broadcastSite('TV-84', 'RTCN Warszawa DVB'),
      },
    ],
    amateur_nodes: [amateurNode],
  }
}

function mockSearch(
  respond: (url: URL, requestCount: number) => Response | SearchResponse,
) {
  const requests: URL[] = []

  server.use(
    http.get('/api/v1/search', ({ request }) => {
      const url = new URL(request.url)
      requests.push(url)
      const result = respond(url, requests.length)
      return result instanceof Response
        ? result
        : HttpResponse.json(result)
    }),
  )

  return requests
}

describe('SearchPalette', () => {
  it('opens with Ctrl+K, focuses the combobox, closes on Escape and restores focus', async () => {
    const user = userEvent.setup()
    renderWithProviders(<PaletteHarness />, { route: '/map' })

    const trigger = screen.getByRole('button', {
      name: 'Otwórz wyszukiwanie',
    })
    trigger.focus()

    await user.keyboard('{Control>}k{/Control}')

    const dialog = await screen.findByRole('dialog', {
      name: 'Wyszukiwanie globalne',
    })
    expect(dialog).toBeInTheDocument()
    expect(
      within(dialog).getByRole('button', { name: 'Zamknij' }),
    ).toBeVisible()
    expect(screen.getByRole('combobox')).toHaveFocus()

    await user.keyboard('{Escape}')

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(trigger).toHaveFocus()
  })

  it('opens with Cmd+K as well', async () => {
    const user = userEvent.setup()
    renderWithProviders(<PaletteHarness />, { route: '/map' })

    await user.keyboard('{Meta>}k{/Meta}')

    expect(
      await screen.findByRole('dialog', { name: 'Wyszukiwanie globalne' }),
    ).toBeInTheDocument()
    expect(screen.getByRole('combobox')).toHaveFocus()
  })

  it('ignores Ctrl+Shift+K and repeated keydown events while plain Ctrl+K still opens', async () => {
    const user = userEvent.setup()
    renderWithProviders(<PaletteHarness />, { route: '/map' })

    await user.keyboard('{Control>}{Shift>}k{/Shift}{/Control}')
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()

    fireEvent.keyDown(window, { key: 'k', ctrlKey: true, repeat: true })
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()

    await user.keyboard('{Control>}k{/Control}')
    expect(
      await screen.findByRole('dialog', { name: 'Wyszukiwanie globalne' }),
    ).toBeInTheDocument()
  })

  it('points aria-controls at the listbox with a unique id', async () => {
    const user = userEvent.setup()
    mockSearch((url) => fullResponse(url.searchParams.get('q') ?? ''))
    renderWithProviders(<PaletteHarness />, { route: '/map' })

    await user.click(
      screen.getByRole('button', { name: 'Otwórz wyszukiwanie' }),
    )
    const combobox = screen.getByRole('combobox')
    await user.type(combobox, 'Warszawa')
    await screen.findByRole('option', { name: /Warszawa RRL/ })

    const controls = combobox.getAttribute('aria-controls')
    expect(controls).toBeTruthy()
    const controlled = document.getElementById(controls ?? '')
    expect(controlled).not.toBeNull()
    expect(controlled).toHaveAttribute('role', 'listbox')
    expect(controlled).toBe(screen.getByRole('listbox'))
    expect(
      document.querySelectorAll(`[id="${controls}"]`),
    ).toHaveLength(1)
    expect(controlled?.parentElement?.id).not.toBe(controls)

    const group = within(controlled as HTMLElement).getByRole('group', {
      name: 'Stacje',
    })
    expect(group).toBeInTheDocument()
  })

  it('keeps loading and error status siblings outside the listbox', async () => {
    const user = userEvent.setup()
    mockSearch(() =>
      HttpResponse.json(
        { error: { code: 'internal', message: 'boom' } },
        { status: 500 },
      ),
    )
    renderWithProviders(<PaletteHarness />, { route: '/map' })

    await user.click(
      screen.getByRole('button', { name: 'Otwórz wyszukiwanie' }),
    )
    const combobox = screen.getByRole('combobox')
    await user.type(combobox, 'ma')

    const alert = await screen.findByRole('alert')
    const listbox = screen.getByRole('listbox')
    expect(combobox).toHaveAttribute('aria-controls', listbox.id)
    expect(listbox).not.toContainElement(alert)
    expect(listbox.parentElement).toContainElement(alert)
    expect(listbox.parentElement).not.toBe(listbox)
  })

  it('queries the backend for two or more characters, shows groups, and navigates with arrows + Enter', async () => {
    const user = userEvent.setup()
    const requests = mockSearch((url) => fullResponse(url.searchParams.get('q') ?? ''))
    renderWithProviders(<PaletteHarness />, { route: '/map' })

    await user.click(
      screen.getByRole('button', { name: 'Otwórz wyszukiwanie' }),
    )
    const combobox = screen.getByRole('combobox')
    await user.type(combobox, 'Warszawa')

    const firstOption = await screen.findByRole('option', {
      name: /Warszawa RRL/,
    })
    expect(requests).toHaveLength(1)
    expect(requests[0]?.pathname).toBe('/api/v1/search')
    expect(requests[0]?.searchParams.get('q')).toBe('Warszawa')
    expect(requests[0]?.searchParams.get('limit')).toBe('5')

    for (const groupName of [
      'Stacje',
      'BTS',
      'Operatorzy',
      'Urządzenia',
      'Radiofonia',
      'Sieci amatorskie',
    ]) {
      expect(
        screen.getByRole('group', { name: groupName }),
        groupName,
      ).toBeInTheDocument()
    }

    expect(
      screen.getByRole('option', { name: /Orange Polska/ }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('option', { name: /SR5PZK/ }),
    ).toBeInTheDocument()
    expect(combobox).toHaveAttribute('aria-activedescendant', firstOption.id)

    await user.keyboard('{ArrowDown}')
    const secondOption = screen.getByRole('option', {
      name: /Warszawa Druga/,
    })
    expect(combobox).toHaveAttribute(
      'aria-activedescendant',
      secondOption.id,
    )

    await user.keyboard('{ArrowDown}')
    const btsOption = screen.getByRole('option', {
      name: /uke:1111111111111111/,
    })
    expect(combobox).toHaveAttribute('aria-activedescendant', btsOption.id)

    const lastOption = screen.getByRole('option', { name: /SR5PZK/ })
    await user.keyboard('{Home}')
    expect(combobox).toHaveAttribute('aria-activedescendant', firstOption.id)
    await user.keyboard('{End}')
    expect(combobox).toHaveAttribute('aria-activedescendant', lastOption.id)

    await user.keyboard('{ArrowUp}')
    const dvbOption = screen.getByRole('option', {
      name: /RTCN Warszawa DVB/,
    })
    expect(combobox).toHaveAttribute('aria-activedescendant', dvbOption.id)

    await user.keyboard('{Home}')
    await user.keyboard('{ArrowDown}')
    const secondStation = screen.getByRole('option', {
      name: /Warszawa Druga/,
    })
    expect(combobox).toHaveAttribute(
      'aria-activedescendant',
      secondStation.id,
    )

    await user.keyboard('{Enter}')

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(screen.getByTestId('location')).toHaveTextContent(
      '/map?station=station-2&layers=stations',
    )
  })

  it('does not call the API below two characters and shows static pages', async () => {
    const user = userEvent.setup()
    const requests = mockSearch((url) => fullResponse(url.searchParams.get('q') ?? ''))
    renderWithProviders(<PaletteHarness />, { route: '/' })

    await user.click(
      screen.getByRole('button', { name: 'Otwórz wyszukiwanie' }),
    )
    await user.type(screen.getByRole('combobox'), 'm')

    expect(
      await screen.findByRole('group', { name: 'Strony' }),
    ).toBeInTheDocument()
    expect(screen.getByRole('option', { name: 'Mapa' })).toBeInTheDocument()

    await new Promise((resolve) => setTimeout(resolve, 250))
    expect(requests).toHaveLength(0)

    await user.keyboard('{Enter}')
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(screen.getByTestId('location')).toHaveTextContent('/map')
  })

  it('shows an inline API error with retry', async () => {
    const user = userEvent.setup()
    const requests = mockSearch((url, attempt) => {
      if (attempt === 1) {
        return HttpResponse.json(
          { error: { code: 'internal', message: 'boom' } },
          { status: 500 },
        )
      }
      return fullResponse(url.searchParams.get('q') ?? '')
    })
    renderWithProviders(<PaletteHarness />, { route: '/map' })

    await user.click(
      screen.getByRole('button', { name: 'Otwórz wyszukiwanie' }),
    )
    await user.type(screen.getByRole('combobox'), 'Warszawa')

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('Nie udało się pobrać wyników wyszukiwania.')

    await user.click(screen.getByRole('button', { name: 'Ponów' }))

    expect(
      await screen.findByRole('option', { name: /Warszawa RRL/ }),
    ).toBeInTheDocument()
    expect(requests).toHaveLength(2)
  })

  it('saves recent searches in localStorage and reuses them from the empty state', async () => {
    const user = userEvent.setup()
    mockSearch((url) => fullResponse(url.searchParams.get('q') ?? ''))
    renderWithProviders(<PaletteHarness />, { route: '/map' })

    await user.click(
      screen.getByRole('button', { name: 'Otwórz wyszukiwanie' }),
    )
    const combobox = screen.getByRole('combobox')
    await user.type(combobox, 'Warszawa')
    await screen.findByRole('option', { name: /Warszawa RRL/ })
    await user.keyboard('{Enter}')

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(
      JSON.parse(
        window.localStorage.getItem('rf-search-recent') ?? '[]',
      ) as string[],
    ).toEqual(['Warszawa'])

    await user.keyboard('{Control>}k{/Control}')
    const reopened = await screen.findByRole('dialog', {
      name: 'Wyszukiwanie globalne',
    })
    expect(within(reopened).getByRole('group', { name: 'Ostatnie' })).toBeInTheDocument()
    const recentOption = within(reopened).getByRole('option', {
      name: 'Warszawa',
    })
    await user.click(recentOption)

    expect(screen.getByRole('combobox')).toHaveValue('Warszawa')
    await waitFor(() => {
      expect(screen.getByRole('combobox')).toHaveFocus()
    })
  })

  it('shows the empty state for queries without matches', async () => {
    const user = userEvent.setup()
    mockSearch(() => emptySearchResponse({ query: 'xyz' }))
    renderWithProviders(<PaletteHarness />, { route: '/map' })

    await user.click(
      screen.getByRole('button', { name: 'Otwórz wyszukiwanie' }),
    )
    await user.type(screen.getByRole('combobox'), 'xyz')

    expect(await screen.findByText('Brak wyników')).toBeInTheDocument()
  })
})


function renderShell(routes: RouteObject[], initialEntry: string) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  const router = createMemoryRouter(
    [
      {
        element: (
          <AuthProvider>
            <Outlet />
          </AuthProvider>
        ),
        children: routes,
      },
    ],
    { initialEntries: [initialEntry] },
  )

  return render(
    <RootErrorBoundary>
      <AppProviders queryClient={queryClient}>
        <RouterProvider router={router} />
      </AppProviders>
    </RootErrorBoundary>,
  )
}

describe('shell search integration', () => {
  it('AppShell exposes a Szukaj button and the global Ctrl+K shortcut', async () => {
    const user = userEvent.setup()
    renderShell(
      [
        {
          element: <AppShell />,
          children: [
            {
              path: '/bts',
              element: <div data-testid="shell-route-bts">BTS</div>,
              handle: { title: 'BTS', breadcrumb: 'BTS' },
            },
          ],
        },
      ],
      '/bts',
    )

    const button = await screen.findByRole('button', {
      name: 'Szukaj (Ctrl+K)',
    })
    await user.click(button)
    expect(
      await screen.findByRole('dialog', { name: 'Wyszukiwanie globalne' }),
    ).toBeInTheDocument()
    await user.keyboard('{Escape}')
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })

    await user.keyboard('{Control>}k{/Control}')
    expect(
      await screen.findByRole('dialog', { name: 'Wyszukiwanie globalne' }),
    ).toBeInTheDocument()
  })

  it('MapShell exposes the same button and shortcut and the mobile bottom nav opens the palette', async () => {
    const user = userEvent.setup()
    renderShell(
      [
        {
          element: <MapShell />,
          children: [
            {
              path: '/map',
              element: <div data-testid="shell-route-map">Mapa</div>,
              handle: { title: 'Mapa', breadcrumb: 'Mapa' },
            },
          ],
        },
      ],
      '/map',
    )

    expect(
      await screen.findByRole('button', { name: 'Szukaj (Ctrl+K)' }),
    ).toBeVisible()

    await user.keyboard('{Control>}k{/Control}')
    expect(
      await screen.findByRole('dialog', { name: 'Wyszukiwanie globalne' }),
    ).toBeInTheDocument()
    await user.keyboard('{Escape}')
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })

    const mobileNav = screen.getByRole('navigation', {
      name: 'Nawigacja mobilna',
    })
    await user.click(within(mobileNav).getByRole('button', { name: 'Szukaj' }))
    expect(
      await screen.findByRole('dialog', { name: 'Wyszukiwanie globalne' }),
    ).toBeInTheDocument()
  })
})
