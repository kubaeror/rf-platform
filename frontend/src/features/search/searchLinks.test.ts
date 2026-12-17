import { describe, expect, it } from 'vitest'

import { parseMapSearch } from '@/features/map/mapSearch'
import {
  parseAmateurSearch,
  parseDabSearch,
  parseDvbSearch,
  parseEquipmentSearch,
  parseOperatorsSearch,
} from '@/features/open-data/openDataSearch'
import type {
  AmateurNode,
  Equipment,
  ExternalOperator,
  SearchBroadcastSite,
  SearchBroadcastService,
} from '@/types/api'

import {
  amateurNodeHref,
  broadcastSiteHref,
  btsSiteHref,
  equipmentHref,
  operatorHref,
  stationHref,
} from './searchLinks'

function splitHref(href: string) {
  const url = new URL(href, 'https://rf.test')
  return {
    pathname: url.pathname,
    search: url.search,
    keys: [...url.searchParams.keys()],
    params: url.searchParams,
  }
}

function broadcastResult(
  service: SearchBroadcastService,
  name: string,
): SearchBroadcastSite {
  return {
    service,
    site: {
      id: 1,
      source_key: service === 'DAB' ? 'UKE_DAB' : 'UKE_DVB',
      external_id: 'SITE-1',
      name,
      city: 'Warszawa',
      address: null,
      voivodeship: 'MAZOWIECKIE',
      site_type: 'RTCN',
      height_amsl_m: null,
      lat: null,
      lon: null,
      transmitter_count: 1,
      networks: [],
      blocks: [],
      license: null,
      attribution: null,
    },
  }
}

describe('searchLinks', () => {
  it('links a station to the map with the station layer selected', () => {
    const href = stationHref({ id: 'station-1' })

    expect(href).toBe('/map?station=station-1&layers=stations')
    const parsed = parseMapSearch(href.slice(href.indexOf('?')))
    expect(parsed.invalidKeys).toEqual([])
    expect(parsed.value.station).toBe('station-1')
    expect(parsed.value.layers).toEqual(['stations'])
  })

  it('links a BTS site with only the accepted site query parameter', () => {
    const href = btsSiteHref({ site_key: 'uke:1111111111111111' })
    const parsed = splitHref(href)

    expect(href).toBe('/bts?site=uke%3A1111111111111111')
    expect(parsed.pathname).toBe('/bts')
    expect(parsed.keys).toEqual(['site'])
    expect(parsed.params.get('site')).toBe('uke:1111111111111111')
  })

  it('links operators and equipment using only the q parameter supported by their parsers', () => {
    const operatorLink = splitHref(
      operatorHref({ name: 'Orange Polska' } as Pick<ExternalOperator, 'name'>),
    )
    expect(operatorLink.pathname).toBe('/open-data/operators')
    expect(operatorLink.keys).toEqual(['q'])
    expect(operatorLink.params.get('q')).toBe('Orange Polska')
    expect(parseOperatorsSearch(operatorLink.search)).toEqual({
      value: { q: 'Orange Polska', status: 'all', page: 1 },
      invalidKeys: [],
    })

    const equipmentLink = splitHref(
      equipmentHref({ entity_name: 'ACME Radio' } as Pick<
        Equipment,
        'entity_name'
      >),
    )
    expect(equipmentLink.pathname).toBe('/open-data/equipment')
    expect(equipmentLink.keys).toEqual(['q'])
    expect(equipmentLink.params.get('q')).toBe('ACME Radio')
    expect(parseEquipmentSearch(equipmentLink.search)).toEqual({
      value: { q: 'ACME Radio', status: 'all', page: 1 },
      invalidKeys: [],
    })
  })

  it('links DAB and DVB sites to their section with only the q parameter', () => {
    const dabLink = splitHref(
      broadcastSiteHref(broadcastResult('DAB', 'RTCN Warszawa')),
    )
    expect(dabLink.pathname).toBe('/open-data/dab')
    expect(dabLink.keys).toEqual(['q'])
    expect(dabLink.params.get('q')).toBe('RTCN Warszawa')
    expect(parseDabSearch(dabLink.search)).toEqual({
      value: {
        q: 'RTCN Warszawa',
        voivodeship: 'all',
        network: '',
        scope: 'all',
        page: 1,
      },
      invalidKeys: [],
    })

    const dvbLink = splitHref(
      broadcastSiteHref(broadcastResult('DVB', 'RTCN Warszawa DVB')),
    )
    expect(dvbLink.pathname).toBe('/open-data/dvb')
    expect(dvbLink.keys).toEqual(['q'])
    expect(dvbLink.params.get('q')).toBe('RTCN Warszawa DVB')
    expect(parseDvbSearch(dvbLink.search)).toEqual({
      value: {
        q: 'RTCN Warszawa DVB',
        voivodeship: 'all',
        network: '',
        scope: 'all',
        page: 1,
      },
      invalidKeys: [],
    })
  })

  it('links amateur nodes by callsign or name using only the supported q parameter', () => {
    const withCallsign = splitHref(
      amateurNodeHref({
        callsign: 'SR5PZK',
        name: 'Warszawa Ursynów',
        external_id: '1906',
      } as Pick<AmateurNode, 'callsign' | 'name' | 'external_id'>),
    )
    expect(withCallsign.pathname).toBe('/open-data/amateur')
    expect(withCallsign.keys).toEqual(['q'])
    expect(withCallsign.params.get('q')).toBe('SR5PZK')
    expect(parseAmateurSearch(withCallsign.search).invalidKeys).toEqual([])
    expect(parseAmateurSearch(withCallsign.search).value.q).toBe('SR5PZK')

    const nameOnly = splitHref(
      amateurNodeHref({
        callsign: null,
        name: 'Warszawa Ursynów',
        external_id: '1906',
      } as Pick<AmateurNode, 'callsign' | 'name' | 'external_id'>),
    )
    expect(nameOnly.keys).toEqual(['q'])
    expect(nameOnly.params.get('q')).toBe('Warszawa Ursynów')
    expect(parseAmateurSearch(nameOnly.search).invalidKeys).toEqual([])

    const idOnly = splitHref(
      amateurNodeHref({
        callsign: null,
        name: null,
        external_id: '1906',
      } as Pick<AmateurNode, 'callsign' | 'name' | 'external_id'>),
    )
    expect(idOnly.params.get('q')).toBe('1906')
  })
})
