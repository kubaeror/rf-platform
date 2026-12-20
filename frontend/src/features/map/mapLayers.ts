import type {
  Feature,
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
import {
  CELL_RADIO_RADIUS_EXPRESSION,
  CELLS_LAYER_MIN_ZOOM,
} from '@/features/cells/cells'
import { SATELLITE_POSITIONS_MIN_ZOOM } from '@/features/satellites/satellitePositions'
import {
  DRAP_LAYER_ID,
  DRAP_SOURCE_ID,
} from '@/features/propagation/drapLayer'
import type { LosLine, MapFilters } from './mapUiState'
import type { SondePosition, StationDetail } from '@/types/api'

import {
  BTS_SITES_LABEL_MIN_ZOOM,
  BTS_SITES_LAYER_MIN_ZOOM,
  MAP_TEXT_FONT,
  SOURCE_IDS,
} from './mapConfig'
import {
  BTS_CLUSTERS_LAYER_MAX_ZOOM,
  BTS_CLUSTERS_MAX_ZOOM,
  BTS_CLUSTERS_MIN_ZOOM,
} from './btsDensity'
import { getMapPalette, type MapPalette } from './mapPalette'
import type { MaidenheadGrid } from './maidenheadGrid'
import {
  DEFAULT_COVERAGE_METRIC,
  NETWORK_ASN_PRESENCE_MIN_ZOOM,
  NETWORK_CITIES_MIN_ZOOM,
  NETWORK_CITY_BOUNDARIES_MIN_ZOOM,
  NETWORK_CITY_LABELS_MIN_ZOOM,
  NETWORK_CITY_MAX_RADIUS,
  NETWORK_CITY_MIN_RADIUS,
  NETWORK_COVERAGE_MIN_ZOOM,
  NETWORK_FACILITIES_MIN_ZOOM,
  NETWORK_FACILITY_MAX_RADIUS,
  NETWORK_FACILITY_MIN_RADIUS,
  NETWORK_IXP_RADIUS,
  NETWORK_IXPS_MIN_ZOOM,
  NETWORK_OUTAGE_EVENTS_MIN_ZOOM,
  NETWORK_PERFORMANCE_MIN_ZOOM,
  coverageMetricProperty,
  type CoverageMetric,
} from './networkLayers'
import {
  NETWORK_LANDING_POINTS_MIN_ZOOM,
  NETWORK_ROUTES_MIN_ZOOM,
} from './routeLayers'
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
  networkCityCircles: 'network-cities-circles',
  networkCityLabels: 'network-cities-labels',
  networkCityBoundaryFill: 'network-city-boundaries-fill',
  networkCityBoundaryLines: 'network-city-boundaries-lines',
  networkFacilityCircles: 'network-facilities-circles',
  networkIxpCircles: 'network-ixps-circles',
  fiberRouteLines: 'fiber-routes-lines',
  fiberRouteApproxLines: 'fiber-routes-approx-lines',
  submarineCableLines: 'submarine-cables-lines',
  submarineCableApproxLines: 'submarine-cables-approx-lines',
  submarineLandingCircles: 'submarine-landings-circles',
  networkPerformanceDeclared: 'network-performance-declared',
  networkPerformanceMeasured: 'network-performance-measured',
  networkCoverageFill: 'network-coverage-fill',
  networkAsnPresenceCircles: 'network-asn-presence-circles',
  networkOutageEventsCircles: 'network-outage-events-circles',
  pathHighlightLines: 'path-highlight-lines',
  pathHighlightApproxLines: 'path-highlight-approx-lines',
  pathHighlightEndpoints: 'path-highlight-endpoints',
  cellSiteCircles: 'cell-sites-circles',
  btsSiteCircles: 'bts-sites-circles',
  btsSiteLabels: 'bts-sites-labels',
  btsClusterCircles: 'bts-clusters-circles',
  btsClusterLabels: 'bts-clusters-labels',
  btsHeatmap: 'bts-heatmap',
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
  measureLine: 'measure-line',
  measureCircle: 'measure-circle',
  measurePoints: 'measure-points',
  maidenheadGridLines: 'maidenhead-grid-lines',
  maidenheadGridLabels: 'maidenhead-grid-labels',
} as const

