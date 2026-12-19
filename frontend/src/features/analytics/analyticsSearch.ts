/**
 * URL-owned filter and choropleth-level state for the `/analytics` coverage
 * page.
 *
 * Supported query parameters are `band`, `region`, `operator`, `source`, and
 * `regionLevel` (`1` voivodeships default, `2` counties). Values outside the
 * documented allowlists (or malformed/empty values) are dropped from state and
 * reported in `invalidKeys` so the page can rewrite the URL once with
 * `replace`; the default `regionLevel=1` is valid but canonicalized to absent.
 * Canonical serialization keeps a fixed key order, trims values, and omits
 * unset parameters. `regionLevel` is view state, not a data filter: it never
 * changes `/coverage` requests or the active-filter count.
 */

export const COVERAGE_BANDS = ['HF', 'VHF', 'UHF', 'SHF', 'EHF'] as const
export type CoverageBand = (typeof COVERAGE_BANDS)[number]

export const COVERAGE_REGIONS = [
  { code: '02', name: 'dolnośląskie' },
  { code: '04', name: 'kujawsko-pomorskie' },
  { code: '06', name: 'lubelskie' },
  { code: '08', name: 'lubuskie' },
  { code: '10', name: 'łódzkie' },
  { code: '12', name: 'małopolskie' },
  { code: '14', name: 'mazowieckie' },
  { code: '16', name: 'opolskie' },
  { code: '18', name: 'podkarpackie' },
  { code: '20', name: 'podlaskie' },
  { code: '22', name: 'pomorskie' },
  { code: '24', name: 'śląskie' },
  { code: '26', name: 'świętokrzyskie' },
  { code: '28', name: 'warmińsko-mazurskie' },
  { code: '30', name: 'wielkopolskie' },
  { code: '32', name: 'zachodniopomorskie' },
] as const

const REGION_CODES = new Set<string>(
  COVERAGE_REGIONS.map((region) => region.code),
)

/** Sentinel URL value for the “Nieprzypisane” region bucket. */
export const COVERAGE_REGION_UNASSIGNED = 'none'
/** Sentinel URL value for the unassigned operator bucket. */
export const COVERAGE_OPERATOR_UNASSIGNED = 'none'
/** Display label of the unassigned row/operator in API responses. */
export const COVERAGE_UNASSIGNED_LABEL = 'Nieprzypisane'

/** Maximum source_type filter length accepted by the API. */
export const COVERAGE_SOURCE_MAX_LENGTH = 30
/** Maximum operator-name filter length accepted by the API. */
export const COVERAGE_OPERATOR_MAX_LENGTH = 255

/** Choropleth boundary levels: `1` voivodeships (default), `2` counties. */
export const COVERAGE_REGION_LEVELS = ['1', '2'] as const
export type CoverageRegionLevel = (typeof COVERAGE_REGION_LEVELS)[number]

const COVERAGE_FILTER_PARAM_KEYS = [
  'band',
  'region',
  'operator',
  'source',
] as const

/** Canonical query parameter order for the `/analytics` URL. */
export const COVERAGE_SEARCH_PARAM_KEYS = [
  ...COVERAGE_FILTER_PARAM_KEYS,
  'regionLevel',
] as const

export type CoverageSearchParamKey = (typeof COVERAGE_SEARCH_PARAM_KEYS)[number]

export interface CoverageFilters {
  band?: string
  region?: string
  operator?: string
  source?: string
  /** `'1'` voivodeships, `'2'` counties; absent means the default `1`. */
  regionLevel?: string
}

export interface ParsedCoverageSearch {
  value: CoverageFilters
  invalidKeys: string[]
}

function normalizeSearch(search: string): string {
  return search.startsWith('?') ? search.slice(1) : search
}

export function isCoverageBand(value: string): value is CoverageBand {
  return (COVERAGE_BANDS as readonly string[]).includes(value)
}

export function isCoverageRegion(value: string): boolean {
  return (
    value === COVERAGE_REGION_UNASSIGNED ||
    REGION_CODES.has(value) ||
    /^\d{4}$/.test(value)
  )
}

export function isCoverageRegionLevel(
  value: string,
): value is CoverageRegionLevel {
  return (COVERAGE_REGION_LEVELS as readonly string[]).includes(value)
}

