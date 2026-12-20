import type { Map as MapLibreMap, VectorTileSource } from 'maplibre-gl'

import type { MapFilters } from './mapUiState'

import { CELLS_LAYER_MIN_ZOOM } from '@/features/cells/cells'
import { SATELLITE_POSITIONS_MIN_ZOOM } from '@/features/satellites/satellitePositions'

import {
  BTS_SITES_LAYER_MIN_ZOOM,
  MAX_ZOOM,
  SOURCE_IDS,
  TILE_SIZE,
} from './mapConfig'
import {
  BTS_CLUSTERS_MAX_ZOOM,
  BTS_CLUSTERS_MIN_ZOOM,
} from './btsDensity'
import {
  NETWORK_ASN_PRESENCE_MIN_ZOOM,
  NETWORK_CITIES_MIN_ZOOM,
  NETWORK_CITY_BOUNDARIES_MIN_ZOOM,
  NETWORK_COVERAGE_MIN_ZOOM,
  NETWORK_FACILITIES_MIN_ZOOM,
  NETWORK_IXPS_MIN_ZOOM,
  NETWORK_OUTAGE_EVENTS_MIN_ZOOM,
  NETWORK_PERFORMANCE_MIN_ZOOM,
} from './networkLayers'
import {
  NETWORK_LANDING_POINTS_MIN_ZOOM,
  NETWORK_ROUTES_MIN_ZOOM,
} from './routeLayers'
import {
  addLayerForTileLayer,
  applyFilters,
  applyVisibility,
  layersForTileLayer,
  restoreLayerOrder,
} from './mapLayers'
import type { MapPalette } from './mapPalette'

export { SOURCE_IDS }

export type TileLayer = 'stations' | 'links' | 'network_sites'
export type LiveTileLayer =
  | 'live_repeaters'
  | 'live_sondes'
  | 'live_aprs'
  | 'mesh_nodes'
  | 'web_sdrs'
export type CurrentTileLayer =
  | 'external_sites'
  | 'osm'
  | 'broadband_sites'
  | 'airports'
  | 'navaids'
  | 'airspaces'
  | 'lorawan_gateways'
  | 'air_quality'
  | 'broadcast_sites'
  | 'broadcast_dvb_sites'
  | 'amateur_nodes'
  | 'maritime_zones'
  | 'maritime_ports'
  | 'maritime_features'
  | 'bathymetry'
  | 'seabed_habitats'
  | 'human_activities'
  | 'atlas_probes'
  | 'cell_sites'
  | 'bts_sites'
  | 'bts_clusters'
  | 'satellite_positions'
  | 'network_cities'
  | 'network_city_boundaries'
  | 'network_facilities'
  | 'network_ixps'
  | 'network_routes'
  | 'network_landing_points'
  | 'network_performance'
  | 'network_coverage'
  | 'network_asn_presence'
  | 'network_outage_events'

export const TILE_LAYERS: readonly TileLayer[] = [
  'stations',
  'links',
  'network_sites',
]

/** Live layers are current-state only and never accept `as_of`. */
export const LIVE_TILE_LAYERS: readonly LiveTileLayer[] = [
  'live_repeaters',
  'live_sondes',
  'live_aprs',
  'mesh_nodes',
  'web_sdrs',
]

/**
 * Current-only open-data layers. They are static: no `as_of` snapshot and no
 * polling version is ever appended to their tile URLs.
 */
export const CURRENT_TILE_LAYERS: readonly CurrentTileLayer[] = [
  'external_sites',
  'osm',
  'broadband_sites',
  'airports',
  'navaids',
  'airspaces',
  'lorawan_gateways',
  'air_quality',
  'broadcast_sites',
  'broadcast_dvb_sites',
  'amateur_nodes',
  'maritime_zones',
  'maritime_ports',
  'maritime_features',
  'bathymetry',
  'seabed_habitats',
  'human_activities',
  'atlas_probes',
  'cell_sites',
  'bts_sites',
  'bts_clusters',
  'satellite_positions',
  'network_cities',
  'network_city_boundaries',
  'network_facilities',
  'network_ixps',
  'network_routes',
  'network_landing_points',
  'network_performance',
  'network_coverage',
  'network_asn_presence',
  'network_outage_events',
]

const LIVE_SOURCE_IDS: Record<LiveTileLayer, string> = {
  live_repeaters: SOURCE_IDS.liveRepeaters,
  live_sondes: SOURCE_IDS.liveSondes,
  live_aprs: SOURCE_IDS.liveAprs,
  mesh_nodes: SOURCE_IDS.meshNodes,
  web_sdrs: SOURCE_IDS.webSdrs,
}