/** GeoJSON source identifiers for the client-side overlays. */
export const OVERLAY_SOURCE_IDS = {
  selectedStation: 'selected-station',
  scanArea: 'scan-area',
  losLine: 'los-line',
  sondeTrack: 'sonde-track',
  drapHaf: DRAP_SOURCE_ID,
  measureLine: 'measure-line',
  measureCircle: 'measure-circle',
  measurePoints: 'measure-points',
  maidenheadGrid: 'maidenhead-grid',
  pathHighlight: 'path-highlight',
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
  LAYER_IDS.btsHeatmap,
  LAYER_IDS.btsSiteCircles,
  LAYER_IDS.btsSiteLabels,
  LAYER_IDS.btsClusterCircles,
  LAYER_IDS.btsClusterLabels,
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
  LAYER_IDS.networkCityBoundaryFill,
  LAYER_IDS.networkCityBoundaryLines,
  LAYER_IDS.networkCoverageFill,
  LAYER_IDS.fiberRouteLines,
  LAYER_IDS.fiberRouteApproxLines,
  LAYER_IDS.submarineCableLines,
  LAYER_IDS.submarineCableApproxLines,
  LAYER_IDS.networkCityCircles,
  LAYER_IDS.networkCityLabels,
  LAYER_IDS.submarineLandingCircles,
  LAYER_IDS.networkFacilityCircles,
  LAYER_IDS.networkIxpCircles,
  LAYER_IDS.networkPerformanceDeclared,
  LAYER_IDS.networkPerformanceMeasured,
  LAYER_IDS.networkAsnPresenceCircles,
  LAYER_IDS.networkOutageEventsCircles,
  LAYER_IDS.pathHighlightLines,
  LAYER_IDS.pathHighlightApproxLines,
  LAYER_IDS.pathHighlightEndpoints,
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

const LIGHT_PALETTE = getMapPalette('light')

/** The LOS line colours shared by the line and target layers. */
export const LOS_CLEAR_COLOR = LIGHT_PALETTE.overlay.losClear
export const LOS_BLOCKED_COLOR = LIGHT_PALETTE.overlay.losBlocked

// Amber/orange and violet keep the open-data layers distinct from the green
// stations, blue links, purple BTS and cyan/amber live layers.
export const HOTSPOT_COLOR = LIGHT_PALETTE.hotspot
export const BROADBAND_COLOR = LIGHT_PALETTE.broadband
export const OSM_OTHER_COLOR = LIGHT_PALETTE.osmOther
export const AIRPORT_COLOR = LIGHT_PALETTE.airport
export const NAVAID_COLOR = LIGHT_PALETTE.navaid
export const AIRSPACE_FILL_COLOR = LIGHT_PALETTE.airspaceFill

/**
 * Unified BTS match-state palette. The legend/title carries the OpenCelliD
 * attribution; the layer itself is current-only and server-gated below z10.
 */
export const BTS_MATCH_STATE_COLORS = {
  MATCHED: LIGHT_PALETTE.btsMatch.matched,
  UKE_ONLY: LIGHT_PALETTE.btsMatch.ukeOnly,
  OPENCELLID_ONLY: LIGHT_PALETTE.btsMatch.opencellidOnly,
  AMBIGUOUS: LIGHT_PALETTE.btsMatch.ambiguous,
} as const

function btsMatchStateColor(palette: MapPalette): ExpressionSpecification {
  return [
    'match',
    ['get', 'match_state'],
    'MATCHED',
    palette.btsMatch.matched,
    'UKE_ONLY',
    palette.btsMatch.ukeOnly,
    'OPENCELLID_ONLY',
    palette.btsMatch.opencellidOnly,
    'AMBIGUOUS',
    palette.btsMatch.ambiguous,
    palette.btsMatch.unknown,
  ]
}

export const BTS_MATCH_STATE_COLOR = btsMatchStateColor(LIGHT_PALETTE)

/** Packet Broker gateway state colours: green online, grey offline, blue unknown. */
export const LORAWAN_ONLINE_COLOR = LIGHT_PALETTE.lorawan.online
export const LORAWAN_OFFLINE_COLOR = LIGHT_PALETTE.lorawan.offline
export const LORAWAN_UNKNOWN_COLOR = LIGHT_PALETTE.lorawan.unknown

function lorawanStatusColor(palette: MapPalette): ExpressionSpecification {
  return [
    'case',
    ['==', ['get', 'online'], true],
    palette.lorawan.online,
    ['==', ['get', 'online'], false],
    palette.lorawan.offline,
    palette.lorawan.unknown,
  ]
}

export const LORAWAN_STATUS_COLOR = lorawanStatusColor(LIGHT_PALETTE)

/** Airports are coloured by type; closed fields stay muted. */
function airportTypeColor(palette: MapPalette): ExpressionSpecification {
  return [
    'match',
    ['get', 'airport_type'],
    'large_airport',
    palette.airportTypes.large,
    'medium_airport',
    palette.airportTypes.medium,
    'heliport',
    palette.airportTypes.heliport,
    'seaplane_base',
    palette.airportTypes.seaplane,
    'closed_airport',
    palette.airportTypes.closed,
    palette.airport,
  ]
}

export const AIRPORT_TYPE_COLOR = airportTypeColor(LIGHT_PALETTE)

/** Navaids are coloured by type, not by identifier (identifiers repeat). */
function navaidTypeColor(palette: MapPalette): ExpressionSpecification {
  return [
    'match',
    ['get', 'navaid_type'],
    'VOR',
    palette.navaidTypes.vor,
    'VOR-DME',
    palette.navaidTypes.vor,
    'DVOR',
    palette.navaidTypes.vor,
    'DVOR-DME',
    palette.navaidTypes.vor,
    'NDB',
    palette.navaidTypes.ndb,
    'DME',
    palette.navaidTypes.dme,
    'TACAN',
    palette.navaidTypes.dme,
    palette.navaidTypes.fallback,
  ]
}

export const NAVAID_TYPE_COLOR = navaidTypeColor(LIGHT_PALETTE)

/** Airspace types the C3 map makes prominent; other types stay neutral. */
function airspaceTypeColor(palette: MapPalette): ExpressionSpecification {
  return [
    'match',
    ['get', 'airspace_type'],
    'CTR',
    palette.airspaceTypes.ctr,
    'TMA',
    palette.airspaceTypes.tma,
    'ATZ',
    palette.airspaceTypes.atz,
    'RMZ',
    palette.airspaceTypes.rmz,
    'TRA',
    palette.airspaceTypes.tra,
    'TSA',
    palette.airspaceTypes.tsa,
    palette.airspaceTypes.fallback,
  ]
}

export const AIRSPACE_TYPE_COLOR = airspaceTypeColor(LIGHT_PALETTE)

/** OSM sites are coloured by their external-site category. */
function osmSiteCategoryColor(palette: MapPalette): ExpressionSpecification {
  return [
    'match',
    ['get', 'category'],
    'TOWER',
    palette.osmCategory.tower,
    'ANTENNA',
    palette.osmCategory.antenna,
    'BTS',
    palette.osmCategory.bts,
    'REPEATER',
    palette.osmCategory.repeater,
    palette.osmCategory.fallback,
  ]
}

export const OSM_SITE_CATEGORY_COLOR = osmSiteCategoryColor(LIGHT_PALETTE)

function stationStatusColor(palette: MapPalette): ExpressionSpecification {
  return [
    'match',
    ['get', 'status'],
    'ACTIVE',
    palette.stationStatus.active,
    'EXPIRED',
    palette.stationStatus.expired,
    'CONFIRMED_DEAD',
    palette.stationStatus.confirmedDead,
    palette.stationStatus.unknown,
  ]
}

function linkStatusColor(palette: MapPalette): ExpressionSpecification {
  return [
    'match',
    ['get', 'status'],
    'ACTIVE',
    palette.linkStatus.active,
    'EXPIRED',
    palette.linkStatus.expired,
    'CONFIRMED_DEAD',
    palette.linkStatus.confirmedDead,
    palette.linkStatus.unknown,
  ]
}

function liveRepeaterSourceColor(
  palette: MapPalette,
): ExpressionSpecification {
  return [
    'match',
    ['get', 'source_type'],
    'BRANDMEISTER',
    palette.liveRepeaterSource.brandmeister,
    'FM_POLAND',
    palette.liveRepeaterSource.fmPoland,
    palette.liveRepeaterSource.fallback,
  ]
}

const LIVE_REPEATER_OPACITY: ExpressionSpecification = [
  'case',
  ['==', ['get', 'status'], 'ONLINE'],
  0.92,
  0.45,
]

function aprsPacketColor(palette: MapPalette): ExpressionSpecification {
  return [
    'match',
    ['get', 'packet_type'],
    'WEATHER',
    palette.aprsPacket.weather,
    'TELEMETRY',
    palette.aprsPacket.telemetry,
    'STATUS',
    palette.aprsPacket.status,
    palette.aprsPacket.fallback,
  ]
}

function liveRepeaterStrokeColor(
  palette: MapPalette,
): ExpressionSpecification {
  return [
    'match',
    ['get', 'status'],
    'ONLINE',
    palette.liveRepeaterStroke.online,
    palette.liveRepeaterStroke.offline,
  ]
}

function dabScopeColor(palette: MapPalette): ExpressionSpecification {
  const networkTokenCase = (token: string): unknown[] => [
    'in',
    token,
    ['upcase', ['coalesce', ['get', 'network'], '']],
  ]

  return [
    'case',
    [
      'any',
      networkTokenCase('MUXR-EXP'),
      networkTokenCase('EKSPERYM'),
    ],
    palette.dabScope.experimental,
    networkTokenCase('MUXR3'),
    palette.dabScope.national,
    networkTokenCase('MUXRL'),
    palette.dabScope.local,
    networkTokenCase('REGIONAL'),
    palette.dabScope.regional,
    palette.dabScope.unknown,
  ] as unknown as ExpressionSpecification
}

function dvbScopeColor(palette: MapPalette): ExpressionSpecification {
  const networkContains = (token: string): unknown[] => [
    'in',
    token,
    ['upcase', ['coalesce', ['get', 'network'], '']],
  ]

  return [
    'case',
    networkContains('EKSPERYMENT'),
    palette.dvbScope.experimental,
    networkContains('MUX LITWA'),
    palette.dvbScope.crossBorder,
    networkContains('MUXL'),
    palette.dvbScope.local,
    networkContains('MUX'),
    palette.dvbScope.national,
    palette.dvbScope.unknown,
  ] as unknown as ExpressionSpecification
}

function amateurStatusColor(palette: MapPalette): ExpressionSpecification {
  return [
    'match',
    ['get', 'status'],
    'on_air',
    palette.amateurStatus.onAir,
    'off_air',
    palette.amateurStatus.offAir,
    'testing',
    palette.amateurStatus.testing,
    'building',
    palette.amateurStatus.building,
    'planned',
    palette.amateurStatus.planned,
    palette.amateurStatus.unknown,
  ]
}

function atlasStatusColor(palette: MapPalette): ExpressionSpecification {
  return [
    'match',
    ['downcase', ['coalesce', ['get', 'status'], '']],
    'connected',
    palette.atlasStatus.connected,
    'disconnected',
    palette.atlasStatus.disconnected,
    'abandoned',
    palette.atlasStatus.abandoned,
    'never connected',
    palette.atlasStatus.neverConnected,
    'written off',
    palette.atlasStatus.writtenOff,
    palette.atlasStatus.other,
  ] as unknown as ExpressionSpecification
}

function airQualityColor(palette: MapPalette): ExpressionSpecification {
  const [c0, c1, c2, c3, c4, c5] = palette.airQuality.colors

  return [
    'match',
    ['get', 'aqi'],
    0,
    c0,
    1,
    c1,
    2,
    c2,
    3,
    c3,
    4,
    c4,
    5,
    c5,
    palette.airQuality.missing,
  ]
}

function cellRadioColor(palette: MapPalette): ExpressionSpecification {
  return [
    'match',
    ['get', 'radio'],
    'GSM',
    palette.cellRadio.GSM,
    'UMTS',
    palette.cellRadio.UMTS,
    'LTE',
    palette.cellRadio.LTE,
    'NR',
    palette.cellRadio.NR,
    'CDMA',
    palette.cellRadio.CDMA,
    palette.cellRadio.other,
  ]
}

function maritimeZoneColor(palette: MapPalette): ExpressionSpecification {
  return [
    'match',
    ['get', 'feature_type'],
    'EEZ',
    palette.maritime.zones.eez,
    'TERRITORIAL_SEA',
    palette.maritime.zones.territorialSea,
    'CONTIGUOUS_ZONE',
    palette.maritime.zones.contiguousZone,
    'BASELINE',
    palette.maritime.zones.baseline,
    palette.maritime.zones.fallback,
  ]
}

function maritimePortColor(palette: MapPalette): ExpressionSpecification {
  return [
    'match',
    ['get', 'feature_type'],
    'PORT',
    palette.maritime.ports.port,
    'ROADSTEAD',
    palette.maritime.ports.roadstead,
    'MARINA',
    palette.maritime.ports.marina,
    palette.maritime.ports.fallback,
  ]
}

function maritimeRestrictionColor(
  palette: MapPalette,
): ExpressionSpecification {
  const restrictions = palette.maritime.restrictions
  return [
    'match',
    ['get', 'feature_type'],
    'RESTRICTED_ZONE',
    restrictions.RESTRICTED_ZONE,
    'SAFETY_ZONE',
    restrictions.SAFETY_ZONE,
    'TRAFFIC_ROUTE',
    restrictions.TRAFFIC_ROUTE,
    'WRECK',
    restrictions.WRECK,
    'CABLE_PIPELINE',
    restrictions.CABLE_PIPELINE,
    'WIND_FARM',
    restrictions.WIND_FARM,
    restrictions.fallback,
  ]
}

function maritimeBathymetryColor(
  palette: MapPalette,
): ExpressionSpecification {
  return [
    'step',
    ['coalesce', ['get', 'elevation_m'], 0],
    palette.maritime.depth['100+'],
    -100,
    palette.maritime.depth['50-100'],
    -50,
    palette.maritime.depth['20-50'],
    -20,
    palette.maritime.depth['0-20'],
  ]
}

function maritimeHabitatColor(palette: MapPalette): ExpressionSpecification {
  const entries = Object.entries(palette.maritime.habitats)

  return [
    'case',
    ...entries.flatMap(([code, color]) => [
      [
        '==',
        ['index-of', code, ['coalesce', ['get', 'eunis_level2'], '']],
        0,
      ],
      color,
    ]),
    palette.maritime.habitatUnknown,
  ] as unknown as ExpressionSpecification
}

function maritimeWindStatusColor(
  palette: MapPalette,
): ExpressionSpecification {
  const status = palette.maritime.windStatus
  return [
    'match',
    ['get', 'status'],
    'Operational',
    status.Operational,
    'Construction',
    status.Construction,
    'Planned',
    status.Planned,
    'Approved',
    status.Approved,
    status.fallback,
  ]
}

function drapHafColor(palette: MapPalette): ExpressionSpecification {
  return [
    'step',
    ['get', 'haf_mhz'],
    palette.drap.transparent,
    3,
    palette.drap.yellow,
    5,
    palette.drap.orange,
    7,
    palette.drap.red,
    10,
    palette.drap.magenta,
    15,
    palette.drap.purple,
  ]
}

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

/** GeoJSON source data for the client-side Maidenhead overlay. */
export function maidenheadGridSourceData(
  grid: MaidenheadGrid,
): FeatureCollection {
  const labelFeatures: Feature<Point>[] = grid.cells.map((cell) => ({
    type: 'Feature',
    properties: { label: cell.label, id: cell.id },
    geometry: {
      type: 'Point',
      coordinates: cell.labelAt,
    },
  }))

  return {
    type: 'FeatureCollection',
    features: [...grid.lineFeatures, ...labelFeatures],
  }
}

export function maidenheadGridLineLayer(
  palette: MapPalette = LIGHT_PALETTE,
): AddLayerObject {
  return {
    id: LAYER_IDS.maidenheadGridLines,
    type: 'line',
    source: OVERLAY_SOURCE_IDS.maidenheadGrid,
    filter: ['==', ['geometry-type'], 'LineString'],
    paint: {
      'line-color': palette.maidenheadGrid.line,
      'line-width': 1,
      'line-opacity': 0.55,
    },
  }
}

export function maidenheadGridLabelLayer(
  palette: MapPalette = LIGHT_PALETTE,
): AddLayerObject {
  return {
    id: LAYER_IDS.maidenheadGridLabels,
    type: 'symbol',
    source: OVERLAY_SOURCE_IDS.maidenheadGrid,
    filter: ['==', ['geometry-type'], 'Point'],
    layout: {
      'text-field': ['get', 'label'],
      'text-size': 11,
      'text-allow-overlap': false,
      'text-anchor': 'center',
    },
    paint: {
      'text-color': palette.maidenheadGrid.label,
      'text-halo-color': palette.maidenheadGrid.halo,
      'text-halo-width': 1.5,
    },
  }
}

/** Dynamically add the Maidenhead source and its line/label layers. */
export function addMaidenheadGridOverlay(
  map: MapLibreMap,
  palette: MapPalette = LIGHT_PALETTE,
): void {
  map.addSource(OVERLAY_SOURCE_IDS.maidenheadGrid, {
    type: 'geojson',
    data: emptyFeatureCollection(),
  })
  map.addLayer(maidenheadGridLineLayer(palette))
  map.addLayer(maidenheadGridLabelLayer(palette))
}

/** Remove the dynamic Maidenhead layers and source cleanly. */
export function removeMaidenheadGridOverlay(map: MapLibreMap): void {
  for (const layerId of [
    LAYER_IDS.maidenheadGridLabels,
    LAYER_IDS.maidenheadGridLines,
  ]) {
    if (map.getLayer(layerId)) {
      map.removeLayer(layerId)
    }
  }

  if (map.getSource(OVERLAY_SOURCE_IDS.maidenheadGrid)) {
    map.removeSource(OVERLAY_SOURCE_IDS.maidenheadGrid)
  }
}

/** Update the Maidenhead overlay source with cells/labels and grid lines. */
export function setMaidenheadGridData(
  map: MapLibreMap,
  grid: MaidenheadGrid,
): void {
  setGeoJsonSourceData(
    map,
    OVERLAY_SOURCE_IDS.maidenheadGrid,
    maidenheadGridSourceData(grid),
  )
}

function stationCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.stationCircles,
    type: 'circle',
    source: SOURCE_IDS.stations,
    'source-layer': 'stations',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 5, 12, 8],
      'circle-color': stationStatusColor(palette),
      'circle-stroke-width': 1,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.92,
    },
  }
}

