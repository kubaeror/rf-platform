/** Display helpers for the station “W pobliżu” panel. */

import { formatDistanceKm, KM_PER_MILE } from '@/lib/format'
import type { DistanceUnit } from '@/types/api'

const KILOMETRE_FORMAT = new Intl.NumberFormat('pl-PL', {
  maximumFractionDigits: 1,
})

const METRE_FORMAT = new Intl.NumberFormat('pl-PL', {
  maximumFractionDigits: 0,
})

const KIND_LABELS: Record<string, string> = {
  CELL_SITES: 'Stacje bazowe',
  BROADCAST: 'Radiofonia i telewizja',
  AMATEUR: 'Sieci amatorskie',
  AVIATION: 'Lotniska',
  OSM: 'OpenStreetMap',
  MARITIME: 'Dane morskie',
}

/** Search radius used by the station detail panel. */
export const NEARBY_RADIUS_M = 5_000

/** Total item cap used by the station detail panel. */
export const NEARBY_LIMIT = 50

/** Map a nearby group kind to its Polish section label. */
export function nearbyKindLabel(kind: string): string {
  return KIND_LABELS[kind] ?? 'Inne źródło'
}

/**
 * Round a distance for display: whole metres under 1 km, one decimal in km,
 * or miles when the user prefers mi.
 */
export function formatNearbyDistance(
  distanceM: number,
  unit: DistanceUnit = 'km',
): string {
  if (!Number.isFinite(distanceM) || distanceM < 0) {
    return '—'
  }

  if (unit === 'mi') {
    const miles = distanceM / (KM_PER_MILE * 1000)
    if (miles > 0 && miles < 0.1) {
      return '<0,1 mi'
    }
    return formatDistanceKm(distanceM / 1000, 'mi')
  }

  if (distanceM < 1000) {
    return `${METRE_FORMAT.format(Math.round(distanceM))} m`
  }

  return `${KILOMETRE_FORMAT.format(distanceM / 1000)} km`
}

/** Format the search radius in the empty-state sentence. */
export function formatNearbyRadius(
  radiusM: number,
  unit: DistanceUnit = 'km',
): string {
  return formatNearbyDistance(radiusM, unit)
}
