import { act, waitFor } from '@testing-library/react'
import { http, HttpResponse } from 'msw'
import type { ForwardedRef } from 'react'
import { useLocation } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { MapPage } from '@/routes/MapPage'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

const mapProps = vi.hoisted(() => ({
  current: null as Record<string, unknown> | null,
  renders: 0,
}))

function recordMapProps(props: Record<string, unknown>) {
  mapProps.current = props
  mapProps.renders += 1
}

vi.mock('@/features/map/MapView', async () => {
  const React = await import('react')

  return {
    MapView: React.forwardRef(function MockMapView(
      props: Record<string, unknown>,
      ref: ForwardedRef<{ flyTo: () => void }>,
    ) {
      recordMapProps(props)
      React.useImperativeHandle(ref, () => ({ flyTo: () => {} }), [])

      return React.createElement('div', { 'data-testid': 'map-view' })
    }),
  }
})

function LocationProbe() {
  const location = useLocation()
  return (
    <div data-testid="location-probe">
      {location.pathname + location.search}
    </div>
  )
}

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
  mapProps.renders = 0
  server.use(
    http.get('/api/v1/propagation/drap/grid', ({ request }) => {
      gridRequests.push(new URL(request.url))
      return HttpResponse.json(drapGridResponse())
    }),
  )
})

describe('MapPage D-RAP grid fetching', () => {
  it('does not request the grid in historical mode', async () => {
    const { queryClient } = renderWithProviders(<MapPage />, {
      route: '/map?as_of=2026-09-30&layers=drap-haf',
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
    renderWithProviders(<MapPage />, { route: '/map?layers=drap-haf' })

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

  it('writes a camera move to the URL without rerendering the map tree', async () => {
    renderWithProviders(
      <>
        <MapPage />
        <LocationProbe />
      </>,
      { route: '/map' },
    )

    await waitFor(() => {
      expect(mapProps.current).not.toBeNull()
    })
    const rendersBefore = mapProps.renders
    const onViewChange = mapProps.current?.onViewChange as (view: {
      lat: number
      lon: number
      zoom: number
      bbox: string
    }) => void

    act(() => {
      onViewChange({
        lat: 51.25,
        lon: 20.75,
        zoom: 8,
        bbox: '19.8,50.4,21.7,52.1',
      })
    })

    await waitFor(() => {
      expect(document.querySelector('[data-testid="location-probe"]')).toHaveTextContent(
        '/map?lat=51.25&lon=20.75&z=8',
      )
    })
    expect(mapProps.renders).toBe(rendersBefore)
  })
})
