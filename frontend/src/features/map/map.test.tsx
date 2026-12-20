import {
  act,
  fireEvent,
  render as rtlRender,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import {
  createExpression,
  validateStyleMin,
} from '@maplibre/maplibre-gl-style-spec'
import { http, HttpResponse } from 'msw'
import { createRef, useEffect, useState, type ReactNode } from 'react'
import userEvent from '@testing-library/user-event'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { BtsMapPopover } from '@/features/bts/BtsMapPopover'
import { BTS_OPENCELLID_ATTRIBUTION } from '@/features/bts/bts'
import {
  MapUiProvider,
  useMapUi,
  type MapUiInitialState,
} from '@/features/map/MapUiProvider'
import {
  createDefaultMapFilters,
  type MapFilters,
} from '@/features/map/mapUiState'
import { MapPage } from '@/routes/MapPage'

import {
  AIR_QUALITY_ATTRIBUTION,
  AIR_QUALITY_COLORS,
  AIR_QUALITY_MISSING_COLOR,
} from '@/features/environment/airQuality'
import {
  DAB_ATTRIBUTION,
  DAB_LICENSE,
  DAB_SCOPE_COLORS,
  DAB_SCOPE_LEGEND,
  DAB_SOURCE_LINK_LABEL,
  DAB_SOURCE_URL,
} from '@/features/broadcast/dab'
import {
  DVB_ATTRIBUTION,
  DVB_LICENSE,
  DVB_SCOPE_COLORS,
  DVB_SCOPE_LEGEND,
} from '@/features/broadcast/dvb'
import {
  AMATEUR_PZK_ATTRIBUTION,
  AMATEUR_STATUS_COLORS,
  AMATEUR_STATUS_LEGEND,
} from '@/features/amateur/amateur'
import {
  ATLAS_APPROXIMATE_NOTE,
  ATLAS_ATTRIBUTION,
  ATLAS_STATUS_COLORS,
  ATLAS_STATUS_LEGEND,
} from '@/features/atlas/atlas'
import {
  CELLS_APPROXIMATE_NOTE,
  CELLS_ATTRIBUTION,
  CELLS_LAYER_LABEL,
  CELLS_LAYER_MIN_ZOOM,
  CELLS_SCOPE_NOTE,
  CELLS_ZOOM_NOTE,
  CELL_RADIO_COLORS,
  CELL_RADIO_LEGEND,
} from '@/features/cells/cells'
import {
  CELESTRAK_ATTRIBUTION,
  SATELLITE_POSITIONS_LAYER_LABEL,
  SATELLITE_POSITIONS_MIN_ZOOM,
  SATELLITE_POSITIONS_NOTE,
} from '@/features/satellites/satellitePositions'
import {
  MARITIME_BATHYMETRY_ATTRIBUTION,
  MARITIME_DEPTH_LEGEND,
  MARITIME_EUNIS_LEVEL2_LEGEND,
  MARITIME_HABITATS_ATTRIBUTION,
  MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION,
  MARITIME_RESTRICTION_LEGEND,
  MARITIME_SIPAM_ATTRIBUTION,
  MARITIME_WIND_STATUS_LEGEND,
} from '@/features/maritime/maritime'
import { UNAUTHORIZED_EVENT } from '@/lib/api'
import {
  LORAWAN_ATTRIBUTION,
  LORAWAN_PENDING_TITLE,
} from '@/lib/lorawan'
import { formatDateTime } from '@/lib/format'
import { server } from '@/test/msw'
import { ConfigTestProvider } from '@/test/config'
import { getRenderedMapUi, renderWithProviders } from '@/test/render'
import { ThemeProvider, useTheme } from '@/theme/ThemeProvider'
import type {
  BtsSiteDetail,
  BtsSiteSummary,
  NetworkPath,
  PropagationDrapFeatureCollection,
  SondePosition,
  StationDetail,
} from '@/types/api'

import { MapShellControls } from './MapShellControls'
import { MapView, type MapHandle, type MapViewProps } from './MapView'
import {
  BTS_SITES_LAYER_MIN_ZOOM,
  getMapStyleUrl,
  MAP_TEXT_FONT,
  POLAND_BOUNDS,
  POLISH_MAP_LOCALE,
} from './mapConfig'
import { getMapPalette } from './mapPalette'
import {
  BTS_CLUSTERS_LAYER_LABEL,
  BTS_CLUSTERS_MIN_ZOOM,
  BTS_HEATMAP_LAYER_LABEL,
} from './btsDensity'
import { applyVisibility, BTS_MATCH_STATE_COLORS, LAYER_IDS, LAYER_ORDER, OVERLAY_SOURCE_IDS, stationFilterExpression } from './mapLayers'
import {
  buildCurrentTileUrl,
  buildLiveTileUrl,
  buildTileUrl,
  SOURCE_IDS,
  syncLiveSourceTiles,
  syncSourceTiles,
} from './mapSources'
import { filtersFromLayers, parseMapSearch } from './mapSearch'
import {
  APPROXIMATE_ROUTE_WARNING,
  CLOUDFLARE_RADAR_SAMPLE_NOTE,
  COVERAGE_AGGREGATE_NOTE,
  DECLARED_IXP_CAPACITY_NOTE,
  LANDING_PRECISION_NOTE,
  NETWORK_ATTRIBUTION,
  PATH_APPROXIMATE_WARNING,
  PATH_INCOMPLETE_CAPACITY_NOTE,
  ROUTE_CAPACITY_NOTE,
} from '@/features/network/network'
import {
  COVERAGE_METRIC_LABELS,
  DEFAULT_COVERAGE_METRIC,
  NETWORK_ASN_PRESENCE_MIN_ZOOM,
  NETWORK_CITIES_MIN_ZOOM,
  NETWORK_CITY_BOUNDARIES_MIN_ZOOM,
  NETWORK_CITY_LABELS_MIN_ZOOM,
  NETWORK_CITY_LOCATION_WARNING,
  NETWORK_COVERAGE_MIN_ZOOM,
  NETWORK_ENRICHED_LAYER_LABELS,
  NETWORK_FACILITIES_MIN_ZOOM,
  NETWORK_IXPS_MIN_ZOOM,
  NETWORK_LAYER_LABELS,
  NETWORK_OUTAGE_EVENTS_MIN_ZOOM,
  NETWORK_PERFORMANCE_MIN_ZOOM,
  PATH_HIGHLIGHT_NOTICE,
} from './networkLayers'
import { isNetworkLayer } from './mapFeatureDetails'
import {
  NETWORK_LANDING_POINTS_MIN_ZOOM,
  NETWORK_ROUTES_MIN_ZOOM,
  OPEN_FIBRE_DATA_ATTRIBUTION_NOTE,
  ROUTE_APPROXIMATION_NOTE,
  ROUTE_LAYER_LABELS,
  ROUTE_OSM_ATTRIBUTION,
  ROUTE_WIKIDATA_ATTRIBUTION,
} from './routeLayers'
import { activeMapAttributions } from './MapAttributions'

let latestMapUi: ReturnType<typeof useMapUi> | null = null
let mapUiInitial: MapUiInitialState | undefined
let nextTestViewRequestSeq = 0

function MapUiProbe() {
  const ui = useMapUi()
  useEffect(() => {
    latestMapUi = ui
  }, [ui])
  return null
}

function MapUiWrapper({ children }: { children: ReactNode }) {
  return (
    <ConfigTestProvider experimentalMapLayers>
      <ThemeProvider>
        <MapUiProvider initialState={mapUiInitial}>
          <MapUiProbe />
          {children}
        </MapUiProvider>
      </ThemeProvider>
    </ConfigTestProvider>
  )
}

function currentUi() {
  if (!latestMapUi) {
    throw new Error('MapUiProvider is not mounted')
  }
  return latestMapUi
}

function render(
  ui: Parameters<typeof rtlRender>[0],
  options?: Parameters<typeof rtlRender>[1],
) {
  return rtlRender(ui, { wrapper: MapUiWrapper, ...options })
}

const mocks = vi.hoisted(() => {
  const handlers: Record<string, (event: unknown) => void> = {}
  const onceHandlers: Record<string, () => void> = {}
  const sources: Record<
    string,
    { setTiles: ReturnType<typeof vi.fn>; setData: ReturnType<typeof vi.fn> }
  > = {}
  const mapOptions: unknown[] = []
  let styleLoaded = false

  const map = {
    addControl: vi.fn(),
    addSource: vi.fn(() => {
      if (!styleLoaded) {
        throw new Error('Style is not done loading.')
      }
    }),
    getSource: vi.fn((id: string) => sources[id]),
    addLayer: vi.fn(() => {
      if (!styleLoaded) {
        throw new Error('Style is not done loading.')
      }
    }),
    getLayer: vi.fn(() => ({ id: 'layer' })),
    removeLayer: vi.fn(),
    removeSource: vi.fn(),
    setFilter: vi.fn(),
    setPaintProperty: vi.fn(),
    setLayoutProperty: vi.fn(),
    on: vi.fn((type: string, handler: (event: unknown) => void) => {
      handlers[type] = handler
    }),
    once: vi.fn((type: string, handler: () => void) => {
      onceHandlers[type] = handler
    }),
    off: vi.fn(),
    remove: vi.fn(),
    getCanvas: vi.fn(() => ({ style: {} })),
    queryRenderedFeatures: vi.fn(() => [] as unknown[]),
    unproject: vi.fn(() => ({ lat: 52, lon: 19 })),
    getCenter: vi.fn(() => ({ lat: 52.2, lng: 21.0 })),
    getZoom: vi.fn(() => 7),
    getBearing: vi.fn(() => 0),
    getBounds: vi.fn(() => ({
      toArray: () => [
        [14, 49],
        [24.2, 54.9],
      ],
    })),
    flyTo: vi.fn(),
    jumpTo: vi.fn(),
    project: vi.fn(() => ({ x: 0, y: 0 })),
    setStyle: vi.fn(),
    zoomIn: vi.fn(),
    zoomOut: vi.fn(),
    resetNorth: vi.fn(),
    panBy: vi.fn(),
  }

  const popup = {
    setLngLat: vi.fn(),
    setHTML: vi.fn(),
    addTo: vi.fn(),
    remove: vi.fn(),
    getElement: vi.fn<() => HTMLElement | undefined>(() => undefined),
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
  const supported = vi.fn(() => true)

  const emitStyleLoad = () => {
    styleLoaded = true
    handlers['style.load']?.({})
    onceHandlers['style.load']?.()
  }

  const resetLoadGate = () => {
    styleLoaded = false
    for (const key of Object.keys(onceHandlers)) {
      delete onceHandlers[key]
    }
    delete handlers['style.load']
  }

  return {
    handlers,
    onceHandlers,
    sources,
    mapOptions,
    map,
    popup,
    Popup,
    Map,
    NavigationControl,
    ScaleControl,
    AttributionControl,
    supported,
    emitStyleLoad,
    resetLoadGate,
  }
})

vi.mock('maplibre-gl', () => ({
  Map: mocks.Map,
  Popup: mocks.Popup,
  NavigationControl: mocks.NavigationControl,
  ScaleControl: mocks.ScaleControl,
  AttributionControl: mocks.AttributionControl,
  supported: mocks.supported,
  setWorkerUrl: vi.fn(),
}))

const EMPTY_FILTERS: MapFilters = {
  kinds: [],
  statuses: [],
  sourceTypes: [],
  showStations: true,
  showLinks: true,
  showNetworkSites: true,
  showLiveRepeaters: true,
  showSondes: true,
  showAprs: true,
  showMesh: true,
  showMeshtastic: true,
  showMeshcore: true,
  showWebSdrs: true,
  showHotspots: true,
  showBroadband: true,
  showOsm: true,
  showAirports: true,
  showNavaids: true,
  showAirspaces: true,
  showLorawanGateways: true,
  showDrapHaf: true,
  showAirQuality: true,
  showBroadcastSites: true,
  showBroadcastDvbSites: true,
  showAmateurNodes: true,
  showMaritimeZones: true,
  showMaritimePorts: true,
  showMaritimeFeatures: true,
  showMaritimeBathymetry: true,
  showSeabedHabitats: true,
  showHumanActivities: true,
  showAtlasProbes: true,
  showCellSites: true,
  showBtsSites: true,
  showBtsClusters: true,
  showBtsHeatmap: true,
  showSatellitePositions: true,
  showNetworkCities: true,
  showNetworkCityBoundaries: true,
  showNetworkFacilities: true,
  showNetworkIxps: true,
  showFiberRoutes: true,
  showSubmarineCables: true,
  showSubmarineLandings: true,
  showNetworkPerformance: true,
  showNetworkCoverage: true,
  showNetworkAsnPresence: true,
  showNetworkOutageEvents: true,
  showPathHighlight: true,
  showMaidenheadGrid: false,
  showLabels: true,
}

const MARITIME_LAYER_IDS = [
  LAYER_IDS.maritimeZoneFill,
  LAYER_IDS.maritimeZoneLines,
  LAYER_IDS.maritimePortFill,
  LAYER_IDS.maritimePortLines,
  LAYER_IDS.maritimePortCircles,
  LAYER_IDS.maritimeFeatureAreaFill,
  LAYER_IDS.maritimeFeatureAreaLines,
  LAYER_IDS.maritimeFeatureRouteLines,
  LAYER_IDS.maritimeFeatureCableLines,
  LAYER_IDS.maritimeFeatureWreckCircles,
  LAYER_IDS.bathymetryLines,
  LAYER_IDS.seabedHabitatFill,
  LAYER_IDS.seabedHabitatLines,
  LAYER_IDS.humanActivityAreaFill,
  LAYER_IDS.humanActivityAreaLines,
  LAYER_IDS.humanActivityPipelineLines,
  LAYER_IDS.humanActivityPointCircles,
]

const CURRENT_LAYER_IDS = [
  LAYER_IDS.externalSiteCircles,
  LAYER_IDS.osmSiteCircles,
  LAYER_IDS.broadbandSiteCircles,
  LAYER_IDS.airportCircles,
  LAYER_IDS.airportLabels,
  LAYER_IDS.navaidCircles,
  LAYER_IDS.navaidLabels,
  LAYER_IDS.airspaceFill,
  LAYER_IDS.airspaceLines,
  LAYER_IDS.airspaceLabels,
  LAYER_IDS.lorawanGatewayClusters,
  LAYER_IDS.lorawanGatewayCircles,
  LAYER_IDS.drapHaf,
  LAYER_IDS.airQualityCircles,
  LAYER_IDS.broadcastSiteCircles,
  LAYER_IDS.broadcastDvbSiteCircles,
  LAYER_IDS.amateurNodeCircles,
  ...MARITIME_LAYER_IDS,
  LAYER_IDS.atlasProbeCircles,
  LAYER_IDS.cellSiteCircles,
  LAYER_IDS.networkCityCircles,
  LAYER_IDS.networkCityLabels,
  LAYER_IDS.networkCityBoundaryFill,
  LAYER_IDS.networkCityBoundaryLines,
  LAYER_IDS.networkFacilityCircles,
  LAYER_IDS.networkIxpCircles,
  LAYER_IDS.fiberRouteLines,
  LAYER_IDS.fiberRouteApproxLines,
  LAYER_IDS.submarineCableLines,
  LAYER_IDS.submarineCableApproxLines,
  LAYER_IDS.submarineLandingCircles,
  LAYER_IDS.networkPerformanceDeclared,
  LAYER_IDS.networkPerformanceMeasured,
  LAYER_IDS.networkCoverageFill,
  LAYER_IDS.networkAsnPresenceCircles,
  LAYER_IDS.networkOutageEventsCircles,
  LAYER_IDS.pathHighlightLines,
  LAYER_IDS.pathHighlightApproxLines,
  LAYER_IDS.pathHighlightEndpoints,
  LAYER_IDS.btsHeatmap,
  LAYER_IDS.btsClusterCircles,
  LAYER_IDS.btsClusterLabels,
  LAYER_IDS.btsSiteCircles,
  LAYER_IDS.btsSiteLabels,
]

const LIVE_LAYER_IDS = [
  LAYER_IDS.liveRepeaterCircles,
  LAYER_IDS.liveRepeaterLabels,
  LAYER_IDS.liveSondeCircles,
  LAYER_IDS.liveSondeLabels,
  LAYER_IDS.liveAprsCircles,
  LAYER_IDS.liveAprsLabels,
  LAYER_IDS.meshNodeCirclesMeshtastic,
  LAYER_IDS.meshNodeCirclesMeshcore,
  LAYER_IDS.meshNodeLabelsMeshtastic,
  LAYER_IDS.meshNodeLabelsMeshcore,
  LAYER_IDS.webSdrCircles,
  LAYER_IDS.webSdrLabels,
  LAYER_IDS.sondeTrackLine,
  LAYER_IDS.sondeHalo,
]

function makeProps(overrides: Partial<MapViewProps> = {}): MapViewProps {
  return {
    asOf: null,
    filters: EMPTY_FILTERS,
    liveTileVersion: 0,
    liveSelection: null,
    selectedStation: null,
    sondeTrack: null,
    drapGrid: null,
    scanArea: null,
    losLine: null,
    tool: 'none',
    onSelectStation: vi.fn(),
    onSelectLive: vi.fn(),
    onSelectBts: vi.fn(),
    onMapPoint: vi.fn(),
    onViewChange: vi.fn(),
    ...overrides,
  }
}

function ThemeSwitchButton() {
  const { theme, toggleTheme } = useTheme()

  return (
    <button type="button" onClick={toggleTheme}>
      Motyw: {theme}
    </button>
  )
}

function requestView(view: { lat: number; lon: number; zoom: number }) {
  nextTestViewRequestSeq += 1
  return { ...view, seq: nextTestViewRequestSeq }
}

async function waitForMap() {
  await waitFor(() => {
    expect(
      mocks.handlers['style.load'] ?? mocks.onceHandlers['style.load'],
    ).toBeTypeOf('function')
  })
  expect(mocks.map.addSource).not.toHaveBeenCalled()
  expect(mocks.map.addLayer).not.toHaveBeenCalled()

  mocks.emitStyleLoad()

  await waitFor(() => {
    expect(mocks.map.addSource).toHaveBeenCalled()
  })
}

async function openLayerManager() {
  fireEvent.click(
    screen.getByRole('button', { name: /Warstwy \(aktywne:/ }),
  )
  return await screen.findByRole('dialog', { name: 'Menedżer warstw' })
}

function addedLayers(): {
  id?: string
  type?: string
  source?: string
  'source-layer'?: string
  layout?: Record<string, unknown>
  paint?: Record<string, unknown>
  filter?: unknown
  minzoom?: number
  maxzoom?: number
}[] {
  const calls = mocks.map.addLayer.mock.calls as unknown as [
    layer: {
      id?: string
      type?: string
      source?: string
      'source-layer'?: string
      layout?: Record<string, unknown>
      paint?: Record<string, unknown>
      filter?: unknown
      minzoom?: number
      maxzoom?: number
    },
  ][]

  return calls.map(([layer]) => layer)
}

beforeEach(() => {
  window.localStorage.clear()
  latestMapUi = null
  mapUiInitial = undefined
  vi.clearAllMocks()
  mocks.resetLoadGate()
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
  mocks.sources['sonde-track'] = { setTiles: vi.fn(), setData: vi.fn() }
  mocks.sources[OVERLAY_SOURCE_IDS.measureLine] = {
    setTiles: vi.fn(),
    setData: vi.fn(),
  }
  mocks.sources[OVERLAY_SOURCE_IDS.measureCircle] = {
    setTiles: vi.fn(),
    setData: vi.fn(),
  }
  mocks.sources[OVERLAY_SOURCE_IDS.measurePoints] = {
    setTiles: vi.fn(),
    setData: vi.fn(),
  }
  mocks.sources[OVERLAY_SOURCE_IDS.drapHaf] = {
    setTiles: vi.fn(),
    setData: vi.fn(),
  }
  mocks.sources[OVERLAY_SOURCE_IDS.maidenheadGrid] = {
    setTiles: vi.fn(),
    setData: vi.fn(),
  }
  mocks.sources[OVERLAY_SOURCE_IDS.pathHighlight] = {
    setTiles: vi.fn(),
    setData: vi.fn(),
  }
  mocks.map.queryRenderedFeatures.mockReturnValue([])
  mocks.map.getZoom.mockReturnValue(7)
  mocks.popup.setHTML.mockClear()
  mocks.popup.addTo.mockClear()
  mocks.popup.getElement.mockReturnValue(undefined)
})

afterEach(() => {
  latestMapUi = null
  mapUiInitial = undefined
  vi.useRealTimers()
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

describe('buildLiveTileUrl', () => {
  it('builds the live MVT template with a cache-busting version', () => {
    expect(buildLiveTileUrl('live_sondes', 42)).toBe(
      '/api/v1/map/tiles/live_sondes/{z}/{x}/{y}.mvt?v=42',
    )
    expect(buildLiveTileUrl('live_repeaters', 7)).toContain(
      '/api/v1/map/tiles/live_repeaters/{z}/{x}/{y}.mvt?v=7',
    )
    expect(buildLiveTileUrl('live_aprs', 9)).toBe(
      '/api/v1/map/tiles/live_aprs/{z}/{x}/{y}.mvt?v=9',
    )
    expect(buildLiveTileUrl('mesh_nodes', 11)).toBe(
      '/api/v1/map/tiles/mesh_nodes/{z}/{x}/{y}.mvt?v=11',
    )
  })
})

describe('buildCurrentTileUrl', () => {
  it('builds the hotspot and source-filtered OSM templates without snapshots', () => {
    expect(buildCurrentTileUrl('external_sites')).toBe(
      '/api/v1/map/tiles/external_sites/{z}/{x}/{y}.mvt?category=HOTSPOT',
    )
    expect(buildCurrentTileUrl('osm')).toBe(
      '/api/v1/map/tiles/external_sites/{z}/{x}/{y}.mvt?source=OSM',
    )
    expect(buildCurrentTileUrl('broadband_sites')).toBe(
      '/api/v1/map/tiles/broadband_sites/{z}/{x}/{y}.mvt',
    )
    expect(buildCurrentTileUrl('airports')).toBe(
      '/api/v1/map/tiles/airports/{z}/{x}/{y}.mvt',
    )
    expect(buildCurrentTileUrl('navaids')).toBe(
      '/api/v1/map/tiles/navaids/{z}/{x}/{y}.mvt',
    )
    expect(buildCurrentTileUrl('airspaces')).toBe(
      '/api/v1/map/tiles/airspaces/{z}/{x}/{y}.mvt',
    )
    expect(buildCurrentTileUrl('lorawan_gateways')).toBe(
      '/api/v1/map/tiles/lorawan_gateways/{z}/{x}/{y}.mvt',
    )
    expect(buildCurrentTileUrl('air_quality')).toBe(
      '/api/v1/map/tiles/air_quality/{z}/{x}/{y}.mvt',
    )
    expect(buildCurrentTileUrl('broadcast_sites')).toBe(
      '/api/v1/map/tiles/broadcast_sites/{z}/{x}/{y}.mvt',
    )
    expect(buildCurrentTileUrl('broadcast_dvb_sites')).toBe(
      '/api/v1/map/tiles/broadcast_dvb_sites/{z}/{x}/{y}.mvt',
    )
    expect(buildCurrentTileUrl('amateur_nodes')).toBe(
      '/api/v1/map/tiles/amateur_nodes/{z}/{x}/{y}.mvt',
    )
    expect(buildCurrentTileUrl('cell_sites')).toBe(
      '/api/v1/map/tiles/cell_sites/{z}/{x}/{y}.mvt',
    )
    expect(buildCurrentTileUrl('cell_sites')).not.toContain('as_of')
    expect(buildCurrentTileUrl('bts_clusters')).toBe(
      '/api/v1/map/tiles/bts_clusters/{z}/{x}/{y}.mvt',
    )
    expect(buildCurrentTileUrl('bts_clusters')).not.toContain('as_of')

    for (const layer of [
      'network_cities',
      'network_city_boundaries',
      'network_facilities',
      'network_ixps',
    ] as const) {
      expect(buildCurrentTileUrl(layer)).toBe(
        `/api/v1/map/tiles/${layer}/{z}/{x}/{y}.mvt`,
      )
      expect(buildCurrentTileUrl(layer)).not.toContain('as_of')
    }
  })
})

describe('network layer defaults', () => {
  it('keeps every Europe network layer off by default', () => {
    const filters = createDefaultMapFilters()

    expect(filters.showNetworkCities).toBe(false)
    expect(filters.showNetworkCityBoundaries).toBe(false)
    expect(filters.showNetworkFacilities).toBe(false)
    expect(filters.showNetworkIxps).toBe(false)
  })
})

describe('LoRaWAN layer defaults', () => {
  it('keeps the pending LoRaWAN layer off by default', () => {
    const filters = createDefaultMapFilters()

    expect(filters.showLorawanGateways).toBe(false)
  })
})

describe('aviation layer defaults', () => {
  it('shows airports and navaids while keeping airspaces hidden', () => {
    const filters = createDefaultMapFilters()

    expect(filters.showAirports).toBe(true)
    expect(filters.showNavaids).toBe(true)
    expect(filters.showAirspaces).toBe(false)
  })
})

describe('air-quality layer defaults', () => {
  it('keeps the GIOŚ layer off by default', () => {
    const filters = createDefaultMapFilters()

    expect(filters.showAirQuality).toBe(false)
  })
})

describe('DAB+ layer defaults', () => {
  it('keeps the current-only UKE DAB+ layer off by default', () => {
    const filters = createDefaultMapFilters()

    expect(filters.showBroadcastSites).toBe(false)
  })
})

describe('DVB-T layer defaults', () => {
  it('keeps the current-only UKE DVB-T layer off by default', () => {
    const filters = createDefaultMapFilters()

    expect(filters.showBroadcastDvbSites).toBe(false)
  })
})

describe('amateur layer defaults', () => {
  it('keeps the PZK repeater layer off by default', () => {
    const filters = createDefaultMapFilters()

    expect(filters.showAmateurNodes).toBe(false)
  })
})

describe('Atlas layer defaults', () => {
  it('keeps the RIPE Atlas probe layer off by default', () => {
    const filters = createDefaultMapFilters()

    expect(filters.showAtlasProbes).toBe(false)
  })
})

describe('OpenCelliD cell layer defaults', () => {
  it('keeps the cell-site layer off by default', () => {
    const filters = createDefaultMapFilters()

    expect(filters.showCellSites).toBe(false)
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
  it('constructs the map at the initial view without Poland bounds', async () => {
    render(
      <MapView
        {...makeProps({ initialView: { lat: 50.1, lon: 19.9, zoom: 9 } })}
      />,
    )

    await waitFor(() => {
      expect(mocks.mapOptions).toHaveLength(1)
    })

    const options = mocks.mapOptions[0] as Record<string, unknown>
    expect(options.center).toEqual([19.9, 50.1])
    expect(options.zoom).toBe(9)
    expect(options.bounds).toBeUndefined()
    expect(options.fitBoundsOptions).toBeUndefined()
    expect(options.maxZoom).toBe(18)
  })

  it('applies and consumes a view request', async () => {
    const viewRequest = requestView({ lat: 50.1, lon: 19.9, zoom: 9 })
    mapUiInitial = { mapViewRequest: viewRequest }
    const { unmount } = render(
      <MapView {...makeProps({ viewRequest })} />,
    )
    await waitForMap()

    await waitFor(() => {
      expect(mocks.map.jumpTo).toHaveBeenCalledWith({
        center: [19.9, 50.1],
        zoom: 9,
      })
      expect(currentUi().mapViewRequest).toBeNull()
    })
    expect(mocks.map.jumpTo).toHaveBeenCalledTimes(1)

    unmount()
    mocks.map.jumpTo.mockClear()
    mocks.map.addSource.mockClear()
    mocks.map.addLayer.mockClear()
    mocks.resetLoadGate()

    // A fresh map with no request must not replay the consumed view.
    render(<MapView {...makeProps()} />)
    await waitForMap()
    expect(mocks.map.jumpTo).not.toHaveBeenCalled()
  })

  it('applies a new view request once and ignores a repeated seq', async () => {
    const first = requestView({ lat: 50.1, lon: 19.9, zoom: 9 })
    mapUiInitial = { mapViewRequest: first }
    const { rerender } = render(
      <MapView {...makeProps({ viewRequest: first })} />,
    )
    await waitForMap()

    await waitFor(() => {
      expect(mocks.map.jumpTo).toHaveBeenCalledTimes(1)
      expect(currentUi().mapViewRequest).toBeNull()
    })
    expect(mocks.map.jumpTo).toHaveBeenLastCalledWith({
      center: [19.9, 50.1],
      zoom: 9,
    })

    mocks.map.jumpTo.mockClear()
    const second = requestView({ lat: 51.4, lon: 20.7, zoom: 7 })
    expect(second.seq).toBeGreaterThan(first.seq)

    rerender(<MapView {...makeProps({ viewRequest: second })} />)

    await waitFor(() => {
      expect(mocks.map.jumpTo).toHaveBeenCalledTimes(1)
      expect(currentUi().mapViewRequest).toBeNull()
    })
    expect(mocks.map.jumpTo).toHaveBeenLastCalledWith({
      center: [20.7, 51.4],
      zoom: 7,
    })

    mocks.map.jumpTo.mockClear()
    rerender(<MapView {...makeProps({ viewRequest: { ...second } })} />)

    expect(mocks.map.jumpTo).not.toHaveBeenCalled()
  })

  it('constructs the map with Poland bounds by default', async () => {
    render(<MapView {...makeProps()} />)

    await waitFor(() => {
      expect(mocks.mapOptions).toHaveLength(1)
    })

    const options = mocks.mapOptions[0] as Record<string, unknown>
    expect(options.bounds).toEqual(POLAND_BOUNDS)
    expect(options.fitBoundsOptions).toEqual({ padding: 24 })
    expect(options.center).toBeUndefined()
    expect(options.zoom).toBeUndefined()
    expect(options.canvasContextAttributes).toEqual({
      preserveDrawingBuffer: true,
    })
  })

  it('waits for style.load before adding sources, layers, and handlers', async () => {
    render(<MapView {...makeProps()} />)

    await waitFor(() => {
      expect(mocks.handlers['style.load']).toBeTypeOf('function')
    })

    expect(mocks.map.addSource).not.toHaveBeenCalled()
    expect(mocks.map.addLayer).not.toHaveBeenCalled()
    expect(mocks.handlers.error).toBeTypeOf('function')
    expect(mocks.handlers.click).toBeUndefined()

    mocks.emitStyleLoad()

    await waitFor(() => {
      expect(mocks.map.addSource).toHaveBeenCalledTimes(
        Object.keys(SOURCE_IDS).length + 6,
      )
    })
    expect(mocks.map.addLayer).toHaveBeenCalled()
    expect(mocks.handlers.click).toBeTypeOf('function')
    expect(mocks.handlers.mousemove).toBeTypeOf('function')
    expect(mocks.handlers.moveend).toBeTypeOf('function')
  })

  it('surfaces a style-load failure instead of leaving an empty map', async () => {
    render(<MapView {...makeProps()} />)

    await waitFor(() => {
      expect(mocks.handlers.error).toBeTypeOf('function')
    })

    mocks.handlers.error({ error: new Error('style failed') })

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Nie udało się załadować mapy',
    )
    expect(mocks.map.addSource).not.toHaveBeenCalled()
  })

  it('adds the MVT, live, and overlay sources and their layers', async () => {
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
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.liveRepeaters,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildLiveTileUrl('live_repeaters', 0)],
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.liveSondes,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildLiveTileUrl('live_sondes', 0)],
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.liveAprs,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildLiveTileUrl('live_aprs', 0)],
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.webSdrs,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildLiveTileUrl('web_sdrs', 0)],
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.meshNodes,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildLiveTileUrl('mesh_nodes', 0)],
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.externalSites,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildCurrentTileUrl('external_sites')],
        tileSize: 512,
        maxzoom: 14,
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.osm,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildCurrentTileUrl('osm')],
        tileSize: 512,
        maxzoom: 14,
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.broadbandSites,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildCurrentTileUrl('broadband_sites')],
        tileSize: 512,
        maxzoom: 14,
      }),
    )
    for (const layer of ['airports', 'navaids', 'airspaces'] as const) {
      expect(mocks.map.addSource).toHaveBeenCalledWith(
        SOURCE_IDS[layer],
        expect.objectContaining({
          type: 'vector',
          tiles: [buildCurrentTileUrl(layer)],
          tileSize: 512,
          maxzoom: 14,
        }),
      )
    }
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.lorawanGateways,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildCurrentTileUrl('lorawan_gateways')],
        tileSize: 512,
        maxzoom: 14,
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.airQuality,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildCurrentTileUrl('air_quality')],
        tileSize: 512,
        maxzoom: 14,
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.broadcastSites,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildCurrentTileUrl('broadcast_sites')],
        tileSize: 512,
        maxzoom: 14,
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.broadcastDvbSites,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildCurrentTileUrl('broadcast_dvb_sites')],
        tileSize: 512,
        maxzoom: 14,
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.amateurNodes,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildCurrentTileUrl('amateur_nodes')],
        tileSize: 512,
        maxzoom: 14,
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      OVERLAY_SOURCE_IDS.drapHaf,
      expect.objectContaining({ type: 'geojson' }),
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
        filter: ['==', ['get', 'site_category'], 'BTS'],
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.externalSiteCircles,
        type: 'circle',
        source: SOURCE_IDS.externalSites,
        'source-layer': 'external_sites',
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.osmSiteCircles,
        type: 'circle',
        source: SOURCE_IDS.osm,
        'source-layer': 'external_sites',
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.broadbandSiteCircles,
        type: 'circle',
        source: SOURCE_IDS.broadbandSites,
        'source-layer': 'broadband_sites',
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.lorawanGatewayClusters,
        type: 'circle',
        source: SOURCE_IDS.lorawanGateways,
        'source-layer': 'lorawan_gateways',
        maxzoom: 8,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.lorawanGatewayCircles,
        type: 'circle',
        source: SOURCE_IDS.lorawanGateways,
        'source-layer': 'lorawan_gateways',
        minzoom: 8,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.airQualityCircles,
        type: 'circle',
        source: SOURCE_IDS.airQuality,
        'source-layer': 'air_quality',
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.broadcastSiteCircles,
        type: 'circle',
        source: SOURCE_IDS.broadcastSites,
        'source-layer': 'broadcast_sites',
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.broadcastDvbSiteCircles,
        type: 'circle',
        source: SOURCE_IDS.broadcastDvbSites,
        'source-layer': 'broadcast_dvb_sites',
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.amateurNodeCircles,
        type: 'circle',
        source: SOURCE_IDS.amateurNodes,
        'source-layer': 'amateur_nodes',
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.drapHaf,
        type: 'fill',
        source: OVERLAY_SOURCE_IDS.drapHaf,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.liveRepeaterCircles,
        type: 'circle',
        source: SOURCE_IDS.liveRepeaters,
        'source-layer': 'live_repeaters',
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.liveRepeaterLabels,
        type: 'symbol',
        source: SOURCE_IDS.liveRepeaters,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.liveSondeCircles,
        type: 'circle',
        source: SOURCE_IDS.liveSondes,
        'source-layer': 'live_sondes',
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.liveSondeLabels,
        type: 'symbol',
        source: SOURCE_IDS.liveSondes,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.liveAprsCircles,
        type: 'circle',
        source: SOURCE_IDS.liveAprs,
        'source-layer': 'live_aprs',
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.liveAprsLabels,
        type: 'symbol',
        source: SOURCE_IDS.liveAprs,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.webSdrCircles,
        type: 'circle',
        source: SOURCE_IDS.webSdrs,
        'source-layer': 'web_sdrs',
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.webSdrLabels,
        type: 'symbol',
        source: SOURCE_IDS.webSdrs,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.sondeTrackLine,
        type: 'line',
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.sondeHalo,
        type: 'circle',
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

    expect(mocks.map.addControl).toHaveBeenCalledTimes(2)
  })

  it('paints the D-RAP HAF overlay only when its layer is enabled', async () => {
    const drapGrid: PropagationDrapFeatureCollection = {
      type: 'FeatureCollection',
      features: [
        {
          type: 'Feature',
          properties: {
            haf_mhz: 7.2,
            lat: 52,
            lon: 21,
            valid_at: '2026-12-04T09:31:00Z',
          },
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
        },
      ],
    }
    const { rerender } = render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showDrapHaf: false },
          drapGrid,
        })}
      />,
    )

    await waitForMap()
    await openLayerManager()

    expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.drapHaf,
      'visibility',
      'none',
    )
    expect(screen.queryByTestId('drap-map-attribution')).toBeNull()
    await waitFor(() => {
      expect(mocks.sources[OVERLAY_SOURCE_IDS.drapHaf].setData).toHaveBeenCalledWith(
        drapGrid,
      )
    })

    rerender(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showDrapHaf: true },
          drapGrid,
        })}
      />,
    )

    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.drapHaf,
        'visibility',
        'visible',
      )
    })
    expect(screen.getByTestId('drap-map-attribution')).toHaveTextContent(
      'Space weather data: NOAA Space Weather Prediction Center (SWPC), public domain.',
    )
  })

  it('opens the D-RAP tooltip with HAF, coordinates and valid time', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          haf_mhz: 7.2,
          lat: 52,
          lon: 21,
          valid_at: '2026-12-04T09:31:00Z',
        },
        layer: { id: LAYER_IDS.drapHaf },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.0, lng: 21.0 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('7,2 MHz')
    expect(html).toContain('52,0°N')
    expect(html).toContain('21,0°E')
    expect(html).toContain('04.12.2026 09:31 UTC')
    expect(html).toContain('D-RAP: NOAA SWPC (public domain)')
  })

  it('renders the current-only layers above BTS with distinct colours', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const networkSiteIndex = LAYER_ORDER.indexOf(LAYER_IDS.networkSiteCircles)
    const hotspotIndex = LAYER_ORDER.indexOf(LAYER_IDS.externalSiteCircles)
    const osmIndex = LAYER_ORDER.indexOf(LAYER_IDS.osmSiteCircles)
    const broadbandIndex = LAYER_ORDER.indexOf(LAYER_IDS.broadbandSiteCircles)
    const stationIndex = LAYER_ORDER.indexOf(LAYER_IDS.stationCircles)

    expect(networkSiteIndex).toBeGreaterThanOrEqual(0)
    expect(hotspotIndex).toBeGreaterThan(networkSiteIndex)
    expect(osmIndex).toBeGreaterThan(hotspotIndex)
    expect(broadbandIndex).toBeGreaterThan(osmIndex)
    expect(stationIndex).toBeGreaterThan(broadbandIndex)

    const layers = addedLayers()
    const circleColor = (id: string) =>
      layers.find((layer) => layer.id === id)?.paint?.['circle-color']

    expect(circleColor(LAYER_IDS.externalSiteCircles)).toBe('#fb923c')
    expect(circleColor(LAYER_IDS.broadbandSiteCircles)).toBe('#7c3aed')
    expect(circleColor(LAYER_IDS.networkSiteCircles)).not.toBe('#7c3aed')
    expect(circleColor(LAYER_IDS.stationCircles)).not.toBe('#fb923c')
    expect(JSON.stringify(circleColor(LAYER_IDS.osmSiteCircles))).toContain(
      'TOWER',
    )
  })

  it('colours the air-quality layer by AQI and keeps missing values grey', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const layers = addedLayers()
    const airQuality = layers.find(
      (layer) => layer.id === LAYER_IDS.airQualityCircles,
    )
    const circleColor = JSON.stringify(airQuality?.paint?.['circle-color'])

    for (const colour of AIR_QUALITY_COLORS) {
      expect(circleColor).toContain(colour)
    }
    expect(circleColor).toContain(AIR_QUALITY_MISSING_COLOR)
  })

  it('colours DAB+ sites by scope from the joined network labels', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const layers = addedLayers()
    const broadcast = layers.find(
      (layer) => layer.id === LAYER_IDS.broadcastSiteCircles,
    )
    const circleColor = JSON.stringify(broadcast?.paint?.['circle-color'])

    for (const colour of Object.values(DAB_SCOPE_COLORS)) {
      expect(circleColor).toContain(colour)
    }
    expect(circleColor).toContain('MUXR3')
    expect(circleColor).toContain('MUXRL')
    expect(circleColor).toContain('MUXR-EXP')

    // Parse the actual layer paint value, not just the helper constant: a
    // malformed `case` would render an unusable layer in production.
    const compiled = createExpression(
      broadcast?.paint?.['circle-color'],
      'circle-color',
    )
    expect(compiled.result).toBe('success')
  })

  it('shows the GIOŚ attribution only while the air-quality layer is on', async () => {
    const { rerender } = render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showAirQuality: false },
        })}
      />,
    )
    await waitForMap()
    await openLayerManager()

    expect(screen.queryByTestId('air-quality-map-attribution')).toBeNull()

    rerender(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showAirQuality: true },
        })}
      />,
    )

    expect(
      await screen.findByTestId('air-quality-map-attribution'),
    ).toHaveTextContent(AIR_QUALITY_ATTRIBUTION)
    expect(screen.getByTestId('air-quality-map-attribution')).toHaveTextContent(
      'CC BY 4.0',
    )
  })

  it('shows the DAB+ legend and exact attribution only while the layer is on', async () => {
    const { rerender } = render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showBroadcastSites: false },
        })}
      />,
    )
    await waitForMap()
    await openLayerManager()

    expect(screen.queryByTestId('dab-map-legend')).toBeNull()

    rerender(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showBroadcastSites: true },
        })}
      />,
    )

    const legend = await screen.findByTestId('dab-map-legend')
    for (const entry of DAB_SCOPE_LEGEND) {
      expect(within(legend).getByText(entry.label)).toBeInTheDocument()
    }
    expect(within(legend).getByText(DAB_ATTRIBUTION)).toBeInTheDocument()
    expect(within(legend).getByText(/CC BY 4\.0/)).toBeInTheDocument()
  })

  it('toggles the DAB+ layer from the layer controls', async () => {
    const { rerender } = render(<MapView {...makeProps()} />)
    await waitForMap()
    await openLayerManager()

    const toggle = screen.getByRole('checkbox', {
      name: 'Radiofonia DAB+',
    })
    expect(toggle).not.toBeChecked()

    toggle.click()

    await waitFor(() => {
      expect(currentUi().filters.showBroadcastSites).toBe(true)
    })

    rerender(
      <MapView
        {...makeProps({
          filters: currentUi().filters,
        })}
      />,
    )

    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.broadcastSiteCircles,
        'visibility',
        'visible',
      )
    })
  })

  it('colours DVB-T sites by scope from the joined network labels', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const layers = addedLayers()
    const broadcast = layers.find(
      (layer) => layer.id === LAYER_IDS.broadcastDvbSiteCircles,
    )
    const circleColor = JSON.stringify(broadcast?.paint?.['circle-color'])

    for (const colour of Object.values(DVB_SCOPE_COLORS)) {
      expect(circleColor).toContain(colour)
    }
    expect(circleColor).toContain('EKSPERYMENT')
    expect(circleColor).toContain('MUX LITWA')
    expect(circleColor).toContain('MUXL')

    const compiled = createExpression(
      broadcast?.paint?.['circle-color'],
      'circle-color',
    )
    expect(compiled.result).toBe('success')
  })

  it('shows the DVB-T legend and exact attribution only while the layer is on', async () => {
    const { rerender } = render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showBroadcastDvbSites: false },
        })}
      />,
    )
    await waitForMap()
    await openLayerManager()

    expect(screen.queryByTestId('dvb-map-legend')).toBeNull()

    rerender(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showBroadcastDvbSites: true },
        })}
      />,
    )

    const legend = await screen.findByTestId('dvb-map-legend')
    for (const entry of DVB_SCOPE_LEGEND) {
      expect(within(legend).getByText(entry.label)).toBeInTheDocument()
    }
    expect(within(legend).getByText(DVB_ATTRIBUTION)).toBeInTheDocument()
    expect(within(legend).getByText(/CC BY 4\.0/)).toBeInTheDocument()
  })

  it('toggles the DVB-T layer from the layer controls', async () => {
    const { rerender } = render(<MapView {...makeProps()} />)
    await waitForMap()
    await openLayerManager()

    const toggle = screen.getByRole('checkbox', {
      name: 'Telewizja DVB-T',
    })
    expect(toggle).not.toBeChecked()

    toggle.click()

    await waitFor(() => {
      expect(currentUi().filters.showBroadcastDvbSites).toBe(true)
    })

    rerender(
      <MapView
        {...makeProps({
          filters: currentUi().filters,
        })}
      />,
    )

    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.broadcastDvbSiteCircles,
        'visibility',
        'visible',
      )
    })
  })

  it('colours PZK repeaters by decoded status', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const layers = addedLayers()
    const amateur = layers.find(
      (layer) => layer.id === LAYER_IDS.amateurNodeCircles,
    )
    const circleColor = JSON.stringify(amateur?.paint?.['circle-color'])

    for (const colour of Object.values(AMATEUR_STATUS_COLORS)) {
      expect(circleColor).toContain(colour)
    }
    expect(circleColor).toContain('on_air')
    expect(circleColor).toContain('off_air')

    const compiled = createExpression(
      amateur?.paint?.['circle-color'],
      'circle-color',
    )
    expect(compiled.result).toBe('success')
  })

  it('shows the PZK legend and exact attribution only while the layer is on', async () => {
    const { rerender } = render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showAmateurNodes: false },
        })}
      />,
    )
    await waitForMap()
    await openLayerManager()

    expect(screen.queryByTestId('amateur-map-legend')).toBeNull()

    rerender(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showAmateurNodes: true },
        })}
      />,
    )

    const legend = await screen.findByTestId('amateur-map-legend')
    for (const entry of AMATEUR_STATUS_LEGEND) {
      expect(within(legend).getByText(entry.label)).toBeInTheDocument()
    }
    expect(within(legend).getByText(AMATEUR_PZK_ATTRIBUTION)).toBeInTheDocument()
  })

  it('stacks DVB and PZK legends in one column without shared bottom offsets', async () => {
    render(
      <MapView
        {...makeProps({
          filters: {
            ...EMPTY_FILTERS,
            showBroadcastDvbSites: true,
            showAmateurNodes: true,
          },
        })}
      />,
    )
    await waitForMap()
    await openLayerManager()

    const container = screen.getByTestId('map-bottom-legends')
    const dvb = screen.getByTestId('dvb-map-legend')
    const amateur = screen.getByTestId('amateur-map-legend')

    expect(container.className).toContain('flex-col')
    expect(container.className).toContain('gap-2')
    expect(dvb.parentElement).toBe(container)
    expect(amateur.parentElement).toBe(container)

    // The legends no longer each pin themselves to a bottom offset; the
    // shared flex column is what prevents overlap.
    for (const legend of [dvb, amateur]) {
      expect(legend.className).not.toContain('absolute')
      expect(legend.className).not.toMatch(/\bbottom-(?:\d|\[)/)
    }
  })

  it('toggles the PZK repeater layer from the layer controls', async () => {
    const { rerender } = render(<MapView {...makeProps()} />)
    await waitForMap()
    await openLayerManager()

    const toggle = screen.getByRole('checkbox', {
      name: 'Repeatery społecznościowe',
    })
    expect(toggle).not.toBeChecked()
    expect(toggle.getAttribute('title')).toContain(
      AMATEUR_PZK_ATTRIBUTION,
    )

    toggle.click()

    await waitFor(() => {
      expect(currentUi().filters.showAmateurNodes).toBe(true)
    })

    rerender(
      <MapView
        {...makeProps({
          filters: currentUi().filters,
        })}
      />,
    )

    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.amateurNodeCircles,
        'visibility',
        'visible',
      )
    })
  })

  it('opens a PZK popup and enriches it with node detail', async () => {
    server.use(
      http.get('/api/v1/amateur/nodes/PZK/1906', () =>
        HttpResponse.json({
          id: 1,
          network_id: 'PZK',
          network_name: 'PZK repeater map',
          external_id: '1906',
          callsign: 'SR5PZK',
          name: 'Warszawa Ursynów',
          modes: ['DMR', 'FM'],
          freq_hz: 439_400_000,
          offset_hz: -7_600_000,
          color_code: 1,
          ran: null,
          nac: null,
          lat: 52.2,
          lon: 21.0,
          location_text: 'Warszawa Ursynów',
          country_code: 'PL',
          status: 'on_air',
          last_seen_at: '2026-12-02T10:00:00Z',
          source_key: 'PZK',
          license: 'PZK database rights',
          attribution: AMATEUR_PZK_ATTRIBUTION,
          confidence: 'HIGH',
          fetched_at: '2026-12-02T10:05:00Z',
        }),
      ),
    )
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          node_id: '1906',
          callsign: 'SR5PZK',
          name: 'Warszawa Ursynów',
          modes: 'DMR,FM',
          status: 'on_air',
          freq_hz: 439_400_000,
          offset_hz: -7_600_000,
        },
        layer: { id: LAYER_IDS.amateurNodeCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(mocks.map.queryRenderedFeatures).toHaveBeenLastCalledWith(
      { x: 10, y: 12 },
      {
        layers: expect.arrayContaining([LAYER_IDS.amateurNodeCircles]),
      },
    )

    const baseHtml = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(baseHtml).toContain('SR5PZK')
    expect(baseHtml).toContain('DMR, FM')
    expect(baseHtml).toContain('<dt>TX</dt><dd>439,400 MHz</dd>')
    expect(baseHtml).toContain('<dt>RX</dt><dd>431,800 MHz</dd>')
    expect(baseHtml).toContain(AMATEUR_PZK_ATTRIBUTION)

    await waitFor(() => {
      const html = String(mocks.popup.setHTML.mock.calls.at(-1)?.[0])
      expect(html).toContain('<dt>Sieć</dt><dd>PZK repeater map</dd>')
      expect(html).toContain('<dt>Lokalizacja</dt><dd>Warszawa Ursynów</dd>')
      expect(html).toContain(
        `<dt>Aktualizacja</dt><dd>${formatDateTime('2026-12-02T10:00:00Z')}</dd>`,
      )
    })
  })

  it('opens an amateur popup with unknown modes when the mask is empty', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          node_id: null,
          callsign: 'SP5ABC',
          modes: '',
          status: 'unknown',
          freq_hz: null,
          offset_hz: null,
        },
        layer: { id: LAYER_IDS.amateurNodeCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('<dt>Tryby</dt><dd>Nieznane</dd>')
    expect(html).toContain(AMATEUR_PZK_ATTRIBUTION)
  })

  it('toggles the air-quality layer from the layer controls', async () => {
    const { rerender } = render(<MapView {...makeProps()} />)
    await waitForMap()
    await openLayerManager()

    const toggle = screen.getByRole('checkbox', {
      name: 'Jakość powietrza',
    })
    expect(toggle).not.toBeChecked()

    toggle.click()

    await waitFor(() => {
      expect(currentUi().filters.showAirQuality).toBe(true)
    })

    rerender(
      <MapView
        {...makeProps({
          filters: currentUi().filters,
        })}
      />,
    )

    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.airQualityCircles,
        'visibility',
        'visible',
      )
    })
  })

  it('opens an air-quality popup with sub-indices and source time', async () => {
    server.use(
      http.get(
        '/api/v1/environment/air-quality/stations/station-aq',
        () =>
          HttpResponse.json({
            station: {
              id: 'station-aq',
              source_key: 'GIOS',
              external_id: '52',
              name: 'Warszawa Krucza',
              city: 'Warszawa',
              voivodeship: 'mazowieckie',
              lat: 52.2297,
              lon: 21.0067,
              location_precision: 'EXACT',
              license: 'CC BY 4.0',
              attribution: AIR_QUALITY_ATTRIBUTION,
              aqi: 3,
              category: 'Dostateczny',
              observed_at: '2025-12-04T09:20:00Z',
              stale: false,
            },
            current: [
              {
                variable: 'aqi_pm10',
                value: 2,
                unit: 'index',
                observed_at: '2025-12-04T09:20:00Z',
                fetched_at: '2025-12-04T09:25:00Z',
                quality: 'OK',
                category: 'Umiarkowany',
                critical: null,
              },
              {
                variable: 'aqi_o3',
                value: null,
                unit: 'index',
                observed_at: null,
                fetched_at: '2025-12-04T09:25:00Z',
                quality: 'MISSING',
                category: null,
                critical: null,
              },
            ],
          }),
      ),
    )
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          id: 'station-aq',
          name: 'Warszawa Krucza',
          city: 'Warszawa',
          aqi: 3,
          category: 'Dostateczny',
          observed_at: 1_764_840_000,
        },
        layer: { id: LAYER_IDS.airQualityCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2297, lng: 21.0067 },
    })

    const baseHtml = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(baseHtml).toContain('Warszawa Krucza')
    expect(baseHtml).toContain('Dostateczny')
    expect(baseHtml).toContain('04.12.2025 09:20 UTC')
    expect(baseHtml).toContain(AIR_QUALITY_ATTRIBUTION)

    await waitFor(() => {
      const html = String(mocks.popup.setHTML.mock.calls.at(-1)?.[0])
      expect(html).toContain('<dt>PM10</dt><dd>Umiarkowany (2)</dd>')
    })
    expect(mocks.popup.setHTML.mock.calls.at(-1)?.[0]).not.toContain(
      '<dt>O₃</dt>',
    )
  })

  it('opens a missing-AQI popup without inventing an index', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          id: null,
          name: 'Gdańsk Wrzeszcz',
          city: 'Gdańsk',
          aqi: null,
          category: null,
          observed_at: null,
        },
        layer: { id: LAYER_IDS.airQualityCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 54.35, lng: 18.65 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('Brak danych')
    expect(html).toContain(AIR_QUALITY_MISSING_COLOR)
    expect(html).not.toContain('>0<')
  })

  it('opens a DAB+ popup and enriches it with permit details', async () => {
    server.use(
      http.get('/api/v1/broadcast/dab/sites/42', () =>
        HttpResponse.json({
          site: {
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
            transmitter_count: 1,
            networks: ['MUXR3'],
            blocks: ['11A'],
            license: DAB_LICENSE,
            attribution: DAB_ATTRIBUTION,
          },
          transmitters: [
            {
              id: 1,
              site_id: 42,
              site_external_id: 'DAB-42',
              site_name: 'RTCN Warszawa',
              network: { id: 1, key: 'dab:muxr3', label: 'MUXR3' },
              multiplex_id: 1,
              multiplex_key: 'dab:muxr3:11a',
              block: '11A',
              frequency_hz: 201_072_000,
              bandwidth_hz: 1_536_000,
              decision_number: 'DC.WRT.1.2026',
              decision_date: '2026-08-20',
              permit_status: 'Pozwolenie',
              is_experimental: false,
              is_current: true,
              erp_watts: 10_000,
              erp_dbw: 40,
              antenna_height_agl_m: 200,
              site_height_amsl_m: 300,
              polarization: 'V',
              antenna_type: 'DAB-1A',
              antenna_configuration: null,
              radiation_pattern: null,
              system: 'T-DAB',
              valid_from: '2026-08-20',
              valid_to: '2030-06-30',
              first_seen: '2026-12-01T00:00:00Z',
              last_seen: '2026-12-01T00:00:00Z',
            },
          ],
        }),
      ),
    )
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          site_id: 42,
          external_id: 'DAB-42',
          name: 'RTCN Warszawa',
          voivodeship: 'MAZOWIECKIE',
          network: 'MUXR3',
          block: '11A',
          erp: 10_000,
          transmitter_count: 1,
        },
        layer: { id: LAYER_IDS.broadcastSiteCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    const baseHtml = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(baseHtml).toContain('RTCN Warszawa')
    expect(baseHtml).toContain('DAB-42')
    expect(baseHtml).toContain('MAZOWIECKIE')
    expect(baseHtml).toContain('MUXR3')
    expect(baseHtml).toContain('11A')
    expect(baseHtml).toContain('10 kW')
    expect(baseHtml).toContain(DAB_ATTRIBUTION)

    await waitFor(() => {
      const html = String(mocks.popup.setHTML.mock.calls.at(-1)?.[0])
      expect(html).toContain('201,072 MHz')
      expect(html).toContain('<dt>Polaryzacja</dt><dd>V</dd>')
      expect(html).toContain('20.08.2026 – 30.06.2030')
    })
  })

  it('opens a DVB-T popup and enriches it with permit details', async () => {
    server.use(
      http.get('/api/v1/broadcast/dvb/sites/84', () =>
        HttpResponse.json({
          site: {
            id: 84,
            source_key: 'UKE_DVB',
            external_id: 'TV-84',
            name: 'RTCN Warszawa',
            city: 'Warszawa',
            address: 'ul. Testowa 1',
            voivodeship: 'MAZOWIECKIE',
            site_type: 'RTCN',
            height_amsl_m: 300,
            lat: 52.2,
            lon: 21.0,
            transmitter_count: 1,
            networks: ['MUX3'],
            blocks: ['33'],
            license: DVB_LICENSE,
            attribution: DVB_ATTRIBUTION,
          },
          transmitters: [
            {
              id: 1,
              site_id: 84,
              site_external_id: 'TV-84',
              site_name: 'RTCN Warszawa',
              network: { id: 1, key: 'dvb:mux3', label: 'MUX3' },
              multiplex_id: 1,
              multiplex_key: 'dvb:mux3:uhf-33',
              block: '33',
              frequency_hz: 570_000_000,
              bandwidth_hz: 8_000_000,
              decision_number: 'DC.WRT.1.2026',
              decision_date: '2026-08-20',
              permit_status: 'Pozwolenie',
              is_experimental: false,
              is_current: true,
              erp_watts: 100_000,
              erp_dbw: 50,
              antenna_height_agl_m: 200,
              site_height_amsl_m: 300,
              polarization: 'H',
              antenna_type: 'DVB-1',
              antenna_configuration: null,
              radiation_pattern: null,
              system: 'DVB-T2',
              valid_from: '2026-08-20',
              valid_to: '2030-06-30',
              first_seen: '2026-12-01T00:00:00Z',
              last_seen: '2026-12-01T00:00:00Z',
            },
          ],
        }),
      ),
    )
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          site_id: 84,
          external_id: 'TV-84',
          name: 'RTCN Warszawa',
          voivodeship: 'MAZOWIECKIE',
          network: 'MUX3',
          block: '33',
          erp: 100_000,
          transmitter_count: 1,
        },
        layer: { id: LAYER_IDS.broadcastDvbSiteCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    // The DVB branch can only run when the click query includes its layer:
    // MapLibre filters the returned features by this array before we inspect
    // the feature list.
    expect(mocks.map.queryRenderedFeatures).toHaveBeenLastCalledWith(
      { x: 10, y: 12 },
      {
        layers: expect.arrayContaining([
          LAYER_IDS.broadcastSiteCircles,
          LAYER_IDS.broadcastDvbSiteCircles,
        ]),
      },
    )

    const baseHtml = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(baseHtml).toContain('RTCN Warszawa')
    expect(baseHtml).toContain('TV-84')
    expect(baseHtml).toContain('MAZOWIECKIE')
    expect(baseHtml).toContain('MUX3')
    expect(baseHtml).toContain('33')
    expect(baseHtml).toContain('100 kW')
    expect(baseHtml).toContain(DVB_ATTRIBUTION)

    await waitFor(() => {
      const html = String(mocks.popup.setHTML.mock.calls.at(-1)?.[0])
      expect(html).toContain('570,000 MHz')
      expect(html).toContain('<dt>System</dt><dd>DVB-T2</dd>')
      expect(html).toContain('<dt>Szerokość</dt><dd>8 MHz</dd>')
      expect(html).toContain('<dt>Polaryzacja</dt><dd>H</dd>')
      expect(html).toContain('20.08.2026 – 30.06.2030')
    })
  })


  it('colours LoRaWAN gateways by online state and clusters at low zoom', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const layers = addedLayers()
    const circles = layers.find(
      (layer) => layer.id === LAYER_IDS.lorawanGatewayCircles,
    )
    const clusters = layers.find(
      (layer) => layer.id === LAYER_IDS.lorawanGatewayClusters,
    )

    expect(JSON.stringify(circles?.paint?.['circle-color'])).toContain(
      '#22c55e',
    )
    expect(JSON.stringify(circles?.paint?.['circle-color'])).toContain(
      '#94a3b8',
    )
    expect(JSON.stringify(circles?.paint?.['circle-color'])).toContain(
      '#3b82f6',
    )
    expect(clusters?.maxzoom).toBe(8)
    expect(circles?.minzoom).toBe(8)
  })

  it('uses only fields present in the live MVT properties for labels', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const calls = mocks.map.addLayer.mock.calls as unknown as [
      layer: {
        id?: string
        layout?: Record<string, unknown>
      },
    ][]
    const layers = calls.map(([layer]) => layer)
    const textField = (id: string) =>
      JSON.stringify(
        layers.find((layer) => layer.id === id)?.layout?.['text-field'],
      )

    expect(textField(LAYER_IDS.liveRepeaterLabels)).not.toContain('source_id')
    expect(textField(LAYER_IDS.webSdrLabels)).not.toContain('location_name')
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

  it('selects a live repeater when its feature is clicked', async () => {
    const onSelectLive = vi.fn()
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { id: 'repeater-1' },
        layer: { id: LAYER_IDS.liveRepeaterCircles },
      },
    ])

    render(<MapView {...makeProps({ onSelectLive })} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(onSelectLive).toHaveBeenCalledWith({
      kind: 'repeater',
      id: 'repeater-1',
    })
  })

  it('selects a live sonde when its label is clicked', async () => {
    const onSelectLive = vi.fn()
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { serial: 'S1234567' },
        layer: { id: LAYER_IDS.liveSondeLabels },
      },
    ])

    render(<MapView {...makeProps({ onSelectLive })} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(onSelectLive).toHaveBeenCalledWith({
      kind: 'sonde',
      serial: 'S1234567',
    })
  })

  it('selects an APRS station when its feature is clicked', async () => {
    const onSelectLive = vi.fn()
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { callsign: 'SQ9IAB-13' },
        layer: { id: LAYER_IDS.liveAprsCircles },
      },
    ])

    render(<MapView {...makeProps({ onSelectLive })} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 49.98, lng: 20.07 },
    })

    expect(onSelectLive).toHaveBeenCalledWith({
      kind: 'aprs',
      callsign: 'SQ9IAB-13',
    })
  })

  it('selects a WebSDR when its feature is clicked', async () => {
    const onSelectLive = vi.fn()
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { id: 'web-sdr-1' },
        layer: { id: LAYER_IDS.webSdrCircles },
      },
    ])

    render(<MapView {...makeProps({ onSelectLive })} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(onSelectLive).toHaveBeenCalledWith({
      kind: 'websdr',
      id: 'web-sdr-1',
    })
  })

  it('keeps the armed tool ahead of live feature selection', async () => {
    const onSelectLive = vi.fn()
    const onMapPoint = vi.fn()
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { id: 'repeater-1' },
        layer: { id: LAYER_IDS.liveRepeaterCircles },
      },
    ])

    render(<MapView {...makeProps({ tool: 'scan', onSelectLive, onMapPoint })} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.1, lng: 21.3 },
    })

    expect(onMapPoint).toHaveBeenCalledWith({ lat: 52.1, lon: 21.3 })
    expect(onSelectLive).not.toHaveBeenCalled()
  })

  it('renders the selected sonde track and clears it when the selection changes', async () => {
    const positions: SondePosition[] = [
      {
        observed_at: '2026-11-01T12:00:00Z',
        location: { lat: 52.1, lon: 20.9 },
        alt_m: 12_500,
        vel_v_mps: 4.8,
        vel_h_mps: 12.3,
        heading_deg: 270,
        temperature_c: -45.2,
        humidity_pct: 12,
        pressure_hpa: 180,
        snr_db: 8.5,
      },
      {
        observed_at: '2026-11-01T12:05:00Z',
        location: { lat: 52.12, lon: 20.92 },
        alt_m: 12_800,
        vel_v_mps: 4.9,
        vel_h_mps: 12.4,
        heading_deg: 271,
        temperature_c: -45.5,
        humidity_pct: 11,
        pressure_hpa: 178,
        snr_db: 8.2,
      },
    ]
    const props = makeProps({
      liveSelection: { kind: 'sonde', serial: 'S1234567' },
      sondeTrack: { serial: 'S1234567', positions },
    })
    const { rerender } = render(<MapView {...props} />)
    await waitForMap()

    await waitFor(() => {
      const last =
        mocks.sources['sonde-track']?.setData.mock.calls.at(-1)?.[0]
      expect(last?.features).toHaveLength(2)
    })

    const track =
      mocks.sources['sonde-track']?.setData.mock.calls.at(-1)?.[0]
    expect(track.features[0].geometry).toEqual({
      type: 'LineString',
      coordinates: [
        [20.9, 52.1],
        [20.92, 52.12],
      ],
    })

    rerender(
      <MapView
        {...props}
        liveSelection={{ kind: 'repeater', id: 'repeater-1' }}
        sondeTrack={null}
      />,
    )

    await waitFor(() => {
      const last =
        mocks.sources['sonde-track']?.setData.mock.calls.at(-1)?.[0]
      expect(last?.features).toHaveLength(0)
    })
  })

  it('clears the sonde track in historical mode', async () => {
    const props = makeProps({
      liveSelection: { kind: 'sonde', serial: 'S1234567' },
      sondeTrack: {
        serial: 'S1234567',
        positions: [
          {
            observed_at: '2026-11-01T12:00:00Z',
            location: { lat: 52.1, lon: 20.9 },
            alt_m: 12_500,
            vel_v_mps: 4.8,
            vel_h_mps: 12.3,
            heading_deg: 270,
            temperature_c: -45.2,
            humidity_pct: 12,
            pressure_hpa: 180,
            snr_db: 8.5,
          },
          {
            observed_at: '2026-11-01T12:05:00Z',
            location: { lat: 52.12, lon: 20.92 },
            alt_m: 12_800,
            vel_v_mps: 4.9,
            vel_h_mps: 12.4,
            heading_deg: 271,
            temperature_c: -45.5,
            humidity_pct: 11,
            pressure_hpa: 178,
            snr_db: 8.2,
          },
        ],
      },
    })
    const { rerender } = render(<MapView {...props} />)
    await waitForMap()

    rerender(<MapView {...props} asOf="2026-09-30" />)

    await waitFor(() => {
      const last =
        mocks.sources['sonde-track']?.setData.mock.calls.at(-1)?.[0]
      expect(last?.features).toHaveLength(0)
    })
  })

  it('lets the armed measure tool own clicks without opening popups', async () => {
    const onMapPoint = vi.fn()
    const onSelectStation = vi.fn()
    const onSelectLive = vi.fn()
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { id: 'station-1' },
        layer: { id: LAYER_IDS.stationCircles },
      },
    ])

    render(
      <MapView
        {...makeProps({
          tool: 'measure',
          measure: { mode: 'distance', points: [], radiusKm: null },
          onMapPoint,
          onSelectStation,
          onSelectLive,
        })}
      />,
    )
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.1, lng: 21.3 },
    })

    expect(onMapPoint).toHaveBeenCalledWith({ lat: 52.1, lon: 21.3 })
    expect(onSelectStation).not.toHaveBeenCalled()
    expect(onSelectLive).not.toHaveBeenCalled()
    expect(mocks.popup.addTo).not.toHaveBeenCalled()
  })

  it('adds, updates and removes the measurement overlay without touching the base layers', async () => {
    const props = makeProps()
    const { rerender } = render(<MapView {...props} />)
    await waitForMap()

    expect(mocks.map.addSource).not.toHaveBeenCalledWith(
      OVERLAY_SOURCE_IDS.measureLine,
      expect.anything(),
    )

    rerender(
      <MapView
        {...props}
        tool="measure"
        measure={{
          mode: 'distance',
          points: [
            { lat: 52.1, lon: 21.1 },
            { lat: 52.3, lon: 21.4 },
          ],
          radiusKm: null,
        }}
      />,
    )

    await waitFor(() => {
      expect(mocks.map.addSource).toHaveBeenCalledWith(
        OVERLAY_SOURCE_IDS.measureLine,
        expect.objectContaining({ type: 'geojson' }),
      )
    })
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      OVERLAY_SOURCE_IDS.measureCircle,
      expect.objectContaining({ type: 'geojson' }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      OVERLAY_SOURCE_IDS.measurePoints,
      expect.objectContaining({ type: 'geojson' }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.measureLine,
        type: 'line',
        source: OVERLAY_SOURCE_IDS.measureLine,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.measureCircle,
        type: 'line',
        source: OVERLAY_SOURCE_IDS.measureCircle,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.measurePoints,
        type: 'circle',
        source: OVERLAY_SOURCE_IDS.measurePoints,
      }),
    )

    await waitFor(() => {
      const line =
        mocks.sources[OVERLAY_SOURCE_IDS.measureLine]?.setData.mock.calls.at(
          -1,
        )?.[0]
      expect(line?.features).toHaveLength(1)
      expect(line?.features[0]?.geometry).toEqual({
        type: 'LineString',
        coordinates: [
          [21.1, 52.1],
          [21.4, 52.3],
        ],
      })
      const points =
        mocks.sources[OVERLAY_SOURCE_IDS.measurePoints]?.setData.mock.calls.at(
          -1,
        )?.[0]
      expect(points?.features).toHaveLength(2)
      const circle =
        mocks.sources[OVERLAY_SOURCE_IDS.measureCircle]?.setData.mock.calls.at(
          -1,
        )?.[0]
      expect(circle?.features).toHaveLength(0)
    })

    rerender(
      <MapView
        {...props}
        tool="measure"
        measure={{
          mode: 'radius',
          points: [{ lat: 52.1, lon: 21.1 }],
          radiusKm: 10,
        }}
      />,
    )

    await waitFor(() => {
      const circle =
        mocks.sources[OVERLAY_SOURCE_IDS.measureCircle]?.setData.mock.calls.at(
          -1,
        )?.[0]
      expect(circle?.features).toHaveLength(1)
      expect(circle?.features[0]?.geometry.coordinates[0]).toHaveLength(65)
      const line =
        mocks.sources[OVERLAY_SOURCE_IDS.measureLine]?.setData.mock.calls.at(
          -1,
        )?.[0]
      expect(line?.features).toHaveLength(0)
      const points =
        mocks.sources[OVERLAY_SOURCE_IDS.measurePoints]?.setData.mock.calls.at(
          -1,
        )?.[0]
      expect(points?.features).toHaveLength(1)
    })

    rerender(<MapView {...props} tool="none" measure={null} />)

    await waitFor(() => {
      expect(mocks.map.removeLayer).toHaveBeenCalledWith(
        LAYER_IDS.measureLine,
      )
      expect(mocks.map.removeLayer).toHaveBeenCalledWith(
        LAYER_IDS.measureCircle,
      )
      expect(mocks.map.removeLayer).toHaveBeenCalledWith(
        LAYER_IDS.measurePoints,
      )
      expect(mocks.map.removeSource).toHaveBeenCalledWith(
        OVERLAY_SOURCE_IDS.measureLine,
      )
      expect(mocks.map.removeSource).toHaveBeenCalledWith(
        OVERLAY_SOURCE_IDS.measureCircle,
      )
      expect(mocks.map.removeSource).toHaveBeenCalledWith(
        OVERLAY_SOURCE_IDS.measurePoints,
      )
    })
    await waitFor(() => {
      const line =
        mocks.sources[OVERLAY_SOURCE_IDS.measureLine]?.setData.mock.calls.at(
          -1,
        )?.[0]
      expect(line?.features).toHaveLength(0)
    })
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
          site_category: 'BTS',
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
    expect(html).toContain('Kategoria')
    expect(html).toContain('<dt>Kategoria</dt><dd>BTS</dd>')
    expect(html).toContain('GSM-R')
    expect(html).toContain('SITE-42')
    expect(html).toContain('<dt>Status</dt><dd>Aktywna</dd>')
    expect(html).toContain('Warszawa Centrum')
    expect(mocks.popup.addTo).toHaveBeenCalledWith(mocks.map)
  })

  it('includes external context links in map popups with a point', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          site_ref: 'SITE-1',
          site_category: 'BTS',
          status: 'ACTIVE',
          location_name: 'Warszawa',
        },
        geometry: { type: 'Point', coordinates: [21.0122, 52.2297] },
        layer: { id: LAYER_IDS.networkSiteCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()
    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 50.0, lng: 19.0 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('Linki zewnętrzne')
    expect(html).toContain(
      'href="https://gpsjam.org/?lat=52.22970&amp;lon=21.01220&amp;z=7"',
    )
    expect(html).toContain('target="_blank"')
    expect(html).toContain('rel="noopener noreferrer"')
    expect(html).toContain(
      'aria-label="GPSJam — zakłócenia GNSS (otwiera nową kartę)"',
    )
    expect(html).not.toContain('javascript:')
  })

  it('opens a hotspot popup with provenance and licence', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          id: 'hotspot-1',
          name: 'Hotspot JST',
          category: 'HOTSPOT',
          city: 'Warszawa',
          commune: 'Warszawa',
          street: 'ul. Testowa 1',
          source: 'UKE_HOTSPOTS',
          license: 'CC0 1.0',
          attribution: 'Urząd Komunikacji Elektronicznej',
        },
        layer: { id: LAYER_IDS.externalSiteCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('Hotspot JST')
    expect(html).toContain('Warszawa')
    expect(html).toContain('ul. Testowa 1')
    expect(html).toContain('UKE_HOTSPOTS')
    expect(html).toContain('Licencja')
    expect(html).toContain('CC0 1.0')
    expect(html).toContain('Atrybucja')
    expect(html).toContain('Urząd Komunikacji Elektronicznej')
    expect(mocks.popup.addTo).toHaveBeenCalledWith(mocks.map)
  })

  it('opens an OSM popup with category, source and ODbL provenance', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          id: 'osm-1',
          name: 'RTCN Ryki',
          operator: 'Emitel',
          category: 'TOWER',
          source: 'OSM',
          license: 'ODbL-1.0',
          attribution:
            '© OpenStreetMap contributors (https://www.openstreetmap.org/copyright)',
        },
        layer: { id: LAYER_IDS.osmSiteCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('RTCN Ryki')
    expect(html).toContain('Emitel')
    expect(html).toContain('Wieża')
    expect(html).toContain('OSM')
    expect(html).toContain('Licencja')
    expect(html).toContain('ODbL-1.0')
    expect(html).toContain('Atrybucja')
    expect(html).toContain('© OpenStreetMap contributors')
    expect(mocks.popup.addTo).toHaveBeenCalledWith(mocks.map)
  })

  it('marks the broadband popup as SIIS 2020 archival data', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          id: 'broadband-1',
          name: 'SIIS node',
          operator_name: 'Orange Polska',
          snapshot_date: '2020-12-31',
          source: 'UKE_SIIB_BROADBAND',
          license: 'CC0 1.0',
          attribution: 'Urząd Komunikacji Elektronicznej',
        },
        layer: { id: LAYER_IDS.broadbandSiteCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('SIIS node')
    expect(html).toContain('Orange Polska')
    expect(html).toContain('31.12.2020')
    expect(html).toContain('UKE_SIIB_BROADBAND')
    expect(html).toContain('SIIS 2020 — dane archiwalne')
    expect(html).toContain('Licencja')
    expect(html).toContain('CC0 1.0')
    expect(html).toContain('Atrybucja')
    expect(html).toContain('Urząd Komunikacji Elektronicznej')
    expect(mocks.popup.addTo).toHaveBeenCalledWith(mocks.map)
  })

  it('opens an airport popup with ICAO, elevation and provenance', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          id: 'airport-1',
          ident: 'EPWA',
          icao: 'EPWA',
          iata: 'WAW',
          name: 'Warsaw Chopin',
          airport_type: 'large_airport',
          municipality: 'Warszawa',
          elevation_m: 110.3,
          source: 'OURAIRPORTS',
          license: 'Public Domain',
          attribution: 'OurAirports',
        },
        layer: { id: LAYER_IDS.airportCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('EPWA')
    expect(html).toContain('WAW')
    expect(html).toContain('Warsaw Chopin')
    expect(html).toContain('Duże lotnisko')
    expect(html).toContain('Warszawa')
    expect(html).toContain('110.3 m')
    expect(html).toContain('OURAIRPORTS')
    expect(html).toContain('Licencja')
    expect(html).toContain('Public Domain')
    expect(html).toContain('Atrybucja')
    expect(html).toContain('OurAirports')
  })

  it('opens a navaid popup with a formatted frequency and provenance', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          id: 'navaid-1',
          ident: 'WAW',
          name: 'Warszawa',
          navaid_type: 'VOR-DME',
          frequency_hz: 114900000,
          elevation_m: 110,
          associated_airport: 'EPWA',
          source: 'OURAIRPORTS',
          license: 'Public Domain',
          attribution: 'OurAirports',
        },
        layer: { id: LAYER_IDS.navaidLabels },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('WAW')
    expect(html).toContain('VOR-DME')
    expect(html).toContain('114.900 MHz')
    expect(html).toContain('EPWA')
    expect(html).toContain('Public Domain')
    expect(html).toContain('OurAirports')
  })

  it('opens an airspace popup with limits and OpenAIP attribution', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          id: 'airspace-1',
          name: 'MTMA DĘBLIN',
          airspace_type: 'TMA',
          airspace_class: 'D',
          lower_limit_m: 609.6,
          upper_limit_m: 2895.6,
          source: 'OPENAIP',
          license: 'CC BY-NC 4.0',
          attribution: 'OpenAIP',
        },
        layer: { id: LAYER_IDS.airspaceFill },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('MTMA DĘBLIN')
    expect(html).toContain('TMA')
    expect(html).toContain('D')
    expect(html).toContain('609.6 m')
    expect(html).toContain('2895.6 m')
    expect(html).toContain('Dane referencyjne — nie do nawigacji')
    expect(html).toContain('CC BY-NC 4.0')
    expect(html).toContain('OpenAIP')
  })

  it('opens a LoRaWAN popup with Task 3 fields and no owner contact data', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          external_id: 'pb:000013:ttn:gateway-1',
          gateway_id: 'gateway-1',
          net_id: '000013',
          tenant_id: 'ttn',
          eui: '0000000000000001',
          online: true,
          antenna_placement: 'OUTDOOR',
          antenna_count: 2,
          altitude_m: 0,
          frequency_plan: 'EU_863_870',
          frequency_plan_source: 'inferred_pl',
          // MVT carries epoch seconds, unlike the JSON API's RFC3339.
          source_updated_at: 1764840000,
        },
        layer: { id: LAYER_IDS.lorawanGatewayCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('gateway-1')
    expect(html).toContain('pb:000013:ttn:gateway-1')
    expect(html).toContain('000013 / ttn')
    expect(html).toContain('00:00:00:00:00:00:00:01')
    expect(html).toContain('Online')
    expect(html).toContain('Zewnętrzna')
    expect(html).toContain('2')
    expect(html).toContain('0 m (zgłoszone 0 — prawdopodobnie nieznane)')
    expect(html).toContain('EU_863_870')
    expect(html).toContain('Wnioskowany z bbox PL')
    expect(html).not.toContain('inferred_pl')
    expect(html).toContain('Aktualizacja źródła')
    expect(html).toContain('2025')
    expect(html).toContain(LORAWAN_ATTRIBUTION)
    expect(html).not.toMatch(/owner|contact|e-mail|email/i)
  })

  it('renders unknown LoRaWAN status and missing properties safely', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          gateway_id: 'gateway-unknown',
          net_id: '000013',
          tenant_id: 'ttn',
          online: null,
          source_updated_at: null,
        },
        layer: { id: LAYER_IDS.lorawanGatewayClusters },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('gateway-unknown')
    expect(html).toContain('Nieznany')
    expect(html).toContain('—')
  })

  it('opens a mesh popup with source, node id and attribution', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          id: 7,
          source: 'MESHTASTIC',
          node_id: '!010b5c24',
          long_name: 'W7FED SANDIA',
          short_name: 'SAND',
          role: 'ROUTER',
          battery_pct: 55,
          confidence: 0.9,
          last_seen: 1_796_342_653,
        },
        layer: { id: LAYER_IDS.meshNodeCirclesMeshtastic },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 35.2, lng: -106.4 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('W7FED SANDIA')
    expect(html).toContain('Meshtastic')
    expect(html).toContain('!010b5c24')
    expect(html).toContain('Router')
    expect(html).toContain('55%')
    expect(html).toContain('0.90')
    expect(html).toContain('Meshtastic MQTT via MeshMap.net')
    expect(html).toContain('MeshCore Map')
  })

  it('falls back to ident and keeps a valid zero elevation', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          id: 'airport-2',
          ident: 'EPBA',
          icao: null,
          name: 'Bielsko',
          airport_type: 'small_airport',
          municipality: 'Bielsko-Biała',
          elevation_m: 0,
          source: 'OURAIRPORTS',
          license: 'Public Domain',
          attribution: 'OurAirports',
        },
        layer: { id: LAYER_IDS.airportLabels },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('EPBA')
    expect(html).toContain('Bielsko-Biała')
    expect(html).toContain('0 m')
  })

  it('keeps a zero lower airspace limit', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          id: 'airspace-zero',
          name: 'CTR EPWA',
          airspace_type: 'CTR',
          airspace_class: 'D',
          lower_limit_m: 0,
          upper_limit_m: 1000,
          source: 'OPENAIP',
          license: 'CC BY-NC 4.0',
          attribution: 'OpenAIP',
        },
        layer: { id: LAYER_IDS.airspaceLines },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('<dt>Dolna granica</dt><dd>0 m</dd>')
    expect(html).toContain('1000 m')
  })

  it('selects a station even when an airspace is under the click', async () => {
    const onSelectStation = vi.fn()
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          id: 'airspace-under-station',
          name: 'CTR EPWA',
          airspace_type: 'CTR',
          lower_limit_m: 0,
          upper_limit_m: 1000,
        },
        layer: { id: LAYER_IDS.airspaceFill },
      },
      {
        properties: { id: 'station-42' },
        layer: { id: LAYER_IDS.stationCircles },
      },
    ])

    render(<MapView {...makeProps({ onSelectStation })} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(onSelectStation).toHaveBeenCalledWith('station-42')
    expect(mocks.popup.setHTML).not.toHaveBeenCalled()
  })

  it('labels the raw network-site layer toggle as UKE-only BTS', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()
    await openLayerManager()

    expect(
      screen.getByRole('checkbox', {
        name: 'BTS UKE (surowe / historyczne)',
      }),
    ).toBeChecked()
    expect(
      screen.queryByRole('checkbox', { name: 'BTS' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('checkbox', { name: 'Sieci' }),
    ).not.toBeInTheDocument()
  })

  it('labels the current-only layer toggles', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()
    await openLayerManager()

    expect(
      screen.getByRole('checkbox', { name: 'Hotspoty JST' }),
    ).toBeChecked()
    expect(
      screen.getByRole('checkbox', { name: 'OSM / społeczność' }),
    ).toBeChecked()
    expect(
      screen.getByRole('checkbox', { name: 'SIIS 2020 (archiwalne)' }),
    ).toBeChecked()
    expect(screen.getByRole('checkbox', { name: 'Lotniska' })).toBeChecked()
    expect(screen.getByRole('checkbox', { name: 'Navaidy' })).toBeChecked()
    expect(
      screen.getByRole('checkbox', { name: 'Przestrzeń powietrzna' }),
    ).not.toBeChecked()
    expect(screen.getByRole('checkbox', { name: 'LoRaWAN' })).not.toBeChecked()
    expect(screen.getByRole('checkbox', { name: 'LoRaWAN' })).toHaveAttribute(
      'aria-describedby',
      'lorawan-toggle-pending',
    )
    expect(screen.getByTitle(LORAWAN_PENDING_TITLE)).toBeVisible()
    expect(screen.getByText(LORAWAN_PENDING_TITLE)).toBeVisible()
  })

  it('updates the source tile templates when asOf changes', async () => {
    const props = makeProps()
    const { rerender } = render(<MapView {...props} />)
    await waitForMap()

    mocks.sources[SOURCE_IDS.stations]?.setTiles.mockClear()
    mocks.sources[SOURCE_IDS.links]?.setTiles.mockClear()
    mocks.sources[SOURCE_IDS.network_sites]?.setTiles.mockClear()
    mocks.sources[SOURCE_IDS.externalSites]?.setTiles.mockClear()
    mocks.sources[SOURCE_IDS.osm]?.setTiles.mockClear()
    mocks.sources[SOURCE_IDS.broadbandSites]?.setTiles.mockClear()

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
    expect(
      mocks.sources[SOURCE_IDS.externalSites]?.setTiles,
    ).not.toHaveBeenCalled()
    expect(mocks.sources[SOURCE_IDS.osm]?.setTiles).not.toHaveBeenCalled()
    expect(
      mocks.sources[SOURCE_IDS.broadbandSites]?.setTiles,
    ).not.toHaveBeenCalled()
  })

  it('refreshes the live tile templates when the live version changes', async () => {
    const props = makeProps()
    const { rerender } = render(<MapView {...props} />)
    await waitForMap()

    mocks.sources[SOURCE_IDS.liveRepeaters]?.setTiles.mockClear()
    mocks.sources[SOURCE_IDS.liveSondes]?.setTiles.mockClear()
    mocks.sources[SOURCE_IDS.webSdrs]?.setTiles.mockClear()

    rerender(<MapView {...props} liveTileVersion={42} />)

    await waitFor(() => {
      expect(
        mocks.sources[SOURCE_IDS.liveSondes]?.setTiles,
      ).toHaveBeenCalledWith([buildLiveTileUrl('live_sondes', 42)])
    })
    expect(mocks.sources[SOURCE_IDS.liveRepeaters]?.setTiles).toHaveBeenCalledWith(
      [buildLiveTileUrl('live_repeaters', 42)],
    )
    expect(mocks.sources[SOURCE_IDS.webSdrs]?.setTiles).toHaveBeenCalledWith([
      buildLiveTileUrl('web_sdrs', 42),
    ])
  })

  it('does not reapply the live tile version used during style load', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    expect(
      mocks.sources[SOURCE_IDS.liveRepeaters]?.setTiles,
    ).not.toHaveBeenCalled()
    expect(mocks.sources[SOURCE_IDS.liveSondes]?.setTiles).not.toHaveBeenCalled()
    expect(mocks.sources[SOURCE_IDS.webSdrs]?.setTiles).not.toHaveBeenCalled()
  })

  it('does not refresh live tile templates in historical mode', async () => {
    const props = makeProps({ asOf: '2026-09-30' })
    const { rerender } = render(<MapView {...props} />)
    await waitForMap()

    mocks.sources[SOURCE_IDS.liveRepeaters]?.setTiles.mockClear()
    mocks.sources[SOURCE_IDS.liveSondes]?.setTiles.mockClear()
    mocks.sources[SOURCE_IDS.webSdrs]?.setTiles.mockClear()

    rerender(<MapView {...props} liveTileVersion={42} />)

    expect(
      mocks.sources[SOURCE_IDS.liveRepeaters]?.setTiles,
    ).not.toHaveBeenCalled()
    expect(
      mocks.sources[SOURCE_IDS.liveSondes]?.setTiles,
    ).not.toHaveBeenCalled()
    expect(mocks.sources[SOURCE_IDS.webSdrs]?.setTiles).not.toHaveBeenCalled()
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

  it('hides live layers when their toggles are off', async () => {
    render(
      <MapView
        {...makeProps({
          filters: {
            ...EMPTY_FILTERS,
            showLiveRepeaters: false,
            showSondes: false,
            showAprs: false,
            showMesh: false,
            showWebSdrs: false,
          },
        })}
      />,
    )
    await waitForMap()

    for (const layerId of LIVE_LAYER_IDS) {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        layerId,
        'visibility',
        'none',
      )
    }
  })

  it('hides the current-only layers in historical mode', async () => {
    render(<MapView {...makeProps({ asOf: '2026-09-30' })} />)
    await waitForMap()

    for (const layerId of CURRENT_LAYER_IDS) {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        layerId,
        'visibility',
        'none',
      )
    }
  })

  it('reports the view after the map moves', async () => {
    const onViewChange = vi.fn()

    render(<MapView {...makeProps({ onViewChange })} />)
    await waitForMap()

    vi.useFakeTimers()
    try {
      mocks.handlers.moveend({})
      await vi.advanceTimersByTimeAsync(300)

      expect(onViewChange).toHaveBeenCalledWith({
        lat: 52.2,
        lon: 21.0,
        zoom: 7,
        bbox: '14,49,24.2,54.9',
      })
    } finally {
      vi.useRealTimers()
    }
  })

  it('moveend_updates_are_debounced', async () => {
    const onViewChange = vi.fn()

    render(<MapView {...makeProps({ onViewChange })} />)
    await waitForMap()

    vi.useFakeTimers()
    try {
      mocks.handlers.moveend({})
      mocks.handlers.moveend({})

      await vi.advanceTimersByTimeAsync(299)
      expect(onViewChange).not.toHaveBeenCalled()

      await vi.advanceTimersByTimeAsync(1)
      expect(onViewChange).toHaveBeenCalledTimes(1)
      expect(onViewChange).toHaveBeenCalledWith({
        lat: 52.2,
        lon: 21.0,
        zoom: 7,
        bbox: '14,49,24.2,54.9',
      })
    } finally {
      vi.useRealTimers()
    }
  })

  it('moveend_restarts_the_debounce_window_and_reports_the_latest_view', async () => {
    const onViewChange = vi.fn()

    render(<MapView {...makeProps({ onViewChange })} />)
    await waitForMap()

    vi.useFakeTimers()
    try {
      mocks.handlers.moveend({})
      await vi.advanceTimersByTimeAsync(200)

      // MOVEEND_DEBOUNCE_MS is 300ms; the second event restarts that window
      // rather than riding the first one.
      mocks.map.getCenter.mockReturnValueOnce({ lat: 50.0614, lng: 19.9366 })
      mocks.map.getZoom.mockReturnValueOnce(12)
      mocks.map.getBounds.mockReturnValueOnce({
        toArray: () => [
          [19.8, 50],
          [20.1, 50.1],
        ],
      })
      mocks.handlers.moveend({})

      await vi.advanceTimersByTimeAsync(299)
      expect(onViewChange).not.toHaveBeenCalled()

      await vi.advanceTimersByTimeAsync(1)
      expect(onViewChange).toHaveBeenCalledTimes(1)
      expect(onViewChange).toHaveBeenCalledWith({
        lat: 50.0614,
        lon: 19.9366,
        zoom: 12,
        bbox: '19.8,50,20.1,50.1',
      })
    } finally {
      vi.useRealTimers()
    }
  })

  it('moveend_uses_the_latest_on_view_change_callback', async () => {
    const firstOnViewChange = vi.fn()
    const secondOnViewChange = vi.fn()

    const { rerender } = render(
      <MapView {...makeProps({ onViewChange: firstOnViewChange })} />,
    )
    await waitForMap()

    vi.useFakeTimers()
    try {
      mocks.handlers.moveend({})
      await vi.advanceTimersByTimeAsync(200)

      rerender(<MapView {...makeProps({ onViewChange: secondOnViewChange })} />)
      mocks.handlers.moveend({})

      await vi.advanceTimersByTimeAsync(300)

      expect(firstOnViewChange).not.toHaveBeenCalled()
      expect(secondOnViewChange).toHaveBeenCalledTimes(1)
      expect(secondOnViewChange).toHaveBeenCalledWith({
        lat: 52.2,
        lon: 21.0,
        zoom: 7,
        bbox: '14,49,24.2,54.9',
      })
    } finally {
      vi.useRealTimers()
    }
  })

  it('clears the pending moveend update on unmount', async () => {
    const onViewChange = vi.fn()

    const { unmount } = render(<MapView {...makeProps({ onViewChange })} />)
    await waitForMap()

    vi.useFakeTimers()
    try {
      mocks.handlers.moveend({})
      unmount()

      await vi.advanceTimersByTimeAsync(300)
      expect(onViewChange).not.toHaveBeenCalled()
    } finally {
      vi.useRealTimers()
    }
  })

  it('does not report a moveend update that fires during teardown', async () => {
    const onViewChange = vi.fn()

    const { unmount } = render(<MapView {...makeProps({ onViewChange })} />)
    await waitForMap()

    vi.useFakeTimers()
    // Keep the cleanup's clearTimeout from cancelling the timer so the test
    // exercises the callback's own cancelled guard.
    const clearTimeoutSpy = vi
      .spyOn(globalThis, 'clearTimeout')
      .mockImplementation(() => {})
    try {
      mocks.handlers.moveend({})
      unmount()

      await vi.advanceTimersByTimeAsync(300)
      expect(onViewChange).not.toHaveBeenCalled()
    } finally {
      clearTimeoutSpy.mockRestore()
      vi.useRealTimers()
    }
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
      expect(last?.features).toHaveLength(2)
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
    expect(los.features[1].geometry).toEqual({
      type: 'Point',
      coordinates: [21.4, 52.3],
    })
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

  it('queues a fly-to until the map instance is ready', async () => {
    const ref = createRef<MapHandle>()

    render(<MapView {...makeProps()} ref={ref} />)

    // The MapLibre module is loaded asynchronously, so the handle exists
    // before the map instance does.
    ref.current?.flyTo({ lat: 52.2297, lon: 21.0122 }, 11)

    expect(mocks.map.flyTo).not.toHaveBeenCalled()

    await waitForMap()

    await waitFor(() => {
      expect(mocks.map.flyTo).toHaveBeenCalledWith({
        center: [21.0122, 52.2297],
        zoom: 11,
      })
    })
  })
})

