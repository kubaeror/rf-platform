import type { Feature, FeatureCollection, LineString, Point } from 'geojson'

import {
  CLOUDFLARE_RADAR_SAMPLE_NOTE,
  COVERAGE_AGGREGATE_NOTE,
  DECLARED_IXP_CAPACITY_NOTE,
  DECLARED_IXP_METRIC_NOTE,
  EUROSTAT_GISCO_BOUNDARY_ATTRIBUTION,
  MEASURED_PERF_METRIC_NOTE,
  PATH_APPROXIMATE_WARNING,
  PATH_COMPLETE_CAPACITY_NOTE,
  PATH_INCOMPLETE_CAPACITY_NOTE,
  PEERINGDB_ATTRIBUTION_NOTE,
  boundaryTypeLabel,
  pathSourceLabel,
} from '@/features/network/network'
import type { NetworkPath } from '@/types/api'

import {
  COVERAGE_METRICS,
  COVERAGE_METRIC_PROPERTIES,
  DEFAULT_COVERAGE_METRIC,
  coverageMetricProperty,
  isCoverageMetric,
  type CoverageMetric,
} from './mapConfig'
import { getMapPalette, type MapPalette } from './mapPalette'

export {
  COVERAGE_METRICS,
  COVERAGE_METRIC_PROPERTIES,
  DEFAULT_COVERAGE_METRIC,
  coverageMetricProperty,
  isCoverageMetric,
  type CoverageMetric,
}

/** MVT zoom gates shared by the network layer definitions and source specs. */
export const NETWORK_CITIES_MIN_ZOOM = 4
export const NETWORK_CITY_BOUNDARIES_MIN_ZOOM = 5
export const NETWORK_FACILITIES_MIN_ZOOM = 5
export const NETWORK_IXPS_MIN_ZOOM = 4
export const NETWORK_CITY_LABELS_MIN_ZOOM = 7
/** Wave 7 enriched MVT layer zoom gates (shared with source specs). */
export const NETWORK_PERFORMANCE_MIN_ZOOM = 4
export const NETWORK_COVERAGE_MIN_ZOOM = 5
export const NETWORK_ASN_PRESENCE_MIN_ZOOM = 4
export const NETWORK_OUTAGE_EVENTS_MIN_ZOOM = 3

/** City marker radii: interpolated by zoom and population/facility weight. */
export const NETWORK_CITY_MIN_RADIUS = 4
export const NETWORK_CITY_MAX_RADIUS = 12
/** Facility circles grow from 5 to 6 px; IXP circles stay slightly larger. */
export const NETWORK_FACILITY_MIN_RADIUS = 5
export const NETWORK_FACILITY_MAX_RADIUS = 6
export const NETWORK_IXP_RADIUS = 6

/** Exact layer-manager labels for the four Europe network map layers. */
export const NETWORK_LAYER_LABELS = {
  cities: 'Miasta — sieć',
  cityBoundaries: 'Granice miast / obszary miejskie',
  facilities: 'Centra danych i obiekty',
  ixps: 'Punkty wymiany (IXP)',
} as const

/** Exact layer-manager labels for the five Wave 7 enriched layers. */
export const NETWORK_ENRICHED_LAYER_LABELS = {
  performance: 'Wydajność i pojemność IXP',
  coverage: 'Pokrycie krajowe',
  asnPresence: 'Obecność ASN (logiczna)',
  outageEvents: 'Awarie/ruch',
  pathHighlight: 'Podświetlenie ścieżki',
} as const

export const PATH_HIGHLIGHT_LAYER_LABEL =
  NETWORK_ENRICHED_LAYER_LABELS.pathHighlight
export const NETWORK_DATA_ABSENCE_NOTE = 'Brak danych ≠ brak zjawiska'

export const ASN_PRESENCE_LOGICAL_NOTE =
  'Obecność logiczna ASN — nie fizyczna trasa'
export const ASN_PRESENCE_NO_BGP_NOTE =
  'Warstwa pokazuje wyłącznie obecność logiczną ASN w mieście — bez rysowania krawędzi BGP.'
