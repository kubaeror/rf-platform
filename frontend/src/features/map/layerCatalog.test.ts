import { describe, expect, it } from 'vitest'

import {
  EXPERIMENTAL_LAYER_KEYS,
  LAYER_CATALOG,
  filterExperimentalLayers,
  isExperimentalLayer,
  visibleLayerCatalog,
} from './layerCatalog'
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
