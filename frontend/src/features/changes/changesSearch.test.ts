import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  CHANGES_DATE_ERROR,
  CHANGES_EVENT_TYPES,
  CHANGES_RANGE_ERROR,
  CHANGES_SEARCH_PARAM_KEYS,
  buildChangesSearch,
  changesDateRangeError,
  emptyChangesSearch,
  isValidBtsSiteKey,
  isValidIsoDate,
  parseChangesSearch,
} from './changesSearch'

const TODAY = new Date(2026, 11, 14, 12, 0, 0)

beforeEach(() => {
  vi.useFakeTimers()
  vi.setSystemTime(TODAY)
})

afterEach(() => {
  vi.useRealTimers()
})

describe('parseChangesSearch / buildChangesSearch', () => {
  it('returns date defaults for an empty search string', () => {
    const expected = {
      tab: 'stations',
      from: '2026-11-14',
      to: '2026-12-14',
      page: 1,
      eventType: 'all',
      siteKey: '',
    }

    expect(parseChangesSearch('')).toEqual({
      value: expected,
      invalidKeys: [],
    })
    expect(emptyChangesSearch()).toEqual(expected)
    expect(buildChangesSearch(emptyChangesSearch()).toString()).toBe('')
  })

  it('round-trips every supported parameter in canonical order', () => {
    const value = {
      tab: 'bts' as const,
      from: '2026-01-01',
      to: '2026-02-01',
      page: 3,
      eventType: 'BTS_MATCH_CHANGED',
      siteKey: 'uke:0123456789abcdef',
    }

    const params = buildChangesSearch(value)

    expect(Array.from(params.keys())).toEqual([...CHANGES_SEARCH_PARAM_KEYS])
    expect(params.get('tab')).toBe('bts')
    expect(params.get('from')).toBe('2026-01-01')
    expect(params.get('to')).toBe('2026-02-01')
    expect(params.get('page')).toBe('3')
    expect(params.get('eventType')).toBe('BTS_MATCH_CHANGED')
    expect(params.get('siteKey')).toBe('uke:0123456789abcdef')

    const parsed = parseChangesSearch(`?${params.toString()}`)

    expect(parsed).toEqual({ value, invalidKeys: [] })
    expect(buildChangesSearch(parsed.value).toString()).toBe(params.toString())
  })

  it('omits default and empty values from the serialized query', () => {
    const params = buildChangesSearch({
      tab: 'stations',
      from: '',
      to: '',
      page: 1,
      eventType: 'all',
      siteKey: '   ',
    })

    expect(params.toString()).toBe('')
  })

  it('accepts explicit defaults and normalizes them away on build', () => {
    const parsed = parseChangesSearch(
      '?tab=stations&from=2026-11-14&to=2026-12-14&page=1&eventType=all',
    )

    expect(parsed).toEqual({
      value: emptyChangesSearch(),
      invalidKeys: [],
    })

    const blankSite = parseChangesSearch('?siteKey=')
    expect(blankSite.invalidKeys).toEqual(['siteKey'])
    expect(blankSite.value.siteKey).toBe('')
  })

  it('trims site_key and normalizes a leading-zero page on build', () => {
    const parsed = parseChangesSearch(
      '?tab=bts&page=03&eventType=BTS_CHANGED&siteKey=%20cell:42%20',
    )

    expect(parsed.invalidKeys).toEqual([])
    expect(parsed.value).toEqual({
      tab: 'bts',
      from: '2026-11-14',
      to: '2026-12-14',
      page: 3,
      eventType: 'BTS_CHANGED',
      siteKey: 'cell:42',
    })
    expect(buildChangesSearch(parsed.value).get('page')).toBe('3')
  })

  it('drops malformed or unknown values and reports invalid keys in canonical order', () => {
    const parsed = parseChangesSearch(
      '?tab=other&from=2026-02-30&to=garbage&page=0&eventType=BTS_UNKNOWN&siteKey=office%3A12',
    )

    expect(parsed.value).toEqual(emptyChangesSearch())
    expect(parsed.invalidKeys).toEqual([
      'tab',
      'from',
      'to',
      'page',
      'eventType',
      'siteKey',
    ])

    for (const page of ['abc', '1.5', '-2', '0', '9007199254740992']) {
      const result = parseChangesSearch(`?page=${encodeURIComponent(page)}`)
      expect(result.value.page).toBe(1)
      expect(result.invalidKeys).toEqual(['page'])
    }
  })

  it('validates the four event types and the all sentinel', () => {
    for (const eventType of [...CHANGES_EVENT_TYPES, 'all']) {
      const parsed = parseChangesSearch(
        `?eventType=${encodeURIComponent(eventType)}`,
      )
      expect(parsed.invalidKeys).toEqual([])
      expect(parsed.value.eventType).toBe(eventType)
    }

    for (const invalid of [
      'bts_new',
      'BTS_NEW,BTS_CHANGED',
      'NEW',
      'BTS_NEW/',
      '',
    ]) {
      const parsed = parseChangesSearch(
        `?eventType=${encodeURIComponent(invalid)}`,
      )
      expect(parsed.value.eventType, invalid).toBe('all')
      expect(parsed.invalidKeys, invalid).toEqual(['eventType'])
    }
  })

  it('accepts only the documented uke: and cell: site_key shapes', () => {
    for (const valid of [
      'uke:0123456789abcdef',
      'uke:ffffffffffffffff',
      'cell:1',
      'cell:4103',
    ]) {
      expect(isValidBtsSiteKey(valid), valid).toBe(true)
      expect(
        parseChangesSearch(`?siteKey=${encodeURIComponent(valid)}`).invalidKeys,
        valid,
      ).toEqual([])
    }

    for (const invalid of [
      'uke:0123456789ABCDEF',
      'uke:0123456789abcde',
      'uke:0123456789abcdef0',
      'uke:',
      'cell:',
      'cell:-1',
      'cell:12a',
      'cell:1.5',
      'office:12',
    ]) {
      expect(isValidBtsSiteKey(invalid), invalid).toBe(false)
      const parsed = parseChangesSearch(
        `?siteKey=${encodeURIComponent(invalid)}`,
      )
      expect(parsed.value.siteKey, invalid).toBe('')
      expect(parsed.invalidKeys, invalid).toEqual(['siteKey'])
    }
  })

  it('requires valid ISO calendar dates with from on or before to', () => {
    expect(isValidIsoDate('2026-02-28')).toBe(true)
    expect(isValidIsoDate('2024-02-29')).toBe(true)
    for (const invalid of [
      '2026-02-30',
      '2026-2-03',
      '2026-02-03T00:00:00',
      '03.02.2026',
      '',
    ]) {
      expect(isValidIsoDate(invalid), invalid).toBe(false)
    }

    const onlyFrom = parseChangesSearch('?from=2026-01-01')
    expect(onlyFrom.invalidKeys).toEqual([])
    expect(onlyFrom.value.from).toBe('2026-01-01')
    expect(onlyFrom.value.to).toBe('2026-12-14')

    const onlyTo = parseChangesSearch('?to=2026-12-20')
    expect(onlyTo.invalidKeys).toEqual([])
    expect(onlyTo.value.from).toBe('2026-11-14')
    expect(onlyTo.value.to).toBe('2026-12-20')

    const reversed = parseChangesSearch(
      '?from=2026-02-01&to=2026-01-01',
    )
    expect(reversed.value).toEqual(emptyChangesSearch())
    expect(reversed.invalidKeys).toEqual(['from', 'to'])

    const invalidCalendar = parseChangesSearch('?from=2026-02-30')
    expect(invalidCalendar.value.from).toBe('2026-11-14')
    expect(invalidCalendar.invalidKeys).toEqual(['from'])
  })

  it('builds only parseable values and omits malformed dates as a pair', () => {
    expect(
      buildChangesSearch({
        tab: 'bogus' as never,
        from: 'garbage',
        to: '2026-01-01',
        page: Number.NaN,
        eventType: 'BOGUS',
        siteKey: 'bogus',
      }).toString(),
    ).toBe('')

    const singleBound = buildChangesSearch({
      ...emptyChangesSearch(),
      from: '2026-01-01',
    })
    expect(singleBound.toString()).toBe('from=2026-01-01')
    expect(parseChangesSearch(`?${singleBound.toString()}`)).toEqual({
      value: { ...emptyChangesSearch(), from: '2026-01-01' },
      invalidKeys: [],
    })

    expect(
      buildChangesSearch({
        ...emptyChangesSearch(),
        from: '2026-02-01',
        to: '2026-01-01',
      }).toString(),
    ).toBe('')
  })

  it('validates the date form range with Polish messages', () => {
    expect(changesDateRangeError('2026-01-01', '2026-02-01')).toBeNull()
    expect(changesDateRangeError('2026-02-01', '2026-02-01')).toBeNull()
    expect(changesDateRangeError('2026-02-01', '2026-01-01')).toBe(
      CHANGES_RANGE_ERROR,
    )
    expect(changesDateRangeError('', '2026-01-01')).toBe(CHANGES_DATE_ERROR)
    expect(changesDateRangeError('2026-02-30', '2026-03-01')).toBe(
      CHANGES_DATE_ERROR,
    )
  })
})
