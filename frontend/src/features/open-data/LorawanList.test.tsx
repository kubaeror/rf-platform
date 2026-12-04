import { screen, waitFor, within } from '@testing-library/react'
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

import { LORAWAN_ATTRIBUTION } from '@/lib/lorawan'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { LorawanGateway } from '@/types/api'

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
})

afterAll(() => {
  vi.restoreAllMocks()
})

function makeGateway(
  overrides: Partial<LorawanGateway> = {},
): LorawanGateway {
  const base: LorawanGateway = {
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
  }

  return Object.assign(base, overrides)
}

function gatewayHandler(
  getItems: () => LorawanGateway[] = () => [],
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
    expect(within(row).getByText('OUTDOOR')).toBeInTheDocument()
    expect(within(row).getByText('12 min temu')).toBeInTheDocument()
    const provenance = screen.getByTestId('lorawan-provenance')
    expect(provenance).toHaveTextContent(LORAWAN_ATTRIBUTION)
    expect(provenance).toHaveTextContent(/Brak wyraźnej licencji/)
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
      'OUTDOOR',
    )
    await waitFor(() => {
      expect(gatewayRequests.at(-1)?.searchParams.get('placement')).toBe(
        'OUTDOOR',
      )
    })
  })

  it('shows the pending permission banner when the API is empty', async () => {
    server.use(gatewayHandler(() => []))

    renderList()

    expect(
      await screen.findByText(/oczekuje na pisemną zgodę/i),
    ).toBeInTheDocument()
    expect(screen.getByText(/Pending data-reuse permission/i)).toBeInTheDocument()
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
})
