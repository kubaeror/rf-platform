import { describe, expect, it } from 'vitest'

import { circlePolygon, metersPerPixel, scaleBarForZoom } from './geo'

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


describe('metersPerPixel', () => {
  it('uses the Web Mercator 512px tile resolution with cosine latitude', () => {
    const equator = metersPerPixel(0, 0)
    expect(equator).toBeCloseTo(78271.516964, 3)
    expect(metersPerPixel(0, 5)).toBeCloseTo(equator / 32, 5)
    expect(metersPerPixel(52.2297, 10)).toBeCloseTo(
      (equator * Math.cos((52.2297 * Math.PI) / 180)) / 1024,
      6,
    )
    expect(metersPerPixel(60, 10)).toBeLessThan(metersPerPixel(0, 10))
  })

  it('returns zero for invalid latitude or zoom', () => {
    expect(metersPerPixel(Number.NaN, 10)).toBe(0)
    expect(metersPerPixel(52, Number.POSITIVE_INFINITY)).toBe(0)
    expect(metersPerPixel(91, 10)).toBe(0)
    expect(metersPerPixel(52, -1)).toBe(0)
    expect(metersPerPixel(52, 25)).toBe(0)
  })
})

describe('scaleBarForZoom', () => {
  it('returns a nice round distance/label fitting inside max pixels', () => {
    const scale = scaleBarForZoom(52.2297, 10)

    expect(scale.meters).toBeGreaterThan(0)
    expect(scale.pixels).toBeGreaterThan(0)
    expect(scale.pixels).toBeLessThanOrEqual(120)
    expect(scale.label).toMatch(/^(?:\d+(?:,\d+)? (?:m|km))$/)
    expect(scale.meters / metersPerPixel(52.2297, 10)).toBeCloseTo(
      scale.pixels,
      5,
    )
  })

  it('uses kilometre labels for large distances and metre labels when zoomed in', () => {
    const country = scaleBarForZoom(52, 5)
    expect(country.label).toMatch(/km$/)
    expect(country.meters).toBeGreaterThanOrEqual(1000)
    expect(country.pixels).toBeLessThanOrEqual(120)

    const street = scaleBarForZoom(52, 16)
    expect(street.label).toMatch(/m$/)
    expect(street.meters).toBeLessThan(1000)
    expect(street.pixels).toBeLessThanOrEqual(120)
  })

  it('honours a custom max pixel width and rejects invalid input', () => {
    const narrow = scaleBarForZoom(52, 12, 60)
    expect(narrow.pixels).toBeLessThanOrEqual(60)
    expect(scaleBarForZoom(Number.NaN, 10)).toEqual({
      meters: 0,
      pixels: 0,
      label: '—',
    })
    expect(scaleBarForZoom(52, 99)).toEqual({
      meters: 0,
      pixels: 0,
      label: '—',
    })
  })
})
