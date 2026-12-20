import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import { formatDateTime } from '@/lib/format'
import type { AtlasProbe, InfraSource } from '@/types/api'

import {
  ATLAS_APPROXIMATE_NOTE,
  ATLAS_ATTRIBUTION,
  ATLAS_PEERINGDB_SECTION_NOTE,
} from './atlas'
import { AtlasPage } from './AtlasPage'

const requests = {
  sources: [] as URL[],
  probes: [] as URL[],
}

const atlasSource: InfraSource = {
  key: 'RIPE_ATLAS',
  name: 'RIPE Atlas probes',
  license: 'RIPE Atlas Service Terms v3.5',
  attribution: ATLAS_ATTRIBUTION,
  terms_url:
    'https://www.ripe.net/about-us/legal/ripe-atlas-service-terms-and-conditions/',
  enabled: true,
  license_status: 'approved',
  data_freshness: 'DAILY',
  last_success_at: '2026-12-05T03:00:00Z',
  last_attempt_at: '2026-12-05T03:00:00Z',
  stale: false,
  record_count: 831,
  data_available: true,
}

const peeringdbSource: InfraSource = {
  key: 'PEERINGDB',
  name: 'PeeringDB infrastructure (pending permission)',
  license: 'PeeringDB AUP',
  attribution: 'PeeringDB',
  terms_url: 'https://www.peeringdb.com/aup',
  enabled: false,
  license_status: 'pending',
  data_freshness: 'DAILY',
  last_success_at: null,
  last_attempt_at: null,
  stale: true,
  record_count: 0,
  data_available: false,
}

function makeProbe(overrides: Partial<AtlasProbe> = {}): AtlasProbe {
  return {
    id: 1001,
    status: 'Connected',
    status_id: 1,
    country_code: 'PL',
    asn: 5617,
    asn_v4: 5617,
    asn_v6: null,
    is_anchor: true,
    is_public: true,
    tags: ['Anchor', 'IPv4'],
    prefix_v4: '192.0.2.0/24',
    prefix_v6: null,
    first_connected: '2015-01-01T00:00:00Z',
    last_connected: '2026-12-01T00:00:00Z',
    total_uptime: 100_000,
    lat: 52.2297,
    lon: 21.0122,
    precision: 'obfuscated',
    source: 'RIPE_ATLAS',
    license: 'RIPE Atlas Service Terms v3.5',
    attribution: ATLAS_ATTRIBUTION,
    external_url: 'https://atlas.ripe.net/probes/1001/',
    geometry: { type: 'Point', coordinates: [21.0122, 52.2297] },
    bbox: [21.0122, 52.2297, 21.0122, 52.2297],
    ...overrides,
  }
}

function page<T>(items: T[], total = items.length) {
  return { items, total, limit: 50, offset: 0 }
}

function sourcesHandler(
  sources: InfraSource[] = [atlasSource, peeringdbSource],
) {
  return http.get('/api/infra/v1/sources', ({ request }) => {
    requests.sources.push(new URL(request.url))
    return HttpResponse.json({ sources })
  })
}

function probesHandler(getItems: () => AtlasProbe[] = () => [makeProbe()]) {
  return http.get('/api/infra/v1/probes', ({ request }) => {
    const url = new URL(request.url)
    requests.probes.push(url)
    return HttpResponse.json(page(getItems(), 831))
  })
}

function renderPage() {
  return renderWithProviders(<AtlasPage />)
}

