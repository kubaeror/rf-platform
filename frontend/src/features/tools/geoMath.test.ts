import { describe, expect, it } from 'vitest'

import {
  formatDms,
  haversineMeters,
  initialBearingDeg,
  latLonToMaidenhead,
  maidenheadToLatLon,
  parseCoordinate,
} from './geoMath'

const WARSAW = { lat: 52.2297, lon: 21.0122 }
const KRAKOW = { lat: 50.0647, lon: 19.945 }

function expectClose(actual: number, expected: number, tolerance: number) {
  expect(Math.abs(actual - expected)).toBeLessThanOrEqual(tolerance)
}

describe('geoMath', () => {
  it('computes the great-circle distance and initial bearing', () => {
    const distance = haversineMeters(WARSAW, KRAKOW) / 1000
    expectClose(distance, 251.98, 0.5)
    expect(haversineMeters(WARSAW, WARSAW)).toBe(0)

    expectClose(initialBearingDeg(WARSAW, KRAKOW), 197.6, 0.2)
    expectClose(initialBearingDeg(KRAKOW, WARSAW), 16.8, 0.2)
    expect(initialBearingDeg(WARSAW, WARSAW)).toBe(0)
  })

  it('converts coordinates to Maidenhead locators with 4/6/8 precision', () => {
    expect(latLonToMaidenhead(WARSAW.lat, WARSAW.lon)).toBe('KO02mf')
    expect(latLonToMaidenhead(WARSAW.lat, WARSAW.lon, 4)).toBe('KO02')
    expect(latLonToMaidenhead(WARSAW.lat, WARSAW.lon, 8)).toBe('KO02mf15')
    expect(latLonToMaidenhead(0, 0, 4)).toBe('JJ00')
  })

  it('validates Maidenhead coordinates and precision', () => {
    expect(() => latLonToMaidenhead(91, 0)).toThrow(RangeError)
    expect(() => latLonToMaidenhead(0, -181)).toThrow(RangeError)
    expect(() => latLonToMaidenhead(0, 0, 5 as never)).toThrow(RangeError)
  })

  it('converts a Maidenhead locator to the centre of its square', () => {
    const centre = maidenheadToLatLon('KO02mf')
    expect(centre).not.toBeNull()
    expectClose(centre!.lat, 52.2291667, 0.001)
    expectClose(centre!.lon, 21.0416667, 0.001)
    expect(latLonToMaidenhead(centre!.lat, centre!.lon)).toBe('KO02mf')

    const field = maidenheadToLatLon('ko02')
    expect(field).not.toBeNull()
    expect(latLonToMaidenhead(field!.lat, field!.lon, 4)).toBe('KO02')
  })

  it('rejects malformed Maidenhead locators', () => {
    expect(maidenheadToLatLon('KO0')).toBeNull()
    expect(maidenheadToLatLon('')).toBeNull()
    expect(maidenheadToLatLon('ZZZZ')).toBeNull()
    expect(maidenheadToLatLon('1234')).toBeNull()
    expect(maidenheadToLatLon('KO02mf15xx')).toBeNull()
  })

  it('parses decimal coordinates with dots, commas, and spaces', () => {
    expect(parseCoordinate('52.2297, 21.0122')).toEqual({
      lat: 52.2297,
      lon: 21.0122,
    })
    expect(parseCoordinate('52.2297 21.0122')).toEqual({
      lat: 52.2297,
      lon: 21.0122,
    })
    const comma = parseCoordinate('52,2297 21,0122')
    expect(comma).not.toBeNull()
    expectClose(comma!.lat, 52.2297, 1e-6)
    expectClose(comma!.lon, 21.0122, 1e-6)
    expect(parseCoordinate('-33.8688, 151.2093')).toEqual({
      lat: -33.8688,
      lon: 151.2093,
    })
  })

  it('parses DMS coordinates with hemisphere letters', () => {
    const parsed = parseCoordinate(`52°13'46.9"N 21°00'44.0"E`)
    expect(parsed).not.toBeNull()
    expectClose(parsed!.lat, 52.2296944444, 1e-6)
    expectClose(parsed!.lon, 21.0122222222, 1e-6)

    const southWest = parseCoordinate(`33°52'07.7"S 70°40'09.5"W`)
    expect(southWest).not.toBeNull()
    expectClose(southWest!.lat, -33.8688055556, 1e-5)
    expectClose(southWest!.lon, -70.6693055556, 1e-5)
  })

  it('rejects invalid coordinate ranges and malformed text', () => {
    expect(parseCoordinate('91, 21')).toBeNull()
    expect(parseCoordinate('52, 181')).toBeNull()
    expect(parseCoordinate('52°99\'00.0"N 21°00\'00.0"E')).toBeNull()
    expect(parseCoordinate('Warszawa')).toBeNull()
    expect(parseCoordinate('')).toBeNull()
  })

  it('formats coordinates as DMS and round-trips through the parser', () => {
    expect(formatDms(52.2297, 'lat')).toBe(`52°13'46.9"N`)
    expect(formatDms(21.0122, 'lon')).toBe(`21°00'43.9"E`)
    expect(formatDms(-33.8688, 'lat')).toBe(`33°52'07.7"S`)
    expect(formatDms(-70.6693, 'lon')).toBe(`70°40'09.5"W`)

    const formatted = `${formatDms(WARSAW.lat, 'lat')} ${formatDms(WARSAW.lon, 'lon')}`
    const parsed = parseCoordinate(formatted)
    expect(parsed).not.toBeNull()
    expectClose(parsed!.lat, WARSAW.lat, 0.0001)
    expectClose(parsed!.lon, WARSAW.lon, 0.0001)
  })
})