export const PATH_HIGHLIGHT_NOTICE =
  'Ścieżka analityczna — nie plan trasy'
export const EXTERNAL_LANDING_LABEL = 'Punkt zewnętrzny poza Europą'

export const COVERAGE_METRIC_LABELS: Readonly<Record<CoverageMetric, string>> =
  {
    gigabit: 'Gigabit (≥1 Gb/s)',
    ftth: 'Światłowód FTTH',
    '5g': '5G',
    fwa: 'FWA (dostęp bezprzewodowy)',
  }

export const ROUTEVIEWS_ATTRIBUTION =
  'RouteViews (CC BY 4.0, University of Oregon)'
export const CLOUDFLARE_RADAR_ATTRIBUTION =
  'Cloudflare Radar (CC BY-NC 4.0, użycie niekomercyjne/badawcze)'
export const OONI_ATTRIBUTION =
  'OONI (CC BY-NC-SA 4.0, agregaty kraj/ASN, tylko niekomercyjnie)'
export const PCH_IXP_DIRECTORY_ATTRIBUTION =
  'PCH IXP Directory (CC BY-NC-SA 3.0)'
export const ARCEP_ATTRIBUTION = 'ARCEP — Licence Ouverte'
export const OFCOM_ATTRIBUTION =
  '© Ofcom — Connected Nations (OGL v3.0)'
export const RTR_BREITBANDATLAS_ATTRIBUTION =
  'Breitbandatlas — © RTR-GmbH/Breitbandbüro (CC BY 3.0 AT)'
export const ANACOM_ATTRIBUTION = 'ANACOM — GEO.ANACOM (CC BY 4.0)'
export const HELCOM_ATTRIBUTION = 'HELCOM HOLAS 3 (CC-BY)'
export const WRI_AQUEDUCT_ATTRIBUTION = 'WRI Aqueduct 4.0 (CC BY 4.0)'
export const WRI_POWER_PLANT_ATTRIBUTION =
  'WRI Global Power Plant Database v1.3.0 (CC BY 4.0)'
export const GLOBAL_SOLAR_WIND_ATLAS_ATTRIBUTION =
  'Global Solar Atlas / Global Wind Atlas (CC BY 4.0)'

export const NETWORK_ENRICHMENT_SOURCE_LINKS = {
  peeringdb: 'https://www.peeringdb.com/aup',
  routeviews: 'https://www.routeviews.org/routeviews/',
  cloudflareRadar: 'https://developers.cloudflare.com/radar/',
  ooni: 'https://ooni.org/',
  pch: 'https://www.pch.net/ixp/data',
  arcep: 'https://www.data.gouv.fr/datasets/mon-reseau-mobile',
  ofcom: 'https://www.ofcom.org.uk/about-ofcom/our-research/opendata',
  rtr: 'https://www.data.gv.at/breitbandatlas',
  anacom: 'https://www.anacom.pt/',
  mlaB: 'https://www.measurementlab.net/',
  ookla: 'https://www.speedtest.net/',
  helcom: 'https://helcom.fi/',
  wriAqueduct: 'https://www.wri.org/aqueduct',
  wriPowerPlants: 'https://datasets.wri.org/dataset/globalpowerplantdatabase',
  globalSolarAtlas: 'https://globalsolaratlas.info/',
  globalWindAtlas: 'https://globalwindatlas.info/',
} as const

/** Caveat shown in every network layer title/legend. */
export const NETWORK_DATA_INCOMPLETE_NOTE =
  'dane źródłowe mogą być niepełne'

/** Shown when a facility or IXP only has a city-centroid location. */
export const NETWORK_CITY_LOCATION_WARNING =
  'Lokalizacja przybliżona — punkt miasta, nie dokładny adres obiektu.'

export const NETWORK_GEONAMES_ATTRIBUTION = '© GeoNames (CC BY 4.0)'
export const NETWORK_GHSL_ATTRIBUTION =
  '© European Union, JRC — GHSL UCDB R2024A (CC BY 4.0)'
