import type {
  FeatureCollection,
  LineString,
  Point,
  Polygon,
} from 'geojson'
import type { ExpressionSpecification } from '@maplibre/maplibre-gl-style-spec'
import type {
  AddLayerObject,
  FilterSpecification,
  GeoJSONSource,
  Map as MapLibreMap,
} from 'maplibre-gl'

import { circlePolygon } from '@/lib/geo'
import { AIR_QUALITY_COLOR_EXPRESSION } from '@/features/environment/airQuality'
import {
  AMATEUR_STATUS_COLOR_EXPRESSION,
} from '@/features/amateur/amateur'
import { ATLAS_STATUS_COLOR_EXPRESSION } from '@/features/atlas/atlas'
import {
  CELL_RADIO_COLOR_EXPRESSION,
  CELL_RADIO_RADIUS_EXPRESSION,
  CELLS_LAYER_MIN_ZOOM,
} from '@/features/cells/cells'
import { DAB_SCOPE_COLOR_EXPRESSION } from '@/features/broadcast/dab'
import { SATELLITE_POSITIONS_MIN_ZOOM } from '@/features/satellites/satellitePositions'
import { DVB_SCOPE_COLOR_EXPRESSION } from '@/features/broadcast/dvb'
import {
  MARITIME_BATHYMETRY_COLOR_EXPRESSION,
  MARITIME_HABITAT_COLOR_EXPRESSION,
  MARITIME_RESTRICTION_COLOR_EXPRESSION,
  MARITIME_WIND_STATUS_COLOR_EXPRESSION,
} from '@/features/maritime/maritime'
import {
  DRAP_HAF_COLOR,
  DRAP_LAYER_ID,
  DRAP_SOURCE_ID,
} from '@/features/propagation/drapLayer'
import type { LosLine, MapFilters } from '@/stores/ui'
import type { SondePosition, StationDetail } from '@/types/api'

import {
  BTS_SITES_LABEL_MIN_ZOOM,
  BTS_SITES_LAYER_MIN_ZOOM,
  SOURCE_IDS,
} from './mapConfig'
import type {
  CurrentTileLayer,
  LiveTileLayer,
  TileLayer,
} from './mapSources'

/** Style layer identifiers used by the map and its tests. */
export const LAYER_IDS = {
  stationCircles: 'stations-circles',
  stationLabels: 'stations-labels',
  linkLines: 'links-lines',
  expiredLinkLines: 'links-expired-lines',
  networkSiteCircles: 'network-sites-circles',
  externalSiteCircles: 'external-sites-circles',
  osmSiteCircles: 'osm-sites-circles',
  broadbandSiteCircles: 'broadband-sites-circles',
  airportCircles: 'airports-circles',
  airportLabels: 'airports-labels',
  navaidCircles: 'navaids-circles',
  navaidLabels: 'navaids-labels',
  airspaceFill: 'airspaces-fill',
  airspaceLines: 'airspaces-lines',
  airspaceLabels: 'airspaces-labels',
  drapHaf: DRAP_LAYER_ID,
  lorawanGatewayClusters: 'lorawan-gateways-clusters',
  lorawanGatewayCircles: 'lorawan-gateways-circles',
  airQualityCircles: 'air-quality-circles',
  broadcastSiteCircles: 'broadcast-sites-circles',
  broadcastDvbSiteCircles: 'broadcast-dvb-sites-circles',
  amateurNodeCircles: 'amateur-nodes-circles',
  maritimeZoneFill: 'maritime-zones-fill',
  maritimeZoneLines: 'maritime-zones-lines',
  maritimePortFill: 'maritime-ports-fill',
  maritimePortLines: 'maritime-ports-lines',
  maritimePortCircles: 'maritime-ports-circles',
  maritimeFeatureAreaFill: 'maritime-features-area-fill',
  maritimeFeatureAreaLines: 'maritime-features-area-lines',
  maritimeFeatureRouteLines: 'maritime-features-route-lines',
  maritimeFeatureCableLines: 'maritime-features-cable-lines',
  maritimeFeatureWreckCircles: 'maritime-features-wreck-circles',
  bathymetryLines: 'bathymetry-lines',
  seabedHabitatFill: 'seabed-habitats-fill',
  seabedHabitatLines: 'seabed-habitats-lines',
  humanActivityAreaFill: 'human-activities-area-fill',
  humanActivityAreaLines: 'human-activities-area-lines',
  humanActivityPipelineLines: 'human-activities-pipeline-lines',
  humanActivityPointCircles: 'human-activities-point-circles',
  atlasProbeCircles: 'atlas-probes-circles',
  cellSiteCircles: 'cell-sites-circles',
  btsSiteCircles: 'bts-sites-circles',
  btsSiteLabels: 'bts-sites-labels',
  satellitePositionCircles: 'satellite-positions-circles',
  liveRepeaterCircles: 'live-repeaters-circles',
  liveRepeaterLabels: 'live-repeaters-labels',
  liveSondeCircles: 'live-sondes-circles',
  liveSondeLabels: 'live-sondes-labels',
  liveAprsCircles: 'live-aprs-circles',
  liveAprsLabels: 'live-aprs-labels',
  meshNodeCirclesMeshtastic: 'mesh-nodes-meshtastic-circles',
  meshNodeCirclesMeshcore: 'mesh-nodes-meshcore-circles',
  meshNodeLabelsMeshtastic: 'mesh-nodes-meshtastic-labels',
  meshNodeLabelsMeshcore: 'mesh-nodes-meshcore-labels',
  webSdrCircles: 'web-sdrs-circles',
  webSdrLabels: 'web-sdrs-labels',
  sondeTrackLine: 'sonde-track-line',
  sondeHalo: 'sonde-halo',
  selectedHalo: 'selected-halo',
  scanCircle: 'scan-circle',
  losLine: 'los-line',
  losTarget: 'los-target',
} as const

/** GeoJSON source identifiers for the client-side overlays. */
export const OVERLAY_SOURCE_IDS = {
  selectedStation: 'selected-station',
  scanArea: 'scan-area',
  losLine: 'los-line',
  sondeTrack: 'sonde-track',
  drapHaf: DRAP_SOURCE_ID,
} as const

/** The global render order shared by `addLayers` and the fallback rebuild. */
export const LAYER_ORDER: readonly string[] = [
  LAYER_IDS.selectedHalo,
  LAYER_IDS.scanCircle,
  LAYER_IDS.airspaceFill,
  LAYER_IDS.airspaceLines,
  LAYER_IDS.airspaceLabels,
  LAYER_IDS.drapHaf,
  LAYER_IDS.lorawanGatewayClusters,
  LAYER_IDS.lorawanGatewayCircles,
  LAYER_IDS.linkLines,
  LAYER_IDS.expiredLinkLines,
  LAYER_IDS.networkSiteCircles,
  LAYER_IDS.btsSiteCircles,
  LAYER_IDS.btsSiteLabels,
  LAYER_IDS.externalSiteCircles,
  LAYER_IDS.osmSiteCircles,
  LAYER_IDS.broadbandSiteCircles,
  LAYER_IDS.airportCircles,
  LAYER_IDS.airportLabels,
  LAYER_IDS.navaidCircles,
  LAYER_IDS.navaidLabels,
  LAYER_IDS.airQualityCircles,
  LAYER_IDS.broadcastSiteCircles,
  LAYER_IDS.broadcastDvbSiteCircles,
  LAYER_IDS.amateurNodeCircles,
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
  LAYER_IDS.atlasProbeCircles,
  LAYER_IDS.cellSiteCircles,
  LAYER_IDS.satellitePositionCircles,
  LAYER_IDS.stationCircles,
  LAYER_IDS.stationLabels,
  LAYER_IDS.liveRepeaterCircles,
  LAYER_IDS.liveRepeaterLabels,
  LAYER_IDS.liveAprsCircles,
  LAYER_IDS.liveAprsLabels,
  LAYER_IDS.meshNodeCirclesMeshtastic,
  LAYER_IDS.meshNodeCirclesMeshcore,
  LAYER_IDS.meshNodeLabelsMeshtastic,
  LAYER_IDS.meshNodeLabelsMeshcore,
  LAYER_IDS.sondeTrackLine,
  LAYER_IDS.sondeHalo,
  LAYER_IDS.liveSondeCircles,
  LAYER_IDS.liveSondeLabels,
  LAYER_IDS.webSdrCircles,
  LAYER_IDS.webSdrLabels,
  LAYER_IDS.losLine,
  LAYER_IDS.losTarget,
]

export interface ScanArea {
  lat: number
  lon: number
  radiusKm: number
}