describe('maritime layers', () => {
  const MARITIME_SOURCE_PAIRS = [
    ['maritime_zones', SOURCE_IDS.maritimeZones],
    ['maritime_ports', SOURCE_IDS.maritimePorts],
    ['maritime_features', SOURCE_IDS.maritimeFeatures],
    ['bathymetry', SOURCE_IDS.bathymetry],
    ['seabed_habitats', SOURCE_IDS.seabedHabitats],
    ['human_activities', SOURCE_IDS.humanActivities],
  ] as const

  const MARITIME_LAYER_SOURCES = [
    [LAYER_IDS.maritimeZoneFill, SOURCE_IDS.maritimeZones, 'maritime_zones'],
    [LAYER_IDS.maritimeZoneLines, SOURCE_IDS.maritimeZones, 'maritime_zones'],
    [LAYER_IDS.maritimePortFill, SOURCE_IDS.maritimePorts, 'maritime_ports'],
    [LAYER_IDS.maritimePortLines, SOURCE_IDS.maritimePorts, 'maritime_ports'],
    [LAYER_IDS.maritimePortCircles, SOURCE_IDS.maritimePorts, 'maritime_ports'],
    [
      LAYER_IDS.maritimeFeatureAreaFill,
      SOURCE_IDS.maritimeFeatures,
      'maritime_features',
    ],
    [
      LAYER_IDS.maritimeFeatureAreaLines,
      SOURCE_IDS.maritimeFeatures,
      'maritime_features',
    ],
    [
      LAYER_IDS.maritimeFeatureRouteLines,
      SOURCE_IDS.maritimeFeatures,
      'maritime_features',
    ],
    [
      LAYER_IDS.maritimeFeatureCableLines,
      SOURCE_IDS.maritimeFeatures,
      'maritime_features',
    ],
    [
      LAYER_IDS.maritimeFeatureWreckCircles,
      SOURCE_IDS.maritimeFeatures,
      'maritime_features',
    ],
    [LAYER_IDS.bathymetryLines, SOURCE_IDS.bathymetry, 'bathymetry'],
    [
      LAYER_IDS.seabedHabitatFill,
      SOURCE_IDS.seabedHabitats,
      'seabed_habitats',
    ],
    [
      LAYER_IDS.seabedHabitatLines,
      SOURCE_IDS.seabedHabitats,
      'seabed_habitats',
    ],
    [
      LAYER_IDS.humanActivityAreaFill,
      SOURCE_IDS.humanActivities,
      'human_activities',
    ],
    [
      LAYER_IDS.humanActivityAreaLines,
      SOURCE_IDS.humanActivities,
      'human_activities',
    ],
    [
      LAYER_IDS.humanActivityPipelineLines,
      SOURCE_IDS.humanActivities,
      'human_activities',
    ],
    [
      LAYER_IDS.humanActivityPointCircles,
      SOURCE_IDS.humanActivities,
      'human_activities',
    ],
  ] as const

  it('keeps every maritime layer off by default', () => {
    const filters = createDefaultMapFilters()

    for (const key of [
      'showMaritimeZones',
      'showMaritimePorts',
      'showMaritimeFeatures',
      'showMaritimeBathymetry',
      'showSeabedHabitats',
      'showHumanActivities',
    ] as const) {
      expect(filters[key]).toBe(false)
    }
  })

  it('adds the six current-only maritime sources and their layers', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    for (const [layer, sourceId] of MARITIME_SOURCE_PAIRS) {
      expect(mocks.map.addSource).toHaveBeenCalledWith(
        sourceId,
        expect.objectContaining({
          type: 'vector',
          tiles: [buildCurrentTileUrl(layer)],
          tileSize: 512,
          maxzoom: 14,
        }),
      )
    }

    for (const [layerId, sourceId, sourceLayer] of MARITIME_LAYER_SOURCES) {
      expect(mocks.map.addLayer).toHaveBeenCalledWith(
        expect.objectContaining({
          id: layerId,
          source: sourceId,
          'source-layer': sourceLayer,
        }),
      )
    }

    for (const [layer] of MARITIME_SOURCE_PAIRS) {
      expect(buildCurrentTileUrl(layer)).not.toContain('as_of')
    }
  })

  it('colours bathymetry contours by depth interval', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const bathymetry = addedLayers().find(
      (layer) => layer.id === LAYER_IDS.bathymetryLines,
    )
    const lineColor = JSON.stringify(bathymetry?.paint?.['line-color'])

    for (const entry of MARITIME_DEPTH_LEGEND) {
      expect(lineColor).toContain(entry.color)
    }
    const compiled = createExpression(
      bathymetry?.paint?.['line-color'],
      'line-color',
    )
    expect(compiled.result).toBe('success')
  })

  it('colours seabed habitats by EUNIS level 2', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const habitats = addedLayers().find(
      (layer) => layer.id === LAYER_IDS.seabedHabitatFill,
    )
    const fillColor = JSON.stringify(habitats?.paint?.['fill-color'])

    for (const entry of MARITIME_EUNIS_LEVEL2_LEGEND) {
      expect(fillColor).toContain(entry.color)
    }
    expect(fillColor).toContain('eunis_level2')
    const compiled = createExpression(
      habitats?.paint?.['fill-color'],
      'fill-color',
    )
    expect(compiled.result).toBe('success')
  })

  it('shows maritime legends and exact attribution only while layers are on', async () => {
    const hidden = {
      ...EMPTY_FILTERS,
      showMaritimeZones: false,
      showMaritimePorts: false,
      showMaritimeFeatures: false,
      showMaritimeBathymetry: false,
      showSeabedHabitats: false,
      showHumanActivities: false,
    }
    const { rerender } = render(<MapView {...makeProps({ filters: hidden })} />)
    await waitForMap()
    await openLayerManager()

    expect(screen.queryByTestId('maritime-map-attribution')).toBeNull()
    expect(screen.queryByTestId('maritime-bathymetry-legend')).toBeNull()
    expect(screen.queryByTestId('maritime-habitats-legend')).toBeNull()

    rerender(<MapView {...makeProps({ filters: EMPTY_FILTERS })} />)

    expect(await screen.findByTestId('maritime-map-attribution')).toHaveTextContent(
      MARITIME_SIPAM_ATTRIBUTION,
    )
    expect(screen.getByTestId('maritime-map-attribution')).toHaveTextContent(
      MARITIME_BATHYMETRY_ATTRIBUTION,
    )
    expect(screen.getByTestId('maritime-map-attribution')).toHaveTextContent(
      MARITIME_HABITATS_ATTRIBUTION,
    )
    expect(screen.getByTestId('maritime-map-attribution')).toHaveTextContent(
      MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION,
    )

    const depthLegend = screen.getByTestId('maritime-bathymetry-legend')
    for (const entry of MARITIME_DEPTH_LEGEND) {
      expect(within(depthLegend).getByText(entry.label)).toBeInTheDocument()
    }
    expect(depthLegend).toHaveTextContent('nie do nawigacji')

    const habitatsLegend = screen.getByTestId('maritime-habitats-legend')
    for (const entry of MARITIME_EUNIS_LEVEL2_LEGEND) {
      expect(within(habitatsLegend).getByText(entry.label)).toBeInTheDocument()
    }
    expect(habitatsLegend).toHaveTextContent('modelowane')

    const restrictionsLegend = screen.getByTestId('maritime-restrictions-legend')
    for (const entry of MARITIME_RESTRICTION_LEGEND) {
      expect(
        within(restrictionsLegend).getByText(entry.label),
      ).toBeInTheDocument()
    }

    const windLegend = screen.getByTestId('maritime-wind-legend')
    for (const entry of MARITIME_WIND_STATUS_LEGEND) {
      expect(within(windLegend).getByText(entry.label)).toBeInTheDocument()
    }
  })

  it('opens a SIPAM wreck popup with the tile string dimensions', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          name: 'Wrak testowy',
          feature_type: 'WRECK',
          min_wreck_depth: '42.5',
          length: '120',
          source: 'SIPAM',
          license: 'CC BY 3.0 PL',
        },
        layer: { id: LAYER_IDS.maritimeFeatureWreckCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 54.5, lng: 18.5 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('<dt>Nazwa</dt><dd>Wrak testowy</dd>')
    expect(html).toContain('<dt>Typ</dt><dd>Wrak</dd>')
    expect(html).toContain('<dt>Głębokość</dt><dd>42,5 m</dd>')
    expect(html).toContain('<dt>Długość</dt><dd>120 m</dd>')
    expect(html).toContain(MARITIME_SIPAM_ATTRIBUTION)
  })

  it('opens a bathymetry popup with the not-for-navigation warning', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          elevation_m: -75,
          source: 'EMODNET_BATHY',
          license: 'CC BY 4.0',
          attribution: MARITIME_BATHYMETRY_ATTRIBUTION,
        },
        layer: { id: LAYER_IDS.bathymetryLines },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 55, lng: 18.5 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('<dt>Wysokość</dt><dd>-75 m</dd>')
    expect(html).toContain('nie do nawigacji')
    expect(html).toContain(MARITIME_BATHYMETRY_ATTRIBUTION)
  })

  it('opens a modelled habitat popup with EUNIS level-2 fields', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          eunis2019_code: 'MB33',
          eunis_level2: 'MB3: Infralittoral coarse sediment',
          substrate: 'Coarse substrate',
          biozone: 'Infralittoral',
          energy_class: 'Moderate',
          salinity: 'Brackish',
          oxygen: 'Well oxygenated',
          source: 'EMODNET_HABITATS',
          license: 'CC BY 4.0',
          attribution: MARITIME_HABITATS_ATTRIBUTION,
        },
        layer: { id: LAYER_IDS.seabedHabitatFill },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 54.5, lng: 18.5 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('<dt>Kod EUNIS</dt><dd>MB33</dd>')
    expect(html).toContain(
      '<dt>Poziom 2</dt><dd>MB3 — grube osady infralitoralu</dd>',
    )
    expect(html).not.toContain('Infralittoral coarse sediment')
    expect(html).toContain('<dt>Klasa energii</dt><dd>Umiarkowana</dd>')
    expect(html).toContain('<dt>Zasolenie</dt><dd>Słonawe</dd>')
    expect(html).toContain('<dt>Tlen</dt><dd>Dobrze natleniona</dd>')
    expect(html).not.toContain('<dd>Moderate</dd>')
    expect(html).not.toContain('<dd>Brackish</dd>')
    expect(html).not.toContain('<dd>Well oxygenated</dd>')
    expect(html).toContain('modelowane')
    expect(html).toContain(MARITIME_HABITATS_ATTRIBUTION)
  })

  it('lets live markers win a mixed click over maritime layers', async () => {
    const onSelectLive = vi.fn()
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          name: 'Wrak testowy',
          feature_type: 'WRECK',
          source: 'SIPAM',
        },
        layer: { id: LAYER_IDS.maritimeFeatureWreckCircles },
      },
      {
        properties: { id: 'repeater-1' },
        layer: { id: LAYER_IDS.liveRepeaterCircles },
      },
    ])

    render(<MapView {...makeProps({ onSelectLive })} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 54.5, lng: 18.5 },
    })

    expect(onSelectLive).toHaveBeenCalledWith({
      kind: 'repeater',
      id: 'repeater-1',
    })
    expect(mocks.popup.setHTML).not.toHaveBeenCalled()
  })

  it('renders the six maritime sub-toggles in a Morze group, default off', async () => {
    const { rerender } = render(<MapView {...makeProps()} />)
    await waitForMap()
    await openLayerManager()

    const group = screen.getByRole('group', { name: 'Morze' })
    const zones = within(group).getByRole('checkbox', {
      name: 'Strefy morskie',
    })
    const ports = within(group).getByRole('checkbox', {
      name: 'Porty i przystanie',
    })
    const features = within(group).getByRole('checkbox', {
      name: 'Bezpieczeństwo i infrastruktura',
    })
    const bathymetry = within(group).getByRole('checkbox', {
      name: 'Batymetria (EMODnet)',
    })
    const habitats = within(group).getByRole('checkbox', {
      name: 'Siedliska denne (EMODnet)',
    })
    const activities = within(group).getByRole('checkbox', {
      name: 'Aktywność człowieka (EMODnet)',
    })

    for (const toggle of [
      zones,
      ports,
      features,
      bathymetry,
      habitats,
      activities,
    ]) {
      expect(toggle).not.toBeChecked()
    }

    bathymetry.click()

    await waitFor(() => {
      expect(currentUi().filters.showMaritimeBathymetry).toBe(true)
    })

    rerender(
      <MapView
        {...makeProps({ filters: currentUi().filters })}
      />,
    )

    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.bathymetryLines,
        'visibility',
        'visible',
      )
    })
  })

  it.each([
    [
      'showMaritimeZones',
      [LAYER_IDS.maritimeZoneFill, LAYER_IDS.maritimeZoneLines],
    ],
    [
      'showMaritimePorts',
      [
        LAYER_IDS.maritimePortFill,
        LAYER_IDS.maritimePortLines,
        LAYER_IDS.maritimePortCircles,
      ],
    ],
    [
      'showMaritimeFeatures',
      [
        LAYER_IDS.maritimeFeatureAreaFill,
        LAYER_IDS.maritimeFeatureAreaLines,
        LAYER_IDS.maritimeFeatureRouteLines,
        LAYER_IDS.maritimeFeatureCableLines,
        LAYER_IDS.maritimeFeatureWreckCircles,
      ],
    ],
    ['showMaritimeBathymetry', [LAYER_IDS.bathymetryLines]],
    [
      'showSeabedHabitats',
      [LAYER_IDS.seabedHabitatFill, LAYER_IDS.seabedHabitatLines],
    ],
    [
      'showHumanActivities',
      [
        LAYER_IDS.humanActivityAreaFill,
        LAYER_IDS.humanActivityAreaLines,
        LAYER_IDS.humanActivityPipelineLines,
        LAYER_IDS.humanActivityPointCircles,
      ],
    ],
  ] as const)('hides only the %s maritime layers', (toggle, hiddenLayers) => {
    const map = { setLayoutProperty: vi.fn() }
    const hidden = new Set<string>(hiddenLayers)

    applyVisibility(
      map as unknown as Parameters<typeof applyVisibility>[0],
      { ...EMPTY_FILTERS, [toggle]: false },
      null,
    )

    for (const layerId of MARITIME_LAYER_IDS) {
      expect(map.setLayoutProperty).toHaveBeenCalledWith(
        layerId,
        'visibility',
        hidden.has(layerId) ? 'none' : 'visible',
      )
    }
  })
})

