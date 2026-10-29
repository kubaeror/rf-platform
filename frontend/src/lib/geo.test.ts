import { describe, expect, it } from 'vitest'

import { circlePolygon } from './geo'

function distanceKm(
  from: { lat: number; lon: number },
  to: { lat: number; lon: number },
): number {
  const earthRadiusKm = 6371.0088
  const toRadians = (degrees: number) => (degrees * Math.PI) / 180
  const deltaLat = toRadians(to.lat - from.lat)
  const deltaLon = toRadians(to.lon - from.lon)
  const a =
    Math.sin(deltaLat / 2) ** 2 +
    Math.cos(toRadians(from.lat)) *
      Math.cos(toRadians(to.lat)) *
      Math.sin(deltaLon / 2) ** 2

  return 2 * earthRadiusKm * Math.asin(Math.sqrt(a))
}

describe('circlePolygon', () => {
  it('returns 64 points around the centre by default', () => {
    const points = circlePolygon(52.2297, 21.0122, 10)

    expect(points).toHaveLength(64)
  })

  it('starts due north at the requested radius', () => {
    const centre = { lat: 52.2297, lon: 21.0122 }
    const [lon, lat] = circlePolygon(centre.lat, centre.lon, 10)[0]

    expect(lon).toBeCloseTo(centre.lon, 5)
    expect(lat).toBeGreaterThan(centre.lat)
    expect(distanceKm(centre, { lat, lon })).toBeCloseTo(10, 1)
  })

  it('honours a custom step count and closes nowhere implicitly', () => {
    const points = circlePolygon(52.2297, 21.0122, 5, 12)

    expect(points).toHaveLength(12)
    expect(points[0]).not.toEqual(points[points.length - 1])
  })

  it('returns no points for a non-positive radius', () => {
    expect(circlePolygon(52.2297, 21.0122, 0)).toEqual([])
    expect(circlePolygon(52.2297, 21.0122, -1)).toEqual([])
  })
})