/** The selected sonde track; the serial guards against stale detail data. */
export interface SondeTrack {
  serial: string
  positions: SondePosition[]
}

export type { LosLine }

/** The LOS line colours shared by the line and target layers. */
export const LOS_CLEAR_COLOR = '#22c55e'
export const LOS_BLOCKED_COLOR = '#ef4444'

// Amber/orange and violet keep the open-data layers distinct from the green
// stations, blue links, purple BTS and cyan/amber live layers.
export const HOTSPOT_COLOR = '#fb923c'
export const BROADBAND_COLOR = '#7c3aed'
export const OSM_OTHER_COLOR = '#94a3b8'
export const AIRPORT_COLOR = '#67e8f9'
export const NAVAID_COLOR = '#fbbf24'
export const AIRSPACE_FILL_COLOR = '#38bdf8'

/**
 * Unified BTS match-state palette. The legend/title carries the OpenCelliD
 * attribution; the layer itself is current-only and server-gated below z10.
 */
export const BTS_MATCH_STATE_COLORS = {
  MATCHED: '#22d3ee',
  UKE_ONLY: '#22c55e',
  OPENCELLID_ONLY: '#a78bfa',
  AMBIGUOUS: '#f59e0b',
} as const

const BTS_MATCH_STATE_COLOR: ExpressionSpecification = [
  'match',
  ['get', 'match_state'],
  'MATCHED',
  BTS_MATCH_STATE_COLORS.MATCHED,
  'UKE_ONLY',
  BTS_MATCH_STATE_COLORS.UKE_ONLY,
  'OPENCELLID_ONLY',
  BTS_MATCH_STATE_COLORS.OPENCELLID_ONLY,
  'AMBIGUOUS',
  BTS_MATCH_STATE_COLORS.AMBIGUOUS,
  '#94a3b8',
]

/** Packet Broker gateway state colours: green online, grey offline, blue unknown. */
export const LORAWAN_ONLINE_COLOR = '#22c55e'
export const LORAWAN_OFFLINE_COLOR = '#94a3b8'
export const LORAWAN_UNKNOWN_COLOR = '#3b82f6'
export const LORAWAN_STATUS_COLOR: ExpressionSpecification = [
  'case',
  ['==', ['get', 'online'], true],
  LORAWAN_ONLINE_COLOR,
  ['==', ['get', 'online'], false],
  LORAWAN_OFFLINE_COLOR,
  LORAWAN_UNKNOWN_COLOR,
]

/** Airports are coloured by type; closed fields stay muted. */
export const AIRPORT_TYPE_COLOR: ExpressionSpecification = [
  'match',
  ['get', 'airport_type'],
  'large_airport',
  '#f8fafc',
  'medium_airport',
  '#38bdf8',
  'heliport',
  '#f472b6',
  'seaplane_base',
  '#34d399',
  'closed_airport',
  '#9ca3af',
  AIRPORT_COLOR,
]

/** Navaids are coloured by type, not by identifier (identifiers repeat). */
export const NAVAID_TYPE_COLOR: ExpressionSpecification = [
  'match',
  ['get', 'navaid_type'],
  'VOR',
  '#f59e0b',
  'VOR-DME',
  '#f59e0b',
  'DVOR',
  '#f59e0b',
  'DVOR-DME',
  '#f59e0b',
  'NDB',
  '#fb7185',
  'DME',
  '#a78bfa',
  'TACAN',
  '#a78bfa',
  NAVAID_COLOR,
]

/** Airspace types the C3 map makes prominent; other types stay neutral. */
export const AIRSPACE_TYPE_COLOR: ExpressionSpecification = [
  'match',
  ['get', 'airspace_type'],
  'CTR',
  '#22d3ee',
  'TMA',
  '#38bdf8',
  'ATZ',
  '#a3e635',
  'RMZ',
  '#facc15',
  'TRA',
  '#f472b6',
  'TSA',
  '#fb7185',
  '#94a3b8',
]

/** OSM sites are coloured by their external-site category. */
export const OSM_SITE_CATEGORY_COLOR: ExpressionSpecification = [
  'match',
  ['get', 'category'],
  'TOWER',
  '#f472b6',
  'ANTENNA',
  '#a3e635',
  'BTS',
  '#facc15',
  'REPEATER',
  '#fb7185',
  OSM_OTHER_COLOR,
]

const STATION_STATUS_COLOR: ExpressionSpecification = [
  'match',
  ['get', 'status'],
  'ACTIVE',
  '#22c55e',
  'EXPIRED',
  '#f59e0b',
  'CONFIRMED_DEAD',
  '#9ca3af',
  '#64748b',
]

const LINK_STATUS_COLOR: ExpressionSpecification = [
  'match',
  ['get', 'status'],
  'ACTIVE',
  '#38bdf8',
  'EXPIRED',
  '#f59e0b',
  'CONFIRMED_DEAD',
  '#9ca3af',
  '#64748b',
]

const LIVE_REPEATER_SOURCE_COLOR: ExpressionSpecification = [
  'match',
  ['get', 'source_type'],
  'BRANDMEISTER',
  '#a78bfa',
  'FM_POLAND',
  '#22d3ee',
  '#94a3b8',
]

const LIVE_REPEATER_OPACITY: ExpressionSpecification = [
  'case',
  ['==', ['get', 'status'], 'ONLINE'],
  0.92,
  0.45,
]

const APRS_PACKET_COLOR: ExpressionSpecification = [
  'match',
  ['get', 'packet_type'],
  'WEATHER',
  '#22d3ee',
  'TELEMETRY',
  '#fbbf24',
  'STATUS',
  '#94a3b8',
  '#60a5fa',
]

const LIVE_REPEATER_STROKE_COLOR: ExpressionSpecification = [
  'match',
  ['get', 'status'],
  'ONLINE',
  '#0f172a',
  '#9ca3af',
]

function emptyFeatureCollection(): FeatureCollection {
  return { type: 'FeatureCollection', features: [] }
}

function polygonFeatureCollection(
  lat: number,
  lon: number,
  radiusKm: number,
  properties: Record<string, unknown>,
): FeatureCollection<Polygon> {
  const ring = circlePolygon(lat, lon, radiusKm)

  if (ring.length === 0) {
    return { type: 'FeatureCollection', features: [] }
  }

  return {
    type: 'FeatureCollection',
    features: [
      {
        type: 'Feature',
        properties,
        geometry: {
          type: 'Polygon',
          coordinates: [[...ring, ring[0]]],
        },
      },
    ],
  }
}

/** Build the selected-station halo from the detail payload, when it has a point. */
export function selectedStationGeoJson(
  detail: StationDetail | null,
): FeatureCollection<Polygon> {
  if (!detail?.location) {
    return { type: 'FeatureCollection', features: [] }
  }

  const coverage = detail.coverage_radius_km
  const radiusKm = coverage && coverage > 0 ? coverage : 0.5

  return polygonFeatureCollection(
    detail.location.lat,
    detail.location.lon,
    radiusKm,
    {
      id: detail.id,
      station_name: detail.station_name,
      callsign: detail.callsign,
    },
  )
}

/** Build the scanner radius circle. */
export function scanAreaGeoJson(
  area: ScanArea | null,
): FeatureCollection<Polygon> {
  if (!area) {
    return { type: 'FeatureCollection', features: [] }
  }

  return polygonFeatureCollection(area.lat, area.lon, area.radiusKm, {
    radius_km: area.radiusKm,
  })
}

/**
 * Build the station-to-target LOS line and its target marker.
 *
 * Both features share one source; the line layer ignores points and the
 * target layer filters to them.
 */
export function losLineGeoJson(
  line: LosLine | null,
): FeatureCollection<LineString | Point> {
  if (!line) {
    return { type: 'FeatureCollection', features: [] }
  }

  return {
    type: 'FeatureCollection',
    features: [
      {
        type: 'Feature',
        properties: { clear: line.clear },
        geometry: {
          type: 'LineString',
          coordinates: [
            [line.from.lon, line.from.lat],
            [line.to.lon, line.to.lat],
          ],
        },
      },
      {
        type: 'Feature',
        properties: { kind: 'target' },
        geometry: {
          type: 'Point',
          coordinates: [line.to.lon, line.to.lat],
        },
      },
    ],
  }
}

/**
 * Build the selected sonde track. The line needs at least two positions; the
 * latest point drives the selection halo and is harmless when absent.
 */