function stationLabelLayer(palette: MapPalette): AddLayerObject {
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
      'text-color': palette.labelText,
      'text-halo-color': palette.labelHalo,
      'text-halo-width': 1.5,
    },
  }
}

function linkLineLayer(palette: MapPalette): AddLayerObject {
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
      'line-color': linkStatusColor(palette),
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 1, 10, 2.5],
      'line-opacity': 0.8,
    },
  }
}

function expiredLinkLineLayer(palette: MapPalette): AddLayerObject {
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
      'line-color': palette.stationStatus.expired,
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 1, 10, 2],
      'line-dasharray': [2, 1.5],
      'line-opacity': 0.8,
    },
  }
}

function networkSiteLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.networkSiteCircles,
    type: 'circle',
    source: SOURCE_IDS.network_sites,
    'source-layer': 'network_sites',
    filter: ['==', ['get', 'site_category'], 'BTS'],
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 2.5, 10, 5],
      'circle-color': palette.networkSite,
      'circle-stroke-width': 1,
      'circle-stroke-color': palette.markerStroke,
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
function btsSiteCircleLayer(palette: MapPalette): AddLayerObject {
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
      'circle-color': btsMatchStateColor(palette),
      'circle-stroke-width': 1,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.92,
    },
  }
}

function btsSiteLabelLayer(palette: MapPalette): AddLayerObject {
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
      'text-color': palette.labelText,
      'text-halo-color': palette.labelHalo,
      'text-halo-width': 1.5,
    },
  }
}

/**
 * Wave 5 Mapa 2.0 low-zoom BTS density clusters. The backend tile only
 * answers zooms 5–9 with `{ count }` per grid cell; circles scale with the
 * cluster size and the count is drawn as the symbol label. Both layers are
 * hidden above z9 so the unified individual-site layer takes over at z10.
 */
function btsClusterCircleLayer(palette: MapPalette): AddLayerObject {
  const countExtra = [
    'min',
    12,
    ['*', 2, ['sqrt', ['coalesce', ['get', 'count'], 1]]],
  ]

  return {
    id: LAYER_IDS.btsClusterCircles,
    type: 'circle',
    source: SOURCE_IDS.btsClusters,
    'source-layer': 'bts_clusters',
    minzoom: BTS_CLUSTERS_MIN_ZOOM,
    maxzoom: BTS_CLUSTERS_LAYER_MAX_ZOOM,
    paint: {
      // `zoom` must only appear at the top level of an interpolate expression.
      'circle-radius': [
        'interpolate',
        ['linear'],
        ['zoom'],
        BTS_CLUSTERS_MIN_ZOOM,
        ['+', 7, countExtra],
        BTS_CLUSTERS_MAX_ZOOM,
        ['+', 11, countExtra],
      ] as unknown as ExpressionSpecification,
      'circle-color': palette.btsClusters.fill,
      'circle-stroke-width': 1.5,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.92,
    },
  }
}

function btsClusterLabelLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.btsClusterLabels,
    type: 'symbol',
    source: SOURCE_IDS.btsClusters,
    'source-layer': 'bts_clusters',
    minzoom: BTS_CLUSTERS_MIN_ZOOM,
    maxzoom: BTS_CLUSTERS_LAYER_MAX_ZOOM,
    layout: {
      'text-field': ['to-string', ['coalesce', ['get', 'count'], 0]] as unknown as ExpressionSpecification,
      'text-size': ['interpolate', ['linear'], ['zoom'], 5, 10, 9, 12] as unknown as ExpressionSpecification,
      'text-anchor': 'center',
      'text-allow-overlap': true,
      'text-ignore-placement': true,
    },
    paint: {
      'text-color': palette.btsClusters.text,
      'text-halo-color': palette.btsClusters.fill,
      'text-halo-width': 1,
    },
  }
}

/**
 * BTS density heatmap rendered from the existing unified `bts_sites` source.
 * Weight, intensity and radius respond to zoom; the colour stops come from the
 * validated light/dark heatmap palette tokens.
 */
function btsHeatmapLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.btsHeatmap,
    type: 'heatmap',
    source: SOURCE_IDS.btsSites,
    'source-layer': 'bts_sites',
    minzoom: BTS_SITES_LAYER_MIN_ZOOM,
    paint: {
      'heatmap-weight': [
        'interpolate',
        ['linear'],
        ['zoom'],
        6,
        0.5,
        9,
        1,
        12,
        0.6,
      ] as unknown as ExpressionSpecification,
      'heatmap-intensity': [
        'interpolate',
        ['linear'],
        ['zoom'],
        6,
        0.7,
        9,
        1.4,
        12,
        0.9,
      ] as unknown as ExpressionSpecification,
      'heatmap-radius': [
        'interpolate',
        ['linear'],
        ['zoom'],
        6,
        10,
        9,
        22,
        12,
        28,
      ] as unknown as ExpressionSpecification,
      'heatmap-opacity': 0.72,
      'heatmap-color': [
        'interpolate-hcl',
        ['linear'],
        ['heatmap-density'],
        0,
        palette.btsHeatmap.transparent,
        0.2,
        palette.btsHeatmap.low,
        0.45,
        palette.btsHeatmap.medium,
        0.7,
        palette.btsHeatmap.high,
        0.9,
        palette.btsHeatmap.max,
      ] as unknown as ExpressionSpecification,
    },
  }
}

function externalSiteCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.externalSiteCircles,
    type: 'circle',
    source: SOURCE_IDS.externalSites,
    'source-layer': 'external_sites',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 2.5, 10, 5],
      'circle-color': palette.hotspot,
      'circle-stroke-width': 1,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.9,
    },
  }
}

function osmSiteCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.osmSiteCircles,
    type: 'circle',
    source: SOURCE_IDS.osm,
    'source-layer': 'external_sites',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 2.5, 10, 5],
      'circle-color': osmSiteCategoryColor(palette),
      'circle-stroke-width': 1,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.85,
    },
  }
}

function broadbandSiteCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.broadbandSiteCircles,
    type: 'circle',
    source: SOURCE_IDS.broadbandSites,
    'source-layer': 'broadband_sites',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 2, 10, 4],
      'circle-color': palette.broadband,
      'circle-stroke-width': 1,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.8,
    },
  }
}

