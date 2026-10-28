import { render, waitFor } from '@testing-library/react'
import { createRef } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { UNAUTHORIZED_EVENT } from '@/lib/api'
import type { MapFilters } from '@/stores/ui'
import type { StationDetail } from '@/types/api'

import { MapView, type MapHandle, type MapViewProps } from './MapView'
import {
  LAYER_IDS,
  stationFilterExpression,
} from './mapLayers'
import { buildTileUrl, SOURCE_IDS } from './mapSources'

const mocks = vi.hoisted(() => {
  const handlers: Record<string, (event: unknown) => void> = {}
  const sources: Record<
    string,
    { setTiles: ReturnType<typeof vi.fn>; setData: ReturnType<typeof vi.fn> }
  > = {}
  const mapOptions: unknown[] = []

  const map = {
    addControl: vi.fn(),
    addSource: vi.fn(),
    getSource: vi.fn((id: string) => sources[id]),
    addLayer: vi.fn(),
    getLayer: vi.fn(() => ({ id: 'layer' })),
    removeLayer: vi.fn(),
    removeSource: vi.fn(),
    setFilter: vi.fn(),
    setLayoutProperty: vi.fn(),
    on: vi.fn((type: string, handler: (event: unknown) => void) => {
      handlers[type] = handler
    }),
    off: vi.fn(),
    remove: vi.fn(),
    getCanvas: vi.fn(() => ({ style: {} })),
    queryRenderedFeatures: vi.fn(() => [] as unknown[]),
    unproject: vi.fn(() => ({ lat: 52, lon: 19 })),
    getCenter: vi.fn(() => ({ lat: 52.2, lng: 21.0 })),
    getZoom: vi.fn(() => 7),
    getBounds: vi.fn(() => ({
      toArray: () => [
        [14, 49],
        [24.2, 54.9],
      ],
    })),
    flyTo: vi.fn(),
    project: vi.fn(() => ({ x: 0, y: 0 })),
  }

  const popup = {
    setLngLat: vi.fn(),
    setHTML: vi.fn(),
    addTo: vi.fn(),
    remove: vi.fn(),
  }
  popup.setLngLat.mockReturnValue(popup)
  popup.setHTML.mockReturnValue(popup)
  popup.addTo.mockReturnValue(popup)

  const Popup = vi.fn(function () {
    return popup
  })
  const NavigationControl = vi.fn(function () {
    return { onAdd: vi.fn(), onRemove: vi.fn() }
  })
  const ScaleControl = vi.fn(function () {
    return { onAdd: vi.fn(), onRemove: vi.fn() }
  })
  const AttributionControl = vi.fn(function () {
    return { onAdd: vi.fn(), onRemove: vi.fn() }
  })
  const Map = vi.fn(function (this: unknown, options: unknown) {
    mapOptions.push(options)
    return map
  })

  return {
    handlers,
    sources,
    mapOptions,
    map,
    popup,
    Popup,
    Map,
    NavigationControl,
    ScaleControl,
    AttributionControl,
  }
})

vi.mock('maplibre-gl', () => ({
  Map: mocks.Map,
  Popup: mocks.Popup,
  NavigationControl: mocks.NavigationControl,
  ScaleControl: mocks.ScaleControl,
  AttributionControl: mocks.AttributionControl,
}))

const EMPTY_FILTERS: MapFilters = {
  kinds: [],
  statuses: [],
  sourceTypes: [],
  showStations: true,
  showLinks: true,
  showNetworkSites: true,
  showLabels: true,
}

function makeProps(overrides: Partial<MapViewProps> = {}): MapViewProps {
  return {
    asOf: null,
    filters: EMPTY_FILTERS,
    selectedStation: null,
    scanArea: null,
    losLine: null,
    tool: 'none',
    onSelectStation: vi.fn(),
    onMapPoint: vi.fn(),
    onViewChange: vi.fn(),
    ...overrides,
  }
}

async function waitForMap() {
  await waitFor(() => {
    expect(mocks.map.addSource).toHaveBeenCalled()
  })
}

beforeEach(() => {
  vi.clearAllMocks()
  for (const key of Object.keys(mocks.handlers)) {
    delete mocks.handlers[key]
  }
  mocks.mapOptions.length = 0
  for (const sourceId of Object.values(SOURCE_IDS)) {
    mocks.sources[sourceId] = { setTiles: vi.fn(), setData: vi.fn() }
  }
  mocks.sources['selected-station'] = { setTiles: vi.fn(), setData: vi.fn() }
  mocks.sources['scan-area'] = { setTiles: vi.fn(), setData: vi.fn() }
  mocks.sources['los-line'] = { setTiles: vi.fn(), setData: vi.fn() }
  mocks.map.queryRenderedFeatures.mockReturnValue([])
  mocks.popup.setHTML.mockClear()
  mocks.popup.addTo.mockClear()
})