export function sondeTrackGeoJson(
  positions: SondePosition[] | null | undefined,
  serial: string | null | undefined,
): FeatureCollection<LineString | Point> {
  const coordinates: [number, number][] = []

  for (const position of positions ?? []) {
    if (position.location) {
      coordinates.push([position.location.lon, position.location.lat])
    }
  }

  if (coordinates.length === 0) {
    return { type: 'FeatureCollection', features: [] }
  }

  const features: FeatureCollection<LineString | Point>['features'] = []

  if (coordinates.length >= 2) {
    features.push({
      type: 'Feature',
      properties: { serial: serial ?? '' },
      geometry: { type: 'LineString', coordinates },
    })
  }

  const latest = coordinates[coordinates.length - 1]
  features.push({
    type: 'Feature',
    properties: { serial: serial ?? '' },
    geometry: { type: 'Point', coordinates: latest },
  })

  return { type: 'FeatureCollection', features }
}

/** Replace the data of an existing GeoJSON overlay source. */
export function setGeoJsonSourceData(
  map: MapLibreMap,
  sourceId: string,
  data: FeatureCollection,
): void {
  const source = map.getSource(sourceId) as GeoJSONSource | undefined
  source?.setData(data)
}

function stationCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.stationCircles,
    type: 'circle',
    source: SOURCE_IDS.stations,
    'source-layer': 'stations',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 5, 12, 8],
      'circle-color': STATION_STATUS_COLOR,
      'circle-stroke-width': 1,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.92,
    },
  }
}

function stationLabelLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.stationLabels,
    type: 'symbol',
    source: SOURCE_IDS.stations,
    'source-layer': 'stations',
    minzoom: 10,
    layout: {
      'text-field': [
        'coalesce',
        ['get', 'callsign'],
        ['get', 'station_name'],
        '',
      ],
      'text-size': 11,
      'text-offset': [0, 1.2],
      'text-anchor': 'top',
      'text-allow-overlap': false,
    },
    paint: {
      'text-color': '#e2e8f0',
      'text-halo-color': '#020617',
      'text-halo-width': 1.5,
    },
  }
}

function linkLineLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.linkLines,
    type: 'line',
    source: SOURCE_IDS.links,
    'source-layer': 'links',
    filter: ['!=', ['get', 'status'], 'EXPIRED'],
    layout: {
      'line-cap': 'round',
      'line-join': 'round',
    },
    paint: {
      'line-color': LINK_STATUS_COLOR,
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 1, 10, 2.5],
      'line-opacity': 0.8,
    },
  }
}

function expiredLinkLineLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.expiredLinkLines,
    type: 'line',
    source: SOURCE_IDS.links,
    'source-layer': 'links',
    filter: ['==', ['get', 'status'], 'EXPIRED'],
    layout: {
      'line-cap': 'butt',
      'line-join': 'round',
    },
    paint: {
      'line-color': '#f59e0b',
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 1, 10, 2],
      'line-dasharray': [2, 1.5],
      'line-opacity': 0.8,
    },
  }
}

function networkSiteLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.networkSiteCircles,
    type: 'circle',
    source: SOURCE_IDS.network_sites,
    'source-layer': 'network_sites',
    filter: ['==', ['get', 'site_category'], 'BTS'],
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 2.5, 10, 5],
      'circle-color': '#a855f7',
      'circle-stroke-width': 1,
      'circle-stroke-color': '#e9d5ff',
      'circle-opacity': 0.9,
    },
  }
}

/**
 * Phase C14b unified BTS sites. The tile is current-only; the MVT SQL keeps
 * OpenCelliD-only/ambiguous sites out below z10, so this layer just needs the
 * whole-layer z6 gate and a server-side-only filter. Circles are coloured by
 * the re-derived `match_state`; the popover carries licence and attribution.
 */
function btsSiteCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.btsSiteCircles,
    type: 'circle',
    source: SOURCE_IDS.btsSites,
    'source-layer': 'bts_sites',
    minzoom: BTS_SITES_LAYER_MIN_ZOOM,
    paint: {
      'circle-radius': [
        'interpolate',
        ['linear'],
        ['zoom'],
        BTS_SITES_LAYER_MIN_ZOOM,
        2.5,
        10,
        4.5,
        14,
        7,
      ],
      'circle-color': BTS_MATCH_STATE_COLOR,
      'circle-stroke-width': 1,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.92,
    },
  }
}

function btsSiteLabelLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.btsSiteLabels,
    type: 'symbol',
    source: SOURCE_IDS.btsSites,
    'source-layer': 'bts_sites',
    minzoom: BTS_SITES_LABEL_MIN_ZOOM,
    layout: {
      'text-field': [
        'coalesce',
        ['get', 'operator_key'],
        ['get', 'site_key'],
        '',
      ],
      'text-size': 10,
      'text-offset': [0, 1.2],
      'text-anchor': 'top',
      'text-allow-overlap': false,
    },
    paint: {
      'text-color': '#cffafe',
      'text-halo-color': '#020617',
      'text-halo-width': 1.5,
    },
  }
}

function externalSiteCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.externalSiteCircles,
    type: 'circle',
    source: SOURCE_IDS.externalSites,
    'source-layer': 'external_sites',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 2.5, 10, 5],
      'circle-color': HOTSPOT_COLOR,
      'circle-stroke-width': 1,
      'circle-stroke-color': '#7c2d12',
      'circle-opacity': 0.9,
    },
  }
}

function osmSiteCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.osmSiteCircles,
    type: 'circle',
    source: SOURCE_IDS.osm,
    'source-layer': 'external_sites',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 2.5, 10, 5],
      'circle-color': OSM_SITE_CATEGORY_COLOR,
      'circle-stroke-width': 1,
      'circle-stroke-color': '#4c0519',
      'circle-opacity': 0.85,
    },
  }
}

function broadbandSiteCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.broadbandSiteCircles,
    type: 'circle',
    source: SOURCE_IDS.broadbandSites,
    'source-layer': 'broadband_sites',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 2, 10, 4],
      'circle-color': BROADBAND_COLOR,
      'circle-stroke-width': 1,
      'circle-stroke-color': '#ede9fe',
      'circle-opacity': 0.8,
    },
  }
}

function airportCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.airportCircles,
    type: 'circle',
    source: SOURCE_IDS.airports,
    'source-layer': 'airports',
    paint: {
      'circle-radius': [
        'interpolate',
        ['linear'],
        ['zoom'],
        4,
        ['case', ['get', 'scheduled_service'], 4, 3],
        8,
        ['case', ['get', 'scheduled_service'], 6, 4.5],
        12,
        ['case', ['get', 'scheduled_service'], 9, 7],
      ],
      'circle-color': AIRPORT_TYPE_COLOR,
      'circle-stroke-width': 1,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.95,
    },
  }
}

function airportLabelLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.airportLabels,
    type: 'symbol',
    source: SOURCE_IDS.airports,
    'source-layer': 'airports',
    minzoom: 8,
    layout: {
      'text-field': [
        'coalesce',
        ['get', 'icao'],
        ['get', 'ident'],
        ['get', 'name'],
        '',
      ],
      'text-size': 11,
      'text-offset': [0, 1.2],
      'text-anchor': 'top',
      'text-allow-overlap': false,
    },
    paint: {
      'text-color': '#cffafe',
      'text-halo-color': '#020617',
      'text-halo-width': 1.5,
    },
  }
}

function navaidCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.navaidCircles,
    type: 'circle',
    source: SOURCE_IDS.navaids,
    'source-layer': 'navaids',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 4.5, 12, 7],
      'circle-color': NAVAID_TYPE_COLOR,
      'circle-stroke-width': 1,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.95,
    },
  }
}

function navaidLabelLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.navaidLabels,
    type: 'symbol',
    source: SOURCE_IDS.navaids,
    'source-layer': 'navaids',
    minzoom: 8,
    layout: {
      'text-field': ['coalesce', ['get', 'ident'], ['get', 'name'], ''],
      'text-size': 10,
      'text-offset': [0, 1.2],
      'text-anchor': 'top',
      'text-allow-overlap': false,
    },
    paint: {
      'text-color': '#fef3c7',
      'text-halo-color': '#020617',
      'text-halo-width': 1.5,
    },
  }
}

function airspaceFillLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.airspaceFill,
    type: 'fill',
    source: SOURCE_IDS.airspaces,
    'source-layer': 'airspaces',
    paint: {
      'fill-color': AIRSPACE_TYPE_COLOR,
      'fill-opacity': 0.12,
    },
  }
}

function airspaceLineLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.airspaceLines,
    type: 'line',
    source: SOURCE_IDS.airspaces,
    'source-layer': 'airspaces',
    paint: {
      'line-color': AIRSPACE_TYPE_COLOR,
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 1, 10, 2],
      'line-opacity': 0.75,
    },
  }
}

function airspaceLabelLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.airspaceLabels,
    type: 'symbol',
    source: SOURCE_IDS.airspaces,
    'source-layer': 'airspaces',
    minzoom: 8,
    layout: {
      'text-field': ['coalesce', ['get', 'name'], ['get', 'airspace_type'], ''],
      'text-size': 10,
      'text-allow-overlap': false,
    },
    paint: {
      'text-color': '#bae6fd',
      'text-halo-color': '#020617',
      'text-halo-width': 1.5,
    },
  }
}

/**
 * NOAA SWPC D-RAP HAF cells. The overlay is an environmental layer, never a
 * station source; quiet (0–3 MHz) cells stay fully transparent.
 */
function drapHafLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.drapHaf,
    type: 'fill',
    source: OVERLAY_SOURCE_IDS.drapHaf,
    paint: {
      'fill-color': DRAP_HAF_COLOR,
      'fill-opacity': 0.55,
    },
  }
}

/**
 * Low-zoom LoRaWAN aggregate footprint.
 *
 * MapLibre cannot cluster a vector-tile source, so nearby gateways are drawn as
 * enlarged, semi-transparent points until the individual markers appear at
 * zoom 8. The list tab provides exact counts and filters.
 */
function lorawanGatewayClusterLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.lorawanGatewayClusters,
    type: 'circle',
    source: SOURCE_IDS.lorawanGateways,
    'source-layer': 'lorawan_gateways',
    maxzoom: 8,
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 3, 10, 8, 6],
      'circle-color': LORAWAN_STATUS_COLOR,
      'circle-opacity': 0.35,
      'circle-blur': 0.4,
    },
  }
}

function lorawanGatewayCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.lorawanGatewayCircles,
    type: 'circle',
    source: SOURCE_IDS.lorawanGateways,
    'source-layer': 'lorawan_gateways',
    minzoom: 8,
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 8, 3.5, 12, 6.5],
      'circle-color': LORAWAN_STATUS_COLOR,
      'circle-stroke-width': 1,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.92,
    },
  }
}

/**
 * GIOŚ current AQI stations. The layer only exists in the present: values are
 * the latest hourly index, never a historical snapshot. Missing AQI is grey.
 */
function airQualityCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.airQualityCircles,
    type: 'circle',
    source: SOURCE_IDS.airQuality,
    'source-layer': 'air_quality',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 5.5, 12, 9],
      'circle-color': AIR_QUALITY_COLOR_EXPRESSION,
      'circle-stroke-width': 1.5,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.95,
    },
  }
}

/**
 * UKE DAB+ sites. The tile is current-only and carries comma-joined network
 * labels; circles are coloured by scope (national/local/experimental). A
 * missing site ERP is normal and does not affect the marker.
 */
function broadcastSiteCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.broadcastSiteCircles,
    type: 'circle',
    source: SOURCE_IDS.broadcastSites,
    'source-layer': 'broadcast_sites',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 5.5, 12, 9],
      'circle-color': DAB_SCOPE_COLOR_EXPRESSION,
      'circle-stroke-width': 1.5,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.95,
    },
  }
}

/**
 * UKE DVB-T/T2 sites. The tile is current-only and excludes the stored 5G
 * experiment; circles are coloured by multiplex scope (national/local/
 * experimental/cross-border). A missing site ERP does not affect the marker.
 */
function broadcastDvbSiteCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.broadcastDvbSiteCircles,
    type: 'circle',
    source: SOURCE_IDS.broadcastDvbSites,
    'source-layer': 'broadcast_dvb_sites',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 5.5, 12, 9],
      'circle-color': DVB_SCOPE_COLOR_EXPRESSION,
      'circle-stroke-width': 1.5,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.95,
    },
  }
}

/**
 * Phase C8a PZK repeater sites. The layer is current-only and only PZK rows
 * exist in the tile. Deliberately coloured by the single decoded `status`
 * dimension rather than by the multi-valued `modes`; the status legend keeps a
 * multi-mode repeater unambiguous. Missing modes are handled by the popup.
 */
function amateurNodeCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.amateurNodeCircles,
    type: 'circle',
    source: SOURCE_IDS.amateurNodes,
    'source-layer': 'amateur_nodes',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 5.5, 12, 9],
      'circle-color': AMATEUR_STATUS_COLOR_EXPRESSION,
      'circle-stroke-width': 1.5,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.95,
    },
  }
}

const MARITIME_ZONE_COLOR: ExpressionSpecification = [
  'match',
  ['get', 'feature_type'],
  'EEZ',
  '#0ea5e9',
  'TERRITORIAL_SEA',
  '#22d3ee',
  'CONTIGUOUS_ZONE',
  '#38bdf8',
  'BASELINE',
  '#94a3b8',
  '#64748b',
]

const MARITIME_PORT_COLOR: ExpressionSpecification = [
  'match',
  ['get', 'feature_type'],
  'PORT',
  '#f59e0b',
  'ROADSTEAD',
  '#fbbf24',
  'MARINA',
  '#34d399',
  '#94a3b8',
]

/**
 * Phase C12a SIPAM EEZ/territorial/contiguous/baseline zones. The source is
 * current-only and the layers stay hidden until the Morze toggle is opened.
 */
function maritimeZoneFillLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.maritimeZoneFill,
    type: 'fill',
    source: SOURCE_IDS.maritimeZones,
    'source-layer': 'maritime_zones',
    paint: {
      'fill-color': MARITIME_ZONE_COLOR,
      'fill-opacity': 0.1,
    },
  }
}

function maritimeZoneLineLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.maritimeZoneLines,
    type: 'line',
    source: SOURCE_IDS.maritimeZones,
    'source-layer': 'maritime_zones',
    paint: {
      'line-color': MARITIME_ZONE_COLOR,
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.8, 10, 2],
      'line-opacity': 0.9,
    },
  }
}

function maritimePortFillLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.maritimePortFill,
    type: 'fill',
    source: SOURCE_IDS.maritimePorts,
    'source-layer': 'maritime_ports',
    paint: {
      'fill-color': MARITIME_PORT_COLOR,
      'fill-opacity': 0.25,
    },
  }
}

function maritimePortLineLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.maritimePortLines,
    type: 'line',
    source: SOURCE_IDS.maritimePorts,
    'source-layer': 'maritime_ports',
    paint: {
      'line-color': MARITIME_PORT_COLOR,
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.8, 10, 1.6],
    },
  }
}

function maritimePortCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.maritimePortCircles,
    type: 'circle',
    source: SOURCE_IDS.maritimePorts,
    'source-layer': 'maritime_ports',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 2.5, 10, 5],
      'circle-color': MARITIME_PORT_COLOR,
      'circle-stroke-width': 1,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.9,
    },
  }
}

const FEATURE_AREA_FILTER: FilterSpecification = [
  'in',
  ['get', 'feature_type'],
  ['literal', ['RESTRICTED_ZONE', 'SAFETY_ZONE', 'WIND_FARM']],
]

function maritimeFeatureAreaFillLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.maritimeFeatureAreaFill,
    type: 'fill',
    source: SOURCE_IDS.maritimeFeatures,
    'source-layer': 'maritime_features',
    filter: FEATURE_AREA_FILTER,
    paint: {
      'fill-color': MARITIME_RESTRICTION_COLOR_EXPRESSION,
      'fill-opacity': 0.22,
    },
  }
}

function maritimeFeatureAreaLineLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.maritimeFeatureAreaLines,
    type: 'line',
    source: SOURCE_IDS.maritimeFeatures,
    'source-layer': 'maritime_features',
    filter: FEATURE_AREA_FILTER,
    paint: {
      'line-color': MARITIME_RESTRICTION_COLOR_EXPRESSION,
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.8, 10, 1.6],
      'line-opacity': 0.9,
    },
  }
}

function maritimeFeatureRouteLineLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.maritimeFeatureRouteLines,
    type: 'line',
    source: SOURCE_IDS.maritimeFeatures,
    'source-layer': 'maritime_features',
    filter: ['==', ['get', 'feature_type'], 'TRAFFIC_ROUTE'],
    paint: {
      'line-color': MARITIME_RESTRICTION_COLOR_EXPRESSION,
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.8, 10, 2],
      'line-opacity': 0.85,
    },
  }
}

function maritimeFeatureCableLineLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.maritimeFeatureCableLines,
    type: 'line',
    source: SOURCE_IDS.maritimeFeatures,
    'source-layer': 'maritime_features',
    filter: ['==', ['get', 'feature_type'], 'CABLE_PIPELINE'],
    paint: {
      'line-color': MARITIME_RESTRICTION_COLOR_EXPRESSION,
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.8, 10, 1.8],
      'line-dasharray': [2, 1.5],
    },
  }
}

function maritimeFeatureWreckCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.maritimeFeatureWreckCircles,
    type: 'circle',
    source: SOURCE_IDS.maritimeFeatures,
    'source-layer': 'maritime_features',
    filter: ['==', ['get', 'feature_type'], 'WRECK'],
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 2.5, 10, 5],
      'circle-color': MARITIME_RESTRICTION_COLOR_EXPRESSION,
      'circle-stroke-width': 1,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.9,
    },
  }
}

/** EMODnet DTM 2024 contours, coloured by depth interval. */
function bathymetryLineLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.bathymetryLines,
    type: 'line',
    source: SOURCE_IDS.bathymetry,
    'source-layer': 'bathymetry',
    paint: {
      'line-color': MARITIME_BATHYMETRY_COLOR_EXPRESSION,
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.6, 10, 1.4],
      'line-opacity': 0.85,
    },
  }
}

/** Modelled EUSeaMap polygons, coloured by EUNIS level 2. */
function seabedHabitatFillLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.seabedHabitatFill,
    type: 'fill',
    source: SOURCE_IDS.seabedHabitats,
    'source-layer': 'seabed_habitats',
    paint: {
      'fill-color': MARITIME_HABITAT_COLOR_EXPRESSION,
      'fill-opacity': 0.32,
    },
  }
}

function seabedHabitatLineLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.seabedHabitatLines,
    type: 'line',
    source: SOURCE_IDS.seabedHabitats,
    'source-layer': 'seabed_habitats',
    paint: {
      'line-color': MARITIME_HABITAT_COLOR_EXPRESSION,
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.4, 10, 1],
      'line-opacity': 0.75,
    },
  }
}

/** EMODnet Human Activities wind-farm areas and their status colours. */
function humanActivityAreaFillLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.humanActivityAreaFill,
    type: 'fill',
    source: SOURCE_IDS.humanActivities,
    'source-layer': 'human_activities',
    filter: ['==', ['get', 'feature_type'], 'WIND_FARM_AREA'],
    paint: {
      'fill-color': MARITIME_WIND_STATUS_COLOR_EXPRESSION,
      'fill-opacity': 0.28,
    },
  }
}

function humanActivityAreaLineLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.humanActivityAreaLines,
    type: 'line',
    source: SOURCE_IDS.humanActivities,
    'source-layer': 'human_activities',
    filter: ['==', ['get', 'feature_type'], 'WIND_FARM_AREA'],
    paint: {
      'line-color': MARITIME_WIND_STATUS_COLOR_EXPRESSION,
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.8, 10, 1.8],
    },
  }
}

function humanActivityPipelineLineLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.humanActivityPipelineLines,
    type: 'line',
    source: SOURCE_IDS.humanActivities,
    'source-layer': 'human_activities',
    filter: ['==', ['get', 'feature_type'], 'PIPELINE'],
    paint: {
      'line-color': '#eab308',
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.8, 10, 1.8],
      'line-dasharray': [3, 1.5],
    },
  }
}

function humanActivityPointCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.humanActivityPointCircles,
    type: 'circle',
    source: SOURCE_IDS.humanActivities,
    'source-layer': 'human_activities',
    filter: [
      'in',
      ['get', 'feature_type'],
      ['literal', ['WIND_FARM_POINT', 'PORT_POINT']],
    ],
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 2.5, 10, 5],
      'circle-color': [
        'match',
        ['get', 'feature_type'],
        'PORT_POINT',
        '#34d399',
        MARITIME_WIND_STATUS_COLOR_EXPRESSION,
      ],
      'circle-stroke-width': 1,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.9,
    },
  }
}

/**
 * Phase C13a RIPE Atlas probes. The tile is current-only, PL-only, and renders
 * every active status so the layer still shows probes after a disconnect; the
 * circle colour carries the status and the popup carries the approximate
 * location warning.
 */
function atlasProbeCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.atlasProbeCircles,
    type: 'circle',
    source: SOURCE_IDS.atlasProbes,
    'source-layer': 'atlas_probes',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 5.5, 12, 9],
      'circle-color': ATLAS_STATUS_COLOR_EXPRESSION,
      'circle-stroke-width': 1.5,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.95,
    },
  }
}

/**
 * Phase C14a OpenCelliD cells. The MVT endpoint only answers z >= 10, so the
 * layer is hidden below that zoom instead of drawing overzoomed low-zoom
 * markers. Colours follow the radio legend; the popup carries the estimated
 * position caveat and the CC BY-SA attribution.
 */
function cellSiteCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.cellSiteCircles,
    type: 'circle',
    source: SOURCE_IDS.cellSites,
    'source-layer': 'cell_sites',
    minzoom: CELLS_LAYER_MIN_ZOOM,
    paint: {
      'circle-radius': [
        'interpolate',
        ['linear'],
        ['zoom'],
        10,
        ['*', 3, CELL_RADIO_RADIUS_EXPRESSION],
        12,
        ['*', 5, CELL_RADIO_RADIUS_EXPRESSION],
        14,
        ['*', 7.5, CELL_RADIO_RADIUS_EXPRESSION],
      ] as unknown as ExpressionSpecification,
      'circle-color': CELL_RADIO_COLOR_EXPRESSION,
      'circle-stroke-width': 1.5,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.95,
    },
  }
}

/**
 * Phase C4b CelesTrak SGP4 positions. The layer is current-only and hidden
 * below zoom 4; the popup carries the prediction caveat and attribution.
 */
function satellitePositionCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.satellitePositionCircles,
    type: 'circle',
    source: SOURCE_IDS.satellitePositions,
    'source-layer': 'satellite_positions',
    minzoom: SATELLITE_POSITIONS_MIN_ZOOM,
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 2.5, 8, 4, 12, 6],
      'circle-color': '#f59e0b',
      'circle-stroke-width': 1.5,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.95,
    },
  }
}

function liveRepeaterCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.liveRepeaterCircles,
    type: 'circle',
    source: SOURCE_IDS.liveRepeaters,
    'source-layer': 'live_repeaters',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 5, 12, 8],
      'circle-color': LIVE_REPEATER_SOURCE_COLOR,
      'circle-stroke-width': 1,
      'circle-stroke-color': LIVE_REPEATER_STROKE_COLOR,
      'circle-opacity': LIVE_REPEATER_OPACITY,
    },
  }
}

function liveRepeaterLabelLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.liveRepeaterLabels,
    type: 'symbol',
    source: SOURCE_IDS.liveRepeaters,
    'source-layer': 'live_repeaters',
    minzoom: 10,
    layout: {
      'text-field': [
        'coalesce',
        ['get', 'callsign'],
        ['get', 'name'],
        '',
      ],
      'text-size': 11,
      'text-offset': [0, 1.2],
      'text-anchor': 'top',
      'text-allow-overlap': false,
    },
    paint: {
      'text-color': '#e2e8f0',
      'text-halo-color': '#020617',
      'text-halo-width': 1.5,
    },
  }
}

function liveSondeCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.liveSondeCircles,
    type: 'circle',
    source: SOURCE_IDS.liveSondes,
    'source-layer': 'live_sondes',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3.5, 8, 6, 12, 9],
      'circle-color': '#fbbf24',
      'circle-stroke-width': 1,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.92,
    },
  }
}

function liveSondeLabelLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.liveSondeLabels,
    type: 'symbol',
    source: SOURCE_IDS.liveSondes,
    'source-layer': 'live_sondes',
    minzoom: 8,
    layout: {
      'text-field': ['get', 'serial'],
      'text-size': 11,
      'text-offset': [0, 1.2],
      'text-anchor': 'top',
      'text-allow-overlap': false,
    },
    paint: {
      'text-color': '#fde68a',
      'text-halo-color': '#020617',
      'text-halo-width': 1.5,
    },
  }
}

/** Mesh source colours, distinct from the existing live palette. */
export const MESH_MESHTASTIC_COLOR = '#2dd4bf'
export const MESH_MESHCORE_COLOR = '#f472b6'

function liveAprsCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.liveAprsCircles,
    type: 'circle',
    source: SOURCE_IDS.liveAprs,
    'source-layer': 'live_aprs',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 2.5, 8, 4.5, 12, 7],
      'circle-color': APRS_PACKET_COLOR,
      'circle-stroke-width': 1,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.9,
    },
  }
}

function liveAprsLabelLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.liveAprsLabels,
    type: 'symbol',
    source: SOURCE_IDS.liveAprs,
    'source-layer': 'live_aprs',
    minzoom: 9,
    layout: {
      'text-field': ['coalesce', ['get', 'callsign'], ''],
      'text-size': 10,
      'text-offset': [0, 1.2],
      'text-anchor': 'top',
      'text-allow-overlap': false,
    },
    paint: {
      'text-color': '#dbeafe',
      'text-halo-color': '#020617',
      'text-halo-width': 1.5,
    },
  }
}

function meshNodeCircleLayer(
  id: string,
  source: 'MESHTASTIC' | 'MESHCORE',
  color: string,
): AddLayerObject {
  return {
    id,
    type: 'circle',
    source: SOURCE_IDS.meshNodes,
    'source-layer': 'mesh_nodes',
    filter: ['==', ['get', 'source'], source],
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 3, 2.5, 8, 5, 12, 8],
      'circle-color': color,
      'circle-opacity': [
        'interpolate',
        ['linear'],
        ['get', 'confidence'],
        0,
        0.3,
        1,
        0.95,
      ],
      'circle-stroke-width': 1,
      'circle-stroke-color': '#0f172a',
    },
  }
}

function meshNodeLabelLayer(
  id: string,
  source: 'MESHTASTIC' | 'MESHCORE',
  color: string,
): AddLayerObject {
  return {
    id,
    type: 'symbol',
    source: SOURCE_IDS.meshNodes,
    'source-layer': 'mesh_nodes',
    minzoom: 9,
    filter: ['==', ['get', 'source'], source],
    layout: {
      'text-field': [
        'coalesce',
        ['get', 'long_name'],
        ['get', 'short_name'],
        ['get', 'node_id'],
        '',
      ],
      'text-size': 11,
      'text-offset': [0, 1.2],
      'text-anchor': 'top',
      'text-allow-overlap': false,
    },
    paint: {
      'text-color': color,
      'text-halo-color': '#020617',
      'text-halo-width': 1.5,
    },
  }
}

function webSdrCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.webSdrCircles,
    type: 'circle',
    source: SOURCE_IDS.webSdrs,
    'source-layer': 'web_sdrs',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 5, 12, 8],
      'circle-color': '#34d399',
      'circle-stroke-width': 1,
      'circle-stroke-color': '#0f172a',
      'circle-opacity': 0.92,
    },
  }
}

function webSdrLabelLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.webSdrLabels,
    type: 'symbol',
    source: SOURCE_IDS.webSdrs,
    'source-layer': 'web_sdrs',
    minzoom: 9,
    layout: {
      'text-field': ['coalesce', ['get', 'name'], ''],
      'text-size': 11,
      'text-offset': [0, 1.2],
      'text-anchor': 'top',
      'text-allow-overlap': false,
    },
    paint: {
      'text-color': '#bbf7d0',
      'text-halo-color': '#020617',
      'text-halo-width': 1.5,
    },
  }
}

function sondeTrackLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.sondeTrackLine,
    type: 'line',
    source: OVERLAY_SOURCE_IDS.sondeTrack,
    layout: {
      'line-cap': 'round',
      'line-join': 'round',
    },
    paint: {
      'line-color': '#fbbf24',
      'line-width': 2,
      'line-opacity': 0.85,
    },
  }
}

function sondeHaloLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.sondeHalo,
    type: 'circle',
    source: OVERLAY_SOURCE_IDS.sondeTrack,
    filter: ['==', ['geometry-type'], 'Point'],
    paint: {
      'circle-radius': 11,
      'circle-color': '#fbbf24',
      'circle-opacity': 0.16,
      'circle-stroke-width': 2,
      'circle-stroke-color': '#fbbf24',
      'circle-stroke-opacity': 0.9,
    },
  }
}

function selectedHaloLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.selectedHalo,
    type: 'line',
    source: OVERLAY_SOURCE_IDS.selectedStation,
    paint: {
      'line-color': '#22d3ee',
      'line-width': 2,
      'line-opacity': 0.95,
    },
  }
}

function scanCircleLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.scanCircle,
    type: 'line',
    source: OVERLAY_SOURCE_IDS.scanArea,
    paint: {
      'line-color': '#fbbf24',
      'line-width': 1.5,
      'line-dasharray': [2, 1.5],
      'line-opacity': 0.9,
    },
  }
}

export function losLineLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.losLine,
    type: 'line',
    source: OVERLAY_SOURCE_IDS.losLine,
    paint: {
      'line-color': [
        'case',
        ['get', 'clear'],
        LOS_CLEAR_COLOR,
        LOS_BLOCKED_COLOR,
      ],
      'line-width': 3,
      'line-opacity': 0.95,
    },
  }
}

function losTargetLayer(): AddLayerObject {
  return {
    id: LAYER_IDS.losTarget,
    type: 'circle',
    source: OVERLAY_SOURCE_IDS.losLine,
    filter: ['==', ['geometry-type'], 'Point'],
    paint: {
      'circle-radius': 5,
      'circle-color': '#f8fafc',
      'circle-stroke-width': 2,
      'circle-stroke-color': '#0f172a',
    },
  }
}

/** The layer ids that belong to one MVT source, in render order. */
export function layersForTileLayer(
  layer: TileLayer | LiveTileLayer | CurrentTileLayer,
): string[] {
  switch (layer) {
    case 'stations':
      return [LAYER_IDS.stationCircles, LAYER_IDS.stationLabels]
    case 'links':
      return [LAYER_IDS.linkLines, LAYER_IDS.expiredLinkLines]
    case 'network_sites':
      return [LAYER_IDS.networkSiteCircles]
    case 'bts_sites':
      return [LAYER_IDS.btsSiteCircles, LAYER_IDS.btsSiteLabels]
    case 'external_sites':
      return [LAYER_IDS.externalSiteCircles]
    case 'osm':
      return [LAYER_IDS.osmSiteCircles]
    case 'broadband_sites':
      return [LAYER_IDS.broadbandSiteCircles]
    case 'airports':
      return [LAYER_IDS.airportCircles, LAYER_IDS.airportLabels]
    case 'navaids':
      return [LAYER_IDS.navaidCircles, LAYER_IDS.navaidLabels]
    case 'airspaces':
      return [
        LAYER_IDS.airspaceFill,
        LAYER_IDS.airspaceLines,
        LAYER_IDS.airspaceLabels,
      ]
    case 'lorawan_gateways':
      return [LAYER_IDS.lorawanGatewayClusters, LAYER_IDS.lorawanGatewayCircles]
    case 'air_quality':
      return [LAYER_IDS.airQualityCircles]
    case 'broadcast_sites':
      return [LAYER_IDS.broadcastSiteCircles]
    case 'broadcast_dvb_sites':
      return [LAYER_IDS.broadcastDvbSiteCircles]
    case 'amateur_nodes':
      return [LAYER_IDS.amateurNodeCircles]
    case 'maritime_zones':
      return [LAYER_IDS.maritimeZoneFill, LAYER_IDS.maritimeZoneLines]
    case 'maritime_ports':
      return [
        LAYER_IDS.maritimePortFill,
        LAYER_IDS.maritimePortLines,
        LAYER_IDS.maritimePortCircles,
      ]
    case 'maritime_features':
      return [
        LAYER_IDS.maritimeFeatureAreaFill,
        LAYER_IDS.maritimeFeatureAreaLines,
        LAYER_IDS.maritimeFeatureRouteLines,
        LAYER_IDS.maritimeFeatureCableLines,
        LAYER_IDS.maritimeFeatureWreckCircles,
      ]
    case 'bathymetry':
      return [LAYER_IDS.bathymetryLines]
    case 'seabed_habitats':
      return [LAYER_IDS.seabedHabitatFill, LAYER_IDS.seabedHabitatLines]
    case 'human_activities':
      return [
        LAYER_IDS.humanActivityAreaFill,
        LAYER_IDS.humanActivityAreaLines,
        LAYER_IDS.humanActivityPipelineLines,
        LAYER_IDS.humanActivityPointCircles,
      ]
    case 'atlas_probes':
      return [LAYER_IDS.atlasProbeCircles]
    case 'cell_sites':
      return [LAYER_IDS.cellSiteCircles]
    case 'satellite_positions':
      return [LAYER_IDS.satellitePositionCircles]
    case 'live_repeaters':
      return [LAYER_IDS.liveRepeaterCircles, LAYER_IDS.liveRepeaterLabels]
    case 'live_sondes':
      return [LAYER_IDS.liveSondeCircles, LAYER_IDS.liveSondeLabels]
    case 'live_aprs':
      return [LAYER_IDS.liveAprsCircles, LAYER_IDS.liveAprsLabels]
    case 'mesh_nodes':
      return [
        LAYER_IDS.meshNodeCirclesMeshtastic,
        LAYER_IDS.meshNodeCirclesMeshcore,
        LAYER_IDS.meshNodeLabelsMeshtastic,
        LAYER_IDS.meshNodeLabelsMeshcore,
      ]
    case 'web_sdrs':
      return [LAYER_IDS.webSdrCircles, LAYER_IDS.webSdrLabels]
  }
}

