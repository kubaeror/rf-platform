const EARTH_RADIUS_KM = 6371.0088

const toRadians = (degrees: number) => (degrees * Math.PI) / 180
const toDegrees = (radians: number) => (radians * 180) / Math.PI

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
