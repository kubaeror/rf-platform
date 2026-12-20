import { LORAWAN_PENDING_TITLE, LORAWAN_SOURCE_PENDING } from '@/lib/lorawan'
import { AMATEUR_PZK_ATTRIBUTION } from '@/features/amateur/amateur'
import { ATLAS_ATTRIBUTION } from '@/features/atlas/atlas'
import {
  CELESTRAK_ATTRIBUTION,
  SATELLITE_POSITIONS_LAYER_LABEL,
  SATELLITE_POSITIONS_MIN_ZOOM,
} from '@/features/satellites/satellitePositions'
import {
  CELLS_ATTRIBUTION,
  CELLS_LAYER_MIN_ZOOM,
} from '@/features/cells/cells'
import {
  BTS_OPENCELLID_ATTRIBUTION,
  BTS_OPENCELLID_LICENSE,
  BTS_UKE_LICENSE,
} from '@/features/bts/bts'
import {
  CLOUDFLARE_RADAR_SAMPLE_NOTE,
  COVERAGE_AGGREGATE_NOTE,
  COVERAGE_ATTRIBUTION,
  DECLARED_IXP_METRIC_NOTE,
  MEASURED_PERF_METRIC_NOTE,
  NETWORK_ATTRIBUTION,
  NETWORK_NONCOMMERCIAL_NOTE,
  PATH_APPROXIMATE_WARNING,
  PATH_COMPLETE_CAPACITY_NOTE,
  PATH_INCOMPLETE_CAPACITY_NOTE,
} from '@/features/network/network'
import type { MapFilters } from './mapUiState'

import {
  BTS_CLUSTERS_LAYER_LABEL,
  BTS_CLUSTERS_NOTE,
  BTS_HEATMAP_LAYER_LABEL,
  BTS_HEATMAP_NOTE,
} from './btsDensity'
import { LAYER_IDS } from './mapLayers'
import type { MapLayerKey } from './mapSearch'
import {
  ASN_PRESENCE_LOGICAL_NOTE,
  ASN_PRESENCE_NO_BGP_NOTE,
  NETWORK_DATA_ABSENCE_NOTE,
  NETWORK_DATA_INCOMPLETE_NOTE,
  NETWORK_ENRICHED_LAYER_LABELS,
  NETWORK_LAYER_LABELS,
  PATH_HIGHLIGHT_NOTICE,
  ROUTEVIEWS_ATTRIBUTION,
  CLOUDFLARE_RADAR_ATTRIBUTION,
  OONI_ATTRIBUTION,
  PCH_IXP_DIRECTORY_ATTRIBUTION,
} from './networkLayers'
import {
  OPEN_FIBRE_DATA_ATTRIBUTION_NOTE,
  ROUTE_APPROXIMATION_NOTE,
  ROUTE_LAYER_LABELS,
} from './routeLayers'
import {
  LANDING_PRECISION_NOTE,
  NETWORK_ROUTES_ATTRIBUTION,
} from '@/features/network/network'

export type LayerCategoryId =
  | 'connectivity'
  | 'infrastructure'
  | 'aviation-space'
  | 'environment'
  | 'maritime'
  | 'display'

export interface LayerCategory {
  id: LayerCategoryId
  label: string
}

export interface LayerDefinition {
  key: MapLayerKey
  filter: keyof MapFilters
  label: string
  title?: string
  pending?: boolean
  category: LayerCategoryId
  /** MapLibre style layer ids controlled by this toggle. */
  styleLayers: readonly string[]
  /** Indent child toggles whose parent must be enabled first. */
  parentKey?: MapLayerKey
  /** Wave 5 experimental layer exposed only when experimental_map_layers is on. */
  experimental?: boolean
}

export const LAYER_CATEGORIES: readonly LayerCategory[] = [
  { id: 'connectivity', label: 'Stacje i łączność' },
  { id: 'infrastructure', label: 'Infrastruktura i sieci' },
  { id: 'aviation-space', label: 'Lotnictwo i kosmos' },
  { id: 'environment', label: 'Środowisko i radiofonia' },
  { id: 'maritime', label: 'Morze' },
  { id: 'display', label: 'Wyświetlanie' },
]