export const NETWORK_OSM_ATTRIBUTION =
  '© OpenStreetMap contributors (ODbL)'
export const NETWORK_GISCO_ATTRIBUTION = `${EUROSTAT_GISCO_BOUNDARY_ATTRIBUTION}; Eurostat/GISCO`
export const NETWORK_GISCO_NONCOMMERCIAL_NOTE =
  'Eurostat/GISCO — użycie wyłącznie niekomercyjne.'
export const NETWORK_PEERINGDB_ATTRIBUTION = 'PeeringDB'
export const NETWORK_PEERINGDB_AUP_URL =
  'https://www.peeringdb.com/aup'
export const NETWORK_PEERINGDB_AUP_NOTE =
  'AUP: użycie badawcze/niekomercyjne, bez bulk pass-on; pełna atrybucja'
export const NETWORK_WIKIDATA_ATTRIBUTION = 'Wikidata (CC0)'

export const NETWORK_GEOGRAPHIC_SOURCE_LINKS = {
  geonames: 'https://www.geonames.org/',
  ghsl: 'https://ghsl.jrc.ec.europa.eu/ghs_ucdb_2024.php',
  osm: 'https://www.openstreetmap.org/copyright',
  gisco:
    'https://ec.europa.eu/eurostat/web/gisco/geodata/statistical-units',
} as const

export const NETWORK_OPERATOR_SOURCE_LINKS = {
  peeringdb: NETWORK_PEERINGDB_AUP_URL,
  osm: NETWORK_GEOGRAPHIC_SOURCE_LINKS.osm,
  wikidata: 'https://www.wikidata.org/',
} as const

/** Full PeeringDB legal note combining the attribution name and AUP terms. */
export const NETWORK_PEERINGDB_FULL_NOTE = `${PEERINGDB_ATTRIBUTION_NOTE}. ${NETWORK_PEERINGDB_AUP_NOTE}.`

export type NetworkLegendKey =
  | 'cities'
  | 'cityBoundaries'
  | 'facilities'
  | 'ixps'

export interface NetworkLegendItem {
  key: string
  label: string
  swatch: string
  shape: 'dot' | 'bar' | 'dashed'
}

export interface NetworkLegendSection {
  key: NetworkLegendKey
  title: string
  testId: string
  items: NetworkLegendItem[]
  notes: string[]
}

/**
 * Build the colour/size legend for the four Europe network layers. Colours
 * always come from the active theme palette so light/dark contrast holds.
 */
export function networkLayerLegend(
  palette: MapPalette = getMapPalette('light'),
): NetworkLegendSection[] {
  return [
    {
      key: 'cities',
      title: NETWORK_LAYER_LABELS.cities,
      testId: 'network-cities-legend',
      items: [
        {
          key: 'city-small',
          label:
            'Miasto — mniejsza populacja i mniej obiektów (mniejszy punkt)',
          swatch: palette.networkCity,
          shape: 'dot',
        },
        {
          key: 'city-large',
          label:
            'Miasto — większa populacja lub więcej obiektów (większy punkt)',
          swatch: palette.networkCity,
          shape: 'dot',
        },
      ],
      notes: [
        'Rozmiar punktu zależy od populacji i liczby obiektów; etykiety miast są widoczne od poziomu zbliżenia 7.',
      ],
    },
    {
      key: 'cityBoundaries',
      title: NETWORK_LAYER_LABELS.cityBoundaries,
      testId: 'network-city-boundaries-legend',
      items: [
        {
          key: 'boundary',
          label:
            'Granica administracyjna / obszar miejski — intensywność zależna od typu granicy',
          swatch: palette.networkBoundary,
          shape: 'bar',
        },
      ],
      notes: [
        `Typy granic: ${(
          ['ADMIN', 'URBAN_AREA', 'METRO', 'MUNICIPALITY'] as const
        )
          .map((code) => boundaryTypeLabel(code))
          .join(', ')}; warstwa widoczna od poziomu zbliżenia 5.`,
      ],
    },
    {
      key: 'facilities',
      title: NETWORK_LAYER_LABELS.facilities,
      testId: 'network-facilities-legend',
      items: [
        {
          key: 'facility',
          label: 'Centrum danych lub inny obiekt sieciowy',
          swatch: palette.networkFacility,
          shape: 'dot',
        },
      ],
      notes: [
        'Promień punktu 5–6 px; warstwa widoczna od poziomu zbliżenia 5.',
      ],
    },
    {
      key: 'ixps',
      title: NETWORK_LAYER_LABELS.ixps,
      testId: 'network-ixps-legend',
      items: [
        {
          key: 'ixp',
          label: 'Punkt wymiany ruchu (IXP)',
          swatch: palette.networkIxp,
          shape: 'dot',
        },
      ],
      notes: [
        'Warstwa widoczna od poziomu zbliżenia 4.',
        DECLARED_IXP_CAPACITY_NOTE,
      ],
    },
  ]
}