describe('syncSourceTiles fallback', () => {
  it('reapplies filters, visibility, and layer order after rebuilding', () => {
    const fallbackMap = {
      getSource: vi.fn(() => ({})),
      getLayer: vi.fn(() => ({ id: 'layer' })),
      removeLayer: vi.fn(),
      removeSource: vi.fn(),
      addSource: vi.fn(),
      addLayer: vi.fn(),
      moveLayer: vi.fn(),
      setFilter: vi.fn(),
      setLayoutProperty: vi.fn(),
    }
    const filters: MapFilters = {
      ...EMPTY_FILTERS,
      kinds: ['BASE'],
      showStations: false,
    }

    syncSourceTiles(
      fallbackMap as unknown as Parameters<typeof syncSourceTiles>[0],
      '2026-09-30',
      filters,
    )

    expect(fallbackMap.addSource).toHaveBeenCalledTimes(3)
    expect(fallbackMap.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.stations,
      expect.objectContaining({
        tiles: [buildTileUrl('stations', '2026-09-30')],
      }),
    )
    expect(fallbackMap.addSource).not.toHaveBeenCalledWith(
      SOURCE_IDS.externalSites,
      expect.anything(),
    )
    expect(fallbackMap.addSource).not.toHaveBeenCalledWith(
      SOURCE_IDS.broadbandSites,
      expect.anything(),
    )
    expect(fallbackMap.addLayer).toHaveBeenCalledTimes(5)
    expect(fallbackMap.moveLayer.mock.calls.map(([id]) => id)).toEqual([
      ...LAYER_ORDER,
    ])
    expect(fallbackMap.setFilter).toHaveBeenCalledWith(
      LAYER_IDS.stationCircles,
      stationFilterExpression(filters),
    )
    expect(fallbackMap.setFilter).toHaveBeenCalledWith(
      LAYER_IDS.stationLabels,
      stationFilterExpression(filters),
    )
    expect(fallbackMap.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.stationCircles,
      'visibility',
      'none',
    )
    expect(fallbackMap.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.networkSiteCircles,
      'visibility',
      'visible',
    )
  })
})