/**
 * Single source of truth for the 48 map layer toggles. The labels are part of
 * the public accessible surface and must stay stable (Polish).
 */
export const LAYER_CATALOG: readonly LayerDefinition[] = [
  {
    key: 'stations',
    filter: 'showStations',
    label: 'Stacje',
    category: 'connectivity',
    styleLayers: [LAYER_IDS.stationCircles, LAYER_IDS.stationLabels],
  },
  {
    key: 'links',
    filter: 'showLinks',
    label: 'Łącza',
    category: 'connectivity',
    styleLayers: [LAYER_IDS.linkLines, LAYER_IDS.expiredLinkLines],
  },
  {
    key: 'bts',
    filter: 'showBtsSites',
    label: 'BTS (połączone)',
    title: `BTS (połączone) — UKE (${BTS_UKE_LICENSE}) i OpenCelliD (${BTS_OPENCELLID_LICENSE}). ${BTS_OPENCELLID_ATTRIBUTION}`,
    category: 'infrastructure',
    styleLayers: [LAYER_IDS.btsSiteCircles, LAYER_IDS.btsSiteLabels],
  },
  {
    key: 'bts-clusters',
    filter: 'showBtsClusters',
    label: BTS_CLUSTERS_LAYER_LABEL,
    title: `BTS — klastry (zoom < 10). ${BTS_CLUSTERS_NOTE} ${BTS_OPENCELLID_ATTRIBUTION}`,
    category: 'infrastructure',
    styleLayers: [LAYER_IDS.btsClusterCircles, LAYER_IDS.btsClusterLabels],
    experimental: true,
  },
  {
    key: 'network-sites',
    filter: 'showNetworkSites',
    label: 'BTS UKE (surowe / historyczne)',
    title:
      'UKE — surowe pozwolenia BTS (CC BY 4.0); warstwa diagnostyczna i historyczna',
    category: 'infrastructure',
    styleLayers: [LAYER_IDS.networkSiteCircles],
  },
  {
    key: 'network-cities',
    filter: 'showNetworkCities',
    label: NETWORK_LAYER_LABELS.cities,
    title: `${NETWORK_ATTRIBUTION}. ${NETWORK_NONCOMMERCIAL_NOTE} — ${NETWORK_DATA_INCOMPLETE_NOTE}.`,
    category: 'infrastructure',
    styleLayers: [LAYER_IDS.networkCityCircles, LAYER_IDS.networkCityLabels],
  },
  {
    key: 'network-city-boundaries',
    filter: 'showNetworkCityBoundaries',
    label: NETWORK_LAYER_LABELS.cityBoundaries,
    title: `${NETWORK_ATTRIBUTION}. ${NETWORK_NONCOMMERCIAL_NOTE} — ${NETWORK_DATA_INCOMPLETE_NOTE}.`,
    category: 'infrastructure',
    styleLayers: [
      LAYER_IDS.networkCityBoundaryFill,
      LAYER_IDS.networkCityBoundaryLines,
    ],
  },
  {
    key: 'network-facilities',
    filter: 'showNetworkFacilities',
    label: NETWORK_LAYER_LABELS.facilities,
    title: `${NETWORK_ATTRIBUTION}. ${NETWORK_NONCOMMERCIAL_NOTE} — ${NETWORK_DATA_INCOMPLETE_NOTE}.`,
    category: 'infrastructure',
    styleLayers: [LAYER_IDS.networkFacilityCircles],
  },
  {
    key: 'network-ixps',
    filter: 'showNetworkIxps',
    label: NETWORK_LAYER_LABELS.ixps,
    title: `${NETWORK_ATTRIBUTION}. ${NETWORK_NONCOMMERCIAL_NOTE} — ${NETWORK_DATA_INCOMPLETE_NOTE}.`,
    category: 'infrastructure',
    styleLayers: [LAYER_IDS.networkIxpCircles],
  },
  {
    key: 'fiber-routes',
    filter: 'showFiberRoutes',
    label: ROUTE_LAYER_LABELS.fiberRoutes,
    title: `${NETWORK_ROUTES_ATTRIBUTION}. ${ROUTE_APPROXIMATION_NOTE} ${OPEN_FIBRE_DATA_ATTRIBUTION_NOTE}`,
    category: 'infrastructure',
    styleLayers: [
      LAYER_IDS.fiberRouteLines,
      LAYER_IDS.fiberRouteApproxLines,
    ],
  },
  {
    key: 'submarine-cables',
    filter: 'showSubmarineCables',
    label: ROUTE_LAYER_LABELS.submarineCables,
    title: `${NETWORK_ROUTES_ATTRIBUTION}. ${ROUTE_APPROXIMATION_NOTE} ${OPEN_FIBRE_DATA_ATTRIBUTION_NOTE}`,
    category: 'infrastructure',
    styleLayers: [
      LAYER_IDS.submarineCableLines,
      LAYER_IDS.submarineCableApproxLines,
    ],
  },
  {
    key: 'submarine-landings',
    filter: 'showSubmarineLandings',
    label: ROUTE_LAYER_LABELS.submarineLandings,
    title: `${NETWORK_ROUTES_ATTRIBUTION}. ${LANDING_PRECISION_NOTE} ${ROUTE_APPROXIMATION_NOTE} ${OPEN_FIBRE_DATA_ATTRIBUTION_NOTE}`,
    category: 'infrastructure',
    styleLayers: [LAYER_IDS.submarineLandingCircles],
  },
  {
    key: 'network-performance',
    filter: 'showNetworkPerformance',
    label: NETWORK_ENRICHED_LAYER_LABELS.performance,
    title: `${NETWORK_ENRICHED_LAYER_LABELS.performance} — skale rozdzielone: deklarowana pojemność IXP (PeeringDB / PCH IXP Directory, Gb/s) i zmierzona przepustowość (M-Lab NDT CC0 / Speedtest by Ookla CC BY-NC-SA 4.0, Mbps). ${DECLARED_IXP_METRIC_NOTE} ${MEASURED_PERF_METRIC_NOTE} ${NETWORK_DATA_ABSENCE_NOTE}. ${NETWORK_DATA_INCOMPLETE_NOTE}.`,
    category: 'infrastructure',
    styleLayers: [
      LAYER_IDS.networkPerformanceDeclared,
      LAYER_IDS.networkPerformanceMeasured,
    ],
  },
  {
    key: 'network-coverage',
    filter: 'showNetworkCoverage',
    label: NETWORK_ENRICHED_LAYER_LABELS.coverage,
    title: `${NETWORK_ENRICHED_LAYER_LABELS.coverage} — ${COVERAGE_ATTRIBUTION}. ${COVERAGE_AGGREGATE_NOTE} ${NETWORK_DATA_ABSENCE_NOTE}. Domyślna metryka pokrycia: gigabit; wybrany wskaźnik zmienia kolor i legendę.`,
    category: 'infrastructure',
    styleLayers: [LAYER_IDS.networkCoverageFill],
  },
  {
    key: 'network-asn-presence',
    filter: 'showNetworkAsnPresence',
    label: NETWORK_ENRICHED_LAYER_LABELS.asnPresence,
    title: `${NETWORK_ENRICHED_LAYER_LABELS.asnPresence} — ${ROUTEVIEWS_ATTRIBUTION}; PeeringDB (AUP, użycie badawcze/niekomercyjne). ${ASN_PRESENCE_LOGICAL_NOTE}. ${ASN_PRESENCE_NO_BGP_NOTE} Liczba prefiksów: obserwowane/deklarowane lub „Brak danych”. ${NETWORK_DATA_ABSENCE_NOTE}.`,
    category: 'infrastructure',
    styleLayers: [LAYER_IDS.networkAsnPresenceCircles],
  },
  {
    key: 'network-outage-events',
    filter: 'showNetworkOutageEvents',
    label: NETWORK_ENRICHED_LAYER_LABELS.outageEvents,
    title: `${NETWORK_ENRICHED_LAYER_LABELS.outageEvents} — ${CLOUDFLARE_RADAR_ATTRIBUTION}, ${OONI_ATTRIBUTION}, ${PCH_IXP_DIRECTORY_ATTRIBUTION}. ${CLOUDFLARE_RADAR_SAMPLE_NOTE} ${NETWORK_DATA_ABSENCE_NOTE}.`,
    category: 'infrastructure',
    styleLayers: [LAYER_IDS.networkOutageEventsCircles],
  },
  {
    key: 'path-highlight',
    filter: 'showPathHighlight',
    label: NETWORK_ENRICHED_LAYER_LABELS.pathHighlight,
    title: `${NETWORK_ENRICHED_LAYER_LABELS.pathHighlight} — ${PATH_HIGHLIGHT_NOTICE}. ${PATH_APPROXIMATE_WARNING} ${PATH_COMPLETE_CAPACITY_NOTE} ${PATH_INCOMPLETE_CAPACITY_NOTE} ${NETWORK_DATA_ABSENCE_NOTE}.`,
    category: 'infrastructure',
    styleLayers: [
      LAYER_IDS.pathHighlightLines,
      LAYER_IDS.pathHighlightApproxLines,
      LAYER_IDS.pathHighlightEndpoints,
    ],
  },
  {
    key: 'repeaters',
    filter: 'showLiveRepeaters',
    label: 'Przemienniki',
    category: 'connectivity',
    styleLayers: [
      LAYER_IDS.liveRepeaterCircles,
      LAYER_IDS.liveRepeaterLabels,
    ],
  },
  {
    key: 'sondes',
    filter: 'showSondes',
    label: 'Sondy',
    category: 'connectivity',
    styleLayers: [
      LAYER_IDS.liveSondeCircles,
      LAYER_IDS.liveSondeLabels,
      LAYER_IDS.sondeTrackLine,
      LAYER_IDS.sondeHalo,
    ],
  },
  {
    key: 'aprs',
    filter: 'showAprs',
    label: 'APRS',
    category: 'connectivity',
    styleLayers: [LAYER_IDS.liveAprsCircles, LAYER_IDS.liveAprsLabels],
  },
  {
    key: 'mesh',
    filter: 'showMesh',
    label: 'Mesh',
    category: 'connectivity',
    styleLayers: [],
  },
  {
    key: 'meshtastic',
    filter: 'showMeshtastic',
    label: 'Meshtastic',
    category: 'connectivity',
    parentKey: 'mesh',
    styleLayers: [
      LAYER_IDS.meshNodeCirclesMeshtastic,
      LAYER_IDS.meshNodeLabelsMeshtastic,
    ],
  },
  {
    key: 'meshcore',
    filter: 'showMeshcore',
    label: 'MeshCore',
    category: 'connectivity',
    parentKey: 'mesh',
    styleLayers: [
      LAYER_IDS.meshNodeCirclesMeshcore,
      LAYER_IDS.meshNodeLabelsMeshcore,
    ],
  },
  {
    key: 'websdrs',
    filter: 'showWebSdrs',
    label: 'WebSDR',
    category: 'connectivity',
    styleLayers: [LAYER_IDS.webSdrCircles, LAYER_IDS.webSdrLabels],
  },
  {
    key: 'hotspots',
    filter: 'showHotspots',
    label: 'Hotspoty JST',
    category: 'infrastructure',
    styleLayers: [LAYER_IDS.externalSiteCircles],
  },
  {
    key: 'broadband',
    filter: 'showBroadband',
    label: 'SIIS 2020 (archiwalne)',
    category: 'infrastructure',
    styleLayers: [LAYER_IDS.broadbandSiteCircles],
  },
  {
    key: 'osm',
    filter: 'showOsm',
    label: 'OSM / społeczność',
    category: 'infrastructure',
    styleLayers: [LAYER_IDS.osmSiteCircles],
  },
  {
    key: 'airports',
    filter: 'showAirports',
    label: 'Lotniska',
    category: 'aviation-space',
    styleLayers: [LAYER_IDS.airportCircles, LAYER_IDS.airportLabels],
  },
  {
    key: 'navaids',
    filter: 'showNavaids',
    label: 'Navaidy',
    category: 'aviation-space',
    styleLayers: [LAYER_IDS.navaidCircles, LAYER_IDS.navaidLabels],
  },
  {
    key: 'airspaces',
    filter: 'showAirspaces',
    label: 'Przestrzeń powietrzna',
    category: 'aviation-space',
    styleLayers: [
      LAYER_IDS.airspaceFill,
      LAYER_IDS.airspaceLines,
      LAYER_IDS.airspaceLabels,
    ],
  },
  {
    key: 'lorawan',
    filter: 'showLorawanGateways',
    label: 'LoRaWAN',
    title: LORAWAN_PENDING_TITLE,
    pending: LORAWAN_SOURCE_PENDING,
    category: 'infrastructure',
    styleLayers: [
      LAYER_IDS.lorawanGatewayClusters,
      LAYER_IDS.lorawanGatewayCircles,
    ],
  },
  {
    key: 'drap-haf',
    filter: 'showDrapHaf',
    label: 'D-RAP HAF',
    title: 'HAF for 1 dB absorption (MHz) — NOAA SWPC (public domain)',
    category: 'environment',
    styleLayers: [LAYER_IDS.drapHaf],
  },
  {
    key: 'air-quality',
    filter: 'showAirQuality',
    label: 'Jakość powietrza',
    title: 'GIOŚ - EKOINFONET — indeks AQI 0–5 (CC BY 4.0)',
    category: 'environment',
    styleLayers: [LAYER_IDS.airQualityCircles],
  },
  {
    key: 'broadcast-dab',
    filter: 'showBroadcastSites',
    label: 'Radiofonia DAB+',
    title: 'UKE — pozwolenia radiowe DAB+ (CC BY 4.0, dane przetworzone)',
    category: 'environment',
    styleLayers: [LAYER_IDS.broadcastSiteCircles],
  },
  {
    key: 'broadcast-dvb',
    filter: 'showBroadcastDvbSites',
    label: 'Telewizja DVB-T',
    title: 'UKE — pozwolenia radiowe DVB-T/T2 (CC BY 4.0, dane przetworzone)',
    category: 'environment',
    styleLayers: [LAYER_IDS.broadcastDvbSiteCircles],
  },
  {
    key: 'amateur-nodes',
    filter: 'showAmateurNodes',
    label: 'Repeatery społecznościowe',
    title: `PZK — mapa przemienników (${AMATEUR_PZK_ATTRIBUTION})`,
    category: 'connectivity',
    styleLayers: [LAYER_IDS.amateurNodeCircles],
  },
  {
    key: 'maritime-zones',
    filter: 'showMaritimeZones',
    label: 'Strefy morskie',
    title:
      'SIPAM — EEZ, morze terytorialne, strefa przyległa, linia podstawowa (CC BY 3.0 PL)',
    category: 'maritime',
    styleLayers: [LAYER_IDS.maritimeZoneFill, LAYER_IDS.maritimeZoneLines],
  },
  {
    key: 'maritime-ports',
    filter: 'showMaritimePorts',
    label: 'Porty i przystanie',
    title: 'SIPAM — porty, redy i mariny (CC BY 3.0 PL)',
    category: 'maritime',
    styleLayers: [
      LAYER_IDS.maritimePortFill,
      LAYER_IDS.maritimePortLines,
      LAYER_IDS.maritimePortCircles,
    ],
  },
  {
    key: 'maritime-features',
    filter: 'showMaritimeFeatures',
    label: 'Bezpieczeństwo i infrastruktura',
    title:
      'SIPAM — wraki, strefy, szlaki, kable i farmy wiatrowe (CC BY 3.0 PL)',
    category: 'maritime',
    styleLayers: [
      LAYER_IDS.maritimeFeatureAreaFill,
      LAYER_IDS.maritimeFeatureAreaLines,
      LAYER_IDS.maritimeFeatureRouteLines,
      LAYER_IDS.maritimeFeatureCableLines,
      LAYER_IDS.maritimeFeatureWreckCircles,
    ],
  },
  {
    key: 'maritime-bathymetry',
    filter: 'showMaritimeBathymetry',
    label: 'Batymetria (EMODnet)',
    title: 'EMODnet DTM 2024 — nie do nawigacji (CC BY 4.0)',
    category: 'maritime',
    styleLayers: [LAYER_IDS.bathymetryLines],
  },
  {
    key: 'seabed-habitats',
    filter: 'showSeabedHabitats',
    label: 'Siedliska denne (EMODnet)',
    title:
      'EMODnet Seabed Habitats — EUSeaMap 2025, dane modelowane (CC BY 4.0)',
    category: 'maritime',
    styleLayers: [
      LAYER_IDS.seabedHabitatFill,
      LAYER_IDS.seabedHabitatLines,
    ],
  },
  {
    key: 'human-activities',
    filter: 'showHumanActivities',
    label: 'Aktywność człowieka (EMODnet)',
    title:
      'EMODnet Human Activities — farmy wiatrowe, rurociągi, porty (CC BY 4.0)',
    category: 'maritime',
    styleLayers: [
      LAYER_IDS.humanActivityAreaFill,
      LAYER_IDS.humanActivityAreaLines,
      LAYER_IDS.humanActivityPipelineLines,
      LAYER_IDS.humanActivityPointCircles,
    ],
  },
  {
    key: 'atlas-probes',
    filter: 'showAtlasProbes',
    label: 'RIPE Atlas probes',
    title: `${ATLAS_ATTRIBUTION} — lokalizacje przybliżone`,
    category: 'infrastructure',
    styleLayers: [LAYER_IDS.atlasProbeCircles],
  },
  {
    key: 'cell-sites',
    filter: 'showCellSites',
    label: 'OpenCelliD (surowe)',
    title: `${CELLS_ATTRIBUTION} — pozycje szacowane, widoczne od poziomu zbliżenia ${CELLS_LAYER_MIN_ZOOM}`,
    category: 'infrastructure',
    styleLayers: [LAYER_IDS.cellSiteCircles],
  },
  {
    key: 'satellite-positions',
    filter: 'showSatellitePositions',
    label: SATELLITE_POSITIONS_LAYER_LABEL,
    title: `${CELESTRAK_ATTRIBUTION} — pozycje SGP4, widoczne od poziomu zbliżenia ${SATELLITE_POSITIONS_MIN_ZOOM}`,
    category: 'aviation-space',
    styleLayers: [LAYER_IDS.satellitePositionCircles],
  },
  {
    key: 'bts-heatmap',
    filter: 'showBtsHeatmap',
    label: BTS_HEATMAP_LAYER_LABEL,
    title: `BTS — zagęszczenie (heatmapa). ${BTS_HEATMAP_NOTE} ${BTS_OPENCELLID_ATTRIBUTION}`,
    category: 'display',
    styleLayers: [LAYER_IDS.btsHeatmap],
    experimental: true,
  },
  {
    key: 'maidenhead-grid',
    filter: 'showMaidenheadGrid',
    label: 'Siatka Maidenhead',
    title:
      'Siatka lokatorów Maidenhead (2/4/6 znaków) — niezależna od danych, widoczna także w trybie historycznym',
    category: 'display',
    styleLayers: [
      LAYER_IDS.maidenheadGridLines,
      LAYER_IDS.maidenheadGridLabels,
    ],
    experimental: true,
  },
  {
    key: 'labels',
    filter: 'showLabels',
    label: 'Etykiety',
    category: 'display',
    styleLayers: [],
  },
]