export type NetworkEnrichmentLegendKey =
  | 'performance'
  | 'coverage'
  | 'asnPresence'
  | 'outageEvents'
  | 'pathHighlight'

export interface NetworkEnrichmentLegendSection {
  key: NetworkEnrichmentLegendKey
  title: string
  testId: string
  items: NetworkLegendItem[]
  notes: string[]
}

/** Legends for the enriched network layers, always using the active palette. */
export function networkEnrichmentLegend(
  palette: MapPalette = getMapPalette('light'),
  coverageMetric: CoverageMetric = DEFAULT_COVERAGE_METRIC,
): NetworkEnrichmentLegendSection[] {
  const metricLabel =
    COVERAGE_METRIC_LABELS[coverageMetric] ??
    COVERAGE_METRIC_LABELS[DEFAULT_COVERAGE_METRIC]
  const metricProperty = coverageMetricProperty(coverageMetric)
  return [
    {
      key: 'performance',
      title: NETWORK_ENRICHED_LAYER_LABELS.performance,
      testId: 'network-performance-legend',
      items: [
        {
          key: 'declared',
          label: 'Deklarowana pojemność IXP — skala Gb/s (fiolet)',
          swatch: palette.networkPerformanceDeclared,
          shape: 'dot',
        },
        {
          key: 'measured',
          label: 'Zmierzona przepustowość — skala Mbps (błękit)',
          swatch: palette.networkPerformanceMeasured,
          shape: 'dot',
        },
      ],
      notes: [
        DECLARED_IXP_METRIC_NOTE,
        MEASURED_PERF_METRIC_NOTE,
        'Skale są rozdzielone: deklarowana pojemność IXP w Gb/s i zmierzony pomiar last-mile w Mbps nigdy nie są łączone w jedną skalę.',
        NETWORK_DATA_ABSENCE_NOTE,
      ],
    },
    {
      key: 'coverage',
      title: NETWORK_ENRICHED_LAYER_LABELS.coverage,
      testId: 'network-coverage-legend',
      items: [
        {
          key: 'metric',
          label: `${metricLabel} — jednostka % (${metricProperty})`,
          swatch: palette.networkCoverage.tech[coverageMetric],
          shape: 'bar',
        },
        {
          key: 'low',
          label: '0% — niskie pokrycie',
          swatch: palette.networkCoverage.ramp[0],
          shape: 'bar',
        },
        {
          key: 'mid',
          label: '50% — średnie pokrycie',
          swatch: palette.networkCoverage.ramp[1],
          shape: 'bar',
        },
        {
          key: 'high',
          label: '100% — wysokie pokrycie',
          swatch: palette.networkCoverage.ramp[2],
          shape: 'bar',
        },
        {
          key: 'missing',
          label: 'Brak danych — neutralny kolor',
          swatch: palette.networkCoverage.missing,
          shape: 'dot',
        },
      ],
      notes: [
        `Metryka z URL coverageMetric: ${metricLabel} · jednostka: %.`,
        COVERAGE_AGGREGATE_NOTE,
        NETWORK_DATA_ABSENCE_NOTE,
      ],
    },
    {
      key: 'asnPresence',
      title: NETWORK_ENRICHED_LAYER_LABELS.asnPresence,
      testId: 'network-asn-presence-legend',
      items: [
        {
          key: 'asn-presence',
          label: 'Obecność logiczna ASN w mieście (punkt miasta)',
          swatch: palette.networkAsnPresence,
          shape: 'dot',
        },
      ],
      notes: [
        ASN_PRESENCE_LOGICAL_NOTE,
        ASN_PRESENCE_NO_BGP_NOTE,
        'Liczba IXP oraz liczba prefiksów (obserwowane lub deklarowane; w braku danych „Brak danych”, nigdy zero).',
        NETWORK_DATA_ABSENCE_NOTE,
      ],
    },
    {
      key: 'outageEvents',
      title: NETWORK_ENRICHED_LAYER_LABELS.outageEvents,
      testId: 'network-outage-events-legend',
      items: [
        {
          key: 'critical',
          label: 'Krytyczny',
          swatch: palette.networkOutage.critical,
          shape: 'dot',
        },
        {
          key: 'high',
          label: 'Wysoki',
          swatch: palette.networkOutage.high,
          shape: 'dot',
        },
        {
          key: 'medium',
          label: 'Średni',
          swatch: palette.networkOutage.medium,
          shape: 'dot',
        },
        {
          key: 'low',
          label: 'Niski',
          swatch: palette.networkOutage.low,
          shape: 'dot',
        },
        {
          key: 'unknown',
          label: 'Nieznany',
          swatch: palette.networkOutage.unknown,
          shape: 'dot',
        },
      ],
      notes: [CLOUDFLARE_RADAR_SAMPLE_NOTE, NETWORK_DATA_ABSENCE_NOTE],
    },
    {
      key: 'pathHighlight',
      title: NETWORK_ENRICHED_LAYER_LABELS.pathHighlight,
      testId: 'path-highlight-legend',
      items: [
        {
          key: 'path-solid',
          label: 'Odcinek z geometrią źródłową (linia ciągła)',
          swatch: palette.pathHighlight.line,
          shape: 'bar',
        },
        {
          key: 'path-approx',
          label: 'Odcinek przybliżony miasto–miasto (linia przerywana)',
          swatch: palette.pathHighlight.approximate,
          shape: 'dashed',
        },
        {
          key: 'path-endpoint',
          label: 'Punkty końcowe ścieżki',
          swatch: palette.pathHighlight.endpoint,
          shape: 'dot',
        },
      ],
      notes: [
        PATH_HIGHLIGHT_NOTICE,
        PATH_APPROXIMATE_WARNING,
        PATH_COMPLETE_CAPACITY_NOTE,
        PATH_INCOMPLETE_CAPACITY_NOTE,
        NETWORK_DATA_ABSENCE_NOTE,
      ],
    },
  ]
}