/** Effective choropleth level (`1` default, `2` counties) for URL state. */
export function coverageRegionLevel(filters: CoverageFilters): 1 | 2 {
  return filters.regionLevel === '2' ? 2 : 1
}

export function isValidCoverageOperator(value: string): boolean {
  return (
    value.length > 0 &&
    value.length <= COVERAGE_OPERATOR_MAX_LENGTH
  )
}

export function isValidCoverageSource(value: string): boolean {
  return value.length > 0 && value.length <= COVERAGE_SOURCE_MAX_LENGTH
}

function canonicalValue(
  key: CoverageSearchParamKey,
  raw: string,
): string | null {
  const value = raw.trim()
  if (!value) {
    return null
  }

  switch (key) {
    case 'band':
      return isCoverageBand(value) ? value : null
    case 'region':
      return isCoverageRegion(value) ? value : null
    case 'operator':
      return isValidCoverageOperator(value) ? value : null
    case 'source':
      return isValidCoverageSource(value) ? value : null
    case 'regionLevel':
      if (!isCoverageRegionLevel(value) || value === '1') {
        return null
      }
      return value
  }
}

/** Return a fresh empty filter set (no active filters). */
export function emptyCoverageFilters(): CoverageFilters {
  return {}
}

/** Drop unset, blank, or invalid values and order keys canonically. */
export function normalizeCoverageFilters(
  filters: CoverageFilters = {},
): CoverageFilters {
  const normalized: CoverageFilters = {}

  for (const key of COVERAGE_SEARCH_PARAM_KEYS) {
    const raw = filters[key]
    if (typeof raw !== 'string') {
      continue
    }
    const value = canonicalValue(key, raw)
    if (value !== null) {
      normalized[key] = value
    }
  }

  return normalized
}

/**
 * Parse the `/analytics` query string into canonical filter state. Malformed
 * or unknown values are dropped and reported in `invalidKeys` so the page can
 * rewrite the URL once with replace.
 */
export function parseCoverageSearch(search: string): ParsedCoverageSearch {
  const params = new URLSearchParams(normalizeSearch(search))
  const value: CoverageFilters = {}
  const invalid = new Set<string>()

  for (const key of COVERAGE_SEARCH_PARAM_KEYS) {
    if (!params.has(key)) {
      continue
    }
    const raw = params.get(key) ?? ''
    if (key === 'regionLevel' && raw.trim() === '1') {
      continue
    }
    const parsed = canonicalValue(key, raw)
    if (parsed === null) {
      invalid.add(key)
    } else {
      value[key] = parsed
    }
  }

  return {
    value,
    invalidKeys: COVERAGE_SEARCH_PARAM_KEYS.filter((key) => invalid.has(key)),
  }
}

/**
 * Serialize canonical coverage filters in fixed key order, omitting unset,
 * blank, and invalid values.
 */
export function buildCoverageSearch(
  filters: CoverageFilters,
): URLSearchParams {
  const params = new URLSearchParams()

  for (const key of COVERAGE_SEARCH_PARAM_KEYS) {
    const raw = filters[key]
    if (typeof raw !== 'string') {
      continue
    }
    const value = canonicalValue(key, raw)
    if (value !== null) {
      params.set(key, value)
    }
  }

  return params
}

/**
 * Clear only coverage data filters while preserving the view-level choice of
 * county boundaries (`regionLevel=2`); default level 1 is canonicalized away.
 */
export function clearCoverageDataFilters(
  filters: CoverageFilters,
): CoverageFilters {
  const next: CoverageFilters = {}
  if (coverageRegionLevel(filters) === 2) {
    next.regionLevel = '2'
  }
  return next
}

/** True when at least one valid data filter is active. */
export function hasCoverageFilters(filters: CoverageFilters): boolean {
  return coverageFilterCount(filters) > 0
}

/** Number of active data filters (used by status summaries and tests). */
export function coverageFilterCount(filters: CoverageFilters): number {
  return COVERAGE_FILTER_PARAM_KEYS.filter(
    (key) => canonicalValue(key, filters[key] ?? '') !== null,
  ).length
}
