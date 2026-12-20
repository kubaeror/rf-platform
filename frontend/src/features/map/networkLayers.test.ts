import { describe, expect, it } from 'vitest'

import {
  CLOUDFLARE_RADAR_SAMPLE_NOTE,
  COVERAGE_AGGREGATE_NOTE,
  DECLARED_IXP_METRIC_NOTE,
  MEASURED_PERF_METRIC_NOTE,
  PATH_APPROXIMATE_WARNING,
  PATH_COMPLETE_CAPACITY_NOTE,
  PATH_INCOMPLETE_CAPACITY_NOTE,
} from '@/features/network/network'
import type { NetworkPath } from '@/types/api'

import { getMapPalette, type MapPalette } from './mapPalette'
import {
  ASN_PRESENCE_LOGICAL_NOTE,
  ASN_PRESENCE_NO_BGP_NOTE,
  COVERAGE_METRIC_LABELS,
  COVERAGE_METRICS,
  COVERAGE_METRIC_PROPERTIES,
  DEFAULT_COVERAGE_METRIC,
  EXTERNAL_LANDING_LABEL,
  NETWORK_ASN_PRESENCE_MIN_ZOOM,
  NETWORK_COVERAGE_MIN_ZOOM,
  NETWORK_ENRICHED_LAYER_LABELS,
  NETWORK_OUTAGE_EVENTS_MIN_ZOOM,
  NETWORK_PERFORMANCE_MIN_ZOOM,
  PATH_HIGHLIGHT_NOTICE,
  coverageMetricProperty,
  isCoverageMetric,
  networkEnrichmentLegend,
  pathHighlightFeatureCollection,
  NETWORK_CITIES_MIN_ZOOM,
  NETWORK_CITY_BOUNDARIES_MIN_ZOOM,
  NETWORK_CITY_LABELS_MIN_ZOOM,
  NETWORK_CITY_LOCATION_WARNING,
  NETWORK_DATA_INCOMPLETE_NOTE,
  NETWORK_FACILITIES_MIN_ZOOM,
  NETWORK_GEOGRAPHIC_SOURCE_LINKS,
  NETWORK_GHSL_ATTRIBUTION,
  NETWORK_GISCO_ATTRIBUTION,
  NETWORK_GISCO_NONCOMMERCIAL_NOTE,
  NETWORK_IXPS_MIN_ZOOM,
  NETWORK_LAYER_LABELS,
  NETWORK_OSM_ATTRIBUTION,
  NETWORK_PEERINGDB_AUP_NOTE,
  NETWORK_PEERINGDB_ATTRIBUTION,
  NETWORK_PEERINGDB_AUP_URL,
  NETWORK_WIKIDATA_ATTRIBUTION,
  NETWORK_GEONAMES_ATTRIBUTION,
  networkLayerLegend,
} from './networkLayers'

function relativeLuminance(hex: string): number {
  const value = hex.replace('#', '')
  const channels = [0, 2, 4].map((offset) => {
    const channel = Number.parseInt(value.slice(offset, offset + 2), 16) / 255

    return channel <= 0.03928
      ? channel / 12.92
      : ((channel + 0.055) / 1.055) ** 2.4
  })

  return channels[0]! * 0.2126 + channels[1]! * 0.7152 + channels[2]! * 0.0722
}

function contrastRatio(first: string, second: string): number {
  const lighter = Math.max(relativeLuminance(first), relativeLuminance(second))
  const darker = Math.min(relativeLuminance(first), relativeLuminance(second))

  return (lighter + 0.05) / (darker + 0.05)
}

