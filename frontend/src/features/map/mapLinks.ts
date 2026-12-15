import type { LiveSelection, PanelTab } from '@/stores/ui'

import { buildMapSearch, emptyMapSearch } from './mapSearch'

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
 */
export function mapHref(target: MapHrefTarget = {}): string {
  const base = emptyMapSearch()
  const params = buildMapSearch({
    ...base,
    asOf: target.asOf ?? null,
    panel: target.panel ?? null,
    station: target.station ?? null,
    live: target.live ?? null,
    bts: target.bts ?? null,
    layers: target.layers ?? null,
  })
  const search = params.toString()

  return search ? `/map?${search}` : '/map'
}
