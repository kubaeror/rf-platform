import { describe, expect, it } from 'vitest'

import { mapHref } from '@/features/map/mapLinks'

import {
  formatStationCoordinates,
  stationMapLink,
  stationPermalink,
} from './stationLinks'

describe('stationLinks', () => {
  it('builds a canonical map link for a station and optional snapshot date', () => {
    expect(stationMapLink('station-1')).toBe(
      mapHref({ station: 'station-1', layers: ['stations'] }),
    )
    expect(stationMapLink('station-1')).toBe(
      '/map?station=station-1&layers=stations',
    )
    expect(stationMapLink('station 1', '2026-09-30')).toBe(
      '/map?as_of=2026-09-30&station=station+1&layers=stations',
    )
    expect(stationMapLink('station-1', null)).toBe(
      '/map?station=station-1&layers=stations',
    )
  })

  it('builds an absolute permalink from the current origin', () => {
    expect(stationPermalink('station-1')).toBe(
      `${window.location.origin}/map?station=station-1&layers=stations`,
    )
    expect(stationPermalink('station-1', '2026-09-30')).toBe(
      `${window.location.origin}/map?as_of=2026-09-30&station=station-1&layers=stations`,
    )
  })

  it('formats coordinates with a Maidenhead locator', () => {
    expect(formatStationCoordinates({ lat: 52.2297, lon: 21.0122 })).toBe(
      '52.2297, 21.0122 · KO02mf',
    )
    expect(formatStationCoordinates(null)).toBe('')
    expect(formatStationCoordinates(undefined)).toBe('')
    expect(
      formatStationCoordinates({ lat: Number.NaN, lon: 21.0122 }),
    ).toBe('')
  })
})
