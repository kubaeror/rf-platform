import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type {
  AmateurNetwork,
  AmateurNode,
  AmateurReflector,
  AmateurTalkgroup,
} from '@/types/api'

import {
  AMATEUR_ALLSTAR_ATTRIBUTION,
  AMATEUR_BRANDMEISTER_ATTRIBUTION,
  AMATEUR_DVREF_PENDING,
  AMATEUR_M17_ATTRIBUTION,
  AMATEUR_PZK_ATTRIBUTION,
} from './amateur'
import { AmateurPage } from './AmateurPage'

const networkRequests: URL[] = []
const talkgroupRequests: URL[] = []
const nodeRequests: URL[] = []
const reflectorRequests: URL[] = []

beforeAll(() => {
  // Radix Select uses pointer-capture and scroll APIs that jsdom lacks.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  networkRequests.length = 0
  talkgroupRequests.length = 0
  nodeRequests.length = 0
  reflectorRequests.length = 0
})

afterEach(() => {
  vi.restoreAllMocks()
  document.cookie = 'rf_csrf=; Max-Age=0; path=/'
})

const NETWORKS: AmateurNetwork[] = [
  {
    network_id: 'PZK',
    name: 'PZK repeater map',
    mode: 'MULTI',
    operator: 'Polski Związek Krótkofalowców',
    homepage: 'https://przemienniki.net/',
    source_key: 'PZK',
    license: 'PZK database rights (private/non-commercial only)',
    attribution: AMATEUR_PZK_ATTRIBUTION,
    terms_url: null,
    auth_mode: 'FREE_NO_KEY',
    enabled: true,
    license_status: 'approved',
    data_freshness: 'DAILY',
    last_success_at: '2026-12-04T04:00:00Z',
    stale: false,
    node_count: 647,
    talkgroup_count: 0,
    reflector_count: 0,
  },
  {
    network_id: 'BRANDMEISTER',
    name: 'BrandMeister',
    mode: 'DMR',
    operator: 'BrandMeister',
    homepage: 'https://brandmeister.network/',
    source_key: 'BRANDMEISTER_TALKGROUPS',
    license: null,
    attribution: AMATEUR_BRANDMEISTER_ATTRIBUTION,
    terms_url: null,
    auth_mode: 'FREE_NO_KEY',
    enabled: true,
    license_status: 'approved',
    data_freshness: 'WEEKLY',
    last_success_at: '2026-12-01T04:00:00Z',
    stale: false,
    node_count: 0,
    talkgroup_count: 1851,
    reflector_count: 0,
  },
  {
    network_id: 'ALLSTAR',
    name: 'AllStarLink',
    mode: 'AllStar',
    operator: 'AllStarLink',
    homepage: 'https://allstarlink.org/',
    source_key: 'ALLSTAR',
    license: 'CC BY-SA 4.0',
    attribution: AMATEUR_ALLSTAR_ATTRIBUTION,
    terms_url: null,
    auth_mode: 'FREE_NO_KEY',
    enabled: true,
    license_status: 'approved',
    data_freshness: 'HOURLY',
    last_success_at: '2026-12-05T06:00:00Z',
    stale: false,
    node_count: 66,
    talkgroup_count: 0,
    reflector_count: 0,
  },
  {
    network_id: 'M17',
    name: 'M17 Project',
    mode: 'M17',
    operator: 'M17 Project',
    homepage: 'https://m17project.org/',
    source_key: 'M17',
    license: 'CC BY 4.0',
    attribution: AMATEUR_M17_ATTRIBUTION,
    terms_url: null,
    auth_mode: 'FREE_NO_KEY',
    enabled: true,
    license_status: 'approved',
    data_freshness: 'DAILY',
    last_success_at: '2026-12-04T04:00:00Z',
    stale: false,
    node_count: 0,
    talkgroup_count: 0,
    reflector_count: 234,
  },
  {
    network_id: 'DVREF',
    name: 'DVRef YSF reflectors',
    mode: 'YSF',
    operator: 'DVRef',
    homepage: 'https://dvref.com/',
    source_key: 'DVREF',
    license: 'CC BY 4.0',
    attribution: 'Reflector data provided by DVRef',
    terms_url: null,
    auth_mode: 'FREE_APPROVAL',
    enabled: false,
    license_status: 'approved',
    data_freshness: 'HOURLY',
    last_success_at: null,
    stale: false,
    node_count: 0,
    talkgroup_count: 0,
    reflector_count: 0,
  },
]

function makeTalkgroup(
  overrides: Partial<AmateurTalkgroup> = {},
): AmateurTalkgroup {
  return {
    id: 1,
    network_id: 'BRANDMEISTER',
    network_name: 'BrandMeister',
    tgid: 260,
    name: 'Poland',
    description: null,
    country_code: null,
    language: 'pl',
    timeslot: null,
    bridge: null,
    external_id: '260',
    source_key: 'BRANDMEISTER_TALKGROUPS',
    license: null,
    attribution: AMATEUR_BRANDMEISTER_ATTRIBUTION,
    fetched_at: '2026-12-01T04:00:00Z',
    ...overrides,
  }
}

