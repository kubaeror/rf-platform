import { describe, expect, it } from 'vitest'

import {
  buildEquipmentSearch,
  buildNumberingSearch,
  buildOperatorsSearch,
  buildSatellitesSearch,
  emptyEquipmentSearch,
  emptyNumberingSearch,
  emptyOperatorsSearch,
  emptySatellitesSearch,
  EQUIPMENT_SEARCH_PARAM_KEYS,
  NUMBERING_SEARCH_PARAM_KEYS,
  OPERATORS_SEARCH_PARAM_KEYS,
  parseEquipmentSearch,
  parseNumberingSearch,
  parseOperatorsSearch,
  parseSatellitesSearch,
  SATELLITES_SEARCH_PARAM_KEYS,
} from './openDataSearch'

describe('openDataSearch parsers/builders', () => {
  describe('operators', () => {
    it('returns defaults for an empty query and omits defaults on build', () => {
      expect(parseOperatorsSearch('')).toEqual({
        value: { q: '', status: 'all', page: 1 },
        invalidKeys: [],
      })
      expect(emptyOperatorsSearch()).toEqual(
        parseOperatorsSearch('').value,
      )
      expect(buildOperatorsSearch(emptyOperatorsSearch()).toString()).toBe('')
    })

    it('round-trips canonical values in stable parameter order', () => {
      const value = {
        q: 'Orange Polska',
        status: 'active',
        page: 3,
      }
      const params = buildOperatorsSearch(value)

      expect(Array.from(params.keys())).toEqual([
        ...OPERATORS_SEARCH_PARAM_KEYS,
      ])
      expect(parseOperatorsSearch(`?${params.toString()}`)).toEqual({
        value,
        invalidKeys: [],
      })
    })

    it('trims text and drops invalid or unknown values', () => {
      const parsed = parseOperatorsSearch(
        '?q=%20Orange%20&status=bogus&page=0&unknown=1',
      )

      expect(parsed).toEqual({
        value: { q: 'Orange', status: 'all', page: 1 },
        invalidKeys: ['status', 'page'],
      })

      const blank = parseOperatorsSearch('?q=%20%20')
      expect(blank.value).toEqual(emptyOperatorsSearch())
      expect(blank.invalidKeys).toEqual(['q'])
    })

    it('accepts explicit defaults without marking them invalid and normalizes pages', () => {
      expect(parseOperatorsSearch('?status=all&page=1')).toEqual({
        value: emptyOperatorsSearch(),
        invalidKeys: [],
      })
      expect(parseOperatorsSearch('?page=03').value.page).toBe(3)
      expect(buildOperatorsSearch({ q: '  ', status: 'nope', page: 0 }).toString()).toBe(
        '',
      )
    })
  })

  describe('equipment', () => {
    it('round-trips search, status and page', () => {
      const value = { q: 'ACME', status: 'aktualny', page: 2 }
      const params = buildEquipmentSearch(value)

      expect(Array.from(params.keys())).toEqual([
        ...EQUIPMENT_SEARCH_PARAM_KEYS,
      ])
      expect(parseEquipmentSearch(`?${params.toString()}`)).toEqual({
        value,
        invalidKeys: [],
      })
      expect(parseEquipmentSearch('?status=removed&page=abc')).toEqual({
        value: emptyEquipmentSearch(),
        invalidKeys: ['status', 'page'],
      })
    })
  })

  describe('numbering', () => {
    it('round-trips category, provider, zone and page with canonical order', () => {
      const value = {
        category: 'PSTN',
        provider: 'Orange',
        zone: 'Strefa 2',
        page: 4,
      }
      const params = buildNumberingSearch(value)

      expect(Array.from(params.keys())).toEqual([
        ...NUMBERING_SEARCH_PARAM_KEYS,
      ])
      expect(parseNumberingSearch(`?${params.toString()}`)).toEqual({
        value,
        invalidKeys: [],
      })
    })

    it('rejects unknown category and malformed page, keeping valid text', () => {
      const parsed = parseNumberingSearch(
        '?category=UNKNOWN&provider=%20Orange%20&zone=%20&page=-1',
      )

      expect(parsed).toEqual({
        value: {
          category: 'all',
          provider: 'Orange',
          zone: '',
          page: 1,
        },
        invalidKeys: ['category', 'zone', 'page'],
      })
      expect(emptyNumberingSearch()).toEqual({
        category: 'all',
        provider: '',
        zone: '',
        page: 1,
      })
    })
  })

  describe('satellites', () => {
    it('round-trips all filters including frequency and page', () => {
      const value = {
        q: 'ISS',
        category: 'amateur',
        status: 'IN_ORBIT',
        freqHz: 145_825_000,
        page: 2,
      }
      const params = buildSatellitesSearch(value)

      expect(Array.from(params.keys())).toEqual([
        ...SATELLITES_SEARCH_PARAM_KEYS,
      ])
      expect(params.get('freq_hz')).toBe('145825000')
      expect(parseSatellitesSearch(`?${params.toString()}`)).toEqual({
        value,
        invalidKeys: [],
      })
    })

    it('drops invalid category, status, frequency and page', () => {
      const parsed = parseSatellitesSearch(
        '?category=weather2&status=DEAD&freq_hz=abc&page=1.5',
      )

      expect(parsed.value).toEqual(emptySatellitesSearch())
      expect(parsed.invalidKeys).toEqual([
        'category',
        'status',
        'freq_hz',
        'page',
      ])

      for (const raw of ['0', '-2', '1.5', '9007199254740992']) {
        const result = parseSatellitesSearch(
          `?freq_hz=${encodeURIComponent(raw)}`,
        )
        expect(result.value.freqHz).toBeNull()
        expect(result.invalidKeys).toEqual(['freq_hz'])
      }
    })

    it('omits defaults and invalid values when building', () => {
      expect(
        buildSatellitesSearch({
          q: ' ',
          category: 'all',
          status: 'all',
          freqHz: 0,
          page: 1,
        }).toString(),
      ).toBe('')
      expect(
        buildSatellitesSearch({
          q: 'ISS',
          category: 'bad',
          status: 'bad',
          freqHz: Number.NaN,
          page: Number.NaN,
        }).toString(),
      ).toBe('q=ISS')
    })
  })
})
