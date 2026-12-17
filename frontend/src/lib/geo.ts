const EARTH_RADIUS_KM = 6371.0088

const toRadians = (degrees: number) => (degrees * Math.PI) / 180
const toDegrees = (radians: number) => (radians * 180) / Math.PI

/** Great-circle distance between two WGS84 points in metres. */
export function haversineMeters(
  a: { lat: number; lon: number },
  b: { lat: number; lon: number },
): number {
  const lat1 = toRadians(a.lat)
  const lat2 = toRadians(b.lat)
  const deltaLat = lat2 - lat1
  const deltaLon = toRadians(b.lon - a.lon)
  const sinLat = Math.sin(deltaLat / 2)
  const sinLon = Math.sin(deltaLon / 2)
  const h =
    sinLat * sinLat + Math.cos(lat1) * Math.cos(lat2) * sinLon * sinLon

  return 2 * EARTH_RADIUS_KM * 1000 * Math.asin(Math.min(1, Math.sqrt(h)))
}

/**
 * Initial great-circle bearing from `a` to `b` in degrees, normalised to
 * `[0, 360)`. Identical points return 0.
 */
export function initialBearingDeg(
  a: { lat: number; lon: number },
  b: { lat: number; lon: number },
): number {
  const lat1 = toRadians(a.lat)
  const lat2 = toRadians(b.lat)
  const deltaLon = toRadians(b.lon - a.lon)
  const y = Math.sin(deltaLon) * Math.cos(lat2)
  const x =
    Math.cos(lat1) * Math.sin(lat2) -
    Math.sin(lat1) * Math.cos(lat2) * Math.cos(deltaLon)

  return (toDegrees(Math.atan2(y, x)) + 360) % 360
}

/**
 * Build a closed-ish ring of `steps` points around a WGS84 centre.
 *
 * The result uses GeoJSON `[lon, lat]` order and deliberately does not repeat
 * the first point; callers that need a Polygon ring must close it themselves.
 * Points are laid out clockwise from due north using the great-circle
 * destination formula, so the ring keeps its radius at any latitude.
 */
export function circlePolygon(
  lat: number,
  lon: number,
  radiusKm: number,
  steps = 64,
): [number, number][] {
  if (!Number.isFinite(radiusKm) || radiusKm <= 0 || steps <= 0) {
    return []
  }

  const angularDistance = radiusKm / EARTH_RADIUS_KM
  const latRadians = toRadians(lat)
  const lonRadians = toRadians(lon)
  const sinLat = Math.sin(latRadians)
  const cosLat = Math.cos(latRadians)
  const sinDistance = Math.sin(angularDistance)
  const cosDistance = Math.cos(angularDistance)
  const points: [number, number][] = []

  for (let index = 0; index < steps; index += 1) {
    const bearing = (2 * Math.PI * index) / steps
    const pointLat = Math.asin(
      sinLat * cosDistance + cosLat * sinDistance * Math.cos(bearing),
    )
    const pointLon =
      lonRadians +
      Math.atan2(
        Math.sin(bearing) * sinDistance * cosLat,
        cosDistance - sinLat * Math.sin(pointLat),
      )

    points.push([
      ((toDegrees(pointLon) + 540) % 360) - 180,
      toDegrees(pointLat),
    ])
  }

  return points
}