afterEach(() => {
  vi.restoreAllMocks()
})

describe('buildTileUrl', () => {
  it('builds the live MVT template for a layer', () => {
    expect(buildTileUrl('stations', null)).toBe(
      '/api/v1/map/tiles/stations/{z}/{x}/{y}.mvt',
    )
    expect(buildTileUrl('network_sites', null)).toBe(
      '/api/v1/map/tiles/network_sites/{z}/{x}/{y}.mvt',
    )
  })

  it('appends the snapshot date when travelling in time', () => {
    expect(buildTileUrl('stations', '2026-09-30')).toBe(
      '/api/v1/map/tiles/stations/{z}/{x}/{y}.mvt?as_of=2026-09-30',
    )
  })
})

describe('stationFilterExpression', () => {
  it('returns null when no filter is selected', () => {
    expect(stationFilterExpression(EMPTY_FILTERS)).toBeNull()
  })

  it('combines kinds, statuses and source types with all/in/get', () => {
    expect(
      stationFilterExpression({
        ...EMPTY_FILTERS,
        kinds: ['BASE', 'MOBILE'],
        statuses: ['ACTIVE'],
        sourceTypes: ['UKE'],
      }),
    ).toEqual([
      'all',
      ['in', ['get', 'station_kind'], ['literal', ['BASE', 'MOBILE']]],
      ['in', ['get', 'status'], ['literal', ['ACTIVE']]],
      ['in', ['get', 'source_type'], ['literal', ['UKE']]],
    ])
  })
})

