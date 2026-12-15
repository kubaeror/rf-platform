import {
  EQUIPMENT_STATUSES,
  NUMBERING_CATEGORIES,
  OPERATOR_STATUSES,
  SATELLITE_CATEGORIES,
  SATELLITE_STATUSES,
} from './useOpenData'

/** Sentinel for an unset enum filter in Open Data section URLs. */
export const OPEN_DATA_ALL = 'all'

export interface SearchParseResult<T> {
  value: T
  invalidKeys: string[]
}

export const OPERATORS_SEARCH_PARAM_KEYS = ['q', 'status', 'page'] as const
export interface OperatorsSearch {
  q: string
  status: string
  page: number
}

export const EQUIPMENT_SEARCH_PARAM_KEYS = ['q', 'status', 'page'] as const
export interface EquipmentSearch {
  q: string
  status: string
  page: number
}

export const NUMBERING_SEARCH_PARAM_KEYS = [
  'category',
  'provider',
  'zone',
  'page',
] as const
export interface NumberingSearch {
  category: string
  provider: string
  zone: string
  page: number
}

export const SATELLITES_SEARCH_PARAM_KEYS = [
  'q',
  'category',
  'status',
  'freq_hz',
  'page',
] as const
export interface SatellitesSearch {
  q: string
  category: string
  status: string
  /** Search frequency in hertz, stored as `freq_hz` in the URL/API. */
  freqHz: number | null
  /** 1-based page number; API offset is `(page - 1) * limit`. */
  page: number
}

function normalizeSearch(search: string): string {
  return search.startsWith('?') ? search.slice(1) : search
}

function isAllowed(
  allowed: readonly string[],
  value: string,
): boolean {
  return allowed.includes(value)
}

function parseTextParam(
  params: URLSearchParams,
  key: string,
  invalid: Set<string>,
): string {
  if (!params.has(key)) {
    return ''
  }

  const value = (params.get(key) ?? '').trim()
  if (!value) {
    invalid.add(key)
    return ''
  }

  return value
}

function parseEnumFilter(
  params: URLSearchParams,
  key: string,
  allowed: readonly string[],
  invalid: Set<string>,
): string {
  if (!params.has(key)) {
    return OPEN_DATA_ALL
  }

  const raw = params.get(key) ?? ''
  if (raw === OPEN_DATA_ALL || isAllowed(allowed, raw)) {
    return raw
  }

  invalid.add(key)
  return OPEN_DATA_ALL
}

function buildEnumFilter(
  params: URLSearchParams,
  key: string,
  value: string,
  allowed: readonly string[],
): void {
  if (
    value !== OPEN_DATA_ALL &&
    isAllowed(allowed, value)
  ) {
    params.set(key, value)
  }
}

function parsePageParam(
  params: URLSearchParams,
  invalid: Set<string>,
): number {
  if (!params.has('page')) {
    return 1
  }

  const raw = (params.get('page') ?? '').trim()
  if (!/^\d+$/.test(raw)) {
    invalid.add('page')
    return 1
  }

  const parsed = Number(raw)
  if (!Number.isSafeInteger(parsed) || parsed < 1) {
    invalid.add('page')
    return 1
  }

  return parsed
}

function buildPageParam(params: URLSearchParams, page: number): void {
  if (Number.isSafeInteger(page) && page >= 2) {
    params.set('page', String(page))
  }
}

function parsePositiveIntParam(
  params: URLSearchParams,
  key: string,
  invalid: Set<string>,
): number | null {
  if (!params.has(key)) {
    return null
  }

  const raw = (params.get(key) ?? '').trim()
  if (!/^\d+$/.test(raw)) {
    invalid.add(key)
    return null
  }

  const parsed = Number(raw)
  if (!Number.isSafeInteger(parsed) || parsed < 1) {
    invalid.add(key)
    return null
  }

  return parsed
}

function buildPositiveIntParam(
  params: URLSearchParams,
  key: string,
  value: number | null,
): void {
  if (
    value !== null &&
    Number.isSafeInteger(value) &&
    value >= 1
  ) {
    params.set(key, String(value))
  }
}

export function emptyOperatorsSearch(): OperatorsSearch {
  return { q: '', status: OPEN_DATA_ALL, page: 1 }
}

export function parseOperatorsSearch(
  search: string,
): SearchParseResult<OperatorsSearch> {
  const params = new URLSearchParams(normalizeSearch(search))
  const invalid = new Set<string>()
  const value: OperatorsSearch = {
    q: parseTextParam(params, 'q', invalid),
    status: parseEnumFilter(
      params,
      'status',
      [...OPERATOR_STATUSES],
      invalid,
    ),
    page: parsePageParam(params, invalid),
  }

  return {
    value,
    invalidKeys: OPERATORS_SEARCH_PARAM_KEYS.filter((key) => invalid.has(key)),
  }
}