const CURRENT_SOURCE_IDS: Record<CurrentTileLayer, string> = {
  external_sites: SOURCE_IDS.externalSites,
  osm: SOURCE_IDS.osm,
  broadband_sites: SOURCE_IDS.broadbandSites,
  airports: SOURCE_IDS.airports,
  navaids: SOURCE_IDS.navaids,
  airspaces: SOURCE_IDS.airspaces,
  lorawan_gateways: SOURCE_IDS.lorawanGateways,
  air_quality: SOURCE_IDS.airQuality,
  broadcast_sites: SOURCE_IDS.broadcastSites,
  broadcast_dvb_sites: SOURCE_IDS.broadcastDvbSites,
  amateur_nodes: SOURCE_IDS.amateurNodes,
  maritime_zones: SOURCE_IDS.maritimeZones,
  maritime_ports: SOURCE_IDS.maritimePorts,
  maritime_features: SOURCE_IDS.maritimeFeatures,
  bathymetry: SOURCE_IDS.bathymetry,
  seabed_habitats: SOURCE_IDS.seabedHabitats,
  human_activities: SOURCE_IDS.humanActivities,
  atlas_probes: SOURCE_IDS.atlasProbes,
  cell_sites: SOURCE_IDS.cellSites,
  bts_sites: SOURCE_IDS.btsSites,
  bts_clusters: SOURCE_IDS.btsClusters,
  satellite_positions: SOURCE_IDS.satellitePositions,
  network_cities: SOURCE_IDS.networkCities,
  network_city_boundaries: SOURCE_IDS.networkCityBoundaries,
  network_facilities: SOURCE_IDS.networkFacilities,
  network_ixps: SOURCE_IDS.networkIxps,
  network_routes: SOURCE_IDS.networkRoutes,
  network_landing_points: SOURCE_IDS.networkLandingPoints,
  network_performance: SOURCE_IDS.networkPerformance,
  network_coverage: SOURCE_IDS.networkCoverage,
  network_asn_presence: SOURCE_IDS.networkAsnPresence,
  network_outage_events: SOURCE_IDS.networkOutageEvents,
}

/**
 * Build a relative MVT template. Relative URLs keep the session cookie on the
 * request and let the browser HTTP cache serve repeated tiles.
 */
export function buildTileUrl(layer: TileLayer, asOf: string | null): string {
  const path = `/api/v1/map/tiles/${layer}/{z}/{x}/{y}.mvt`

  return asOf ? `${path}?as_of=${encodeURIComponent(asOf)}` : path
}

/**
 * Live tiles change with every ingest. The version is a 30 s polling token,
 * not a snapshot: it only forces MapLibre to ask for the tile again.
 */
export function buildLiveTileUrl(
  layer: LiveTileLayer,
  version: number,
): string {
  return `/api/v1/map/tiles/${layer}/{z}/{x}/{y}.mvt?v=${version}`
}

/**
 * Build the static template for a current-only open-data layer. The hotspot
 * tile route requires a category, the OSM layer renders from the same
 * `external_sites` tile layer but is filtered to `source=OSM`, broadband is
 * archived whole, and the unified BTS layer never accepts `as_of`.
 */
export function buildCurrentTileUrl(layer: CurrentTileLayer): string {
  const path = `/api/v1/map/tiles/${layer}/{z}/{x}/{y}.mvt`

  if (layer === 'external_sites') {
    return `${path}?category=HOTSPOT`
  }
  if (layer === 'osm') {
    return `/api/v1/map/tiles/external_sites/{z}/{x}/{y}.mvt?source=OSM`
  }
  return path
}

function vectorSourceSpecification(
  url: string,
  minzoom?: number,
  maxzoom: number = MAX_ZOOM,
): {
  type: 'vector'
  tiles: string[]
  tileSize: number
  maxzoom: number
  minzoom?: number
} {
  return {
    type: 'vector',
    tiles: [url],
    tileSize: TILE_SIZE,
    maxzoom,
    ...(minzoom === undefined ? {} : { minzoom }),
  }
}

/**
 * Add every MVT source in its stable render order: the historical snapshots
 * first, then the live feeds, then the static open-data layers.
 */
export function addDataSources(
  map: MapLibreMap,
  asOf: string | null,
  liveVersion = 0,
): void {
  for (const layer of TILE_LAYERS) {
    map.addSource(
      SOURCE_IDS[layer],
      vectorSourceSpecification(buildTileUrl(layer, asOf)),
    )
  }

  for (const layer of LIVE_TILE_LAYERS) {
    map.addSource(
      LIVE_SOURCE_IDS[layer],
      vectorSourceSpecification(buildLiveTileUrl(layer, liveVersion)),
    )
  }

  for (const layer of CURRENT_TILE_LAYERS) {
    map.addSource(
      CURRENT_SOURCE_IDS[layer],
      layer === 'bts_clusters'
        ? vectorSourceSpecification(
            buildCurrentTileUrl(layer),
            BTS_CLUSTERS_MIN_ZOOM,
            BTS_CLUSTERS_MAX_ZOOM,
          )
        : vectorSourceSpecification(
            buildCurrentTileUrl(layer),
            currentTileMinZoom(layer),
          ),
    )
  }
}