function airportCircleLayer(palette: MapPalette): AddLayerObject {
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
      'circle-color': airportTypeColor(palette),
      'circle-stroke-width': 1,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.95,
    },
  }
}

function airportLabelLayer(palette: MapPalette): AddLayerObject {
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
      'text-color': palette.labelText,
      'text-halo-color': palette.labelHalo,
      'text-halo-width': 1.5,
    },
  }
}

function navaidCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.navaidCircles,
    type: 'circle',
    source: SOURCE_IDS.navaids,
    'source-layer': 'navaids',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 4.5, 12, 7],
      'circle-color': navaidTypeColor(palette),
      'circle-stroke-width': 1,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.95,
    },
  }
}

function navaidLabelLayer(palette: MapPalette): AddLayerObject {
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
      'text-color': palette.labelText,
      'text-halo-color': palette.labelHalo,
      'text-halo-width': 1.5,
    },
  }
}

function airspaceFillLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.airspaceFill,
    type: 'fill',
    source: SOURCE_IDS.airspaces,
    'source-layer': 'airspaces',
    paint: {
      'fill-color': airspaceTypeColor(palette),
      'fill-opacity': 0.12,
    },
  }
}

function airspaceLineLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.airspaceLines,
    type: 'line',
    source: SOURCE_IDS.airspaces,
    'source-layer': 'airspaces',
    paint: {
      'line-color': airspaceTypeColor(palette),
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 1, 10, 2],
      'line-opacity': 0.75,
    },
  }
}

function airspaceLabelLayer(palette: MapPalette): AddLayerObject {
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
      'text-color': palette.labelText,
      'text-halo-color': palette.labelHalo,
      'text-halo-width': 1.5,
    },
  }
}

/**
 * NOAA SWPC D-RAP HAF cells. The overlay is an environmental layer, never a
 * station source; quiet (0–3 MHz) cells stay fully transparent.
 */
function drapHafLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.drapHaf,
    type: 'fill',
    source: OVERLAY_SOURCE_IDS.drapHaf,
    paint: {
      'fill-color': drapHafColor(palette),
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
function lorawanGatewayClusterLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.lorawanGatewayClusters,
    type: 'circle',
    source: SOURCE_IDS.lorawanGateways,
    'source-layer': 'lorawan_gateways',
    maxzoom: 8,
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 3, 10, 8, 6],
      'circle-color': lorawanStatusColor(palette),
      'circle-opacity': 0.35,
      'circle-blur': 0.4,
    },
  }
}

function lorawanGatewayCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.lorawanGatewayCircles,
    type: 'circle',
    source: SOURCE_IDS.lorawanGateways,
    'source-layer': 'lorawan_gateways',
    minzoom: 8,
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 8, 3.5, 12, 6.5],
      'circle-color': lorawanStatusColor(palette),
      'circle-stroke-width': 1,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.92,
    },
  }
}

/**
 * GIOŚ current AQI stations. The layer only exists in the present: values are
 * the latest hourly index, never a historical snapshot. Missing AQI is grey.
 */
function airQualityCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.airQualityCircles,
    type: 'circle',
    source: SOURCE_IDS.airQuality,
    'source-layer': 'air_quality',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 5.5, 12, 9],
      'circle-color': airQualityColor(palette),
      'circle-stroke-width': 1.5,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.95,
    },
  }
}

/**
 * UKE DAB+ sites. The tile is current-only and carries comma-joined network
 * labels; circles are coloured by scope (national/local/experimental). A
 * missing site ERP is normal and does not affect the marker.
 */
function broadcastSiteCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.broadcastSiteCircles,
    type: 'circle',
    source: SOURCE_IDS.broadcastSites,
    'source-layer': 'broadcast_sites',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 5.5, 12, 9],
      'circle-color': dabScopeColor(palette),
      'circle-stroke-width': 1.5,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.95,
    },
  }
}

/**
 * UKE DVB-T/T2 sites. The tile is current-only and excludes the stored 5G
 * experiment; circles are coloured by multiplex scope (national/local/
 * experimental/cross-border). A missing site ERP does not affect the marker.
 */
function broadcastDvbSiteCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.broadcastDvbSiteCircles,
    type: 'circle',
    source: SOURCE_IDS.broadcastDvbSites,
    'source-layer': 'broadcast_dvb_sites',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 5.5, 12, 9],
      'circle-color': dvbScopeColor(palette),
      'circle-stroke-width': 1.5,
      'circle-stroke-color': palette.markerStroke,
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
function amateurNodeCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.amateurNodeCircles,
    type: 'circle',
    source: SOURCE_IDS.amateurNodes,
    'source-layer': 'amateur_nodes',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 5.5, 12, 9],
      'circle-color': amateurStatusColor(palette),
      'circle-stroke-width': 1.5,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.95,
    },
  }
}

/**
 * Phase C12a SIPAM EEZ/territorial/contiguous/baseline zones. The source is
 * current-only and the layers stay hidden until the Morze toggle is opened.
 */
function maritimeZoneFillLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.maritimeZoneFill,
    type: 'fill',
    source: SOURCE_IDS.maritimeZones,
    'source-layer': 'maritime_zones',
    paint: {
      'fill-color': maritimeZoneColor(palette),
      'fill-opacity': 0.1,
    },
  }
}

function maritimeZoneLineLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.maritimeZoneLines,
    type: 'line',
    source: SOURCE_IDS.maritimeZones,
    'source-layer': 'maritime_zones',
    paint: {
      'line-color': maritimeZoneColor(palette),
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.8, 10, 2],
      'line-opacity': 0.9,
    },
  }
}

function maritimePortFillLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.maritimePortFill,
    type: 'fill',
    source: SOURCE_IDS.maritimePorts,
    'source-layer': 'maritime_ports',
    paint: {
      'fill-color': maritimePortColor(palette),
      'fill-opacity': 0.25,
    },
  }
}

function maritimePortLineLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.maritimePortLines,
    type: 'line',
    source: SOURCE_IDS.maritimePorts,
    'source-layer': 'maritime_ports',
    paint: {
      'line-color': maritimePortColor(palette),
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.8, 10, 1.6],
    },
  }
}

function maritimePortCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.maritimePortCircles,
    type: 'circle',
    source: SOURCE_IDS.maritimePorts,
    'source-layer': 'maritime_ports',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 2.5, 10, 5],
      'circle-color': maritimePortColor(palette),
      'circle-stroke-width': 1,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.9,
    },
  }
}

const FEATURE_AREA_FILTER: FilterSpecification = [
  'in',
  ['get', 'feature_type'],
  ['literal', ['RESTRICTED_ZONE', 'SAFETY_ZONE', 'WIND_FARM']],
]

function maritimeFeatureAreaFillLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.maritimeFeatureAreaFill,
    type: 'fill',
    source: SOURCE_IDS.maritimeFeatures,
    'source-layer': 'maritime_features',
    filter: FEATURE_AREA_FILTER,
    paint: {
      'fill-color': maritimeRestrictionColor(palette),
      'fill-opacity': 0.22,
    },
  }
}

function maritimeFeatureAreaLineLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.maritimeFeatureAreaLines,
    type: 'line',
    source: SOURCE_IDS.maritimeFeatures,
    'source-layer': 'maritime_features',
    filter: FEATURE_AREA_FILTER,
    paint: {
      'line-color': maritimeRestrictionColor(palette),
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.8, 10, 1.6],
      'line-opacity': 0.9,
    },
  }
}

function maritimeFeatureRouteLineLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.maritimeFeatureRouteLines,
    type: 'line',
    source: SOURCE_IDS.maritimeFeatures,
    'source-layer': 'maritime_features',
    filter: ['==', ['get', 'feature_type'], 'TRAFFIC_ROUTE'],
    paint: {
      'line-color': maritimeRestrictionColor(palette),
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.8, 10, 2],
      'line-opacity': 0.85,
    },
  }
}

function maritimeFeatureCableLineLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.maritimeFeatureCableLines,
    type: 'line',
    source: SOURCE_IDS.maritimeFeatures,
    'source-layer': 'maritime_features',
    filter: ['==', ['get', 'feature_type'], 'CABLE_PIPELINE'],
    paint: {
      'line-color': maritimeRestrictionColor(palette),
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.8, 10, 1.8],
      'line-dasharray': [2, 1.5],
    },
  }
}

function maritimeFeatureWreckCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.maritimeFeatureWreckCircles,
    type: 'circle',
    source: SOURCE_IDS.maritimeFeatures,
    'source-layer': 'maritime_features',
    filter: ['==', ['get', 'feature_type'], 'WRECK'],
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 2.5, 10, 5],
      'circle-color': maritimeRestrictionColor(palette),
      'circle-stroke-width': 1,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.9,
    },
  }
}

/** EMODnet DTM 2024 contours, coloured by depth interval. */
function bathymetryLineLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.bathymetryLines,
    type: 'line',
    source: SOURCE_IDS.bathymetry,
    'source-layer': 'bathymetry',
    paint: {
      'line-color': maritimeBathymetryColor(palette),
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.6, 10, 1.4],
      'line-opacity': 0.85,
    },
  }
}

/** Modelled EUSeaMap polygons, coloured by EUNIS level 2. */
function seabedHabitatFillLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.seabedHabitatFill,
    type: 'fill',
    source: SOURCE_IDS.seabedHabitats,
    'source-layer': 'seabed_habitats',
    paint: {
      'fill-color': maritimeHabitatColor(palette),
      'fill-opacity': 0.32,
    },
  }
}

function seabedHabitatLineLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.seabedHabitatLines,
    type: 'line',
    source: SOURCE_IDS.seabedHabitats,
    'source-layer': 'seabed_habitats',
    paint: {
      'line-color': maritimeHabitatColor(palette),
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.4, 10, 1],
      'line-opacity': 0.75,
    },
  }
}

/** EMODnet Human Activities wind-farm areas and their status colours. */
function humanActivityAreaFillLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.humanActivityAreaFill,
    type: 'fill',
    source: SOURCE_IDS.humanActivities,
    'source-layer': 'human_activities',
    filter: ['==', ['get', 'feature_type'], 'WIND_FARM_AREA'],
    paint: {
      'fill-color': maritimeWindStatusColor(palette),
      'fill-opacity': 0.28,
    },
  }
}

function humanActivityAreaLineLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.humanActivityAreaLines,
    type: 'line',
    source: SOURCE_IDS.humanActivities,
    'source-layer': 'human_activities',
    filter: ['==', ['get', 'feature_type'], 'WIND_FARM_AREA'],
    paint: {
      'line-color': maritimeWindStatusColor(palette),
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.8, 10, 1.8],
    },
  }
}

function humanActivityPipelineLineLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.humanActivityPipelineLines,
    type: 'line',
    source: SOURCE_IDS.humanActivities,
    'source-layer': 'human_activities',
    filter: ['==', ['get', 'feature_type'], 'PIPELINE'],
    paint: {
      'line-color': palette.maritime.restrictions.CABLE_PIPELINE,
      'line-width': ['interpolate', ['linear'], ['zoom'], 4, 0.8, 10, 1.8],
      'line-dasharray': [3, 1.5],
    },
  }
}

function humanActivityPointCircleLayer(palette: MapPalette): AddLayerObject {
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
        palette.maritime.ports.marina,
        maritimeWindStatusColor(palette),
      ],
      'circle-stroke-width': 1,
      'circle-stroke-color': palette.markerStroke,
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
function atlasProbeCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.atlasProbeCircles,
    type: 'circle',
    source: SOURCE_IDS.atlasProbes,
    'source-layer': 'atlas_probes',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 5.5, 12, 9],
      'circle-color': atlasStatusColor(palette),
      'circle-stroke-width': 1.5,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.95,
    },
  }
}

/**
 * Wave 6 Europe network layers. All four MVT sources are current-only and
 * server-gated; the client only controls visibility and styling.
 */
function networkCityWeightExpression(): ExpressionSpecification {
  return [
    '+',
    ['coalesce', ['get', 'population'], 0],
    ['*', 25000, ['coalesce', ['get', 'facility_count'], 0]],
  ] as unknown as ExpressionSpecification
}

const NETWORK_CITY_WEIGHT = networkCityWeightExpression()

function networkCityCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.networkCityCircles,
    type: 'circle',
    source: SOURCE_IDS.networkCities,
    'source-layer': 'network_cities',
    minzoom: NETWORK_CITIES_MIN_ZOOM,
    paint: {
      'circle-radius': [
        'interpolate',
        ['linear'],
        ['zoom'],
        4,
        [
          'interpolate',
          ['linear'],
          NETWORK_CITY_WEIGHT,
          300000,
          NETWORK_CITY_MIN_RADIUS,
          3000000,
          NETWORK_CITY_MIN_RADIUS + 4,
        ],
        9,
        [
          'interpolate',
          ['linear'],
          NETWORK_CITY_WEIGHT,
          10000,
          NETWORK_CITY_MIN_RADIUS,
          3000000,
          NETWORK_CITY_MAX_RADIUS,
        ],
      ] as unknown as ExpressionSpecification,
      'circle-color': palette.networkCity,
      'circle-stroke-width': 1.5,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.95,
    },
  }
}

function networkCityLabelLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.networkCityLabels,
    type: 'symbol',
    source: SOURCE_IDS.networkCities,
    'source-layer': 'network_cities',
    minzoom: NETWORK_CITY_LABELS_MIN_ZOOM,
    layout: {
      'text-field': ['get', 'name'],
      'text-font': [MAP_TEXT_FONT],
      'text-size': 11,
      'text-offset': [0, 1.2],
      'text-anchor': 'top',
      'text-allow-overlap': false,
    },
    paint: {
      'text-color': palette.labelText,
      'text-halo-color': palette.labelHalo,
      'text-halo-width': 1.5,
    },
  }
}

function networkCityBoundaryFillLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.networkCityBoundaryFill,
    type: 'fill',
    source: SOURCE_IDS.networkCityBoundaries,
    'source-layer': 'network_city_boundaries',
    minzoom: NETWORK_CITY_BOUNDARIES_MIN_ZOOM,
    paint: {
      'fill-color': palette.networkBoundary,
      'fill-opacity': [
        'match',
        ['get', 'boundary_type'],
        'ADMIN',
        0.1,
        'URBAN_AREA',
        0.14,
        'METRO',
        0.2,
        'MUNICIPALITY',
        0.12,
        0.08,
      ] as unknown as ExpressionSpecification,
    },
  }
}

function networkCityBoundaryLineLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.networkCityBoundaryLines,
    type: 'line',
    source: SOURCE_IDS.networkCityBoundaries,
    'source-layer': 'network_city_boundaries',
    minzoom: NETWORK_CITY_BOUNDARIES_MIN_ZOOM,
    layout: {
      'line-cap': 'round',
      'line-join': 'round',
    },
    paint: {
      'line-color': palette.networkBoundary,
      'line-width': ['interpolate', ['linear'], ['zoom'], 5, 0.8, 10, 2],
      'line-opacity': [
        'match',
        ['get', 'boundary_type'],
        'ADMIN',
        0.85,
        'URBAN_AREA',
        0.75,
        'METRO',
        0.95,
        'MUNICIPALITY',
        0.7,
        0.6,
      ] as unknown as ExpressionSpecification,
    },
  }
}

function networkFacilityCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.networkFacilityCircles,
    type: 'circle',
    source: SOURCE_IDS.networkFacilities,
    'source-layer': 'network_facilities',
    minzoom: NETWORK_FACILITIES_MIN_ZOOM,
    paint: {
      'circle-radius': [
        'interpolate',
        ['linear'],
        ['zoom'],
        5,
        NETWORK_FACILITY_MIN_RADIUS,
        12,
        NETWORK_FACILITY_MAX_RADIUS,
      ],
      'circle-color': palette.networkFacility,
      'circle-stroke-width': 1.5,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.95,
    },
  }
}

function networkIxpCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.networkIxpCircles,
    type: 'circle',
    source: SOURCE_IDS.networkIxps,
    'source-layer': 'network_ixps',
    minzoom: NETWORK_IXPS_MIN_ZOOM,
    paint: {
      'circle-radius': [
        'interpolate',
        ['linear'],
        ['zoom'],
        4,
        NETWORK_IXP_RADIUS - 1,
        10,
        NETWORK_IXP_RADIUS + 1,
      ],
      'circle-color': palette.networkIxp,
      'circle-stroke-width': 2,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.95,
    },
  }
}

/**
 * Wave 7 Europe fiber routes, submarine cables and landing points. All three
 * sources are current-only and server-gated; exact/source geometry is solid,
 * city-to-city approximations are dashed, and landing points use a thicker
 * outline only for EXACT_PUBLIC coordinates.
 */
function fiberRouteLineLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.fiberRouteLines,
    type: 'line',
    source: SOURCE_IDS.networkRoutes,
    'source-layer': 'network_routes',
    minzoom: NETWORK_ROUTES_MIN_ZOOM,
    filter: [
      'all',
      ['==', ['get', 'route_type'], 'TERRESTRIAL_FIBER'],
      ['==', ['get', 'is_approximate'], false],
    ],
    layout: {
      'line-cap': 'round',
      'line-join': 'round',
    },
    paint: {
      'line-color': palette.fiberRoute,
      'line-width': ['interpolate', ['linear'], ['zoom'], 2, 0.75, 8, 2.0],
      'line-opacity': 0.85,
    },
  }
}

function fiberRouteApproxLineLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.fiberRouteApproxLines,
    type: 'line',
    source: SOURCE_IDS.networkRoutes,
    'source-layer': 'network_routes',
    minzoom: NETWORK_ROUTES_MIN_ZOOM,
    filter: [
      'all',
      ['==', ['get', 'route_type'], 'TERRESTRIAL_FIBER'],
      ['==', ['get', 'is_approximate'], true],
    ],
    layout: {
      'line-cap': 'butt',
      'line-join': 'round',
    },
    paint: {
      'line-color': palette.fiberRoute,
      'line-width': 1.5,
      'line-dasharray': [2, 2],
      'line-opacity': 0.7,
    },
  }
}

function submarineCableLineLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.submarineCableLines,
    type: 'line',
    source: SOURCE_IDS.networkRoutes,
    'source-layer': 'network_routes',
    minzoom: NETWORK_ROUTES_MIN_ZOOM,
    filter: [
      'all',
      ['==', ['get', 'route_type'], 'SUBMARINE_CABLE'],
      ['==', ['get', 'is_approximate'], false],
    ],
    layout: {
      'line-cap': 'round',
      'line-join': 'round',
    },
    paint: {
      'line-color': palette.submarineCable,
      'line-width': ['interpolate', ['linear'], ['zoom'], 2, 0.9, 8, 2.5],
      'line-opacity': 0.9,
    },
  }
}

function submarineCableApproxLineLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.submarineCableApproxLines,
    type: 'line',
    source: SOURCE_IDS.networkRoutes,
    'source-layer': 'network_routes',
    minzoom: NETWORK_ROUTES_MIN_ZOOM,
    filter: [
      'all',
      ['==', ['get', 'route_type'], 'SUBMARINE_CABLE'],
      ['==', ['get', 'is_approximate'], true],
    ],
    layout: {
      'line-cap': 'butt',
      'line-join': 'round',
    },
    paint: {
      'line-color': palette.submarineCable,
      'line-width': 1.8,
      'line-dasharray': [3, 2],
      'line-opacity': 0.75,
    },
  }
}

function submarineLandingCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.submarineLandingCircles,
    type: 'circle',
    source: SOURCE_IDS.networkLandingPoints,
    'source-layer': 'network_landing_points',
    minzoom: NETWORK_LANDING_POINTS_MIN_ZOOM,
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 4, 8, 5],
      'circle-color': [
        'case',
        ['==', ['get', 'scope'], 'EXTERNAL'],
        palette.externalLanding,
        palette.landingPoint,
      ] as unknown as ExpressionSpecification,
      'circle-stroke-width': [
        'case',
        ['==', ['get', 'scope'], 'EXTERNAL'],
        3,
        ['==', ['get', 'location_precision'], 'EXACT_PUBLIC'],
        2,
        1,
      ] as unknown as ExpressionSpecification,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.95,
    },
  }
}

function networkPerformanceDeclaredCircleLayer(
  palette: MapPalette,
): AddLayerObject {
  return {
    id: LAYER_IDS.networkPerformanceDeclared,
    type: 'circle',
    source: SOURCE_IDS.networkPerformance,
    'source-layer': 'network_performance',
    minzoom: NETWORK_PERFORMANCE_MIN_ZOOM,
    filter: ['has', 'declared_ixp_speed_mbps'],
    paint: {
      'circle-radius': [
        'interpolate',
        ['linear'],
        ['coalesce', ['get', 'declared_ixp_speed_mbps'], 0],
        1000,
        5,
        100000,
        9,
        1000000,
        13,
      ],
      'circle-color': palette.networkPerformanceDeclared,
      'circle-opacity': 0.25,
      'circle-stroke-color': palette.networkPerformanceDeclared,
      'circle-stroke-width': 2.5,
      'circle-stroke-opacity': 0.95,
    },
  }
}

function networkPerformanceMeasuredCircleLayer(
  palette: MapPalette,
): AddLayerObject {
  return {
    id: LAYER_IDS.networkPerformanceMeasured,
    type: 'circle',
    source: SOURCE_IDS.networkPerformance,
    'source-layer': 'network_performance',
    minzoom: NETWORK_PERFORMANCE_MIN_ZOOM,
    filter: ['has', 'measured_median_download_mbps'],
    paint: {
      'circle-radius': [
        'interpolate',
        ['linear'],
        ['coalesce', ['get', 'measured_median_download_mbps'], 0],
        10,
        3,
        300,
        5,
        1000,
        8,
      ],
      'circle-color': palette.networkPerformanceMeasured,
      'circle-opacity': 0.9,
      'circle-stroke-color': palette.markerStroke,
      'circle-stroke-width': 1,
    },
  }
}

/** Coverage fill colour expression for the selected URL coverageMetric. */
export function networkCoverageFillExpression(
  palette: MapPalette,
  metric: CoverageMetric = DEFAULT_COVERAGE_METRIC,
): ExpressionSpecification {
  const property = coverageMetricProperty(metric)
  return [
    'case',
    ['all', ['has', property], ['!=', ['get', property], null]],
    [
      'interpolate',
      ['linear'],
      ['to-number', ['get', property], 0],
      0,
      palette.networkCoverage.ramp[0],
      50,
      palette.networkCoverage.ramp[1],
      100,
      palette.networkCoverage.ramp[2],
    ],
    palette.networkCoverage.missing,
  ] as unknown as ExpressionSpecification
}

function networkCoverageFillLayer(
  palette: MapPalette,
  metric: CoverageMetric = DEFAULT_COVERAGE_METRIC,
): AddLayerObject {
  return {
    id: LAYER_IDS.networkCoverageFill,
    type: 'fill',
    source: SOURCE_IDS.networkCoverage,
    'source-layer': 'network_coverage',
    minzoom: NETWORK_COVERAGE_MIN_ZOOM,
    paint: {
      'fill-color': networkCoverageFillExpression(palette, metric),
      'fill-opacity': 0.55,
    },
  }
}

function networkAsnPresenceCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.networkAsnPresenceCircles,
    type: 'circle',
    source: SOURCE_IDS.networkAsnPresence,
    'source-layer': 'network_asn_presence',
    minzoom: NETWORK_ASN_PRESENCE_MIN_ZOOM,
    paint: {
      'circle-radius': [
        'interpolate',
        ['linear'],
        ['coalesce', ['get', 'ixp_count'], 1],
        1,
        4,
        10,
        8,
      ],
      'circle-color': palette.networkAsnPresence,
      'circle-opacity': 0.65,
      'circle-stroke-color': palette.networkAsnPresence,
      'circle-stroke-width': 1.5,
    },
  }
}

/** Severity colours for outage event points, kept in the theme palette. */
export function outageSeverityColorExpression(
  palette: MapPalette,
): ExpressionSpecification {
  return [
    'match',
    ['get', 'severity'],
    'CRITICAL',
    palette.networkOutage.critical,
    'HIGH',
    palette.networkOutage.high,
    'MEDIUM',
    palette.networkOutage.medium,
    'LOW',
    palette.networkOutage.low,
    palette.networkOutage.unknown,
  ] as unknown as ExpressionSpecification
}

function networkOutageEventsCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.networkOutageEventsCircles,
    type: 'circle',
    source: SOURCE_IDS.networkOutageEvents,
    'source-layer': 'network_outage_events',
    minzoom: NETWORK_OUTAGE_EVENTS_MIN_ZOOM,
    paint: {
      'circle-radius': [
        'interpolate',
        ['linear'],
        ['zoom'],
        NETWORK_OUTAGE_EVENTS_MIN_ZOOM,
        4,
        8,
        7,
      ],
      'circle-color': outageSeverityColorExpression(palette),
      'circle-opacity': 0.9,
      'circle-stroke-color': palette.markerStroke,
      'circle-stroke-width': 1.5,
    },
  }
}

function pathHighlightLineLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.pathHighlightLines,
    type: 'line',
    source: OVERLAY_SOURCE_IDS.pathHighlight,
    filter: [
      'all',
      ['==', ['geometry-type'], 'LineString'],
      ['!=', ['get', 'is_approximate'], true],
    ],
    layout: { 'line-cap': 'round', 'line-join': 'round' },
    paint: {
      'line-color': palette.pathHighlight.line,
      'line-width': ['interpolate', ['linear'], ['zoom'], 2, 2, 8, 5],
      'line-opacity': 0.9,
    },
  }
}

function pathHighlightApproxLineLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.pathHighlightApproxLines,
    type: 'line',
    source: OVERLAY_SOURCE_IDS.pathHighlight,
    filter: [
      'all',
      ['==', ['geometry-type'], 'LineString'],
      ['==', ['get', 'is_approximate'], true],
    ],
    layout: { 'line-cap': 'butt', 'line-join': 'round' },
    paint: {
      'line-color': palette.pathHighlight.approximate,
      'line-width': 3,
      'line-dasharray': [2, 2],
      'line-opacity': 0.9,
    },
  }
}

function pathHighlightEndpointLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.pathHighlightEndpoints,
    type: 'circle',
    source: OVERLAY_SOURCE_IDS.pathHighlight,
    filter: ['==', ['geometry-type'], 'Point'],
    paint: {
      'circle-radius': 5,
      'circle-color': palette.pathHighlight.endpoint,
      'circle-stroke-color': palette.markerStroke,
      'circle-stroke-width': 2,
      'circle-opacity': 0.95,
    },
  }
}

/** Apply the selected coverageMetric to the coverage fill layer without a tile refetch. */
export function applyCoverageMetricPaint(
  map: MapLibreMap,
  palette: MapPalette,
  metric: CoverageMetric = DEFAULT_COVERAGE_METRIC,
): void {
  const maybeSetPaint = (
    map as unknown as {
      setPaintProperty?: (
        layerId: string,
        name: string,
        value: unknown,
      ) => void
    }
  ).setPaintProperty
  if (typeof maybeSetPaint !== 'function') {
    return
  }
  maybeSetPaint.call(
    map,
    LAYER_IDS.networkCoverageFill,
    'fill-color',
    networkCoverageFillExpression(palette, metric),
  )
}

/**
 * Phase C14a OpenCelliD cells. The MVT endpoint only answers z >= 10, so the
 * layer is hidden below that zoom instead of drawing overzoomed low-zoom
 * markers. Colours follow the radio legend; the popup carries the estimated
 * position caveat and the CC BY-SA attribution.
 */
function cellSiteCircleLayer(palette: MapPalette): AddLayerObject {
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
      'circle-color': cellRadioColor(palette),
      'circle-stroke-width': 1.5,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.95,
    },
  }
}

/**
 * Phase C4b CelesTrak SGP4 positions. The layer is current-only and hidden
 * below zoom 4; the popup carries the prediction caveat and attribution.
 */
function satellitePositionCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.satellitePositionCircles,
    type: 'circle',
    source: SOURCE_IDS.satellitePositions,
    'source-layer': 'satellite_positions',
    minzoom: SATELLITE_POSITIONS_MIN_ZOOM,
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 2.5, 8, 4, 12, 6],
      'circle-color': palette.satellite,
      'circle-stroke-width': 1.5,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.95,
    },
  }
}

function liveRepeaterCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.liveRepeaterCircles,
    type: 'circle',
    source: SOURCE_IDS.liveRepeaters,
    'source-layer': 'live_repeaters',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 5, 12, 8],
      'circle-color': liveRepeaterSourceColor(palette),
      'circle-stroke-width': 1,
      'circle-stroke-color': liveRepeaterStrokeColor(palette),
      'circle-opacity': LIVE_REPEATER_OPACITY,
    },
  }
}

