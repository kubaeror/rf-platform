import { describe, expect, it } from 'vitest'

import {
  COVERAGE_BANDS,
  COVERAGE_OPERATOR_UNASSIGNED,
  COVERAGE_REGIONS,
  COVERAGE_REGION_LEVELS,
  COVERAGE_REGION_UNASSIGNED,
  COVERAGE_SEARCH_PARAM_KEYS,
  buildCoverageSearch,
  clearCoverageDataFilters,
  coverageFilterCount,
  coverageRegionLevel,
  emptyCoverageFilters,
  hasCoverageFilters,
  isCoverageBand,
  isCoverageRegion,
  isCoverageRegionLevel,
  isValidCoverageOperator,
  isValidCoverageSource,
  normalizeCoverageFilters,
  parseCoverageSearch,
} from './analyticsSearch'

describe('parseCoverageSearch / buildCoverageSearch', () => {
  it('returns empty filters for an empty search string', () => {
    expect(parseCoverageSearch('')).toEqual({ value: {}, invalidKeys: [] })
    expect(emptyCoverageFilters()).toEqual({})
    expect(buildCoverageSearch(emptyCoverageFilters()).toString()).toBe('')
  })

  it('round-trips every supported parameter in canonical key order', () => {
    const value = {
      band: 'VHF',
      region: '14',
      operator: 'Operator A',
      source: 'RRL',
      regionLevel: '2',
    }

    const params = buildCoverageSearch(value)

    expect(Array.from(params.keys())).toEqual([
      ...COVERAGE_SEARCH_PARAM_KEYS,
    ])
    expect(params.get('band')).toBe('VHF')
    expect(params.get('region')).toBe('14')
    expect(params.get('operator')).toBe('Operator A')
    expect(params.get('source')).toBe('RRL')
    expect(params.get('regionLevel')).toBe('2')

    const parsed = parseCoverageSearch(`?${params.toString()}`)
    expect(parsed).toEqual({ value, invalidKeys: [] })
    expect(buildCoverageSearch(parsed.value).toString()).toBe(
      params.toString(),
    )
  })

  it('accepts canonical unassigned sentinels and trims surrounding spaces', () => {
    expect(
      parseCoverageSearch(
        '?band=%20HF%20&region=none&operator=none&source=%20SIIS%20',
      ),
    ).toEqual({
      value: {
        band: 'HF',
        region: COVERAGE_REGION_UNASSIGNED,
        operator: COVERAGE_OPERATOR_UNASSIGNED,
        source: 'SIIS',
      },
      invalidKeys: [],
    })
  })

  it('drops malformed and unknown values and reports invalid keys in order', () => {
    const parsed = parseCoverageSearch(
      '?band=MF&region=99&operator=%20%20&source=' + 'x'.repeat(31),
    )

    expect(parsed).toEqual({
      value: {},
      invalidKeys: ['band', 'region', 'operator', 'source'],
    })
    expect(buildCoverageSearch(parsed.value).toString()).toBe('')

    expect(parseCoverageSearch('?band=vhf&region=1&operator=x&source=y')).toEqual({
      value: { operator: 'x', source: 'y' },
      invalidKeys: ['band', 'region'],
    })
  })

  it('ignores unrelated parameters and keeps the first valid value per key', () => {
    const parsed = parseCoverageSearch(
      '?foo=bar&band=HF&band=UHF&region=14&unknown=1',
    )

    expect(parsed).toEqual({
      value: { band: 'HF', region: '14' },
      invalidKeys: [],
    })
  })

  it('drops invalid values during canonical build and normalization', () => {
    const raw = {
      band: 'mf',
      region: '1',
      operator: '   ',
      source: 'x'.repeat(31),
      regionLevel: '3',
    }

    expect(buildCoverageSearch(raw).toString()).toBe('')
    expect(normalizeCoverageFilters(raw)).toEqual({})
    expect(
      normalizeCoverageFilters({
        source: ' RRL ',
        band: 'HF',
        operator: 'Operator A',
        region: '14',
        regionLevel: '2',
      }),
    ).toEqual({
      band: 'HF',
      region: '14',
      operator: 'Operator A',
      source: 'RRL',
      regionLevel: '2',
    })
  })

  it('parses, defaults, canonicalizes, and rejects regionLevel values', () => {
    for (const level of COVERAGE_REGION_LEVELS) {
      expect(isCoverageRegionLevel(level)).toBe(true)
    }
    expect(parseCoverageSearch('?regionLevel=1')).toEqual({
      value: {},
      invalidKeys: [],
    })
    expect(parseCoverageSearch('?regionLevel=2')).toEqual({
      value: { regionLevel: '2' },
      invalidKeys: [],
    })
    expect(parseCoverageSearch('?regionLevel=%201%20')).toEqual({
      value: {},
      invalidKeys: [],
    })
    expect(buildCoverageSearch({ regionLevel: '1' }).toString()).toBe('')
    expect(normalizeCoverageFilters({ regionLevel: '1' })).toEqual({})
    for (const invalid of ['', '0', '3', '2.0', 'powiaty', ' 2 ']) {
      expect(isCoverageRegionLevel(invalid), invalid).toBe(false)
    }

    expect(parseCoverageSearch('?regionLevel=3')).toEqual({
      value: {},
      invalidKeys: ['regionLevel'],
    })
    expect(parseCoverageSearch('?regionLevel=')).toEqual({
      value: {},
      invalidKeys: ['regionLevel'],
    })
    expect(buildCoverageSearch({ regionLevel: '3' }).toString()).toBe('')

    expect(coverageRegionLevel({})).toBe(1)
    expect(coverageRegionLevel({ regionLevel: '1' })).toBe(1)
    expect(coverageRegionLevel({ regionLevel: '2' })).toBe(2)
  })

  it('clears only data filters while preserving a non-default regionLevel', () => {
    expect(
      clearCoverageDataFilters({
        band: 'VHF',
        region: '14',
        operator: 'Operator A',
        source: 'RRL',
        regionLevel: '2',
      }),
    ).toEqual({ regionLevel: '2' })
    expect(
      clearCoverageDataFilters({ band: 'VHF', regionLevel: '1' }),
    ).toEqual({})
    expect(clearCoverageDataFilters({})).toEqual({})
  })

  it('hasCoverageFilters and coverageFilterCount ignore invalid values and regionLevel', () => {
    expect(hasCoverageFilters({})).toBe(false)
    expect(hasCoverageFilters({ band: 'BAD' })).toBe(false)
    expect(hasCoverageFilters({ regionLevel: '2' })).toBe(false)
    expect(coverageFilterCount({ band: 'BAD' })).toBe(0)
    expect(coverageFilterCount({ regionLevel: '2' })).toBe(0)

    const active = { band: 'SHF', region: 'none', source: 'UKEFM' }
    expect(hasCoverageFilters(active)).toBe(true)
    expect(coverageFilterCount(active)).toBe(3)
    expect(coverageFilterCount({ ...active, regionLevel: '2' })).toBe(3)
  })
})