function currentTileMinZoom(
  layer: CurrentTileLayer,
): number | undefined {
  switch (layer) {
    case 'cell_sites':
      return CELLS_LAYER_MIN_ZOOM
    case 'bts_sites':
      return BTS_SITES_LAYER_MIN_ZOOM
    case 'satellite_positions':
      return SATELLITE_POSITIONS_MIN_ZOOM
    case 'network_cities':
      return NETWORK_CITIES_MIN_ZOOM
    case 'network_city_boundaries':
      return NETWORK_CITY_BOUNDARIES_MIN_ZOOM
    case 'network_facilities':
      return NETWORK_FACILITIES_MIN_ZOOM
    case 'network_ixps':
      return NETWORK_IXPS_MIN_ZOOM
    case 'network_routes':
      return NETWORK_ROUTES_MIN_ZOOM
    case 'network_landing_points':
      return NETWORK_LANDING_POINTS_MIN_ZOOM
    case 'network_performance':
      return NETWORK_PERFORMANCE_MIN_ZOOM
    case 'network_coverage':
      return NETWORK_COVERAGE_MIN_ZOOM
    case 'network_asn_presence':
      return NETWORK_ASN_PRESENCE_MIN_ZOOM
    case 'network_outage_events':
      return NETWORK_OUTAGE_EVENTS_MIN_ZOOM
    default:
      return undefined
  }
}

/**
 * Point the historical MVT sources at the current `asOf` template.
 *
 * Live and static open-data sources are excluded: they are current-state only
 * and never accept a snapshot. MapLibre's `VectorTileSource.setTiles` keeps
 * the source and its layers alive, so the map does not flash. When a mock or
 * an older MapLibre lacks it, remove the source and its layers, re-add them,
 * restore the global layer order, and reapply the current filters and
 * visibility.
 */
export function syncSourceTiles(
  map: MapLibreMap,
  asOf: string | null,
  filters?: MapFilters,
  palette?: MapPalette,
): void {
  let rebuilt = false

  for (const layer of TILE_LAYERS) {
    const sourceId = SOURCE_IDS[layer]
    const tiles = [buildTileUrl(layer, asOf)]
    const source = map.getSource(sourceId) as VectorTileSource | undefined

    if (source && typeof source.setTiles === 'function') {
      source.setTiles(tiles)
      continue
    }

    for (const layerId of layersForTileLayer(layer)) {
      if (map.getLayer(layerId)) {
        map.removeLayer(layerId)
      }
    }

    if (source) {
      map.removeSource(sourceId)
    }

    map.addSource(
      sourceId,
      vectorSourceSpecification(buildTileUrl(layer, asOf)),
    )
    addLayerForTileLayer(map, layer, palette)
    rebuilt = true
  }

  if (!rebuilt) {
    return
  }

  restoreLayerOrder(map)

  if (filters) {
    applyFilters(map, filters)
    applyVisibility(map, filters, asOf)
  }
}

/**
 * Point the live MVT sources at a new polling version.
 *
 * Like `syncSourceTiles`, prefer `setTiles`; the fallback rebuilds a missing
 * source and its layers, then restores the global order. The caller reapplies
 * visibility because the fallback cannot know the current filters.
 *
 * Returns whether any source had to be rebuilt.
 */
export function syncLiveSourceTiles(
  map: MapLibreMap,
  version: number,
  palette?: MapPalette,
): boolean {
  let rebuilt = false

  for (const layer of LIVE_TILE_LAYERS) {
    const sourceId = LIVE_SOURCE_IDS[layer]
    const tiles = [buildLiveTileUrl(layer, version)]
    const source = map.getSource(sourceId) as VectorTileSource | undefined

    if (source && typeof source.setTiles === 'function') {
      source.setTiles(tiles)
      continue
    }

    for (const layerId of layersForTileLayer(layer)) {
      if (map.getLayer(layerId)) {
        map.removeLayer(layerId)
      }
    }

    if (source) {
      map.removeSource(sourceId)
    }

    map.addSource(
      sourceId,
      vectorSourceSpecification(buildLiveTileUrl(layer, version)),
    )
    addLayerForTileLayer(map, layer, palette)
    rebuilt = true
  }

  if (rebuilt) {
    restoreLayerOrder(map)
  }

  return rebuilt
}

/**
 * Point the satellite-position source at a fresh SGP4 computation. MapLibre
 * keeps the source and layers alive; a version query bypasses the tile cache.
 */
export function syncSatelliteSourceTiles(
  map: MapLibreMap,
  version: number,
  palette?: MapPalette,
): void {
  const sourceId = SOURCE_IDS.satellitePositions
  const url = `${buildCurrentTileUrl('satellite_positions')}?v=${version}`
  const source = map.getSource(sourceId) as VectorTileSource | undefined

  if (source && typeof source.setTiles === 'function') {
    source.setTiles([url])
    return
  }

  for (const layerId of layersForTileLayer('satellite_positions')) {
    if (map.getLayer(layerId)) {
      map.removeLayer(layerId)
    }
  }
  if (source) {
    map.removeSource(sourceId)
  }

  map.addSource(
    sourceId,
    vectorSourceSpecification(url, SATELLITE_POSITIONS_MIN_ZOOM),
  )
  addLayerForTileLayer(map, 'satellite_positions', palette)
  restoreLayerOrder(map)
}
