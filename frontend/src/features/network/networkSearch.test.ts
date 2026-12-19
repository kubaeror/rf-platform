import { describe, expect, it } from 'vitest'

import {
  buildNetworkSearch,
  emptyNetworkSearch,
  NETWORK_SEARCH_PARAM_KEYS,
  parseNetworkSearch,
  type NetworkSearch,
} from './networkSearch'

function parse(search: string) {
  return parseNetworkSearch(new URLSearchParams(search))
}

describe('networkSearch', () => {
  it('returns defaults for an empty query and omits defaults on build', () => {
    expect(parse('')).toEqual({
      value: emptyNetworkSearch(),
      invalidKeys: [],
    })
    expect(emptyNetworkSearch()).toEqual({
      tab: 'cities',
      country: null,
      q: null,
      city: null,
      compare: [],
      operator: null,
      type: null,
      status: null,
      page: 1,
    })
    expect(buildNetworkSearch(emptyNetworkSearch())).toBe('')
  })

  it('round-trips canonical values in stable parameter order', () => {
    const value: NetworkSearch = {
      tab: 'facilities',
      country: 'PL',
      q: 'Warszawa',
      city: 12,
      compare: [2, 5, 9],
      operator: 'Orange',
      type: 'DATACENTER',
      status: 'ACTIVE',
      traffic_class: '1-5Gbps',
      page: 3,
    }
    const built = buildNetworkSearch(value)

    expect(built).toBe(
      'tab=facilities&country=PL&q=Warszawa&city=12&compare=2%2C5%2C9&operator=Orange&type=DATACENTER&status=ACTIVE&traffic_class=1-5Gbps&page=3',
    )
    expect(parse(`?${built}`)).toEqual({ value, invalidKeys: [] })
    expect(Array.from(new URLSearchParams(built).keys())).toEqual([
      ...NETWORK_SEARCH_PARAM_KEYS,
    ])
  })

  it('canonicalizes country uppercase and trims text', () => {
    const built = buildNetworkSearch({
      ...emptyNetworkSearch(),
      country: ' pl ',
      q: '  Warszawa  ',
      operator: '  Orange  ',
    })

    expect(built).toContain('country=PL')
    expect(built).toContain('q=Warszawa')
    expect(built).toContain('operator=Orange')
    expect(parse('?country=PL&q=%20Warszawa%20&operator=Orange').value).toMatchObject({
      country: 'PL',
      q: 'Warszawa',
      operator: 'Orange',
    })
  })

  it('marks invalid values and falls back to defaults', () => {
    const parsed = parse(
      '?tab=nope&country=pl&q=&city=0&compare=1,abc&operator=%20&type=BAD&status=X&traffic_class=WAT&page=0',
    )

    expect(parsed.value).toEqual(emptyNetworkSearch())
    expect(parsed.invalidKeys).toEqual([
      'tab',
      'country',
      'q',
      'city',
      'compare',
      'operator',
      'type',
      'status',
      'traffic_class',
      'page',
    ])
  })

  it('accepts only facility types on the facilities tab', () => {
    expect(parse('?tab=cities&type=DATACENTER')).toEqual({
      value: emptyNetworkSearch(),
      invalidKeys: ['type'],
    })
    expect(parse('?tab=ixps&type=DATACENTER').invalidKeys).toEqual(['type'])
    expect(parse('?tab=facilities&type=COLOCATION').value.type).toBe(
      'COLOCATION',
    )
    expect(parse('?tab=facilities&status=DECOMMISSIONED').value.status).toBe(
      'DECOMMISSIONED',
    )
  })

  it('validates compare ids as unique positive integers capped at three', () => {
    expect(parse('?compare=3,1,3').value.compare).toEqual([3, 1])
    expect(parse('?compare=1,2,3,4')).toEqual({
      value: emptyNetworkSearch(),
      invalidKeys: ['compare'],
    })
    expect(parse('?compare=1&&compare=2').value.compare).toEqual([1, 2])
    expect(parse('?compare=-1').invalidKeys).toEqual(['compare'])
    expect(parse('?compare=').invalidKeys).toEqual(['compare'])
  })

  it('rejects text longer than 120 characters and invalid pages', () => {
    const long = 'x'.repeat(121)
    const parsed = parse(
      `?q=${long}&operator=${long}&page=abc`,
    )

    expect(parsed.value.q).toBeNull()
    expect(parsed.value.operator).toBeNull()
    expect(parsed.value.page).toBe(1)
    expect(parsed.invalidKeys).toEqual(['q', 'operator', 'page'])
    expect(buildNetworkSearch({
      ...emptyNetworkSearch(),
      q: long,
      operator: long,
      page: 0,
    })).toBe('')
  })

  it('drops type from the built URL on non-facility tabs', () => {
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        tab: 'cities',
        type: 'DATACENTER',
      }),
    ).toBe('')
  })
})