describe('syncLiveSourceTiles', () => {
  it('updates only the live tile templates', () => {
    const sources: Record<string, { setTiles: ReturnType<typeof vi.fn> }> = {
      [SOURCE_IDS.liveRepeaters]: { setTiles: vi.fn() },
      [SOURCE_IDS.liveSondes]: { setTiles: vi.fn() },
      [SOURCE_IDS.liveAprs]: { setTiles: vi.fn() },
      [SOURCE_IDS.meshNodes]: { setTiles: vi.fn() },
      [SOURCE_IDS.webSdrs]: { setTiles: vi.fn() },
      [SOURCE_IDS.stations]: { setTiles: vi.fn() },
    }
    const map = {
      getSource: vi.fn((id: string) => sources[id]),
      getLayer: vi.fn(() => ({ id: 'layer' })),
      removeLayer: vi.fn(),
      removeSource: vi.fn(),
      addSource: vi.fn(),
      addLayer: vi.fn(),
      moveLayer: vi.fn(),
    }

    const rebuilt = syncLiveSourceTiles(
      map as unknown as Parameters<typeof syncLiveSourceTiles>[0],
      42,
    )

    expect(rebuilt).toBe(false)
    expect(sources[SOURCE_IDS.liveRepeaters]?.setTiles).toHaveBeenCalledWith([
      buildLiveTileUrl('live_repeaters', 42),
    ])
    expect(sources[SOURCE_IDS.liveSondes]?.setTiles).toHaveBeenCalledWith([
      buildLiveTileUrl('live_sondes', 42),
    ])
    expect(sources[SOURCE_IDS.liveAprs]?.setTiles).toHaveBeenCalledWith([
      buildLiveTileUrl('live_aprs', 42),
    ])
    expect(sources[SOURCE_IDS.meshNodes]?.setTiles).toHaveBeenCalledWith([
      buildLiveTileUrl('mesh_nodes', 42),
    ])
    expect(sources[SOURCE_IDS.webSdrs]?.setTiles).toHaveBeenCalledWith([
      buildLiveTileUrl('web_sdrs', 42),
    ])
    expect(sources[SOURCE_IDS.stations]?.setTiles).not.toHaveBeenCalled()
  })

  it('rebuilds a missing live source and its layers', () => {
    const liveSondes = { setTiles: vi.fn() }
    const liveAprs = { setTiles: vi.fn() }
    const meshNodes = { setTiles: vi.fn() }
    const webSdrs = { setTiles: vi.fn() }
    const sources: Record<string, unknown> = {
      [SOURCE_IDS.liveSondes]: liveSondes,
      [SOURCE_IDS.liveAprs]: liveAprs,
      [SOURCE_IDS.meshNodes]: meshNodes,
      [SOURCE_IDS.webSdrs]: webSdrs,
    }
    const map = {
      getSource: vi.fn((id: string) => sources[id]),
      getLayer: vi.fn(() => ({ id: 'layer' })),
      removeLayer: vi.fn(),
      removeSource: vi.fn(),
      addSource: vi.fn(),
      addLayer: vi.fn(),
      moveLayer: vi.fn(),
    }

    const rebuilt = syncLiveSourceTiles(
      map as unknown as Parameters<typeof syncLiveSourceTiles>[0],
      42,
    )

    expect(rebuilt).toBe(true)
    expect(map.removeLayer).toHaveBeenCalledTimes(2)
    expect(map.addSource).toHaveBeenCalledTimes(1)
    expect(map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.liveRepeaters,
      expect.objectContaining({
        tiles: [buildLiveTileUrl('live_repeaters', 42)],
      }),
    )
    expect(map.addLayer).toHaveBeenCalledTimes(2)
    expect(map.moveLayer.mock.calls.map(([id]) => id)).toEqual([
      ...LAYER_ORDER,
    ])
    expect(liveSondes.setTiles).toHaveBeenCalledWith([
      buildLiveTileUrl('live_sondes', 42),
    ])
    expect(liveAprs.setTiles).toHaveBeenCalledWith([
      buildLiveTileUrl('live_aprs', 42),
    ])
    expect(meshNodes.setTiles).toHaveBeenCalledWith([
      buildLiveTileUrl('mesh_nodes', 42),
    ])
    expect(webSdrs.setTiles).toHaveBeenCalledWith([
      buildLiveTileUrl('web_sdrs', 42),
    ])
  })

  it('rebuilds a live source that lacks setTiles', () => {
    const sources: Record<string, unknown> = {
      [SOURCE_IDS.liveRepeaters]: {},
      [SOURCE_IDS.liveSondes]: { setTiles: vi.fn() },
      [SOURCE_IDS.liveAprs]: { setTiles: vi.fn() },
      [SOURCE_IDS.meshNodes]: { setTiles: vi.fn() },
      [SOURCE_IDS.webSdrs]: { setTiles: vi.fn() },
    }
    const map = {
      getSource: vi.fn((id: string) => sources[id]),
      getLayer: vi.fn(() => ({ id: 'layer' })),
      removeLayer: vi.fn(),
      removeSource: vi.fn(),
      addSource: vi.fn(),
      addLayer: vi.fn(),
      moveLayer: vi.fn(),
    }

    const rebuilt = syncLiveSourceTiles(
      map as unknown as Parameters<typeof syncLiveSourceTiles>[0],
      7,
    )

    expect(rebuilt).toBe(true)
    expect(map.removeLayer).toHaveBeenCalledTimes(2)
    expect(map.removeSource).toHaveBeenCalledWith(SOURCE_IDS.liveRepeaters)
    expect(map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.liveRepeaters,
      expect.objectContaining({
        tiles: [buildLiveTileUrl('live_repeaters', 7)],
      }),
    )
    expect(map.addLayer).toHaveBeenCalledTimes(2)
  })
})

describe('applyVisibility live layers', () => {
  it('the mesh parent toggle hides both source layers', () => {
    const map = { setLayoutProperty: vi.fn() }

    applyVisibility(
      map as unknown as Parameters<typeof applyVisibility>[0],
      {
        ...EMPTY_FILTERS,
        showMesh: false,
        showMeshtastic: true,
        showMeshcore: true,
      },
      null,
    )

    for (const layerId of [
      LAYER_IDS.meshNodeCirclesMeshtastic,
      LAYER_IDS.meshNodeCirclesMeshcore,
      LAYER_IDS.meshNodeLabelsMeshtastic,
      LAYER_IDS.meshNodeLabelsMeshcore,
    ]) {
      expect(map.setLayoutProperty).toHaveBeenCalledWith(
        layerId,
        'visibility',
        'none',
      )
    }
  })

  it('live_layers_are_hidden_in_historical_mode', () => {
    const map = { setLayoutProperty: vi.fn() }

    applyVisibility(
      map as unknown as Parameters<typeof applyVisibility>[0],
      EMPTY_FILTERS,
      '2026-09-30',
    )

    for (const layerId of LIVE_LAYER_IDS) {
      expect(map.setLayoutProperty).toHaveBeenCalledWith(
        layerId,
        'visibility',
        'none',
      )
    }
  })

  it('shows live layers while viewing the present', () => {
    const map = { setLayoutProperty: vi.fn() }

    applyVisibility(
      map as unknown as Parameters<typeof applyVisibility>[0],
      EMPTY_FILTERS,
      null,
    )

    for (const layerId of LIVE_LAYER_IDS) {
      expect(map.setLayoutProperty).toHaveBeenCalledWith(
        layerId,
        'visibility',
        'visible',
      )
    }
  })

  it('hides the current-only layers in historical mode', () => {
    const map = { setLayoutProperty: vi.fn() }

    applyVisibility(
      map as unknown as Parameters<typeof applyVisibility>[0],
      EMPTY_FILTERS,
      '2026-09-30',
    )

    for (const layerId of CURRENT_LAYER_IDS) {
      expect(map.setLayoutProperty).toHaveBeenCalledWith(
        layerId,
        'visibility',
        'none',
      )
    }
  })

  it('shows the current-only layers while viewing the present', () => {
    const map = { setLayoutProperty: vi.fn() }

    applyVisibility(
      map as unknown as Parameters<typeof applyVisibility>[0],
      EMPTY_FILTERS,
      null,
    )

    for (const layerId of CURRENT_LAYER_IDS) {
      expect(map.setLayoutProperty).toHaveBeenCalledWith(
        layerId,
        'visibility',
        'visible',
      )
    }
  })

  it.each([
    ['showHotspots', [LAYER_IDS.externalSiteCircles]],
    ['showOsm', [LAYER_IDS.osmSiteCircles]],
    ['showBroadband', [LAYER_IDS.broadbandSiteCircles]],
    [
      'showAirports',
      [LAYER_IDS.airportCircles, LAYER_IDS.airportLabels],
    ],
    ['showNavaids', [LAYER_IDS.navaidCircles, LAYER_IDS.navaidLabels]],
    [
      'showAirspaces',
      [
        LAYER_IDS.airspaceFill,
        LAYER_IDS.airspaceLines,
        LAYER_IDS.airspaceLabels,
      ],
    ],
    [
      'showLorawanGateways',
      [LAYER_IDS.lorawanGatewayClusters, LAYER_IDS.lorawanGatewayCircles],
    ],
    ['showDrapHaf', [LAYER_IDS.drapHaf]],
    ['showAirQuality', [LAYER_IDS.airQualityCircles]],
    ['showBroadcastSites', [LAYER_IDS.broadcastSiteCircles]],
    ['showBroadcastDvbSites', [LAYER_IDS.broadcastDvbSiteCircles]],
    [
      'showAtlasProbes',
      [LAYER_IDS.atlasProbeCircles],
    ],
    [
      'showNetworkCities',
      [LAYER_IDS.networkCityCircles, LAYER_IDS.networkCityLabels],
    ],
    [
      'showNetworkCityBoundaries',
      [
        LAYER_IDS.networkCityBoundaryFill,
        LAYER_IDS.networkCityBoundaryLines,
      ],
    ],
    ['showNetworkFacilities', [LAYER_IDS.networkFacilityCircles]],
    ['showNetworkIxps', [LAYER_IDS.networkIxpCircles]],
    [
      'showFiberRoutes',
      [LAYER_IDS.fiberRouteLines, LAYER_IDS.fiberRouteApproxLines],
    ],
    [
      'showSubmarineCables',
      [LAYER_IDS.submarineCableLines, LAYER_IDS.submarineCableApproxLines],
    ],
    ['showSubmarineLandings', [LAYER_IDS.submarineLandingCircles]],
    [
      'showNetworkPerformance',
      [
        LAYER_IDS.networkPerformanceDeclared,
        LAYER_IDS.networkPerformanceMeasured,
      ],
    ],
    ['showNetworkCoverage', [LAYER_IDS.networkCoverageFill]],
    ['showNetworkAsnPresence', [LAYER_IDS.networkAsnPresenceCircles]],
    ['showNetworkOutageEvents', [LAYER_IDS.networkOutageEventsCircles]],
    [
      'showPathHighlight',
      [
        LAYER_IDS.pathHighlightLines,
        LAYER_IDS.pathHighlightApproxLines,
        LAYER_IDS.pathHighlightEndpoints,
      ],
    ],
    ['showCellSites', [LAYER_IDS.cellSiteCircles]],
    ['showBtsSites', [LAYER_IDS.btsSiteCircles, LAYER_IDS.btsSiteLabels]],
    [
      'showBtsClusters',
      [LAYER_IDS.btsClusterCircles, LAYER_IDS.btsClusterLabels],
    ],
    ['showBtsHeatmap', [LAYER_IDS.btsHeatmap]],
  ] as const)('hides only the %s layer', (toggle, hiddenLayers) => {
    const map = { setLayoutProperty: vi.fn() }
    const hidden = new Set<string>(hiddenLayers)

    applyVisibility(
      map as unknown as Parameters<typeof applyVisibility>[0],
      { ...EMPTY_FILTERS, [toggle]: false },
      null,
    )

    for (const layerId of CURRENT_LAYER_IDS) {
      expect(map.setLayoutProperty).toHaveBeenCalledWith(
        layerId,
        'visibility',
        hidden.has(layerId) ? 'none' : 'visible',
      )
    }
  })

  it.each([
    [
      'showLiveRepeaters',
      [LAYER_IDS.liveRepeaterCircles, LAYER_IDS.liveRepeaterLabels],
    ],
    [
      'showSondes',
      [
        LAYER_IDS.liveSondeCircles,
        LAYER_IDS.liveSondeLabels,
        LAYER_IDS.sondeTrackLine,
        LAYER_IDS.sondeHalo,
      ],
    ],
    ['showAprs', [LAYER_IDS.liveAprsCircles, LAYER_IDS.liveAprsLabels]],
    [
      'showMesh',
      [
        LAYER_IDS.meshNodeCirclesMeshtastic,
        LAYER_IDS.meshNodeCirclesMeshcore,
        LAYER_IDS.meshNodeLabelsMeshtastic,
        LAYER_IDS.meshNodeLabelsMeshcore,
      ],
    ],
    [
      'showMeshtastic',
      [
        LAYER_IDS.meshNodeCirclesMeshtastic,
        LAYER_IDS.meshNodeLabelsMeshtastic,
      ],
    ],
    [
      'showMeshcore',
      [LAYER_IDS.meshNodeCirclesMeshcore, LAYER_IDS.meshNodeLabelsMeshcore],
    ],
    ['showWebSdrs', [LAYER_IDS.webSdrCircles, LAYER_IDS.webSdrLabels]],
  ] as const)('hides only the %s layer', (toggle, hiddenLayers) => {
    const map = { setLayoutProperty: vi.fn() }
    const hidden = new Set<string>(hiddenLayers)

    applyVisibility(
      map as unknown as Parameters<typeof applyVisibility>[0],
      { ...EMPTY_FILTERS, [toggle]: false },
      null,
    )

    for (const layerId of LIVE_LAYER_IDS) {
      expect(map.setLayoutProperty).toHaveBeenCalledWith(
        layerId,
        'visibility',
        hidden.has(layerId) ? 'none' : 'visible',
      )
    }
  })
})

describe('atlas layer', () => {
  it('adds the current-only Atlas source and circle layer', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.atlasProbes,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildCurrentTileUrl('atlas_probes')],
        tileSize: 512,
        maxzoom: 14,
      }),
    )
    expect(buildCurrentTileUrl('atlas_probes')).toBe(
      '/api/v1/map/tiles/atlas_probes/{z}/{x}/{y}.mvt',
    )
    expect(buildCurrentTileUrl('atlas_probes')).not.toContain('as_of')
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.atlasProbeCircles,
        type: 'circle',
        source: SOURCE_IDS.atlasProbes,
        'source-layer': 'atlas_probes',
      }),
    )
  })

  it('colours probes by every Atlas status and keeps unknown values grey', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const atlas = addedLayers().find(
      (layer) => layer.id === LAYER_IDS.atlasProbeCircles,
    )
    const circleColor = JSON.stringify(atlas?.paint?.['circle-color'])

    for (const colour of Object.values(ATLAS_STATUS_COLORS)) {
      expect(circleColor).toContain(colour)
    }
    for (const status of ['connected', 'disconnected', 'abandoned']) {
      expect(circleColor).toContain(status)
    }
    expect(circleColor).toContain('status')

    const compiled = createExpression(
      atlas?.paint?.['circle-color'],
      'circle-color',
    )
    expect(compiled.result).toBe('success')
  })

  it('hides the Atlas layer when its toggle is off and shows it when on', async () => {
    const { rerender } = render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showAtlasProbes: false },
        })}
      />,
    )
    await waitForMap()

    expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.atlasProbeCircles,
      'visibility',
      'none',
    )

    rerender(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showAtlasProbes: true },
        })}
      />,
    )

    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.atlasProbeCircles,
        'visibility',
        'visible',
      )
    })
  })

  it('toggles the RIPE Atlas probes layer from the layer controls', async () => {
    const { rerender } = render(<MapView {...makeProps()} />)
    await waitForMap()
    await openLayerManager()

    const toggle = screen.getByRole('checkbox', {
      name: 'RIPE Atlas probes',
    })
    expect(toggle).not.toBeChecked()
    expect(toggle.getAttribute('title')).toContain(
      ATLAS_ATTRIBUTION,
    )

    toggle.click()

    await waitFor(() => {
      expect(currentUi().filters.showAtlasProbes).toBe(true)
    })

    rerender(
      <MapView {...makeProps({ filters: currentUi().filters })} />,
    )

    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.atlasProbeCircles,
        'visibility',
        'visible',
      )
    })
  })

  it('shows the Atlas status legend, attribution and approximate note only while on', async () => {
    const { rerender } = render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showAtlasProbes: false },
        })}
      />,
    )
    await waitForMap()
    await openLayerManager()

    expect(screen.queryByTestId('atlas-map-legend')).toBeNull()

    rerender(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showAtlasProbes: true },
        })}
      />,
    )

    const legend = await screen.findByTestId('atlas-map-legend')
    for (const entry of ATLAS_STATUS_LEGEND) {
      expect(within(legend).getByText(entry.label)).toBeInTheDocument()
    }
    expect(legend).toHaveTextContent(ATLAS_ATTRIBUTION)
    expect(legend).toHaveTextContent('RIPE Atlas, RIPE NCC')
    expect(legend).toHaveTextContent('przybliżona')
    expect(legend).toHaveTextContent('Lokalizacja przybliżona')
    expect(legend).toHaveTextContent('RIPE Atlas probes')
  })

  it('opens an Atlas popup from the enriched MVT fields', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          probe_id: 1001,
          status: 'Connected',
          asn_v4: 5617,
          is_anchor: true,
          tags: 'Anchor,IPv4',
          country_code: 'PL',
          first_connected: '2015-01-01T00:00:00Z',
          last_connected: '2026-12-01T00:00:00Z',
          total_uptime: '100000',
        },
        layer: { id: LAYER_IDS.atlasProbeCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(mocks.map.queryRenderedFeatures).toHaveBeenLastCalledWith(
      { x: 10, y: 12 },
      {
        layers: expect.arrayContaining([LAYER_IDS.atlasProbeCircles]),
      },
    )

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('<dt>ID</dt><dd>1001</dd>')
    expect(html).toContain('<dt>Status</dt><dd>Połączony</dd>')
    expect(html).toContain('<dt>ASN</dt><dd>5617</dd>')
    expect(html).toContain('<dt>Kotwica</dt><dd>Tak</dd>')
    expect(html).toContain('<dt>Tagi</dt><dd>Kotwica, IPv4</dd>')
    expect(html).not.toContain('<dt>Anchor')
    expect(html).toContain('<dt>Kraj</dt><dd>PL</dd>')
    expect(html).toContain(
      `<dt>Pierwsze połączenie</dt><dd>${formatDateTime(
        '2015-01-01T00:00:00Z',
      )}</dd>`,
    )
    expect(html).toContain(
      `<dt>Ostatnie połączenie</dt><dd>${formatDateTime(
        '2026-12-01T00:00:00Z',
      )}</dd>`,
    )
    expect(html).toContain('<dt>Czas działania</dt><dd>1 d 3 h 46 min</dd>')
    expect(html).toContain('href="https://atlas.ripe.net/probes/1001/"')
    expect(html).toContain(ATLAS_APPROXIMATE_NOTE)
    expect(html).toContain('Lokalizacja przybliżona')
    expect(html).toContain(ATLAS_ATTRIBUTION)
    expect(html).toContain('RIPE Atlas, RIPE NCC')
  })

  it('hides absent Atlas enriched values in the popup', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          probe_id: 1002,
          status: 'Abandoned',
          asn_v4: null,
          is_anchor: null,
          tags: '',
          country_code: null,
          first_connected: null,
          last_connected: null,
          total_uptime: null,
        },
        layer: { id: LAYER_IDS.atlasProbeCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('<dt>ID</dt><dd>1002</dd>')
    expect(html).toContain('<dt>Status</dt><dd>Porzucony</dd>')
    expect(html).not.toContain('<dt>ASN')
    expect(html).not.toContain('<dt>Kotwica')
    expect(html).not.toContain('<dt>Tagi')
    expect(html).not.toContain('<dt>Kraj')
    expect(html).not.toContain('<dt>Pierwsze połączenie')
    expect(html).not.toContain('<dt>Ostatnie połączenie')
    expect(html).not.toContain('<dt>Czas działania')
    expect(html).toContain(ATLAS_ATTRIBUTION)
    expect(html).toContain(ATLAS_APPROXIMATE_NOTE)
  })
})