export function buildOperatorsSearch(value: OperatorsSearch): URLSearchParams {
  const params = new URLSearchParams()
  const q = value.q.trim()
  if (q) {
    params.set('q', q)
  }
  buildEnumFilter(params, 'status', value.status, [...OPERATOR_STATUSES])
  buildPageParam(params, value.page)

  return params
}

export function emptyEquipmentSearch(): EquipmentSearch {
  return { q: '', status: OPEN_DATA_ALL, page: 1 }
}

export function parseEquipmentSearch(
  search: string,
): SearchParseResult<EquipmentSearch> {
  const params = new URLSearchParams(normalizeSearch(search))
  const invalid = new Set<string>()
  const value: EquipmentSearch = {
    q: parseTextParam(params, 'q', invalid),
    status: parseEnumFilter(
      params,
      'status',
      [...EQUIPMENT_STATUSES],
      invalid,
    ),
    page: parsePageParam(params, invalid),
  }

  return {
    value,
    invalidKeys: EQUIPMENT_SEARCH_PARAM_KEYS.filter((key) => invalid.has(key)),
  }
}

export function buildEquipmentSearch(value: EquipmentSearch): URLSearchParams {
  const params = new URLSearchParams()
  const q = value.q.trim()
  if (q) {
    params.set('q', q)
  }
  buildEnumFilter(params, 'status', value.status, [...EQUIPMENT_STATUSES])
  buildPageParam(params, value.page)

  return params
}

export function emptyNumberingSearch(): NumberingSearch {
  return {
    category: OPEN_DATA_ALL,
    provider: '',
    zone: '',
    page: 1,
  }
}

export function parseNumberingSearch(
  search: string,
): SearchParseResult<NumberingSearch> {
  const params = new URLSearchParams(normalizeSearch(search))
  const invalid = new Set<string>()
  const value: NumberingSearch = {
    category: parseEnumFilter(
      params,
      'category',
      [...NUMBERING_CATEGORIES],
      invalid,
    ),
    provider: parseTextParam(params, 'provider', invalid),
    zone: parseTextParam(params, 'zone', invalid),
    page: parsePageParam(params, invalid),
  }

  return {
    value,
    invalidKeys: NUMBERING_SEARCH_PARAM_KEYS.filter((key) => invalid.has(key)),
  }
}

export function buildNumberingSearch(
  value: NumberingSearch,
): URLSearchParams {
  const params = new URLSearchParams()
  buildEnumFilter(
    params,
    'category',
    value.category,
    [...NUMBERING_CATEGORIES],
  )
  const provider = value.provider.trim()
  if (provider) {
    params.set('provider', provider)
  }
  const zone = value.zone.trim()
  if (zone) {
    params.set('zone', zone)
  }
  buildPageParam(params, value.page)

  return params
}

export function emptySatellitesSearch(): SatellitesSearch {
  return {
    q: '',
    category: OPEN_DATA_ALL,
    status: OPEN_DATA_ALL,
    freqHz: null,
    page: 1,
  }
}

export function parseSatellitesSearch(
  search: string,
): SearchParseResult<SatellitesSearch> {
  const params = new URLSearchParams(normalizeSearch(search))
  const invalid = new Set<string>()
  const value: SatellitesSearch = {
    q: parseTextParam(params, 'q', invalid),
    category: parseEnumFilter(
      params,
      'category',
      [...SATELLITE_CATEGORIES],
      invalid,
    ),
    status: parseEnumFilter(
      params,
      'status',
      [...SATELLITE_STATUSES],
      invalid,
    ),
    freqHz: parsePositiveIntParam(params, 'freq_hz', invalid),
    page: parsePageParam(params, invalid),
  }

  return {
    value,
    invalidKeys: SATELLITES_SEARCH_PARAM_KEYS.filter((key) => invalid.has(key)),
  }
}

export function buildSatellitesSearch(
  value: SatellitesSearch,
): URLSearchParams {
  const params = new URLSearchParams()
  const q = value.q.trim()
  if (q) {
    params.set('q', q)
  }
  buildEnumFilter(
    params,
    'category',
    value.category,
    [...SATELLITE_CATEGORIES],
  )
  buildEnumFilter(params, 'status', value.status, [...SATELLITE_STATUSES])
  buildPositiveIntParam(params, 'freq_hz', value.freqHz)
  buildPageParam(params, value.page)

  return params
}