function liveRepeaterLabelLayer(palette: MapPalette): AddLayerObject {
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
      'text-color': palette.labelText,
      'text-halo-color': palette.labelHalo,
      'text-halo-width': 1.5,
    },
  }
}

function liveSondeCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.liveSondeCircles,
    type: 'circle',
    source: SOURCE_IDS.liveSondes,
    'source-layer': 'live_sondes',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3.5, 8, 6, 12, 9],
      'circle-color': palette.liveSonde,
      'circle-stroke-width': 1,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.92,
    },
  }
}

function liveSondeLabelLayer(palette: MapPalette): AddLayerObject {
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
      'text-color': palette.labelText,
      'text-halo-color': palette.labelHalo,
      'text-halo-width': 1.5,
    },
  }
}

/** Mesh source colours, distinct from the existing live palette. */
export const MESH_MESHTASTIC_COLOR = LIGHT_PALETTE.mesh.meshtastic
export const MESH_MESHCORE_COLOR = LIGHT_PALETTE.mesh.meshcore

function liveAprsCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.liveAprsCircles,
    type: 'circle',
    source: SOURCE_IDS.liveAprs,
    'source-layer': 'live_aprs',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 2.5, 8, 4.5, 12, 7],
      'circle-color': aprsPacketColor(palette),
      'circle-stroke-width': 1,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.9,
    },
  }
}

function liveAprsLabelLayer(palette: MapPalette): AddLayerObject {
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
      'text-color': palette.labelText,
      'text-halo-color': palette.labelHalo,
      'text-halo-width': 1.5,
    },
  }
}

function meshNodeCircleLayer(
  id: string,
  source: 'MESHTASTIC' | 'MESHCORE',
  color: string,
  palette: MapPalette,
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
      'circle-stroke-color': palette.markerStroke,
    },
  }
}

function meshNodeLabelLayer(
  id: string,
  source: 'MESHTASTIC' | 'MESHCORE',
  palette: MapPalette,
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
      'text-color': palette.labelText,
      'text-halo-color': palette.labelHalo,
      'text-halo-width': 1.5,
    },
  }
}

function webSdrCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.webSdrCircles,
    type: 'circle',
    source: SOURCE_IDS.webSdrs,
    'source-layer': 'web_sdrs',
    paint: {
      'circle-radius': ['interpolate', ['linear'], ['zoom'], 4, 3, 8, 5, 12, 8],
      'circle-color': palette.webSdr,
      'circle-stroke-width': 1,
      'circle-stroke-color': palette.markerStroke,
      'circle-opacity': 0.92,
    },
  }
}

function webSdrLabelLayer(palette: MapPalette): AddLayerObject {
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
      'text-color': palette.labelText,
      'text-halo-color': palette.labelHalo,
      'text-halo-width': 1.5,
    },
  }
}

function sondeTrackLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.sondeTrackLine,
    type: 'line',
    source: OVERLAY_SOURCE_IDS.sondeTrack,
    layout: {
      'line-cap': 'round',
      'line-join': 'round',
    },
    paint: {
      'line-color': palette.overlay.sondeTrack,
      'line-width': 2,
      'line-opacity': 0.85,
    },
  }
}

function sondeHaloLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.sondeHalo,
    type: 'circle',
    source: OVERLAY_SOURCE_IDS.sondeTrack,
    filter: ['==', ['geometry-type'], 'Point'],
    paint: {
      'circle-radius': 11,
      'circle-color': palette.overlay.sondeHalo,
      'circle-opacity': 0.16,
      'circle-stroke-width': 2,
      'circle-stroke-color': palette.overlay.sondeHalo,
      'circle-stroke-opacity': 0.9,
    },
  }
}

function selectedHaloLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.selectedHalo,
    type: 'line',
    source: OVERLAY_SOURCE_IDS.selectedStation,
    paint: {
      'line-color': palette.overlay.selected,
      'line-width': 2,
      'line-opacity': 0.95,
    },
  }
}

function scanCircleLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.scanCircle,
    type: 'line',
    source: OVERLAY_SOURCE_IDS.scanArea,
    paint: {
      'line-color': palette.overlay.scan,
      'line-width': 1.5,
      'line-dasharray': [2, 1.5],
      'line-opacity': 0.9,
    },
  }
}

export function losLineLayer(palette: MapPalette = LIGHT_PALETTE): AddLayerObject {
  return {
    id: LAYER_IDS.losLine,
    type: 'line',
    source: OVERLAY_SOURCE_IDS.losLine,
    paint: {
      'line-color': [
        'case',
        ['get', 'clear'],
        palette.overlay.losClear,
        palette.overlay.losBlocked,
      ],
      'line-width': 3,
      'line-opacity': 0.95,
    },
  }
}