/** Add the layers for one MVT source. Used on first render and by the fallback. */
export function addLayerForTileLayer(
  map: MapLibreMap,
  layer: TileLayer | LiveTileLayer | CurrentTileLayer,
): void {
  switch (layer) {
    case 'stations':
      map.addLayer(stationCircleLayer())
      map.addLayer(stationLabelLayer())
      return
    case 'links':
      map.addLayer(linkLineLayer())
      map.addLayer(expiredLinkLineLayer())
      return
    case 'network_sites':
      map.addLayer(networkSiteLayer())
      return
    case 'bts_sites':
      map.addLayer(btsSiteCircleLayer())
      map.addLayer(btsSiteLabelLayer())
      return
    case 'external_sites':
      map.addLayer(externalSiteCircleLayer())
      return
    case 'osm':
      map.addLayer(osmSiteCircleLayer())
      return
    case 'broadband_sites':
      map.addLayer(broadbandSiteCircleLayer())
      return
    case 'airports':
      map.addLayer(airportCircleLayer())
      map.addLayer(airportLabelLayer())
      return
    case 'navaids':
      map.addLayer(navaidCircleLayer())
      map.addLayer(navaidLabelLayer())
      return
    case 'airspaces':
      map.addLayer(airspaceFillLayer())
      map.addLayer(airspaceLineLayer())
      map.addLayer(airspaceLabelLayer())
      return
    case 'lorawan_gateways':
      map.addLayer(lorawanGatewayClusterLayer())
      map.addLayer(lorawanGatewayCircleLayer())
      return
    case 'air_quality':
      map.addLayer(airQualityCircleLayer())
      return
    case 'broadcast_sites':
      map.addLayer(broadcastSiteCircleLayer())
      return
    case 'broadcast_dvb_sites':
      map.addLayer(broadcastDvbSiteCircleLayer())
      return
    case 'amateur_nodes':
      map.addLayer(amateurNodeCircleLayer())
      return
    case 'maritime_zones':
      map.addLayer(maritimeZoneFillLayer())
      map.addLayer(maritimeZoneLineLayer())
      return
    case 'maritime_ports':
      map.addLayer(maritimePortFillLayer())
      map.addLayer(maritimePortLineLayer())
      map.addLayer(maritimePortCircleLayer())
      return
    case 'maritime_features':
      map.addLayer(maritimeFeatureAreaFillLayer())
      map.addLayer(maritimeFeatureAreaLineLayer())
      map.addLayer(maritimeFeatureRouteLineLayer())
      map.addLayer(maritimeFeatureCableLineLayer())
      map.addLayer(maritimeFeatureWreckCircleLayer())
      return
    case 'bathymetry':
      map.addLayer(bathymetryLineLayer())
      return
    case 'seabed_habitats':
      map.addLayer(seabedHabitatFillLayer())
      map.addLayer(seabedHabitatLineLayer())
      return
    case 'human_activities':
      map.addLayer(humanActivityAreaFillLayer())
      map.addLayer(humanActivityAreaLineLayer())
      map.addLayer(humanActivityPipelineLineLayer())
      map.addLayer(humanActivityPointCircleLayer())
      return
    case 'atlas_probes':
      map.addLayer(atlasProbeCircleLayer())
      return
    case 'cell_sites':
      map.addLayer(cellSiteCircleLayer())
      return
    case 'satellite_positions':
      map.addLayer(satellitePositionCircleLayer())
      return
    case 'live_repeaters':
      map.addLayer(liveRepeaterCircleLayer())
      map.addLayer(liveRepeaterLabelLayer())
      return
    case 'live_sondes':
      map.addLayer(liveSondeCircleLayer())
      map.addLayer(liveSondeLabelLayer())
      return
    case 'live_aprs':
      map.addLayer(liveAprsCircleLayer())
      map.addLayer(liveAprsLabelLayer())
      return
    case 'mesh_nodes':
      map.addLayer(
        meshNodeCircleLayer(
          LAYER_IDS.meshNodeCirclesMeshtastic,
          'MESHTASTIC',
          MESH_MESHTASTIC_COLOR,
        ),
      )
      map.addLayer(
        meshNodeCircleLayer(
          LAYER_IDS.meshNodeCirclesMeshcore,
          'MESHCORE',
          MESH_MESHCORE_COLOR,
        ),
      )
      map.addLayer(
        meshNodeLabelLayer(
          LAYER_IDS.meshNodeLabelsMeshtastic,
          'MESHTASTIC',
          MESH_MESHTASTIC_COLOR,
        ),
      )
      map.addLayer(
        meshNodeLabelLayer(
          LAYER_IDS.meshNodeLabelsMeshcore,
          'MESHCORE',
          MESH_MESHCORE_COLOR,
        ),
      )
      return
    case 'web_sdrs':
      map.addLayer(webSdrCircleLayer())
      map.addLayer(webSdrLabelLayer())
      return
  }
}

function addOverlaySources(map: MapLibreMap): void {
  map.addSource(OVERLAY_SOURCE_IDS.selectedStation, {
    type: 'geojson',
    data: emptyFeatureCollection(),
  })
  map.addSource(OVERLAY_SOURCE_IDS.scanArea, {
    type: 'geojson',
    data: emptyFeatureCollection(),
  })
  map.addSource(OVERLAY_SOURCE_IDS.losLine, {
    type: 'geojson',
    data: emptyFeatureCollection(),
  })
  map.addSource(OVERLAY_SOURCE_IDS.sondeTrack, {
    type: 'geojson',
    data: emptyFeatureCollection(),
  })
  map.addSource(OVERLAY_SOURCE_IDS.drapHaf, {
    type: 'geojson',
    data: emptyFeatureCollection(),
  })
}

/**
 * Add every data and overlay layer. The order keeps the selected halo and the
 * scan circle beneath the stations and the LOS line above them.
 */
export function addLayers(map: MapLibreMap): void {
  addOverlaySources(map)
  map.addLayer(selectedHaloLayer())
  map.addLayer(scanCircleLayer())
  addLayerForTileLayer(map, 'links')
  addLayerForTileLayer(map, 'network_sites')
  addLayerForTileLayer(map, 'bts_sites')
  addLayerForTileLayer(map, 'external_sites')
  addLayerForTileLayer(map, 'osm')
  addLayerForTileLayer(map, 'broadband_sites')
  addLayerForTileLayer(map, 'airspaces')
  map.addLayer(drapHafLayer())
  addLayerForTileLayer(map, 'lorawan_gateways')
  addLayerForTileLayer(map, 'airports')
  addLayerForTileLayer(map, 'navaids')
  addLayerForTileLayer(map, 'air_quality')
  addLayerForTileLayer(map, 'broadcast_sites')
  addLayerForTileLayer(map, 'broadcast_dvb_sites')
  addLayerForTileLayer(map, 'amateur_nodes')
  addLayerForTileLayer(map, 'maritime_zones')
  addLayerForTileLayer(map, 'maritime_ports')
  addLayerForTileLayer(map, 'maritime_features')
  addLayerForTileLayer(map, 'bathymetry')
  addLayerForTileLayer(map, 'seabed_habitats')
  addLayerForTileLayer(map, 'human_activities')
  addLayerForTileLayer(map, 'atlas_probes')
  addLayerForTileLayer(map, 'cell_sites')
  addLayerForTileLayer(map, 'satellite_positions')
  addLayerForTileLayer(map, 'stations')
  addLayerForTileLayer(map, 'live_repeaters')
  addLayerForTileLayer(map, 'live_aprs')
  addLayerForTileLayer(map, 'mesh_nodes')
  map.addLayer(sondeTrackLayer())
  map.addLayer(sondeHaloLayer())
  addLayerForTileLayer(map, 'live_sondes')
  addLayerForTileLayer(map, 'web_sdrs')
  map.addLayer(losLineLayer())
  map.addLayer(losTargetLayer())
}

/**
 * Re-establish `LAYER_ORDER` after a source fallback appended layers at the
 * top of the style. Moving bottom-to-top leaves every layer in its original
 * place relative to the overlays.
 */
