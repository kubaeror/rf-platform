import { describe, expect, it } from 'vitest'

import {
  EXPERIMENTAL_LAYER_KEYS,
  LAYER_BY_KEY,
  LAYER_CATALOG,
  filterExperimentalLayers,
  isExperimentalLayer,
  layersByCategory,
  visibleLayerCatalog,
} from './layerCatalog'
import { LAYER_IDS } from './mapLayers'
import { createDefaultMapFilters, type MapFilters } from './mapUiState'

describe('layer catalog experimental markers', () => {
  it('derives experimental keys and visibility from catalog markers', () => {
    const marked = LAYER_CATALOG.filter((layer) => layer.experimental === true)

    expect(marked.length).toBeGreaterThan(0)
    expect(EXPERIMENTAL_LAYER_KEYS).toEqual(marked.map((layer) => layer.key))
    expect(new Set(EXPERIMENTAL_LAYER_KEYS).size).toBe(
      EXPERIMENTAL_LAYER_KEYS.length,
    )

    for (const layer of LAYER_CATALOG) {
      expect(isExperimentalLayer(layer.key), layer.key).toBe(
        layer.experimental === true,
      )
    }

    const visible = visibleLayerCatalog(false)
    expect(visible).toEqual(
      LAYER_CATALOG.filter((layer) => layer.experimental !== true),
    )
    expect(visibleLayerCatalog(true)).toBe(LAYER_CATALOG)
  })

  it('clears every experimental filter when the flag is off without touching other layers', () => {
    const filters: MapFilters = {
      ...createDefaultMapFilters(),
      showBtsClusters: true,
      showBtsHeatmap: true,
      showMaidenheadGrid: true,
      showStations: true,
      showLinks: true,
    }

    const filtered = filterExperimentalLayers(filters, false)

    for (const layer of LAYER_CATALOG) {
      if (layer.experimental === true) {
        expect(filtered[layer.filter], layer.key).toBe(false)
      }
    }
    expect(filtered.showStations).toBe(true)
    expect(filtered.showLinks).toBe(true)
    expect(filtered.kinds).toEqual(filters.kinds)
    expect(filtered).not.toBe(filters)
    expect(filterExperimentalLayers(filters, true)).toBe(filters)
  })
})

describe('network layer catalog entries', () => {
  it('defines the four infrastructure toggles with attribution titles and no pending gate', () => {
    const expected = [
      {
        key: 'network-cities',
        filter: 'showNetworkCities',
        label: 'Miasta — sieć',
        styleLayers: [LAYER_IDS.networkCityCircles, LAYER_IDS.networkCityLabels],
      },
      {
        key: 'network-city-boundaries',
        filter: 'showNetworkCityBoundaries',
        label: 'Granice miast / obszary miejskie',
        styleLayers: [
          LAYER_IDS.networkCityBoundaryFill,
          LAYER_IDS.networkCityBoundaryLines,
        ],
      },
      {
        key: 'network-facilities',
        filter: 'showNetworkFacilities',
        label: 'Centra danych i obiekty',
        styleLayers: [LAYER_IDS.networkFacilityCircles],
      },
      {
        key: 'network-ixps',
        filter: 'showNetworkIxps',
        label: 'Punkty wymiany (IXP)',
        styleLayers: [LAYER_IDS.networkIxpCircles],
      },
    ] as const

    const infrastructure = layersByCategory('infrastructure')
    for (const item of expected) {
      const definition = LAYER_BY_KEY[item.key]
      expect(definition, item.key).toMatchObject({
        key: item.key,
        filter: item.filter,
        label: item.label,
        category: 'infrastructure',
        styleLayers: item.styleLayers,
      })
      expect(definition.pending).toBeUndefined()
      expect(definition.experimental).not.toBe(true)
      expect(definition.title).toContain('dane źródłowe mogą być niepełne')
      expect(definition.title).toContain('GeoNames')
      expect(definition.title).toContain('PeeringDB')
      expect(infrastructure).toContain(definition)
      expect(visibleLayerCatalog(false)).toContain(definition)
    }
  })

  it('keeps every network filter off by default and retains them when experimental layers are filtered', () => {
    const filters = createDefaultMapFilters()
    expect(filters.showNetworkCities).toBe(false)
    expect(filters.showNetworkCityBoundaries).toBe(false)
    expect(filters.showNetworkFacilities).toBe(false)
    expect(filters.showNetworkIxps).toBe(false)

    const filtered = filterExperimentalLayers(
      {
        ...filters,
        showNetworkCities: true,
        showNetworkFacilities: true,
        showBtsClusters: true,
      },
      false,
    )
    expect(filtered.showNetworkCities).toBe(true)
    expect(filtered.showNetworkFacilities).toBe(true)
    expect(filtered.showBtsClusters).toBe(false)
  })
})

