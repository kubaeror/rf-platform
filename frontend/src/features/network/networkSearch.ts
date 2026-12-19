import { TRAFFIC_CLASS_LABELS } from './network'

export type NetworkTab =
  | 'cities'
  | 'facilities'
  | 'ixps'
  | 'analytics'
  | 'sources'

export interface NetworkSearch {
  tab: NetworkTab
  country: string | null
  q: string | null
  city: number | null
  compare: number[]
  operator: string | null
  type: string | null
  status: string | null
  traffic_class?: string | null
  page: number
}

export interface NetworkSearchParseResult {
  value: NetworkSearch
  invalidKeys: string[]
}

export const NETWORK_TABS: readonly NetworkTab[] = [
  'cities',
  'facilities',
  'ixps',
  'analytics',
  'sources',
]

export const NETWORK_TYPES = [
  'DATACENTER',
  'COLOCATION',
  'IXP_FACILITY',
  'OTHER',
] as const

export const NETWORK_STATUSES = [
  'ACTIVE',
  'PLANNED',
  'DECOMMISSIONED',
  'UNKNOWN',
] as const

export const NETWORK_TRAFFIC_CLASSES = Object.keys(
  TRAFFIC_CLASS_LABELS,
) as readonly string[]

export const NETWORK_SEARCH_PARAM_KEYS = [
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
] as const

const COUNTRY_CODE_PATTERN = /^[A-Z]{2}$/
const MAX_TEXT_LENGTH = 120
const MAX_COMPARE = 3

function asParams(search: URLSearchParams | string): URLSearchParams {
  if (search instanceof URLSearchParams) {
    return search
  }

  const normalized = search.startsWith('?') ? search.slice(1) : search
  return new URLSearchParams(normalized)
}

function isAllowed(allowed: readonly string[], value: string): boolean {
  return allowed.includes(value)
}

function parseText(
  params: URLSearchParams,
  key: string,
  invalid: Set<string>,
): string | null {
  if (!params.has(key)) {
    return null
  }

  const value = (params.get(key) ?? '').trim()
  if (!value || value.length > MAX_TEXT_LENGTH) {
    invalid.add(key)
    return null
  }

  return value
}

function parsePositiveInt(raw: string): number | null {
  if (!/^\d+$/.test(raw)) {
    return null
  }

  const parsed = Number(raw)
  return Number.isSafeInteger(parsed) && parsed >= 1 ? parsed : null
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
  const parsed = parsePositiveInt(raw)
  if (parsed === null) {
    invalid.add(key)
    return null
  }

  return parsed
}

function parseCompare(
  params: URLSearchParams,
  invalid: Set<string>,
): number[] {
  if (!params.has('compare')) {
    return []
  }

  const rawValues = params.getAll('compare')
  const tokens = rawValues
    .flatMap((value) => value.split(','))
    .map((value) => value.trim())

  if (tokens.length === 0 || tokens.some((token) => token === '')) {
    invalid.add('compare')
    return []
  }

  const parsed: number[] = []
  for (const token of tokens) {
    const value = parsePositiveInt(token)
    if (value === null) {
      invalid.add('compare')
      return []
    }
    if (!parsed.includes(value)) {
      parsed.push(value)
    }
  }

  if (parsed.length > MAX_COMPARE) {
    invalid.add('compare')
    return []
  }

  return parsed
}

function parseAllowedParam(
  params: URLSearchParams,
  key: string,
  allowed: readonly string[],
  invalid: Set<string>,
): string | null {
  if (!params.has(key)) {
    return null
  }

  const raw = (params.get(key) ?? '').trim()
  if (!isAllowed(allowed, raw)) {
    invalid.add(key)
    return null
  }

  return raw
}

export function emptyNetworkSearch(): NetworkSearch {
  return {
    tab: 'cities',
    country: null,
    q: null,
    city: null,
    compare: [],
    operator: null,
    type: null,
    status: null,
    page: 1,
  }
}

