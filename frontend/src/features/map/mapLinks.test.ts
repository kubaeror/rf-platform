import { describe, expect, it } from 'vitest'

import { mapHref } from './mapLinks'
import {
  buildMapSearch,
  emptyMapSearch,
  parseMapSearch,
} from './mapSearch'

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

  it('canonicalizes conflicting selections using parse precedence', () => {
    expect(
      mapHref({
        live: { kind: 'repeater', id: 'r1' },
        station: 's1',
        bts: 'b1',
      }),
    ).toBe('/map?live=repeater%3Ar1')
    expect(mapHref({ station: 's1', bts: 'b1' })).toBe('/map?station=s1')
    expect(mapHref({ panel: 'los', station: 's1' })).toBe(
      '/map?panel=los&station=s1',
    )
    expect(mapHref({ panel: 'bogus' as never, station: 's1' })).toBe(
      '/map?station=s1',
    )
    expect(mapHref({ asOf: 'garbage', bts: 'b1' })).toBe(
      '/map?bts=b1',
    )
  })

  it('normalizes layers and drops invalid layer lists', () => {
    expect(
      mapHref({ layers: ['labels', 'stations', 'stations'] }),
    ).toBe('/map?layers=stations%2Clabels')
    expect(mapHref({ layers: ['stations', 'bogus'] })).toBe(
      '/map?layers=stations',
    )
    expect(mapHref({ layers: ['bogus'] })).toBe('/map')
    expect(mapHref({ layers: [] })).toBe('/map?layers=')
  })

  it('every emitted link round-trips through parse/build with no invalid keys', () => {
    const hrefs = [
      mapHref(),
      mapHref({
        live: { kind: 'repeater', id: 'r1' },
        station: 's1',
        bts: 'b1',
        panel: 'los',
        asOf: '2026-09-30',
        layers: ['labels', 'bts', 'stations'],
      }),
      mapHref({ panel: 'bogus' as never, layers: ['bogus'] }),
      mapHref({ live: { kind: 'sonde', serial: 'S1' }, layers: [] }),
    ]

    for (const href of hrefs) {
      const search = href.includes('?') ? href.slice(href.indexOf('?')) : ''
      const parsed = parseMapSearch(search)
      expect(parsed.invalidKeys, href).toEqual([])
      const rebuilt = buildMapSearch(parsed.value).toString()

      expect(rebuilt, href).toBe(search.replace(/^\?/, ''))
      expect(parseMapSearch(rebuilt).value, href).toEqual(parsed.value)
    }

    const conflicted = parseMapSearch(
      buildMapSearch({
        ...emptyMapSearch(),
        station: 's1',
        bts: 'b1',
      }).toString(),
    )
    expect(conflicted.invalidKeys).toEqual(['bts'])
    expect(mapHref({ station: 's1', bts: 'b1' })).toBe('/map?station=s1')
  })
})
