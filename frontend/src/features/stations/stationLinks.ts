import { mapHref } from '@/features/map/mapLinks'
import { latLonToMaidenhead } from '@/features/tools/geoMath'
import type { GeoPoint } from '@/types/api'

/** Canonical `/map` link that selects a station and shows the stations layer. */
export function stationMapLink(
  stationId: string,
  asOf?: string | null,
): string {
  return mapHref({
    station: stationId,
    asOf: asOf ?? null,
    layers: ['stations'],
  })
}

/** Absolute permalink for copying or sharing a station view. */
export function stationPermalink(
  stationId: string,
  asOf?: string | null,
): string {
  const path = stationMapLink(stationId, asOf)
  const origin =
    typeof window !== 'undefined' ? window.location?.origin : undefined

  if (!origin || origin === 'null') {
    return path
  }

  return `${origin}${path}`
}

/**
 * Human-readable coordinates plus the 6-character Maidenhead locator, e.g.
 * `52.2297, 21.0122 · KO02mf`. Returns an empty string without a valid point.
 */
export function formatStationCoordinates(
  location: GeoPoint | null | undefined,
): string {
  if (
    !location ||
    !Number.isFinite(location.lat) ||
    !Number.isFinite(location.lon)
  ) {
    return ''
  }

  const coordinates = `${location.lat.toFixed(4)}, ${location.lon.toFixed(4)}`

  try {
    const locator = latLonToMaidenhead(location.lat, location.lon, 6)

    return `${coordinates} · ${locator}`
  } catch {
    return coordinates
  }
}
