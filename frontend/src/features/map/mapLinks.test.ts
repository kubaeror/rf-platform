import { describe, expect, it } from 'vitest'

import { mapHref } from './mapLinks'

describe('mapHref', () => {
  it('builds a bare map link for no target', () => {
    expect(mapHref()).toBe('/map')
    expect(mapHref({})).toBe('/map')
  })

  it('includes only the provided fields', () => {
    expect(mapHref({ panel: 'stations' })).toBe('/map?panel=stations')
    expect(mapHref({ station: 'station-1' })).toBe('/map?station=station-1')
    expect(mapHref({ live: { kind: 'repeater', id: 'rep-1' } })).toBe(
      '/map?live=repeater%3Arep-1',
    )
    expect(mapHref({ live: { kind: 'sonde', serial: 'S1234567' } })).toBe(
      '/map?live=sonde%3AS1234567',
    )
    expect(mapHref({ bts: 'uke:123' })).toBe('/map?bts=uke%3A123')
    expect(mapHref({ asOf: '2026-09-30' })).toBe('/map?as_of=2026-09-30')
    expect(mapHref({ layers: ['stations', 'bts'] })).toBe(
      '/map?layers=stations%2Cbts',
    )
  })

  it('combines fields and percent-encodes values', () => {
    expect(
      mapHref({
        panel: 'scanner',
        station: 'station 1',
        asOf: '2026-09-30',
        layers: ['stations'],
      }),
    ).toBe(
      '/map?as_of=2026-09-30&panel=scanner&station=station+1&layers=stations',
    )
  })
})