function makeNode(overrides: Partial<AmateurNode> = {}): AmateurNode {
  return {
    id: 1,
    network_id: 'PZK',
    network_name: 'PZK repeater map',
    external_id: '1906',
    callsign: 'SR5PZK',
    name: 'Warszawa Ursynów',
    modes: ['DMR', 'FM'],
    freq_hz: 439_400_000,
    offset_hz: -7_600_000,
    color_code: 1,
    ran: null,
    nac: null,
    lat: 52.2,
    lon: 21.0,
    location_text: 'Warszawa Ursynów',
    country_code: 'PL',
    status: 'on_air',
    last_seen_at: '2026-12-02T10:00:00Z',
    source_key: 'PZK',
    license: 'PZK database rights (private/non-commercial only)',
    attribution: AMATEUR_PZK_ATTRIBUTION,
    confidence: 'HIGH',
    fetched_at: '2026-12-02T10:05:00Z',
    ...overrides,
  }
}

function makeReflector(
  overrides: Partial<AmateurReflector> = {},
): AmateurReflector {
  return {
    id: 1,
    network_id: 'M17',
    network_name: 'M17 Project',
    external_id: 'M17-PL1',
    designator: 'M17-PL1',
    name: 'Warszawa',
    modules: ['A', 'B'],
    host: 'm17.example.test',
    port: 17000,
    country_code: 'PL',
    sponsor: 'SP5ABC',
    last_verified_at: '2026-12-01T04:00:00Z',
    source_key: 'M17',
    license: 'CC BY 4.0',
    attribution: AMATEUR_M17_ATTRIBUTION,
    fetched_at: '2026-12-04T04:00:00Z',
    ...overrides,
  }
}

function networksHandler(networks: AmateurNetwork[] = NETWORKS) {
  return http.get('/api/v1/amateur/networks', ({ request }) => {
    networkRequests.push(new URL(request.url))
    return HttpResponse.json({
      items: networks,
      total: networks.length,
      limit: 50,
      offset: 0,
    })
  })
}

function talkgroupsHandler(
  items: AmateurTalkgroup[] = [makeTalkgroup()],
  total = items.length,
) {
  return http.get('/api/v1/amateur/talkgroups', ({ request }) => {
    talkgroupRequests.push(new URL(request.url))
    return HttpResponse.json({ items, total, limit: 50, offset: 0 })
  })
}

function nodesHandler(items: AmateurNode[] = [makeNode()], total = items.length) {
  return http.get('/api/v1/amateur/nodes', ({ request }) => {
    nodeRequests.push(new URL(request.url))
    return HttpResponse.json({ items, total, limit: 50, offset: 0 })
  })
}

function reflectorsHandler(
  items: AmateurReflector[] = [makeReflector()],
  total = items.length,
) {
  return http.get('/api/v1/amateur/reflectors', ({ request }) => {
    reflectorRequests.push(new URL(request.url))
    return HttpResponse.json({ items, total, limit: 50, offset: 0 })
  })
}

function renderPage() {
  return renderWithProviders(<AmateurPage />, { route: '/open-data' })
}

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  combobox: string,
  option: string,
) {
  await user.click(screen.getByRole('combobox', { name: combobox }))
  await user.click(await screen.findByRole('option', { name: option }))
}

