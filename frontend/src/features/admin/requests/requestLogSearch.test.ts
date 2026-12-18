import { describe, expect, it } from 'vitest'

import {
  REQUEST_LOG_DATE_ERROR,
  REQUEST_LOG_METHOD_FILTER_VALUES,
  REQUEST_LOG_RANGE_ERROR,
  REQUEST_LOG_SEARCH_PARAM_KEYS,
  REQUEST_LOG_STATUS_ERROR,
  buildRequestLogSearch,
  emptyRequestLogSearch,
  isValidRequestLogDate,
  isValidRequestLogStatus,
  parseRequestLogSearch,
  requestLogDateRangeError,
  requestLogDateRangeQuery,
  type RequestLogSearch,
} from './requestLogSearch'

describe('parseRequestLogSearch / buildRequestLogSearch', () => {
  it('returns defaults for an empty search string', () => {
    const expected: RequestLogSearch = {
      username: '',
      method: 'ALL',
      route: '',
      status: '',
      from: '',
      to: '',
      page: 1,
    }

    expect(parseRequestLogSearch('')).toEqual({
      value: expected,
      invalidKeys: [],
    })
    expect(emptyRequestLogSearch()).toEqual(expected)
    expect(buildRequestLogSearch(emptyRequestLogSearch()).toString()).toBe('')
    expect(REQUEST_LOG_METHOD_FILTER_VALUES).toEqual([
      'ALL',
      'GET',
      'POST',
      'PUT',
      'PATCH',
      'DELETE',
      'HEAD',
      'OPTIONS',
    ])
  })

  it('round-trips every supported parameter in canonical order', () => {
    const value: RequestLogSearch = {
      username: 'Anna',
      method: 'GET',
      route: '/api/v1/bts',
      status: '404',
      from: '2026-12-01',
      to: '2026-12-14',
      page: 3,
    }

    const params = buildRequestLogSearch(value)

    expect(Array.from(params.keys())).toEqual([
      ...REQUEST_LOG_SEARCH_PARAM_KEYS,
    ])
    expect(params.get('username')).toBe('Anna')
    expect(params.get('method')).toBe('GET')
    expect(params.get('route')).toBe('/api/v1/bts')
    expect(params.get('status')).toBe('404')
    expect(params.get('from')).toBe('2026-12-01')
    expect(params.get('to')).toBe('2026-12-14')
    expect(params.get('page')).toBe('3')

    const parsed = parseRequestLogSearch(`?${params.toString()}`)

    expect(parsed).toEqual({ value, invalidKeys: [] })
    expect(buildRequestLogSearch(parsed.value).toString()).toBe(
      params.toString(),
    )
  })

  it('omits empty/default values and trims text filters', () => {
    expect(
      buildRequestLogSearch({
        username: '   ',
        method: 'ALL',
        route: '',
        status: '',
        from: '',
        to: '',
        page: 1,
      }).toString(),
    ).toBe('')

    const trimmed = buildRequestLogSearch({
      username: '  anna  ',
      method: 'POST',
      route: '  /api/v1/admin  ',
      status: ' 403 ',
      from: '2026-12-01',
      to: '2026-12-14',
      page: 2,
    })

    expect(trimmed.get('username')).toBe('anna')
    expect(trimmed.get('method')).toBe('POST')
    expect(trimmed.get('route')).toBe('/api/v1/admin')
    expect(trimmed.get('status')).toBe('403')
    expect(trimmed.get('page')).toBe('2')
  })

  it('treats blank text params as invalid and trims parsed values', () => {
    const blank = parseRequestLogSearch(
      '?username=&route=%20%20&method=&status=&from=&to=',
    )

    expect(blank.value).toEqual(emptyRequestLogSearch())
    expect(blank.invalidKeys).toEqual([
      'username',
      'method',
      'route',
      'status',
      'from',
      'to',
    ])

    const trimmed = parseRequestLogSearch(
      '?username=%20anna%20&route=%20%2Fapi%2Fv1%2Fbts%20&status=%20404%20',
    )

    expect(trimmed.invalidKeys).toEqual([])
    expect(trimmed.value.username).toBe('anna')
    expect(trimmed.value.route).toBe('/api/v1/bts')
    expect(trimmed.value.status).toBe('404')
  })

  it('validates method allowlist and status range', () => {
    for (const method of [
      'ALL',
      'GET',
      'POST',
      'PUT',
      'PATCH',
      'DELETE',
      'HEAD',
      'OPTIONS',
    ]) {
      const parsed = parseRequestLogSearch(`?method=${method}`)
      expect(parsed.value.method, method).toBe(method)
      expect(parsed.invalidKeys, method).toEqual([])
    }

    for (const method of ['get', 'TRACE', 'PATCH%20', 'FOO']) {
      const parsed = parseRequestLogSearch(`?method=${method}`)
      expect(parsed.value.method, method).toBe('ALL')
      expect(parsed.invalidKeys, method).toEqual(['method'])
    }

    for (const status of ['100', '200', '404', '599']) {
      expect(isValidRequestLogStatus(status), status).toBe(true)
    }
    for (const status of [
      '99',
      '600',
      '0',
      '4040',
      '040',
      'abc',
      '404.0',
      ' 404 ',
      '',
    ]) {
      expect(isValidRequestLogStatus(status), status).toBe(false)
    }

    const parsed = parseRequestLogSearch('?status=600')
    expect(parsed.value.status).toBe('')
    expect(parsed.invalidKeys).toEqual(['status'])

    expect(
      buildRequestLogSearch({
        ...emptyRequestLogSearch(),
        status: '600',
      }).toString(),
    ).toBe('')
    expect(
      buildRequestLogSearch({
        ...emptyRequestLogSearch(),
        status: '404',
      }).get('status'),
    ).toBe('404')
  })

  it('validates strict YYYY-MM-DD calendar dates', () => {
    expect(isValidRequestLogDate('2026-02-28')).toBe(true)
    expect(isValidRequestLogDate('2024-02-29')).toBe(true)

    for (const invalid of [
      '2026-02-29',
      '2026-02-30',
      '2026-13-01',
      '2026-00-10',
      '2026-2-03',
      '2026-02-03T00:00:00Z',
      '03.02.2026',
      '',
    ]) {
      expect(isValidRequestLogDate(invalid), invalid).toBe(false)
    }
  })

  it('drops malformed dates and reversed ranges and reports invalid keys in canonical order', () => {
    const malformed = parseRequestLogSearch(
      '?username=anna&method=TRACE&route=%20&status=999&from=bad&to=2026-02-30&page=0&extra=1',
    )

    expect(malformed.value).toEqual({
      ...emptyRequestLogSearch(),
      username: 'anna',
    })
    expect(malformed.invalidKeys).toEqual([
      'method',
      'route',
      'status',
      'from',
      'to',
      'page',
    ])

    const reversed = parseRequestLogSearch(
      '?from=2026-02-01&to=2026-01-01&method=GET',
    )

    expect(reversed.value).toEqual({
      ...emptyRequestLogSearch(),
      method: 'GET',
    })
    expect(reversed.invalidKeys).toEqual(['from', 'to'])

    const partial = parseRequestLogSearch('?from=2026-01-01')
    expect(partial.invalidKeys).toEqual([])
    expect(partial.value.from).toBe('2026-01-01')
    expect(partial.value.to).toBe('')

    const sameDay = parseRequestLogSearch('?from=2026-01-01&to=2026-01-01')
    expect(sameDay.invalidKeys).toEqual([])
    expect(sameDay.value.from).toBe('2026-01-01')
    expect(sameDay.value.to).toBe('2026-01-01')

    const trimmed = parseRequestLogSearch('?from=%202026-01-01%20')
    expect(trimmed.invalidKeys).toEqual([])
    expect(trimmed.value.from).toBe('2026-01-01')
  })

  it('drops malformed dates and reversed pairs when building', () => {
    expect(
      buildRequestLogSearch({
        ...emptyRequestLogSearch(),
        username: 'anna',
        from: 'garbage',
        to: '2026-01-01',
      }).toString(),
    ).toBe('username=anna&to=2026-01-01')

    expect(
      buildRequestLogSearch({
        ...emptyRequestLogSearch(),
        from: '2026-02-01',
        to: '2026-01-01',
      }).toString(),
    ).toBe('')

    expect(
      buildRequestLogSearch({
        ...emptyRequestLogSearch(),
        from: '2026-01-01',
        page: Number.NaN,
      }).toString(),
    ).toBe('from=2026-01-01')
  })

  it('normalizes leading-zero pages and rejects malformed pages', () => {
    const parsed = parseRequestLogSearch('?page=03')

    expect(parsed.value.page).toBe(3)
    expect(parsed.invalidKeys).toEqual([])
    expect(buildRequestLogSearch(parsed.value).get('page')).toBe('3')

    for (const page of ['abc', '1.5', '-2', '0', '9007199254740992']) {
      const result = parseRequestLogSearch(`?page=${encodeURIComponent(page)}`)
      expect(result.value.page, page).toBe(1)
      expect(result.invalidKeys, page).toEqual(['page'])
    }
  })
})

