import { describe, expect, it } from 'vitest'

import {
  AUDIT_DATE_ERROR,
  AUDIT_RANGE_ERROR,
  AUDIT_SEARCH_PARAM_KEYS,
  auditDateRangeError,
  auditDateRangeQuery,
  buildAuditSearch,
  emptyAuditSearch,
  isValidAuditDate,
  parseAuditSearch,
  type AuditSearch,
} from './auditSearch'

describe('parseAuditSearch / buildAuditSearch', () => {
  it('returns defaults for an empty search string', () => {
    const expected: AuditSearch = {
      action: '',
      actor: '',
      from: '',
      to: '',
      page: 1,
    }

    expect(parseAuditSearch('')).toEqual({
      value: expected,
      invalidKeys: [],
    })
    expect(emptyAuditSearch()).toEqual(expected)
    expect(buildAuditSearch(emptyAuditSearch()).toString()).toBe('')
  })

  it('round-trips every supported parameter in canonical order', () => {
    const value: AuditSearch = {
      action: 'PATCH /api/v1/admin/users/:id',
      actor: 'anna',
      from: '2026-12-01',
      to: '2026-12-14',
      page: 3,
    }

    const params = buildAuditSearch(value)

    expect(Array.from(params.keys())).toEqual([...AUDIT_SEARCH_PARAM_KEYS])
    expect(params.get('action')).toBe('PATCH /api/v1/admin/users/:id')
    expect(params.get('actor')).toBe('anna')
    expect(params.get('from')).toBe('2026-12-01')
    expect(params.get('to')).toBe('2026-12-14')
    expect(params.get('page')).toBe('3')

    const parsed = parseAuditSearch(`?${params.toString()}`)

    expect(parsed).toEqual({ value, invalidKeys: [] })
    expect(buildAuditSearch(parsed.value).toString()).toBe(params.toString())
  })

  it('omits empty and default values and trims action and actor', () => {
    const params = buildAuditSearch({
      action: '   ',
      actor: '  ',
      from: '',
      to: '',
      page: 1,
    })

    expect(params.toString()).toBe('')

    const trimmed = buildAuditSearch({
      action: '  POST /api/v1/admin/users  ',
      actor: '  anna  ',
      from: '2026-12-01',
      to: '2026-12-14',
      page: 2,
    })

    expect(trimmed.get('action')).toBe('POST /api/v1/admin/users')
    expect(trimmed.get('actor')).toBe('anna')
    expect(trimmed.get('page')).toBe('2')
  })

  it('treats blank text params as invalid and trims parsed values', () => {
    const blank = parseAuditSearch('?action=&actor=%20%20')

    expect(blank.value).toEqual(emptyAuditSearch())
    expect(blank.invalidKeys).toEqual(['action', 'actor'])

    const trimmed = parseAuditSearch(
      '?action=%20POST%20%2Fapi%2Fv1%2Fadmin%2Fusers%20&actor=%20anna%20',
    )

    expect(trimmed.invalidKeys).toEqual([])
    expect(trimmed.value.action).toBe('POST /api/v1/admin/users')
    expect(trimmed.value.actor).toBe('anna')
  })

  it('validates strict YYYY-MM-DD calendar dates', () => {
    expect(isValidAuditDate('2026-02-28')).toBe(true)
    expect(isValidAuditDate('2024-02-29')).toBe(true)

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
      expect(isValidAuditDate(invalid), invalid).toBe(false)
    }
  })

  it('drops malformed dates and reversed ranges and reports invalid keys in canonical order', () => {
    const malformed = parseAuditSearch(
      '?action=POST%20%2Fapi%2Fv1%2Fadmin%2Fusers&from=bad&to=2026-02-30&page=0&extra=1',
    )

    expect(malformed.value).toEqual({
      ...emptyAuditSearch(),
      action: 'POST /api/v1/admin/users',
    })
    expect(malformed.invalidKeys).toEqual(['from', 'to', 'page'])

    const reversed = parseAuditSearch(
      '?from=2026-02-01&to=2026-01-01&actor=anna',
    )

    expect(reversed.value).toEqual({
      ...emptyAuditSearch(),
      actor: 'anna',
    })
    expect(reversed.invalidKeys).toEqual(['from', 'to'])

    const partial = parseAuditSearch('?from=2026-01-01')
    expect(partial.invalidKeys).toEqual([])
    expect(partial.value.from).toBe('2026-01-01')
    expect(partial.value.to).toBe('')

    const sameDay = parseAuditSearch('?from=2026-01-01&to=2026-01-01')
    expect(sameDay.invalidKeys).toEqual([])
    expect(sameDay.value.from).toBe('2026-01-01')
    expect(sameDay.value.to).toBe('2026-01-01')

    const trimmed = parseAuditSearch('?from=%202026-01-01%20')
    expect(trimmed.invalidKeys).toEqual([])
    expect(trimmed.value.from).toBe('2026-01-01')
  })

  it('drops malformed dates and reversed pairs when building', () => {
    expect(
      buildAuditSearch({
        action: 'POST /api/v1/admin/users',
        actor: '',
        from: 'garbage',
        to: '2026-01-01',
        page: 1,
      }).toString(),
    ).toBe('action=POST+%2Fapi%2Fv1%2Fadmin%2Fusers&to=2026-01-01')

    expect(
      buildAuditSearch({
        action: '',
        actor: '',
        from: '2026-02-01',
        to: '2026-01-01',
        page: 1,
      }).toString(),
    ).toBe('')

    expect(
      buildAuditSearch({
        action: '',
        actor: '',
        from: '2026-01-01',
        to: '',
        page: Number.NaN,
      }).toString(),
    ).toBe('from=2026-01-01')
  })

  it('normalizes leading-zero pages and rejects malformed pages', () => {
    const parsed = parseAuditSearch('?page=03')

    expect(parsed.value.page).toBe(3)
    expect(parsed.invalidKeys).toEqual([])
    expect(buildAuditSearch(parsed.value).get('page')).toBe('3')

    for (const page of ['abc', '1.5', '-2', '0', '9007199254740992']) {
      const result = parseAuditSearch(`?page=${encodeURIComponent(page)}`)
      expect(result.value.page, page).toBe(1)
      expect(result.invalidKeys, page).toEqual(['page'])
    }
  })
})