function validCoordinate(value: unknown): value is [number, number] {
  return (
    Array.isArray(value) &&
    value.length >= 2 &&
    typeof value[0] === 'number' &&
    Number.isFinite(value[0]) &&
    typeof value[1] === 'number' &&
    Number.isFinite(value[1]) &&
    value[0] >= -180 &&
    value[0] <= 180 &&
    value[1] >= -90 &&
    value[1] <= 90
  )
}

function finiteNumberOrNull(value: unknown): number | null {
  if (typeof value === 'number' && Number.isFinite(value)) {
    return value
  }
  if (typeof value === 'string' && value.trim() !== '') {
    const parsed = Number(value)
    if (Number.isFinite(parsed)) {
      return parsed
    }
  }
  return null
}

function pathSourceKeysValue(value: unknown): string {
  const list = Array.isArray(value)
    ? value
    : typeof value === 'string'
      ? value.split(',')
      : []
  const labels = list
    .map((entry) => pathSourceLabel(entry))
    .filter((entry) => entry !== 'Brak danych' && entry !== 'Nieznane źródło')
  return [...new Set(labels)].join(', ')
}

/**
 * Build GeoJSON for the client-side path highlight: one LineString per
 * segment plus endpoint Point features. Only safe allowlisted fields are
 * copied into properties; geometry coordinates stay in geometry and are never
 * duplicated into popup properties.
 */
