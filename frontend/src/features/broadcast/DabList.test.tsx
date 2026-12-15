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

import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type {
  BroadcastDabSummary,
  BroadcastNetwork,
  BroadcastSource,
  BroadcastSite,
} from '@/types/api'

import { DAB_ATTRIBUTION, DAB_LICENSE } from './dab'
import { DabList } from './DabList'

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
    key: 'UKE_DAB',
    name: 'UKE DAB+',
    license: DAB_LICENSE,
    attribution: DAB_ATTRIBUTION,
    terms_url: 'https://dane.gov.pl/pl/dataset/723',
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
  overrides: Partial<BroadcastDabSummary> = {},
): BroadcastDabSummary {
  return {
    service: 'dab',
    source_key: 'UKE_DAB',
    generated_at: '2026-12-05T08:00:00Z',
    network_count: 3,
    multiplex_count: 5,
    site_count: 99,
    transmitter_count: 104,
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
    key: 'dab:muxr3',
    label: 'MUXR3',
    standard: 'DAB',
    scope: 'national',
    operator: 'Polskie Radio',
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
    source_key: 'UKE_DAB',
    external_id: 'DAB-42',
    name: 'RTCN Warszawa',
    city: 'Warszawa',
    address: 'ul. Testowa 1',
    voivodeship: 'MAZOWIECKIE',
    site_type: 'RTCN',
    height_amsl_m: 300,
    lat: 52.2,
    lon: 21.0,
    transmitter_count: 2,
    networks: ['MUXR3'],
    blocks: ['11A'],
    license: DAB_LICENSE,
    attribution: DAB_ATTRIBUTION,
    ...overrides,
  }
}

function page<T>(items: T[], total = items.length, offset = 0) {
  return { items, total, limit: 50, offset }
}

function summaryHandler(getSummary: () => BroadcastDabSummary = makeSummary) {
  return http.get('/api/v1/broadcast/dab/summary', ({ request }) => {
    summaryRequests.push(new URL(request.url))
    return HttpResponse.json(getSummary())
  })
}

function networksHandler(getItems: () => BroadcastNetwork[] = () => [makeNetwork()]) {
  return http.get('/api/v1/broadcast/dab/networks', ({ request }) => {
    networkRequests.push(new URL(request.url))
    return HttpResponse.json(page(getItems()))
  })
}

function sitesHandler(
  getItems: () => BroadcastSite[] = () => [],
  total?: number,
) {
  return http.get('/api/v1/broadcast/dab/sites', ({ request }) => {
    listRequests.push(new URL(request.url))
    const items = getItems()
    const url = new URL(request.url)
    const offset = Number(url.searchParams.get('offset') ?? 0)
    return HttpResponse.json(page(items, total ?? items.length, offset))
  })
}

function renderList() {
  return renderWithProviders(<DabList />, { route: '/open-data' })
}