describe('audit date helpers', () => {
  it('maps date inputs to inclusive UTC day bounds', () => {
    expect(
      auditDateRangeQuery({ from: '2026-12-01', to: '2026-12-14' }),
    ).toEqual({
      from: '2026-12-01T00:00:00Z',
      to: '2026-12-14T23:59:59Z',
    })
    expect(auditDateRangeQuery({ from: '2026-12-01', to: '' })).toEqual({
      from: '2026-12-01T00:00:00Z',
    })
    expect(auditDateRangeQuery({ from: '', to: '2026-12-14' })).toEqual({
      to: '2026-12-14T23:59:59Z',
    })
    expect(auditDateRangeQuery({ from: '', to: '' })).toEqual({})
    expect(auditDateRangeQuery({ from: 'bad', to: '2026-02-30' })).toEqual({})
  })

  it('validates optional date ranges', () => {
    expect(auditDateRangeError('', '')).toBeNull()
    expect(auditDateRangeError('2026-01-01', '')).toBeNull()
    expect(auditDateRangeError('', '2026-01-01')).toBeNull()
    expect(auditDateRangeError('2026-01-01', '2026-01-01')).toBeNull()
    expect(auditDateRangeError('2026-01-01', '2026-02-01')).toBeNull()
    expect(auditDateRangeError('2026-02-30', '2026-03-01')).toBe(
      AUDIT_DATE_ERROR,
    )
    expect(auditDateRangeError('2026-02-01', '2026-01-01')).toBe(
      AUDIT_RANGE_ERROR,
    )
  })
})
