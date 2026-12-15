import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import {
  afterAll,
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest'

import { LORAWAN_ATTRIBUTION, LORAWAN_PENDING_TITLE } from '@/lib/lorawan'
import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type { LorawanGatewayGroup } from '@/types/api'

import { LorawanList } from './LorawanList'

const gatewayRequests: URL[] = []

beforeAll(() => {
  // Radix Select uses pointer-capture and scroll APIs that jsdom lacks.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  gatewayRequests.length = 0
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

afterAll(() => {
  vi.restoreAllMocks()
})

function makeGateway(
  overrides: Partial<LorawanGatewayGroup> = {},
): LorawanGatewayGroup {
  const base: LorawanGatewayGroup = {
    id: 1,
    source: 'LORAWAN',
    external_id: 'pb:000013:ttn:gateway-1',
    net_id: '000013',
    tenant_id: 'ttn',
    gateway_id: 'gateway-1',
    eui: '0000000000000001',
    cluster_id: 'eu1.cloud.thethings.network',
    lat: 52.2,
    lon: 21.0,
    altitude_m: 110,
    altitude_known: true,
    accuracy_m: 10,
    online: true,
    antenna_placement: 'OUTDOOR',
    antenna_count: 2,
    fine_timestamps: true,
    frequency_plan: 'EU_863_870',
    frequency_plan_source: 'inferred_pl',
    source_updated_at: '2026-12-04T11:48:00Z',
    first_seen_at: '2026-12-01T10:00:00Z',
    last_synced_at: '2026-12-04T11:50:00Z',
    license: null,
    attribution: LORAWAN_ATTRIBUTION,
    confidence: 'MEDIUM',
    registration_count: 1,
    registration_ids: ['pb:000013:ttn:gateway-1'],
  }

  return Object.assign(base, overrides)
}

function gatewayHandler(
  getItems: () => LorawanGatewayGroup[] = () => [],
  total?: number,
) {
  return http.get('/api/v1/lorawan/gateways', ({ request }) => {
    gatewayRequests.push(new URL(request.url))
    const items = getItems()
    return HttpResponse.json({
      items,
      total: total ?? items.length,
      limit: 50,
      offset: 0,
    })
  })
}

function renderList() {
  return renderWithProviders(<LorawanList />, { route: '/open-data' })
}

function renderSection(route = '/open-data/lorawan') {
  return renderApp({ route })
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

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  combobox: string,
  option: string,
) {
  await user.click(screen.getByRole('combobox', { name: combobox }))
  await user.click(await screen.findByRole('option', { name: option }))
}

describe('LorawanList', () => {
  it('renders gateways, source-updated age and attribution', async () => {
    vi.spyOn(Date, 'now').mockReturnValue(
      Date.parse('2026-12-04T12:00:00Z'),
    )
    server.use(gatewayHandler(() => [makeGateway()]))

    renderList()

    const row = await screen.findByTestId('lorawan-row')
    expect(within(row).getByText('gateway-1')).toBeInTheDocument()
    expect(
      within(row).getByText('pb:000013:ttn:gateway-1'),
    ).toBeInTheDocument()
    expect(within(row).getByText('000013 / ttn')).toBeInTheDocument()
    expect(within(row).getByText('00:00:00:00:00:00:00:01')).toBeInTheDocument()
    expect(within(row).getByText('Online')).toBeInTheDocument()
    expect(within(row).getByText('Zewnętrzna')).toBeInTheDocument()
    expect(within(row).queryByText('OUTDOOR')).not.toBeInTheDocument()
    expect(
      within(row).getByText('Wnioskowany z bbox PL'),
    ).toBeInTheDocument()
    expect(within(row).queryByText(/inferred_pl/)).not.toBeInTheDocument()
    expect(within(row).getByText('110 m')).toBeInTheDocument()
    expect(within(row).getByText('12 min temu')).toBeInTheDocument()
    const provenance = screen.getByTestId('lorawan-provenance')
    expect(provenance).toHaveTextContent(LORAWAN_ATTRIBUTION)
    expect(provenance).toHaveTextContent(/Brak wyraźnej licencji/)
    expect(screen.getByTestId('lorawan-pending-banner')).toBeVisible()
  })

  it('renders one row per physical gateway with its registration count and IDs', async () => {
    server.use(
      gatewayHandler(() => [
        makeGateway({
          registration_count: 2,
          registration_ids: [
            'pb:000013:ttn:gateway-1',
            'pb:000013:ttnv2:gateway-1',
          ],
        }),
      ]),
    )

    renderList()

    const rows = await screen.findAllByTestId('lorawan-row')
    expect(rows).toHaveLength(1)

    const registrations = screen.getByTestId('lorawan-registrations')
    expect(registrations).toHaveTextContent('Rejestracje: 2')
    expect(registrations).toHaveTextContent('pb:000013:ttn:gateway-1')
    expect(registrations).toHaveTextContent('pb:000013:ttnv2:gateway-1')
  })

  it('renders offline status and sparse fields without inventing values', async () => {
    server.use(
      gatewayHandler(() => [
        makeGateway({
          eui: null,
          antenna_placement: null,
          altitude_m: null,
          altitude_known: false,
          online: false,
          registration_count: 1,
          registration_ids: ['pb:000013:ttn:gateway-1'],
        }),
      ]),
    )

    renderList()

    const row = await screen.findByTestId('lorawan-row')
    expect(within(row).getByText('Offline')).toBeInTheDocument()
    expect(within(row).getByText('wysokość nieznana')).toBeInTheDocument()
    expect(within(row).getAllByText('—').length).toBeGreaterThanOrEqual(3)
    expect(within(row).queryByText('Online')).not.toBeInTheDocument()
  })

  it('sends search, online, tenant and placement filters', async () => {
    const user = userEvent.setup()
    server.use(gatewayHandler(() => [makeGateway()]))

    renderList()

    await user.type(
      await screen.findByRole('searchbox', {
        name: 'Szukaj bramki LoRaWAN',
      }),
      'gateway',
    )
    await waitFor(() => {
      expect(gatewayRequests.at(-1)?.searchParams.get('q')).toBe('gateway')
      expect(gatewayRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await user.type(
      screen.getByRole('textbox', { name: 'Filtr najemcy bramki LoRaWAN' }),
      'ttn',
    )
    await waitFor(() => {
      expect(gatewayRequests.at(-1)?.searchParams.get('tenant')).toBe('ttn')
    })

    await selectOption(
      user,
      'Filtr statusu bramki LoRaWAN',
      'Online',
    )
    await waitFor(() => {
      expect(gatewayRequests.at(-1)?.searchParams.get('online')).toBe('true')
    })

    await selectOption(
      user,
      'Filtr umiejscowienia anteny LoRaWAN',
      'Zewnętrzna',
    )
    await waitFor(() => {
      expect(gatewayRequests.at(-1)?.searchParams.get('placement')).toBe(
        'OUTDOOR',
      )
    })
  })

  it('keeps the pending permission banner visible while filtering', async () => {
    const user = userEvent.setup()
    server.use(gatewayHandler(() => []))

    renderList()

    const banner = await screen.findByTestId('lorawan-pending-banner')
    expect(banner).toHaveTextContent(/oczekuje na pisemną zgodę/i)
    expect(banner).toHaveTextContent(LORAWAN_PENDING_TITLE)
    expect(banner).not.toHaveTextContent('Pending data-reuse permission')
    expect(banner).toHaveTextContent(/lista pozostaje dostępna/i)
    expect(banner).not.toHaveTextContent(/lista pozostaje wyłączona/i)

    await user.type(
      screen.getByRole('searchbox', { name: 'Szukaj bramki LoRaWAN' }),
      'missing',
    )
    await waitFor(() => {
      expect(gatewayRequests.at(-1)?.searchParams.get('q')).toBe('missing')
    })
    expect(screen.getByTestId('lorawan-pending-banner')).toBeVisible()
  })

  it('pages to the next gateway page', async () => {
    const user = userEvent.setup()
    server.use(gatewayHandler(() => [makeGateway()], 120))

    renderList()

    await screen.findByTestId('lorawan-row')
    await user.click(
      screen.getByRole('button', { name: 'Następna strona' }),
    )

    await waitFor(() => {
      expect(gatewayRequests.at(-1)?.searchParams.get('offset')).toBe('50')
    })
  })

  it('restores filters and page from the URL and follows back navigation', async () => {
    const user = userEvent.setup()
    server.use(gatewayHandler(() => [makeGateway()], 120))
    const { router } = renderSection(
      '/open-data/lorawan?q=gateway&online=ONLINE&tenant=ttn&placement=OUTDOOR&page=2',
    )

    expect(
      await screen.findByRole('searchbox', {
        name: 'Szukaj bramki LoRaWAN',
      }),
    ).toHaveValue('gateway')
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()
    await waitFor(() => {
      const url = gatewayRequests.at(-1)
      expect(url?.searchParams.get('q')).toBe('gateway')
      expect(url?.searchParams.get('online')).toBe('true')
      expect(url?.searchParams.get('tenant')).toBe('ttn')
      expect(url?.searchParams.get('placement')).toBe('OUTDOOR')
      expect(url?.searchParams.get('offset')).toBe('50')
    })

    await user.click(
      screen.getByRole('button', { name: 'Wyczyść filtry' }),
    )
    await waitFor(() => {
      expect(router.state.location.search).toBe('')
      expect(gatewayRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })
    expect(
      screen.getByRole('searchbox', { name: 'Szukaj bramki LoRaWAN' }),
    ).toHaveValue('')

    await act(async () => {
      await router.navigate(-1)
    })

    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?q=gateway&online=ONLINE&tenant=ttn&placement=OUTDOOR&page=2',
      )
    })
    expect(
      await screen.findByRole('searchbox', {
        name: 'Szukaj bramki LoRaWAN',
      }),
    ).toHaveValue('gateway')
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()
  })

  it('keeps the search draft while typing and commits after debounce', async () => {
    server.use(gatewayHandler(() => [makeGateway()]))
    const { router } = renderSection()

    const searchbox = await screen.findByRole('searchbox', {
      name: 'Szukaj bramki LoRaWAN',
    })
    const requestCount = gatewayRequests.length

    fireEvent.change(searchbox, { target: { value: 'gateway ' } })

    expect(searchbox).toHaveValue('gateway ')
    expect(router.state.location.search).toBe('')
    expect(gatewayRequests.length).toBe(requestCount)

    await waitFor(() => {
      expect(router.state.location.search).toBe('?q=gateway')
    })
    expect(searchbox).toHaveValue('gateway ')
    await waitFor(() => {
      expect(gatewayRequests.at(-1)?.searchParams.get('q')).toBe('gateway')
    })
  })

  it('shows an exclusive retryable error without empty state or pagination', async () => {
    server.use(
      http.get('/api/v1/lorawan/gateways', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'boom' } },
          { status: 500 },
        ),
      ),
    )

    renderSection()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(/błąd serwera/i)
    expect(
      screen.queryByText(/worker nie uruchomił się jeszcze/i),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
    expect(screen.queryByTestId('lorawan-row')).not.toBeInTheDocument()
    expect(screen.getByTestId('lorawan-pending-banner')).toBeVisible()
  })

  it('shows a loading state instead of a blank list while data is pending', async () => {
    let resolveRequest: (() => void) | undefined
    const pending = new Promise<void>((resolve) => {
      resolveRequest = resolve
    })
    server.use(
      http.get('/api/v1/lorawan/gateways', async () => {
        await pending
        return HttpResponse.json({
          items: [makeGateway()],
          total: 1,
          limit: 50,
          offset: 0,
        })
      }),
    )

    renderSection()

    expect(await screen.findByTestId('open-data-lorawan')).toBeInTheDocument()
    expect(
      screen.getByTestId('lorawan-pending-banner'),
    ).toBeInTheDocument()
    expect(
      document.querySelector('[data-slot="loading-state"]'),
    ).not.toBeNull()
    expect(
      screen.queryByText(/worker nie uruchomił się jeszcze/i),
    ).not.toBeInTheDocument()

    await act(async () => {
      resolveRequest?.()
    })
    expect(await screen.findByTestId('lorawan-row')).toBeInTheDocument()
  })

  it('wraps long gateway identifiers without fixed widths', async () => {
    const longId = `pb:000013:ttn:${'x'.repeat(180)}`
    server.use(
      gatewayHandler(() => [
        makeGateway({
          external_id: longId,
          registration_ids: [longId],
        }),
      ]),
    )

    renderList()

    const externalId = await screen.findByText(longId)
    expect(externalId).toHaveClass('break-all')
    expect(screen.getByTestId('lorawan-registrations')).toHaveClass(
      'break-all',
    )
  })

  it('renders gateway rows as mobile cards below 768px', async () => {
    installMobileMatchMedia()
    server.use(gatewayHandler(() => [makeGateway()]))

    renderList()

    expect(await screen.findByText('gateway-1')).toBeInTheDocument()
    expect(
      document.querySelector('[data-slot="data-table-cards"]'),
    ).not.toBeNull()
    expect(screen.queryByRole('table')).not.toBeInTheDocument()
  })
})
