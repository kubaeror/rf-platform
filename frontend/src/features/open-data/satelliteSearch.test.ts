import { describe, expect, it } from 'vitest'

import { ApiError } from '@/lib/api'
import { SATELLITE_NO_TLE_MESSAGE } from '@/lib/apiErrors'

import {
  DEFAULT_MIN_ELEVATION_DEG,
  DEFAULT_OBSERVER_LAT,
  DEFAULT_OBSERVER_LON,
  DEFAULT_PASS_HOURS,
  SATELLITE_ELEVATION_ERROR,
  SATELLITE_HOURS_ERROR,
  SATELLITE_LAT_ERROR,
  SATELLITE_LON_ERROR,
  formatPassDateTime,
  formatPassDuration,
  formatTleAgeHours,
  formatTransponderFrequency,
  isStaleTle,
  isSatelliteNoTleError,
  isValidSatellitePassRequest,
  satelliteTransponderStatusLabel,
  validateSatellitePassForm,
} from './satelliteSearch'

describe('satellite pass form validation', () => {
  it('accepts the Warsaw defaults and parses comma decimals', () => {
    expect(
      validateSatellitePassForm(25544, {
        lat: String(DEFAULT_OBSERVER_LAT),
        lon: String(DEFAULT_OBSERVER_LON),
        hours: String(DEFAULT_PASS_HOURS),
        minElevationDeg: String(DEFAULT_MIN_ELEVATION_DEG),
      }),
    ).toEqual({
      errors: {},
      request: {
        noradId: 25544,
        lat: DEFAULT_OBSERVER_LAT,
        lon: DEFAULT_OBSERVER_LON,
        hours: DEFAULT_PASS_HOURS,
        minElevationDeg: DEFAULT_MIN_ELEVATION_DEG,
      },
    })

    expect(
      validateSatellitePassForm(25544, {
        lat: ' 50,0614 ',
        lon: ' 19.945 ',
        hours: ' 12 ',
        minElevationDeg: ' 15,5 ',
      }),
    ).toEqual({
      errors: {},
      request: {
        noradId: 25544,
        lat: 50.0614,
        lon: 19.945,
        hours: 12,
        minElevationDeg: 15.5,
      },
    })
  })

  it('rejects out-of-range and malformed values with Polish errors', () => {
    const result = validateSatellitePassForm(25544, {
      lat: '91',
      lon: '-181',
      hours: '73',
      minElevationDeg: '91',
    })

    expect(result.request).toBeNull()
    expect(result.errors).toEqual({
      lat: SATELLITE_LAT_ERROR,
      lon: SATELLITE_LON_ERROR,
      hours: SATELLITE_HOURS_ERROR,
      minElevationDeg: SATELLITE_ELEVATION_ERROR,
    })

    for (const lat of ['', 'abc', '-91']) {
      const parsed = validateSatellitePassForm(25544, {
        lat,
        lon: '21.0122',
        hours: '24',
        minElevationDeg: '10',
      })
      expect(parsed.request).toBeNull()
      expect(parsed.errors.lat).toBe(SATELLITE_LAT_ERROR)
    }

    for (const hours of ['0', '1.5', 'abc', '73', '']) {
      const parsed = validateSatellitePassForm(25544, {
        lat: String(DEFAULT_OBSERVER_LAT),
        lon: String(DEFAULT_OBSERVER_LON),
        hours,
        minElevationDeg: '10',
      })
      expect(parsed.request).toBeNull()
      expect(parsed.errors.hours).toBe(SATELLITE_HOURS_ERROR)
    }

    for (const minElevationDeg of ['-1', '91', 'abc', '']) {
      const parsed = validateSatellitePassForm(25544, {
        lat: String(DEFAULT_OBSERVER_LAT),
        lon: String(DEFAULT_OBSERVER_LON),
        hours: '24',
        minElevationDeg,
      })
      expect(parsed.request).toBeNull()
      expect(parsed.errors.minElevationDeg).toBe(SATELLITE_ELEVATION_ERROR)
    }
  })

  it('validates complete request objects before enabling a query', () => {
    const valid = {
      noradId: 25544,
      lat: 52.2297,
      lon: 21.0122,
      hours: 24,
      minElevationDeg: 10,
    }

    expect(isValidSatellitePassRequest(valid)).toBe(true)
    expect(isValidSatellitePassRequest({ ...valid, noradId: 0 })).toBe(false)
    expect(isValidSatellitePassRequest({ ...valid, lat: 91 })).toBe(false)
    expect(isValidSatellitePassRequest({ ...valid, lon: -181 })).toBe(false)
    expect(isValidSatellitePassRequest({ ...valid, hours: 0 })).toBe(false)
    expect(isValidSatellitePassRequest({ ...valid, hours: 1.5 })).toBe(false)
    expect(isValidSatellitePassRequest({ ...valid, minElevationDeg: 91 })).toBe(
      false,
    )
  })
})

describe('satellite API error classification', () => {
  it('only classifies 422 satellite_has_no_tle as a no-TLE error', () => {
    expect(
      isSatelliteNoTleError(
        new ApiError(422, 'satellite_has_no_tle', 'no TLE'),
      ),
    ).toBe(true)
    expect(
      isSatelliteNoTleError(
        new ApiError(422, 'validation_error', 'invalid observer'),
      ),
    ).toBe(false)
    expect(
      isSatelliteNoTleError(
        new ApiError(400, 'satellite_has_no_tle', 'wrong status'),
      ),
    ).toBe(false)
    expect(isSatelliteNoTleError(new Error('no TLE'))).toBe(false)
    expect(SATELLITE_NO_TLE_MESSAGE).toMatch(/TLE/)
  })
})

describe('satellite display formatters', () => {
  it('formats SGP4 pass durations in Polish units', () => {
    expect(formatPassDuration(42)).toBe('42 s')
    expect(formatPassDuration(512)).toBe('8 min 32 s')
    expect(formatPassDuration(3_720)).toBe('1 h 2 min')
  })

  it('formats pass timestamps using pl-PL local time', () => {
    const iso = '2026-12-14T12:10:00Z'
    const expected = new Intl.DateTimeFormat('pl-PL', {
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    }).format(new Date(iso))

    expect(formatPassDateTime(iso)).toBe(expected)
    expect(formatPassDateTime('not-a-date')).toBe('—')
  })

  it('formats frequency ranges and TLE age, including the seven-day warning', () => {
    expect(formatTransponderFrequency(null, null)).toBe('—')
    expect(formatTransponderFrequency(437_800_000, null)).toBe(
      '437,800 MHz',
    )
    expect(
      formatTransponderFrequency(437_800_000, 437_900_000),
    ).toBe('437,800 MHz – 437,900 MHz')
    expect(formatTleAgeHours(12.5)).toBe('12,5 h')
    expect(isStaleTle(168)).toBe(false)
    expect(isStaleTle(168.1)).toBe(true)
    expect(isStaleTle(null)).toBe(false)
  })

  it('translates known transponder statuses and falls back for unknown values', () => {
    expect(satelliteTransponderStatusLabel('active')).toBe('Aktywny')
    expect(satelliteTransponderStatusLabel('inactive')).toBe('Nieaktywny')
    expect(satelliteTransponderStatusLabel('invalid')).toBe('Nieprawidłowy')
    expect(satelliteTransponderStatusLabel('mystery')).toBe(
      'Nieznana wartość',
    )
  })
})
