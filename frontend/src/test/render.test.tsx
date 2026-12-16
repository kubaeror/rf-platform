import { act, render as rtlRender, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import App from '@/App'
import {
  useMapUi,
  type MapUiInitialState,
} from '@/features/map/MapUiProvider'
import { MapPage } from '@/routes/MapPage'

import {
  getRenderedMapUi,
  MapUiTestProvider,
  renderWithProviders,
  seedRenderedMapUi,
} from './render'

vi.mock('@/features/map/MapView', async () => {
  const React = await import('react')

  return {
    MapView: React.forwardRef(function MockMapView() {
      return React.createElement('div', { 'data-testid': 'map-view' })
    }),
  }
})

function MapStateProbe() {
  const ui = useMapUi()
  return (
    <output data-testid="map-state">
      {ui.panel}:{String(ui.filters.showAprs)}
    </output>
  )
}

describe('map UI test harness', () => {
  it('does not wrap a MapPage that owns its own provider in a stale outer provider', async () => {
    renderWithProviders(<MapPage />, { route: '/map' })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    expect(() => getRenderedMapUi()).toThrow(
      'No MapUiProvider is mounted in this render',
    )
  })

  it('injects a mapUi seed into a fragment-wrapped MapPage', async () => {
    renderWithProviders(
      <>
        <MapPage />
      </>,
      { route: '/map', mapUi: { layersOpen: true, mapTool: 'los' } },
    )

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: /Warstwy/, hidden: true }),
    ).toHaveAttribute('aria-expanded', 'true')
    expect(
      screen.getByRole('button', { name: 'Linia LOS', hidden: true }),
    ).toHaveAttribute('aria-pressed', 'true')
  })

  it('injects a mapUi seed into a MapPage nested in fragment arrays', async () => {
    renderWithProviders(
      <>
        <span>kontekst</span>
        {[<MapPage key="map" />]}
      </>,
      { route: '/map', mapUi: { layersOpen: true, mapTool: 'los' } },
    )

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: /Warstwy/, hidden: true }),
    ).toHaveAttribute('aria-expanded', 'true')
    expect(
      screen.getByRole('button', { name: 'Linia LOS', hidden: true }),
    ).toHaveAttribute('aria-pressed', 'true')
  })

  it('throws a clear harness error when a mapUi seed cannot be injected', () => {
    expect(() =>
      renderWithProviders(<App />, {
        route: '/map',
        mapUi: { panel: 'los' },
      }),
    ).toThrow(/cannot inject a mapUi seed/)
  })

  it('captures the active provider state and clears the probe on unmount', async () => {
    seedRenderedMapUi({ panel: 'los', filters: { showAprs: true } })
    const view = renderWithProviders(<MapStateProbe />)

    expect(screen.getByTestId('map-state')).toHaveTextContent('los:true')
    expect(getRenderedMapUi().panel).toBe('los')
    expect(getRenderedMapUi().filters.showAprs).toBe(true)

    act(() => {
      getRenderedMapUi().setPanel('scanner')
    })

    expect(await screen.findByText('scanner:true')).toBeInTheDocument()
    expect(getRenderedMapUi().panel).toBe('scanner')

    view.unmount()
    expect(() => getRenderedMapUi()).toThrow(
      'No MapUiProvider is mounted in this render',
    )
  })

  it('consumes a seeded initial state once without leaking into the next render', () => {
    seedRenderedMapUi({ panel: 'los' })
    const first = renderWithProviders(<MapStateProbe />)
    expect(screen.getByTestId('map-state')).toHaveTextContent('los:false')
    first.unmount()

    const second = renderWithProviders(<MapStateProbe />)
    expect(screen.getByTestId('map-state')).toHaveTextContent('stations:false')
    expect(getRenderedMapUi().panel).toBe('stations')

    second.unmount()
    expect(() => getRenderedMapUi()).toThrow(
      'No MapUiProvider is mounted in this render',
    )
  })

  it('scopes direct MapUiTestProvider probes, consumes one seed, and clears on unmount', () => {
    seedRenderedMapUi({ panel: 'los' } satisfies MapUiInitialState)
    const view = rtlRender(
      <MapUiTestProvider>
        <MapStateProbe />
      </MapUiTestProvider>,
    )

    expect(screen.getByTestId('map-state')).toHaveTextContent('los:false')
    expect(getRenderedMapUi().panel).toBe('los')
    view.unmount()
    expect(() => getRenderedMapUi()).toThrow(
      'No MapUiProvider is mounted in this render',
    )

    rtlRender(
      <MapUiTestProvider>
        <MapStateProbe />
      </MapUiTestProvider>,
    )
    expect(screen.getByTestId('map-state')).toHaveTextContent('stations:false')
  })
})