describe('coverage filter validators', () => {
  it('accepts only the documented bands', () => {
    for (const band of COVERAGE_BANDS) {
      expect(isCoverageBand(band)).toBe(true)
    }
    for (const invalid of ['', 'hf', 'MF', 'HF,VHF', 'WIFI']) {
      expect(isCoverageBand(invalid), invalid).toBe(false)
    }
  })

  it('accepts the 16 TERYT codes, four-digit county codes, plus none', () => {
    expect(COVERAGE_REGIONS).toHaveLength(16)
    for (const region of COVERAGE_REGIONS) {
      expect(isCoverageRegion(region.code)).toBe(true)
    }
    expect(isCoverageRegion('none')).toBe(true)
    for (const county of ['1465', '0201', '1201']) {
      expect(isCoverageRegion(county), county).toBe(true)
    }
    for (const invalid of [
      '',
      '1',
      '146',
      '12345',
      '99',
      'NONE',
      '14a',
      '1465a',
      '14,16',
    ]) {
      expect(isCoverageRegion(invalid), invalid).toBe(false)
    }
  })

  it('bounds operator names and source types', () => {
    expect(isValidCoverageOperator('')).toBe(false)
    expect(isValidCoverageOperator('Operator A')).toBe(true)
    expect(isValidCoverageOperator('x'.repeat(255))).toBe(true)
    expect(isValidCoverageOperator('x'.repeat(256))).toBe(false)

    expect(isValidCoverageSource('')).toBe(false)
    expect(isValidCoverageSource('RRL')).toBe(true)
    expect(isValidCoverageSource('x'.repeat(30))).toBe(true)
    expect(isValidCoverageSource('x'.repeat(31))).toBe(false)
  })
})