describe('Satellite position layer', () => {
  it('adds the current-only SGP4 source and a zoom-gated circle layer', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.satellitePositions,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildCurrentTileUrl('satellite_positions')],
        tileSize: 512,
        maxzoom: 14,
        minzoom: SATELLITE_POSITIONS_MIN_ZOOM,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.satellitePositionCircles,
        type: 'circle',
        source: SOURCE_IDS.satellitePositions,
        'source-layer': 'satellite_positions',
        minzoom: SATELLITE_POSITIONS_MIN_ZOOM,
      }),
    )
  })

  it('hides the satellite layer when its toggle is off and shows it when on', async () => {
    const { rerender } = render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showSatellitePositions: false },
        })}
      />,
    )
    await waitForMap()

    expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.satellitePositionCircles,
      'visibility',
      'none',
    )

    rerender(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showSatellitePositions: true },
        })}
      />,
    )

    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.satellitePositionCircles,
        'visibility',
        'visible',
      )
    })
  })

  it('toggles the SGP4 layer from the Kosmos controls with CelesTrak attribution', async () => {
    const { rerender } = render(<MapView {...makeProps()} />)
    await waitForMap()
    await openLayerManager()

    const toggle = screen.getByRole('checkbox', {
      name: SATELLITE_POSITIONS_LAYER_LABEL,
    })
    expect(toggle).not.toBeChecked()
    expect(toggle.getAttribute('title')).toContain(
      'CelesTrak',
    )
    expect(toggle.getAttribute('title')).toContain(
      `poziomu zbliżenia ${SATELLITE_POSITIONS_MIN_ZOOM}`,
    )

    toggle.click()
    await waitFor(() => {
      expect(currentUi().filters.showSatellitePositions).toBe(true)
    })

    rerender(
      <MapView {...makeProps({ filters: currentUi().filters })} />,
    )

    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.satellitePositionCircles,
        'visibility',
        'visible',
      )
    })
  })

  it('shows the prediction caveat and attribution only while the layer is on', async () => {
    const { rerender } = render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showSatellitePositions: false },
        })}
      />,
    )
    await waitForMap()
    await openLayerManager()

    expect(screen.queryByTestId('satellite-positions-legend')).toBeNull()

    rerender(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showSatellitePositions: true },
        })}
      />,
    )

    const legend = await screen.findByTestId('satellite-positions-legend')
    expect(within(legend).getByText(SATELLITE_POSITIONS_LAYER_LABEL)).toBeInTheDocument()
    expect(legend).toHaveTextContent(SATELLITE_POSITIONS_NOTE)
    expect(legend).toHaveTextContent(CELESTRAK_ATTRIBUTION)
  })

  it('polls the satellite source every 10 seconds while visible', async () => {
    const interval = vi.spyOn(window, 'setInterval')

    render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showSatellitePositions: true },
        })}
      />,
    )
    await waitForMap()

    await waitFor(() => {
      expect(interval).toHaveBeenCalledWith(expect.any(Function), 10_000)
    })
    interval.mockRestore()
  })

  it('preserves the satellite tile version across a theme style switch until the next tick', async () => {
    const interval = vi.spyOn(window, 'setInterval')
    const url = buildCurrentTileUrl('satellite_positions')

    render(
      <>
        <MapView
          {...makeProps({
            filters: { ...EMPTY_FILTERS, showSatellitePositions: true },
          })}
        />
        <ThemeSwitchButton />
      </>,
    )
    await waitForMap()

    const source = mocks.sources[SOURCE_IDS.satellitePositions]!
    await waitFor(() => {
      expect(source.setTiles).toHaveBeenCalledWith([`${url}?v=0`])
    })
    const tick = interval.mock.calls.find(([, delay]) => delay === 10_000)?.[0]
    expect(tick).toBeTypeOf('function')

    act(() => {
      ;(tick as () => void)()
    })
    await waitFor(() => {
      expect(source.setTiles).toHaveBeenCalledWith([`${url}?v=1`])
    })

    source.setTiles.mockClear()
    fireEvent.click(screen.getByRole('button', { name: /Motyw: light/ }))
    await waitFor(() => {
      expect(mocks.map.setStyle).toHaveBeenCalledWith(getMapStyleUrl('dark'))
    })
    act(() => {
      mocks.emitStyleLoad()
    })

    await waitFor(() => {
      expect(source.setTiles).toHaveBeenCalledWith([`${url}?v=1`])
    })
    expect(source.setTiles).not.toHaveBeenCalledWith([`${url}?v=0`])

    source.setTiles.mockClear()
    act(() => {
      ;(tick as () => void)()
    })
    await waitFor(() => {
      expect(source.setTiles).toHaveBeenCalledWith([`${url}?v=2`])
    })
    interval.mockRestore()
  })

  it('reapplies satellite version 0 after a theme switch during the first interval', async () => {
    const interval = vi.spyOn(window, 'setInterval')
    const url = buildCurrentTileUrl('satellite_positions')

    render(
      <>
        <MapView
          {...makeProps({
            filters: { ...EMPTY_FILTERS, showSatellitePositions: true },
          })}
        />
        <ThemeSwitchButton />
      </>,
    )
    await waitForMap()

    const source = mocks.sources[SOURCE_IDS.satellitePositions]!
    await waitFor(() => {
      expect(source.setTiles).toHaveBeenCalledWith([`${url}?v=0`])
    })

    source.setTiles.mockClear()
    fireEvent.click(screen.getByRole('button', { name: /Motyw: light/ }))
    await waitFor(() => {
      expect(mocks.map.setStyle).toHaveBeenCalledWith(getMapStyleUrl('dark'))
    })
    act(() => {
      mocks.emitStyleLoad()
    })

    await waitFor(() => {
      expect(source.setTiles).toHaveBeenCalledWith([`${url}?v=0`])
    })

    const tick = interval.mock.calls.find(([, delay]) => delay === 10_000)?.[0]
    expect(tick).toBeTypeOf('function')
    source.setTiles.mockClear()
    act(() => {
      ;(tick as () => void)()
    })
    await waitFor(() => {
      expect(source.setTiles).toHaveBeenCalledWith([`${url}?v=1`])
    })
    interval.mockRestore()
  })

  it('opens a satellite popup from the MVT fields without exposing a TLE', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          norad_cat_id: 25544,
          name: 'ISS (ZARYA)',
          altitude_km: 420,
          velocity_km_s: 7.66,
          tle_age_hours: 1.5,
        },
        layer: { id: LAYER_IDS.satellitePositionCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(mocks.map.queryRenderedFeatures).toHaveBeenLastCalledWith(
      { x: 10, y: 12 },
      {
        layers: expect.arrayContaining([LAYER_IDS.satellitePositionCircles]),
      },
    )

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('ISS (ZARYA)')
    expect(html).toContain('<dt>NORAD</dt><dd>25544</dd>')
    expect(html).toContain('420')
    expect(html).toContain('km/s')
    expect(html).toContain('Wiek TLE')
    expect(html).toContain('href="https://celestrak.org"')
    expect(html).toContain(CELESTRAK_ATTRIBUTION)
    expect(html).not.toContain('25544U')
  })
})

describe('OpenCelliD cell layer', () => {
  it('adds the current-only cell source and a zoom-gated circle layer', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.cellSites,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildCurrentTileUrl('cell_sites')],
        tileSize: 512,
        maxzoom: 14,
        minzoom: CELLS_LAYER_MIN_ZOOM,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.cellSiteCircles,
        type: 'circle',
        source: SOURCE_IDS.cellSites,
        'source-layer': 'cell_sites',
        minzoom: CELLS_LAYER_MIN_ZOOM,
      }),
    )
  })

  it('colours cells by radio and keeps unknown values neutral', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const cells = addedLayers().find(
      (layer) => layer.id === LAYER_IDS.cellSiteCircles,
    )
    const circleColor = JSON.stringify(cells?.paint?.['circle-color'])

    for (const colour of Object.values(CELL_RADIO_COLORS)) {
      expect(circleColor).toContain(colour)
    }
    for (const radio of ['GSM', 'UMTS', 'LTE', 'NR', 'CDMA']) {
      expect(circleColor).toContain(radio)
    }
    expect(circleColor).toContain('radio')

    const circleRadius = JSON.stringify(cells?.paint?.['circle-radius'])
    expect(circleRadius).toContain('radio')
    expect(circleRadius).toContain('match')

    const compiled = createExpression(
      cells?.paint?.['circle-color'],
      'circle-color',
    )
    expect(compiled.result).toBe('success')
  })

  it('hides the cell layer when its toggle is off and shows it when on', async () => {
    const { rerender } = render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showCellSites: false },
        })}
      />,
    )
    await waitForMap()

    expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.cellSiteCircles,
      'visibility',
      'none',
    )

    rerender(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showCellSites: true },
        })}
      />,
    )

    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.cellSiteCircles,
        'visibility',
        'visible',
      )
    })
  })

  it('toggles the OpenCelliD (surowe) layer from the layer controls', async () => {
    const { rerender } = render(<MapView {...makeProps()} />)
    await waitForMap()
    await openLayerManager()

    const toggle = screen.getByRole('checkbox', {
      name: 'OpenCelliD (surowe)',
    })
    expect(toggle).not.toBeChecked()
    expect(toggle.getAttribute('title')).toContain(
      'OpenCellID',
    )
    expect(toggle.getAttribute('title')).toContain(
      'CC BY-SA 4.0',
    )

    toggle.click()

    await waitFor(() => {
      expect(currentUi().filters.showCellSites).toBe(true)
    })

    rerender(
      <MapView {...makeProps({ filters: currentUi().filters })} />,
    )

    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.cellSiteCircles,
        'visibility',
        'visible',
      )
    })
  })

  it('shows the cell legend, zoom note, estimated caveat and attribution only while on', async () => {
    const { rerender } = render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showCellSites: false },
        })}
      />,
    )
    await waitForMap()
    await openLayerManager()

    expect(screen.queryByTestId('cells-map-legend')).toBeNull()

    rerender(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showCellSites: true },
        })}
      />,
    )

    const legend = await screen.findByTestId('cells-map-legend')
    expect(within(legend).getByText(CELLS_LAYER_LABEL)).toBeInTheDocument()
    for (const entry of CELL_RADIO_LEGEND) {
      expect(within(legend).getByText(entry.label)).toBeInTheDocument()
    }
    expect(legend).toHaveTextContent(CELLS_ZOOM_NOTE)
    expect(legend).toHaveTextContent('poziomu zbliżenia 10')
    expect(legend).toHaveTextContent(CELLS_APPROXIMATE_NOTE)
    expect(legend).toHaveTextContent('Pozycja szacowana')
    expect(legend).toHaveTextContent(CELLS_SCOPE_NOTE)
    expect(legend).toHaveTextContent(CELLS_ATTRIBUTION)
    expect(legend).toHaveTextContent('OpenCellID')
  })

  it('shows the BTS legend with the exact OpenCelliD attribution only while on', async () => {
    const { rerender } = render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showBtsSites: false },
        })}
      />,
    )
    await waitForMap()
    await openLayerManager()

    expect(screen.queryByTestId('bts-map-legend')).toBeNull()

    rerender(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showBtsSites: true },
        })}
      />,
    )

    const legend = await screen.findByTestId('bts-map-legend')
    expect(within(legend).getByText('BTS (połączone)')).toBeInTheDocument()
    expect(legend).toHaveTextContent(BTS_OPENCELLID_ATTRIBUTION)
    expect(legend).toHaveTextContent('CC BY-SA 4.0')
  })

  it('opens a cell popup from the MVT fields with the estimate caveat and source link', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          cell_id: 123456,
          external_id: 'LTE:260:6:123:456',
          radio: 'LTE',
          mcc: 260,
          mnc: 6,
          lac: 123,
          range_m: 1500,
          samples: 42,
        },
        layer: { id: LAYER_IDS.cellSiteCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(mocks.map.queryRenderedFeatures).toHaveBeenLastCalledWith(
      { x: 10, y: 12 },
      {
        layers: expect.arrayContaining([LAYER_IDS.cellSiteCircles]),
      },
    )

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('<dt>Radio</dt><dd>LTE</dd>')
    expect(html).toContain('<dt>MCC</dt><dd>260</dd>')
    expect(html).toContain('<dt>MNC</dt><dd>6</dd>')
    expect(html).toContain('<dt>LAC</dt><dd>123</dd>')
    expect(html).toContain('<dt>CID</dt><dd>123456</dd>')
    expect(html).toContain('<dt>Zasięg</dt><dd>1500 m</dd>')
    expect(html).toContain('<dt>Próbki</dt><dd>42</dd>')
    expect(html).toContain('href="https://opencellid.org/"')
    expect(html).toContain('Pozycja szacowana')
    expect(html).toContain(CELLS_ATTRIBUTION)
    expect(html).not.toContain('raw')
  })

  it('hides absent cell values in the popup', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          cell_id: 7,
          radio: 'GSM',
          mcc: 260,
          mnc: null,
          lac: null,
          range_m: null,
          samples: null,
        },
        layer: { id: LAYER_IDS.cellSiteCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('<dt>Radio</dt><dd>GSM</dd>')
    expect(html).toContain('<dt>MCC</dt><dd>260</dd>')
    expect(html).toContain('<dt>CID</dt><dd>7</dd>')
    expect(html).not.toContain('<dt>MNC')
    expect(html).not.toContain('<dt>LAC')
    expect(html).not.toContain('<dt>Zasięg')
    expect(html).not.toContain('<dt>Próbki')
    expect(html).toContain(CELLS_APPROXIMATE_NOTE)
    expect(html).toContain(CELLS_ATTRIBUTION)
  })
})

// The canonical UKE key for `uke_site_key("id:42", "site:WAW-01")`:
// SHA-256("id:42|site:WAW-01") first eight bytes, `uke:` prefixed.
const BTS_SITE_KEY = 'uke:63003583b7e061f6'

const btsDetailRequests: string[] = []

function btsDetailHandler(response: BtsSiteDetail) {
  return http.get('/api/v1/bts/:siteKey', ({ request }) => {
    const pathname = new URL(request.url).pathname

    btsDetailRequests.push(
      decodeURIComponent(pathname.replace('/api/v1/bts/', '')),
    )

    return HttpResponse.json(response)
  })
}

function makeBtsSite(
  overrides: Partial<BtsSiteSummary> = {},
): BtsSiteSummary {
  return {
    site_key: BTS_SITE_KEY,
    operator_key: 'orange',
    operator_name: 'Orange',
    match_state: 'MATCHED',
    confidence: 99,
    network_types: ['LTE', 'NR'],
    has_uke: true,
    has_opencellid: true,
    cell_count: 1,
    permit_count: 2,
    status: 'ACTIVE',
    location: { lat: 52.2, lon: 21.0 },
    location_precision: 'UKE_PERMIT',
    location_name: 'Warszawa',
    last_seen_at: null,
    licenses: [
      {
        source: 'UKE',
        license: 'CC BY 4.0',
        attribution: 'Urząd Komunikacji Elektronicznej',
      },
      {
        source: 'OPENCELLID',
        license: 'CC BY-SA 4.0',
        attribution: CELLS_ATTRIBUTION,
      },
    ],
    ...overrides,
  }
}

function makeBtsDetail(
  overrides: Partial<BtsSiteDetail> = {},
): BtsSiteDetail {
  return {
    site: makeBtsSite(),
    uke: [],
    opencellid: [],
    cell_count: 1,
    cells_truncated: false,
    ...overrides,
  }
}

function LocationProbe() {
  const location = useLocation()

  return (
    <div data-testid="location-probe">
      {location.pathname + location.search}
    </div>
  )
}

function BtsPopoverFocusHarness() {
  const [open, setOpen] = useState(false)

  return (
    <div>
      <button type="button" onClick={() => setOpen(true)}>
        Otwórz BTS
      </button>
      {open ? (
        <BtsMapPopover
          siteKey={BTS_SITE_KEY}
          onClose={() => setOpen(false)}
        />
      ) : null}
    </div>
  )
}

function currentSearch(): string {
  const text = screen.getByTestId('location-probe').textContent ?? ''
  const index = text.indexOf('?')
  return index === -1 ? '' : text.slice(index)
}

describe('BTS unified layer', () => {
  it('keeps the unified layer off while the raw UKE layer stays on', () => {
    const filters = createDefaultMapFilters()

    expect(filters.showBtsSites).toBe(false)
    expect(filters.showNetworkSites).toBe(true)
    expect(filters.showCellSites).toBe(false)
  })

  it('keeps station, live and unified-BTS selections mutually exclusive', () => {
    render(<div />)

    act(() => {
      currentUi().setSelectedStationId('station-1')
    })
    act(() => {
      currentUi().setSelectedBtsSiteKey(BTS_SITE_KEY)
    })
    expect(currentUi().selectedStationId).toBeNull()
    expect(currentUi().liveSelection).toBeNull()

    act(() => {
      currentUi().setLiveSelection({ kind: 'repeater', id: 'repeater-1' })
    })
    expect(currentUi().selectedBtsSiteKey).toBeNull()

    act(() => {
      currentUi().setSelectedBtsSiteKey(BTS_SITE_KEY)
    })
    act(() => {
      currentUi().setSelectedStationId('station-2')
    })
    expect(currentUi().selectedBtsSiteKey).toBeNull()

    act(() => {
      currentUi().setSelectedBtsSiteKey(BTS_SITE_KEY)
    })
    act(() => {
      currentUi().setAsOf('2026-09-30')
    })
    expect(currentUi().selectedBtsSiteKey).toBeNull()
  })

  it('builds the current-only bts_sites template without as_of', () => {
    expect(buildCurrentTileUrl('bts_sites')).toBe(
      '/api/v1/map/tiles/bts_sites/{z}/{x}/{y}.mvt',
    )
    expect(buildCurrentTileUrl('bts_sites')).not.toContain('as_of')
  })

  it('adds the current-only BTS source with a z6 circle and z10 label layer', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.btsSites,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildCurrentTileUrl('bts_sites')],
        tileSize: 512,
        maxzoom: 14,
        minzoom: BTS_SITES_LAYER_MIN_ZOOM,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.btsSiteCircles,
        type: 'circle',
        source: SOURCE_IDS.btsSites,
        'source-layer': 'bts_sites',
        minzoom: BTS_SITES_LAYER_MIN_ZOOM,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.btsSiteLabels,
        type: 'symbol',
        source: SOURCE_IDS.btsSites,
        'source-layer': 'bts_sites',
        minzoom: 10,
      }),
    )
  })

  it('colours sites by match_state with the documented BTS palette', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const sites = addedLayers().find(
      (layer) => layer.id === LAYER_IDS.btsSiteCircles,
    )
    const circleColor = JSON.stringify(sites?.paint?.['circle-color'])

    for (const [state, colour] of Object.entries(BTS_MATCH_STATE_COLORS)) {
      expect(circleColor).toContain(state)
      expect(circleColor).toContain(colour)
    }

    const compiled = createExpression(
      sites?.paint?.['circle-color'] as never,
      'circle-color',
    )
    expect(compiled.result).toBe('success')
  })

  it('renders the unified layer above the selected halo and below stations', () => {
    expect(LAYER_ORDER.indexOf(LAYER_IDS.btsSiteCircles)).toBeGreaterThan(
      LAYER_ORDER.indexOf(LAYER_IDS.selectedHalo),
    )
    expect(LAYER_ORDER.indexOf(LAYER_IDS.btsSiteCircles)).toBeLessThan(
      LAYER_ORDER.indexOf(LAYER_IDS.stationCircles),
    )
    expect(LAYER_ORDER.indexOf(LAYER_IDS.btsSiteLabels)).toBeGreaterThan(
      LAYER_ORDER.indexOf(LAYER_IDS.btsSiteCircles),
    )
  })

  it('lets the server gate OpenCelliD-only sites below z10', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const sites = addedLayers().find(
      (layer) => layer.id === LAYER_IDS.btsSiteCircles,
    )

    // The MVT SQL drops OPENCELLID_ONLY/AMBIGUOUS features below z=10; the
    // client must not add a workaround filter that defeats that gate.
    expect(sites?.minzoom).toBe(BTS_SITES_LAYER_MIN_ZOOM)
    expect(sites?.filter).toBeUndefined()
  })

  it('hides the unified layer when its toggle is off and shows it when on', async () => {
    const { rerender } = render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showBtsSites: false },
        })}
      />,
    )
    await waitForMap()

    expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.btsSiteCircles,
      'visibility',
      'none',
    )
    expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.btsSiteLabels,
      'visibility',
      'none',
    )

    rerender(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showBtsSites: true },
        })}
      />,
    )

    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.btsSiteCircles,
        'visibility',
        'visible',
      )
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.btsSiteLabels,
        'visibility',
        'visible',
      )
    })
  })

  it('labels the unified and raw BTS toggles explicitly', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()
    await openLayerManager()

    const unified = screen.getByRole('checkbox', {
      name: 'BTS (połączone)',
    })
    expect(unified).not.toBeChecked()
    expect(unified.getAttribute('title')).toContain(
      'CC BY-SA 4.0',
    )
    expect(unified.getAttribute('title')).toContain(
      BTS_OPENCELLID_ATTRIBUTION,
    )

    expect(
      screen.getByRole('checkbox', {
        name: 'BTS UKE (surowe / historyczne)',
      }),
    ).toBeChecked()
    expect(
      screen.getByRole('checkbox', { name: 'OpenCelliD (surowe)' }),
    ).not.toBeChecked()
  })

  it('selects a BTS site when its circle is clicked', async () => {
    const onSelectBts = vi.fn()
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { site_key: BTS_SITE_KEY, match_state: 'MATCHED' },
        layer: { id: LAYER_IDS.btsSiteCircles },
      },
    ])

    render(<MapView {...makeProps({ onSelectBts })} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(mocks.map.queryRenderedFeatures).toHaveBeenLastCalledWith(
      { x: 10, y: 12 },
      { layers: expect.arrayContaining([LAYER_IDS.btsSiteCircles]) },
    )
    expect(onSelectBts).toHaveBeenCalledWith(BTS_SITE_KEY)
    expect(mocks.popup.setHTML).not.toHaveBeenCalled()
  })

  it('lets a station win a mixed click over a BTS circle', async () => {
    const onSelectStation = vi.fn()
    const onSelectBts = vi.fn()
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { site_key: BTS_SITE_KEY },
        layer: { id: LAYER_IDS.btsSiteCircles },
      },
      {
        properties: { id: 'station-1' },
        layer: { id: LAYER_IDS.stationCircles },
      },
    ])

    render(<MapView {...makeProps({ onSelectStation, onSelectBts })} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(onSelectStation).toHaveBeenCalledWith('station-1')
    expect(onSelectBts).not.toHaveBeenCalled()
  })

  it('lets a live marker win a mixed click over a BTS circle', async () => {
    const onSelectLive = vi.fn()
    const onSelectBts = vi.fn()
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { site_key: BTS_SITE_KEY },
        layer: { id: LAYER_IDS.btsSiteCircles },
      },
      {
        properties: { id: 'repeater-1' },
        layer: { id: LAYER_IDS.liveRepeaterCircles },
      },
    ])

    render(<MapView {...makeProps({ onSelectLive, onSelectBts })} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(onSelectLive).toHaveBeenCalledWith({
      kind: 'repeater',
      id: 'repeater-1',
    })
    expect(onSelectBts).not.toHaveBeenCalled()
  })

  it('does not zoom out when a BTS circle is clicked at a high zoom', async () => {
    server.use(btsDetailHandler(makeBtsDetail()))
    mocks.map.getZoom.mockReturnValue(16)

    renderWithProviders(<MapPage />, { route: '/map' })
    await waitForMap()

    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { site_key: BTS_SITE_KEY, match_state: 'MATCHED' },
        layer: { id: LAYER_IDS.btsSiteCircles },
      },
    ])

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    await waitFor(() => {
      expect(mocks.map.flyTo).toHaveBeenCalledWith({
        center: [21.0, 52.2],
        zoom: 16,
      })
    })
  })

  it('shows operator, match state, confidence, badges and attribution in the popover', async () => {
    server.use(btsDetailHandler(makeBtsDetail()))

    renderWithProviders(
      <BtsMapPopover siteKey={BTS_SITE_KEY} onClose={vi.fn()} />,
    )

    const popover = await screen.findByTestId('bts-map-popover')
    expect(
      await within(popover).findByText('Orange'),
    ).toBeInTheDocument()
    expect(within(popover).getByText('Połączone')).toBeInTheDocument()
    expect(within(popover).getByText('99%')).toBeInTheDocument()
    expect(within(popover).getByText('UKE — pozwolenie')).toBeInTheDocument()
    expect(
      within(popover).getByText('OpenCelliD — obserwacja'),
    ).toBeInTheDocument()
    expect(within(popover).getByText(CELLS_ATTRIBUTION)).toBeInTheDocument()
    expect(
      within(popover).getByRole('link', { name: 'Otwórz w BTS' }),
    ).toHaveAttribute(
      'href',
      `/bts?site=${encodeURIComponent(BTS_SITE_KEY)}`,
    )
  })

  it('shows the explicit error state with a retry when the detail request fails', async () => {
    server.use(
      http.get('/api/v1/bts/:siteKey', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'boom' } },
          { status: 500 },
        ),
      ),
    )

    renderWithProviders(
      <BtsMapPopover siteKey={BTS_SITE_KEY} onClose={vi.fn()} />,
    )

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('boom')
    expect(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeInTheDocument()
  })

  it('uses an accessible dialog with focus, Escape and Polish close label', async () => {
    server.use(btsDetailHandler(makeBtsDetail()))
    const onClose = vi.fn()
    const user = userEvent.setup()

    renderWithProviders(
      <BtsMapPopover siteKey={BTS_SITE_KEY} onClose={onClose} />,
    )

    const popover = await screen.findByTestId('bts-map-popover')
    await within(popover).findByText('Orange')
    expect(popover).toHaveAttribute('role', 'dialog')

    const titleId = popover.getAttribute('aria-labelledby')
    const descriptionId = popover.getAttribute('aria-describedby')
    expect(titleId).toBeTruthy()
    expect(descriptionId).toBeTruthy()
    expect(document.getElementById(titleId as string)).toHaveTextContent(
      'Orange',
    )
    expect(
      document.getElementById(descriptionId as string),
    ).toHaveTextContent('Szczegóły wybranej stacji bazowej BTS.')

    const closeButton = within(popover).getByRole('button', {
      name: 'Zamknij szczegóły BTS',
    })
    expect(closeButton).toHaveFocus()
    expect(
      within(popover).queryByRole('button', { name: /close/i }),
    ).not.toBeInTheDocument()

    await user.keyboard('{Escape}')
    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('closes on Escape with the latest onClose callback', async () => {
    server.use(btsDetailHandler(makeBtsDetail()))
    const firstOnClose = vi.fn()
    const secondOnClose = vi.fn()
    const user = userEvent.setup()

    const { rerender } = renderWithProviders(
      <BtsMapPopover siteKey={BTS_SITE_KEY} onClose={firstOnClose} />,
    )

    await screen.findByText('Orange')
    rerender(
      <BtsMapPopover siteKey={BTS_SITE_KEY} onClose={secondOnClose} />,
    )
    await user.keyboard('{Escape}')

    expect(firstOnClose).not.toHaveBeenCalled()
    expect(secondOnClose).toHaveBeenCalledTimes(1)
  })

  it('restores focus to the previously focused trigger when closed', async () => {
    server.use(btsDetailHandler(makeBtsDetail()))
    const user = userEvent.setup()

    renderWithProviders(<BtsPopoverFocusHarness />)

    const trigger = screen.getByRole('button', { name: 'Otwórz BTS' })
    await user.click(trigger)

    const popover = await screen.findByTestId('bts-map-popover')
    const closeButton = within(popover).getByRole('button', {
      name: 'Zamknij szczegóły BTS',
    })
    await waitFor(() => {
      expect(closeButton).toHaveFocus()
    })

    await user.keyboard('{Escape}')

    await waitFor(() => {
      expect(screen.queryByTestId('bts-map-popover')).not.toBeInTheDocument()
      expect(trigger).toHaveFocus()
    })
  })

  it('omits OpenCelliD attribution for a UKE-only site', async () => {
    const site = makeBtsSite({
      match_state: 'UKE_ONLY',
      has_opencellid: false,
      cell_count: 0,
      licenses: [
        {
          source: 'UKE',
          license: 'CC BY 4.0',
          attribution: 'Urząd Komunikacji Elektronicznej',
        },
      ],
    })
    server.use(
      btsDetailHandler(
        makeBtsDetail({ site, uke: [], opencellid: [], cell_count: 0 }),
      ),
    )

    renderWithProviders(
      <BtsMapPopover siteKey={BTS_SITE_KEY} onClose={vi.fn()} />,
    )

    const popover = await screen.findByTestId('bts-map-popover')
    expect(
      await within(popover).findByText('Tylko pozwolenie (UKE)'),
    ).toBeInTheDocument()
    expect(within(popover).getByTestId('bts-map-uke-license')).toHaveTextContent(
      'UKE: CC BY 4.0',
    )
    expect(
      within(popover).queryByTestId('bts-map-opencellid-license'),
    ).not.toBeInTheDocument()
    expect(
      within(popover).queryByTestId('bts-map-opencellid-attribution'),
    ).not.toBeInTheDocument()
    expect(
      within(popover).queryByTestId('bts-map-estimated-note'),
    ).not.toBeInTheDocument()
  })

  it('shows an explicit catalog-only message for a site without coordinates', async () => {
    const site = makeBtsSite({
      match_state: 'OPENCELLID_ONLY',
      has_uke: false,
      permit_count: 0,
      status: 'OBSERVED',
      network_types: ['LTE'],
      location: null,
      location_precision: 'UNKNOWN',
      location_name: null,
      licenses: [
        {
          source: 'OPENCELLID',
          license: 'CC BY-SA 4.0',
          attribution: CELLS_ATTRIBUTION,
        },
      ],
    })
    server.use(
      btsDetailHandler(
        makeBtsDetail({
          site,
          uke: [],
          opencellid: [
            {
              cell_site_id: 7,
              external_id: 'LTE:260:1:1:7',
              radio: 'LTE',
              mcc: 260,
              mnc: 1,
              lac: null,
              cid: 7,
              pci_psc: null,
              range_m: null,
              samples: null,
              first_seen_at: null,
              updated_at: null,
              fetched_at: '2026-12-05T00:00:00Z',
              precision: 'estimated',
              location: null,
              license: 'CC BY-SA 4.0',
              attribution: CELLS_ATTRIBUTION,
            },
          ],
          cell_count: 1,
        }),
      ),
    )

    renderWithProviders(
      <BtsMapPopover siteKey={BTS_SITE_KEY} onClose={vi.fn()} />,
    )

    const popover = await screen.findByTestId('bts-map-popover')
    expect(
      await within(popover).findByTestId('bts-map-no-location'),
    ).toHaveTextContent('Brak współrzędnych — BTS dostępny tylko w katalogu.')
    expect(
      within(popover).getByRole('link', { name: 'Otwórz w BTS' }),
    ).toHaveAttribute('href', `/bts?site=${encodeURIComponent(BTS_SITE_KEY)}`)
  })

  it('opens the popover after a map click on the BTS layer', async () => {
    server.use(btsDetailHandler(makeBtsDetail()))

    renderWithProviders(<MapPage />, { route: '/map' })
    await waitForMap()

    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { site_key: BTS_SITE_KEY, match_state: 'MATCHED' },
        layer: { id: LAYER_IDS.btsSiteCircles },
      },
    ])

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    const popover = await screen.findByTestId('bts-map-popover')
    expect(
      await within(popover).findByText('Orange'),
    ).toBeInTheDocument()
  })
})

