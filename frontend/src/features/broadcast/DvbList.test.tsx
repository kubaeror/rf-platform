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
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest'

import { DvbSection } from '@/features/open-data/sections/DvbSection'
import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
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
  vi.unstubAllGlobals()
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
  return renderWithProviders(<DvbSection />, { route: '/open-data' })
}

function renderSection(route = '/open-data/dvb') {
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

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(/błąd serwera/i)
    expect(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeInTheDocument()
    expect(
      screen.queryByText(/worker nie uruchomił się jeszcze/i),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
    expect(screen.queryByTestId('dvb-site-row')).not.toBeInTheDocument()
  })

  it('shows the empty state when no site matches', async () => {
    server.use(summaryHandler(), networksHandler(), sitesHandler(() => []))

    renderList()

    expect(
      await screen.findByText(/worker nie uruchomił się jeszcze/i),
    ).toBeInTheDocument()
  })

  it('reports secondary summary and network failures while keeping sites visible', async () => {
    server.use(
      http.get('/api/v1/broadcast/dvb/summary', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'boom' } },
          { status: 500 },
        ),
      ),
      http.get('/api/v1/broadcast/dvb/networks', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'boom' } },
          { status: 500 },
        ),
      ),
      sitesHandler(() => [makeSite()]),
    )

    renderSection()

    expect(await screen.findByTestId('dvb-site-row')).toBeInTheDocument()
    const alerts = await screen.findAllByRole('alert')
    expect(
      alerts.some((alert) =>
        alert.textContent?.includes(
          'Nie udało się pobrać listy sieci DVB-T. Filtr sieci może być niepełny.',
        ),
      ),
    ).toBe(true)
    expect(
      alerts.some((alert) =>
        alert.textContent?.includes(
          'Nie udało się pobrać podsumowania danych radiofonicznych.',
        ),
      ),
    ).toBe(true)
    for (const alert of alerts) {
      expect(
        within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
      ).toBeInTheDocument()
    }
  })

  it('restores filters and page from the URL and follows back navigation', async () => {
    const user = userEvent.setup()
    server.use(
      summaryHandler(),
      networksHandler(),
      http.get('/api/v1/broadcast/dvb/sites', ({ request }) => {
        const url = new URL(request.url)
        listRequests.push(url)
        return HttpResponse.json({
          items: [makeSite()],
          total: 120,
          limit: 50,
          offset: Number(url.searchParams.get('offset') ?? 0),
        })
      }),
    )
    const { router } = renderSection(
      '/open-data/dvb?q=RTCN&voivodeship=MAZOWIECKIE&network=dvb%3Amux3&page=2',
    )

    expect(
      await screen.findByRole('searchbox', { name: 'Szukaj stacji DVB-T' }),
    ).toHaveValue('RTCN')
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()
    await waitFor(() => {
      const url = listRequests.at(-1)
      expect(url?.searchParams.get('q')).toBe('RTCN')
      expect(url?.searchParams.get('voivodeship')).toBe('MAZOWIECKIE')
      expect(url?.searchParams.get('network')).toBe('dvb:mux3')
      expect(url?.searchParams.get('offset')).toBe('50')
    })

    await user.click(
      screen.getByRole('button', { name: 'Wyczyść filtry' }),
    )
    await waitFor(() => {
      expect(router.state.location.search).toBe('')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await act(async () => {
      await router.navigate(-1)
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?q=RTCN&voivodeship=MAZOWIECKIE&network=dvb%3Amux3&page=2',
      )
    })
    expect(
      await screen.findByRole('searchbox', { name: 'Szukaj stacji DVB-T' }),
    ).toHaveValue('RTCN')
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()
  })

  it('keeps the search draft while typing and commits after debounce', async () => {
    server.use(
      summaryHandler(),
      networksHandler(),
      sitesHandler(() => [makeSite()]),
    )
    const { router } = renderSection()

    await screen.findByTestId('dvb-site-row')
    const searchbox = screen.getByRole('searchbox', {
      name: 'Szukaj stacji DVB-T',
    })
    const requestCount = listRequests.length

    fireEvent.change(searchbox, { target: { value: 'RTCN ' } })

    expect(searchbox).toHaveValue('RTCN ')
    expect(router.state.location.search).toBe('')
    expect(listRequests.length).toBe(requestCount)

    await waitFor(() => {
      expect(router.state.location.search).toBe('?q=RTCN')
    })
    expect(searchbox).toHaveValue('RTCN ')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('q')).toBe('RTCN')
    })
  })

  it('shows a loading state instead of a blank list while data is pending', async () => {
    let resolveRequest: (() => void) | undefined
    const pending = new Promise<void>((resolve) => {
      resolveRequest = resolve
    })
    server.use(
      summaryHandler(),
      networksHandler(),
      http.get('/api/v1/broadcast/dvb/sites', async () => {
        await pending
        return HttpResponse.json(page([makeSite()]))
      }),
    )

    renderSection()

    expect(await screen.findByTestId('open-data-dvb')).toBeInTheDocument()
    expect(
      document.querySelector(
        '[data-slot="loading-state"][data-variant="table"]',
      ),
    ).not.toBeNull()
    expect(
      screen.queryByText(/worker nie uruchomił się jeszcze/i),
    ).not.toBeInTheDocument()

    await act(async () => {
      resolveRequest?.()
    })
    expect(await screen.findByTestId('dvb-site-row')).toBeInTheDocument()
  })

  it('wraps long site identifiers and renders mobile cards', async () => {
    installMobileMatchMedia()
    const longId = `TV-${'x'.repeat(180)}`
    server.use(
      summaryHandler(),
      networksHandler(),
      sitesHandler(() => [makeSite({ external_id: longId })]),
    )

    renderList()

    expect(await screen.findByText(longId)).toHaveClass('break-all')
    expect(
      document.querySelector('[data-slot="data-table-cards"]'),
    ).not.toBeNull()
    expect(screen.queryByRole('table')).not.toBeInTheDocument()
  })
})