function losTargetLayer(palette: MapPalette): AddLayerObject {
  return {
    id: LAYER_IDS.losTarget,
    type: 'circle',
    source: OVERLAY_SOURCE_IDS.losLine,
    filter: ['==', ['geometry-type'], 'Point'],
    paint: {
      'circle-radius': 5,
      'circle-color': palette.overlay.losTargetFill,
      'circle-stroke-width': 2,
      'circle-stroke-color': palette.overlay.losTargetStroke,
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
    case 'bts_clusters':
      return [LAYER_IDS.btsClusterCircles, LAYER_IDS.btsClusterLabels]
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
    case 'network_cities':
      return [LAYER_IDS.networkCityCircles, LAYER_IDS.networkCityLabels]
    case 'network_city_boundaries':
      return [
        LAYER_IDS.networkCityBoundaryFill,
        LAYER_IDS.networkCityBoundaryLines,
      ]
    case 'network_facilities':
      return [LAYER_IDS.networkFacilityCircles]
    case 'network_ixps':
      return [LAYER_IDS.networkIxpCircles]
    case 'network_routes':
      return [
        LAYER_IDS.fiberRouteLines,
        LAYER_IDS.fiberRouteApproxLines,
        LAYER_IDS.submarineCableLines,
        LAYER_IDS.submarineCableApproxLines,
      ]
    case 'network_landing_points':
      return [LAYER_IDS.submarineLandingCircles]
    case 'network_performance':
      return [
        LAYER_IDS.networkPerformanceDeclared,
        LAYER_IDS.networkPerformanceMeasured,
      ]
    case 'network_coverage':
      return [LAYER_IDS.networkCoverageFill]
    case 'network_asn_presence':
      return [LAYER_IDS.networkAsnPresenceCircles]
    case 'network_outage_events':
      return [LAYER_IDS.networkOutageEventsCircles]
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
  palette: MapPalette = LIGHT_PALETTE,
): void {
  switch (layer) {
    case 'stations':
      map.addLayer(stationCircleLayer(palette))
      map.addLayer(stationLabelLayer(palette))
      return
    case 'links':
      map.addLayer(linkLineLayer(palette))
      map.addLayer(expiredLinkLineLayer(palette))
      return
    case 'network_sites':
      map.addLayer(networkSiteLayer(palette))
      return
    case 'bts_sites':
      map.addLayer(btsSiteCircleLayer(palette))
      map.addLayer(btsSiteLabelLayer(palette))
      return
    case 'bts_clusters':
      map.addLayer(btsClusterCircleLayer(palette))
      map.addLayer(btsClusterLabelLayer(palette))
      return
    case 'external_sites':
      map.addLayer(externalSiteCircleLayer(palette))
      return
    case 'osm':
      map.addLayer(osmSiteCircleLayer(palette))
      return
    case 'broadband_sites':
      map.addLayer(broadbandSiteCircleLayer(palette))
      return
    case 'airports':
      map.addLayer(airportCircleLayer(palette))
      map.addLayer(airportLabelLayer(palette))
      return
    case 'navaids':
      map.addLayer(navaidCircleLayer(palette))
      map.addLayer(navaidLabelLayer(palette))
      return
    case 'airspaces':
      map.addLayer(airspaceFillLayer(palette))
      map.addLayer(airspaceLineLayer(palette))
      map.addLayer(airspaceLabelLayer(palette))
      return
    case 'lorawan_gateways':
      map.addLayer(lorawanGatewayClusterLayer(palette))
      map.addLayer(lorawanGatewayCircleLayer(palette))
      return
    case 'air_quality':
      map.addLayer(airQualityCircleLayer(palette))
      return
    case 'broadcast_sites':
      map.addLayer(broadcastSiteCircleLayer(palette))
      return
    case 'broadcast_dvb_sites':
      map.addLayer(broadcastDvbSiteCircleLayer(palette))
      return
    case 'amateur_nodes':
      map.addLayer(amateurNodeCircleLayer(palette))
      return
    case 'maritime_zones':
      map.addLayer(maritimeZoneFillLayer(palette))
      map.addLayer(maritimeZoneLineLayer(palette))
      return
    case 'maritime_ports':
      map.addLayer(maritimePortFillLayer(palette))
      map.addLayer(maritimePortLineLayer(palette))
      map.addLayer(maritimePortCircleLayer(palette))
      return
    case 'maritime_features':
      map.addLayer(maritimeFeatureAreaFillLayer(palette))
      map.addLayer(maritimeFeatureAreaLineLayer(palette))
      map.addLayer(maritimeFeatureRouteLineLayer(palette))
      map.addLayer(maritimeFeatureCableLineLayer(palette))
      map.addLayer(maritimeFeatureWreckCircleLayer(palette))
      return
    case 'bathymetry':
      map.addLayer(bathymetryLineLayer(palette))
      return
    case 'seabed_habitats':
      map.addLayer(seabedHabitatFillLayer(palette))
      map.addLayer(seabedHabitatLineLayer(palette))
      return
    case 'human_activities':
      map.addLayer(humanActivityAreaFillLayer(palette))
      map.addLayer(humanActivityAreaLineLayer(palette))
      map.addLayer(humanActivityPipelineLineLayer(palette))
      map.addLayer(humanActivityPointCircleLayer(palette))
      return
    case 'atlas_probes':
      map.addLayer(atlasProbeCircleLayer(palette))
      return
    case 'network_cities':
      map.addLayer(networkCityCircleLayer(palette))
      map.addLayer(networkCityLabelLayer(palette))
      return
    case 'network_city_boundaries':
      map.addLayer(networkCityBoundaryFillLayer(palette))
      map.addLayer(networkCityBoundaryLineLayer(palette))
      return
    case 'network_facilities':
      map.addLayer(networkFacilityCircleLayer(palette))
      return
    case 'network_ixps':
      map.addLayer(networkIxpCircleLayer(palette))
      return
    case 'network_routes':
      map.addLayer(fiberRouteLineLayer(palette))
      map.addLayer(fiberRouteApproxLineLayer(palette))
      map.addLayer(submarineCableLineLayer(palette))
      map.addLayer(submarineCableApproxLineLayer(palette))
      return
    case 'network_landing_points':
      map.addLayer(submarineLandingCircleLayer(palette))
      return
    case 'network_performance':
      map.addLayer(networkPerformanceDeclaredCircleLayer(palette))
      map.addLayer(networkPerformanceMeasuredCircleLayer(palette))
      return
    case 'network_coverage':
      map.addLayer(networkCoverageFillLayer(palette))
      return
    case 'network_asn_presence':
      map.addLayer(networkAsnPresenceCircleLayer(palette))
      return
    case 'network_outage_events':
      map.addLayer(networkOutageEventsCircleLayer(palette))
      return
    case 'cell_sites':
      map.addLayer(cellSiteCircleLayer(palette))
      return
    case 'satellite_positions':
      map.addLayer(satellitePositionCircleLayer(palette))
      return
    case 'live_repeaters':
      map.addLayer(liveRepeaterCircleLayer(palette))
      map.addLayer(liveRepeaterLabelLayer(palette))
      return
    case 'live_sondes':
      map.addLayer(liveSondeCircleLayer(palette))
      map.addLayer(liveSondeLabelLayer(palette))
      return
    case 'live_aprs':
      map.addLayer(liveAprsCircleLayer(palette))
      map.addLayer(liveAprsLabelLayer(palette))
      return
    case 'mesh_nodes':
      map.addLayer(
        meshNodeCircleLayer(
          LAYER_IDS.meshNodeCirclesMeshtastic,
          'MESHTASTIC',
          palette.mesh.meshtastic,
          palette,
        ),
      )
      map.addLayer(
        meshNodeCircleLayer(
          LAYER_IDS.meshNodeCirclesMeshcore,
          'MESHCORE',
          palette.mesh.meshcore,
          palette,
        ),
      )
      map.addLayer(
        meshNodeLabelLayer(
          LAYER_IDS.meshNodeLabelsMeshtastic,
          'MESHTASTIC',
          palette,
        ),
      )
      map.addLayer(
        meshNodeLabelLayer(
          LAYER_IDS.meshNodeLabelsMeshcore,
          'MESHCORE',
          palette,
        ),
      )
      return
    case 'web_sdrs':
      map.addLayer(webSdrCircleLayer(palette))
      map.addLayer(webSdrLabelLayer(palette))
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
  map.addSource(OVERLAY_SOURCE_IDS.pathHighlight, {
    type: 'geojson',
    data: emptyFeatureCollection(),
  })
}

/**
 * Add every data and overlay layer. The order keeps the selected halo and the
 * scan circle beneath the stations and the LOS line above them.
 */
export function addLayers(
  map: MapLibreMap,
  palette: MapPalette = LIGHT_PALETTE,
): void {
  addOverlaySources(map)
  map.addLayer(selectedHaloLayer(palette))
  map.addLayer(scanCircleLayer(palette))
  addLayerForTileLayer(map, 'links', palette)
  addLayerForTileLayer(map, 'network_sites', palette)
  map.addLayer(btsHeatmapLayer(palette))
  addLayerForTileLayer(map, 'bts_sites', palette)
  addLayerForTileLayer(map, 'bts_clusters', palette)
  addLayerForTileLayer(map, 'external_sites', palette)
  addLayerForTileLayer(map, 'osm', palette)
  addLayerForTileLayer(map, 'broadband_sites', palette)
  addLayerForTileLayer(map, 'airspaces', palette)
  map.addLayer(drapHafLayer(palette))
  addLayerForTileLayer(map, 'lorawan_gateways', palette)
  addLayerForTileLayer(map, 'airports', palette)
  addLayerForTileLayer(map, 'navaids', palette)
  addLayerForTileLayer(map, 'air_quality', palette)
  addLayerForTileLayer(map, 'broadcast_sites', palette)
  addLayerForTileLayer(map, 'broadcast_dvb_sites', palette)
  addLayerForTileLayer(map, 'amateur_nodes', palette)
  addLayerForTileLayer(map, 'maritime_zones', palette)
  addLayerForTileLayer(map, 'maritime_ports', palette)
  addLayerForTileLayer(map, 'maritime_features', palette)
  addLayerForTileLayer(map, 'bathymetry', palette)
  addLayerForTileLayer(map, 'seabed_habitats', palette)
  addLayerForTileLayer(map, 'human_activities', palette)
  addLayerForTileLayer(map, 'atlas_probes', palette)
  addLayerForTileLayer(map, 'network_city_boundaries', palette)
  addLayerForTileLayer(map, 'network_coverage', palette)
  addLayerForTileLayer(map, 'network_routes', palette)
  addLayerForTileLayer(map, 'network_cities', palette)
  addLayerForTileLayer(map, 'network_landing_points', palette)
  addLayerForTileLayer(map, 'network_facilities', palette)
  addLayerForTileLayer(map, 'network_ixps', palette)
  addLayerForTileLayer(map, 'network_performance', palette)
  addLayerForTileLayer(map, 'network_asn_presence', palette)
  addLayerForTileLayer(map, 'network_outage_events', palette)
  map.addLayer(pathHighlightLineLayer(palette))
  map.addLayer(pathHighlightApproxLineLayer(palette))
  map.addLayer(pathHighlightEndpointLayer(palette))
  addLayerForTileLayer(map, 'cell_sites', palette)
  addLayerForTileLayer(map, 'satellite_positions', palette)
  addLayerForTileLayer(map, 'stations', palette)
  addLayerForTileLayer(map, 'live_repeaters', palette)
  addLayerForTileLayer(map, 'live_aprs', palette)
  addLayerForTileLayer(map, 'mesh_nodes', palette)
  map.addLayer(sondeTrackLayer(palette))
  map.addLayer(sondeHaloLayer(palette))
  addLayerForTileLayer(map, 'live_sondes', palette)
  addLayerForTileLayer(map, 'web_sdrs', palette)
  map.addLayer(losLineLayer(palette))
  map.addLayer(losTargetLayer(palette))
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
  const btsClustersVisible = currentVisible && filters.showBtsClusters
  setLayerVisibility(map, LAYER_IDS.btsClusterCircles, btsClustersVisible)
  setLayerVisibility(
    map,
    LAYER_IDS.btsClusterLabels,
    btsClustersVisible && filters.showLabels,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.btsHeatmap,
    currentVisible && filters.showBtsHeatmap,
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
  const networkCitiesVisible =
    currentVisible && filters.showNetworkCities
  setLayerVisibility(
    map,
    LAYER_IDS.networkCityCircles,
    networkCitiesVisible,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.networkCityLabels,
    networkCitiesVisible && filters.showLabels,
  )
  const networkBoundariesVisible =
    currentVisible && filters.showNetworkCityBoundaries
  setLayerVisibility(
    map,
    LAYER_IDS.networkCityBoundaryFill,
    networkBoundariesVisible,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.networkCityBoundaryLines,
    networkBoundariesVisible,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.networkFacilityCircles,
    currentVisible && filters.showNetworkFacilities,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.networkIxpCircles,
    currentVisible && filters.showNetworkIxps,
  )
  const fiberRoutesVisible = currentVisible && filters.showFiberRoutes
  setLayerVisibility(
    map,
    LAYER_IDS.fiberRouteLines,
    fiberRoutesVisible,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.fiberRouteApproxLines,
    fiberRoutesVisible,
  )
  const submarineCablesVisible =
    currentVisible && filters.showSubmarineCables
  setLayerVisibility(
    map,
    LAYER_IDS.submarineCableLines,
    submarineCablesVisible,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.submarineCableApproxLines,
    submarineCablesVisible,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.submarineLandingCircles,
    currentVisible && filters.showSubmarineLandings,
  )
  const networkPerformanceVisible =
    currentVisible && filters.showNetworkPerformance
  setLayerVisibility(
    map,
    LAYER_IDS.networkPerformanceDeclared,
    networkPerformanceVisible,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.networkPerformanceMeasured,
    networkPerformanceVisible,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.networkCoverageFill,
    currentVisible && filters.showNetworkCoverage,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.networkAsnPresenceCircles,
    currentVisible && filters.showNetworkAsnPresence,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.networkOutageEventsCircles,
    currentVisible && filters.showNetworkOutageEvents,
  )
  const pathHighlightVisible =
    currentVisible && filters.showPathHighlight
  setLayerVisibility(map, LAYER_IDS.pathHighlightLines, pathHighlightVisible)
  setLayerVisibility(
    map,
    LAYER_IDS.pathHighlightApproxLines,
    pathHighlightVisible,
  )
  setLayerVisibility(
    map,
    LAYER_IDS.pathHighlightEndpoints,
    pathHighlightVisible,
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