describe('BTS density layers', () => {
  it('keeps both layers off by default', () => {
    const filters = createDefaultMapFilters()

    expect(filters.showBtsClusters).toBe(false)
    expect(filters.showBtsHeatmap).toBe(false)
  })

  it('adds the bts_clusters source with z5–9 layers and the BTS heatmap', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.btsClusters,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildCurrentTileUrl('bts_clusters')],
        tileSize: 512,
        maxzoom: 9,
        minzoom: BTS_CLUSTERS_MIN_ZOOM,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.btsClusterCircles,
        type: 'circle',
        source: SOURCE_IDS.btsClusters,
        'source-layer': 'bts_clusters',
        minzoom: BTS_CLUSTERS_MIN_ZOOM,
        maxzoom: 10,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.btsClusterLabels,
        type: 'symbol',
        source: SOURCE_IDS.btsClusters,
        'source-layer': 'bts_clusters',
        minzoom: BTS_CLUSTERS_MIN_ZOOM,
        maxzoom: 10,
      }),
    )
    expect(mocks.map.addLayer).toHaveBeenCalledWith(
      expect.objectContaining({
        id: LAYER_IDS.btsHeatmap,
        type: 'heatmap',
        source: SOURCE_IDS.btsSites,
        'source-layer': 'bts_sites',
      }),
    )
  })

  it('uses validated palette tokens and style expressions for clusters and heatmap', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const palette = getMapPalette('light')
    const layers = addedLayers()
    const circles = layers.find(
      (layer) => layer.id === LAYER_IDS.btsClusterCircles,
    )
    const labels = layers.find(
      (layer) => layer.id === LAYER_IDS.btsClusterLabels,
    )
    const heatmap = layers.find((layer) => layer.id === LAYER_IDS.btsHeatmap)

    expect(circles?.paint?.['circle-color']).toBe(palette.btsClusters.fill)
    expect(labels?.paint?.['text-color']).toBe(palette.btsClusters.text)
    expect(JSON.stringify(labels?.layout?.['text-field'])).toContain('count')
    expect(JSON.stringify(heatmap?.paint?.['heatmap-weight'])).toContain('zoom')
    expect(JSON.stringify(heatmap?.paint?.['heatmap-radius'])).toContain('zoom')
    const heatmapColor = JSON.stringify(heatmap?.paint?.['heatmap-color'])
    for (const colour of Object.values(palette.btsHeatmap)) {
      expect(heatmapColor).toContain(colour)
    }

    for (const [expression, type] of [
      [circles?.paint?.['circle-radius'], 'circle-radius'],
      [circles?.paint?.['circle-color'], 'circle-color'],
      [labels?.layout?.['text-field'], 'text-field'],
      [heatmap?.paint?.['heatmap-weight'], 'heatmap-weight'],
      [heatmap?.paint?.['heatmap-radius'], 'heatmap-radius'],
      [heatmap?.paint?.['heatmap-color'], 'heatmap-color'],
    ] as const) {
      const compiled = createExpression(expression as never, type)
      expect(compiled.result, type).toBe('success')
    }
  })

  it('validates the built BTS cluster layers with the full MapLibre style validator', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const layers = addedLayers()
    const circles = layers.find(
      (layer) => layer.id === LAYER_IDS.btsClusterCircles,
    )
    const labels = layers.find(
      (layer) => layer.id === LAYER_IDS.btsClusterLabels,
    )
    expect(circles).toBeDefined()
    expect(labels).toBeDefined()

    const style = {
      version: 8,
      glyphs: 'https://example.test/{fontstack}/{range}.pbf',
      sources: {
        [SOURCE_IDS.btsClusters]: {
          type: 'vector',
          tiles: ['https://example.test/bts_clusters/{z}/{x}/{y}.mvt'],
          tileSize: 512,
          minzoom: BTS_CLUSTERS_MIN_ZOOM,
          maxzoom: 9,
        },
      },
      layers: [
        { id: 'background', type: 'background' },
        circles,
        labels,
      ],
    }
    const errors = validateStyleMin(style as never)
    expect(errors.map((error) => error.message)).toEqual([])

    // The pre-fix nested-zoom circle-radius shape must be rejected.
    const invalid = {
      ...style,
      layers: [
        { id: 'background', type: 'background' },
        {
          ...circles,
          id: 'invalid-cluster-circles',
          paint: {
            ...circles?.paint,
            'circle-radius': [
              '+',
              ['interpolate', ['linear'], ['zoom'], 5, 7, 9, 11],
              [
                'min',
                12,
                ['*', 2, ['sqrt', ['coalesce', ['get', 'count'], 1]]],
              ],
            ],
          },
        },
      ],
    }
    const invalidErrors = validateStyleMin(invalid as never)
    expect(invalidErrors.length).toBeGreaterThan(0)
    expect(invalidErrors.map((error) => error.message).join(' ')).toMatch(
      /zoom.*interpolate|interpolate|step/i,
    )
  })

  it('orders the heatmap below individual sites and clusters above sites', () => {
    expect(LAYER_ORDER.indexOf(LAYER_IDS.btsHeatmap)).toBeLessThan(
      LAYER_ORDER.indexOf(LAYER_IDS.btsSiteCircles),
    )
    expect(LAYER_ORDER.indexOf(LAYER_IDS.btsSiteCircles)).toBeLessThan(
      LAYER_ORDER.indexOf(LAYER_IDS.btsClusterCircles),
    )
    expect(LAYER_ORDER.indexOf(LAYER_IDS.btsClusterLabels)).toBeGreaterThan(
      LAYER_ORDER.indexOf(LAYER_IDS.btsClusterCircles),
    )
  })

  it('adds clusters above unified sites and lets a cluster win an overlapping click', async () => {
    const onSelectBts = vi.fn()
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { site_key: 'uke:1' },
        geometry: { type: 'Point', coordinates: [21.0, 52.2] },
        layer: { id: LAYER_IDS.btsSiteCircles },
      },
      {
        properties: { count: 4 },
        geometry: { type: 'Point', coordinates: [21.0, 52.2] },
        layer: { id: LAYER_IDS.btsClusterCircles },
      },
    ])

    render(<MapView {...makeProps({ onSelectBts })} />)
    await waitForMap()

    const addedIds = addedLayers().map((layer) => layer.id)
    expect(addedIds.indexOf(LAYER_IDS.btsHeatmap)).toBeLessThan(
      addedIds.indexOf(LAYER_IDS.btsSiteCircles),
    )
    expect(addedIds.indexOf(LAYER_IDS.btsSiteCircles)).toBeLessThan(
      addedIds.indexOf(LAYER_IDS.btsClusterCircles),
    )
    expect(addedIds.indexOf(LAYER_IDS.btsClusterCircles)).toBeLessThan(
      addedIds.indexOf(LAYER_IDS.btsClusterLabels),
    )

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lon: 21.0 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('Klaster BTS: 4 stacji — przybliż')
    expect(onSelectBts).not.toHaveBeenCalled()
  })

  it('shows the cluster and heatmap toggles, legends and visibility', async () => {
    const { rerender } = render(
      <MapView
        {...makeProps({
          filters: {
            ...EMPTY_FILTERS,
            showBtsClusters: false,
            showBtsHeatmap: false,
          },
        })}
      />,
    )
    await waitForMap()
    expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.btsClusterCircles,
      'visibility',
      'none',
    )
    expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.btsHeatmap,
      'visibility',
      'none',
    )
    await openLayerManager()
    const clusterToggle = screen.getByRole('checkbox', {
      name: BTS_CLUSTERS_LAYER_LABEL,
    })
    const heatmapToggle = screen.getByRole('checkbox', {
      name: BTS_HEATMAP_LAYER_LABEL,
    })
    expect(clusterToggle).not.toBeChecked()
    expect(heatmapToggle).not.toBeChecked()
    expect(screen.queryByTestId('bts-clusters-map-legend')).toBeNull()
    expect(screen.queryByTestId('bts-heatmap-map-legend')).toBeNull()

    rerender(
      <MapView
        {...makeProps({
          filters: {
            ...EMPTY_FILTERS,
            showBtsClusters: true,
            showBtsHeatmap: true,
          },
        })}
      />,
    )

    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.btsClusterCircles,
        'visibility',
        'visible',
      )
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.btsHeatmap,
        'visibility',
        'visible',
      )
    })
    const clusterLegend = await screen.findByTestId('bts-clusters-map-legend')
    expect(clusterLegend).toHaveTextContent(BTS_CLUSTERS_LAYER_LABEL)
    expect(clusterLegend).toHaveTextContent(BTS_OPENCELLID_ATTRIBUTION)
    const heatmapLegend = await screen.findByTestId('bts-heatmap-map-legend')
    expect(heatmapLegend).toHaveTextContent(BTS_HEATMAP_LAYER_LABEL)
    expect(heatmapLegend).toHaveTextContent('Niska gęstość')
    expect(heatmapLegend).toHaveTextContent(BTS_OPENCELLID_ATTRIBUTION)

    // The cluster count symbol follows the global labels toggle.
    rerender(
      <MapView
        {...makeProps({
          filters: {
            ...EMPTY_FILTERS,
            showBtsClusters: true,
            showBtsHeatmap: true,
            showLabels: false,
          },
        })}
      />,
    )
    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.btsClusterLabels,
        'visibility',
        'none',
      )
    })
  })

  it('opens a cluster popup and flies to zoom 10 from Przybliż', async () => {
    const onSelectBts = vi.fn()
    const button = document.createElement('button')
    button.setAttribute('data-bts-cluster-zoom', 'true')
    const element = document.createElement('div')
    element.appendChild(button)
    mocks.popup.getElement.mockReturnValue(element)
    mocks.map.getZoom.mockReturnValue(7)
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { count: 3 },
        geometry: { type: 'Point', coordinates: [21.0, 52.2] },
        layer: { id: LAYER_IDS.btsClusterCircles },
      },
    ])

    render(<MapView {...makeProps({ onSelectBts })} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.0, lng: 20.0 },
    })

    expect(mocks.map.queryRenderedFeatures).toHaveBeenLastCalledWith(
      { x: 10, y: 12 },
      { layers: expect.arrayContaining([LAYER_IDS.btsClusterCircles]) },
    )
    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('Klaster BTS: 3 stacji — przybliż')
    expect(html).toContain('Przybliż')
    expect(html).toContain('data-bts-cluster-zoom="true"')
    expect(onSelectBts).not.toHaveBeenCalled()

    button.click()

    expect(mocks.map.flyTo).toHaveBeenCalledWith({
      center: [21.0, 52.2],
      zoom: 10,
    })
    expect(mocks.popup.remove).toHaveBeenCalled()
  })

  it('caps the cluster Przybliż target at zoom 10 even when clicked from zoom 9', async () => {
    const onSelectBts = vi.fn()
    const button = document.createElement('button')
    button.setAttribute('data-bts-cluster-zoom', 'true')
    const element = document.createElement('div')
    element.appendChild(button)
    mocks.popup.getElement.mockReturnValue(element)
    mocks.map.getZoom.mockReturnValue(9)
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { count: 6 },
        geometry: { type: 'Point', coordinates: [21.0, 52.2] },
        layer: { id: LAYER_IDS.btsClusterCircles },
      },
    ])

    render(<MapView {...makeProps({ onSelectBts })} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.0, lng: 20.0 },
    })
    button.click()

    expect(mocks.map.flyTo).toHaveBeenCalledWith({
      center: [21.0, 52.2],
      zoom: 10,
    })
  })
})

describe('BTS map deep link', () => {
  beforeEach(() => {
    btsDetailRequests.length = 0
    server.use(
      http.get('/api/v1/stations/:id', () =>
        HttpResponse.json(
          { error: { code: 'not_found', message: 'station not found' } },
          { status: 404 },
        ),
      ),
      btsDetailHandler(makeBtsDetail()),
    )
  })

  const btsRoute = `/map?bts=${encodeURIComponent(BTS_SITE_KEY)}`

  function renderMapPage(route: string) {
    return renderWithProviders(
      <>
        <MapPage />
        <LocationProbe />
      </>,
      { route },
    )
  }

  it('fetches the detail, flies to the site and opens the popover', async () => {
    renderMapPage(btsRoute)
    await waitForMap()

    await waitFor(() => {
      expect(btsDetailRequests).toEqual([BTS_SITE_KEY])
    })
    await waitFor(() => {
      expect(mocks.map.flyTo).toHaveBeenCalledWith({
        center: [21.0, 52.2],
        zoom: 12,
      })
    })

    // The layer is default-off; the deep link must reveal the selected site.
    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.btsSiteCircles,
        'visibility',
        'visible',
      )
    })
    const popover = await screen.findByTestId('bts-map-popover')
    expect(within(popover).getByText('Orange')).toBeInTheDocument()
    expect(new URLSearchParams(currentSearch()).get('bts')).toBe(
      BTS_SITE_KEY,
    )
  })

  it('clears a historical view to live before showing the popover', async () => {
    renderMapPage(
      `/map?as_of=2026-09-30&bts=${encodeURIComponent(BTS_SITE_KEY)}`,
    )
    await waitForMap()

    expect(await screen.findByTestId('bts-map-popover')).toBeInTheDocument()
    await waitFor(() => {
      const params = new URLSearchParams(currentSearch())
      expect(params.has('as_of')).toBe(false)
      expect(params.get('bts')).toBe(BTS_SITE_KEY)
    })
  })

  it('gives a station deep link precedence over bts and strips the bts param', async () => {
    renderMapPage(
      `/map?station=station-1&bts=${encodeURIComponent(BTS_SITE_KEY)}`,
    )
    await waitForMap()

    expect(
      await screen.findByRole('heading', { name: 'Stacja nie znaleziona' }),
    ).toBeInTheDocument()
    await waitFor(() => {
      const params = new URLSearchParams(currentSearch())
      expect(params.get('station')).toBe('station-1')
      expect(params.has('bts')).toBe(false)
    })
    expect(screen.queryByTestId('bts-map-popover')).not.toBeInTheDocument()
  })

  it('gives a live deep link precedence over bts and strips the bts param', async () => {
    server.use(
      http.get('/api/v1/live/repeaters/:id', () =>
        HttpResponse.json(
          { error: { code: 'not_found', message: 'repeater not found' } },
          { status: 404 },
        ),
      ),
    )

    renderMapPage(
      `/map?live=repeater:repeater-1&bts=${encodeURIComponent(BTS_SITE_KEY)}`,
    )
    await waitForMap()

    expect(await screen.findByTestId('live-detail-popover')).toBeInTheDocument()
    await waitFor(() => {
      const params = new URLSearchParams(currentSearch())
      expect(params.get('live')).toBe('repeater:repeater-1')
      expect(params.has('bts')).toBe(false)
    })
    expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.btsSiteCircles,
      'visibility',
      'none',
    )
    expect(screen.queryByTestId('bts-map-popover')).not.toBeInTheDocument()
  })

  it('clears the station selection and its param when a BTS site is selected', async () => {
    renderMapPage('/map?station=station-1')
    await waitForMap()
    expect(
      await screen.findByRole('heading', { name: 'Stacja nie znaleziona' }),
    ).toBeInTheDocument()

    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { site_key: BTS_SITE_KEY, match_state: 'MATCHED' },
        layer: { id: LAYER_IDS.btsSiteCircles },
      },
    ])
    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lon: 21.0 },
    })

    expect(await screen.findByTestId('bts-map-popover')).toBeInTheDocument()
    await waitFor(() => {
      const params = new URLSearchParams(currentSearch())
      expect(params.get('bts')).toBe(BTS_SITE_KEY)
      expect(params.has('station')).toBe(false)
    })
    expect(
      screen.queryByRole('heading', { name: 'Stacja nie znaleziona' }),
    ).not.toBeInTheDocument()
  })

  it('removes the bts param when the selection is cleared', async () => {
    renderMapPage(btsRoute)
    await waitForMap()

    const popover = await screen.findByTestId('bts-map-popover')
    fireEvent.click(
      within(popover).getByRole('button', {
        name: 'Zamknij szczegóły BTS',
      }),
    )

    await waitFor(() => {
      expect(new URLSearchParams(currentSearch()).has('bts')).toBe(false)
    })
  })
})

describe('Station compare bar', () => {
  function compareDetail(id: string): StationDetail {
    return {
      id,
      station_name: id === 'station-1' ? 'Alpha FM' : 'Beta FM',
      callsign: id === 'station-1' ? 'SP5ABC' : 'SQ9XYZ',
      station_kind: 'FB',
      network_type: 'FM',
      source_type: 'RRL',
      status: 'ACTIVE',
      location: { lat: 52.2297, lon: 21.0122 },
      location_name: 'Warszawa',
      location_precision: 'EXACT',
      valid_to: '2027-01-01',
      data_quality: 'HIGH',
      permit_number: 'RRL/1',
      permit_status: 'Ważne',
      operator_name: id === 'station-1' ? 'Operator A' : 'Operator B',
      teryt_code: '146501',
      coverage_radius_km: 5,
      point_b_location: null,
      link_group_key: null,
      link_length_km: null,
      link_bearing_deg: null,
      first_seen_snapshot: '2026-01-01',
      last_seen_snapshot: '2026-09-30',
      channels: [],
      sources: [],
    }
  }

  it('hides the compare bar when nothing is selected', () => {
    renderWithProviders(<MapShellControls />)

    expect(screen.queryByTestId('compare-bar')).not.toBeInTheDocument()
  })

  it('shows selected labels, opens the compare sheet and clears the selection', async () => {
    server.use(
      http.get('/api/v1/stations/:id', ({ params }) =>
        HttpResponse.json(compareDetail(String(params.id))),
      ),
    )
    const user = userEvent.setup()
    renderWithProviders(<MapShellControls />, {
      mapUi: {
        asOf: '2026-09-30',
        compareStationIds: ['station-1', 'station-2'],
        compareStationLabels: {
          'station-1': 'Alpha FM',
          'station-2': 'Beta FM',
        },
      },
    })

    const bar = screen.getByTestId('compare-bar')
    expect(within(bar).getByText('Alpha FM')).toBeInTheDocument()
    expect(within(bar).getByText('Beta FM')).toBeInTheDocument()

    await user.click(
      within(bar).getByRole('button', { name: 'Porównaj (2)' }),
    )
    const dialog = await screen.findByRole('dialog', {
      name: 'Porównanie stacji',
    })
    expect(
      await within(dialog).findByText(
        'Tryb historyczny: dane na dzień 30.09.2026.',
      ),
    ).toBeInTheDocument()

    await user.click(
      within(dialog).getByRole('button', { name: 'Zamknij' }),
    )
    await waitFor(() => {
      expect(
        screen.queryByRole('dialog', { name: 'Porównanie stacji' }),
      ).not.toBeInTheDocument()
    })
    expect(screen.getByTestId('compare-bar')).toBeInTheDocument()

    await user.click(within(bar).getByRole('button', { name: 'Wyczyść' }))
    await waitFor(() => {
      expect(getRenderedMapUi().compareStationIds).toEqual([])
    })
    expect(screen.queryByTestId('compare-bar')).not.toBeInTheDocument()
  })

  it('hides the compare bar while measuring and restores it without losing the selection', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapShellControls />, {
      mapUi: {
        compareStationIds: ['station-1'],
        compareStationLabels: { 'station-1': 'Alpha FM' },
        mapTool: 'measure',
        measure: { mode: 'distance', points: [], radiusKm: null },
      },
    })

    expect(screen.getByTestId('measure-panel')).toBeInTheDocument()
    expect(screen.queryByTestId('compare-bar')).not.toBeInTheDocument()

    await user.click(
      within(screen.getByTestId('measure-panel')).getByRole('button', {
        name: 'Wyczyść',
      }),
    )

    await waitFor(() => {
      expect(screen.queryByTestId('measure-panel')).not.toBeInTheDocument()
    })
    const bar = screen.getByTestId('compare-bar')
    expect(within(bar).getByText('Alpha FM')).toBeInTheDocument()
    expect(getRenderedMapUi().compareStationIds).toEqual(['station-1'])
    expect(getRenderedMapUi().measure).toBeNull()
  })
})

describe('MapView theme, palette, controls, accessibility and failures', () => {
  it('uses the light style URL, dark palette-ready layers and Polish locale by default', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const options = mocks.mapOptions[0] as Record<string, unknown>
    expect(options.style).toBe(getMapStyleUrl('light'))
    expect(options.keyboard).toBe(false)
    expect(options.locale).toMatchObject(POLISH_MAP_LOCALE)
    expect((options.locale as Record<string, string>)['NavigationControl.ZoomIn']).toBe(
      'Przybliż mapę',
    )

    const light = getMapPalette('light')
    const labels = addedLayers().find(
      (layer) => layer.id === LAYER_IDS.stationLabels,
    )
    expect(labels?.paint?.['text-color']).toBe(light.labelText)
    expect(labels?.paint?.['text-halo-color']).toBe(light.labelHalo)
    const circles = addedLayers().find(
      (layer) => layer.id === LAYER_IDS.stationCircles,
    )
    expect(circles?.paint?.['circle-stroke-color']).toBe(light.markerStroke)
  })

  it('selects the dark style URL and dark palette when the stored theme is dark', async () => {
    window.localStorage.setItem('ui-theme', 'dark')
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const options = mocks.mapOptions[0] as Record<string, unknown>
    expect(options.style).toBe(getMapStyleUrl('dark'))

    const dark = getMapPalette('dark')
    const labels = addedLayers().find(
      (layer) => layer.id === LAYER_IDS.stationLabels,
    )
    expect(labels?.paint?.['text-color']).toBe(dark.labelText)
    expect(labels?.paint?.['text-halo-color']).toBe(dark.labelHalo)
  })

  it('switches style on theme change and re-adds all layers, filters and overlays with the new palette', async () => {
    render(
      <>
        <MapView {...makeProps()} />
        <ThemeSwitchButton />
      </>,
    )
    await waitForMap()

    mocks.map.addSource.mockClear()
    mocks.map.addLayer.mockClear()
    mocks.map.setFilter.mockClear()
    mocks.map.setLayoutProperty.mockClear()
    mocks.map.setStyle.mockClear()
    mocks.map.jumpTo.mockClear()

    fireEvent.click(screen.getByRole('button', { name: /Motyw: light/ }))

    await waitFor(() => {
      expect(mocks.map.setStyle).toHaveBeenCalledWith(getMapStyleUrl('dark'))
    })
    expect(mocks.map.jumpTo).not.toHaveBeenCalled()

    act(() => {
      mocks.emitStyleLoad()
    })

    await waitFor(() => {
      expect(mocks.map.addLayer).toHaveBeenCalled()
    })

    expect(mocks.map.addSource).toHaveBeenCalledTimes(
      Object.keys(SOURCE_IDS).length + 6,
    )
    expect(mocks.map.setFilter).toHaveBeenCalled()
    expect(mocks.map.setLayoutProperty).toHaveBeenCalled()

    const dark = getMapPalette('dark')
    const labels = addedLayers().find(
      (layer) => layer.id === LAYER_IDS.stationLabels,
    )
    expect(labels?.paint?.['text-color']).toBe(dark.labelText)
    expect(labels?.paint?.['text-halo-color']).toBe(dark.labelHalo)
  })

  it('renders the persistent Atrybucje control with active-layer legal links', async () => {
    render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showBroadcastSites: true },
        })}
      />,
    )
    await waitForMap()

    const button = screen.getByRole('button', { name: 'Atrybucje' })
    expect(button).toHaveAttribute('aria-expanded', 'false')
    fireEvent.click(button)
    expect(button).toHaveAttribute('aria-expanded', 'true')

    const panel = await screen.findByTestId('map-attributions-panel')
    expect(panel).toHaveTextContent(DAB_ATTRIBUTION)
    expect(panel).toHaveTextContent(DAB_LICENSE)
    expect(
      within(panel).getByRole('link', { name: DAB_SOURCE_LINK_LABEL }),
    ).toHaveAttribute('href', DAB_SOURCE_URL)
    expect(
      screen.queryByRole('dialog', { name: 'Menedżer warstw' }),
    ).not.toBeInTheDocument()
  })

  it('renders localized zoom and north controls with coarse touch targets', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const zoomIn = screen.getByRole('button', { name: 'Przybliż mapę' })
    const zoomOut = screen.getByRole('button', { name: 'Oddal mapę' })
    const north = screen.getByRole('button', { name: 'Ustaw północ' })

    for (const button of [zoomIn, zoomOut, north]) {
      expect(button).toHaveClass(
        'pointer-coarse:min-h-11',
        'pointer-coarse:min-w-11',
      )
    }

    fireEvent.click(zoomIn)
    fireEvent.click(zoomOut)
    fireEvent.click(north)

    expect(mocks.map.zoomIn).toHaveBeenCalled()
    expect(mocks.map.zoomOut).toHaveBeenCalled()
    expect(mocks.map.resetNorth).toHaveBeenCalled()
  })

  it('makes the map region keyboard accessible with pan, zoom and north shortcuts', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const region = screen.getByRole('region', { name: 'Mapa stacji' })
    expect(screen.queryByRole('application')).toBeNull()
    expect(region).toHaveAttribute('tabindex', '0')
    expect(region).toHaveAttribute(
      'aria-describedby',
      'map-keyboard-instructions',
    )
    expect(
      screen.getByText(/Użyj strzałek, aby przesuwać mapę/),
    ).toBeInTheDocument()

    fireEvent.keyDown(region, { key: 'ArrowLeft' })
    fireEvent.keyDown(region, { key: 'ArrowRight' })
    fireEvent.keyDown(region, { key: 'ArrowUp' })
    fireEvent.keyDown(region, { key: 'ArrowDown' })
    expect(mocks.map.panBy).toHaveBeenCalledWith([-80, 0], { duration: 0 })
    expect(mocks.map.panBy).toHaveBeenCalledWith([80, 0], { duration: 0 })
    expect(mocks.map.panBy).toHaveBeenCalledWith([0, -80], { duration: 0 })
    expect(mocks.map.panBy).toHaveBeenCalledWith([0, 80], { duration: 0 })

    fireEvent.keyDown(region, { key: '+' })
    fireEvent.keyDown(region, { key: '-' })
    expect(mocks.map.zoomIn).toHaveBeenCalled()
    expect(mocks.map.zoomOut).toHaveBeenCalled()

    fireEvent.keyDown(region, { key: '0' })
    fireEvent.keyDown(region, { key: 'Home' })
    expect(mocks.map.resetNorth).toHaveBeenCalledTimes(2)

    mocks.map.panBy.mockClear()
    const input = document.createElement('input')
    region.appendChild(input)
    fireEvent.keyDown(input, { key: 'ArrowRight' })
    expect(mocks.map.panBy).not.toHaveBeenCalled()
    input.remove()
  })

  it('ignores map keyboard shortcuts while Ctrl, Meta or Alt is held', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const region = screen.getByRole('region', { name: 'Mapa stacji' })
    mocks.map.panBy.mockClear()
    mocks.map.zoomIn.mockClear()
    mocks.map.zoomOut.mockClear()
    mocks.map.resetNorth.mockClear()

    for (const modifier of [
      { ctrlKey: true },
      { metaKey: true },
      { altKey: true },
    ]) {
      expect(
        fireEvent.keyDown(region, { key: 'ArrowRight', ...modifier }),
      ).toBe(true)
      expect(
        fireEvent.keyDown(region, { key: '-', ...modifier }),
      ).toBe(true)
      expect(
        fireEvent.keyDown(region, { key: 'Home', ...modifier }),
      ).toBe(true)
    }

    expect(mocks.map.panBy).not.toHaveBeenCalled()
    expect(mocks.map.zoomIn).not.toHaveBeenCalled()
    expect(mocks.map.zoomOut).not.toHaveBeenCalled()
    expect(mocks.map.resetNorth).not.toHaveBeenCalled()

    fireEvent.keyDown(region, { key: '+', shiftKey: true })
    expect(mocks.map.zoomIn).toHaveBeenCalledTimes(1)
  })

  it('shows a loading overlay until the style loads and hides controls while loading', async () => {
    render(<MapView {...makeProps()} />)

    await waitFor(() => {
      expect(mocks.handlers['style.load']).toBeTypeOf('function')
    })
    expect(screen.getByTestId('map-loading')).toHaveTextContent(
      'Ładowanie mapy',
    )
    expect(
      screen.queryByRole('button', { name: 'Przybliż mapę' }),
    ).not.toBeInTheDocument()

    act(() => {
      mocks.emitStyleLoad()
    })

    await waitFor(() => {
      expect(screen.queryByTestId('map-loading')).not.toBeInTheDocument()
    })
    expect(
      screen.getByRole('button', { name: 'Przybliż mapę' }),
    ).toBeInTheDocument()
  })

  it('shows an alert with a working retry button after a style failure', async () => {
    render(<MapView {...makeProps()} />)

    await waitFor(() => {
      expect(mocks.handlers.error).toBeTypeOf('function')
    })
    act(() => {
      mocks.handlers.error({ error: new Error('style failed') })
    })

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('Nie udało się załadować mapy')
    expect(
      screen.queryByRole('button', { name: 'Przybliż mapę' }),
    ).not.toBeInTheDocument()
    expect(mocks.Map).toHaveBeenCalledTimes(1)

    fireEvent.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))

    await waitFor(() => {
      expect(mocks.Map).toHaveBeenCalledTimes(2)
    })
    await waitFor(() => {
      expect(mocks.handlers['style.load']).toBeTypeOf('function')
    })
    act(() => {
      mocks.emitStyleLoad()
    })
    await waitFor(() => {
      expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    })
  })

  it('shows a specific WebGL message when WebGL is unavailable and retries', async () => {
    mocks.supported.mockReturnValueOnce(false)
    render(<MapView {...makeProps()} />)

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('WebGL')
    expect(alert).toHaveTextContent('Mapa nie może zostać wyświetlona')
    expect(mocks.Map).not.toHaveBeenCalled()

    fireEvent.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))
    await waitFor(() => {
      expect(mocks.Map).toHaveBeenCalledTimes(1)
    })
  })

  it('shows the WebGL message when the MapLibre constructor throws a context error', async () => {
    mocks.Map.mockImplementationOnce(function () {
      throw new Error('Failed to initialize WebGL context')
    })
    render(<MapView {...makeProps()} />)

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('WebGL')
  })

  it('exposes zoom, visible feature queries and viewport subscriptions on the handle', async () => {
    const ref = createRef<MapHandle>()
    render(<MapView {...makeProps()} ref={ref} />)
    await waitForMap()

    ref.current?.zoomIn()
    ref.current?.zoomOut()
    ref.current?.resetNorth()
    expect(mocks.map.zoomIn).toHaveBeenCalled()
    expect(mocks.map.zoomOut).toHaveBeenCalled()
    expect(mocks.map.resetNorth).toHaveBeenCalled()

    mocks.map.queryRenderedFeatures.mockClear()
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          id: 'st-1',
          station_name: 'Stacja A',
          callsign: 'SP1',
          status: 'ACTIVE',
        },
        layer: { id: LAYER_IDS.stationCircles },
        geometry: { type: 'Point', coordinates: [21.0, 52.0] },
      },
      {
        properties: {
          site_key: 'bts-1',
          name: 'BTS-1',
          status: 'ACTIVE',
        },
        layer: { id: LAYER_IDS.btsSiteCircles },
        geometry: { type: 'Point', coordinates: [19.0, 50.0] },
      },
    ])

    const features = ref.current?.queryVisibleFeatures() ?? []
    expect(features).toHaveLength(2)
    expect(features[0]).toMatchObject({
      id: 'st-1',
      layerId: LAYER_IDS.stationCircles,
      title: 'Stacja A',
      lngLat: [21.0, 52.0],
    })
    expect(features[0]?.subtitle).toBe('Aktywna')
    expect(features[1]).toMatchObject({
      id: 'bts-1',
      layerId: LAYER_IDS.btsSiteCircles,
      title: 'BTS-1',
      lngLat: [19.0, 50.0],
    })
    expect(mocks.map.queryRenderedFeatures).toHaveBeenCalledWith({
      layers: expect.arrayContaining([LAYER_IDS.stationCircles]),
    })

    const listener = vi.fn()
    const unsubscribe = ref.current?.subscribeViewport(listener)
    act(() => {
      mocks.handlers.moveend({})
    })
    expect(listener).toHaveBeenCalledTimes(1)
    act(() => {
      mocks.handlers.idle({})
    })
    expect(listener).toHaveBeenCalledTimes(2)
    act(() => {
      mocks.handlers.sourcedata({})
    })
    expect(listener).toHaveBeenCalledTimes(3)

    unsubscribe?.()
    act(() => {
      mocks.handlers.idle({})
    })
    expect(listener).toHaveBeenCalledTimes(3)
  })

  it('guards visible feature queries until the style is ready', async () => {
    const ref = createRef<MapHandle>()
    render(<MapView {...makeProps()} ref={ref} />)

    await waitFor(() => {
      expect(mocks.handlers['style.load']).toBeTypeOf('function')
    })
    mocks.map.queryRenderedFeatures.mockClear()

    expect(ref.current?.queryVisibleFeatures()).toEqual([])
    expect(mocks.map.queryRenderedFeatures).not.toHaveBeenCalled()

    mocks.emitStyleLoad()
    await waitFor(() => {
      expect(mocks.map.addSource).toHaveBeenCalled()
    })
    expect(ref.current?.queryVisibleFeatures()).toEqual([])
    expect(mocks.map.queryRenderedFeatures).toHaveBeenCalled()
  })

  it('uses a validated interior point for a concave polygon feature', async () => {
    const ref = createRef<MapHandle>()
    render(<MapView {...makeProps()} ref={ref} />)
    await waitForMap()

    // L-shaped concave polygon: both the naive vertex average (10/7, 10/7)
    // and the area centroid lie outside the missing top-right quadrant.
    const ring = [
      [0, 0],
      [4, 0],
      [4, 1],
      [1, 1],
      [1, 4],
      [0, 4],
      [0, 0],
    ]
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { id: 'wreck-1', name: 'Wrak' },
        layer: { id: LAYER_IDS.maritimeFeatureWreckCircles },
        geometry: { type: 'Polygon', coordinates: [ring] },
      },
    ])

    const features = ref.current?.queryVisibleFeatures() ?? []
    expect(features).toHaveLength(1)
    const [lng, lat] = features[0]!.lngLat

    // Point-in-polygon check for the L shape.
    const inside = lng >= 0 && lng <= 4 && lat >= 0 && lat <= 4 &&
      (lng <= 1 || lat <= 1)
    expect(inside).toBe(true)
    expect([lng, lat]).not.toEqual([10 / 7, 10 / 7])
  })

  it('dedupes visible features rendered by paired layers', async () => {
    const ref = createRef<MapHandle>()
    render(<MapView {...makeProps()} ref={ref} />)
    await waitForMap()

    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { id: 'st-1', station_name: 'Stacja A', callsign: 'SP1' },
        layer: { id: LAYER_IDS.stationCircles },
        geometry: { type: 'Point', coordinates: [21.0, 52.0] },
      },
      {
        properties: { id: 'st-1', station_name: 'Stacja A', callsign: 'SP1' },
        layer: { id: LAYER_IDS.stationLabels },
        geometry: { type: 'Point', coordinates: [21.0, 52.0] },
      },
      {
        properties: { ident: 'EPWA', name: 'Okęcie' },
        layer: { id: LAYER_IDS.airportCircles },
        geometry: { type: 'Point', coordinates: [20.96, 52.16] },
      },
      {
        properties: { ident: 'EPWA', name: 'Okęcie' },
        layer: { id: LAYER_IDS.airportLabels },
        geometry: { type: 'Point', coordinates: [20.96, 52.16] },
      },
    ])

    const features = ref.current?.queryVisibleFeatures() ?? []

    expect(features).toHaveLength(2)
    expect(features.map((feature) => feature.layerId)).toEqual([
      LAYER_IDS.stationCircles,
      LAYER_IDS.airportCircles,
    ])
  })

  it('uses a theme token for the wrapper background and never a dark-only slate class', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const view = screen.getByTestId('map-view')
    const darkOnlyClass = ['bg', 'slate', '950'].join('-')
    expect(view.className).not.toContain(darkOnlyClass)
    expect(view.className).toMatch(/bg-(background|muted)/)
    expect(view.style.backgroundColor).not.toBe('')
  })

  it('escapes malicious popup properties and renders translated labels', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: {
          site_category: 'BTS & <b>',
          network_type: 'NR',
          site_ref: '<script>alert(1)</script>',
          status: 'ACTIVE',
          location_name: '"Quoted" \'single\'',
        },
        layer: { id: LAYER_IDS.networkSiteCircles },
      },
    ])
    render(<MapView {...makeProps()} />)
    await waitForMap()

    act(() => {
      mocks.handlers.click({
        point: { x: 10, y: 12 },
        lngLat: { lat: 52.2, lng: 21.0 },
      })
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('class="rf-popup"')
    expect(html).toContain('<dt>Status</dt><dd>Aktywna</dd>')
    expect(html).toContain('5G NR')
    expect(html).toContain('BTS &amp; &lt;b&gt;')
    expect(html).toContain('&lt;script&gt;alert(1)&lt;/script&gt;')
    expect(html).toContain('&quot;Quoted&quot; &#39;single&#39;')
    expect(html).not.toContain('<script>')
    expect(html).not.toContain('<b>')
  })
})


