import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { renderHook, waitFor } from '@testing-library/react'
import { HttpResponse, http } from 'msw'
import type { ReactNode } from 'react'
import { describe, expect, it } from 'vitest'

import { server } from '@/test/msw'

import {
  useNetworkAnalytics,
  useNetworkCities,
  useNetworkCity,
  useNetworkFacilities,
  useNetworkIxps,
  useNetworkSources,
} from './useNetwork'
import {
  GEONAMES_SOURCE,
  makeAnalytics,
  makeCityDetail,
  makeCitySummary,
  makeFacility,
  makeIxp,
  makePage,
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
})
