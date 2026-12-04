import { waitFor } from '@testing-library/react'
import { http, HttpResponse } from 'msw'
import type { ForwardedRef } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { MapPage } from '@/routes/MapPage'
import { useUiStore } from '@/stores/ui'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

const mapProps = vi.hoisted(() => ({
  current: null as Record<string, unknown> | null,
}))

vi.mock('@/features/map/MapView', async () => {
  const React = await import('react')

  return {
    MapView: React.forwardRef(function MockMapView(
      props: Record<string, unknown>,
      ref: ForwardedRef<{ flyTo: () => void }>,
    ) {
      mapProps.current = props
      React.useImperativeHandle(ref, () => ({ flyTo: () => {} }), [])

      return React.createElement('div', { 'data-testid': 'map-view' })
    }),
  }
})

const gridRequests: URL[] = []

function drapGridResponse() {
  return {
    type: 'FeatureCollection',
    source_key: 'NOAA_SWPC',
    generated_at: '2026-12-04T09:40:00Z',
    as_of: '2026-12-04T09:31:00Z',
    stale: false,
    bbox: [14.1, 49, 24.2, 54.9],
    step: 1,
    count: 1,
    features: [
      {
        type: 'Feature',
        geometry: {
          type: 'Polygon',
          coordinates: [
            [
              [20.9, 51.9],
              [21.1, 51.9],
              [21.1, 52.1],
              [20.9, 52.1],
              [20.9, 51.9],
            ],
          ],
        },
        properties: {
          haf_mhz: 7.2,
          lat: 52,
          lon: 21,
          valid_at: '2026-12-04T09:31:00Z',
        },
      },
    ],
  }
}

beforeEach(() => {
  gridRequests.length = 0
  mapProps.current = null
  useUiStore.setState(useUiStore.getInitialState(), true)
  server.use(
    http.get('/api/v1/propagation/drap/grid', ({ request }) => {
      gridRequests.push(new URL(request.url))
      return HttpResponse.json(drapGridResponse())
    }),
  )
})

describe('MapPage D-RAP grid fetching', () => {
  it('does not request the grid in historical mode', async () => {
    const initialFilters = useUiStore.getInitialState().filters
    useUiStore.setState({
      asOf: '2026-09-30',
      filters: { ...initialFilters, showDrapHaf: true },
    })

    const { queryClient } = renderWithProviders(<MapPage />, {
      route: '/map',
    })

    // The companion test proves the enabled toggle fetches in current mode.
    // Here the layer is on but historical mode must keep the query disabled.
    await waitFor(() => {
      expect(mapProps.current).toMatchObject({
        asOf: '2026-09-30',
        drapGrid: null,
        filters: expect.objectContaining({ showDrapHaf: true }),
      })
    })

    const gridQueries = queryClient
      .getQueryCache()
      .findAll({ queryKey: ['propagation-drap-grid'] })
    expect(gridQueries).toHaveLength(1)
    expect(gridQueries[0]?.state.fetchStatus).toBe('idle')
    expect(gridQueries[0]?.state.data).toBeUndefined()
    expect(gridRequests).toHaveLength(0)
  })

  it('requests the current grid when the D-RAP layer is enabled', async () => {
    const initialFilters = useUiStore.getInitialState().filters
    useUiStore.setState({
      filters: { ...initialFilters, showDrapHaf: true },
    })

    renderWithProviders(<MapPage />, { route: '/map' })

    await waitFor(() => {
      expect(gridRequests).toHaveLength(1)
    })

    const request = gridRequests[0]
    expect(request.pathname).toBe('/api/v1/propagation/drap/grid')
    expect(request.searchParams.get('bbox')).toBe('14.1,49,24.2,54.9')
    expect(request.searchParams.get('step')).toBe('1')

    await waitFor(() => {
      expect(mapProps.current?.drapGrid).not.toBeNull()
    })
  })
})