describe('Maidenhead grid overlay', () => {
  it('keeps the toggle default off', () => {
    expect(createDefaultMapFilters().showMaidenheadGrid).toBe(false)
  })

  it('hides experimental layers and toggles when experimental_map_layers is false', async () => {
    function DisabledExperimentalWrapper({ children }: { children: ReactNode }) {
      return (
        <ConfigTestProvider>
          <ThemeProvider>
            <MapUiProvider initialState={mapUiInitial}>
              <MapUiProbe />
              {children}
            </MapUiProvider>
          </ThemeProvider>
        </ConfigTestProvider>
      )
    }

    rtlRender(
      <MapView
        {...makeProps({
          filters: {
            ...EMPTY_FILTERS,
            showBtsClusters: true,
            showBtsHeatmap: true,
            showMaidenheadGrid: true,
          },
        })}
      />,
      { wrapper: DisabledExperimentalWrapper },
    )
    await waitForMap()

    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.btsClusterCircles,
        'visibility',
        'none',
      )
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.btsHeatmap,
        'visibility',
        'none',
      )
    })
    expect(mocks.map.setLayoutProperty).not.toHaveBeenCalledWith(
      LAYER_IDS.btsClusterCircles,
      'visibility',
      'visible',
    )
    expect(mocks.map.addSource).not.toHaveBeenCalledWith(
      OVERLAY_SOURCE_IDS.maidenheadGrid,
      expect.anything(),
    )
    await openLayerManager()
    expect(
      screen.queryByRole('checkbox', {
        name: 'Siatka Maidenhead',
      }),
    ).toBeNull()
    expect(
      screen.queryByRole('checkbox', {
        name: BTS_CLUSTERS_LAYER_LABEL,
      }),
    ).toBeNull()
  })

  it('adds the GeoJSON source and layers only when enabled, updates on moveend, and removes them cleanly', async () => {
    const props = makeProps({
      filters: { ...EMPTY_FILTERS, showMaidenheadGrid: false },
    })
    const { rerender } = render(<MapView {...props} />)
    await waitForMap()

    expect(mocks.map.addSource).not.toHaveBeenCalledWith(
      OVERLAY_SOURCE_IDS.maidenheadGrid,
      expect.anything(),
    )
    expect(mocks.map.addLayer).not.toHaveBeenCalledWith(
      expect.objectContaining({ id: LAYER_IDS.maidenheadGridLines }),
    )
    expect(mocks.map.addLayer).not.toHaveBeenCalledWith(
      expect.objectContaining({ id: LAYER_IDS.maidenheadGridLabels }),
    )

    rerender(
      <MapView
        {...props}
        filters={{ ...EMPTY_FILTERS, showMaidenheadGrid: true }}
      />,
    )

    await waitFor(() => {
      expect(mocks.map.addSource).toHaveBeenCalledWith(
        OVERLAY_SOURCE_IDS.maidenheadGrid,
        expect.objectContaining({ type: 'geojson' }),
      )
      expect(mocks.map.addLayer).toHaveBeenCalledWith(
        expect.objectContaining({
          id: LAYER_IDS.maidenheadGridLines,
          type: 'line',
          source: OVERLAY_SOURCE_IDS.maidenheadGrid,
        }),
      )
      expect(mocks.map.addLayer).toHaveBeenCalledWith(
        expect.objectContaining({
          id: LAYER_IDS.maidenheadGridLabels,
          type: 'symbol',
          source: OVERLAY_SOURCE_IDS.maidenheadGrid,
        }),
      )
    })

    const source = mocks.sources[OVERLAY_SOURCE_IDS.maidenheadGrid]!
    await waitFor(() => {
      expect(source.setData).toHaveBeenCalled()
    })
    const initialData = source.setData.mock.calls.at(-1)?.[0] as {
      features: Array<{
        geometry: { type: string }
        properties?: { label?: string; id?: string }
      }>
    }
    expect(initialData.features.length).toBeGreaterThan(0)
    expect(
      initialData.features.some(
        (feature) =>
          feature.geometry.type === 'LineString' &&
          feature.properties?.id,
      ),
    ).toBe(true)
    expect(
      initialData.features.some(
        (feature) =>
          feature.geometry.type === 'Point' &&
          typeof feature.properties?.label === 'string' &&
          feature.properties.label.length === 4,
      ),
    ).toBe(true)

    mocks.map.getZoom.mockReturnValue(9)
    mocks.map.getBounds.mockReturnValue({
      toArray: () => [
        [21.0, 52.2],
        [21.2, 52.4],
      ],
    })
    source.setData.mockClear()
    vi.useFakeTimers()
    try {
      mocks.handlers.moveend({})
      await vi.advanceTimersByTimeAsync(300)
      expect(source.setData).toHaveBeenCalled()
      const zoomedData = source.setData.mock.calls.at(-1)?.[0] as {
        features: Array<{
          geometry: { type: string }
          properties?: { label?: string }
        }>
      }
      expect(
        zoomedData.features.some(
          (feature) =>
            feature.geometry.type === 'Point' &&
            typeof feature.properties?.label === 'string' &&
            feature.properties.label.length === 6,
        ),
      ).toBe(true)
    } finally {
      vi.useRealTimers()
      mocks.map.getZoom.mockReturnValue(7)
      mocks.map.getBounds.mockReturnValue({
        toArray: () => [
          [14, 49],
          [24.2, 54.9],
        ],
      })
    }

    rerender(
      <MapView
        {...props}
        filters={{ ...EMPTY_FILTERS, showMaidenheadGrid: false }}
      />,
    )
    await waitFor(() => {
      expect(mocks.map.removeLayer).toHaveBeenCalledWith(
        LAYER_IDS.maidenheadGridLabels,
      )
      expect(mocks.map.removeLayer).toHaveBeenCalledWith(
        LAYER_IDS.maidenheadGridLines,
      )
      expect(mocks.map.removeSource).toHaveBeenCalledWith(
        OVERLAY_SOURCE_IDS.maidenheadGrid,
      )
    })
  })

  it('uses readable palette tokens and remains visible in historical mode', async () => {
    render(
      <MapView
        {...makeProps({
          asOf: '2026-09-30',
          filters: { ...EMPTY_FILTERS, showMaidenheadGrid: true },
        })}
      />,
    )
    await waitForMap()

    const palette = getMapPalette('light')
    const layers = addedLayers()
    const line = layers.find(
      (layer) => layer.id === LAYER_IDS.maidenheadGridLines,
    )
    const label = layers.find(
      (layer) => layer.id === LAYER_IDS.maidenheadGridLabels,
    )
    expect(line?.paint?.['line-color']).toBe(palette.maidenheadGrid.line)
    expect(label?.paint?.['text-color']).toBe(palette.maidenheadGrid.label)
    expect(label?.paint?.['text-halo-color']).toBe(
      palette.maidenheadGrid.halo,
    )
    expect(JSON.stringify(label?.layout?.['text-field'])).toContain('label')
    expect(line?.filter).toBeDefined()
    expect(label?.filter).toBeDefined()
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      OVERLAY_SOURCE_IDS.maidenheadGrid,
      expect.objectContaining({ type: 'geojson' }),
    )
    for (const layerId of [
      LAYER_IDS.maidenheadGridLines,
      LAYER_IDS.maidenheadGridLabels,
    ]) {
      expect(mocks.map.setLayoutProperty).not.toHaveBeenCalledWith(
        layerId,
        'visibility',
        'none',
      )
    }
  })

  it('does not treat the grid as clickable map features', async () => {
    render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showMaidenheadGrid: true },
        })}
      />,
    )
    await waitForMap()

    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        properties: { label: 'KO02' },
        geometry: { type: 'Point', coordinates: [21, 52] },
        layer: { id: LAYER_IDS.maidenheadGridLabels },
      },
    ])
    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(mocks.popup.setHTML).not.toHaveBeenCalled()
  })
})

describe('Europe network layers', () => {
  it('adds the four current-only network sources with zoom gates and no as_of', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const expectedSources = [
      {
        id: SOURCE_IDS.networkCities,
        layer: 'network_cities',
        minzoom: NETWORK_CITIES_MIN_ZOOM,
      },
      {
        id: SOURCE_IDS.networkCityBoundaries,
        layer: 'network_city_boundaries',
        minzoom: NETWORK_CITY_BOUNDARIES_MIN_ZOOM,
      },
      {
        id: SOURCE_IDS.networkFacilities,
        layer: 'network_facilities',
        minzoom: NETWORK_FACILITIES_MIN_ZOOM,
      },
      {
        id: SOURCE_IDS.networkIxps,
        layer: 'network_ixps',
        minzoom: NETWORK_IXPS_MIN_ZOOM,
      },
    ] as const

    for (const source of expectedSources) {
      const url = buildCurrentTileUrl(source.layer)
      expect(url).toBe(`/api/v1/map/tiles/${source.layer}/{z}/{x}/{y}.mvt`)
      expect(url).not.toContain('as_of')
      expect(mocks.map.addSource).toHaveBeenCalledWith(
        source.id,
        expect.objectContaining({
          type: 'vector',
          tiles: [url],
          tileSize: 512,
          maxzoom: 14,
          minzoom: source.minzoom,
        }),
      )
    }
    expect(SOURCE_IDS.networkCities).toBe('network-cities')
    expect(SOURCE_IDS.networkCityBoundaries).toBe('network-city-boundaries')
    expect(SOURCE_IDS.networkFacilities).toBe('network-facilities')
    expect(SOURCE_IDS.networkIxps).toBe('network-ixps')
  })

  it('creates the network style layers with palette colours, zoom gates and labels', async () => {
    const palette = getMapPalette('light')
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const layers = addedLayers()
    const byId = (id: string) => layers.find((layer) => layer.id === id)

    const cities = byId(LAYER_IDS.networkCityCircles)
    expect(cities).toMatchObject({
      id: 'network-cities-circles',
      type: 'circle',
      source: SOURCE_IDS.networkCities,
      'source-layer': 'network_cities',
      minzoom: NETWORK_CITIES_MIN_ZOOM,
    })
    expect(cities?.paint?.['circle-color']).toBe(palette.networkCity)
    expect(cities?.paint?.['circle-stroke-width']).toBeGreaterThan(0)
    expect(cities?.paint?.['circle-stroke-color']).toBe(palette.markerStroke)
    const cityRadiusExpression = JSON.stringify(cities?.paint?.['circle-radius'])
    expect(cityRadiusExpression).toContain('interpolate')
    expect(cityRadiusExpression).toContain('population')
    expect(cityRadiusExpression).toContain('facility_count')
    expect(
      createExpression(cities?.paint?.['circle-radius'], 'circle-radius')
        .result,
    ).toBe('success')

    const labels = byId(LAYER_IDS.networkCityLabels)
    expect(labels).toMatchObject({
      type: 'symbol',
      source: SOURCE_IDS.networkCities,
      'source-layer': 'network_cities',
      minzoom: NETWORK_CITY_LABELS_MIN_ZOOM,
    })
    expect(labels?.layout?.['text-field']).toEqual(['get', 'name'])
    expect(labels?.layout?.['text-font']).toEqual([MAP_TEXT_FONT])
    expect(labels?.paint?.['text-color']).toBe(palette.labelText)

    const boundaryFill = byId(LAYER_IDS.networkCityBoundaryFill)
    expect(boundaryFill).toMatchObject({
      id: 'network-city-boundaries-fill',
      type: 'fill',
      source: SOURCE_IDS.networkCityBoundaries,
      'source-layer': 'network_city_boundaries',
      minzoom: NETWORK_CITY_BOUNDARIES_MIN_ZOOM,
    })
    expect(boundaryFill?.paint?.['fill-color']).toBe(palette.networkBoundary)
    expect(JSON.stringify(boundaryFill?.paint?.['fill-opacity'])).toContain(
      'boundary_type',
    )
    const boundaryLines = byId(LAYER_IDS.networkCityBoundaryLines)
    expect(boundaryLines).toMatchObject({
      id: 'network-city-boundaries-lines',
      type: 'line',
      source: SOURCE_IDS.networkCityBoundaries,
      'source-layer': 'network_city_boundaries',
      minzoom: NETWORK_CITY_BOUNDARIES_MIN_ZOOM,
    })
    expect(boundaryLines?.paint?.['line-color']).toBe(palette.networkBoundary)
    expect(JSON.stringify(boundaryLines?.paint?.['line-opacity'])).toContain(
      'boundary_type',
    )

    const facilities = byId(LAYER_IDS.networkFacilityCircles)
    expect(facilities).toMatchObject({
      id: 'network-facilities-circles',
      type: 'circle',
      source: SOURCE_IDS.networkFacilities,
      'source-layer': 'network_facilities',
      minzoom: NETWORK_FACILITIES_MIN_ZOOM,
    })
    expect(facilities?.paint?.['circle-color']).toBe(palette.networkFacility)
    expect(facilities?.paint?.['circle-stroke-width']).toBeGreaterThan(0)
    expect(
      createExpression(facilities?.paint?.['circle-radius'], 'circle-radius')
        .result,
    ).toBe('success')

    const ixps = byId(LAYER_IDS.networkIxpCircles)
    expect(ixps).toMatchObject({
      id: 'network-ixps-circles',
      type: 'circle',
      source: SOURCE_IDS.networkIxps,
      'source-layer': 'network_ixps',
      minzoom: NETWORK_IXPS_MIN_ZOOM,
    })
    expect(ixps?.paint?.['circle-color']).toBe(palette.networkIxp)
    expect(ixps?.paint?.['circle-color']).not.toBe(
      facilities?.paint?.['circle-color'],
    )
    expect(ixps?.paint?.['circle-stroke-width']).toBeGreaterThan(0)
    expect(ixps?.paint?.['circle-stroke-color']).toBe(palette.markerStroke)
  })

  it('places the network layers after atlas probes and before cell sites', () => {
    const atlas = LAYER_ORDER.indexOf(LAYER_IDS.atlasProbeCircles)
    const boundary = LAYER_ORDER.indexOf(LAYER_IDS.networkCityBoundaryFill)
    const cities = LAYER_ORDER.indexOf(LAYER_IDS.networkCityCircles)
    const facilities = LAYER_ORDER.indexOf(LAYER_IDS.networkFacilityCircles)
    const ixps = LAYER_ORDER.indexOf(LAYER_IDS.networkIxpCircles)
    const cells = LAYER_ORDER.indexOf(LAYER_IDS.cellSiteCircles)

    expect(atlas).toBeGreaterThanOrEqual(0)
    expect(boundary).toBeGreaterThan(atlas)
    expect(cities).toBeGreaterThan(atlas)
    expect(facilities).toBeGreaterThan(atlas)
    expect(ixps).toBeGreaterThan(atlas)
    expect(cells).toBeGreaterThan(ixps)
    expect(LAYER_ORDER.indexOf(LAYER_IDS.networkCityBoundaryLines)).toBeGreaterThan(
      boundary,
    )
    expect(LAYER_ORDER.indexOf(LAYER_IDS.networkCityLabels)).toBeGreaterThan(
      cities,
    )
  })

  it('enables the four network layers from layer toggles and a URL filter', async () => {
    const { rerender } = render(
      <MapView
        {...makeProps({
          filters: { ...EMPTY_FILTERS, showNetworkCities: false },
        })}
      />,
    )
    await waitForMap()
    await openLayerManager()

    const toggle = screen.getByRole('checkbox', {
      name: NETWORK_LAYER_LABELS.cities,
    })
    expect(toggle).not.toBeChecked()
    expect(toggle.getAttribute('title')).toContain(
      'dane źródłowe mogą być niepełne',
    )
    expect(toggle.getAttribute('title')).toContain(NETWORK_ATTRIBUTION)

    expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.networkCityCircles,
      'visibility',
      'none',
    )
    expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.networkCityLabels,
      'visibility',
      'none',
    )

    const parsed = parseMapSearch(
      '?layers=network-cities,network-facilities',
    )
    expect(parsed.invalidKeys).toEqual([])
    const linkedFilters = filtersFromLayers(
      createDefaultMapFilters(),
      parsed.value.layers ?? [],
    )
    expect(linkedFilters.showNetworkCities).toBe(true)
    expect(linkedFilters.showNetworkFacilities).toBe(true)
    expect(linkedFilters.showNetworkCityBoundaries).toBe(false)
    expect(linkedFilters.showNetworkIxps).toBe(false)

    rerender(<MapView {...makeProps({ filters: linkedFilters })} />)
    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.networkCityCircles,
        'visibility',
        'visible',
      )
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.networkFacilityCircles,
        'visibility',
        'visible',
      )
    })
    expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.networkCityBoundaryFill,
      'visibility',
      'none',
    )
    expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.networkIxpCircles,
      'visibility',
      'none',
    )
  })

  it('hides every network layer in historical mode even when toggles are on', async () => {
    render(<MapView {...makeProps({ asOf: '2026-09-30' })} />)
    await waitForMap()

    for (const layerId of [
      LAYER_IDS.networkCityCircles,
      LAYER_IDS.networkCityLabels,
      LAYER_IDS.networkCityBoundaryFill,
      LAYER_IDS.networkCityBoundaryLines,
      LAYER_IDS.networkFacilityCircles,
      LAYER_IDS.networkIxpCircles,
    ]) {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        layerId,
        'visibility',
        'none',
      )
    }
  })

  it('opens network city, boundary, facility and IXP popups without raw data or internal links', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValueOnce([
      {
        properties: {
          city_id: 7,
          name: 'Testowo',
          country_code: 'PL',
          population: 1200000,
          facility_count: 12,
          ixp_count: 3,
          declared_ixp_speed_mbps: 140000,
          raw: 'SECRET_RAW',
        },
        layer: { id: LAYER_IDS.networkCityCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(mocks.map.queryRenderedFeatures).toHaveBeenLastCalledWith(
      { x: 10, y: 12 },
      {
        layers: expect.arrayContaining([
          LAYER_IDS.networkCityCircles,
          LAYER_IDS.networkCityBoundaryFill,
          LAYER_IDS.networkCityBoundaryLines,
          LAYER_IDS.networkFacilityCircles,
          LAYER_IDS.networkIxpCircles,
        ]),
      },
    )
    const cityHtml = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(cityHtml).toContain('Miasto — sieć')
    expect(cityHtml).toContain('<dt>Kraj</dt><dd>PL</dd>')
    expect(cityHtml).toContain('140 Gb/s')
    expect(cityHtml).toContain(DECLARED_IXP_CAPACITY_NOTE)
    expect(cityHtml).toContain(NETWORK_ATTRIBUTION)
    expect(cityHtml).not.toContain('SECRET_RAW')
    expect(cityHtml).not.toContain('rf-popup__raw')
    expect(cityHtml).not.toContain('href="/network')

    mocks.popup.setHTML.mockClear()
    mocks.map.queryRenderedFeatures.mockReturnValueOnce([
      {
        properties: {
          ixp_id: 3,
          name: 'TEST-IX-A',
          city_name: 'Testowo',
          country_code: 'PL',
          status: 'ACTIVE',
          location_precision: 'CITY',
          net_count: 20,
          fac_count: 1,
          declared_speed_mbps: 140000,
          operational_speed_mbps: 100000,
          declared_port_count: 2,
          operational_port_count: 1,
          raw: 'SECRET_RAW',
        },
        layer: { id: LAYER_IDS.networkIxpCircles },
      },
    ])
    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })
    const ixpHtml = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(ixpHtml).toContain('TEST-IX-A')
    expect(ixpHtml).toContain('Lokalizacja</dt><dd>Miasto')
    expect(ixpHtml).toContain(NETWORK_CITY_LOCATION_WARNING)
    expect(ixpHtml).toContain('140 Gb/s')
    expect(ixpHtml).toContain('100 Gb/s')
    expect(ixpHtml).toContain(DECLARED_IXP_CAPACITY_NOTE)
    expect(ixpHtml).not.toContain('SECRET_RAW')
    expect(ixpHtml).not.toContain('href="/network')
  })

  it('treats an empty network MVT tile as no feature and opens no popup', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([])
    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(mocks.popup.setHTML).not.toHaveBeenCalled()
  })

  it('exposes the network layer detection helper for popup routing', () => {
    expect(isNetworkLayer(LAYER_IDS.networkCityCircles)).toBe(true)
    expect(isNetworkLayer(LAYER_IDS.networkIxpCircles)).toBe(true)
    expect(isNetworkLayer(LAYER_IDS.stationCircles)).toBe(false)
  })
})