describe('MapView', () => {
  it('adds the three MVT sources and their layers', async () => {
    render(<MapView {...makeProps()} />)

    await waitForMap()

    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.stations,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildTileUrl('stations', null)],
        tileSize: 512,
        maxzoom: 14,
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.links,
      expect.objectContaining({ type: 'vector' }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.network_sites,
      expect.objectContaining({ type: 'vector' }),
    )

    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.stationCircles,
        type: 'circle',
        source: SOURCE_IDS.stations,
        'source-layer': 'stations',
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.stationLabels,
        type: 'symbol',
        source: SOURCE_IDS.stations,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.linkLines,
        type: 'line',
        source: SOURCE_IDS.links,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.networkSiteCircles,
        type: 'circle',
        source: SOURCE_IDS.network_sites,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({ id: LAYER_IDS.selectedHalo }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({ id: LAYER_IDS.scanCircle }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({ id: LAYER_IDS.losLine }),
    )

    expect(mocks.map.addControl).toHaveBeenCalledTimes(3)
  })

  it('selects a station when a station feature is clicked', async () => {
    const onSelectStation = vi.fn()
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { id: 'station-1' },
        layer: { id: LAYER_IDS.stationCircles },
      },
    ])

    render(<MapView {...makeProps({ onSelectStation })} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(onSelectStation).toHaveBeenCalledWith('station-1')
  })

  it('selects a station when a link feature is clicked', async () => {
    const onSelectStation = vi.fn()
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { id: 'link-1' },
        layer: { id: LAYER_IDS.linkLines },
      },
    ])

    render(<MapView {...makeProps({ onSelectStation })} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(onSelectStation).toHaveBeenCalledWith('link-1')
  })

  it('reports a map point when a drawing tool is active', async () => {
    const onMapPoint = vi.fn()

    render(<MapView {...makeProps({ tool: 'scan', onMapPoint })} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.1, lng: 21.3 },
    })

    expect(onMapPoint).toHaveBeenCalledWith({ lat: 52.1, lon: 21.3 })
  })

  it('does not report a map point without an active tool', async () => {
    const onMapPoint = vi.fn()

    render(<MapView {...makeProps({ onMapPoint })} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.1, lng: 21.3 },
    })

    expect(onMapPoint).not.toHaveBeenCalled()
  })

  it('opens a popup with the network-site tile properties', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          network_type: 'GSM-R',
          site_ref: 'SITE-42',
          status: 'ACTIVE',
          location_name: 'Warszawa Centrum',
        },
        layer: { id: LAYER_IDS.networkSiteCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(mocks.popup.setLngLat).toHaveBeenCalledWith({
      lat: 52.2,
      lng: 21.0,
    })
    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('GSM-R')
    expect(html).toContain('SITE-42')
    expect(html).toContain('ACTIVE')
    expect(html).toContain('Warszawa Centrum')
    expect(mocks.popup.addTo).toHaveBeenCalledWith(mocks.map)
  })

  it('updates the source tile templates when asOf changes', async () => {
    const props = makeProps()
    const { rerender } = render(<MapView {...props} />)
    await waitForMap()

    mocks.sources[SOURCE_IDS.stations]?.setTiles.mockClear()
    mocks.sources[SOURCE_IDS.links]?.setTiles.mockClear()
    mocks.sources[SOURCE_IDS.network_sites]?.setTiles.mockClear()

    rerender(<MapView {...props} asOf="2026-09-30" />)

    await waitFor(() => {
      expect(
        mocks.sources[SOURCE_IDS.stations]?.setTiles,
      ).toHaveBeenCalledWith([buildTileUrl('stations', '2026-09-30')])
    })
    expect(mocks.sources[SOURCE_IDS.links]?.setTiles).toHaveBeenCalledWith([
      buildTileUrl('links', '2026-09-30'),
    ])
    expect(mocks.sources[SOURCE_IDS.network_sites]?.setTiles).toHaveBeenCalledWith(
      [buildTileUrl('network_sites', '2026-09-30')],
    )
  })

  it('dispatches rf:unauthorized when the map reports a 401', async () => {
    const listener = vi.fn()
    window.addEventListener(UNAUTHORIZED_EVENT, listener)

    try {
      render(<MapView {...makeProps()} />)
      await waitForMap()

      mocks.handlers.error({ error: { status: 401 } })

      expect(listener).toHaveBeenCalledTimes(1)
    } finally {
      window.removeEventListener(UNAUTHORIZED_EVENT, listener)
    }
  })

  it('ignores non-401 map errors', async () => {
    const listener = vi.fn()
    window.addEventListener(UNAUTHORIZED_EVENT, listener)

    try {
      render(<MapView {...makeProps()} />)
      await waitForMap()

      mocks.handlers.error({ error: { status: 500 } })

      expect(listener).not.toHaveBeenCalled()
    } finally {
      window.removeEventListener(UNAUTHORIZED_EVENT, listener)
    }
  })

  it('hides station layers when the filter toggle is off', async () => {
    render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showStations: false },
        })}
      />,
    )
    await waitForMap()

    expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.stationCircles,
      'visibility',
      'none',
    )
    expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.stationLabels,
      'visibility',
      'none',
    )
  })

  it('reports the view after the map moves', async () => {
    const onViewChange = vi.fn()

    render(<MapView {...makeProps({ onViewChange })} />)
    await waitForMap()

    mocks.handlers.moveend({})

    expect(onViewChange).toHaveBeenCalledWith({
      lat: 52.2,
      lon: 21.0,
      zoom: 7,
      bbox: '14,49,24.2,54.9',
    })
  })

  it('updates the selection, scan and LOS overlay sources', async () => {
    const props = makeProps()
    const { rerender } = render(<MapView {...props} />)
    await waitForMap()

    const selectedStation = {
      id: 'station-1',
      station_name: 'Test',
      callsign: 'SP1TST',
      location: { lat: 52.2297, lon: 21.0122 },
      coverage_radius_km: 10,
    } as unknown as StationDetail

    rerender(
      <MapView
        {...props}
        selectedStation={selectedStation}
        scanArea={{ lat: 52.1, lon: 21.1, radiusKm: 25 }}
        losLine={{
          from: { lat: 52.1, lon: 21.1 },
          to: { lat: 52.3, lon: 21.4 },
          clear: true,
        }}
      />,
    )

    await waitFor(() => {
      const last =
        mocks.sources['selected-station']?.setData.mock.calls.at(-1)?.[0]
      expect(last?.features).toHaveLength(1)
    })
    await waitFor(() => {
      const last = mocks.sources['scan-area']?.setData.mock.calls.at(-1)?.[0]
      expect(last?.features).toHaveLength(1)
    })
    await waitFor(() => {
      const last = mocks.sources['los-line']?.setData.mock.calls.at(-1)?.[0]
      expect(last?.features).toHaveLength(1)
    })

    const selected =
      mocks.sources['selected-station']?.setData.mock.calls.at(-1)?.[0]
    expect(selected).toMatchObject({
      type: 'FeatureCollection',
      features: [
        {
          properties: { id: 'station-1', callsign: 'SP1TST' },
          geometry: { type: 'Polygon' },
        },
      ],
    })
    expect(selected.features[0].geometry.coordinates[0]).toHaveLength(65)

    const scan = mocks.sources['scan-area']?.setData.mock.calls.at(-1)?.[0]
    expect(scan.features[0].geometry.coordinates[0]).toHaveLength(65)

    const los = mocks.sources['los-line']?.setData.mock.calls.at(-1)?.[0]
    expect(los.features[0].properties).toEqual({ clear: true })
    expect(los.features[0].geometry.coordinates).toEqual([
      [21.1, 52.1],
      [21.4, 52.3],
    ])
  })

  it('flies to a point through the imperative handle', async () => {
    const ref = createRef<MapHandle>()

    render(<MapView {...makeProps()} ref={ref} />)
    await waitForMap()

    ref.current?.flyTo({ lat: 52.2297, lon: 21.0122 }, 11)

    expect(mocks.map.flyTo).toHaveBeenCalledWith({
      center: [21.0122, 52.2297],
      zoom: 11,
    })
  })
})