export function parseNetworkSearch(
  search: URLSearchParams | string,
): NetworkSearchParseResult {
  const params = asParams(search)
  const invalid = new Set<string>()

  let tab: NetworkTab = 'cities'
  if (params.has('tab')) {
    const raw = (params.get('tab') ?? '').trim()
    if (isAllowed(NETWORK_TABS, raw)) {
      tab = raw as NetworkTab
    } else {
      invalid.add('tab')
    }
  }

  let country: string | null = null
  if (params.has('country')) {
    const raw = (params.get('country') ?? '').trim()
    if (COUNTRY_CODE_PATTERN.test(raw)) {
      country = raw
    } else {
      invalid.add('country')
    }
  }

  const q = parseText(params, 'q', invalid)
  const city = parsePositiveIntParam(params, 'city', invalid)
  const compare = parseCompare(params, invalid)
  const operator = parseText(params, 'operator', invalid)

  let type: string | null = null
  if (params.has('type')) {
    if (tab !== 'facilities') {
      invalid.add('type')
    } else {
      type = parseAllowedParam(params, 'type', NETWORK_TYPES, invalid)
    }
  }

  const status = parseAllowedParam(
    params,
    'status',
    NETWORK_STATUSES,
    invalid,
  )
  const trafficClass = parseAllowedParam(
    params,
    'traffic_class',
    NETWORK_TRAFFIC_CLASSES,
    invalid,
  )

  let page = 1
  if (params.has('page')) {
    const raw = (params.get('page') ?? '').trim()
    const parsed = parsePositiveInt(raw)
    if (parsed === null) {
      invalid.add('page')
    } else {
      page = parsed
    }
  }

  const value: NetworkSearch = {
    tab,
    country,
    q,
    city,
    compare,
    operator,
    type,
    status,
    page,
  }
  if (trafficClass !== null) {
    value.traffic_class = trafficClass
  }

  return {
    value,
    invalidKeys: NETWORK_SEARCH_PARAM_KEYS.filter((key) =>
      invalid.has(key),
    ),
  }
}

function isSupportedText(value: string | null): value is string {
  return (
    value !== null &&
    value.trim().length > 0 &&
    value.trim().length <= MAX_TEXT_LENGTH
  )
}

function buildCompare(compare: number[]): string | null {
  const unique: number[] = []
  for (const value of compare) {
    if (
      Number.isSafeInteger(value) &&
      value >= 1 &&
      !unique.includes(value)
    ) {
      unique.push(value)
    }
  }

  if (unique.length === 0 || unique.length > MAX_COMPARE) {
    return null
  }

  return unique.join(',')
}

export function buildNetworkSearch(value: NetworkSearch): string {
  const params = new URLSearchParams()

  if (value.tab !== 'cities' && isAllowed(NETWORK_TABS, value.tab)) {
    params.set('tab', value.tab)
  }

  const country = value.country?.trim().toUpperCase() ?? ''
  if (COUNTRY_CODE_PATTERN.test(country)) {
    params.set('country', country)
  }

  if (isSupportedText(value.q)) {
    params.set('q', value.q.trim())
  }

  if (
    value.city !== null &&
    Number.isSafeInteger(value.city) &&
    value.city >= 1
  ) {
    params.set('city', String(value.city))
  }

  if (value.compare.length > 0) {
    const compare = buildCompare(value.compare)
    if (compare !== null) {
      params.set('compare', compare)
    }
  }

  if (isSupportedText(value.operator)) {
    params.set('operator', value.operator.trim())
  }

  if (
    value.tab === 'facilities' &&
    value.type !== null &&
    isAllowed(NETWORK_TYPES, value.type)
  ) {
    params.set('type', value.type)
  }

  if (value.status !== null && isAllowed(NETWORK_STATUSES, value.status)) {
    params.set('status', value.status)
  }

  if (
    value.traffic_class != null &&
    isAllowed(NETWORK_TRAFFIC_CLASSES, value.traffic_class)
  ) {
    params.set('traffic_class', value.traffic_class)
  }

  if (
    Number.isSafeInteger(value.page) &&
    value.page >= 2
  ) {
    params.set('page', String(value.page))
  }

  return params.toString()
}

/**
 * Codec adapter for `useSectionSearch`, whose parser receives the raw router
 * query string.
 */
export const networkSearchCodec = {
  parse: (search: string) => parseNetworkSearch(new URLSearchParams(search)),
  build: (value: NetworkSearch) =>
    new URLSearchParams(buildNetworkSearch(value)),
}