export const LAYER_BY_KEY: Readonly<Record<MapLayerKey, LayerDefinition>> =
  Object.fromEntries(
    LAYER_CATALOG.map((layer) => [layer.key, layer]),
  ) as Record<MapLayerKey, LayerDefinition>

const STYLE_LAYER_CATALOG = new Map<string, LayerDefinition>()
for (const layer of LAYER_CATALOG) {
  for (const styleLayer of layer.styleLayers) {
    STYLE_LAYER_CATALOG.set(styleLayer, layer)
  }
}

/**
 * Map paired style layers (e.g. circles + labels) onto one canonical layer id
 * so visible features are not listed twice.
 */
const CANONICAL_LAYER_IDS: Readonly<Record<string, string>> = {
  [LAYER_IDS.stationLabels]: LAYER_IDS.stationCircles,
  [LAYER_IDS.btsSiteLabels]: LAYER_IDS.btsSiteCircles,
  [LAYER_IDS.btsClusterLabels]: LAYER_IDS.btsClusterCircles,
  [LAYER_IDS.airportLabels]: LAYER_IDS.airportCircles,
  [LAYER_IDS.navaidLabels]: LAYER_IDS.navaidCircles,
  [LAYER_IDS.airspaceLines]: LAYER_IDS.airspaceFill,
  [LAYER_IDS.airspaceLabels]: LAYER_IDS.airspaceFill,
  [LAYER_IDS.lorawanGatewayClusters]: LAYER_IDS.lorawanGatewayCircles,
  [LAYER_IDS.meshNodeLabelsMeshtastic]: LAYER_IDS.meshNodeCirclesMeshtastic,
  [LAYER_IDS.meshNodeLabelsMeshcore]: LAYER_IDS.meshNodeCirclesMeshcore,
  [LAYER_IDS.liveRepeaterLabels]: LAYER_IDS.liveRepeaterCircles,
  [LAYER_IDS.liveSondeLabels]: LAYER_IDS.liveSondeCircles,
  [LAYER_IDS.liveAprsLabels]: LAYER_IDS.liveAprsCircles,
  [LAYER_IDS.webSdrLabels]: LAYER_IDS.webSdrCircles,
  [LAYER_IDS.maritimeZoneLines]: LAYER_IDS.maritimeZoneFill,
  [LAYER_IDS.maritimePortFill]: LAYER_IDS.maritimePortCircles,
  [LAYER_IDS.maritimePortLines]: LAYER_IDS.maritimePortCircles,
  [LAYER_IDS.maritimeFeatureAreaLines]: LAYER_IDS.maritimeFeatureAreaFill,
  [LAYER_IDS.seabedHabitatLines]: LAYER_IDS.seabedHabitatFill,
  [LAYER_IDS.humanActivityAreaLines]: LAYER_IDS.humanActivityAreaFill,
}

