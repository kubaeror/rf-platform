import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type {
  BroadcastNetwork,
  BroadcastSite,
  BroadcastSource,
  BroadcastSummary,
} from '@/types/api'

import {
  DVB_ATTRIBUTION,
  DVB_LICENSE,
  DVB_SOURCE_LINK_LABEL,
  DVB_SOURCE_URL,
} from './dvb'
import { DvbList } from './DvbList'

const listRequests: URL[] = []
const summaryRequests: URL[] = []
const networkRequests: URL[] = []

beforeAll(() => {
  // Radix Select uses pointer-capture and scroll APIs that jsdom lacks.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  listRequests.length = 0
  summaryRequests.length = 0
  networkRequests.length = 0
})

afterEach(() => {
  vi.restoreAllMocks()
})

function makeSource(overrides: Partial<BroadcastSource> = {}): BroadcastSource {
  return {
    key: 'UKE_DVB',
    name: 'UKE DVB-T/T2',
    license: DVB_LICENSE,
    attribution: DVB_ATTRIBUTION,
    terms_url: DVB_SOURCE_URL,
    data_freshness: 'MONTHLY',
    enabled: true,
    license_status: 'approved',
    refresh_interval_secs: 2_592_000,
    stale_after_secs: 5_184_000,
    last_success_at: '2026-11-30T08:00:00Z',
    last_attempt_at: '2026-11-30T08:00:00Z',
    last_error: null,
    stale: false,
    ...overrides,
  }
}

function makeSummary(
  overrides: Partial<BroadcastSummary> = {},
): BroadcastSummary {
  return {
    service: 'dvb',
    source_key: 'UKE_DVB',
    generated_at: '2026-12-05T08:00:00Z',
    network_count: 13,
    multiplex_count: 93,
    site_count: 629,
    transmitter_count: 647,
    as_of: '2026-11-30T08:00:00Z',
    stale: false,
    source: makeSource(),
    ...overrides,
  }
}

function makeNetwork(
  overrides: Partial<BroadcastNetwork> = {},
): BroadcastNetwork {
  return {
    id: 1,
    key: 'dvb:mux3',
    label: 'MUX3',
    standard: 'DVB-T2',
    scope: 'national',
    operator: 'EmiTel',
    is_experimental: false,
    multiplex_count: 9,
    site_count: 83,
    transmitter_count: 83,
    first_seen: '2026-11-30T08:00:00Z',
    last_seen: '2026-11-30T08:00:00Z',
    ...overrides,
  }
}

function makeSite(overrides: Partial<BroadcastSite> = {}): BroadcastSite {
  return {
    id: 42,
    source_key: 'UKE_DVB',
    external_id: 'TV-42',
    name: 'RTCN Warszawa',
    city: 'Warszawa',
    address: 'ul. Testowa 1',
    voivodeship: 'MAZOWIECKIE',
    site_type: 'RTCN',
    height_amsl_m: 300,
    lat: 52.2,
    lon: 21.0,
    transmitter_count: 2,
    networks: ['MUX3'],
    blocks: ['33'],
    license: DVB_LICENSE,
    attribution: DVB_ATTRIBUTION,
    ...overrides,
  }
}

function page<T>(items: T[], total = items.length, offset = 0) {
  return { items, total, limit: 50, offset }
}

function summaryHandler(getSummary: () => BroadcastSummary = makeSummary) {
  return http.get('/api/v1/broadcast/dvb/summary', ({ request }) => {
    summaryRequests.push(new URL(request.url))
    return HttpResponse.json(getSummary())
  })
}

function networksHandler(getItems: () => BroadcastNetwork[] = () => [makeNetwork()]) {
  return http.get('/api/v1/broadcast/dvb/networks', ({ request }) => {
    networkRequests.push(new URL(request.url))
    return HttpResponse.json(page(getItems()))
  })
}

function sitesHandler(
  getItems: () => BroadcastSite[] = () => [],
  total?: number,
) {
  return http.get('/api/v1/broadcast/dvb/sites', ({ request }) => {
    listRequests.push(new URL(request.url))
    const url = new URL(request.url)
    const items = getItems()
    const offset = Number(url.searchParams.get('offset') ?? 0)
    const limit = Number(url.searchParams.get('limit') ?? 50)
    return HttpResponse.json(
      page(items.slice(offset, offset + limit), total ?? items.length, offset),
    )
  })
}