function renderSection(route = '/open-data/dab') {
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

describe('DabList', () => {
  it('renders sites, networks, blocks and the exact UKE attribution', async () => {
    server.use(
      summaryHandler(),
      networksHandler(),
      sitesHandler(() => [
        makeSite(),
        makeSite({
          id: 43,
          external_id: 'DAB-43',
          name: 'RTCN Poznań',
          voivodeship: 'WIELKOPOLSKIE',
          transmitter_count: 1,
          networks: ['MUXRL POZNAŃ'],
          blocks: ['5C'],
        }),
      ]),
    )

    renderList()

    const rows = await screen.findAllByTestId('dab-site-row')
    expect(rows).toHaveLength(2)

    const [warsaw, poznan] = rows
    expect(within(warsaw).getByText('RTCN Warszawa')).toBeInTheDocument()
    expect(within(warsaw).getByText('DAB-42')).toBeInTheDocument()
    expect(within(warsaw).getByText('MAZOWIECKIE')).toBeInTheDocument()
    expect(within(warsaw).getByText('MUXR3')).toBeInTheDocument()
    expect(within(warsaw).getByText('11A')).toBeInTheDocument()
    expect(within(warsaw).getByText('2')).toBeInTheDocument()

    expect(within(poznan).getByText('RTCN Poznań')).toBeInTheDocument()
    expect(within(poznan).getByText('MUXRL POZNAŃ')).toBeInTheDocument()
    expect(within(poznan).getByText('5C')).toBeInTheDocument()

    const provenance = screen.getByTestId('dab-provenance')
    expect(provenance).toHaveTextContent(DAB_ATTRIBUTION)
    expect(provenance).toHaveTextContent(DAB_LICENSE)
    expect(
      within(provenance).getByRole('link', { name: 'dane.gov.pl — zbiór 723' }),
    ).toHaveAttribute('href', 'https://dane.gov.pl/pl/dataset/723')
    expect(screen.getByTestId('dab-processed-note')).toHaveTextContent(
      'dane przetworzone',
    )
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

    const summary = await screen.findByTestId('dab-summary')
    expect(within(summary).getByText('Sieci: 3')).toBeInTheDocument()
    expect(within(summary).getByText('Stacje: 99')).toBeInTheDocument()
    expect(within(summary).getByText('Nadajniki: 104')).toBeInTheDocument()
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
          key: 'dab:muxrl-warszawa',
          label: 'MUXRL WARSZAWA',
          scope: 'local',
          is_experimental: false,
          operator: 'DABCOM',
        }),
      ]),
      sitesHandler(() => [makeSite()]),
    )

    renderList()

    await screen.findAllByTestId('dab-site-row')
    await selectOption(user, 'Filtr województwa DAB+', 'MAZOWIECKIE')

    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('voivodeship')).toBe(
        'MAZOWIECKIE',
      )
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await selectOption(user, 'Filtr sieci DAB+', 'MUXRL WARSZAWA')

    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('network')).toBe(
        'dab:muxrl-warszawa',
      )
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })
  })

  it('filters by scope on the full current site set', async () => {
    const user = userEvent.setup()
    const national = makeSite()
    const experimental = makeSite({
      id: 44,
      external_id: 'DAB-44',
      name: 'Kraków',
      voivodeship: 'MAŁOPOLSKIE',
      networks: ['MUXR-ExpKRAKÓW'],
      blocks: ['9A'],
      transmitter_count: 1,
    })

    server.use(
      summaryHandler(),
      networksHandler(() => [
        makeNetwork(),
        makeNetwork({
          id: 3,
          key: 'dab:muxr-exp-krakow',
          label: 'MUXR-ExpKRAKÓW',
          scope: 'experimental',
          is_experimental: true,
        }),
      ]),
      sitesHandler(() => [national, experimental]),
    )

    renderList()
    expect(await screen.findAllByTestId('dab-site-row')).toHaveLength(2)

    await selectOption(user, 'Filtr zasięgu DAB+', 'Eksperymentalna')

    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('limit')).toBe('200')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })
    const rows = await screen.findAllByTestId('dab-site-row')
    expect(rows).toHaveLength(1)
    expect(within(rows[0]).getByText('Kraków')).toBeInTheDocument()
    expect(screen.getByText('Łącznie: 1')).toBeInTheDocument()
  })

  it('warns instead of dropping scope matches when the current set exceeds the limit', async () => {
    const user = userEvent.setup()
    server.use(
      summaryHandler(),
      networksHandler(),
      sitesHandler(() => [makeSite()], 250),
    )

    renderList()
    expect(await screen.findAllByTestId('dab-site-row')).toHaveLength(1)

    await selectOption(user, 'Filtr zasięgu DAB+', 'Eksperymentalna')

    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('limit')).toBe('200')
    })
    expect(await screen.findByTestId('dab-scope-overflow')).toHaveTextContent(
      'przekracza 200 stacji',
    )
    expect(screen.queryAllByTestId('dab-site-row')).toHaveLength(0)
    expect(screen.queryByText(/Łącznie:/)).not.toBeInTheDocument()
  })

  it('shows the empty state when no site matches', async () => {
    server.use(summaryHandler(), networksHandler(), sitesHandler(() => []))

    renderList()

    expect(
      await screen.findByText(/worker nie uruchomił się jeszcze/i),
    ).toBeInTheDocument()
  })

  it('shows an exclusive retryable error without empty state or pagination', async () => {
    server.use(
      summaryHandler(),
      networksHandler(),
      http.get('/api/v1/broadcast/dab/sites', () =>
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
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeInTheDocument()
    expect(
      screen.queryByText(/worker nie uruchomił się jeszcze/i),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
    expect(screen.queryByTestId('dab-site-row')).not.toBeInTheDocument()
  })

  it('reports secondary summary and network failures while keeping sites visible', async () => {
    server.use(
      http.get('/api/v1/broadcast/dab/summary', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'boom' } },
          { status: 500 },
        ),
      ),
      http.get('/api/v1/broadcast/dab/networks', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'boom' } },
          { status: 500 },
        ),
      ),
      sitesHandler(() => [makeSite()]),
    )

    renderSection()

    expect(await screen.findByTestId('dab-site-row')).toBeInTheDocument()
    const alerts = await screen.findAllByRole('alert')
    expect(
      alerts.some((alert) =>
        alert.textContent?.includes(
          'Nie udało się pobrać listy sieci DAB+. Filtr sieci może być niepełny.',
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
      http.get('/api/v1/broadcast/dab/sites', ({ request }) => {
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
      '/open-data/dab?q=RTCN&voivodeship=MAZOWIECKIE&network=dab%3Amuxr3&page=2',
    )

    expect(
      await screen.findByRole('searchbox', { name: 'Szukaj stacji DAB+' }),
    ).toHaveValue('RTCN')
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()
    await waitFor(() => {
      const url = listRequests.at(-1)
      expect(url?.searchParams.get('q')).toBe('RTCN')
      expect(url?.searchParams.get('voivodeship')).toBe('MAZOWIECKIE')
      expect(url?.searchParams.get('network')).toBe('dab:muxr3')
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
        '?q=RTCN&voivodeship=MAZOWIECKIE&network=dab%3Amuxr3&page=2',
      )
    })
    expect(
      await screen.findByRole('searchbox', { name: 'Szukaj stacji DAB+' }),
    ).toHaveValue('RTCN')
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()
  })

  it('keeps the search draft while typing and commits after debounce', async () => {
    server.use(summaryHandler(), networksHandler(), sitesHandler(() => [makeSite()]))
    const { router } = renderSection()

    await screen.findByTestId('dab-site-row')
    const searchbox = screen.getByRole('searchbox', {
      name: 'Szukaj stacji DAB+',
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
      http.get('/api/v1/broadcast/dab/sites', async () => {
        await pending
        return HttpResponse.json(page([makeSite()]))
      }),
    )

    renderSection()

    expect(await screen.findByTestId('open-data-dab')).toBeInTheDocument()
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
    expect(await screen.findByTestId('dab-site-row')).toBeInTheDocument()
  })

  it('wraps long site identifiers and renders mobile cards', async () => {
    installMobileMatchMedia()
    const longId = `DAB-${'x'.repeat(180)}`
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