export function canonicalFeatureLayerId(layerId: string): string {
  return CANONICAL_LAYER_IDS[layerId] ?? layerId
}

export function layerLabelForStyleLayer(layerId: string): string | null {
  return (
    STYLE_LAYER_CATALOG.get(layerId)?.label ??
    STYLE_LAYER_CATALOG.get(canonicalFeatureLayerId(layerId))?.label ??
    null
  )
}

export function layerDefinitionForStyleLayer(
  layerId: string,
): LayerDefinition | null {
  return (
    STYLE_LAYER_CATALOG.get(layerId) ??
    STYLE_LAYER_CATALOG.get(canonicalFeatureLayerId(layerId)) ??
    null
  )
}

export function layersByCategory(
  categoryId: LayerCategoryId,
): LayerDefinition[] {
  return LAYER_CATALOG.filter((layer) => layer.category === categoryId)
}

const EXPERIMENTAL_LAYER_DEFINITIONS = LAYER_CATALOG.filter(
  (layer) => layer.experimental === true,
)

/** Experimental Wave 5 layers gated by the `experimental_map_layers` flag. */
export const EXPERIMENTAL_LAYER_KEYS: readonly MapLayerKey[] =
  EXPERIMENTAL_LAYER_DEFINITIONS.map((layer) => layer.key)

export function isExperimentalLayer(key: MapLayerKey): boolean {
  return EXPERIMENTAL_LAYER_KEYS.includes(key)
}

/** Layer catalog visible for the current `experimental_map_layers` flag. */
export function visibleLayerCatalog(
  experimentalMapLayers: boolean,
): readonly LayerDefinition[] {
  return experimentalMapLayers
    ? LAYER_CATALOG
    : LAYER_CATALOG.filter((layer) => !layer.experimental)
}

/** Drop experimental filters when the flag is off so hidden layers never render. */
export function filterExperimentalLayers(
  filters: MapFilters,
  experimentalMapLayers: boolean,
): MapFilters {
  if (experimentalMapLayers) {
    return filters
  }

  const next = { ...filters } as unknown as Record<string, unknown>
  for (const layer of EXPERIMENTAL_LAYER_DEFINITIONS) {
    if (typeof next[layer.filter] === 'boolean') {
      next[layer.filter] = false
    }
  }
  return next as unknown as MapFilters
}