function renderList() {
  return renderWithProviders(<DvbList />, { route: '/open-data' })
}

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  combobox: string,
  option: string | RegExp,
) {
  await user.click(screen.getByRole('combobox', { name: combobox }))
  await user.click(await screen.findByRole('option', { name: option }))
}

describe('DvbList', () => {
  it('renders the DVB-T title, sites, networks, blocks and the exact UKE attribution', async () => {
    server.use(
      summaryHandler(),
      networksHandler(),
      sitesHandler(() => [
        makeSite(),
        makeSite({
          id: 43,
          external_id: 'TV-43',
          name: 'RTCN Poznań',
          voivodeship: 'WIELKOPOLSKIE',
          transmitter_count: 1,
          networks: ['MUXL1'],
          blocks: ['38'],
        }),
      ]),
    )

    renderList()

    expect(
      await screen.findByRole('heading', { name: 'Telewizja DVB-T' }),
    ).toBeInTheDocument()

    const rows = await screen.findAllByTestId('dvb-site-row')
    expect(rows).toHaveLength(2)

    const [warsaw, poznan] = rows
    expect(within(warsaw).getByText('RTCN Warszawa')).toBeInTheDocument()
    expect(within(warsaw).getByText('TV-42')).toBeInTheDocument()
    expect(within(warsaw).getByText('MAZOWIECKIE')).toBeInTheDocument()
    expect(within(warsaw).getByText('MUX3')).toBeInTheDocument()
    expect(within(warsaw).getByText('33')).toBeInTheDocument()
    expect(within(warsaw).getByText('2')).toBeInTheDocument()

    expect(within(poznan).getByText('RTCN Poznań')).toBeInTheDocument()
    expect(within(poznan).getByText('MUXL1')).toBeInTheDocument()
    expect(within(poznan).getByText('38')).toBeInTheDocument()

    const provenance = screen.getByTestId('dvb-provenance')
    expect(provenance).toHaveTextContent(DVB_ATTRIBUTION)
    expect(provenance).toHaveTextContent(DVB_LICENSE)
    expect(
      within(provenance).getByRole('link', { name: DVB_SOURCE_LINK_LABEL }),
    ).toHaveAttribute('href', DVB_SOURCE_URL)
    expect(screen.getByTestId('dvb-processed-note')).toHaveTextContent(
      'dane przetworzone',
    )
    expect(screen.queryByText(/5G/)).not.toBeInTheDocument()
  })

  it('shows summary counts and the stale badge', async () => {
    server.use(
      summaryHandler(() =>
        makeSummary({
          stale: true,
          source: makeSource({ stale: true }),
        }),
      ),
      networksHandler(),
      sitesHandler(() => []),
    )

    renderList()

    const summary = await screen.findByTestId('dvb-summary')
    expect(within(summary).getByText('Sieci: 13')).toBeInTheDocument()
    expect(within(summary).getByText('Stacje: 629')).toBeInTheDocument()
    expect(within(summary).getByText('Nadajniki: 647')).toBeInTheDocument()
    expect(within(summary).getByText('Dane nieaktualne')).toBeInTheDocument()
  })

  it('sends voivodeship and network filters and resets the offset', async () => {
    const user = userEvent.setup()
    server.use(
      summaryHandler(),
      networksHandler(() => [
        makeNetwork(),
        makeNetwork({
          id: 2,
          key: 'dvb:muxl1',
          label: 'MUXL1',
          scope: 'local',
          is_experimental: false,
          operator: 'TVT',
        }),
      ]),
      sitesHandler(() => [makeSite()]),
    )

    renderList()

    await screen.findAllByTestId('dvb-site-row')
    await selectOption(user, 'Filtr województwa DVB-T', 'MAZOWIECKIE')

    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('voivodeship')).toBe(
        'MAZOWIECKIE',
      )
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await selectOption(user, 'Filtr sieci DVB-T', 'MUXL1')

    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('network')).toBe(
        'dvb:muxl1',
      )
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })
  })

  it('filters by scope across the full current site set', async () => {
    const user = userEvent.setup()
    const sites = Array.from({ length: 201 }, (_, index) =>
      makeSite({
        id: index + 1,
        external_id: `TV-${index + 1}`,
        name: `Site ${index + 1}`,
        networks: index === 200 ? ['DVB-T2 EKSPERYMENT'] : ['MUX3'],
        blocks: [String(30 + (index % 10))],
        transmitter_count: 1,
      }),
    )

    server.use(
      summaryHandler(),
      networksHandler(() => [
        makeNetwork(),
        makeNetwork({
          id: 3,
          key: 'dvb:dvb-t2-eksperyment',
          label: 'DVB-T2 EKSPERYMENT',
          scope: 'experimental',
          is_experimental: true,
        }),
      ]),
      sitesHandler(() => sites),
    )

    renderList()
    expect(await screen.findAllByTestId('dvb-site-row')).toHaveLength(50)

    await selectOption(user, 'Filtr zasięgu DVB-T', 'Eksperymentalna')

    await waitFor(() => {
      expect(
        listRequests.some(
          (request) =>
            request.searchParams.get('limit') === '200' &&
            request.searchParams.get('offset') === '200',
        ),
      ).toBe(true)
    })
    const rows = await screen.findAllByTestId('dvb-site-row')
    expect(rows).toHaveLength(1)
    expect(within(rows[0]).getByText('Site 201')).toBeInTheDocument()
    expect(screen.getByText('Łącznie: 1')).toBeInTheDocument()
  })

  it('warns instead of dropping scope matches when the current set exceeds the fetch cap', async () => {
    const user = userEvent.setup()
    server.use(
      summaryHandler(),
      networksHandler(),
      sitesHandler(() => [makeSite()], 1001),
    )

    renderList()
    expect(await screen.findAllByTestId('dvb-site-row')).toHaveLength(1)

    await selectOption(user, 'Filtr zasięgu DVB-T', 'Eksperymentalna')

    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('limit')).toBe('200')
    })
    expect(await screen.findByTestId('dvb-scope-overflow')).toHaveTextContent(
      'przekracza 1000 stacji',
    )
    expect(screen.queryAllByTestId('dvb-site-row')).toHaveLength(0)
    expect(screen.queryByText(/Łącznie:/)).not.toBeInTheDocument()
  })

  it('warns when a later scope page is short and the set is incomplete', async () => {
    const user = userEvent.setup()
    const sites = Array.from({ length: 200 }, (_, index) =>
      makeSite({
        id: index + 1,
        external_id: `TV-${index + 1}`,
        name: `Site ${index + 1}`,
        networks: ['MUX3'],
        blocks: [String(30 + (index % 10))],
        transmitter_count: 1,
      }),
    )

    server.use(
      summaryHandler(),
      networksHandler(),
      http.get('/api/v1/broadcast/dvb/sites', ({ request }) => {
        const url = new URL(request.url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        const limit = Number(url.searchParams.get('limit') ?? 50)
        // Promise 201 rows, but the second page comes back empty.
        const items = offset === 0 ? sites.slice(0, limit) : []
        return HttpResponse.json(page(items, 201, offset))
      }),
    )

    renderList()
    expect(await screen.findAllByTestId('dvb-site-row')).toHaveLength(50)

    await selectOption(user, 'Filtr zasięgu DVB-T', 'Eksperymentalna')

    const warning = await screen.findByTestId('dvb-scope-partial')
    expect(warning).toHaveTextContent('pobrano 200 z 201 stacji')
    expect(screen.queryAllByTestId('dvb-site-row')).toHaveLength(0)
    expect(screen.queryByText(/Łącznie:/)).not.toBeInTheDocument()
  })

  it('shows a retryable error when the sites request fails', async () => {
    server.use(
      summaryHandler(),
      networksHandler(),
      http.get('/api/v1/broadcast/dvb/sites', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'boom' } },
          { status: 500 },
        ),
      ),
    )

    renderList()

    expect(
      await screen.findByText('Nie udało się pobrać stacji DVB-T.'),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeInTheDocument()
  })

  it('shows the empty state when no site matches', async () => {
    server.use(summaryHandler(), networksHandler(), sitesHandler(() => []))

    renderList()

    expect(
      await screen.findByText(/worker nie uruchomił się jeszcze/i),
    ).toBeInTheDocument()
  })
})