function renderSection(route = '/open-data/atlas') {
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

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  requests.sources.length = 0
  requests.probes.length = 0
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

describe('AtlasPage', () => {
  it('renders the source attribution, probe table and pending PeeringDB note', async () => {
    server.use(sourcesHandler(), probesHandler())

    renderPage()

    expect(await screen.findByTestId('atlas-probes-table')).toBeInTheDocument()
    expect(screen.getByText('1001')).toBeInTheDocument()
    expect(screen.getByText('Połączony')).toBeInTheDocument()
    expect(screen.getByText('5617')).toBeInTheDocument()
    expect(screen.getByText('Publiczny')).toBeInTheDocument()
    expect(screen.getAllByText('Tak').length).toBeGreaterThanOrEqual(2)
    const row = screen.getByTestId('atlas-probe-row')
    expect(within(row).getByText('Kotwica')).toBeInTheDocument()
    expect(within(row).getByText('IPv4')).toBeInTheDocument()
    expect(within(row).queryByText('Anchor')).not.toBeInTheDocument()
    expect(
      screen.getAllByText(formatDateTime('2015-01-01T00:00:00Z')).length,
    ).toBeGreaterThan(0)
    expect(screen.getByText('52.23, 21.01 · PL')).toBeInTheDocument()

    expect(screen.getByTestId('atlas-attribution')).toHaveTextContent(
      ATLAS_ATTRIBUTION,
    )
    expect(screen.getByTestId('atlas-attribution')).toHaveTextContent(
      'RIPE Atlas, RIPE NCC',
    )
    expect(screen.getByTestId('atlas-approximate-note')).toHaveTextContent(
      ATLAS_APPROXIMATE_NOTE,
    )
    expect(screen.getByTestId('atlas-approximate-note')).toHaveTextContent(
      'Lokalizacja przybliżona',
    )
    expect(screen.getByTestId('atlas-pending-sources')).toHaveTextContent(
      ATLAS_PEERINGDB_SECTION_NOTE,
    )
    expect(
      screen.getByTestId('atlas-pending-sources'),
    ).not.toHaveTextContent(/oczekuje na zgodę/i)
    expect(
      within(screen.getByTestId('atlas-pending-sources')).getByRole('link', {
        name: 'Sieć i miasta',
      }),
    ).toHaveAttribute('href', '/network')
    expect(screen.getByTestId('atlas-sources-summary')).toHaveTextContent(
      '831',
    )
    expect(screen.getByTestId('atlas-sources-summary')).toHaveTextContent(
      'RIPE Atlas',
    )

    expect(requests.sources).toHaveLength(1)
    expect(requests.probes).toHaveLength(1)
    const params = requests.probes[0]?.searchParams
    expect(params?.get('status')).toBe('connected')
    expect(params?.get('country')).toBe('PL')
    expect(params?.get('limit')).toBe('50')
    expect(params?.get('offset')).toBe('0')
  })

  it('sends the selected status filter and resets the offset', async () => {
    const user = userEvent.setup()
    server.use(sourcesHandler(), probesHandler())

    renderPage()
    await screen.findByTestId('atlas-probes-table')

    await selectOption(
      user,
      'Filtr statusu próbnika RIPE Atlas',
      'Wszystkie statusy',
    )

    await waitFor(() => {
      expect(requests.probes.at(-1)?.searchParams.get('status')).toBe('all')
      expect(requests.probes.at(-1)?.searchParams.get('offset')).toBe('0')
    })
  })

  it('sends a debounced search query', async () => {
    const user = userEvent.setup()
    server.use(sourcesHandler(), probesHandler())

    renderPage()
    await screen.findByTestId('atlas-probes-table')

    await user.type(
      screen.getByRole('searchbox', {
        name: 'Szukaj próbnika RIPE Atlas',
      }),
      '1001',
    )

    await waitFor(() => {
      expect(requests.probes.at(-1)?.searchParams.get('q')).toBe('1001')
      expect(requests.probes.at(-1)?.searchParams.get('offset')).toBe('0')
    })
  })

  it('pages through a large probe list with offset pagination', async () => {
    const user = userEvent.setup()
    server.use(
      sourcesHandler(),
      http.get('/api/infra/v1/probes', ({ request }) => {
        const url = new URL(request.url)
        requests.probes.push(url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        return HttpResponse.json({
          items: offset === 0 ? [makeProbe()] : [makeProbe({ id: 1051 })],
          total: 120,
          limit: 50,
          offset,
        })
      }),
    )

    renderPage()
    await screen.findByTestId('atlas-probes-table')

    expect(screen.getByText('Strona 1 z 3')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Następna strona' }))

    await waitFor(() => {
      expect(requests.probes.at(-1)?.searchParams.get('offset')).toBe('50')
    })
    expect(await screen.findByText('1051')).toBeInTheDocument()
  })

  it('keeps a probe without geometry in the list and shows only its country', async () => {
    server.use(
      sourcesHandler(),
      probesHandler(() => [
        makeProbe({
          id: 2002,
          lat: null,
          lon: null,
          geometry: null,
          bbox: null,
        }),
      ]),
    )

    renderPage()

    expect(await screen.findByText('2002')).toBeInTheDocument()
    expect(screen.getByText('PL')).toBeInTheDocument()
    expect(screen.queryByText(/NaN/)).not.toBeInTheDocument()
    expect(screen.queryByText(/null/)).not.toBeInTheDocument()
  })

  it('keeps the probe table and fallback attribution when the sources request fails', async () => {
    server.use(
      http.get(
        '/api/infra/v1/sources',
        () => new HttpResponse('boom', { status: 500 }),
      ),
      probesHandler(),
    )

    renderPage()

    expect(await screen.findByTestId('atlas-probes-table')).toBeInTheDocument()
    expect(screen.getByText('1001')).toBeInTheDocument()
    expect(
      await screen.findByText(
        /Nie udało się pobrać katalogu źródeł infrastruktury/,
      ),
    ).toBeInTheDocument()
    expect(screen.getByTestId('atlas-attribution')).toHaveTextContent(
      'RIPE Atlas, RIPE NCC',
    )
    expect(screen.queryByTestId('atlas-sources-summary')).not.toBeInTheDocument()
  })

  it('does not mark an unsynced source as current', async () => {
    server.use(
      sourcesHandler([
        {
          ...atlasSource,
          stale: false,
          last_success_at: null,
          data_available: true,
        },
        peeringdbSource,
      ]),
      probesHandler(),
    )

    renderPage()

    const summary = await screen.findByTestId('atlas-sources-summary')
    expect(summary).toHaveTextContent('Brak synchronizacji')
    expect(summary).not.toHaveTextContent('Dane aktualne')
  })

  it('does not mark a source without available data as current', async () => {
    server.use(
      sourcesHandler([
        {
          ...atlasSource,
          stale: false,
          data_available: false,
        },
        peeringdbSource,
      ]),
      probesHandler(),
    )

    renderPage()

    const summary = await screen.findByTestId('atlas-sources-summary')
    expect(summary).toHaveTextContent('Dane nieaktualne')
    expect(summary).not.toHaveTextContent('Dane aktualne')
  })

  it('shows a retry state when the probe request fails', async () => {
    server.use(
      sourcesHandler(),
      http.get(
        '/api/infra/v1/probes',
        () => new HttpResponse('boom', { status: 500 }),
      ),
    )

    renderPage()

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
    expect(screen.queryByTestId('atlas-probes-table')).not.toBeInTheDocument()
    expect(screen.getByTestId('atlas-attribution')).toHaveTextContent(
      ATLAS_ATTRIBUTION,
    )
  })

  it('restores status, search and page from the URL and follows back navigation', async () => {
    const user = userEvent.setup()
    server.use(
      sourcesHandler(),
      http.get('/api/infra/v1/probes', ({ request }) => {
        const url = new URL(request.url)
        requests.probes.push(url)
        return HttpResponse.json({
          items: [makeProbe()],
          total: 120,
          limit: 50,
          offset: Number(url.searchParams.get('offset') ?? 0),
        })
      }),
    )
    const { router } = renderSection(
      '/open-data/atlas?status=all&q=1001&page=2',
    )

    expect(
      await screen.findByRole('searchbox', {
        name: 'Szukaj próbnika RIPE Atlas',
      }),
    ).toHaveValue('1001')
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()
    await waitFor(() => {
      const url = requests.probes.at(-1)
      expect(url?.searchParams.get('status')).toBe('all')
      expect(url?.searchParams.get('country')).toBe('PL')
      expect(url?.searchParams.get('q')).toBe('1001')
      expect(url?.searchParams.get('offset')).toBe('50')
    })

    await user.click(
      screen.getByRole('button', { name: 'Wyczyść filtry' }),
    )
    await waitFor(() => {
      expect(router.state.location.search).toBe('')
      const url = requests.probes.at(-1)
      expect(url?.searchParams.get('status')).toBe('connected')
      expect(url?.searchParams.get('q')).toBeNull()
      expect(url?.searchParams.get('offset')).toBe('0')
    })

    await act(async () => {
      await router.navigate(-1)
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?status=all&q=1001&page=2',
      )
    })
    expect(
      await screen.findByRole('searchbox', {
        name: 'Szukaj próbnika RIPE Atlas',
      }),
    ).toHaveValue('1001')
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()
  })

  it('keeps the search draft while typing and commits after debounce', async () => {
    server.use(sourcesHandler(), probesHandler())
    const { router } = renderSection()

    await screen.findByTestId('atlas-probes-table')
    const searchbox = screen.getByRole('searchbox', {
      name: 'Szukaj próbnika RIPE Atlas',
    })
    const requestCount = requests.probes.length

    fireEvent.change(searchbox, { target: { value: '1001 ' } })

    expect(searchbox).toHaveValue('1001 ')
    expect(router.state.location.search).toBe('')
    expect(requests.probes.length).toBe(requestCount)

    await waitFor(() => {
      expect(router.state.location.search).toBe('?q=1001')
    })
    expect(searchbox).toHaveValue('1001 ')
    await waitFor(() => {
      expect(requests.probes.at(-1)?.searchParams.get('q')).toBe('1001')
    })
  })

  it('shows a loading state instead of a blank list while data is pending', async () => {
    let resolveRequest: (() => void) | undefined
    const pending = new Promise<void>((resolve) => {
      resolveRequest = resolve
    })
    server.use(
      sourcesHandler(),
      http.get('/api/infra/v1/probes', async () => {
        await pending
        return HttpResponse.json(page([makeProbe()], 1))
      }),
    )

    renderSection()

    expect(await screen.findByTestId('open-data-atlas')).toBeInTheDocument()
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
    expect(await screen.findByTestId('atlas-probes-table')).toBeInTheDocument()
  })

  it('wraps long probe tags and renders mobile cards', async () => {
    installMobileMatchMedia()
    const longTag = `tag-${'x'.repeat(180)}`
    server.use(
      sourcesHandler(),
      probesHandler(() => [makeProbe({ tags: [longTag] })]),
    )

    renderSection()

    expect(await screen.findByText(longTag)).toHaveClass('break-all')
    expect(
      document.querySelector('[data-slot="data-table-cards"]'),
    ).not.toBeNull()
    expect(screen.queryByRole('table')).not.toBeInTheDocument()
  })
})
