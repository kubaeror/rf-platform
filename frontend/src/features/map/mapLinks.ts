import {
  buildMapSearch,
  emptyMapSearch,
  parseMapSearch,
} from './mapSearch'
import type { LiveSelection, PanelTab } from './mapUiState'

export interface MapHrefTarget {
  panel?: PanelTab | null
  station?: string | null
  live?: LiveSelection | null
  bts?: string | null
  asOf?: string | null
  layers?: string[] | null
}

/**
 * Build a router-safe link to the map with only the provided target fields.
 * Camera fields are intentionally not part of shared links.
 *
 * The target is round-tripped through the map parser/builder so conflicting
 * selections, invalid values and non-canonical layer order can never produce a
 * URL whose parsed state or rebuilt form differs from the emitted link.
 */
export function mapHref(target: MapHrefTarget = {}): string {
  const base = emptyMapSearch()
  const raw = buildMapSearch({
    ...base,
    asOf: target.asOf ?? null,
    panel: target.panel ?? null,
    station: target.station ?? null,
    live: target.live ?? null,
    bts: target.bts ?? null,
    layers: target.layers ?? null,
  })
  const canonical = parseMapSearch(raw.toString()).value
  const search = buildMapSearch(canonical).toString()

  return search ? `/map?${search}` : '/map'
}