describe('request log filter helpers', () => {
  it('maps date inputs to inclusive UTC day bounds', () => {
    expect(
      requestLogDateRangeQuery({ from: '2026-12-01', to: '2026-12-14' }),
    ).toEqual({
      from: '2026-12-01T00:00:00Z',
      to: '2026-12-14T23:59:59Z',
    })
    expect(requestLogDateRangeQuery({ from: '2026-12-01', to: '' })).toEqual({
      from: '2026-12-01T00:00:00Z',
    })
    expect(requestLogDateRangeQuery({ from: '', to: '2026-12-14' })).toEqual({
      to: '2026-12-14T23:59:59Z',
    })
    expect(requestLogDateRangeQuery({ from: '', to: '' })).toEqual({})
    expect(requestLogDateRangeQuery({ from: 'bad', to: '2026-02-30' })).toEqual(
      {},
    )
  })

  it('validates optional date ranges', () => {
    expect(requestLogDateRangeError('', '')).toBeNull()
    expect(requestLogDateRangeError('2026-01-01', '')).toBeNull()
    expect(requestLogDateRangeError('', '2026-01-01')).toBeNull()
    expect(requestLogDateRangeError('2026-01-01', '2026-01-01')).toBeNull()
    expect(requestLogDateRangeError('2026-01-01', '2026-02-01')).toBeNull()
    expect(requestLogDateRangeError('2026-02-30', '2026-03-01')).toBe(
      REQUEST_LOG_DATE_ERROR,
    )
    expect(requestLogDateRangeError('2026-02-01', '2026-01-01')).toBe(
      REQUEST_LOG_RANGE_ERROR,
    )
  })

  it('exports Polish error messages', () => {
    expect(REQUEST_LOG_STATUS_ERROR).toBe(
      'Status musi być liczbą z zakresu 100–599.',
    )
  })
})
