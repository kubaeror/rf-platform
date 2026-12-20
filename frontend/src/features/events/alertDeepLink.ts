import { mapHref } from '@/features/map/mapLinks'
import type { AlertStreamEvent } from '@/types/api'

const FALLBACK_HREF = '/watchdogs'
const UUID_PATTERN =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i

function isUuid(value: string): boolean {
  return UUID_PATTERN.test(value)
}

/**
 * CHANNEL alert rows store `{station_id}:{channel_key}`; accept either that
 * composite or a bare station UUID and ignore malformed prefixes.
 */
function channelStationId(entityId: string): string | null {
  const trimmed = entityId.trim()
  if (!trimmed) {
    return null
  }
  if (isUuid(trimmed)) {
    return trimmed
  }

  const separator = trimmed.indexOf(':')
  if (separator <= 0) {
    return null
  }

  const prefix = trimmed.slice(0, separator).trim()
  return isUuid(prefix) ? prefix : null
}

/**
 * Resolve an SSE alert entity to the same in-app destination used by WebPush
 * and the Atom feed: BTS sites open `/bts?site=`, stations and channels open
 * the map with the stations layer, repeaters open the live map selection,
 * satellites open their open-data detail drawer, and TEST/unknown entities fall
 * back to the watchdogs page.
 */
export function alertDeepLink(
  event: Pick<AlertStreamEvent, 'entity_type' | 'entity_id'>,
): string {
  const entityType = event.entity_type.trim().toUpperCase()
  const entityId = event.entity_id.trim()

  switch (entityType) {
    case 'BTS_SITE':
      return entityId
        ? `/bts?site=${encodeURIComponent(entityId)}`
        : FALLBACK_HREF
    case 'STATION':
      return entityId
        ? mapHref({ station: entityId, layers: ['stations'] })
        : FALLBACK_HREF
    case 'CHANNEL': {
      const stationId = channelStationId(event.entity_id)
      return stationId
        ? mapHref({ station: stationId, layers: ['stations'] })
        : FALLBACK_HREF
    }
    case 'REPEATER':
      return isUuid(entityId)
        ? mapHref({ live: { kind: 'repeater', id: entityId } })
        : FALLBACK_HREF
    case 'SATELLITE':
      return /^\d+$/.test(entityId) && Number(entityId) > 0
        ? `/open-data/satellites?sat=${encodeURIComponent(entityId)}`
        : FALLBACK_HREF
    default:
      return FALLBACK_HREF
  }
}
