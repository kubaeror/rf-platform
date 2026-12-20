import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import { RoutingSection } from './RoutingSection'
import {
  RPKI_STATUS_NOTE,
  ROUTING_ATTRIBUTION,
  ROUTING_LOGICAL_NOTICE,
  ROUTING_PENDING_NOTE,
} from './network'
import {
  makeAsnSummary,
  makePage,
  makePeeringEdge,
  makePrefix,
  makeRoutingAnalytics,
} from './testFixtures'
import type {
  NetworkAsnSummary,
  NetworkPeeringEdgeSummary,
  NetworkPrefixSummary,
} from '@/types/api'

const requests = {
  asns: [] as URL[],
  prefixes: [] as URL[],
  peering: [] as URL[],
  analytics: [] as URL[],
}

function LocationProbe() {
  const location = useLocation()
  return <output data-testid="routing-location">{location.search}</output>
}

function asnFixtures(): NetworkAsnSummary[] {
  return [
    makeAsnSummary(),
    makeAsnSummary({
      id: 2,
      asn: 64501,
      name: 'Test Peer',
      country_code: 'DE',
      operator_id: null,
      operator_name: null,
      ixp_count: 0,
      city_count: 0,
      prefix_count_v4: 0,
      prefix_count_v6: 0,
      sources: ['ROUTEVIEWS'],
      observed_at: '2026-12-11',
    }),
  ]
}

function prefixFixtures(): NetworkPrefixSummary[] {
  return [
    makePrefix(),
    makePrefix({
      prefix: '2001:db8::/32',
      af: 6,
    }),
  ]
}

function peeringFixtures(): NetworkPeeringEdgeSummary[] {
  return [
    makePeeringEdge(),
    makePeeringEdge({
      from_asn: 64501,
      from_name: 'Test Peer',
      to_asn: 64500,
      to_name: 'Test AS',
      relationship: 'PEER',
      collectors_count: 2,
      observed_at: '2026-12-11',
    }),
    makePeeringEdge({
      collectors_count: 1,
      relationship: 'DOWNSTREAM',
    }),
  ]
}

