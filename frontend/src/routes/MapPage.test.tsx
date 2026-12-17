import { act, fireEvent, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { useEffect, type ForwardedRef } from 'react'
import { useLocation } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import {
  MapUiProvider,
  useMapUiActions,
  useMapUiSearchFocusNonce,
  useMapUiLayersOpen,
  useMapUiLosForm,
  type MapUiActions,
} from '@/features/map/MapUiProvider'
import { MapPage, MapPageContent } from '@/routes/MapPage'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { GeoPoint } from '@/types/api'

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

function ActionsCapture({
  onActions,
}: {
  onActions: (actions: MapUiActions) => void
}) {
  const actions = useMapUiActions()

  useEffect(() => {
    onActions(actions)
  }, [actions, onActions])

  return null
}

function NarrowEphemeralProbes() {
  const layersOpen = useMapUiLayersOpen()
  const searchFocusNonce = useMapUiSearchFocusNonce()
  const losForm = useMapUiLosForm()

  return (
    <>
      <output data-testid="layers-open-probe">{String(layersOpen)}</output>
      <output data-testid="search-focus-probe">{searchFocusNonce}</output>
      <output data-testid="los-form-probe">
        {`${losForm.losStationId ?? ''}:${losForm.losChannelKey ?? ''}:${
          losForm.losTarget
            ? `${losForm.losTarget.lat},${losForm.losTarget.lon}`
            : ''
        }`}
      </output>
    </>
  )
}

/**
 * Mounts the real MapUiProvider directly so the test can drive actions while
 * still letting renderWithProviders skip adding an unused outer provider.
 */
const MapPageContentHarness = Object.assign(
  function MapPageContentHarness({
    onActions,
  }: {
    onActions: (actions: MapUiActions) => void
  }) {
    return (
      <MapUiProvider>
        <MapPageContent />
        <NarrowEphemeralProbes />
        <ActionsCapture onActions={onActions} />
      </MapUiProvider>
    )
  },
  { ownsMapUiProvider: true as const },
)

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

  it('keeps MapPageContent and MapView stable for unrelated ephemeral slices', async () => {
    const actionsRef: { current: MapUiActions | null } = { current: null }

    renderWithProviders(
      <MapPageContentHarness
        onActions={(capturedActions) => {
          actionsRef.current = capturedActions
        }}
      />,
      { route: '/map?panel=stations' },
    )

    await waitFor(() => {
      expect(mapProps.current).not.toBeNull()
    })
    const searchInput = await screen.findByRole('searchbox', {
      name: 'Szukaj stacji',
    })
    const rendersBefore = mapProps.renders
    const layersButton = screen.getByRole('button', {
      name: /Warstwy/,
      hidden: true,
    })
    expect(layersButton).toHaveAttribute('aria-expanded', 'false')

    act(() => actionsRef.current?.requestSearchFocus())
    expect(screen.getByTestId('search-focus-probe')).toHaveTextContent('1')
    expect(searchInput).toHaveFocus()
    expect(mapProps.renders).toBe(rendersBefore)

    act(() => actionsRef.current?.setLosTarget({ lat: 52.1, lon: 21.3 }))
    expect(screen.getByTestId('los-form-probe')).toHaveTextContent(
      ':52.1,21.3',
    )
    expect(screen.getByLabelText('Szerokość docelowa')).toHaveValue(52.1)
    expect(mapProps.renders).toBe(rendersBefore)

    act(() => actionsRef.current?.setLayersOpen(true))
    expect(layersButton).toHaveAttribute('aria-expanded', 'true')
    expect(screen.getByTestId('layers-open-probe')).toHaveTextContent('true')
    expect(mapProps.renders).toBe(rendersBefore)
  })
})

describe('MapPage measurement tool', () => {
  it('accumulates measure clicks without disarming, shows the result, and clears on Escape', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapPage />, { route: '/map' })

    await waitFor(() => {
      expect(mapProps.current).not.toBeNull()
    })

    await user.click(screen.getByRole('button', { name: 'Pomiar' }))

    await waitFor(() => {
      expect(mapProps.current?.tool).toBe('measure')
      expect(mapProps.current?.measure).toEqual({
        mode: 'distance',
        points: [],
        radiusKm: null,
      })
    })

    const onMapPoint = mapProps.current?.onMapPoint as (
      point: GeoPoint,
    ) => void
    act(() => onMapPoint({ lat: 52.2297, lon: 21.0122 }))
    act(() => onMapPoint({ lat: 50.0647, lon: 19.945 }))

    await waitFor(() => {
      expect(mapProps.current?.tool).toBe('measure')
      expect(mapProps.current?.measure).toEqual({
        mode: 'distance',
        points: [
          { lat: 52.2297, lon: 21.0122 },
          { lat: 50.0647, lon: 19.945 },
        ],
        radiusKm: null,
      })
    })
    expect(await screen.findByTestId('measure-panel')).toBeInTheDocument()
    expect(screen.getByTestId('measure-distance')).toHaveTextContent(/252/)

    fireEvent.keyDown(window, { key: 'Escape' })

    await waitFor(() => {
      expect(mapProps.current?.tool).toBe('none')
      expect(mapProps.current?.measure).toBeNull()
    })
    expect(screen.queryByTestId('measure-panel')).not.toBeInTheDocument()
  })

  it('clears the measurement when another map tool is chosen', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapPage />, { route: '/map' })

    await waitFor(() => {
      expect(mapProps.current).not.toBeNull()
    })

    await user.click(screen.getByRole('button', { name: 'Pomiar' }))
    await waitFor(() => {
      expect(mapProps.current?.tool).toBe('measure')
    })

    await user.click(screen.getByRole('button', { name: 'Skan obszaru' }))

    await waitFor(() => {
      expect(mapProps.current?.tool).toBe('scan')
      expect(mapProps.current?.measure).toBeNull()
    })
  })
})
