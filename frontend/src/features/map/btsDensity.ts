/**
 * Wave 5 Mapa 2.0 dense-BTS configuration shared by the cluster MVT layers,
 * legends, tests and layer catalog. The grid values mirror the backend
 * `bts_clusters` tile SQL (zooms 5–9; outside that range the tile is empty).
 */
export const BTS_CLUSTERS_MIN_ZOOM = 5
export const BTS_CLUSTERS_MAX_ZOOM = 9
/** MapLibre `maxzoom` on style layers is exclusive, so z9 remains visible. */
export const BTS_CLUSTERS_LAYER_MAX_ZOOM = BTS_CLUSTERS_MAX_ZOOM + 1
export const BTS_CLUSTERS_MAX_FEATURES = 3000

export const BTS_CLUSTERS_GRID_DEGREES: Readonly<Record<number, number>> = {
  [BTS_CLUSTERS_MIN_ZOOM]: 0.5,
  [BTS_CLUSTERS_MIN_ZOOM + 1]: 0.5,
  [BTS_CLUSTERS_MIN_ZOOM + 2]: 0.1,
  [BTS_CLUSTERS_MIN_ZOOM + 3]: 0.1,
  [BTS_CLUSTERS_MAX_ZOOM]: 0.01,
}

export const BTS_CLUSTERS_LAYER_LABEL = 'BTS — klastry (zoom < 10)'
export const BTS_HEATMAP_LAYER_LABEL = 'BTS — zagęszczenie (heatmapa)'

export const BTS_CLUSTERS_NOTE =
  'Klastry BTS agregują stacje w siatce zależnej od zbliżenia (poziomy 5–9); powyżej poziomu 9 wracają pojedyncze stacje.'
export const BTS_HEATMAP_NOTE =
  'Heatmapa pokazuje zagęszczenie pojedynczych stacji BTS z bieżącej warstwy źródła.'

/** Degrees per aggregation cell at `zoom`, or `null` outside zooms 5–9. */
export function btsClusterCellDegrees(zoom: number): number | null {
  if (!Number.isFinite(zoom)) {
    return null
  }

  const cell = BTS_CLUSTERS_GRID_DEGREES[zoom]
  return cell ?? null
}

/** Floor a lon/lat into its cluster grid cell at `zoom`. */
export function btsClusterCellForPoint(
  lon: number,
  lat: number,
  zoom: number,
): { x: number; y: number } | null {
  const size = btsClusterCellDegrees(zoom)
  if (
    size === null ||
    !Number.isFinite(lon) ||
    !Number.isFinite(lat)
  ) {
    return null
  }

  return { x: Math.floor(lon / size), y: Math.floor(lat / size) }
}