describe('Europe fiber, submarine cable and landing layers', () => {
  it('keeps the three route and landing layer toggles off by default', () => {
    const filters = createDefaultMapFilters()

    expect(filters.showFiberRoutes).toBe(false)
    expect(filters.showSubmarineCables).toBe(false)
    expect(filters.showSubmarineLandings).toBe(false)
  })

  it('adds current-only route and landing sources with zoom gates and no as_of', async () => {
    for (const layer of ['network_routes', 'network_landing_points'] as const) {
      const url = buildCurrentTileUrl(layer)
      expect(url).toBe(`/api/v1/map/tiles/${layer}/{z}/{x}/{y}.mvt`)
      expect(url).not.toContain('as_of')
    }

    render(<MapView {...makeProps({ asOf: '2026-09-30' })} />)
    await waitForMap()

    expect(SOURCE_IDS.networkRoutes).toBe('network-routes')
    expect(SOURCE_IDS.networkLandingPoints).toBe('network-landing-points')
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.networkRoutes,
      expect.objectContaining({
        type: 'vector',
        tiles: ['/api/v1/map/tiles/network_routes/{z}/{x}/{y}.mvt'],
        tileSize: 512,
        maxzoom: 14,
        minzoom: NETWORK_ROUTES_MIN_ZOOM,
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.networkLandingPoints,
      expect.objectContaining({
        type: 'vector',
        tiles: [
          '/api/v1/map/tiles/network_landing_points/{z}/{x}/{y}.mvt',
        ],
        tileSize: 512,
        maxzoom: 14,
        minzoom: NETWORK_LANDING_POINTS_MIN_ZOOM,
      }),
    )
    expect(NETWORK_ROUTES_MIN_ZOOM).toBe(2)
    expect(NETWORK_LANDING_POINTS_MIN_ZOOM).toBe(4)
  })

  it('creates the route and landing style layers with filters, dashes and palette colours', async () => {
    const palette = getMapPalette('light')
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const layers = addedLayers()
    const byId = (id: string) => layers.find((layer) => layer.id === id)

    const fiber = byId(LAYER_IDS.fiberRouteLines)
    expect(fiber).toMatchObject({
      id: 'fiber-routes-lines',
      type: 'line',
      source: SOURCE_IDS.networkRoutes,
      'source-layer': 'network_routes',
      minzoom: NETWORK_ROUTES_MIN_ZOOM,
    })
    expect(fiber?.filter).toEqual([
      'all',
      ['==', ['get', 'route_type'], 'TERRESTRIAL_FIBER'],
      ['==', ['get', 'is_approximate'], false],
    ])
    expect(fiber?.paint?.['line-color']).toBe(palette.fiberRoute)
    expect(fiber?.paint?.['line-width']).toEqual([
      'interpolate',
      ['linear'],
      ['zoom'],
      2,
      0.75,
      8,
      2,
    ])
    expect(fiber?.paint?.['line-opacity']).toBe(0.85)
    expect(fiber?.paint?.['line-dasharray']).toBeUndefined()

    const fiberApprox = byId(LAYER_IDS.fiberRouteApproxLines)
    expect(fiberApprox).toMatchObject({
      id: 'fiber-routes-approx-lines',
      type: 'line',
      source: SOURCE_IDS.networkRoutes,
      'source-layer': 'network_routes',
      minzoom: NETWORK_ROUTES_MIN_ZOOM,
    })
    expect(fiberApprox?.filter).toEqual([
      'all',
      ['==', ['get', 'route_type'], 'TERRESTRIAL_FIBER'],
      ['==', ['get', 'is_approximate'], true],
    ])
    expect(fiberApprox?.paint?.['line-color']).toBe(palette.fiberRoute)
    expect(fiberApprox?.paint?.['line-width']).toBe(1.5)
    expect(fiberApprox?.paint?.['line-opacity']).toBe(0.7)
    expect(fiberApprox?.paint?.['line-dasharray']).toEqual([2, 2])

    const cable = byId(LAYER_IDS.submarineCableLines)
    expect(cable).toMatchObject({
      id: 'submarine-cables-lines',
      type: 'line',
      source: SOURCE_IDS.networkRoutes,
      'source-layer': 'network_routes',
      minzoom: NETWORK_ROUTES_MIN_ZOOM,
    })
    expect(cable?.filter).toEqual([
      'all',
      ['==', ['get', 'route_type'], 'SUBMARINE_CABLE'],
      ['==', ['get', 'is_approximate'], false],
    ])
    expect(cable?.paint?.['line-color']).toBe(palette.submarineCable)
    expect(cable?.paint?.['line-color']).not.toBe(palette.fiberRoute)
    expect(cable?.paint?.['line-width']).toEqual([
      'interpolate',
      ['linear'],
      ['zoom'],
      2,
      0.9,
      8,
      2.5,
    ])
    expect(cable?.paint?.['line-opacity']).toBe(0.9)
    expect(cable?.paint?.['line-dasharray']).toBeUndefined()

    const cableApprox = byId(LAYER_IDS.submarineCableApproxLines)
    expect(cableApprox).toMatchObject({
      id: 'submarine-cables-approx-lines',
      type: 'line',
      source: SOURCE_IDS.networkRoutes,
      'source-layer': 'network_routes',
      minzoom: NETWORK_ROUTES_MIN_ZOOM,
    })
    expect(cableApprox?.filter).toEqual([
      'all',
      ['==', ['get', 'route_type'], 'SUBMARINE_CABLE'],
      ['==', ['get', 'is_approximate'], true],
    ])
    expect(cableApprox?.paint?.['line-color']).toBe(palette.submarineCable)
    expect(cableApprox?.paint?.['line-width']).toBe(1.8)
    expect(cableApprox?.paint?.['line-opacity']).toBe(0.75)
    expect(cableApprox?.paint?.['line-dasharray']).toEqual([3, 2])

    const landing = byId(LAYER_IDS.submarineLandingCircles)
    expect(landing).toMatchObject({
      id: 'submarine-landings-circles',
      type: 'circle',
      source: SOURCE_IDS.networkLandingPoints,
      'source-layer': 'network_landing_points',
      minzoom: NETWORK_LANDING_POINTS_MIN_ZOOM,
    })
    expect(landing?.paint?.['circle-radius']).toEqual([
      'interpolate',
      ['linear'],
      ['zoom'],
      4,
      4,
      8,
      5,
    ])
    expect(JSON.stringify(landing?.paint?.['circle-color'])).toContain(
      palette.landingPoint,
    )
    expect(JSON.stringify(landing?.paint?.['circle-color'])).toContain(
      palette.externalLanding,
    )
    expect(JSON.stringify(landing?.paint?.['circle-color'])).toContain(
      'EXTERNAL',
    )
    expect(
      createExpression(landing?.paint?.['circle-color'], 'circle-color')
        .result,
    ).toBe('success')
    expect(JSON.stringify(landing?.paint?.['circle-stroke-width'])).toContain(
      'location_precision',
    )
    expect(JSON.stringify(landing?.paint?.['circle-stroke-width'])).toContain(
      'EXACT_PUBLIC',
    )
    expect(landing?.paint?.['circle-stroke-color']).toBe(palette.markerStroke)
    expect(
      createExpression(
        landing?.paint?.['circle-stroke-width'],
        'circle-stroke-width',
      ).result,
    ).toBe('success')
    expect(
      createExpression(landing?.paint?.['circle-radius'], 'circle-radius')
        .result,
    ).toBe('success')
  })

  it('orders route lines below landing circles and network point layers', () => {
    const boundaryLines = LAYER_ORDER.indexOf(
      LAYER_IDS.networkCityBoundaryLines,
    )
    const fiber = LAYER_ORDER.indexOf(LAYER_IDS.fiberRouteLines)
    const fiberApprox = LAYER_ORDER.indexOf(LAYER_IDS.fiberRouteApproxLines)
    const cable = LAYER_ORDER.indexOf(LAYER_IDS.submarineCableLines)
    const cableApprox = LAYER_ORDER.indexOf(LAYER_IDS.submarineCableApproxLines)
    const landing = LAYER_ORDER.indexOf(LAYER_IDS.submarineLandingCircles)
    const facilities = LAYER_ORDER.indexOf(LAYER_IDS.networkFacilityCircles)

    expect(fiber).toBeGreaterThan(boundaryLines)
    expect(fiberApprox).toBeGreaterThan(boundaryLines)
    expect(cable).toBeGreaterThan(boundaryLines)
    expect(cableApprox).toBeGreaterThan(boundaryLines)
    expect(landing).toBeGreaterThan(fiber)
    expect(landing).toBeGreaterThan(cable)
    expect(landing).toBeGreaterThan(cableApprox)
    expect(facilities).toBeGreaterThan(landing)
  })

  it('enables the three route layers from layer toggles and a URL filter', async () => {
    const parsed = parseMapSearch(
      '?layers=fiber-routes,submarine-cables,submarine-landings',
    )
    expect(parsed.invalidKeys).toEqual([])
    expect(parsed.value.layers).toEqual([
      'fiber-routes',
      'submarine-cables',
      'submarine-landings',
    ])
    const linkedFilters = filtersFromLayers(
      createDefaultMapFilters(),
      parsed.value.layers ?? [],
    )
    expect(linkedFilters.showFiberRoutes).toBe(true)
    expect(linkedFilters.showSubmarineCables).toBe(true)
    expect(linkedFilters.showSubmarineLandings).toBe(true)
    expect(linkedFilters.showStations).toBe(false)

    const { rerender } = render(
      <MapView
        {...makeProps({
          filters: {
            ...EMPTY_FILTERS,
            showFiberRoutes: false,
            showSubmarineCables: false,
            showSubmarineLandings: false,
          },
        })}
      />,
    )
    await waitForMap()
    await openLayerManager()

    for (const label of [
      ROUTE_LAYER_LABELS.fiberRoutes,
      ROUTE_LAYER_LABELS.submarineCables,
      ROUTE_LAYER_LABELS.submarineLandings,
    ]) {
      const toggle = screen.getByRole('checkbox', { name: label })
      expect(toggle).not.toBeChecked()
      const title = toggle.getAttribute('title') ?? ''
      expect(title).toContain('OpenStreetMap')
      expect(title).toContain('CC BY 4.0')
      expect(title).toContain('CC0')
      expect(title).toContain('OPEN_FIBRE_DATA')
    }

    for (const layerId of [
      LAYER_IDS.fiberRouteLines,
      LAYER_IDS.fiberRouteApproxLines,
      LAYER_IDS.submarineCableLines,
      LAYER_IDS.submarineCableApproxLines,
      LAYER_IDS.submarineLandingCircles,
    ]) {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        layerId,
        'visibility',
        'none',
      )
    }

    const fiberToggle = screen.getByRole('checkbox', {
      name: ROUTE_LAYER_LABELS.fiberRoutes,
    })
    fireEvent.click(fiberToggle)
    await waitFor(() => {
      expect(currentUi().filters.showFiberRoutes).toBe(true)
    })

    rerender(
      <MapView {...makeProps({ filters: currentUi().filters })} />,
    )
    await waitFor(() => {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.fiberRouteLines,
        'visibility',
        'visible',
      )
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        LAYER_IDS.fiberRouteApproxLines,
        'visibility',
        'visible',
      )
    })
    const routeLegend = await screen.findByTestId('network-routes-map-legend')
    expect(routeLegend).toHaveTextContent(ROUTE_APPROXIMATION_NOTE)
    expect(screen.getByTestId('fiber-routes-legend')).toBeInTheDocument()
    expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.submarineCableLines,
      'visibility',
      'none',
    )
    expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
      LAYER_IDS.submarineLandingCircles,
      'visibility',
      'none',
    )

    rerender(<MapView {...makeProps({ filters: linkedFilters })} />)
    await waitFor(() => {
      for (const layerId of [
        LAYER_IDS.fiberRouteLines,
        LAYER_IDS.fiberRouteApproxLines,
        LAYER_IDS.submarineCableLines,
        LAYER_IDS.submarineCableApproxLines,
        LAYER_IDS.submarineLandingCircles,
      ]) {
        expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
          layerId,
          'visibility',
          'visible',
        )
      }
    })
  })

  it('hides every route and landing layer in historical mode even when toggles are on', async () => {
    render(<MapView {...makeProps({ asOf: '2026-09-30' })} />)
    await waitForMap()

    for (const layerId of [
      LAYER_IDS.fiberRouteLines,
      LAYER_IDS.fiberRouteApproxLines,
      LAYER_IDS.submarineCableLines,
      LAYER_IDS.submarineCableApproxLines,
      LAYER_IDS.submarineLandingCircles,
    ]) {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        layerId,
        'visibility',
        'none',
      )
    }
  })

  it('opens route popups with details, capacity note and no raw or internal links', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValueOnce([
      {
        properties: {
          route_id: 11,
          segment_id: 22,
          name: 'Test Fiber A–B',
          route_type: 'TERRESTRIAL_FIBER',
          status: 'ACTIVE',
          cross_border: true,
          is_approximate: false,
          geometry_kind: 'SOURCE_GEOMETRY',
          confidence: 'HIGH',
          owners: 'Orange; Test Fiber',
          capacity_gbps: 400,
          fiber_pairs: 48,
          raw: 'SECRET_RAW',
          contact_email: 'secret@example.test',
        },
        lngLat: { lng: 21.01, lat: 52.23 },
        layer: { id: LAYER_IDS.fiberRouteLines },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(mocks.map.queryRenderedFeatures).toHaveBeenLastCalledWith(
      { x: 10, y: 12 },
      {
        layers: expect.arrayContaining([
          LAYER_IDS.fiberRouteLines,
          LAYER_IDS.fiberRouteApproxLines,
          LAYER_IDS.submarineCableLines,
          LAYER_IDS.submarineCableApproxLines,
          LAYER_IDS.submarineLandingCircles,
        ]),
      },
    )
    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain('<p class="rf-popup__title">Test Fiber A–B</p>')
    expect(html).toContain('<dt>Typ</dt><dd>Światłowód lądowy</dd>')
    expect(html).toContain('<dt>Status</dt><dd>Aktywny</dd>')
    expect(html).toContain('<dt>Właściciele</dt><dd>Orange; Test Fiber</dd>')
    expect(html).toContain(
      'Deklarowana przepustowość (dane źródłowe)',
    )
    expect(html).toContain('400 Gb/s')
    expect(html).toContain(ROUTE_CAPACITY_NOTE)
    expect(html).toContain('<dt>Włókna</dt><dd>48</dd>')
    expect(html).toContain('<dt>Przebieg</dt><dd>Geometria źródłowa</dd>')
    expect(html).toContain('<dt>Transgraniczna</dt><dd>Tak</dd>')
    expect(html).toContain('<dt>Dokładność</dt><dd>Wysoka</dd>')
    expect(html).not.toContain('SECRET_RAW')
    expect(html).not.toContain('secret@example.test')
    expect(html).not.toContain('rf-popup__raw')
    expect(html).not.toContain('href="/network')
    expect(html).not.toContain(APPROXIMATE_ROUTE_WARNING)
  })

  it('shows the route approximation warning for approximate segments', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValueOnce([
      {
        properties: {
          route_id: 11,
          segment_id: 23,
          name: 'Test Fiber A–B',
          route_type: 'TERRESTRIAL_FIBER',
          status: 'ACTIVE',
          cross_border: false,
          is_approximate: 1,
          geometry_kind: 'STRAIGHT_APPROX',
          confidence: 'LOW',
          owners: 'Test Fiber',
          capacity_gbps: null,
          fiber_pairs: null,
        },
        lngLat: { lng: 21.01, lat: 52.23 },
        layer: { id: LAYER_IDS.fiberRouteApproxLines },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    const html = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(html).toContain(APPROXIMATE_ROUTE_WARNING)
    expect(html).toContain('Przybliżenie proste (miasto–miasto)')
    expect(html).toContain('<dt>Transgraniczna</dt><dd>Nie</dd>')
    expect(html).toContain('Brak danych')
  })

  it('opens landing popups with precision note and without raw or internal links', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValueOnce([
      {
        properties: {
          landing_id: 5,
          name: 'Test Landing A',
          scope: 'EUROPE',
          country_code: 'PL',
          external_country_code: null,
          city_name: 'Gdańsk',
          location_precision: 'EXACT_PUBLIC',
          status: 'ACTIVE',
          raw: 'SECRET_RAW',
          contact_email: 'secret@example.test',
        },
        lngLat: { lng: 18.65, lat: 54.35 },
        layer: { id: LAYER_IDS.submarineLandingCircles },
      },
    ])

    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 54.3, lng: 18.6 },
    })
    const exactHtml = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(exactHtml).toContain('<dt>Miasto</dt><dd>Gdańsk</dd>')
    expect(exactHtml).toContain('<dt>Kraj</dt><dd>PL</dd>')
    expect(exactHtml).toContain(
      '<dt>Precyzja lokalizacji</dt><dd>Dokładna publiczna</dd>',
    )
    expect(exactHtml).toContain('<dt>Status</dt><dd>Aktywny</dd>')
    expect(exactHtml).not.toContain(LANDING_PRECISION_NOTE)
    expect(exactHtml).not.toContain('SECRET_RAW')
    expect(exactHtml).not.toContain('secret@example.test')
    expect(exactHtml).not.toContain('rf-popup__raw')
    expect(exactHtml).not.toContain('href="/network')

    mocks.popup.setHTML.mockClear()
    mocks.map.queryRenderedFeatures.mockReturnValueOnce([
      {
        properties: {
          landing_id: 6,
          name: 'Test External Landing',
          scope: 'EXTERNAL',
          country_code: null,
          external_country_code: 'US',
          city_name: null,
          location_precision: 'CITY',
          status: 'PLANNED',
        },
        lngLat: { lng: -74.0, lat: 40.7 },
        layer: { id: LAYER_IDS.submarineLandingCircles },
      },
    ])
    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 40.7, lng: -74.0 },
    })
    const cityHtml = String(mocks.popup.setHTML.mock.calls[0]?.[0])
    expect(cityHtml).toContain('<dt>Kraj</dt><dd>US</dd>')
    expect(cityHtml).toContain(
      '<dt>Precyzja lokalizacji</dt><dd>Miasto</dd>',
    )
    expect(cityHtml).toContain(LANDING_PRECISION_NOTE)
    expect(cityHtml).not.toContain('EXACT_PUBLIC')
  })

  it('treats an empty route or landing MVT tile as no feature and opens no popup', async () => {
    mocks.map.queryRenderedFeatures.mockReturnValue([])
    render(<MapView {...makeProps()} />)
    await waitForMap()

    mocks.handlers.click({
      point: { x: 10, y: 12 },
      lngLat: { lat: 52.2, lng: 21.0 },
    })

    expect(mocks.popup.setHTML).not.toHaveBeenCalled()
  })

  it('gates route and landing attribution entries by active filter and current mode', () => {
    const filters = {
      ...createDefaultMapFilters(),
      showFiberRoutes: true,
    }
    const active = activeMapAttributions(filters, null)
    const ids = active.map((entry) => entry.id)
    const asText = active.map((entry) => entry.text).join(' ')
    expect(ids).toContain('network-routes-osm')
    expect(ids).not.toContain('network-routes-emodnet')
    expect(ids).toContain('network-routes-wikidata')
    expect(ids).toContain('network-routes-open-fibre-data')
    expect(ids).not.toContain('network-routes-helcom')
    expect(asText).toContain(ROUTE_OSM_ATTRIBUTION)
    expect(asText).toContain('trasy światłowodowe')
    expect(asText).not.toContain('kable podmorskie')
    expect(asText).not.toContain('EMODnet')
    expect(asText).toContain(ROUTE_WIKIDATA_ATTRIBUTION)
    expect(asText).toContain('CC0')
    expect(asText).toContain(OPEN_FIBRE_DATA_ATTRIBUTION_NOTE)
    const serialized = JSON.stringify(active)
    for (const forbidden of [
      'TeleGeography',
      'Infrapedia',
      'Submarine Networks',
      'ITU',
      'IX-F',
    ]) {
      expect(serialized).not.toContain(forbidden)
    }

    const cableActive = activeMapAttributions(
      { ...createDefaultMapFilters(), showSubmarineCables: true },
      null,
    )
    const cableIds = cableActive.map((entry) => entry.id)
    expect(cableIds).toContain('network-routes-osm')
    expect(cableIds).toContain('network-routes-emodnet')
    expect(cableIds).toContain('network-routes-wikidata')
    expect(cableIds).toContain('network-routes-helcom')
    expect(cableIds).not.toContain('network-routes-open-fibre-data')
    expect(
      cableActive.find((entry) => entry.id === 'network-routes-osm')?.text,
    ).toContain('kable podmorskie')

    const landingIds = activeMapAttributions(
      { ...createDefaultMapFilters(), showSubmarineLandings: true },
      null,
    ).map((entry) => entry.id)
    expect(landingIds).toContain('network-routes-osm')
    expect(landingIds).toContain('network-routes-wikidata')
    expect(landingIds).not.toContain('network-routes-emodnet')
    expect(landingIds).not.toContain('network-routes-open-fibre-data')
    expect(landingIds).not.toContain('network-routes-helcom')

    expect(
      activeMapAttributions(
        { ...createDefaultMapFilters(), showFiberRoutes: false },
        null,
      ).some((entry) => entry.id === 'network-routes-osm'),
    ).toBe(false)
    expect(
      activeMapAttributions(filters, '2026-09-30').some(
        (entry) => entry.id === 'network-routes-osm',
      ),
    ).toBe(false)
  })
})


describe('Wave 7 enriched map layers', () => {
  function samplePath(): NetworkPath {
    return {
      hops: 2,
      total_length_km: null,
      bottleneck_capacity_gbps: null,
      has_approximate_segment: true,
      complete_capacity: false,
      source_keys: ['EMODNET_HA', 'GEONAMES', 'OSM'],
      segments: [
        {
          segment_id: 503,
          route_id: 32,
          route_name: 'TEST-EMODNET-1',
          route_type: 'SUBMARINE_CABLE',
          from_city_id: 1,
          from_landing_id: null,
          from_name: 'Testowo',
          to_city_id: null,
          to_landing_id: 42,
          to_name: 'Test Landing B',
          from_country_code: 'PL',
          to_country_code: 'DE',
          length_km: null,
          capacity_gbps: null,
          fiber_pairs: null,
          is_approximate: true,
          geometry_kind: 'STRAIGHT_APPROX',
          geometry: {
            type: 'LineString',
            coordinates: [
              [21.0122, 52.2297],
              [10.0, 54.0],
            ],
          },
        },
        {
          segment_id: 505,
          route_id: 33,
          route_name: 'Test Fiber A–B',
          route_type: 'TERRESTRIAL_FIBER',
          from_city_id: null,
          from_landing_id: 42,
          from_name: 'Test Landing B',
          to_city_id: 2,
          to_landing_id: null,
          to_name: 'Testburg',
          from_country_code: 'DE',
          to_country_code: 'DE',
          length_km: 456.7,
          capacity_gbps: 10,
          fiber_pairs: 96,
          is_approximate: false,
          geometry_kind: 'SOURCE_GEOMETRY',
          geometry: {
            type: 'LineString',
            coordinates: [
              [10.0, 54.0],
              [11.5, 53.2],
              [13.405, 52.52],
            ],
          },
        },
      ],
    }
  }

  it('builds static current tile URLs for the four new MVT layers without as_of or coverageMetric query', () => {
    expect(buildCurrentTileUrl('network_performance')).toBe(
      '/api/v1/map/tiles/network_performance/{z}/{x}/{y}.mvt',
    )
    expect(buildCurrentTileUrl('network_coverage')).toBe(
      '/api/v1/map/tiles/network_coverage/{z}/{x}/{y}.mvt',
    )
    expect(buildCurrentTileUrl('network_asn_presence')).toBe(
      '/api/v1/map/tiles/network_asn_presence/{z}/{x}/{y}.mvt',
    )
    expect(buildCurrentTileUrl('network_outage_events')).toBe(
      '/api/v1/map/tiles/network_outage_events/{z}/{x}/{y}.mvt',
    )
    for (const url of [
      buildCurrentTileUrl('network_performance'),
      buildCurrentTileUrl('network_coverage'),
      buildCurrentTileUrl('network_asn_presence'),
      buildCurrentTileUrl('network_outage_events'),
    ]) {
      expect(url).not.toContain('as_of')
      expect(url).not.toContain('coverageMetric')
    }
  })

  it('adds the four MVT sources with documented minzooms plus the path-highlight GeoJSON source', async () => {
    render(<MapView {...makeProps()} coverageMetric="ftth" />)
    await waitForMap()

    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.networkPerformance,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildCurrentTileUrl('network_performance')],
        minzoom: NETWORK_PERFORMANCE_MIN_ZOOM,
        tileSize: 512,
        maxzoom: 14,
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.networkCoverage,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildCurrentTileUrl('network_coverage')],
        minzoom: NETWORK_COVERAGE_MIN_ZOOM,
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.networkAsnPresence,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildCurrentTileUrl('network_asn_presence')],
        minzoom: NETWORK_ASN_PRESENCE_MIN_ZOOM,
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      SOURCE_IDS.networkOutageEvents,
      expect.objectContaining({
        type: 'vector',
        tiles: [buildCurrentTileUrl('network_outage_events')],
        minzoom: NETWORK_OUTAGE_EVENTS_MIN_ZOOM,
      }),
    )
    expect(mocks.map.addSource).toHaveBeenCalledWith(
      OVERLAY_SOURCE_IDS.pathHighlight,
      expect.objectContaining({
        type: 'geojson',
        data: { type: 'FeatureCollection', features: [] },
      }),
    )
  })

  it('styles declared and measured performance as separate scale layers with distinct palette tokens', async () => {
    render(<MapView {...makeProps()} />)
    await waitForMap()

    const layers = addedLayers()
    const declared = layers.find(
      (layer) => layer.id === LAYER_IDS.networkPerformanceDeclared,
    )
    const measured = layers.find(
      (layer) => layer.id === LAYER_IDS.networkPerformanceMeasured,
    )
    expect(declared).toMatchObject({
      source: SOURCE_IDS.networkPerformance,
      'source-layer': 'network_performance',
      minzoom: NETWORK_PERFORMANCE_MIN_ZOOM,
      type: 'circle',
    })
    expect(measured).toMatchObject({
      source: SOURCE_IDS.networkPerformance,
      'source-layer': 'network_performance',
      minzoom: NETWORK_PERFORMANCE_MIN_ZOOM,
      type: 'circle',
    })
    const palette = getMapPalette('light')
    expect(declared?.paint?.['circle-color']).toBe(
      palette.networkPerformanceDeclared,
    )
    expect(measured?.paint?.['circle-color']).toBe(
      palette.networkPerformanceMeasured,
    )
    expect(declared?.paint?.['circle-color']).not.toBe(
      measured?.paint?.['circle-color'],
    )
    expect(JSON.stringify(measured?.paint?.['circle-radius'])).toContain(
      'measured_median_download_mbps',
    )
    expect(JSON.stringify(declared?.paint?.['circle-radius'])).toContain(
      'declared_ixp_speed_mbps',
    )
    expect(JSON.stringify(declared?.filter)).toContain(
      'declared_ixp_speed_mbps',
    )
    expect(JSON.stringify(measured?.filter)).toContain(
      'measured_median_download_mbps',
    )

    const coverage = layers.find(
      (layer) => layer.id === LAYER_IDS.networkCoverageFill,
    )
    expect(coverage).toMatchObject({
      source: SOURCE_IDS.networkCoverage,
      'source-layer': 'network_coverage',
      minzoom: NETWORK_COVERAGE_MIN_ZOOM,
      type: 'fill',
    })
    expect(JSON.stringify(coverage?.paint?.['fill-color'])).toContain(
      'gigabit_pct',
    )
    expect(
      createExpression(coverage?.paint?.['fill-color'], 'fill-color', { type: 'color' } as never)
        .result,
    ).toBe('success')
    expect(
      JSON.stringify(
        layers.find((layer) => layer.id === LAYER_IDS.networkAsnPresenceCircles),
      ),
    ).toContain('network_asn_presence')
    const outage = layers.find(
      (layer) => layer.id === LAYER_IDS.networkOutageEventsCircles,
    )
    expect(outage).toMatchObject({
      source: SOURCE_IDS.networkOutageEvents,
      'source-layer': 'network_outage_events',
      minzoom: NETWORK_OUTAGE_EVENTS_MIN_ZOOM,
    })
    for (const [layerId, type] of [
      [LAYER_IDS.pathHighlightLines, 'line'],
      [LAYER_IDS.pathHighlightApproxLines, 'line'],
      [LAYER_IDS.pathHighlightEndpoints, 'circle'],
    ] as const) {
      const pathLayer = layers.find((layer) => layer.id === layerId)
      expect(pathLayer, layerId).toMatchObject({
        source: OVERLAY_SOURCE_IDS.pathHighlight,
        type,
      })
    }
    expect(JSON.stringify(layers)).not.toContain('network-coverage-fake')
  })

  it('switches coverage fill paint by coverageMetric and never requests a different tile', async () => {
    const props = makeProps()
    const { rerender } = render(
      <MapView {...props} coverageMetric="gigabit" />,
    )
    await waitForMap()
    await waitFor(() => {
      expect(mocks.map.setPaintProperty).toHaveBeenCalledWith(
        LAYER_IDS.networkCoverageFill,
        'fill-color',
        expect.anything(),
      )
    })
    mocks.map.setPaintProperty.mockClear()

    rerender(<MapView {...props} coverageMetric="ftth" />)
    await waitFor(() => {
      const calls = mocks.map.setPaintProperty.mock.calls.filter(
        ([layerId, property]) =>
          layerId === LAYER_IDS.networkCoverageFill &&
          property === 'fill-color',
      )
      expect(calls.length).toBeGreaterThan(0)
      expect(JSON.stringify(calls.at(-1)?.[2])).toContain('ftth_pct')
    })
    const calls = mocks.map.setPaintProperty.mock.calls.filter(
      ([layerId, property]) =>
        layerId === LAYER_IDS.networkCoverageFill &&
        property === 'fill-color',
    )
    expect(JSON.stringify(calls.at(-1)?.[2])).not.toContain('gigabit_pct')
    expect(mocks.sources[SOURCE_IDS.networkCoverage]?.setTiles).not.toHaveBeenCalled()
    expect(DEFAULT_COVERAGE_METRIC).toBe('gigabit')
    expect(COVERAGE_METRIC_LABELS.ftth).toContain('FTTH')
  })

  it('hides the new current-only layers including path highlight in historical mode', async () => {
    render(<MapView {...makeProps({ asOf: '2026-09-30' })} />)
    await waitForMap()
    for (const layerId of [
      LAYER_IDS.networkPerformanceDeclared,
      LAYER_IDS.networkPerformanceMeasured,
      LAYER_IDS.networkCoverageFill,
      LAYER_IDS.networkAsnPresenceCircles,
      LAYER_IDS.networkOutageEventsCircles,
      LAYER_IDS.pathHighlightLines,
      LAYER_IDS.pathHighlightApproxLines,
      LAYER_IDS.pathHighlightEndpoints,
    ]) {
      expect(mocks.map.setLayoutProperty).toHaveBeenCalledWith(
        layerId,
        'visibility',
        'none',
      )
    }
  })

  it('updates the path-highlight GeoJSON source and renders analytic status and popup for a selected path', async () => {
    const props = makeProps()
    const pathState = {
      status: 'ready' as const,
      selectedPath: samplePath(),
      pathIndex: 1,
      pathsCount: 2,
      maxHops: 4,
      fromCityId: 1,
      toCityId: 2,
    }
    const { rerender } = render(
      <MapView {...props} pathHighlight={pathState} />,
    )
    await waitForMap()

    expect(mocks.sources[OVERLAY_SOURCE_IDS.pathHighlight]?.setData).toHaveBeenCalled()
    const status = screen.getByTestId('map-path-highlight-status')
    expect(status).toHaveTextContent(PATH_HIGHLIGHT_NOTICE)
    expect(status).toHaveTextContent('2')
    expect(status).toHaveTextContent(PATH_APPROXIMATE_WARNING)
    expect(status).toHaveTextContent(PATH_INCOMPLETE_CAPACITY_NOTE)
    expect(status).toHaveTextContent('Brak danych')

    mocks.map.queryRenderedFeatures.mockReturnValue([
      {
        layer: { id: LAYER_IDS.pathHighlightApproxLines },
        properties: {
          kind: 'segment',
          route_name: 'TEST-EMODNET-1',
          route_type: 'SUBMARINE_CABLE',
          hops: 2,
          total_length_km: null,
          bottleneck_capacity_gbps: null,
          complete_capacity: false,
          has_approximate_segment: true,
          is_approximate: true,
          source_keys: 'EMODNET_HA,OSM',
          from_name: 'Testowo',
          to_name: 'Test Landing B',
        },
        geometry: { type: 'LineString', coordinates: [[21, 52], [10, 54]] },
      },
    ])
    act(() => {
      mocks.handlers.click({
        point: { x: 10, y: 12 },
        lngLat: { lat: 52, lng: 21 },
      })
    })
    const html = String(mocks.popup.setHTML.mock.calls.at(-1)?.[0])
    expect(html).toContain(PATH_HIGHLIGHT_NOTICE)
    expect(html).toContain(PATH_APPROXIMATE_WARNING)
    expect(html).toContain('Brak danych')

    rerender(
      <MapView
        {...props}
        pathHighlight={{
          ...pathState,
          status: 'error',
          selectedPath: null,
        }}
      />,
    )
    expect(await screen.findByTestId('map-path-highlight-status')).toHaveTextContent(
      /Nie udało się pobrać ścieżki/,
    )
  })

  it('renders empty/out-of-range path states without blocking the map', async () => {
    const props = makeProps()
    const { rerender } = render(
      <MapView
        {...props}
        pathHighlight={{
          status: 'out-of-range',
          selectedPath: null,
          pathIndex: 5,
          pathsCount: 2,
          maxHops: 4,
          fromCityId: 1,
          toCityId: 2,
        }}
      />,
    )
    await waitForMap()
    const status = await screen.findByTestId('map-path-highlight-status')
    expect(status).toHaveTextContent(/Nie znaleziono ścieżki/)
    expect(screen.getByTestId('map-canvas')).toBeInTheDocument()

    rerender(
      <MapView
        {...props}
        filters={{ ...EMPTY_FILTERS, showPathHighlight: false }}
        pathHighlight={{
          status: 'out-of-range',
          selectedPath: null,
          pathIndex: 5,
          pathsCount: 2,
          maxHops: 4,
          fromCityId: 1,
          toCityId: 2,
        }}
      />,
    )
    expect(screen.queryByTestId('map-path-highlight-status')).not.toBeInTheDocument()
  })

  it('renders path guidance without raw URL parameter names', async () => {
    render(
      <MapView
        {...makeProps()}
        pathHighlight={{
          status: 'invalid',
          selectedPath: null,
          pathIndex: 0,
          pathsCount: 0,
          maxHops: 4,
          fromCityId: null,
          toCityId: null,
        }}
      />,
    )
    await waitForMap()
    const status = await screen.findByTestId('map-path-highlight-status')
    expect(status).toHaveTextContent(/miast/)
    expect(status).not.toHaveTextContent(/pathFrom|pathTo|coverageMetric/)
  })

  it('shows the enriched layer toggles in the layer manager, off by default, with attribution titles', async () => {
    render(<MapView {...makeProps({ filters: createDefaultMapFilters() })} />)
    await waitForMap()
    const dialog = await openLayerManager()
    expect(
      within(dialog).getByRole('checkbox', {
        name: NETWORK_ENRICHED_LAYER_LABELS.performance,
      }),
    ).not.toBeChecked()
    expect(
      within(dialog).getByRole('checkbox', {
        name: NETWORK_ENRICHED_LAYER_LABELS.coverage,
      }),
    ).not.toBeChecked()
    expect(
      within(dialog).getByRole('checkbox', {
        name: NETWORK_ENRICHED_LAYER_LABELS.asnPresence,
      }),
    ).not.toBeChecked()
    expect(
      within(dialog).getByRole('checkbox', {
        name: NETWORK_ENRICHED_LAYER_LABELS.outageEvents,
      }),
    ).not.toBeChecked()
    expect(
      within(dialog).getByRole('checkbox', {
        name: NETWORK_ENRICHED_LAYER_LABELS.pathHighlight,
      }),
    ).not.toBeChecked()
  })

  it('renders enriched legends/attributions only for active layers and the export control', async () => {
    render(
      <MapView
        {...makeProps({
          coverageMetric: '5g',
          filters: {
            ...EMPTY_FILTERS,
            showNetworkPerformance: false,
            showNetworkCoverage: true,
            showNetworkAsnPresence: false,
            showNetworkOutageEvents: true,
            showPathHighlight: false,
          },
        })}
      />,
    )
    await waitForMap()
    const dialog = await openLayerManager()
    expect(
      within(dialog).getByTestId('network-coverage-legend'),
    ).toHaveTextContent(/5G/)
    expect(
      within(dialog).getByTestId('network-coverage-legend'),
    ).toHaveTextContent(COVERAGE_AGGREGATE_NOTE)
    expect(
      within(dialog).getByTestId('network-outage-events-legend'),
    ).toHaveTextContent(CLOUDFLARE_RADAR_SAMPLE_NOTE)
    expect(
      within(dialog).queryByTestId('network-performance-legend'),
    ).not.toBeInTheDocument()
    expect(
      within(dialog).queryByTestId('path-highlight-legend'),
    ).not.toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Atrybucje', hidden: true }))
    const panel = await screen.findByTestId('map-attributions-panel')
    expect(panel).toHaveTextContent('Cloudflare Radar')
    expect(panel).toHaveTextContent(/ARCEP/)
    expect(panel).not.toHaveTextContent('RouteViews')
    expect(panel).not.toHaveTextContent('TeleGeography')
  })

  it('renders the single PNG export control in MapShellControls', async () => {
    renderWithProviders(<MapShellControls />)
    expect(
      await screen.findByRole('button', { name: 'Eksport mapy (PNG)' }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('button', { name: 'Zapisz mapę jako PNG' }),
    ).not.toBeInTheDocument()
    expect(screen.getByTestId('map-export-notice')).toBeInTheDocument()
  })
})