describe('network map palette tokens', () => {
  it('provides distinct light and dark tokens with accessible background contrast', () => {
    for (const theme of ['light', 'dark'] as const) {
      const palette = getMapPalette(theme)
      const tokens = [
        palette.networkCity,
        palette.networkBoundary,
        palette.networkFacility,
        palette.networkIxp,
      ]

      expect(new Set(tokens).size).toBe(4)
      for (const token of tokens) {
        expect(token).toMatch(/^#[0-9a-f]{6}$/i)
        expect(contrastRatio(token, palette.background)).toBeGreaterThanOrEqual(3)
      }
    }

    const light = getMapPalette('light')
    const dark = getMapPalette('dark')
    expect(light.networkCity).not.toBe(dark.networkCity)
    expect(light.networkBoundary).not.toBe(dark.networkBoundary)
    expect(light.networkFacility).not.toBe(dark.networkFacility)
    expect(light.networkIxp).not.toBe(dark.networkIxp)
  })
})

describe('network layer metadata', () => {
  it('defines the exact catalog labels and zoom gates', () => {
    expect(NETWORK_LAYER_LABELS).toEqual({
      cities: 'Miasta — sieć',
      cityBoundaries: 'Granice miast / obszary miejskie',
      facilities: 'Centra danych i obiekty',
      ixps: 'Punkty wymiany (IXP)',
    })
    expect(NETWORK_CITIES_MIN_ZOOM).toBe(4)
    expect(NETWORK_CITY_BOUNDARIES_MIN_ZOOM).toBe(5)
    expect(NETWORK_FACILITIES_MIN_ZOOM).toBe(5)
    expect(NETWORK_IXPS_MIN_ZOOM).toBe(4)
    expect(NETWORK_CITY_LABELS_MIN_ZOOM).toBe(7)
    expect(NETWORK_CITY_LOCATION_WARNING).toBe(
      'Lokalizacja przybliżona — punkt miasta, nie dokładny adres obiektu.',
    )
    expect(NETWORK_DATA_INCOMPLETE_NOTE).toBe(
      'dane źródłowe mogą być niepełne',
    )
  })

  it('defines exact geographic and operator attribution copy and links', () => {
    expect(NETWORK_GEONAMES_ATTRIBUTION).toBe('© GeoNames (CC BY 4.0)')
    expect(NETWORK_GHSL_ATTRIBUTION).toBe(
      '© European Union, JRC — GHSL UCDB R2024A (CC BY 4.0)',
    )
    expect(NETWORK_OSM_ATTRIBUTION).toBe(
      '© OpenStreetMap contributors (ODbL)',
    )
    expect(NETWORK_GISCO_ATTRIBUTION).toBe(
      '© EuroGeographics for the administrative boundaries; Eurostat/GISCO',
    )
    expect(NETWORK_GISCO_NONCOMMERCIAL_NOTE).toMatch(/niekomercyjn/i)
    expect(NETWORK_PEERINGDB_ATTRIBUTION).toBe('PeeringDB')
    expect(NETWORK_PEERINGDB_AUP_URL).toBe('https://www.peeringdb.com/aup')
    expect(NETWORK_PEERINGDB_AUP_NOTE).toBe(
      'AUP: użycie badawcze/niekomercyjne, bez bulk pass-on; pełna atrybucja',
    )
    expect(NETWORK_WIKIDATA_ATTRIBUTION).toBe('Wikidata (CC0)')

    expect(NETWORK_GEOGRAPHIC_SOURCE_LINKS).toEqual({
      geonames: 'https://www.geonames.org/',
      ghsl: 'https://ghsl.jrc.ec.europa.eu/ghs_ucdb_2024.php',
      osm: 'https://www.openstreetmap.org/copyright',
      gisco:
        'https://ec.europa.eu/eurostat/web/gisco/geodata/statistical-units',
    })
  })
})

describe('networkLayerLegend', () => {
  it('maps every legend swatch to the active palette token', () => {
    for (const theme of ['light', 'dark'] as const) {
      const palette: MapPalette = getMapPalette(theme)
      const sections = networkLayerLegend(palette)

      expect(sections.map((section) => section.key)).toEqual([
        'cities',
        'cityBoundaries',
        'facilities',
        'ixps',
      ])

      const byKey = Object.fromEntries(
        sections.map((section) => [section.key, section]),
      )
      expect(byKey.cities?.title).toBe('Miasta — sieć')
      expect(byKey.cityBoundaries?.title).toBe(
        'Granice miast / obszary miejskie',
      )
      expect(byKey.facilities?.title).toBe('Centra danych i obiekty')
      expect(byKey.ixps?.title).toBe('Punkty wymiany (IXP)')

      expect(byKey.cities?.items.every((item) => item.swatch === palette.networkCity)).toBe(true)
      expect(
        byKey.cityBoundaries?.items.every(
          (item) => item.swatch === palette.networkBoundary,
        ),
      ).toBe(true)
      expect(
        byKey.facilities?.items.every(
          (item) => item.swatch === palette.networkFacility,
        ),
      ).toBe(true)
      expect(
        byKey.ixps?.items.every((item) => item.swatch === palette.networkIxp),
      ).toBe(true)

      for (const section of sections) {
        expect(section.items.length).toBeGreaterThan(0)
        for (const item of section.items) {
          expect(item.label.trim()).not.toBe('')
        }
        expect(section.testId).toMatch(/^network-.+-legend$/)
      }
    }
  })

  it('defaults to the light palette when called without arguments', () => {
    expect(networkLayerLegend()).toEqual(
      networkLayerLegend(getMapPalette('light')),
    )
  })

  it('explains city sizes, boundary type opacity and zoom gates in the notes', () => {
    const text = networkLayerLegend()
      .flatMap((section) => [...section.notes, ...section.items.map((item) => item.label)])
      .join(' ')

    expect(text).toContain('populacj')
    expect(text).toContain('obiekt')
    expect(text).toContain('typu granicy')
    expect(text).toContain('Granica administracyjna')
    expect(text).toContain('Obszar miejski')
    expect(text).toContain('Obszar metropolitalny')
    expect(text).toContain('Gmina')
    for (const rawCode of [
      'ADMIN',
      'URBAN_AREA',
      'METRO',
      'MUNICIPALITY',
    ]) {
      expect(text).not.toContain(rawCode)
    }
    expect(text).toContain('7')
    expect(text).toContain('5')
    expect(text).toContain('4')
  })
})


describe('Wave 7 enriched network layers metadata', () => {
  it('defines the documented zoom gates, labels, coverage metric options and exact notices', () => {
    expect(NETWORK_PERFORMANCE_MIN_ZOOM).toBe(4)
    expect(NETWORK_COVERAGE_MIN_ZOOM).toBe(5)
    expect(NETWORK_ASN_PRESENCE_MIN_ZOOM).toBe(4)
    expect(NETWORK_OUTAGE_EVENTS_MIN_ZOOM).toBe(3)
    expect(NETWORK_ENRICHED_LAYER_LABELS).toEqual({
      performance: 'Wydajność i pojemność IXP',
      coverage: 'Pokrycie krajowe',
      asnPresence: 'Obecność ASN (logiczna)',
      outageEvents: 'Awarie/ruch',
      pathHighlight: 'Podświetlenie ścieżki',
    })
    expect(COVERAGE_METRICS).toEqual(['gigabit', 'ftth', '5g', 'fwa'])
    expect(DEFAULT_COVERAGE_METRIC).toBe('gigabit')
    expect(COVERAGE_METRIC_PROPERTIES).toEqual({
      gigabit: 'gigabit_pct',
      ftth: 'ftth_pct',
      '5g': '5g_pct',
      fwa: 'fwa_pct',
    })
    expect(coverageMetricProperty('5g')).toBe('5g_pct')
    expect(isCoverageMetric('ftth')).toBe(true)
    expect(isCoverageMetric('GIGABIT')).toBe(false)
    expect(COVERAGE_METRIC_LABELS.gigabit).toContain('Gigabit')
    expect(COVERAGE_METRIC_LABELS.ftth).toContain('FTTH')
    expect(COVERAGE_METRIC_LABELS['5g']).toContain('5G')
    expect(COVERAGE_METRIC_LABELS.fwa).toContain('FWA')
    expect(ASN_PRESENCE_LOGICAL_NOTE).toBe(
      'Obecność logiczna ASN — nie fizyczna trasa',
    )
    expect(ASN_PRESENCE_NO_BGP_NOTE).toContain('BGP')
    expect(PATH_HIGHLIGHT_NOTICE).toBe(
      'Ścieżka analityczna — nie plan trasy',
    )
    expect(EXTERNAL_LANDING_LABEL).toBe('Punkt zewnętrzny poza Europą')
  })

  it('builds separate scales, units, tech labels and notes in the enrichment legends', () => {
    for (const theme of ['light', 'dark'] as const) {
      const palette = getMapPalette(theme)
      const sections = networkEnrichmentLegend(palette, 'ftth')
      expect(sections.map((section) => section.key)).toEqual([
        'performance',
        'coverage',
        'asnPresence',
        'outageEvents',
        'pathHighlight',
      ])
      const byKey = Object.fromEntries(
        sections.map((section) => [section.key, section]),
      )
      const performance = byKey.performance!
      expect(performance.title).toBe('Wydajność i pojemność IXP')
      const perfItems = performance.items
      expect(perfItems.map((item) => item.swatch)).toEqual([
        palette.networkPerformanceDeclared,
        palette.networkPerformanceMeasured,
      ])
      const perfText = [
        ...performance.notes,
        ...perfItems.map((item) => item.label),
      ].join(' ')
      expect(perfText).toContain('Gb/s')
      expect(perfText).toContain('Mbps')
      expect(perfText).toContain(DECLARED_IXP_METRIC_NOTE)
      expect(perfText).toContain(MEASURED_PERF_METRIC_NOTE)
      expect(perfText).toContain('Brak danych')

      const coverage = byKey.coverage!
      expect(coverage.title).toBe('Pokrycie krajowe')
      const coverageText = [
        ...coverage.notes,
        ...coverage.items.map((item) => item.label),
      ].join(' ')
      expect(coverageText).toContain('FTTH')
      expect(coverageText).toContain('%')
      expect(coverageText).toContain(COVERAGE_AGGREGATE_NOTE)
      expect(coverageText).not.toMatch(/ftth_pct|gigabit_pct|coverageMetric/)
      expect(coverage.items.map((item) => item.label).join(' ')).not.toMatch(
        /_pct|coverageMetric/,
      )
      expect(coverage.items.map((item) => item.swatch)).toContain(
        palette.networkCoverage.tech.ftth,
      )
      expect(coverage.items.map((item) => item.swatch)).toContain(
        palette.networkCoverage.missing,
      )

      const asn = byKey.asnPresence!
      expect(asn.title).toBe('Obecność ASN (logiczna)')
      const asnText = [
        ...asn.notes,
        ...asn.items.map((item) => item.label),
      ].join(' ')
      expect(asnText).toContain(ASN_PRESENCE_LOGICAL_NOTE)
      expect(asnText).toContain(ASN_PRESENCE_NO_BGP_NOTE)
      expect(asn.items[0]?.swatch).toBe(palette.networkAsnPresence)

      const outages = byKey.outageEvents!
      expect(outages.title).toBe('Awarie/ruch')
      expect(outages.notes.join(' ')).toContain(CLOUDFLARE_RADAR_SAMPLE_NOTE)
      for (const severity of ['critical', 'high', 'medium', 'low', 'unknown'] as const) {
        expect(
          outages.items.map((item) => item.swatch),
          severity,
        ).toContain(palette.networkOutage[severity])
      }

      const path = byKey.pathHighlight!
      expect(path.title).toBe('Podświetlenie ścieżki')
      const pathText = [
        ...path.notes,
        ...path.items.map((item) => item.label),
      ].join(' ')
      expect(pathText).toContain(PATH_HIGHLIGHT_NOTICE)
      expect(pathText).toContain(PATH_APPROXIMATE_WARNING)
      expect(pathText).toContain(PATH_COMPLETE_CAPACITY_NOTE)
      expect(pathText).toContain(PATH_INCOMPLETE_CAPACITY_NOTE)
      expect(path.items.map((item) => item.swatch)).toEqual(
        expect.arrayContaining([
          palette.pathHighlight.line,
          palette.pathHighlight.endpoint,
        ]),
      )
    }
  })

  it('builds path-highlight GeoJSON for solid/approximate lines and endpoints without raw coordinates in properties', () => {
    const path: NetworkPath = {
      hops: 2,
      total_length_km: null,
      bottleneck_capacity_gbps: null,
      has_approximate_segment: true,
      complete_capacity: false,
      source_keys: ['GEONAMES', 'OSM'],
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

    const collection = pathHighlightFeatureCollection(path)
    expect(collection.type).toBe('FeatureCollection')
    expect(collection.features).toHaveLength(4)
    const lines = collection.features.filter(
      (feature) => feature.geometry.type === 'LineString',
    )
    const points = collection.features.filter(
      (feature) => feature.geometry.type === 'Point',
    )
    expect(lines).toHaveLength(2)
    expect(points).toHaveLength(2)
    expect(lines.map((feature) => feature.properties?.is_approximate)).toEqual([
      true,
      false,
    ])
    expect(points[0]?.properties).toMatchObject({
      kind: 'endpoint',
      name: 'Testowo',
      endpoint: 'from',
      hops: 2,
    })
    expect(points[1]?.properties).toMatchObject({
      kind: 'endpoint',
      name: 'Testburg',
      endpoint: 'to',
      hops: 2,
    })
    for (const feature of collection.features) {
      const props = feature.properties ?? {}
      expect(JSON.stringify(props)).not.toContain('coordinates')
      expect(JSON.stringify(props)).not.toMatch(/(raw|contact|email|phone)/i)
      expect(props.logical_notice ?? props.notice).toBeDefined()
    }
    expect(pathHighlightFeatureCollection(null)).toEqual({
      type: 'FeatureCollection',
      features: [],
    })
  })
})
