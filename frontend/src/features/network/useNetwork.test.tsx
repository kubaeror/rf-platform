import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, renderHook, waitFor } from '@testing-library/react'
import { HttpResponse, http } from 'msw'
import type { ReactNode } from 'react'
import { describe, expect, it } from 'vitest'

import { server } from '@/test/msw'

import {
  useCityConnectivity,
  useNetworkAnalytics,
  useNetworkAsn,
  useNetworkAsns,
  useNetworkBackboneAnalytics,
  useCreateNetworkWatchlist,
  useDeleteNetworkWatchlist,
  useNetworkBandwidth,
  useNetworkChanges,
  useNetworkCities,
  useNetworkCity,
  useNetworkCoverage,
  useNetworkCoverageAnalytics,
  useNetworkCoveragePacks,
  useNetworkFacilities,
  useNetworkFacility,
  useNetworkGraphPaths,
  useNetworkIxpTraffic,
  useNetworkIxps,
  useNetworkLandings,
  useNetworkOutageAnalytics,
  useNetworkOutages,
  useNetworkPeering,
  useNetworkPrefixes,
  useNetworkRoute,
  useNetworkRoutes,
  useNetworkResilience,
  useNetworkRoutingAnalytics,
  useNetworkSources,
  useNetworkTrends,
  useNetworkWatchdogs,
  useNetworkWatchlist,
} from './useNetwork'
import type { NetworkResilienceParams } from './useNetwork'
import {
  GEONAMES_SOURCE,
  makeAnalytics,
  makeAsnDetail,
  makeAsnSummary,
  makeBackboneAnalytics,
  makeBandwidthAnalytics,
  makeChangeEvent,
  makeChangePage,
  makeCityConnectivity,
  makeCityDetail,
  makeCitySummary,
  makeCoverageAnalytics,
  makeCoveragePacks,
  makeCoverageUnit,
  makeFacility,
  makeFacilityDetail,
  makeIxp,
  makeIxpTrafficResponse,
  makeLanding,
  makeNetworkPath,
  makeOutageAnalytics,
  makeOutageEvent,
  makePage,
  makePeeringEdge,
  makePathSearchResponse,
  makePrefix,
  makeResilienceResponse,
  makeRoute,
  makeRouteDetail,
  makeRoutingAnalytics,
  makeTrendsResponse,
  makeTrendSeries,
  makeWatchdogSummary,
  makeWatchlistItem,
} from './testFixtures'

function createClient() {
  return new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })
}

function wrapperFor(client: QueryClient) {
  return function Wrapper({ children }: { children: ReactNode }) {
    return (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    )
  }
}