function routingHandlers() {
  return [
    http.get('/api/infra/v1/network/asns', ({ request }) => {
      const url = new URL(request.url)
      requests.asns.push(url)
      const country = url.searchParams.get('country')
      const q = url.searchParams.get('q')?.toLowerCase()
      const relationship = url.searchParams.get('relationship')
      const items = asnFixtures().filter((asn) => {
        if (country && asn.country_code !== country) return false
        if (
          q &&
          !`${asn.name} AS${asn.asn}`.toLowerCase().includes(q)
        ) {
          return false
        }
        if (
          relationship &&
          !peeringFixtures().some(
            (edge) =>
              edge.relationship === relationship &&
              (edge.from_asn === asn.asn || edge.to_asn === asn.asn),
          )
        ) {
          return false
        }
        return true
      })
      return HttpResponse.json({
        ...makePage(
          items,
          items.length,
          Number(url.searchParams.get('offset') ?? 0),
        ),
        logical_notice: ROUTING_LOGICAL_NOTICE,
      })
    }),
    http.get('/api/infra/v1/network/prefixes', ({ request }) => {
      const url = new URL(request.url)
      requests.prefixes.push(url)
      const prefix = url.searchParams.get('prefix')
      const originAsn = url.searchParams.get('origin_asn')
      const items = prefixFixtures().filter((item) => {
        if (prefix && item.prefix !== prefix) return false
        if (originAsn && String(item.origin_asn) !== originAsn) return false
        return true
      })
      return HttpResponse.json({
        ...makePage(items),
        logical_notice: ROUTING_LOGICAL_NOTICE,
      })
    }),
    http.get('/api/infra/v1/network/peering', ({ request }) => {
      const url = new URL(request.url)
      requests.peering.push(url)
      const asn = url.searchParams.get('asn')
      const relationship = url.searchParams.get('relationship')
      const items = peeringFixtures().filter((edge) => {
        if (
          asn &&
          String(edge.from_asn) !== asn &&
          String(edge.to_asn) !== asn
        ) {
          return false
        }
        if (relationship && edge.relationship !== relationship) return false
        return true
      })
      return HttpResponse.json({
        ...makePage(items),
        logical_notice: ROUTING_LOGICAL_NOTICE,
      })
    }),
    http.get('/api/v1/analytics/network/routing', ({ request }) => {
      const url = new URL(request.url)
      requests.analytics.push(url)
      return HttpResponse.json(makeRoutingAnalytics())
    }),
  ]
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
  requests.asns.length = 0
  requests.prefixes.length = 0
  requests.peering.length = 0
  requests.analytics.length = 0
  server.use(...routingHandlers())
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

describe('RoutingSection', () => {
  it('renders notices, KPIs, ASN and peering tables, prefixes and sources without raw fields', async () => {
    const rawAsns = asnFixtures().map((row) => ({
      ...row,
      raw: 'secret-raw-as-path',
      peer_ip: '198.51.100.77',
      as_path: '64500 64501',
    }))
    server.use(
      http.get('/api/infra/v1/network/asns', ({ request }) => {
        requests.asns.push(new URL(request.url))
        return HttpResponse.json({
          ...makePage(rawAsns),
          logical_notice: ROUTING_LOGICAL_NOTICE,
        })
      }),
    )

    renderWithProviders(
      <>
        <RoutingSection />
        <LocationProbe />
      </>,
      { route: '/network?tab=routing' },
    )

    expect(
      await screen.findByRole('heading', { level: 2, name: 'ASN i routing' }),
    ).toBeInTheDocument()
    const asnRows = await screen.findAllByTestId('network-asn-row')
    expect(await screen.findByText(ROUTING_PENDING_NOTE)).toBeInTheDocument()
    expect(screen.getByText(ROUTING_LOGICAL_NOTICE)).toBeInTheDocument()
    expect(screen.getByText(ROUTING_ATTRIBUTION)).toBeInTheDocument()
    expect(screen.getByText(RPKI_STATUS_NOTE)).toBeInTheDocument()

    expect(
      screen.getByTestId('network-routing-kpi-asns'),
    ).toHaveTextContent('2')
    expect(
      screen.getByTestId('network-routing-kpi-prefixes-v4'),
    ).toHaveTextContent('1')
    expect(
      screen.getByTestId('network-routing-kpi-prefixes-v6'),
    ).toHaveTextContent('1')
    expect(
      screen.getByTestId('network-routing-kpi-edges'),
    ).toHaveTextContent('2')
    expect(
      screen.getByTestId('network-routing-kpi-observations'),
    ).toHaveTextContent('2')

    expect(asnRows).toHaveLength(2)
    expect(within(asnRows[0]!).getByText('AS64500')).toBeInTheDocument()
    expect(within(asnRows[0]!).getByText('Test AS')).toBeInTheDocument()
    expect(within(asnRows[0]!).getByText('RouteViews')).toBeInTheDocument()
    expect(
      within(asnRows[0]!).getByRole('link', { name: 'Obecność IXP' }),
    ).toBeInTheDocument()
    expect(
      within(asnRows[0]!).getByRole('button', { name: 'Szczegóły' }),
    ).toBeInTheDocument()
    expect(within(asnRows[1]!).getByText('AS64501')).toBeInTheDocument()
    expect(within(asnRows[1]!).getByText('Test Peer')).toBeInTheDocument()
    expect(within(asnRows[1]!).getAllByText('Brak danych').length).toBeGreaterThan(0)

    const peeringRows = screen.getAllByTestId('network-routing-peering-row')
    expect(peeringRows).toHaveLength(3)
    expect(within(peeringRows[0]!).getByText('Upstream')).toBeInTheDocument()
    expect(within(peeringRows[0]!).getByText('AS64500')).toBeInTheDocument()
    expect(within(peeringRows[0]!).getByText('AS64501')).toBeInTheDocument()
    expect(within(peeringRows[0]!).getByText('5')).toBeInTheDocument()
    expect(within(peeringRows[1]!).getByText('Peer')).toBeInTheDocument()
    expect(within(peeringRows[2]!).getByText('Downstream')).toBeInTheDocument()
    expect(screen.queryByText('UPSTREAM')).not.toBeInTheDocument()
    expect(screen.queryByText('PEER')).not.toBeInTheDocument()
    expect(screen.queryByText('DOWNSTREAM')).not.toBeInTheDocument()

    expect(
      within(
        screen.getByRole('table', {
          name: 'Prefiksy — logiczna topologia BGP',
        }),
      ).getByRole('columnheader', { name: 'ASN źródłowy' }),
    ).toBeInTheDocument()

    const prefixRows = screen.getAllByTestId('network-routing-prefix-row')
    expect(prefixRows).toHaveLength(2)
    expect(
      within(prefixRows[0]!).getByText('198.51.100.0/24'),
    ).toBeInTheDocument()
    expect(within(prefixRows[0]!).getByText('IPv4')).toBeInTheDocument()
    expect(within(prefixRows[0]!).getByText('Nieznany')).toBeInTheDocument()
    expect(
      within(prefixRows[1]!).getByText('2001:db8::/32'),
    ).toBeInTheDocument()
    expect(within(prefixRows[1]!).getByText('IPv6')).toBeInTheDocument()

    const sourceRows = screen.getAllByTestId('network-routing-source-row')
    expect(sourceRows).toHaveLength(3)
    expect(
      within(sourceRows[0]!).getByText('RouteViews BGP observations'),
    ).toBeInTheDocument()
    expect(within(sourceRows[0]!).getByText('Aktywne')).toBeInTheDocument()
    const ripeRis = sourceRows.find((row) =>
      row.textContent?.includes('RIPE NCC Routing Information Service'),
    )
    expect(ripeRis).toBeDefined()
    expect(within(ripeRis!).getByText('Oczekuje na zgodę')).toBeInTheDocument()
    expect(within(ripeRis!).getByText('Brak danych')).toBeInTheDocument()
    const ripestat = sourceRows.find((row) =>
      row.textContent?.includes('RIPE NCC RIPEstat'),
    )
    expect(ripestat).toBeDefined()
    expect(within(ripestat!).getByText('Oczekuje na zgodę')).toBeInTheDocument()

    expect(document.body.textContent).not.toContain('secret-raw-as-path')
    expect(document.body.textContent).not.toContain('198.51.100.77')
    expect(document.body.textContent).not.toContain('64500 64501')
    expect(requests.asns[0]?.searchParams.get('limit')).toBe('50')
    expect(requests.asns[0]?.searchParams.get('offset')).toBe('0')
    expect(requests.prefixes[0]?.searchParams.get('limit')).toBe('50')
    expect(requests.peering[0]?.searchParams.get('limit')).toBe('50')
  })

  it('writes country, search, relationship, prefix and ASN filters to the URL and API', async () => {
    const user = userEvent.setup()
    renderWithProviders(
      <>
        <RoutingSection />
        <LocationProbe />
      </>,
      { route: '/network?tab=routing' },
    )
    await screen.findAllByTestId('network-asn-row')

    await user.type(screen.getByLabelText('Kraj (ISO2)'), 'pl')
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('routing-location').textContent ?? '',
      )
      expect(params.get('routing_country')).toBe('PL')
      expect(requests.asns.at(-1)?.searchParams.get('country')).toBe('PL')
      expect(requests.analytics.at(-1)?.searchParams.get('country')).toBe('PL')
      expect(requests.prefixes.at(-1)?.searchParams.get('country')).toBe('PL')
    })

    await user.type(
      screen.getByRole('searchbox', { name: 'Szukaj ASN' }),
      'Test',
    )
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('routing-location').textContent ?? '',
      )
      expect(params.get('q')).toBe('Test')
      expect(requests.asns.at(-1)?.searchParams.get('q')).toBe('Test')
    })

    await selectOption(user, 'Filtr relacji', 'Peer')
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('routing-location').textContent ?? '',
      )
      expect(params.get('relationship')).toBe('PEER')
      expect(requests.asns.at(-1)?.searchParams.get('relationship')).toBe(
        'PEER',
      )
      expect(requests.peering.at(-1)?.searchParams.get('relationship')).toBe(
        'PEER',
      )
    })
    await waitFor(() =>
      expect(screen.getAllByTestId('network-routing-peering-row')).toHaveLength(
        1,
      ),
    )
    expect(screen.getByTestId('network-routing-peering-row')).toHaveTextContent(
      'Peer',
    )

    await user.type(screen.getByLabelText('Prefiks'), '198.51.100.0/24')
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('routing-location').textContent ?? '',
      )
      expect(params.get('prefix')).toBe('198.51.100.0/24')
      expect(requests.prefixes.at(-1)?.searchParams.get('prefix')).toBe(
        '198.51.100.0/24',
      )
    })
    await waitFor(() =>
      expect(screen.getAllByTestId('network-routing-prefix-row')).toHaveLength(
        1,
      ),
    )

    await user.type(screen.getByLabelText('ASN'), '64500')
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('routing-location').textContent ?? '',
      )
      expect(params.get('asn')).toBe('64500')
      expect(requests.peering.at(-1)?.searchParams.get('asn')).toBe('64500')
      expect(requests.prefixes.at(-1)?.searchParams.get('origin_asn')).toBe(
        '64500',
      )
    })

    await user.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('routing-location').textContent ?? '',
      )
      expect(params.get('routing_country')).toBeNull()
      expect(params.get('q')).toBeNull()
      expect(params.get('relationship')).toBeNull()
      expect(params.get('prefix')).toBeNull()
      expect(params.get('asn')).toBeNull()
      expect(params.get('tab')).toBe('routing')
    })
  })

  it('paginates the ASN table and keeps the page in the URL', async () => {
    const user = userEvent.setup()
    server.use(
      http.get('/api/infra/v1/network/asns', ({ request }) => {
        const url = new URL(request.url)
        requests.asns.push(url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        return HttpResponse.json({
          ...makePage(
            [
              makeAsnSummary({
                asn: offset === 0 ? 64500 : 64501,
                name: offset === 0 ? 'Test AS' : 'Test Peer',
              }),
            ],
            120,
            offset,
          ),
          logical_notice: ROUTING_LOGICAL_NOTICE,
        })
      }),
    )
    renderWithProviders(
      <>
        <RoutingSection />
        <LocationProbe />
      </>,
      { route: '/network?tab=routing' },
    )
    await screen.findByText('Strona 1 z 3')
    await user.click(screen.getByRole('button', { name: 'Następna strona' }))
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('routing-location').textContent ?? '',
      )
      expect(params.get('page')).toBe('2')
      expect(requests.asns.at(-1)?.searchParams.get('offset')).toBe('50')
    })
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()
  })

  it('shows loading, gated empty and error/retry states in Polish', async () => {
    let release: (() => void) | undefined
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    server.use(
      http.get('/api/v1/analytics/network/routing', async ({ request }) => {
        requests.analytics.push(new URL(request.url))
        await pending
        return HttpResponse.json(makeRoutingAnalytics({ gated: true }))
      }),
    )
    const { unmount } = renderWithProviders(<RoutingSection />, {
      route: '/network?tab=routing',
    })
    expect(
      await screen.findByRole('status', { name: 'Ładowanie…' }),
    ).toBeInTheDocument()
    release?.()
    expect(
      await screen.findByText('Dane routingu ASN są niedostępne'),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('network-routing-kpi-asns')).not.toBeInTheDocument()
    unmount()

    const user = userEvent.setup()
    let calls = 0
    server.use(
      http.get('/api/v1/analytics/network/routing', ({ request }) => {
        requests.analytics.push(new URL(request.url))
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw routing failure' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeRoutingAnalytics())
      }),
    )
    renderWithProviders(<RoutingSection />, {
      route: '/network?tab=routing',
    })
    const alert = await screen.findByRole('alert')
    expect(alert).not.toHaveTextContent('raw routing failure')
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    expect(
      await screen.findByTestId('network-routing-kpi-asns'),
    ).toHaveTextContent('2')
  })

  it('shows empty states when filters match no rows and uses mobile cards', async () => {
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
    server.use(
      http.get('/api/infra/v1/network/asns', () =>
        HttpResponse.json({
          ...makePage([], 0),
          logical_notice: ROUTING_LOGICAL_NOTICE,
        }),
      ),
      http.get('/api/infra/v1/network/peering', () =>
        HttpResponse.json({
          ...makePage([], 0),
          logical_notice: ROUTING_LOGICAL_NOTICE,
        }),
      ),
      http.get('/api/infra/v1/network/prefixes', () =>
        HttpResponse.json({
          ...makePage([], 0),
          logical_notice: ROUTING_LOGICAL_NOTICE,
        }),
      ),
    )
    renderWithProviders(<RoutingSection />, {
      route: '/network?tab=routing',
    })
    expect(
      await screen.findByText('Brak ASN w wybranych filtrach.'),
    ).toBeInTheDocument()
    expect(
      screen.getByText('Brak połączeń peeringowych w wybranych filtrach.'),
    ).toBeInTheDocument()
    expect(
      screen.getByText('Brak prefiksów w wybranych filtrach.'),
    ).toBeInTheDocument()
    expect(
      screen.queryByTestId('network-asn-row'),
    ).not.toBeInTheDocument()
  })
})