describe('route and landing layer catalog entries', () => {
  it('defines the three infrastructure toggles with attribution titles and no pending gate', () => {
    const expected = [
      {
        key: 'fiber-routes',
        filter: 'showFiberRoutes',
        label: 'Światłowody lądowe',
        styleLayers: [
          LAYER_IDS.fiberRouteLines,
          LAYER_IDS.fiberRouteApproxLines,
        ],
      },
      {
        key: 'submarine-cables',
        filter: 'showSubmarineCables',
        label: 'Kable podmorskie',
        styleLayers: [
          LAYER_IDS.submarineCableLines,
          LAYER_IDS.submarineCableApproxLines,
        ],
      },
      {
        key: 'submarine-landings',
        filter: 'showSubmarineLandings',
        label: 'Punkty lądowania kabli',
        styleLayers: [LAYER_IDS.submarineLandingCircles],
      },
    ] as const

    const infrastructure = layersByCategory('infrastructure')
    for (const item of expected) {
      const definition = LAYER_BY_KEY[item.key]
      expect(definition, item.key).toMatchObject({
        key: item.key,
        filter: item.filter,
        label: item.label,
        category: 'infrastructure',
        styleLayers: item.styleLayers,
      })
      expect(definition.pending).toBeUndefined()
      expect(definition.experimental).not.toBe(true)
      for (const required of [
        'OpenStreetMap',
        'ODbL',
        'EMODnet',
        'CC BY 4.0',
        'Wikidata',
        'CC0',
        'OPEN_FIBRE_DATA',
        'przerywan',
      ]) {
        expect(definition.title, `${item.key}:${required}`).toContain(required)
      }
      expect(infrastructure).toContain(definition)
      expect(visibleLayerCatalog(false)).toContain(definition)
    }
  })

  it('keeps every route filter off by default and retains them when experimental layers are filtered', () => {
    const filters = createDefaultMapFilters()
    expect(filters.showFiberRoutes).toBe(false)
    expect(filters.showSubmarineCables).toBe(false)
    expect(filters.showSubmarineLandings).toBe(false)

    const filtered = filterExperimentalLayers(
      {
        ...filters,
        showFiberRoutes: true,
        showSubmarineCables: true,
        showSubmarineLandings: true,
        showBtsClusters: true,
      },
      false,
    )
    expect(filtered.showFiberRoutes).toBe(true)
    expect(filtered.showSubmarineCables).toBe(true)
    expect(filtered.showSubmarineLandings).toBe(true)
    expect(filtered.showBtsClusters).toBe(false)
  })
})


describe('enriched network layer catalog entries', () => {
  it('defines the five Wave 7 toggles in infrastructure with attribution titles and default-off filters', () => {
    const expected = [
      {
        key: 'network-performance',
        filter: 'showNetworkPerformance',
        label: 'Wydajność i pojemność IXP',
        styleLayers: [
          LAYER_IDS.networkPerformanceDeclared,
          LAYER_IDS.networkPerformanceMeasured,
        ],
        titleWords: ['PeeringDB', 'M-Lab', 'Ookla', 'Gb/s', 'Mbps', 'Brak danych'],
      },
      {
        key: 'network-coverage',
        filter: 'showNetworkCoverage',
        label: 'Pokrycie krajowe',
        styleLayers: [LAYER_IDS.networkCoverageFill],
        titleWords: ['ARCEP', 'Ofcom', 'RTR', 'ANACOM', 'Brak danych'],
      },
      {
        key: 'network-asn-presence',
        filter: 'showNetworkAsnPresence',
        label: 'Obecność ASN (logiczna)',
        styleLayers: [LAYER_IDS.networkAsnPresenceCircles],
        titleWords: ['RouteViews', 'PeeringDB', 'logiczna', 'BGP'],
      },
      {
        key: 'network-outage-events',
        filter: 'showNetworkOutageEvents',
        label: 'Awarie/ruch',
        styleLayers: [LAYER_IDS.networkOutageEventsCircles],
        titleWords: ['Cloudflare Radar', 'OONI', 'PCH', 'Brak danych'],
      },
      {
        key: 'path-highlight',
        filter: 'showPathHighlight',
        label: 'Podświetlenie ścieżki',
        styleLayers: [
          LAYER_IDS.pathHighlightLines,
          LAYER_IDS.pathHighlightApproxLines,
          LAYER_IDS.pathHighlightEndpoints,
        ],
        titleWords: ['analityczna', 'nie plan trasy', 'przybliż', 'Brak danych'],
      },
    ] as const

    const infrastructure = layersByCategory('infrastructure')
    const defaults = createDefaultMapFilters()
    for (const item of expected) {
      const definition = LAYER_BY_KEY[item.key]
      expect(definition, item.key).toMatchObject({
        key: item.key,
        filter: item.filter,
        label: item.label,
        category: 'infrastructure',
        styleLayers: item.styleLayers,
      })
      expect(definition.pending).toBeUndefined()
      expect(definition.experimental).not.toBe(true)
      for (const word of item.titleWords) {
        expect(definition.title, `${item.key}:${word}`).toContain(word)
      }
      expect(definition.title, item.key).not.toMatch(
        /coverageMetric|pathFrom|pathTo|pathMinHops|pathMaxHops|_pct/,
      )
      expect(infrastructure).toContain(definition)
      expect(visibleLayerCatalog(false)).toContain(definition)
      expect(defaults[item.filter]).toBe(false)
    }

    expect(defaults.showNetworkPerformance).toBe(false)
    expect(defaults.showNetworkCoverage).toBe(false)
    expect(defaults.showNetworkAsnPresence).toBe(false)
    expect(defaults.showNetworkOutageEvents).toBe(false)
    expect(defaults.showPathHighlight).toBe(false)

    const kept = filterExperimentalLayers(
      {
        ...defaults,
        showNetworkPerformance: true,
        showNetworkCoverage: true,
        showNetworkAsnPresence: true,
        showNetworkOutageEvents: true,
        showPathHighlight: true,
        showBtsClusters: true,
      },
      false,
    )
    expect(kept.showNetworkPerformance).toBe(true)
    expect(kept.showNetworkCoverage).toBe(true)
    expect(kept.showNetworkAsnPresence).toBe(true)
    expect(kept.showNetworkOutageEvents).toBe(true)
    expect(kept.showPathHighlight).toBe(true)
    expect(kept.showBtsClusters).toBe(false)
  })
})
