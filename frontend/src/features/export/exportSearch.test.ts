import { describe, expect, it } from 'vitest'

import {
  EXPORT_LIMIT_DEFAULT,
  EXPORT_LIMIT_MAX,
  buildExportSearch,
  emptyExportSearch,
  normalizeExportSearch,
  parseExportSearch,
} from './exportSearch'

describe('parseExportSearch / buildExportSearch', () => {
  it('returns empty state for an empty search string', () => {
    expect(parseExportSearch('')).toEqual({
      value: { params: {} },
      invalidKeys: [],
    })
    expect(emptyExportSearch()).toEqual({ params: {} })
    expect(buildExportSearch({ params: {} }).toString()).toBe('')
  })

  it('round-trips canonical top-level state and sorted filters', () => {
    const state = {
      resource: 'open-data/dab',
      format: 'csv' as const,
      limit: 250,
      params: { q: 'Warszawa', bbox: '14,49,24.2,54.9' },
    }

    const params = buildExportSearch(state)
    expect(Array.from(params.keys())).toEqual([
      'resource',
      'format',
      'limit',
      'bbox',
      'q',
    ])
    expect(params.get('resource')).toBe('open-data/dab')
    expect(params.get('format')).toBe('csv')
    expect(params.get('limit')).toBe('250')
    expect(params.get('q')).toBe('Warszawa')

    const parsed = parseExportSearch(`?${params.toString()}`)
    expect(parsed).toEqual({ value: state, invalidKeys: [] })
    expect(buildExportSearch(parsed.value).toString()).toBe(params.toString())
  })

  it('trims values and drops invalid format, limit, and blank filters', () => {
    const parsed = parseExportSearch(
      '?resource=%20open-data/dab%20&format=xml&limit=0&q=%20Warszawa%20&source=%20&extra=1',
    )
    expect(parsed).toEqual({
      value: {
        resource: 'open-data/dab',
        params: { extra: '1', q: 'Warszawa' },
      },
      invalidKeys: ['format', 'limit', 'source'],
    })
    expect(buildExportSearch(parsed.value).toString()).toBe(
      'resource=open-data%2Fdab&extra=1&q=Warszawa',
    )
  })

  it('keeps only the first value per key and ignores blank top-level values', () => {
    const parsed = parseExportSearch(
      '?resource=&format=csv&format=json&limit=10&limit=20&q=first&q=second',
    )
    expect(parsed).toEqual({
      value: { format: 'csv', limit: 10, params: { q: 'first' } },
      invalidKeys: ['resource'],
    })
  })

  it('bounds the limit to 1..5000 and normalizes number strings', () => {
    expect(parseExportSearch('?limit=1').value.limit).toBe(1)
    expect(parseExportSearch('?limit=0500').value.limit).toBe(500)
    expect(parseExportSearch(`?limit=${EXPORT_LIMIT_MAX}`).value.limit).toBe(
      EXPORT_LIMIT_MAX,
    )
    for (const raw of ['0', '5001', '-1', '1.5', 'abc', '']) {
      const parsed = parseExportSearch(`?limit=${raw}`)
      expect(parsed.value.limit, raw).toBeUndefined()
      expect(parsed.invalidKeys, raw).toEqual(['limit'])
    }
  })

  it('normalizes state and omits blank/invalid values', () => {
    expect(
      normalizeExportSearch({
        resource: '  stations ',
        format: 'json',
        limit: EXPORT_LIMIT_DEFAULT,
        params: { q: '  Alpha ', kind: '  ', bbox: ' 14,49,24,55 ' },
      }),
    ).toEqual({
      resource: 'stations',
      format: 'json',
      limit: EXPORT_LIMIT_DEFAULT,
      params: { bbox: '14,49,24,55', q: 'Alpha' },
    })
  })
})