describe('network query hooks', () => {
  it('fetches sources with the network sources query key', async () => {
    const client = createClient()
    const requests: URL[] = []
    server.use(
      http.get('/api/infra/v1/network/sources', ({ request }) => {
        requests.push(new URL(request.url))
        return HttpResponse.json({
          generated_at: '2026-12-01T03:00:00Z',
          sources: [GEONAMES_SOURCE],
        })
      }),
    )

    const { result } = renderHook(() => useNetworkSources(), {
      wrapper: wrapperFor(client),
    })

    await waitFor(() => expect(result.current.data).toBeDefined())
    expect(result.current.data?.sources[0]?.key).toBe('GEONAMES')
    expect(requests).toHaveLength(1)
    expect(
      client.getQueryCache().find({ queryKey: ['network', 'sources'] }),
    ).toBeDefined()
  })

  it('fetches paginated cities with filters and keeps previous data while paging', async () => {
    const client = createClient()
    const requests: URL[] = []
    let releaseSecond: (() => void) | undefined
    const second = new Promise<void>((resolve) => {
      releaseSecond = resolve
    })
    server.use(
      http.get('/api/infra/v1/network/cities', async ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)
        if (url.searchParams.get('offset') === '50') {
          await second
        }
        const offset = Number(url.searchParams.get('offset') ?? 0)
        return HttpResponse.json(
          makePage(
            [makeCitySummary({ id: offset === 0 ? 1 : 2 })],
            120,
            offset,
          ),
        )
      }),
    )
    const params = {
      country: 'PL',
      q: 'Warszawa',
      traffic_class: '1-5Gbps',
      limit: 50,
      offset: 0,
    }

    const { result, rerender } = renderHook(
      ({ value }) => useNetworkCities(value),
      {
        initialProps: { value: params },
        wrapper: wrapperFor(client),
      },
    )

    await waitFor(() => expect(result.current.data?.items[0]?.id).toBe(1))
    const first = requests[0]
    expect(first?.searchParams.get('country')).toBe('PL')
    expect(first?.searchParams.get('q')).toBe('Warszawa')
    expect(first?.searchParams.get('traffic_class')).toBe('1-5Gbps')
    expect(first?.searchParams.get('limit')).toBe('50')
    expect(first?.searchParams.get('offset')).toBe('0')
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'cities', params],
      }),
    ).toBeDefined()

    rerender({ value: { ...params, offset: 50 } })
    await waitFor(() => expect(result.current.isPlaceholderData).toBe(true))
    expect(result.current.data?.items[0]?.id).toBe(1)
    releaseSecond?.()
    await waitFor(() => expect(result.current.data?.items[0]?.id).toBe(2))
  })

  it('fetches one city detail with the city query key', async () => {
    const client = createClient()
    const requests: string[] = []
    server.use(
      http.get('/api/infra/v1/network/cities/:id', ({ params }) => {
        requests.push(String(params.id))
        return HttpResponse.json(makeCityDetail())
      }),
    )

    const { result } = renderHook(() => useNetworkCity(7), {
      wrapper: wrapperFor(client),
    })

    await waitFor(() => expect(result.current.data).toBeDefined())
    expect(requests).toEqual(['7'])
    expect(result.current.data?.city.name).toBe('Warszawa')
    expect(
      client.getQueryCache().find({ queryKey: ['network', 'city', 7] }),
    ).toBeDefined()
  })

  it('does not request city detail without an id', async () => {
    const client = createClient()
    let calls = 0
    server.use(
      http.get('/api/infra/v1/network/cities/:id', () => {
        calls += 1
        return HttpResponse.json(makeCityDetail())
      }),
    )

    const { result } = renderHook(() => useNetworkCity(null), {
      wrapper: wrapperFor(client),
    })

    expect(result.current.fetchStatus).toBe('idle')
    expect(calls).toBe(0)
  })

  it('fetches facilities and IXPs with exact params and query keys', async () => {
    const client = createClient()
    const facilityRequests: URL[] = []
    const ixpRequests: URL[] = []
    server.use(
      http.get('/api/infra/v1/network/facilities', ({ request }) => {
        const url = new URL(request.url)
        facilityRequests.push(url)
        return HttpResponse.json(makePage([makeFacility()]))
      }),
      http.get('/api/infra/v1/network/ixps', ({ request }) => {
        const url = new URL(request.url)
        ixpRequests.push(url)
        return HttpResponse.json(makePage([makeIxp()]))
      }),
    )
    const facilityParams = {
      country: 'PL',
      type: 'DATACENTER',
      status: 'ACTIVE',
      operator: 'Test',
      q: 'Test',
      limit: 50,
      offset: 0,
    }
    const ixpParams = {
      country: 'DE',
      status: 'PLANNED',
      q: 'IX',
      limit: 50,
      offset: 50,
    }

    const facilityHook = renderHook(
      () => useNetworkFacilities(facilityParams),
      { wrapper: wrapperFor(client) },
    )
    const ixpHook = renderHook(() => useNetworkIxps(ixpParams), {
      wrapper: wrapperFor(client),
    })

    await waitFor(() =>
      expect(facilityHook.result.current.data?.items[0]?.id).toBe(100),
    )
    await waitFor(() =>
      expect(ixpHook.result.current.data?.items[0]?.id).toBe(200),
    )

    expect(facilityRequests[0]?.searchParams.get('type')).toBe('DATACENTER')
    expect(facilityRequests[0]?.searchParams.get('status')).toBe('ACTIVE')
    expect(facilityRequests[0]?.searchParams.get('operator')).toBe('Test')
    expect(facilityRequests[0]?.searchParams.get('q')).toBe('Test')
    expect(ixpRequests[0]?.searchParams.get('country')).toBe('DE')
    expect(ixpRequests[0]?.searchParams.get('status')).toBe('PLANNED')
    expect(ixpRequests[0]?.searchParams.get('offset')).toBe('50')
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'facilities', facilityParams],
      }),
    ).toBeDefined()
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'ixps', ixpParams],
      }),
    ).toBeDefined()
  })

  it('fetches one facility detail with the facility query key and guards invalid ids', async () => {
    const client = createClient()
    const requests: string[] = []
    server.use(
      http.get('/api/infra/v1/network/facilities/:id', ({ params }) => {
        requests.push(String(params.id))
        return HttpResponse.json(makeFacilityDetail())
      }),
    )

    const { result } = renderHook(() => useNetworkFacility(100), {
      wrapper: wrapperFor(client),
    })

    await waitFor(() => expect(result.current.data?.facility.id).toBe(100))
    expect(requests).toEqual(['100'])
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'facility', 100],
      }),
    ).toBeDefined()

    const invalid = renderHook(() => useNetworkFacility(0), {
      wrapper: wrapperFor(client),
    })
    const missing = renderHook(() => useNetworkFacility(null), {
      wrapper: wrapperFor(client),
    })
    expect(invalid.result.current.fetchStatus).toBe('idle')
    expect(missing.result.current.fetchStatus).toBe('idle')
    expect(requests).toEqual(['100'])
  })

  it('propagates the request AbortSignal for facility detail when unmounted', async () => {
    const client = createClient()
    let observedSignal: AbortSignal | undefined
    server.use(
      http.get('/api/infra/v1/network/facilities/:id', async ({ request }) => {
        observedSignal = request.signal
        await new Promise<void>((resolve) => {
          if (request.signal.aborted) {
            resolve()
            return
          }
          request.signal.addEventListener('abort', () => resolve(), {
            once: true,
          })
        })
        return HttpResponse.json(makeFacilityDetail())
      }),
    )

    const { unmount } = renderHook(() => useNetworkFacility(100), {
      wrapper: wrapperFor(client),
    })
    await waitFor(() => expect(observedSignal).toBeDefined())
    unmount()
    await waitFor(() => expect(observedSignal?.aborted).toBe(true))
  })

  it('fetches network analytics with the analytics query key and country filter', async () => {
    const client = createClient()
    const requests: URL[] = []
    server.use(
      http.get('/api/v1/analytics/network', ({ request }) => {
        requests.push(new URL(request.url))
        return HttpResponse.json(makeAnalytics())
      }),
    )
    const params = { country: 'PL' }

    const { result } = renderHook(() => useNetworkAnalytics(params), {
      wrapper: wrapperFor(client),
    })

    await waitFor(() => expect(result.current.data).toBeDefined())
    expect(requests[0]?.searchParams.get('country')).toBe('PL')
    expect(
      client.getQueryCache().find({
        queryKey: ['analytics', 'network', params],
      }),
    ).toBeDefined()
  })

  it('fetches Wave 7 routes, route detail and landings with exact params and keys', async () => {
    const client = createClient()
    const routeRequests: URL[] = []
    const detailRequests: string[] = []
    const landingRequests: URL[] = []
    server.use(
      http.get('/api/infra/v1/network/routes', ({ request }) => {
        routeRequests.push(new URL(request.url))
        return HttpResponse.json(makePage([makeRoute()]))
      }),
      http.get('/api/infra/v1/network/routes/:id', ({ params }) => {
        detailRequests.push(String(params.id))
        return HttpResponse.json(makeRouteDetail())
      }),
      http.get('/api/infra/v1/network/landings', ({ request }) => {
        landingRequests.push(new URL(request.url))
        return HttpResponse.json(makePage([makeLanding()]))
      }),
    )
    const routeParams = {
      country: 'PL',
      route_type: 'TERRESTRIAL_FIBER',
      status: 'ACTIVE',
      owner: 'Orange',
      cross_border: 'true',
      year: 2024,
      q: 'Test',
      limit: 50,
      offset: 0,
    }
    const landingParams = {
      scope: 'EUROPE',
      country: 'PL',
      status: 'ACTIVE',
      q: 'Landing',
      limit: 50,
      offset: 50,
    }

    const routesHook = renderHook(() => useNetworkRoutes(routeParams), {
      wrapper: wrapperFor(client),
    })
    const detailHook = renderHook(() => useNetworkRoute(31), {
      wrapper: wrapperFor(client),
    })
    const landingsHook = renderHook(() => useNetworkLandings(landingParams), {
      wrapper: wrapperFor(client),
    })

    await waitFor(() =>
      expect(routesHook.result.current.data?.items[0]?.id).toBe(31),
    )
    await waitFor(() =>
      expect(detailHook.result.current.data?.route.id).toBe(31),
    )
    await waitFor(() =>
      expect(landingsHook.result.current.data?.items[0]?.id).toBe(41),
    )

    const routeUrl = routeRequests[0]
    expect(routeUrl?.searchParams.get('country')).toBe('PL')
    expect(routeUrl?.searchParams.get('route_type')).toBe('TERRESTRIAL_FIBER')
    expect(routeUrl?.searchParams.get('status')).toBe('ACTIVE')
    expect(routeUrl?.searchParams.get('owner')).toBe('Orange')
    expect(routeUrl?.searchParams.get('cross_border')).toBe('true')
    expect(routeUrl?.searchParams.get('year')).toBe('2024')
    expect(routeUrl?.searchParams.get('q')).toBe('Test')
    expect(routeUrl?.searchParams.get('limit')).toBe('50')
    expect(routeUrl?.searchParams.get('offset')).toBe('0')
    expect(detailRequests).toEqual(['31'])
    const landingUrl = landingRequests[0]
    expect(landingUrl?.searchParams.get('scope')).toBe('EUROPE')
    expect(landingUrl?.searchParams.get('country')).toBe('PL')
    expect(landingUrl?.searchParams.get('status')).toBe('ACTIVE')
    expect(landingUrl?.searchParams.get('q')).toBe('Landing')
    expect(landingUrl?.searchParams.get('offset')).toBe('50')
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'routes', routeParams],
      }),
    ).toBeDefined()
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'route', 31],
      }),
    ).toBeDefined()
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'landings', landingParams],
      }),
    ).toBeDefined()
  })

  it('keeps previous route and landing pages while the next page loads', async () => {
    const client = createClient()
    let releaseSecond: (() => void) | undefined
    const second = new Promise<void>((resolve) => {
      releaseSecond = resolve
    })
    server.use(
      http.get('/api/infra/v1/network/routes', async ({ request }) => {
        const url = new URL(request.url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        if (offset === 50) {
          await second
        }
        return HttpResponse.json(
          makePage(
            [makeRoute({ id: offset === 0 ? 31 : 32 })],
            120,
            offset,
          ),
        )
      }),
    )
    const { result, rerender } = renderHook(
      ({ value }) => useNetworkRoutes(value),
      {
        initialProps: { value: { limit: 50, offset: 0 } },
        wrapper: wrapperFor(client),
      },
    )
    await waitFor(() => expect(result.current.data?.items[0]?.id).toBe(31))
    rerender({ value: { limit: 50, offset: 50 } })
    await waitFor(() => expect(result.current.isPlaceholderData).toBe(true))
    expect(result.current.data?.items[0]?.id).toBe(31)
    releaseSecond?.()
    await waitFor(() => expect(result.current.data?.items[0]?.id).toBe(32))
  })

  it('does not request route detail or city connectivity without an id', async () => {
    const client = createClient()
    let routeCalls = 0
    let connectivityCalls = 0
    server.use(
      http.get('/api/infra/v1/network/routes/:id', () => {
        routeCalls += 1
        return HttpResponse.json(makeRouteDetail())
      }),
      http.get('/api/infra/v1/network/cities/:id/connectivity', () => {
        connectivityCalls += 1
        return HttpResponse.json(makeCityConnectivity())
      }),
    )
    const routeHook = renderHook(() => useNetworkRoute(null), {
      wrapper: wrapperFor(client),
    })
    const connectivityHook = renderHook(() => useCityConnectivity(null), {
      wrapper: wrapperFor(client),
    })

    expect(routeHook.result.current.fetchStatus).toBe('idle')
    expect(connectivityHook.result.current.fetchStatus).toBe('idle')
    expect(routeCalls).toBe(0)
    expect(connectivityCalls).toBe(0)
  })

  it('fetches city connectivity, backbone analytics and bandwidth analytics with exact keys', async () => {
    const client = createClient()
    const connectivityRequests: string[] = []
    const backboneRequests: URL[] = []
    const bandwidthRequests: URL[] = []
    server.use(
      http.get('/api/infra/v1/network/cities/:id/connectivity', ({ params }) => {
        connectivityRequests.push(String(params.id))
        return HttpResponse.json(makeCityConnectivity())
      }),
      http.get('/api/v1/analytics/network/backbone', ({ request }) => {
        backboneRequests.push(new URL(request.url))
        return HttpResponse.json(makeBackboneAnalytics())
      }),
      http.get('/api/v1/analytics/network/bandwidth', ({ request }) => {
        bandwidthRequests.push(new URL(request.url))
        return HttpResponse.json(makeBandwidthAnalytics())
      }),
    )
    const backboneParams = {
      country: 'PL',
      route_type: 'SUBMARINE_CABLE',
      status: 'ACTIVE',
    }
    const bandwidthParams = {
      country: 'PL',
      city_id: 1,
      source: 'OOKLA_OPEN',
      network_kind: 'FIXED',
      year: 2024,
      limit: 50,
    }

    const connectivityHook = renderHook(() => useCityConnectivity(1), {
      wrapper: wrapperFor(client),
    })
    const backboneHook = renderHook(
      () => useNetworkBackboneAnalytics(backboneParams),
      { wrapper: wrapperFor(client) },
    )
    const bandwidthHook = renderHook(
      () => useNetworkBandwidth(bandwidthParams),
      { wrapper: wrapperFor(client) },
    )

    await waitFor(() =>
      expect(connectivityHook.result.current.data?.city_id).toBe(1),
    )
    await waitFor(() =>
      expect(backboneHook.result.current.data?.totals.routes).toBe(12),
    )
    await waitFor(() =>
      expect(bandwidthHook.result.current.data?.measured).toHaveLength(2),
    )

    expect(connectivityRequests).toEqual(['1'])
    expect(backboneRequests[0]?.searchParams.get('country')).toBe('PL')
    expect(backboneRequests[0]?.searchParams.get('route_type')).toBe(
      'SUBMARINE_CABLE',
    )
    expect(backboneRequests[0]?.searchParams.get('status')).toBe('ACTIVE')
    const bandwidthUrl = bandwidthRequests[0]
    expect(bandwidthUrl?.searchParams.get('country')).toBe('PL')
    expect(bandwidthUrl?.searchParams.get('city_id')).toBe('1')
    expect(bandwidthUrl?.searchParams.get('source')).toBe('OOKLA_OPEN')
    expect(bandwidthUrl?.searchParams.get('network_kind')).toBe('FIXED')
    expect(bandwidthUrl?.searchParams.get('year')).toBe('2024')
    expect(bandwidthUrl?.searchParams.get('limit')).toBe('50')
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'city-connectivity', 1],
      }),
    ).toBeDefined()
    expect(
      client.getQueryCache().find({
        queryKey: ['analytics', 'network', 'backbone', backboneParams],
      }),
    ).toBeDefined()
    expect(
      client.getQueryCache().find({
        queryKey: ['analytics', 'network', 'bandwidth', bandwidthParams],
      }),
    ).toBeDefined()
  })

  it('fetches routing ASNs, detail, prefixes, peering and analytics with exact keys and params', async () => {
    const client = createClient()
    const asnRequests: URL[] = []
    const detailRequests: string[] = []
    const prefixRequests: URL[] = []
    const peeringRequests: URL[] = []
    const analyticsRequests: URL[] = []
    server.use(
      http.get('/api/infra/v1/network/asns', ({ request }) => {
        asnRequests.push(new URL(request.url))
        return HttpResponse.json({
          ...makePage([makeAsnSummary()]),
          logical_notice: 'notice',
        })
      }),
      http.get('/api/infra/v1/network/asns/:asn', ({ params }) => {
        detailRequests.push(String(params.asn))
        return HttpResponse.json(makeAsnDetail())
      }),
      http.get('/api/infra/v1/network/prefixes', ({ request }) => {
        prefixRequests.push(new URL(request.url))
        return HttpResponse.json({
          ...makePage([makePrefix()]),
          logical_notice: 'notice',
        })
      }),
      http.get('/api/infra/v1/network/peering', ({ request }) => {
        peeringRequests.push(new URL(request.url))
        return HttpResponse.json({
          ...makePage([makePeeringEdge()]),
          logical_notice: 'notice',
        })
      }),
      http.get('/api/v1/analytics/network/routing', ({ request }) => {
        analyticsRequests.push(new URL(request.url))
        return HttpResponse.json(makeRoutingAnalytics())
      }),
    )
    const asnsParams = {
      country: 'PL',
      q: 'Test',
      has_ixp: true,
      has_prefix: true,
      relationship: 'UPSTREAM',
      limit: 50,
      offset: 50,
    }
    const prefixParams = {
      prefix: '198.51.100.0/24',
      origin_asn: 64500,
      country: 'PL',
      rpki_status: 'UNKNOWN',
      limit: 50,
      offset: 0,
    }
    const peeringParams = {
      asn: 64500,
      relationship: 'PEER',
      limit: 50,
      offset: 0,
    }
    const analyticsParams = { country: 'PL' }

    const asnsHook = renderHook(() => useNetworkAsns(asnsParams), {
      wrapper: wrapperFor(client),
    })
    const detailHook = renderHook(() => useNetworkAsn(64500), {
      wrapper: wrapperFor(client),
    })
    const prefixesHook = renderHook(() => useNetworkPrefixes(prefixParams), {
      wrapper: wrapperFor(client),
    })
    const peeringHook = renderHook(() => useNetworkPeering(peeringParams), {
      wrapper: wrapperFor(client),
    })
    const analyticsHook = renderHook(
      () => useNetworkRoutingAnalytics(analyticsParams),
      { wrapper: wrapperFor(client) },
    )

    await waitFor(() =>
      expect(asnsHook.result.current.data?.items[0]?.asn).toBe(64500),
    )
    await waitFor(() =>
      expect(detailHook.result.current.data?.asn.asn).toBe(64500),
    )
    await waitFor(() =>
      expect(prefixesHook.result.current.data?.items[0]?.prefix).toBe(
        '198.51.100.0/24',
      ),
    )
    await waitFor(() =>
      expect(peeringHook.result.current.data?.items[0]?.from_asn).toBe(64500),
    )
    await waitFor(() =>
      expect(analyticsHook.result.current.data?.totals.asns).toBe(2),
    )

    const asnUrl = asnRequests[0]
    expect(asnUrl?.searchParams.get('country')).toBe('PL')
    expect(asnUrl?.searchParams.get('q')).toBe('Test')
    expect(asnUrl?.searchParams.get('has_ixp')).toBe('true')
    expect(asnUrl?.searchParams.get('has_prefix')).toBe('true')
    expect(asnUrl?.searchParams.get('relationship')).toBe('UPSTREAM')
    expect(asnUrl?.searchParams.get('limit')).toBe('50')
    expect(asnUrl?.searchParams.get('offset')).toBe('50')
    expect(detailRequests).toEqual(['64500'])
    expect(prefixRequests[0]?.searchParams.get('prefix')).toBe(
      '198.51.100.0/24',
    )
    expect(prefixRequests[0]?.searchParams.get('origin_asn')).toBe('64500')
    expect(prefixRequests[0]?.searchParams.get('country')).toBe('PL')
    expect(prefixRequests[0]?.searchParams.get('rpki_status')).toBe('UNKNOWN')
    expect(peeringRequests[0]?.searchParams.get('asn')).toBe('64500')
    expect(peeringRequests[0]?.searchParams.get('relationship')).toBe('PEER')
    expect(analyticsRequests[0]?.searchParams.get('country')).toBe('PL')
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'asns', asnsParams],
      }),
    ).toBeDefined()
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'asn', 64500],
      }),
    ).toBeDefined()
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'prefixes', prefixParams],
      }),
    ).toBeDefined()
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'peering', peeringParams],
      }),
    ).toBeDefined()
    expect(
      client.getQueryCache().find({
        queryKey: ['analytics', 'network', 'routing', analyticsParams],
      }),
    ).toBeDefined()
  })

  it('keeps previous routing ASN pages and guards missing ASN details', async () => {
    const client = createClient()
    let releaseSecond: (() => void) | undefined
    const second = new Promise<void>((resolve) => {
      releaseSecond = resolve
    })
    let detailCalls = 0
    server.use(
      http.get('/api/infra/v1/network/asns', async ({ request }) => {
        const url = new URL(request.url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        if (offset === 50) {
          await second
        }
        return HttpResponse.json({
          ...makePage(
            [makeAsnSummary({ asn: offset === 0 ? 64500 : 64501 })],
            120,
            offset,
          ),
          logical_notice: 'notice',
        })
      }),
      http.get('/api/infra/v1/network/asns/:asn', () => {
        detailCalls += 1
        return HttpResponse.json(makeAsnDetail())
      }),
    )
    const { result, rerender } = renderHook(
      ({ value }) => useNetworkAsns(value),
      {
        initialProps: { value: { limit: 50, offset: 0 } },
        wrapper: wrapperFor(client),
      },
    )
    await waitFor(() =>
      expect(result.current.data?.items[0]?.asn).toBe(64500),
    )
    rerender({ value: { limit: 50, offset: 50 } })
    await waitFor(() => expect(result.current.isPlaceholderData).toBe(true))
    expect(result.current.data?.items[0]?.asn).toBe(64500)
    releaseSecond?.()
    await waitFor(() =>
      expect(result.current.data?.items[0]?.asn).toBe(64501),
    )

    const detailHook = renderHook(() => useNetworkAsn(null), {
      wrapper: wrapperFor(client),
    })
    expect(detailHook.result.current.fetchStatus).toBe('idle')
    expect(detailCalls).toBe(0)
  })

  it('propagates AbortSignal for routing queries when unmounted', async () => {
    const client = createClient()
    let observedSignal: AbortSignal | undefined
    server.use(
      http.get('/api/infra/v1/network/asns', async ({ request }) => {
        observedSignal = request.signal
        await new Promise<void>((resolve) => {
          if (request.signal.aborted) {
            resolve()
            return
          }
          request.signal.addEventListener('abort', () => resolve(), {
            once: true,
          })
        })
        return HttpResponse.json({
          ...makePage([]),
          logical_notice: 'notice',
        })
      }),
    )
    const { unmount } = renderHook(() => useNetworkAsns({}), {
      wrapper: wrapperFor(client),
    })
    await waitFor(() => expect(observedSignal).toBeDefined())
    unmount()
    await waitFor(() => expect(observedSignal?.aborted).toBe(true))
  })

  it('keeps previous routing prefix and peering pages while the next page loads', async () => {
    const client = createClient()
    let releaseSecond: (() => void) | undefined
    const second = new Promise<void>((resolve) => {
      releaseSecond = resolve
    })
    server.use(
      http.get('/api/infra/v1/network/prefixes', async ({ request }) => {
        const offset = Number(
          new URL(request.url).searchParams.get('offset') ?? 0,
        )
        if (offset === 50) {
          await second
        }
        return HttpResponse.json({
          ...makePage(
            [
              makePrefix({
                prefix: offset === 0 ? '198.51.100.0/24' : '2001:db8::/32',
              }),
            ],
            120,
            offset,
          ),
          logical_notice: 'notice',
        })
      }),
      http.get('/api/infra/v1/network/peering', async ({ request }) => {
        const offset = Number(
          new URL(request.url).searchParams.get('offset') ?? 0,
        )
        if (offset === 50) {
          await second
        }
        return HttpResponse.json({
          ...makePage(
            [
              makePeeringEdge({
                from_asn: offset === 0 ? 64500 : 64501,
                collectors_count: offset === 0 ? 5 : 4,
              }),
            ],
            120,
            offset,
          ),
          logical_notice: 'notice',
        })
      }),
    )
    const prefixesHook = renderHook(
      ({ value }) => useNetworkPrefixes(value),
      {
        initialProps: { value: { limit: 50, offset: 0 } },
        wrapper: wrapperFor(client),
      },
    )
    const peeringHook = renderHook(
      ({ value }) => useNetworkPeering(value),
      {
        initialProps: { value: { limit: 50, offset: 0 } },
        wrapper: wrapperFor(client),
      },
    )
    await waitFor(() =>
      expect(prefixesHook.result.current.data?.items[0]?.prefix).toBe(
        '198.51.100.0/24',
      ),
    )
    await waitFor(() =>
      expect(peeringHook.result.current.data?.items[0]?.from_asn).toBe(64500),
    )
    prefixesHook.rerender({ value: { limit: 50, offset: 50 } })
    peeringHook.rerender({ value: { limit: 50, offset: 50 } })
    await waitFor(() =>
      expect(prefixesHook.result.current.isPlaceholderData).toBe(true),
    )
    await waitFor(() =>
      expect(peeringHook.result.current.isPlaceholderData).toBe(true),
    )
    expect(prefixesHook.result.current.data?.items[0]?.prefix).toBe(
      '198.51.100.0/24',
    )
    expect(peeringHook.result.current.data?.items[0]?.from_asn).toBe(64500)
    releaseSecond?.()
    await waitFor(() =>
      expect(prefixesHook.result.current.data?.items[0]?.prefix).toBe(
        '2001:db8::/32',
      ),
    )
    await waitFor(() =>
      expect(peeringHook.result.current.data?.items[0]?.from_asn).toBe(64501),
    )
  })

  it('propagates AbortSignal for routing prefix and peering queries when unmounted', async () => {
    const client = createClient()
    const signals: AbortSignal[] = []
    const waitForAbort = async (request: Request) => {
      signals.push(request.signal)
      await new Promise<void>((resolve) => {
        if (request.signal.aborted) {
          resolve()
          return
        }
        request.signal.addEventListener('abort', () => resolve(), {
          once: true,
        })
      })
    }
    server.use(
      http.get('/api/infra/v1/network/prefixes', async ({ request }) => {
        await waitForAbort(request)
        return HttpResponse.json({
          ...makePage([]),
          logical_notice: 'notice',
        })
      }),
      http.get('/api/infra/v1/network/peering', async ({ request }) => {
        await waitForAbort(request)
        return HttpResponse.json({
          ...makePage([]),
          logical_notice: 'notice',
        })
      }),
    )
    const prefixesHook = renderHook(() => useNetworkPrefixes({}), {
      wrapper: wrapperFor(client),
    })
    const peeringHook = renderHook(() => useNetworkPeering({}), {
      wrapper: wrapperFor(client),
    })
    await waitFor(() => expect(signals).toHaveLength(2))
    prefixesHook.unmount()
    peeringHook.unmount()
    await waitFor(() => {
      expect(signals.every((signal) => signal.aborted)).toBe(true)
    })
  })

  it('fetches outages, outage analytics and IXP traffic with exact keys and params', async () => {
    const client = createClient()
    const outageRequests: URL[] = []
    const analyticsRequests: URL[] = []
    const trafficRequests: URL[] = []
    server.use(
      http.get('/api/infra/v1/network/outages', ({ request }) => {
        outageRequests.push(new URL(request.url))
        return HttpResponse.json(makePage([makeOutageEvent()]))
      }),
      http.get('/api/v1/analytics/network/outages', ({ request }) => {
        analyticsRequests.push(new URL(request.url))
        return HttpResponse.json(makeOutageAnalytics())
      }),
      http.get('/api/v1/analytics/network/ixp-traffic', ({ request }) => {
        trafficRequests.push(new URL(request.url))
        return HttpResponse.json(makeIxpTrafficResponse())
      }),
    )
    const outagesParams = {
      country: 'PL',
      asn: 64500,
      scope: 'ASN',
      from: '2026-12-01',
      to: '2026-12-31',
      limit: 50,
      offset: 0,
    }
    const analyticsParams = {
      country: 'PL',
      from: '2026-12-01',
      to: '2026-12-31',
    }
    const trafficParams = {
      ixp_id: 200,
      from: '2026-12-01',
      to: '2026-12-31',
      limit: 50,
    }

    const outagesHook = renderHook(() => useNetworkOutages(outagesParams), {
      wrapper: wrapperFor(client),
    })
    const analyticsHook = renderHook(
      () => useNetworkOutageAnalytics(analyticsParams),
      { wrapper: wrapperFor(client) },
    )
    const trafficHook = renderHook(
      () => useNetworkIxpTraffic(trafficParams),
      { wrapper: wrapperFor(client) },
    )

    await waitFor(() =>
      expect(outagesHook.result.current.data?.items[0]?.id).toBe(901),
    )
    await waitFor(() =>
      expect(analyticsHook.result.current.data?.totals.outages).toBe(3),
    )
    await waitFor(() =>
      expect(trafficHook.result.current.data?.samples).toHaveLength(2),
    )

    const outageUrl = outageRequests[0]
    expect(outageUrl?.searchParams.get('country')).toBe('PL')
    expect(outageUrl?.searchParams.get('asn')).toBe('64500')
    expect(outageUrl?.searchParams.get('scope')).toBe('ASN')
    expect(outageUrl?.searchParams.get('from')).toBe('2026-12-01')
    expect(outageUrl?.searchParams.get('to')).toBe('2026-12-31')
    expect(outageUrl?.searchParams.get('limit')).toBe('50')
    expect(outageUrl?.searchParams.get('offset')).toBe('0')
    const analyticsUrl = analyticsRequests[0]
    expect(analyticsUrl?.searchParams.get('country')).toBe('PL')
    expect(analyticsUrl?.searchParams.get('from')).toBe('2026-12-01')
    expect(analyticsUrl?.searchParams.get('to')).toBe('2026-12-31')
    expect(analyticsUrl?.searchParams.get('asn')).toBeNull()
    const trafficUrl = trafficRequests[0]
    expect(trafficUrl?.searchParams.get('ixp_id')).toBe('200')
    expect(trafficUrl?.searchParams.get('from')).toBe('2026-12-01')
    expect(trafficUrl?.searchParams.get('to')).toBe('2026-12-31')
    expect(trafficUrl?.searchParams.get('limit')).toBe('50')
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'outages', outagesParams],
      }),
    ).toBeDefined()
    expect(
      client.getQueryCache().find({
        queryKey: ['analytics', 'network', 'outages', analyticsParams],
      }),
    ).toBeDefined()
    expect(
      client.getQueryCache().find({
        queryKey: ['analytics', 'network', 'ixp-traffic', trafficParams],
      }),
    ).toBeDefined()
  })

  it('keeps previous outage and IXP traffic data while filters change', async () => {
    const client = createClient()
    let releaseSecond: (() => void) | undefined
    const second = new Promise<void>((resolve) => {
      releaseSecond = resolve
    })
    server.use(
      http.get('/api/infra/v1/network/outages', async ({ request }) => {
        const url = new URL(request.url)
        if (url.searchParams.get('country') === 'DE') {
          await second
        }
        return HttpResponse.json({
          ...makePage([
            makeOutageEvent({
              id: url.searchParams.get('country') === 'DE' ? 2 : 1,
              country_code: url.searchParams.get('country') ?? 'PL',
            }),
          ]),
        })
      }),
      http.get('/api/v1/analytics/network/ixp-traffic', async ({ request }) => {
        const url = new URL(request.url)
        if (url.searchParams.get('from') === '2026-12-02') {
          await second
        }
        return HttpResponse.json(
          makeIxpTrafficResponse({
            samples: makeIxpTrafficResponse().samples.slice(
              0,
              url.searchParams.get('from') === '2026-12-02' ? 1 : 2,
            ),
          }),
        )
      }),
    )
    const outagesHook = renderHook(({ value }) => useNetworkOutages(value), {
      initialProps: { value: { country: 'PL' } },
      wrapper: wrapperFor(client),
    })
    const trafficHook = renderHook(({ value }) => useNetworkIxpTraffic(value), {
      initialProps: { value: { from: '2026-12-01' } },
      wrapper: wrapperFor(client),
    })
    await waitFor(() =>
      expect(outagesHook.result.current.data?.items[0]?.id).toBe(1),
    )
    await waitFor(() =>
      expect(trafficHook.result.current.data?.samples).toHaveLength(2),
    )
    outagesHook.rerender({ value: { country: 'DE' } })
    trafficHook.rerender({ value: { from: '2026-12-02' } })
    await waitFor(() =>
      expect(outagesHook.result.current.isPlaceholderData).toBe(true),
    )
    await waitFor(() =>
      expect(trafficHook.result.current.isPlaceholderData).toBe(true),
    )
    expect(outagesHook.result.current.data?.items[0]?.id).toBe(1)
    expect(trafficHook.result.current.data?.samples).toHaveLength(2)
    releaseSecond?.()
    await waitFor(() =>
      expect(outagesHook.result.current.data?.items[0]?.id).toBe(2),
    )
    await waitFor(() =>
      expect(trafficHook.result.current.data?.samples).toHaveLength(1),
    )
  })

  it('keeps previous outage analytics data while filters change', async () => {
    const client = createClient()
    const requests: URL[] = []
    let releaseSecond: (() => void) | undefined
    const second = new Promise<void>((resolve) => {
      releaseSecond = resolve
    })
    server.use(
      http.get('/api/v1/analytics/network/outages', async ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)
        if (url.searchParams.get('country') === 'DE') {
          await second
        }
        return HttpResponse.json(
          makeOutageAnalytics(
            url.searchParams.get('country') === 'DE'
              ? {
                  totals: {
                    outages: 1,
                    countries: 1,
                    asns: 0,
                    metric_points: 0,
                  },
                  by_country: [],
                  by_metric: [],
                  outages: [],
                  ixp_samples: [],
                }
              : {},
          ),
        )
      }),
    )
    const analyticsHook = renderHook(
      ({ value }) => useNetworkOutageAnalytics(value),
      {
        initialProps: { value: { country: 'PL' } },
        wrapper: wrapperFor(client),
      },
    )
    await waitFor(() =>
      expect(analyticsHook.result.current.data?.totals.outages).toBe(3),
    )
    expect(requests[0]?.searchParams.get('country')).toBe('PL')

    analyticsHook.rerender({ value: { country: 'DE' } })
    await waitFor(() =>
      expect(analyticsHook.result.current.isPlaceholderData).toBe(true),
    )
    expect(analyticsHook.result.current.isPending).toBe(false)
    expect(analyticsHook.result.current.data?.totals.outages).toBe(3)
    expect(requests.at(-1)?.searchParams.get('country')).toBe('DE')

    releaseSecond?.()
    await waitFor(() =>
      expect(analyticsHook.result.current.data?.totals.outages).toBe(1),
    )
    expect(analyticsHook.result.current.isPlaceholderData).toBe(false)
  })

  it('propagates AbortSignal for outage analytics and traffic queries', async () => {
    const client = createClient()
    const signals: AbortSignal[] = []
    server.use(
      http.get('/api/v1/analytics/network/outages', async ({ request }) => {
        signals.push(request.signal)
        await new Promise<void>((resolve) => {
          if (request.signal.aborted) {
            resolve()
            return
          }
          request.signal.addEventListener('abort', () => resolve(), {
            once: true,
          })
        })
        return HttpResponse.json(makeOutageAnalytics())
      }),
      http.get('/api/v1/analytics/network/ixp-traffic', async ({ request }) => {
        signals.push(request.signal)
        await new Promise<void>((resolve) => {
          if (request.signal.aborted) {
            resolve()
            return
          }
          request.signal.addEventListener('abort', () => resolve(), {
            once: true,
          })
        })
        return HttpResponse.json(makeIxpTrafficResponse())
      }),
    )
    const analyticsHook = renderHook(() => useNetworkOutageAnalytics({}), {
      wrapper: wrapperFor(client),
    })
    const trafficHook = renderHook(() => useNetworkIxpTraffic({}), {
      wrapper: wrapperFor(client),
    })
    await waitFor(() => expect(signals).toHaveLength(2))
    analyticsHook.unmount()
    trafficHook.unmount()
    await waitFor(() => {
      expect(signals.every((signal) => signal.aborted)).toBe(true)
    })
  })

  it('fetches coverage units, packs and analytics with exact keys and params', async () => {
    const client = createClient()
    const coverageRequests: URL[] = []
    const packsRequests: URL[] = []
    const analyticsRequests: URL[] = []
    server.use(
      http.get('/api/infra/v1/network/coverage', ({ request }) => {
        coverageRequests.push(new URL(request.url))
        return HttpResponse.json(makePage([makeCoverageUnit()]))
      }),
      http.get('/api/infra/v1/network/coverage/packs', ({ request }) => {
        packsRequests.push(new URL(request.url))
        return HttpResponse.json(makeCoveragePacks())
      }),
      http.get('/api/v1/analytics/network/coverage', ({ request }) => {
        analyticsRequests.push(new URL(request.url))
        return HttpResponse.json(makeCoverageAnalytics())
      }),
    )
    const coverageParams = {
      country: 'FR',
      technology: 'FTTH',
      metric: 'COVERAGE_PCT',
      level: 'LAU',
      period_date: '2026-09-30',
      limit: 50,
      offset: 0,
    }
    const analyticsParams = { country: 'FR', technology: 'FTTH' }

    const coverageHook = renderHook(
      () => useNetworkCoverage(coverageParams),
      { wrapper: wrapperFor(client) },
    )
    const packsHook = renderHook(() => useNetworkCoveragePacks(), {
      wrapper: wrapperFor(client),
    })
    const analyticsHook = renderHook(
      () => useNetworkCoverageAnalytics(analyticsParams),
      { wrapper: wrapperFor(client) },
    )

    await waitFor(() =>
      expect(coverageHook.result.current.data?.items[0]?.unit_code).toBe(
        'FR-LAU-1',
      ),
    )
    await waitFor(() =>
      expect(packsHook.result.current.data?.[0]?.source_key).toBe(
        'ANACOM_COVERAGE',
      ),
    )
    await waitFor(() =>
      expect(analyticsHook.result.current.data?.by_country[0]?.units).toBe(2),
    )

    const coverageUrl = coverageRequests[0]
    expect(coverageUrl?.pathname).toBe('/api/infra/v1/network/coverage')
    expect(coverageUrl?.searchParams.get('country')).toBe('FR')
    expect(coverageUrl?.searchParams.get('technology')).toBe('FTTH')
    expect(coverageUrl?.searchParams.get('metric')).toBe('COVERAGE_PCT')
    expect(coverageUrl?.searchParams.get('level')).toBe('LAU')
    expect(coverageUrl?.searchParams.get('period_date')).toBe('2026-09-30')
    expect(coverageUrl?.searchParams.get('limit')).toBe('50')
    expect(coverageUrl?.searchParams.get('offset')).toBe('0')
    expect(packsRequests[0]?.pathname).toBe(
      '/api/infra/v1/network/coverage/packs',
    )
    expect(analyticsRequests[0]?.pathname).toBe(
      '/api/v1/analytics/network/coverage',
    )
    expect(analyticsRequests[0]?.searchParams.get('country')).toBe('FR')
    expect(analyticsRequests[0]?.searchParams.get('technology')).toBe('FTTH')
    expect(analyticsRequests[0]?.searchParams.get('metric')).toBeNull()
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'coverage', coverageParams],
      }),
    ).toBeDefined()
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'coverage', 'packs'],
      }),
    ).toBeDefined()
    expect(
      client.getQueryCache().find({
        queryKey: ['analytics', 'network', 'coverage', analyticsParams],
      }),
    ).toBeDefined()
  })

  it('keeps previous coverage rows while the next page loads', async () => {
    const client = createClient()
    let releaseSecond: (() => void) | undefined
    const second = new Promise<void>((resolve) => {
      releaseSecond = resolve
    })
    server.use(
      http.get('/api/infra/v1/network/coverage', async ({ request }) => {
        const url = new URL(request.url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        if (offset === 50) {
          await second
        }
        return HttpResponse.json(
          makePage(
            [makeCoverageUnit({ unit_id: offset === 0 ? 101 : 102 })],
            120,
            offset,
          ),
        )
      }),
    )
    const { result, rerender } = renderHook(
      ({ value }) => useNetworkCoverage(value),
      {
        initialProps: { value: { limit: 50, offset: 0 } },
        wrapper: wrapperFor(client),
      },
    )
    await waitFor(() =>
      expect(result.current.data?.items[0]?.unit_id).toBe(101),
    )
    rerender({ value: { limit: 50, offset: 50 } })
    await waitFor(() => expect(result.current.isPlaceholderData).toBe(true))
    expect(result.current.data?.items[0]?.unit_id).toBe(101)
    releaseSecond?.()
    await waitFor(() =>
      expect(result.current.data?.items[0]?.unit_id).toBe(102),
    )
  })

  it('propagates AbortSignal for coverage packs and analytics queries', async () => {
    const client = createClient()
    const signals: AbortSignal[] = []
    const waitForAbort = async (request: Request) => {
      signals.push(request.signal)
      await new Promise<void>((resolve) => {
        if (request.signal.aborted) {
          resolve()
          return
        }
        request.signal.addEventListener('abort', () => resolve(), {
          once: true,
        })
      })
    }
    server.use(
      http.get('/api/infra/v1/network/coverage/packs', async ({ request }) => {
        await waitForAbort(request)
        return HttpResponse.json(makeCoveragePacks())
      }),
      http.get('/api/v1/analytics/network/coverage', async ({ request }) => {
        await waitForAbort(request)
        return HttpResponse.json(makeCoverageAnalytics())
      }),
    )
    const packsHook = renderHook(() => useNetworkCoveragePacks(), {
      wrapper: wrapperFor(client),
    })
    const analyticsHook = renderHook(() => useNetworkCoverageAnalytics({}), {
      wrapper: wrapperFor(client),
    })
    await waitFor(() => expect(signals).toHaveLength(2))
    packsHook.unmount()
    analyticsHook.unmount()
    await waitFor(() => {
      expect(signals.every((signal) => signal.aborted)).toBe(true)
    })
  })

  it('propagates the request AbortSignal to the fetch when unmounted', async () => {
    const client = createClient()
    let observedSignal: AbortSignal | undefined
    server.use(
      http.get('/api/infra/v1/network/cities', async ({ request }) => {
        observedSignal = request.signal
        await new Promise<void>((resolve) => {
          if (request.signal.aborted) {
            resolve()
            return
          }
          request.signal.addEventListener('abort', () => resolve(), {
            once: true,
          })
        })
        return HttpResponse.json(makePage([]))
      }),
    )

    const { unmount } = renderHook(() => useNetworkCities({}), {
      wrapper: wrapperFor(client),
    })

    await waitFor(() => expect(observedSignal).toBeDefined())
    unmount()
    await waitFor(() => expect(observedSignal?.aborted).toBe(true))
  })

  it('fetches history changes and trends with exact params, keys and keepPreviousData', async () => {
    const client = createClient()
    const changeRequests: URL[] = []
    const trendRequests: URL[] = []
    let releaseSecondChanges: (() => void) | undefined
    const secondChanges = new Promise<void>((resolve) => {
      releaseSecondChanges = resolve
    })
    server.use(
      http.get('/api/infra/v1/network/changes', async ({ request }) => {
        const url = new URL(request.url)
        changeRequests.push(url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        if (offset === 50) {
          await secondChanges
        }
        return HttpResponse.json(
          makeChangePage(
            [makeChangeEvent({ id: offset === 0 ? 1 : 2 })],
            120,
            offset,
          ),
        )
      }),
      http.get('/api/v1/analytics/network/trends', ({ request }) => {
        trendRequests.push(new URL(request.url))
        return HttpResponse.json(
          makeTrendsResponse({
            from: '2026-09-15',
            to: '2026-12-14',
            metrics: [makeTrendSeries()],
          }),
        )
      }),
    )

    const changesHook = renderHook(
      ({ params }) => useNetworkChanges(params),
      {
        initialProps: {
          params: {
            entity_type: 'ROUTE',
            entity_key: '32',
            from: '2026-09-15',
            to: '2026-12-14',
            limit: 50,
            offset: 0,
          },
        },
        wrapper: wrapperFor(client),
      },
    )
    await waitFor(() => expect(changesHook.result.current.data).toBeDefined())
    expect(changeRequests).toHaveLength(1)
    expect(Object.fromEntries(changeRequests[0]!.searchParams)).toEqual({
      entity_type: 'ROUTE',
      entity_key: '32',
      from: '2026-09-15',
      to: '2026-12-14',
      limit: '50',
      offset: '0',
    })
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'changes', {
          entity_type: 'ROUTE',
          entity_key: '32',
          from: '2026-09-15',
          to: '2026-12-14',
          limit: 50,
          offset: 0,
        }],
      }),
    ).toBeDefined()

    changesHook.rerender({
      params: {
        entity_type: 'ROUTE',
        entity_key: '32',
        from: '2026-09-15',
        to: '2026-12-14',
        limit: 50,
        offset: 50,
      },
    })
    await waitFor(() =>
      expect(changesHook.result.current.isPlaceholderData).toBe(true),
    )
    expect(changesHook.result.current.data?.items[0]?.id).toBe(1)
    releaseSecondChanges?.()
    await waitFor(() =>
      expect(changesHook.result.current.data?.items[0]?.id).toBe(2),
    )

    const trendsHook = renderHook(
      () =>
        useNetworkTrends({
          metric: 'routes_active',
          entity_type: 'SOURCE',
          entity_key: 'ROUTEVIEWS',
          from: '2026-09-15',
          to: '2026-12-14',
        }),
      { wrapper: wrapperFor(client) },
    )
    await waitFor(() => expect(trendsHook.result.current.data).toBeDefined())
    expect(trendRequests).toHaveLength(1)
    expect(Object.fromEntries(trendRequests[0]!.searchParams)).toEqual({
      metric: 'routes_active',
      entity_type: 'SOURCE',
      entity_key: 'ROUTEVIEWS',
      from: '2026-09-15',
      to: '2026-12-14',
    })
    expect(
      client.getQueryCache().find({
        queryKey: [
          'analytics',
          'network',
          'trends',
          {
            metric: 'routes_active',
            entity_type: 'SOURCE',
            entity_key: 'ROUTEVIEWS',
            from: '2026-09-15',
            to: '2026-12-14',
          },
        ],
      }),
    ).toBeDefined()
    expect(trendsHook.result.current.data?.metrics[0]?.metric).toBe(
      'declared_ixp_speed_mbps',
    )
  })

  it('propagates AbortSignal for history changes and trends queries', async () => {
    const client = createClient()
    const signals: AbortSignal[] = []
    const waitForAbort = async (request: Request) => {
      signals.push(request.signal)
      await new Promise<void>((resolve) => {
        if (request.signal.aborted) {
          resolve()
          return
        }
        request.signal.addEventListener('abort', () => resolve(), {
          once: true,
        })
      })
      return HttpResponse.json(makeChangePage([]))
    }
    server.use(
      http.get('/api/infra/v1/network/changes', async ({ request }) => {
        await waitForAbort(request)
        return HttpResponse.json(makeChangePage([]))
      }),
      http.get('/api/v1/analytics/network/trends', async ({ request }) => {
        await waitForAbort(request)
        return HttpResponse.json(makeTrendsResponse({ metrics: [] }))
      }),
    )
    const changesHook = renderHook(() => useNetworkChanges({}), {
      wrapper: wrapperFor(client),
    })
    const trendsHook = renderHook(() => useNetworkTrends({}), {
      wrapper: wrapperFor(client),
    })
    await waitFor(() => expect(signals).toHaveLength(2))
    changesHook.unmount()
    trendsHook.unmount()
    await waitFor(() => {
      expect(signals.every((signal) => signal.aborted)).toBe(true)
    })
  })

  it('fetches user watchdogs and thread-safe watchlist CRUD with CSRF and cache invalidation', async () => {
    const client = createClient()
    const originalCookie = document.cookie
    document.cookie = 'rf_csrf=network-watchlist-csrf; path=/'

    try {
      const watchdog = makeWatchdogSummary()
      const items = [makeWatchlistItem({ id: 1 })]
      let watchlistGets = 0
      const postHeaders: Array<string | null> = []
      const deleteHeaders: Array<string | null> = []
      let postedBody: Record<string, unknown> | null = null
      let deletedId: string | null = null
      let created = false
      const watchdogRequests: URL[] = []

      server.use(
        http.get('/api/v1/watchdogs', ({ request }) => {
          watchdogRequests.push(new URL(request.url))
          return HttpResponse.json({
            items: [watchdog],
            total: 1,
            limit: 50,
            offset: 0,
          })
        }),
        http.get('/api/infra/v1/network/watchlist', () => {
          watchlistGets += 1
          return HttpResponse.json(
            created ? [...items, makeWatchlistItem({ id: 2, entity_key: '32' })] : items,
          )
        }),
        http.post('/api/infra/v1/network/watchlist', async ({ request }) => {
          postHeaders.push(request.headers.get('x-csrf-token'))
          postedBody = (await request.json()) as Record<string, unknown>
          created = true
          return HttpResponse.json(
            makeWatchlistItem({ id: 2, entity_key: '32' }),
            { status: 201 },
          )
        }),
        http.delete('/api/infra/v1/network/watchlist/:id', ({ params, request }) => {
          deleteHeaders.push(request.headers.get('x-csrf-token'))
          deletedId = String(params.id)
          items.splice(0, items.length)
          return new HttpResponse(null, { status: 204 })
        }),
      )

      const watchdogsHook = renderHook(() => useNetworkWatchdogs(), {
        wrapper: wrapperFor(client),
      })
      await waitFor(() => expect(watchdogsHook.result.current.data).toBeDefined())
      expect(watchdogRequests).toHaveLength(1)
      expect(watchdogRequests[0]!.searchParams.get('all')).toBeNull()
      expect(
        client.getQueryCache().find({ queryKey: ['watchdogs', { all: false }] }),
      ).toBeDefined()

      const watchlistHook = renderHook(() => useNetworkWatchlist(), {
        wrapper: wrapperFor(client),
      })
      await waitFor(() => expect(watchlistHook.result.current.data).toHaveLength(1))
      expect(
        client.getQueryCache().find({ queryKey: ['network', 'watchlist'] }),
      ).toBeDefined()
      expect(watchlistHook.result.current.data?.[0]?.id).toBe(1)

      const createHook = renderHook(() => useCreateNetworkWatchlist(), {
        wrapper: wrapperFor(client),
      })
      act(() => {
        createHook.result.current.mutate({
          watchdog_id: watchdog.id,
          entity_type: 'ROUTE',
          entity_key: '32',
          change_filter: 'ROUTE_CHANGED',
        })
      })
      await waitFor(() => expect(createHook.result.current.isSuccess).toBe(true))
      expect(postHeaders).toEqual(['network-watchlist-csrf'])
      expect(postedBody).toEqual({
        watchdog_id: watchdog.id,
        entity_type: 'ROUTE',
        entity_key: '32',
        change_filter: 'ROUTE_CHANGED',
      })
      await waitFor(() => expect(watchlistGets).toBeGreaterThanOrEqual(2))

      const deleteHook = renderHook(() => useDeleteNetworkWatchlist(), {
        wrapper: wrapperFor(client),
      })
      act(() => {
        deleteHook.result.current.mutate(2)
      })
      await waitFor(() => expect(deleteHook.result.current.isSuccess).toBe(true))
      expect(deleteHeaders).toEqual(['network-watchlist-csrf'])
      expect(deletedId).toBe('2')
      await waitFor(() =>
        expect(
          client.getQueryCache().find({ queryKey: ['network', 'watchlist'] }),
        ).toBeDefined(),
      )
    } finally {
      document.cookie = originalCookie
    }
  })
  it('fetches graph paths with CSV avoid filters, query key and keepPreviousData', async () => {
    const client = createClient()
    const requests: URL[] = []
    let releaseSecond: (() => void) | undefined
    const second = new Promise<void>((resolve) => {
      releaseSecond = resolve
    })
    server.use(
      http.get('/api/infra/v1/network/graph/paths', async ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)
        if (url.searchParams.get('max_hops') === '2') {
          await second
        }
        return HttpResponse.json(
          makePathSearchResponse({
            max_hops: Number(url.searchParams.get('max_hops') ?? 4),
            paths: [makeNetworkPath()],
          }),
        )
      }),
    )
    const params = {
      from_city_id: 1,
      to_city_id: 2,
      max_hops: 4,
      limit: 10,
      offset: 0,
      avoid_country: ['DE', 'FR'],
      avoid_route_id: [31, 33],
      avoid_landing_id: [41],
    }
    const hook = renderHook(
      ({ value }) => useNetworkGraphPaths(value),
      { initialProps: { value: params }, wrapper: wrapperFor(client) },
    )
    await waitFor(() => expect(hook.result.current.data).toBeDefined())
    expect(requests).toHaveLength(1)
    expect(Object.fromEntries(requests[0]!.searchParams)).toEqual({
      from_city_id: '1',
      to_city_id: '2',
      max_hops: '4',
      limit: '10',
      offset: '0',
      avoid_country: 'DE,FR',
      avoid_route_id: '31,33',
      avoid_landing_id: '41',
    })
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'graph', 'paths', params],
      }),
    ).toBeDefined()

    hook.rerender({ value: { ...params, max_hops: 2 } })
    await waitFor(() =>
      expect(hook.result.current.isPlaceholderData).toBe(true),
    )
    expect(hook.result.current.data?.paths).toHaveLength(1)
    releaseSecond?.()
    await waitFor(() =>
      expect(hook.result.current.fetchStatus).toBe('idle'),
    )
    expect(requests).toHaveLength(2)
    expect(requests[1]!.searchParams.get('max_hops')).toBe('2')
    expect(
      requests[1]!.searchParams.has('avoid_country'),
    ).toBe(true)
  })

  it('does not request graph paths for invalid or identical city ids', async () => {
    const client = createClient()
    let calls = 0
    server.use(
      http.get('/api/infra/v1/network/graph/paths', () => {
        calls += 1
        return HttpResponse.json(makePathSearchResponse())
      }),
    )
    const invalidHook = renderHook(
      () =>
        useNetworkGraphPaths({
          from_city_id: 1,
          to_city_id: 1,
        }),
      { wrapper: wrapperFor(client) },
    )
    expect(invalidHook.result.current.fetchStatus).toBe('idle')
    const zeroHook = renderHook(
      () =>
        useNetworkGraphPaths({
          from_city_id: 0,
          to_city_id: 2,
        }),
      { wrapper: wrapperFor(client) },
    )
    expect(zeroHook.result.current.fetchStatus).toBe('idle')
    expect(calls).toBe(0)
  })

  it('fetches resilience scenarios with exact params/query key and enables only one valid failure', async () => {
    const client = createClient()
    const requests: URL[] = []
    server.use(
      http.get('/api/infra/v1/network/graph/resilience', ({ request }) => {
        requests.push(new URL(request.url))
        return HttpResponse.json(makeResilienceResponse())
      }),
    )
    const cityParams: NetworkResilienceParams = { fail_city_id: 1 }
    const cityHook = renderHook(
      ({ value }: { value: NetworkResilienceParams }) =>
        useNetworkResilience(value),
      { initialProps: { value: cityParams }, wrapper: wrapperFor(client) },
    )
    await waitFor(() => expect(cityHook.result.current.data).toBeDefined())
    expect(requests).toHaveLength(1)
    expect(Object.fromEntries(requests[0]!.searchParams)).toEqual({
      fail_city_id: '1',
    })
    expect(
      client.getQueryCache().find({
        queryKey: ['network', 'graph', 'resilience', cityParams],
      }),
    ).toBeDefined()

    cityHook.rerender({ value: { fail_country: 'PL' } as NetworkResilienceParams })
    await waitFor(() => expect(requests).toHaveLength(2))
    expect(Object.fromEntries(requests[1]!.searchParams)).toEqual({
      fail_country: 'PL',
    })

    const idleHook = renderHook(
      ({ value }: { value: NetworkResilienceParams }) =>
        useNetworkResilience(value),
      {
        initialProps: {
          value: {
            fail_city_id: 1,
            fail_route_id: 31,
          } as NetworkResilienceParams,
        },
        wrapper: wrapperFor(client),
      },
    )
    expect(idleHook.result.current.fetchStatus).toBe('idle')
    idleHook.rerender({ value: {} as NetworkResilienceParams })
    expect(idleHook.result.current.fetchStatus).toBe('idle')
    idleHook.rerender({ value: { fail_route_id: 0 } as NetworkResilienceParams })
    expect(idleHook.result.current.fetchStatus).toBe('idle')
    idleHook.rerender({ value: { fail_country: 'pol' } as NetworkResilienceParams })
    expect(idleHook.result.current.fetchStatus).toBe('idle')
    expect(requests).toHaveLength(2)
  })

  it('propagates AbortSignal for graph paths and resilience queries', async () => {
    const client = createClient()
    const signals: AbortSignal[] = []
    const waitForAbort = async (request: Request) => {
      signals.push(request.signal)
      await new Promise<void>((resolve) => {
        if (request.signal.aborted) {
          resolve()
          return
        }
        request.signal.addEventListener('abort', () => resolve(), {
          once: true,
        })
      })
      return HttpResponse.json(makePathSearchResponse())
    }
    server.use(
      http.get('/api/infra/v1/network/graph/paths', async ({ request }) => {
        await waitForAbort(request)
        return HttpResponse.json(makePathSearchResponse())
      }),
      http.get('/api/infra/v1/network/graph/resilience', async ({ request }) => {
        await waitForAbort(request)
        return HttpResponse.json(makeResilienceResponse())
      }),
    )
    const pathsHook = renderHook(
      () =>
        useNetworkGraphPaths({
          from_city_id: 1,
          to_city_id: 2,
        }),
      { wrapper: wrapperFor(client) },
    )
    const resilienceHook = renderHook(
      () => useNetworkResilience({ fail_city_id: 1 }),
      { wrapper: wrapperFor(client) },
    )
    await waitFor(() => expect(signals).toHaveLength(2))
    pathsHook.unmount()
    resilienceHook.unmount()
    await waitFor(() => {
      expect(signals.every((signal) => signal.aborted)).toBe(true)
    })
  })

})