export function pathHighlightFeatureCollection(
  path: NetworkPath | null,
): FeatureCollection<LineString | Point> {
  const features: Feature<LineString | Point>[] = []
  if (!path || !Array.isArray(path.segments) || path.segments.length === 0) {
    return { type: 'FeatureCollection', features }
  }

  const shared = {
    logical_notice: PATH_HIGHLIGHT_NOTICE,
    approximate_warning: PATH_APPROXIMATE_WARNING,
    complete_capacity_note: path.complete_capacity
      ? PATH_COMPLETE_CAPACITY_NOTE
      : PATH_INCOMPLETE_CAPACITY_NOTE,
    hops: path.hops,
    total_length_km: finiteNumberOrNull(path.total_length_km),
    bottleneck_capacity_gbps: finiteNumberOrNull(
      path.bottleneck_capacity_gbps,
    ),
    complete_capacity: path.complete_capacity === true,
    has_approximate_segment: path.has_approximate_segment === true,
    source_keys: pathSourceKeysValue(path.source_keys),
  }

  const segments: Array<{
    segment: NetworkPath['segments'][number]
    coords: [number, number][]
  }> = []
  for (const segment of path.segments) {
    const geometry = segment.geometry as
      | { type?: unknown; coordinates?: unknown }
      | null
      | undefined
    const rawCoords =
      geometry?.type === 'LineString' && Array.isArray(geometry.coordinates)
        ? geometry.coordinates
        : []
    const coords = rawCoords
      .filter(validCoordinate)
      .map((entry) => [entry[0], entry[1]] as [number, number])
    segments.push({ segment, coords })
    if (coords.length < 2) {
      continue
    }
    features.push({
      type: 'Feature',
      geometry: { type: 'LineString', coordinates: coords },
      properties: {
        ...shared,
        kind: 'segment',
        name: segment.route_name || 'Odcinek ścieżki',
        segment_id: finiteNumberOrNull(segment.segment_id),
        route_id: finiteNumberOrNull(segment.route_id),
        route_name: segment.route_name || null,
        route_type: segment.route_type || null,
        from_name: segment.from_name || null,
        to_name: segment.to_name || null,
        from_country_code: segment.from_country_code ?? null,
        to_country_code: segment.to_country_code ?? null,
        length_km: finiteNumberOrNull(segment.length_km),
        capacity_gbps: finiteNumberOrNull(segment.capacity_gbps),
        fiber_pairs: finiteNumberOrNull(segment.fiber_pairs),
        is_approximate: segment.is_approximate === true,
        geometry_kind: segment.geometry_kind || null,
      },
    })
  }

  const firstWithCoords = segments.find((entry) => entry.coords.length > 0)
  const lastWithCoords = [...segments].reverse().find((entry) => entry.coords.length > 0)
  if (firstWithCoords && lastWithCoords) {
    const first = firstWithCoords
    const last = lastWithCoords
    const fromCoord = first.coords[0]!
    const toCoord = last.coords[last.coords.length - 1]!
    const endpoints = [
      {
        endpoint: 'from',
        label: 'Początek ścieżki',
        coord: fromCoord,
        name: first.segment.from_name || 'Początek ścieżki',
        country: first.segment.from_country_code ?? null,
      },
      {
        endpoint: 'to',
        label: 'Koniec ścieżki',
        coord: toCoord,
        name: last.segment.to_name || 'Koniec ścieżki',
        country: last.segment.to_country_code ?? null,
      },
    ]
    for (const point of endpoints) {
      features.push({
        type: 'Feature',
        geometry: { type: 'Point', coordinates: point.coord },
        properties: {
          ...shared,
          kind: 'endpoint',
          endpoint: point.endpoint,
          endpoint_label: point.label,
          name: point.name,
          country_code: point.country,
        },
      })
    }
  }

  return { type: 'FeatureCollection', features }
}
