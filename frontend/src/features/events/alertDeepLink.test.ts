import { describe, expect, it } from 'vitest'

import { parseMapSearch } from '@/features/map/mapSearch'

import { alertDeepLink } from './alertDeepLink'

const STATION_ID = '11111111-2222-3333-4444-555555555555'
const REPEATER_ID = 'aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee'

describe('alertDeepLink', () => {
  it('links BTS sites to the encoded site query', () => {
    expect(
      alertDeepLink({
        entity_type: 'BTS_SITE',
        entity_id: 'uke:0123456789abcdef',
      }),
    ).toBe('/bts?site=uke%3A0123456789abcdef')
    expect(
      alertDeepLink({ entity_type: 'BTS_SITE', entity_id: 'cell:42' }),
    ).toBe('/bts?site=cell%3A42')
    expect(
      alertDeepLink({
        entity_type: 'BTS_SITE',
        entity_id: 'uke:a b&c',
      }),
    ).toBe('/bts?site=uke%3Aa%20b%26c')
  })

  it('falls back to the watchdogs page for an empty BTS site key', () => {
    expect(
      alertDeepLink({ entity_type: 'BTS_SITE', entity_id: '   ' }),
    ).toBe('/watchdogs')
  })

  it('links stations to the map with the stations layer', () => {
    const href = alertDeepLink({
      entity_type: 'STATION',
      entity_id: STATION_ID,
    })

    expect(href).toBe(`/map?station=${STATION_ID}&layers=stations`)
    const search = href.slice(href.indexOf('?'))
    const parsed = parseMapSearch(search)
    expect(parsed.invalidKeys).toEqual([])
    expect(parsed.value.station).toBe(STATION_ID)
    expect(parsed.value.layers).toEqual(['stations'])
  })

  it('extracts the station UUID from a CHANNEL entity id', () => {
    expect(
      alertDeepLink({
        entity_type: 'CHANNEL',
        entity_id: `${STATION_ID}:146501_1234`,
      }),
    ).toBe(`/map?station=${STATION_ID}&layers=stations`)
    expect(
      alertDeepLink({
        entity_type: 'CHANNEL',
        entity_id: STATION_ID,
      }),
    ).toBe(`/map?station=${STATION_ID}&layers=stations`)
  })

  it('falls back to watchdogs for a CHANNEL without a station UUID', () => {
    expect(
      alertDeepLink({ entity_type: 'CHANNEL', entity_id: 'channel-1' }),
    ).toBe('/watchdogs')
    expect(
      alertDeepLink({
        entity_type: 'CHANNEL',
        entity_id: 'not-a-uuid:channel-key',
      }),
    ).toBe('/watchdogs')
    expect(
      alertDeepLink({ entity_type: 'CHANNEL', entity_id: ':channel-key' }),
    ).toBe('/watchdogs')
    expect(alertDeepLink({ entity_type: 'CHANNEL', entity_id: '' })).toBe(
      '/watchdogs',
    )
  })

  it('links repeaters to the map live selection', () => {
    const href = alertDeepLink({
      entity_type: 'REPEATER',
      entity_id: REPEATER_ID,
    })

    expect(href).toBe(`/map?live=repeater%3A${REPEATER_ID}`)
    const parsed = parseMapSearch(href.slice(href.indexOf('?')))
    expect(parsed.invalidKeys).toEqual([])
    expect(parsed.value.live).toEqual({ kind: 'repeater', id: REPEATER_ID })
  })

  it('falls back to watchdogs for an invalid repeater id', () => {
    expect(
      alertDeepLink({ entity_type: 'REPEATER', entity_id: 'repeater-1' }),
    ).toBe('/watchdogs')
  })

  it('links satellites to their open-data detail drawer', () => {
    expect(
      alertDeepLink({ entity_type: 'SATELLITE', entity_id: '25544' }),
    ).toBe('/open-data/satellites?sat=25544')
    expect(
      alertDeepLink({ entity_type: ' satellite ', entity_id: ' 43017 ' }),
    ).toBe('/open-data/satellites?sat=43017')
    for (const invalid of ['', 'abc', '0', '-5', '25544x']) {
      expect(
        alertDeepLink({ entity_type: 'SATELLITE', entity_id: invalid }),
      ).toBe('/watchdogs')
    }
  })

  it('falls back to watchdogs for TEST and unknown entity types', () => {
    expect(
      alertDeepLink({ entity_type: 'TEST', entity_id: 'anything' }),
    ).toBe('/watchdogs')
    expect(alertDeepLink({ entity_type: '', entity_id: '' })).toBe('/watchdogs')
  })

  it('normalizes surrounding whitespace and entity type casing', () => {
    expect(
      alertDeepLink({
        entity_type: ' station ',
        entity_id: ` ${STATION_ID} `,
      }),
    ).toBe(`/map?station=${STATION_ID}&layers=stations`)
    expect(
      alertDeepLink({
        entity_type: 'bts_site',
        entity_id: ' uke:0123456789abcdef ',
      }),
    ).toBe('/bts?site=uke%3A0123456789abcdef')
  })
})
