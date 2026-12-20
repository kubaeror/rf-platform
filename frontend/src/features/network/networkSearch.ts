import { TRAFFIC_CLASS_LABELS } from './network'

export type NetworkTab =
  | 'cities'
  | 'facilities'
  | 'ixps'
  | 'routes'
  | 'landings'
  | 'connectivity'
  | 'bandwidth'
  | 'analytics'
  | 'sources'

export type RouteTypeFilter = 'TERRESTRIAL_FIBER' | 'SUBMARINE_CABLE'
export type RouteStatusFilter =
  | 'ACTIVE'
  | 'PLANNED'
  | 'UNDER_CONSTRUCTION'
  | 'DECOMMISSIONED'
  | 'UNKNOWN'
export type CrossBorderFilter = 'true' | 'false'
export type BandwidthSourceFilter =
  | 'PEERINGDB'
  | 'WORLD_BANK_BANDWIDTH'
  | 'MLAB_NDT'
  | 'OOKLA_OPEN'
export type NetworkKindFilter = 'FIXED' | 'MOBILE' | 'ALL'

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
  routeType: RouteTypeFilter | null
  routeStatus: RouteStatusFilter | null
  owner: string | null
  year: number | null
  crossBorder: CrossBorderFilter | null
  route: number | null
  bwSource: BandwidthSourceFilter | null
  networkKind: NetworkKindFilter | null
  measuredCity: number | null
}

export interface NetworkSearchParseResult {
  value: NetworkSearch
  invalidKeys: string[]
}

export const NETWORK_TABS: readonly NetworkTab[] = [
  'cities',
  'facilities',
  'ixps',
  'routes',
  'landings',
  'connectivity',
  'bandwidth',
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

export const ROUTE_TYPES = [
  'TERRESTRIAL_FIBER',
  'SUBMARINE_CABLE',
] as const satisfies readonly RouteTypeFilter[]

export const ROUTE_STATUSES = [
  'ACTIVE',
  'PLANNED',
  'UNDER_CONSTRUCTION',
  'DECOMMISSIONED',
  'UNKNOWN',
] as const satisfies readonly RouteStatusFilter[]

export const ALL_NETWORK_STATUSES = [
  'ACTIVE',
  'PLANNED',
  'UNDER_CONSTRUCTION',
  'DECOMMISSIONED',
  'UNKNOWN',
] as const

export const CROSS_BORDER_VALUES = ['true', 'false'] as const

export const BANDWIDTH_SOURCES = [
  'PEERINGDB',
  'WORLD_BANK_BANDWIDTH',
  'MLAB_NDT',
  'OOKLA_OPEN',
] as const satisfies readonly BandwidthSourceFilter[]

export const NETWORK_KINDS = [
  'FIXED',
  'MOBILE',
  'ALL',
] as const satisfies readonly NetworkKindFilter[]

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
  'route_type',
  'route_status',
  'owner',
  'year',
  'cross_border',
  'route',
  'source',
  'network_kind',
  'city_id',
] as const

const COUNTRY_CODE_PATTERN = /^[A-Z]{2}$/
const MAX_TEXT_LENGTH = 120
const MAX_COMPARE = 3
const MIN_YEAR = 1950
const MAX_YEAR = 2100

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

function parseYearParam(
  params: URLSearchParams,
  key: string,
  invalid: Set<string>,
): number | null {
  if (!params.has(key)) {
    return null
  }

  const raw = (params.get(key) ?? '').trim()
  if (!/^\d{4}$/.test(raw)) {
    invalid.add(key)
    return null
  }

  const parsed = Number(raw)
  if (parsed < MIN_YEAR || parsed > MAX_YEAR) {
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

function parseAllowedParam<T extends string>(
  params: URLSearchParams,
  key: string,
  allowed: readonly T[],
  invalid: Set<string>,
): T | null {
  if (!params.has(key)) {
    return null
  }

  const raw = (params.get(key) ?? '').trim()
  if (!isAllowed(allowed, raw)) {
    invalid.add(key)
    return null
  }

  return raw as T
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
    routeType: null,
    routeStatus: null,
    owner: null,
    year: null,
    crossBorder: null,
    route: null,
    bwSource: null,
    networkKind: null,
    measuredCity: null,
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
    ALL_NETWORK_STATUSES,
    invalid,
  )
  const trafficClass = parseAllowedParam(
    params,
    'traffic_class',
    NETWORK_TRAFFIC_CLASSES,
    invalid,
  )

  const routeType = parseAllowedParam(
    params,
    'route_type',
    ROUTE_TYPES,
    invalid,
  )
  const routeStatus = parseAllowedParam(
    params,
    'route_status',
    ROUTE_STATUSES,
    invalid,
  )
  const owner = parseText(params, 'owner', invalid)
  const year = parseYearParam(params, 'year', invalid)
  const crossBorder = parseAllowedParam(
    params,
    'cross_border',
    CROSS_BORDER_VALUES,
    invalid,
  )
  const route = parsePositiveIntParam(params, 'route', invalid)
  const bwSource = parseAllowedParam(
    params,
    'source',
    BANDWIDTH_SOURCES,
    invalid,
  )
  const networkKind = parseAllowedParam(
    params,
    'network_kind',
    NETWORK_KINDS,
    invalid,
  )
  const measuredCity = parsePositiveIntParam(params, 'city_id', invalid)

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
    routeType,
    routeStatus,
    owner,
    year,
    crossBorder,
    route,
    bwSource,
    networkKind,
    measuredCity,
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

  if (value.status !== null && isAllowed(ALL_NETWORK_STATUSES, value.status)) {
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

  if (value.routeType !== null && isAllowed(ROUTE_TYPES, value.routeType)) {
    params.set('route_type', value.routeType)
  }

  if (
    value.routeStatus !== null &&
    isAllowed(ROUTE_STATUSES, value.routeStatus)
  ) {
    params.set('route_status', value.routeStatus)
  }

  if (isSupportedText(value.owner)) {
    params.set('owner', value.owner.trim())
  }

  if (
    value.year !== null &&
    Number.isSafeInteger(value.year) &&
    value.year >= MIN_YEAR &&
    value.year <= MAX_YEAR
  ) {
    params.set('year', String(value.year))
  }

  if (
    value.crossBorder !== null &&
    isAllowed(CROSS_BORDER_VALUES, value.crossBorder)
  ) {
    params.set('cross_border', value.crossBorder)
  }

  if (
    value.route !== null &&
    Number.isSafeInteger(value.route) &&
    value.route >= 1
  ) {
    params.set('route', String(value.route))
  }

  if (value.bwSource !== null && isAllowed(BANDWIDTH_SOURCES, value.bwSource)) {
    params.set('source', value.bwSource)
  }

  if (
    value.networkKind !== null &&
    isAllowed(NETWORK_KINDS, value.networkKind)
  ) {
    params.set('network_kind', value.networkKind)
  }

  if (
    value.measuredCity !== null &&
    Number.isSafeInteger(value.measuredCity) &&
    value.measuredCity >= 1
  ) {
    params.set('city_id', String(value.measuredCity))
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