describe('AmateurPage', () => {
  beforeEach(() => {
    server.use(
      networksHandler(),
      talkgroupsHandler(),
      nodesHandler(),
      reflectorsHandler(),
    )
  })

  it('offers the segmented control and the BrandMeister talkgroup table', async () => {
    renderPage()

    expect(
      screen.getByRole('button', { name: 'Talkgrupy' }),
    ).toHaveAttribute('aria-pressed', 'true')
    expect(
      screen.getByRole('button', { name: 'Węzły' }),
    ).toHaveAttribute('aria-pressed', 'false')
    expect(
      screen.getByRole('button', { name: 'Reflektory' }),
    ).toHaveAttribute('aria-pressed', 'false')

    const table = await screen.findByTestId('amateur-talkgroups-table')
    expect(within(table).getByText('BrandMeister')).toBeInTheDocument()
    expect(within(table).getByText('260')).toBeInTheDocument()
    expect(within(table).getByText('Poland')).toBeInTheDocument()
    expect(
      screen.getByTestId('amateur-attribution'),
    ).toHaveTextContent(AMATEUR_BRANDMEISTER_ATTRIBUTION)

    expect(
      screen.getByTestId('amateur-pending-networks'),
    ).toHaveTextContent(AMATEUR_DVREF_PENDING)
    expect(
      screen.queryByText('Reflector data provided by DVRef'),
    ).not.toBeInTheDocument()
  })

  it('defaults nodes and reflectors to country=PL and shows both node attributions', async () => {
    const user = userEvent.setup()
    renderPage()

    await user.click(screen.getByRole('button', { name: 'Węzły' }))
    await screen.findByTestId('amateur-nodes-table')

    expect(nodeRequests.at(-1)?.searchParams.get('country')).toBe('PL')
    const attribution = screen.getByTestId('amateur-attribution')
    expect(attribution).toHaveTextContent(AMATEUR_PZK_ATTRIBUTION)
    expect(attribution).toHaveTextContent(AMATEUR_ALLSTAR_ATTRIBUTION)

    await user.click(screen.getByRole('button', { name: 'Reflektory' }))
    await screen.findByTestId('amateur-reflectors-table')

    expect(reflectorRequests.at(-1)?.searchParams.get('country')).toBe('PL')
  })

  it('applies network, mode, country, status and text filters to nodes', async () => {
    const user = userEvent.setup()
    renderPage()

    await user.click(screen.getByRole('button', { name: 'Węzły' }))
    expect(await screen.findByText('SR5PZK')).toBeInTheDocument()

    await selectOption(user, 'Filtr sieci amatorskiej', 'PZK repeater map')
    await waitFor(() =>
      expect(nodeRequests.at(-1)?.searchParams.get('network')).toBe('PZK'),
    )

    await selectOption(user, 'Filtr trybu węzła', 'DMR')
    await waitFor(() =>
      expect(nodeRequests.at(-1)?.searchParams.get('mode')).toBe('DMR'),
    )

    await selectOption(user, 'Filtr kraju węzłów', 'Cały świat')
    await waitFor(() =>
      expect(nodeRequests.at(-1)?.searchParams.get('country')).toBe('all'),
    )

    await selectOption(user, 'Filtr statusu węzła', 'Na powietrzu')
    await waitFor(() =>
      expect(nodeRequests.at(-1)?.searchParams.get('status')).toBe('on_air'),
    )

    await user.type(
      screen.getByRole('searchbox', { name: 'Szukaj węzłów' }),
      'SP5',
    )
    await waitFor(() =>
      expect(nodeRequests.at(-1)?.searchParams.get('q')).toBe('SP5'),
    )
    expect(nodeRequests.at(-1)?.searchParams.get('limit')).toBe('50')
  })

  it('shows node TX/RX, location and unknown modes', async () => {
    server.use(
      nodesHandler([
        makeNode({ modes: [], location_text: null }),
        makeNode({
          id: 2,
          external_id: '2',
          callsign: 'SQ5XYZ',
          network_id: 'ALLSTAR',
          network_name: 'AllStarLink',
          modes: ['AllStar'],
          freq_hz: null,
          offset_hz: null,
          status: null,
        }),
      ]),
    )
    const user = userEvent.setup()
    renderPage()

    await user.click(screen.getByRole('button', { name: 'Węzły' }))

    const table = await screen.findByTestId('amateur-nodes-table')
    expect(within(table).getByText('SR5PZK')).toBeInTheDocument()
    expect(within(table).getByText('439,400 MHz')).toBeInTheDocument()
    expect(within(table).getByText('431,800 MHz')).toBeInTheDocument()
    expect(within(table).getAllByText('Nieznane').length).toBeGreaterThan(0)
    expect(within(table).getByText('AllStarLink')).toBeInTheDocument()
  })

  it('shows reflectors with modules and the exact M17 attribution', async () => {
    const user = userEvent.setup()
    renderPage()

    await user.click(screen.getByRole('button', { name: 'Reflektory' }))

    const table = await screen.findByTestId('amateur-reflectors-table')
    expect(within(table).getByText('M17-PL1')).toBeInTheDocument()
    expect(within(table).getByText('Warszawa')).toBeInTheDocument()
    expect(within(table).getByText('A, B')).toBeInTheDocument()
    expect(within(table).getByText('PL')).toBeInTheDocument()
    expect(within(table).getByText('SP5ABC')).toBeInTheDocument()
    expect(
      screen.getByTestId('amateur-attribution'),
    ).toHaveTextContent(AMATEUR_M17_ATTRIBUTION)
    expect(
      screen.getByTestId('amateur-pending-networks'),
    ).toHaveTextContent(AMATEUR_DVREF_PENDING)
    expect(
      screen.queryByText('Reflector data provided by DVRef'),
    ).not.toBeInTheDocument()
  })

  it('paginates rows 50 at a time', async () => {
    server.use(nodesHandler([makeNode()], 120))
    const user = userEvent.setup()
    renderPage()

    await user.click(screen.getByRole('button', { name: 'Węzły' }))
    await screen.findByTestId('amateur-nodes-table')
    expect(nodeRequests.at(-1)?.searchParams.get('offset')).toBe('0')

    await user.click(screen.getByRole('button', { name: 'Następna strona' }))

    await waitFor(() => {
      expect(nodeRequests.at(-1)?.searchParams.get('offset')).toBe('50')
      expect(nodeRequests.at(-1)?.searchParams.get('limit')).toBe('50')
    })
  })

  it('shows the not-yet-run empty state and the DVRef pending note', async () => {
    server.use(talkgroupsHandler([], 0))
    renderPage()

    expect(
      await screen.findByText(/worker nie uruchomił się jeszcze/i),
    ).toBeInTheDocument()
    expect(
      screen.getByTestId('amateur-pending-networks'),
    ).toHaveTextContent(AMATEUR_DVREF_PENDING)
  })
})
