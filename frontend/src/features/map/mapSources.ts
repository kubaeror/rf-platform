import type { Map as MapLibreMap, VectorTileSource } from 'maplibre-gl'

import type { MapFilters } from '@/stores/ui'

import { MAX_ZOOM, SOURCE_IDS, TILE_SIZE } from './mapConfig'
import {
  addLayerForTileLayer,
  applyFilters,
  applyVisibility,
  layersForTileLayer,
  restoreLayerOrder,
} from './mapLayers'

export { SOURCE_IDS }

export type TileLayer = 'stations' | 'links' | 'network_sites'

export const TILE_LAYERS: readonly TileLayer[] = [
  'stations',
  'links',
  'network_sites',
]

/**
 * Build a relative MVT template. Relative URLs keep the session cookie on the
 * request and let the browser HTTP cache serve repeated tiles.
 */
export function buildTileUrl(layer: TileLayer, asOf: string | null): string {
  const path = `/api/v1/map/tiles/${layer}/{z}/{x}/{y}.mvt`

  return asOf ? `${path}?as_of=${encodeURIComponent(asOf)}` : path
}

function vectorSourceSpecification(
  layer: TileLayer,
  asOf: string | null,
): {
  type: 'vector'
  tiles: string[]
  tileSize: number
  maxzoom: number
} {
  return {
    type: 'vector',
    tiles: [buildTileUrl(layer, asOf)],
    tileSize: TILE_SIZE,
    maxzoom: MAX_ZOOM,
  }
}

/** Add the three MVT sources in their stable render order. */
export function addDataSources(map: MapLibreMap, asOf: string | null): void {
  for (const layer of TILE_LAYERS) {
    map.addSource(SOURCE_IDS[layer], vectorSourceSpecification(layer, asOf))
  }
}

/**
 * Point every MVT source at the current `asOf` template.
 *
 * MapLibre's `VectorTileSource.setTiles` keeps the source and its layers alive,
 * so the map does not flash. When a mock or an older MapLibre lacks it, remove
 * the source and its layers, re-add them, restore the global layer order, and
 * reapply the current filters and visibility.
 */
export function syncSourceTiles(
  map: MapLibreMap,
  asOf: string | null,
  filters?: MapFilters,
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

    map.addSource(sourceId, vectorSourceSpecification(layer, asOf))
    addLayerForTileLayer(map, layer)
    rebuilt = true
  }

  if (!rebuilt) {
    return
  }

  restoreLayerOrder(map)

  if (filters) {
    applyFilters(map, filters)
    applyVisibility(map, filters)
  }
}
