import { mapHref } from '@/features/map/mapLinks'
import type {
  AmateurNode,
  BtsSiteSummary,
  Equipment,
  ExternalOperator,
  SearchBroadcastSite,
  StationSummary,
} from '@/types/api'

function openDataHref(
  section: 'operators' | 'equipment' | 'dab' | 'dvb' | 'amateur',
  query: string,
): string {
  const params = new URLSearchParams()
  const trimmed = query.trim()
  if (trimmed) {
    params.set('q', trimmed)
  }
  const search = params.toString()
  return `/open-data/${section}${search ? `?${search}` : ''}`
}

/** Station result → map with the station selection and stations layer. */
export function stationHref(
  station: Pick<StationSummary, 'id'>,
): string {
  return mapHref({ station: station.id, layers: ['stations'] })
}

/** BTS result → BTS catalog with the detail drawer opened. */
export function btsSiteHref(site: Pick<BtsSiteSummary, 'site_key'>): string {
  const params = new URLSearchParams()
  params.set('site', site.site_key)
  return `/bts?${params.toString()}`
}

export function operatorHref(
  operator: Pick<ExternalOperator, 'name'>,
): string {
  return openDataHref('operators', operator.name)
}

export function equipmentHref(
  equipment: Pick<Equipment, 'entity_name'>,
): string {
  return openDataHref('equipment', equipment.entity_name)
}

/** DAB/DVB broadcast site result → the matching open-data section search. */
export function broadcastSiteHref(result: SearchBroadcastSite): string {
  const section = result.service === 'DAB' ? 'dab' : 'dvb'
  return openDataHref(section, result.site.name)
}

/** Amateur node result → the amateur section search (callsign preferred). */
export function amateurNodeHref(
  node: Pick<AmateurNode, 'callsign' | 'name' | 'external_id'>,
): string {
  const query = node.callsign?.trim() || node.name?.trim() || node.external_id
  return openDataHref('amateur', query)
}
