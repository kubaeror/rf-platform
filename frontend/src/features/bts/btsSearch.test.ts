import { describe, expect, it } from 'vitest'

import {
  BTS_SEARCH_PARAM_KEYS,
  buildBtsSearch,
  emptyBtsSearch,
  parseBtsSearch,
} from './btsSearch'

describe('parseBtsSearch / buildBtsSearch', () => {
  it('returns defaults for an empty search string', () => {
    expect(parseBtsSearch('')).toEqual({
      value: {
        q: '',
        source: 'all',
        operator: 'all',
        network: 'all',
        status: 'all',
        page: 1,
        site: null,
      },
      invalidKeys: [],
    })
    expect(emptyBtsSearch()).toEqual(parseBtsSearch('').value)
    expect(buildBtsSearch(emptyBtsSearch()).toString()).toBe('')
  })

  it('round-trips every supported parameter in canonical order', () => {
    const value = {
      q: 'Orange LTE',
      source: 'uke',
      operator: 'orange',
      network: 'LTE',
      status: 'ACTIVE',
      page: 3,
      site: 'uke:1111111111111111',
    }

    const params = buildBtsSearch(value)

    expect(Array.from(params.keys())).toEqual([...BTS_SEARCH_PARAM_KEYS])
    expect(params.get('network')).toBe('LTE')
    expect(params.get('page')).toBe('3')

    const parsed = parseBtsSearch(`?${params.toString()}`)

    expect(parsed).toEqual({ value, invalidKeys: [] })
    expect(buildBtsSearch(parsed.value).toString()).toBe(params.toString())
  })

  it('omits default and empty values from the serialized query', () => {
    const params = buildBtsSearch({
      q: '   ',
      source: 'all',
      operator: 'all',
      network: 'all',
      status: 'all',
      page: 1,
      site: '   ',
    })

    expect(params.toString()).toBe('')
  })

  it('treats explicit default parameters as defaults without marking them invalid', () => {
    const parsed = parseBtsSearch(
      '?q=&source=all&operator=all&network=all&status=all&page=1&site=',
    )

    expect(parsed.invalidKeys).toEqual(['q', 'site'])
    expect(parsed.value).toEqual(emptyBtsSearch())

    const defaults = parseBtsSearch(
      '?source=all&operator=all&network=all&status=all&page=1',
    )
    expect(defaults).toEqual({ value: emptyBtsSearch(), invalidKeys: [] })
  })

  it('trims identifiers and query text while parsing', () => {
    const parsed = parseBtsSearch(
      '?q=%20Orange%20&source=matched&operator=orange&network=NR&status=ACTIVE&page=2&site=%20uke%3Aabc%20',
    )

    expect(parsed.invalidKeys).toEqual([])
    expect(parsed.value).toEqual({
      q: 'Orange',
      source: 'matched',
      operator: 'orange',
      network: 'NR',
      status: 'ACTIVE',
      page: 2,
      site: 'uke:abc',
    })
  })

  it('drops malformed or unknown values and reports invalid keys in canonical order', () => {
    const parsed = parseBtsSearch(
      '?q=%20%20&source=bogus&operator=nope&network=5G&status=DEAD&page=0&site=%20',
    )

    expect(parsed.value).toEqual(emptyBtsSearch())
    expect(parsed.invalidKeys).toEqual([
      'q',
      'source',
      'operator',
      'network',
      'status',
      'page',
      'site',
    ])

    for (const page of ['abc', '1.5', '-2', '0', '9007199254740992']) {
      const result = parseBtsSearch(`?page=${encodeURIComponent(page)}`)
      expect(result.value.page).toBe(1)
      expect(result.invalidKeys).toEqual(['page'])
    }
  })

  it('accepts leading zeroes as a valid integer page but normalizes them on build', () => {
    const parsed = parseBtsSearch('?page=03')

    expect(parsed.value.page).toBe(3)
    expect(parsed.invalidKeys).toEqual([])
    expect(buildBtsSearch(parsed.value).get('page')).toBe('3')
  })

  it('omits invalid values instead of emitting an unparseable query', () => {
    const params = buildBtsSearch({
      q: '  Orange  ',
      source: 'bogus',
      operator: 'nope',
      network: '5G',
      status: 'DEAD',
      page: Number.NaN,
      site: '  ',
    })

    expect(params.toString()).toBe('q=Orange')
  })
})