export function restoreLayerOrder(map: MapLibreMap): void {
  for (const layerId of LAYER_ORDER) {
    if (map.getLayer(layerId)) {
      map.moveLayer(layerId)
    }
  }
}

/** Build a station filter from the kind/status/source selections. */
export function stationFilterExpression(
  filters: MapFilters,
): FilterSpecification | null {
  const clauses: FilterSpecification[] = []

  if (filters.kinds.length > 0) {
    clauses.push(['in', ['get', 'station_kind'], ['literal', filters.kinds]])
  }
  if (filters.statuses.length > 0) {
    clauses.push(['in', ['get', 'status'], ['literal', filters.statuses]])
  }
  if (filters.sourceTypes.length > 0) {
    clauses.push(['in', ['get', 'source_type'], ['literal', filters.sourceTypes]])
  }

  if (clauses.length === 0) {
    return null
  }

  return ['all', ...clauses] as FilterSpecification
}

function linkFilterExpression(
  statuses: string[],
  expired: boolean,
): FilterSpecification {
  const clauses: FilterSpecification[] = []

  if (statuses.length > 0) {
    clauses.push(['in', ['get', 'status'], ['literal', statuses]])
  }
  clauses.push([
    expired ? '==' : '!=',
    ['get', 'status'],
    'EXPIRED',
  ] as FilterSpecification)

  return clauses.length === 1
    ? clauses[0]
    : (['all', ...clauses] as FilterSpecification)
}

/** Apply the station and link filters with `setFilter`, without a React render. */
export function applyFilters(map: MapLibreMap, filters: MapFilters): void {
  const stationExpression = stationFilterExpression(filters)
  map.setFilter(LAYER_IDS.stationCircles, stationExpression)
  map.setFilter(LAYER_IDS.stationLabels, stationExpression)
  map.setFilter(
    LAYER_IDS.linkLines,
    linkFilterExpression(filters.statuses, false),
  )
  map.setFilter(
    LAYER_IDS.expiredLinkLines,
    linkFilterExpression(filters.statuses, true),
  )
}

function setLayerVisibility(
  map: MapLibreMap,
  layerId: string,
  visible: boolean,
): void {
  map.setLayoutProperty(layerId, 'visibility', visible ? 'visible' : 'none')
}

/**
 * Show or hide layers from the layer toggles. Live and static open-data layers
 * never appear in historical mode: they describe current state, not the
 * selected snapshot.
 */
export function applyVisibility(
  map: MapLibreMap,
  filters: MapFilters,
  asOf: string | null,
): void {
  setLayerVisibility(map, LAYER_IDS.stationCircles, filters.showStations)
  setLayerVisibility(
    map,
    LAYER_IDS.stationLabels,
    filters.showStations && filters.showLabels,
  )
  setLayerVisibility(map, LAYER_IDS.linkLines, filters.showLinks)
  setLayerVisibility(map, LAYER_IDS.expiredLinkLines, filters.showLinks)
  setLayerVisibility(
    map,
    LAYER_IDS.networkSiteCircles,
    filters.showNetworkSites,
  )

  const currentVisible = asOf === null
  const btsSitesVisible = currentVisible && filters.showBtsSites
  setLayerVisibility(map, LAYER_IDS.btsSiteCircles, btsSitesVisible)
  setLayerVisibility(
    map,
    LAYER_IDS.btsSiteLabels,
    btsSitesVisible && filters.showLabels,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.externalSiteCircles,
    currentVisible && filters.showHotspots,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.osmSiteCircles,
    currentVisible && filters.showOsm,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.broadbandSiteCircles,
    currentVisible && filters.showBroadband,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.airportCircles,
    currentVisible && filters.showAirports,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.airportLabels,
    currentVisible && filters.showAirports && filters.showLabels,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.navaidCircles,
    currentVisible && filters.showNavaids,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.navaidLabels,
    currentVisible && filters.showNavaids && filters.showLabels,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.airspaceFill,
    currentVisible && filters.showAirspaces,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.airspaceLines,
    currentVisible && filters.showAirspaces,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.airspaceLabels,
    currentVisible && filters.showAirspaces && filters.showLabels,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.lorawanGatewayClusters,
    currentVisible && filters.showLorawanGateways,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.lorawanGatewayCircles,
    currentVisible && filters.showLorawanGateways,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.airQualityCircles,
    currentVisible && filters.showAirQuality,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.broadcastSiteCircles,
    currentVisible && filters.showBroadcastSites,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.broadcastDvbSiteCircles,
    currentVisible && filters.showBroadcastDvbSites,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.amateurNodeCircles,
    currentVisible && filters.showAmateurNodes,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.maritimeZoneFill,
    currentVisible && filters.showMaritimeZones,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.maritimeZoneLines,
    currentVisible && filters.showMaritimeZones,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.maritimePortFill,
    currentVisible && filters.showMaritimePorts,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.maritimePortLines,
    currentVisible && filters.showMaritimePorts,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.maritimePortCircles,
    currentVisible && filters.showMaritimePorts,
  )
  for (const layerId of [
    LAYER_IDS.maritimeFeatureAreaFill,
    LAYER_IDS.maritimeFeatureAreaLines,
    LAYER_IDS.maritimeFeatureRouteLines,
    LAYER_IDS.maritimeFeatureCableLines,
    LAYER_IDS.maritimeFeatureWreckCircles,
  ]) {
    setLayerVisibility(
      map,
      layerId,
      currentVisible && filters.showMaritimeFeatures,
    )
  }
  setLayerVisibility(
    map,
    LAYER_IDS.bathymetryLines,
    currentVisible && filters.showMaritimeBathymetry,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.seabedHabitatFill,
    currentVisible && filters.showSeabedHabitats,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.seabedHabitatLines,
    currentVisible && filters.showSeabedHabitats,
  )
  for (const layerId of [
    LAYER_IDS.humanActivityAreaFill,
    LAYER_IDS.humanActivityAreaLines,
    LAYER_IDS.humanActivityPipelineLines,
    LAYER_IDS.humanActivityPointCircles,
  ]) {
    setLayerVisibility(
      map,
      layerId,
      currentVisible && filters.showHumanActivities,
    )
  }
  setLayerVisibility(
    map,
    LAYER_IDS.atlasProbeCircles,
    currentVisible && filters.showAtlasProbes,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.cellSiteCircles,
    currentVisible && filters.showCellSites,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.satellitePositionCircles,
    currentVisible && filters.showSatellitePositions,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.drapHaf,
    currentVisible && filters.showDrapHaf,
  )

  const liveVisible = asOf === null
  const repeatersVisible = liveVisible && filters.showLiveRepeaters
  const sondesVisible = liveVisible && filters.showSondes
  const aprsVisible = liveVisible && filters.showAprs
  const webSdrsVisible = liveVisible && filters.showWebSdrs
  const meshVisible = liveVisible && filters.showMesh
  const meshtasticVisible = meshVisible && filters.showMeshtastic
  const meshcoreVisible = meshVisible && filters.showMeshcore

  setLayerVisibility(map, LAYER_IDS.liveRepeaterCircles, repeatersVisible)
  setLayerVisibility(
    map,
    LAYER_IDS.liveRepeaterLabels,
    repeatersVisible && filters.showLabels,
  )
  setLayerVisibility(map, LAYER_IDS.liveAprsCircles, aprsVisible)
  setLayerVisibility(
    map,
    LAYER_IDS.liveAprsLabels,
    aprsVisible && filters.showLabels,
  )
  setLayerVisibility(map, LAYER_IDS.liveSondeCircles, sondesVisible)
  setLayerVisibility(
    map,
    LAYER_IDS.liveSondeLabels,
    sondesVisible && filters.showLabels,
  )
  setLayerVisibility(map, LAYER_IDS.meshNodeCirclesMeshtastic, meshtasticVisible)
  setLayerVisibility(
    map,
    LAYER_IDS.meshNodeLabelsMeshtastic,
    meshtasticVisible && filters.showLabels,
  )
  setLayerVisibility(map, LAYER_IDS.meshNodeCirclesMeshcore, meshcoreVisible)
  setLayerVisibility(
    map,
    LAYER_IDS.meshNodeLabelsMeshcore,
    meshcoreVisible && filters.showLabels,
  )
  setLayerVisibility(map, LAYER_IDS.sondeTrackLine, sondesVisible)
  setLayerVisibility(map, LAYER_IDS.sondeHalo, sondesVisible)
  setLayerVisibility(map, LAYER_IDS.webSdrCircles, webSdrsVisible)
  setLayerVisibility(
    map,
    LAYER_IDS.webSdrLabels,
    webSdrsVisible && filters.showLabels,
  )
}
