import { hasControlCharacters, TRAFFIC_CLASS_LABELS } from './network'

export type NetworkTab =
  | 'cities'
  | 'facilities'
  | 'ixps'
  | 'routes'
  | 'landings'
  | 'connectivity'
  | 'bandwidth'
  | 'analytics'
  | 'routing'
  | 'outages'
  | 'coverage'
  | 'sources'
  | 'history'
  | 'graph'

export type HistoryRange = '7d' | '30d' | '90d' | '1y' | '2y'
export type HistoryMetric =
  | 'declared_ixp_speed_mbps'
  | 'operational_ixp_speed_mbps'
  | 'declared_ixp_port_count'
  | 'routes_active'
  | 'landings_active'
  | 'landings_external'
  | 'coverage_gigabit_pct'
  | 'coverage_5g_pct'
  | 'coverage_ftth_pct'
  | 'country_bandwidth_mbps'
  | 'country_bandwidth_bps_per_user'
  | 'measured_median_download_mbps'
  | 'measured_median_latency_ms'
export type HistoryEntityType =
  | 'COUNTRY'
  | 'CITY'
  | 'IXP'
  | 'ROUTE'
  | 'SOURCE'
  | 'COVERAGE'

export type LandingScopeFilter = 'EUROPE' | 'EXTERNAL' | 'ALL'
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
  | 'ITU_DATAHUB_BANDWIDTH'
  | 'MLAB_NDT'
  | 'OOKLA_OPEN'
export type NetworkKindFilter = 'FIXED' | 'MOBILE' | 'ALL'
export type RoutingRelationshipFilter =
  | 'UPSTREAM'
  | 'DOWNSTREAM'
  | 'PEER'
  | 'UNKNOWN'
export type CoverageTechFilter =
  | 'FIXED'
  | 'FTTH'
  | 'FTTC'
  | 'DSL'
  | 'HFC'
  | 'FWA'
  | '4G'
  | '5G'
  | '5G_SA'
  | 'VHCN'
  | 'GIGABIT'
export type CoverageMetricFilter =
  | 'COVERAGE_PCT'
  | 'PREMISES_COVERED'
  | 'PREMISES_TOTAL'
  | 'TAKEUP_PCT'
  | 'MAX_DOWNLOAD_MBPS'
  | 'MEDIAN_DOWNLOAD_MBPS'
export type CoverageLevelFilter =
  | 'COUNTRY'
  | 'NUTS'
  | 'LAU'
  | 'MUNICIPALITY'

export interface NetworkSearch {
  tab: NetworkTab
  country: string | null
  q: string | null
  city: number | null
  compare: number[]
  operator: string | null
  type: string | null
  status: string | null
  /** Canonical URL `scope` for landing points; defaults to `EUROPE`. */
  scope: LandingScopeFilter
  traffic_class?: string | null
  page: number
  routeType: RouteTypeFilter | null
  routeStatus: RouteStatusFilter | null
  owner: string | null
  year: number | null
  crossBorder: CrossBorderFilter | null
  route: number | null
  /**
   * Canonical URL `facility` (`?tab=facilities&facility=<id>`): opens the
   * URL-owned FacilityDetailPanel sheet when non-null.
   */
  facility: number | null
  bwSource: BandwidthSourceFilter | null
  networkKind: NetworkKindFilter | null
  measuredCity: number | null
  /**
   * Canonical URL `asn` (`?tab=routing&asn=<n>`): filters peering/origin
   * prefixes and opens the URL-owned AsnDetailPanel sheet when non-null.
   */
  routingAsn: number | null
  routingCountry: string | null
  routingRelationship: RoutingRelationshipFilter | null
  routingPrefix: string | null
  outagesFrom: string | null
  outagesTo: string | null
  outagesCountry: string | null
  outagesAsn: number | null
  /**
   * Canonical URL `coverage_tech`/`coverage_metric`/`coverage_level`/
   * `coverage_period`: filters the country coverage pack units view.
   */
  coverageTech: CoverageTechFilter | null
  coverageMetric: CoverageMetricFilter | null
  coverageLevel: CoverageLevelFilter | null
  coveragePeriod: string | null
  /**
   * Canonical URL `history_range`/`history_metric`/`history_entity_type`/
   * `history_entity_key`/`history_from`/`history_to` for the history tab.
   * `history_range` defaults to `90d` (omitted when default); custom dates
   * override the range selection.
   */
  historyRange: HistoryRange
  historyMetric: HistoryMetric | null
  historyEntityType: HistoryEntityType | null
  historyEntityKey: string | null
  historyFrom: string | null
  historyTo: string | null
  /**
   * Canonical URL `graph_from`/`graph_to`/`graph_max_hops`/`avoid_countries`/
   * `avoid_routes`/`avoid_landings` for the multi-hop path search tab.
   * `graph_max_hops` defaults to `4` (omitted when default); avoid lists are
   * canonical CSV strings (uppercase ISO2 / positive ids, unique, max 20).
   */
  graphFrom: number | null
  graphTo: number | null
  graphMaxHops: number
  avoidCountries: string[]
  avoidRoutes: number[]
  avoidLandings: number[]
}

export interface NetworkSearchParseResult {
  value: NetworkSearch
  invalidKeys: string[]
}

export interface NetworkSearchOptions {
  /** Injectable clock used for single-bound history date validation. */
  now?: Date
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
  'routing',
  'outages',
  'coverage',
  'sources',
  'history',
  'graph',
]

export const HISTORY_RANGES = [
  '7d',
  '30d',
  '90d',
  '1y',
  '2y',
] as const satisfies readonly HistoryRange[]

export const DEFAULT_HISTORY_RANGE: HistoryRange = '90d'

export const HISTORY_RANGE_DAYS: Readonly<Record<HistoryRange, number>> = {
  '7d': 7,
  '30d': 30,
  '90d': 90,
  '1y': 365,
  '2y': 730,
}

export const HISTORY_METRICS = [
  'declared_ixp_speed_mbps',
  'operational_ixp_speed_mbps',
  'declared_ixp_port_count',
  'routes_active',
  'landings_active',
  'landings_external',
  'coverage_gigabit_pct',
  'coverage_5g_pct',
  'coverage_ftth_pct',
  'country_bandwidth_mbps',
  'country_bandwidth_bps_per_user',
  'measured_median_download_mbps',
  'measured_median_latency_ms',
] as const satisfies readonly HistoryMetric[]

export const HISTORY_ENTITY_TYPES = [
  'COUNTRY',
  'CITY',
  'IXP',
  'ROUTE',
  'SOURCE',
  'COVERAGE',
] as const satisfies readonly HistoryEntityType[]

export const MAX_HISTORY_RANGE_DAYS = 730
export const HISTORY_ENTITY_KEY_MAX_LENGTH = 128
export const DEFAULT_GRAPH_MAX_HOPS = 4
export const GRAPH_MAX_HOPS_VALUES = [1, 2, 3, 4, 5, 6] as const
export const MAX_AVOID_COUNTRIES = 20
export const MAX_AVOID_ROUTES = 20
export const MAX_AVOID_LANDINGS = 20

export const NETWORK_TYPES = [
  'DATACENTER',
  'COLOCATION',
  'IXP_FACILITY',
  'OTHER',
] as const

/** Facility/IXP status allowlist (route-only statuses excluded). */
export const NETWORK_STATUSES = [
  'ACTIVE',
  'PLANNED',
  'DECOMMISSIONED',
  'UNKNOWN',
] as const

/** Statuses accepted only by routes and landing points. */
export const ROUTE_ONLY_STATUSES = ['UNDER_CONSTRUCTION'] as const

export const LANDING_SCOPES = [
  'EUROPE',
  'EXTERNAL',
  'ALL',
] as const satisfies readonly LandingScopeFilter[]

export const DEFAULT_LANDING_SCOPE: LandingScopeFilter = 'EUROPE'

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

/** Landing points share the full route status allowlist. */
export const LANDING_STATUSES = ROUTE_STATUSES

export const CROSS_BORDER_VALUES = ['true', 'false'] as const

export const BANDWIDTH_SOURCES = [
  'PEERINGDB',
  'WORLD_BANK_BANDWIDTH',
  'ITU_DATAHUB_BANDWIDTH',
  'MLAB_NDT',
  'OOKLA_OPEN',
] as const satisfies readonly BandwidthSourceFilter[]

export const NETWORK_KINDS = [
  'FIXED',
  'MOBILE',
  'ALL',
] as const satisfies readonly NetworkKindFilter[]

export const ROUTING_RELATIONSHIPS = [
  'UPSTREAM',
  'DOWNSTREAM',
  'PEER',
  'UNKNOWN',
] as const satisfies readonly RoutingRelationshipFilter[]

export const COVERAGE_TECHS = [
  'FIXED',
  'FTTH',
  'FTTC',
  'DSL',
  'HFC',
  'FWA',
  '4G',
  '5G',
  '5G_SA',
  'VHCN',
  'GIGABIT',
] as const satisfies readonly CoverageTechFilter[]

export const COVERAGE_METRICS = [
  'COVERAGE_PCT',
  'PREMISES_COVERED',
  'PREMISES_TOTAL',
  'TAKEUP_PCT',
  'MAX_DOWNLOAD_MBPS',
  'MEDIAN_DOWNLOAD_MBPS',
] as const satisfies readonly CoverageMetricFilter[]

export const COVERAGE_LEVELS = [
  'COUNTRY',
  'NUTS',
  'LAU',
  'MUNICIPALITY',
] as const satisfies readonly CoverageLevelFilter[]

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
  'scope',
  'traffic_class',
  'page',
  'route_type',
  'route_status',
  'owner',
  'year',
  'cross_border',
  'route',
  'facility',
  'source',
  'network_kind',
  'city_id',
  'asn',
  'routing_country',
  'relationship',
  'prefix',
  'outages_from',
  'outages_to',
  'outages_country',
  'outages_asn',
  'coverage_tech',
  'coverage_metric',
  'coverage_level',
  'coverage_period',
  'history_range',
  'history_metric',
  'history_entity_type',
  'history_entity_key',
  'history_from',
  'history_to',
  'graph_from',
  'graph_to',
  'graph_max_hops',
  'avoid_countries',
  'avoid_routes',
  'avoid_landings',
] as const

const COUNTRY_CODE_PATTERN = /^[A-Z]{2}$/
const ISO_DATE_PATTERN = /^(\d{4})-(\d{2})-(\d{2})$/
const MAX_TEXT_LENGTH = 120
const MAX_COMPARE = 3
export const MIN_YEAR = 2000
export const MAX_YEAR = 2100
const MAX_ASN = 4_294_967_295
export const MAX_OUTAGE_RANGE_DAYS = 366
const DAY_MS = 86_400_000

function parseIpv4Octets(address: string): number[] | null {
  const parts = address.split('.')
  if (parts.length !== 4) {
    return null
  }
  const octets: number[] = []
  for (const part of parts) {
    if (!/^\d{1,3}$/.test(part)) {
      return null
    }
    if (part.length > 1 && part.startsWith('0')) {
      return null
    }
    const value = Number(part)
    if (!Number.isInteger(value) || value < 0 || value > 255) {
      return null
    }
    octets.push(value)
  }
  return octets
}

function parseIpv6Groups(address: string): number[] | null {
  let normalized = address
  if (normalized.includes('.')) {
    const lastColon = normalized.lastIndexOf(':')
    if (lastColon < 0) {
      return null
    }
    const ipv4 = parseIpv4Octets(normalized.slice(lastColon + 1))
    if (!ipv4) {
      return null
    }
    const high = ((ipv4[0]! << 8) | ipv4[1]!).toString(16)
    const low = ((ipv4[2]! << 8) | ipv4[3]!).toString(16)
    normalized = `${normalized.slice(0, lastColon + 1)}${high}:${low}`
  }
  if (!/^[0-9a-fA-F:]+$/.test(normalized)) {
    return null
  }
  const doubleColonParts = normalized.split('::')
  if (doubleColonParts.length > 2) {
    return null
  }
  const parseGroups = (part: string): number[] | null => {
    if (part === '') {
      return []
    }
    const groups: number[] = []
    for (const raw of part.split(':')) {
      if (!/^[0-9a-fA-F]{1,4}$/.test(raw)) {
        return null
      }
      groups.push(Number.parseInt(raw, 16))
    }
    return groups
  }
  if (doubleColonParts.length === 1) {
    const groups = parseGroups(normalized)
    return groups && groups.length === 8 ? groups : null
  }
  const head = parseGroups(doubleColonParts[0]!)
  const tail = parseGroups(doubleColonParts[1]!)
  if (!head || !tail) {
    return null
  }
  const missing = 8 - head.length - tail.length
  if (missing < 1) {
    return null
  }
  return [...head, ...Array<number>(missing).fill(0), ...tail]
}

function formatIpv6(groups: number[]): string {
  let bestStart = -1
  let bestLength = 0
  let runStart = -1
  let runLength = 0
  for (let index = 0; index < groups.length; index += 1) {
    if (groups[index] === 0) {
      if (runStart < 0) {
        runStart = index
        runLength = 1
      } else {
        runLength += 1
      }
      if (runLength > bestLength) {
        bestStart = runStart
        bestLength = runLength
      }
    } else {
      runStart = -1
      runLength = 1
    }
  }
  const hex = groups.map((group) => group.toString(16))
  if (bestStart < 0 || bestLength < 2) {
    return hex.join(':')
  }
  const left = hex.slice(0, bestStart).join(':')
  const right = hex.slice(bestStart + bestLength).join(':')
  return `${left}::${right}`
}

function maskBytes(bytes: number[], prefixLength: number): number[] {
  return bytes.map((byte, index) => {
    const startBit = index * 8
    if (prefixLength >= startBit + 8) {
      return byte
    }
    if (prefixLength <= startBit) {
      return 0
    }
    const keep = prefixLength - startBit
    return byte & ((0xff << (8 - keep)) & 0xff)
  })
}

/**
 * Validate and canonicalize a safe IPv4/IPv6 CIDR prefix (or bare address as
 * `/32` or `/128`). Mirrors the API parser: masks host bits and rejects
 * whitespace, injection characters, invalid octets and out-of-range lengths.
 */
export function canonicalizeRoutingPrefix(raw: string): string | null {
  const trimmed = raw.trim()
  if (!trimmed || trimmed.length > MAX_TEXT_LENGTH) {
    return null
  }
  const segments = trimmed.split('/')
  if (segments.length > 2) {
    return null
  }
  const addressPart = segments[0]!
  if (!addressPart || addressPart.trim() !== addressPart) {
    return null
  }
  const lengthPart = segments.length === 2 ? segments[1]! : null
  const isIpv4 = !addressPart.includes(':')
  if (isIpv4) {
    const octets = parseIpv4Octets(addressPart)
    if (!octets) {
      return null
    }
    const maxLength = 32
    let prefixLength = maxLength
    if (lengthPart !== null) {
      // Parity with the API/worker u16 parser: leading zeros are accepted and
      // canonicalized (`/0024` -> `/24`).
      if (!/^\d+$/.test(lengthPart)) {
        return null
      }
      prefixLength = Number(lengthPart)
      if (
        !Number.isSafeInteger(prefixLength) ||
        prefixLength < 0 ||
        prefixLength > maxLength
      ) {
        return null
      }
    }
    const masked = maskBytes(octets, prefixLength)
    return `${masked.join('.')}/${prefixLength}`
  }
  const groups = parseIpv6Groups(addressPart)
  if (!groups) {
    return null
  }
  const maxLength = 128
  let prefixLength = maxLength
  if (lengthPart !== null) {
    if (!/^\d+$/.test(lengthPart)) {
      return null
    }
    prefixLength = Number(lengthPart)
    if (
      !Number.isSafeInteger(prefixLength) ||
      prefixLength < 0 ||
      prefixLength > maxLength
    ) {
      return null
    }
  }
  const bytes: number[] = []
  for (const group of groups) {
    bytes.push((group >> 8) & 0xff, group & 0xff)
  }
  const masked = maskBytes(bytes, prefixLength)
  const maskedGroups: number[] = []
  for (let index = 0; index < masked.length; index += 2) {
    maskedGroups.push(((masked[index] ?? 0) << 8) | (masked[index + 1] ?? 0))
  }
  return `${formatIpv6(maskedGroups)}/${prefixLength}`
}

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

function isoDateStartMs(value: string): number | null {
  const match = ISO_DATE_PATTERN.exec(value)
  if (!match) {
    return null
  }
  const year = Number(match[1])
  const month = Number(match[2])
  const day = Number(match[3])
  const timestamp = Date.UTC(year, month - 1, day)
  const date = new Date(timestamp)
  if (
    date.getUTCFullYear() !== year ||
    date.getUTCMonth() !== month - 1 ||
    date.getUTCDate() !== day
  ) {
    return null
  }
  return timestamp
}

/** Strict `YYYY-MM-DD` calendar date validation for outage filters. */
export function isValidIsoDate(value: string): boolean {
  return isoDateStartMs(value) !== null
}

/**
 * Date-only range validation mirroring the API: `from` starts at 00:00 UTC,
 * `to` includes the whole day and the inclusive span must not exceed 366 days.
 */
export function isValidOutageDateRange(
  from: string | null,
  to: string | null,
): boolean {
  const fromMs = from === null ? null : isoDateStartMs(from)
  const toMs = to === null ? null : isoDateStartMs(to)
  if (from !== null && fromMs === null) {
    return false
  }
  if (to !== null && toMs === null) {
    return false
  }
  if (fromMs !== null && toMs !== null) {
    const endOfDay = toMs + DAY_MS - 1
    if (fromMs > endOfDay) {
      return false
    }
    if (endOfDay - fromMs > MAX_OUTAGE_RANGE_DAYS * DAY_MS) {
      return false
    }
  }
  return true
}

function isValidHistoryEntityKey(value: string): boolean {
  return (
    value.length >= 1 &&
    value.length <= HISTORY_ENTITY_KEY_MAX_LENGTH &&
    !value.includes('@') &&
    !hasControlCharacters(value)
  )
}

/**
 * Date-only range validation for history parameters mirroring the API:
 * `from`/`to` are ISO calendar dates, `from <= to` and the span is at most
 * 730 days (exact 730-day span accepted).
 */
export function isValidHistoryDateRange(
  from: string | null,
  to: string | null,
): boolean {
  const fromMs = from === null ? null : isoDateStartMs(from)
  const toMs = to === null ? null : isoDateStartMs(to)
  if (from !== null && fromMs === null) {
    return false
  }
  if (to !== null && toMs === null) {
    return false
  }
  if (fromMs !== null && toMs !== null) {
    if (fromMs > toMs) {
      return false
    }
    if (toMs - fromMs > MAX_HISTORY_RANGE_DAYS * DAY_MS) {
      return false
    }
  }
  return true
}

export interface HistoryDateRange {
  from: string
  to: string
  custom: boolean
}

function formatUtcDate(date: Date): string {
  return date.toISOString().slice(0, 10)
}

function shiftUtcDate(date: string, days: number): string {
  const ms = isoDateStartMs(date)
  if (ms === null) {
    return date
  }
  return formatUtcDate(new Date(ms - days * DAY_MS))
}

/**
 * Resolve the effective `from`/`to` dates for history requests. Range values
 * are relative to the current UTC date (7/30/90/365/730 days back, inclusive
 * of today). Explicit custom `from`/`to` values override the range; a missing
 * custom bound falls back to today (for `to`) or to the range offset from the
 * effective `to` (for `from`).
 */
export function resolveHistoryDateRange(options: {
  range: HistoryRange
  from: string | null
  to: string | null
  now?: Date
}): HistoryDateRange {
  const today = formatUtcDate(options.now ?? new Date())
  const custom = options.from !== null || options.to !== null
  if (!custom) {
    return {
      from: shiftUtcDate(today, HISTORY_RANGE_DAYS[options.range]),
      to: today,
      custom: false,
    }
  }
  const to =
    options.to !== null && isValidIsoDate(options.to) ? options.to : today
  const from =
    options.from !== null && isValidIsoDate(options.from)
      ? options.from
      : shiftUtcDate(to, HISTORY_RANGE_DAYS[options.range])
  return { from, to, custom: true }
}

function parseIsoDateParam(
  params: URLSearchParams,
  key: string,
  invalid: Set<string>,
): string | null {
  if (!params.has(key)) {
    return null
  }
  const raw = (params.get(key) ?? '').trim()
  if (!isValidIsoDate(raw)) {
    invalid.add(key)
    return null
  }
  return raw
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

/** Status allowlist depends on the tab: landings accept route-only statuses. */
export function networkStatusesForTab(
  tab: NetworkTab,
): readonly string[] {
  return tab === 'landings' ? LANDING_STATUSES : NETWORK_STATUSES
}


function parseCountryListParam(
  params: URLSearchParams,
  key: string,
  invalid: Set<string>,
): string[] {
  if (!params.has(key)) {
    return []
  }
  const tokens = params
    .getAll(key)
    .flatMap((value) => value.split(','))
    .map((value) => value.trim())
  if (tokens.length === 0 || tokens.some((token) => token === '')) {
    invalid.add(key)
    return []
  }
  const parsed: string[] = []
  for (const token of tokens) {
    const canonical = token.toUpperCase()
    if (!COUNTRY_CODE_PATTERN.test(canonical)) {
      invalid.add(key)
      return []
    }
    if (!parsed.includes(canonical)) {
      parsed.push(canonical)
    }
  }
  if (parsed.length > MAX_AVOID_COUNTRIES) {
    invalid.add(key)
    return []
  }
  return parsed
}

function parseIdListParam(
  params: URLSearchParams,
  key: string,
  invalid: Set<string>,
  max: number,
): number[] {
  if (!params.has(key)) {
    return []
  }
  const tokens = params
    .getAll(key)
    .flatMap((value) => value.split(','))
    .map((value) => value.trim())
  if (tokens.length === 0 || tokens.some((token) => token === '')) {
    invalid.add(key)
    return []
  }
  const parsed: number[] = []
  for (const token of tokens) {
    const value = parsePositiveInt(token)
    if (value === null) {
      invalid.add(key)
      return []
    }
    if (!parsed.includes(value)) {
      parsed.push(value)
    }
  }
  if (parsed.length > max) {
    invalid.add(key)
    return []
  }
  return parsed
}

/**
 * Parse a free-text avoid-countries draft (comma-separated ISO2 codes, unique,
 * max 20). Empty input yields `[]`; invalid input yields `null`.
 */
export function parseAvoidCountriesDraft(raw: string): string[] | null {
  const trimmed = raw.trim()
  if (trimmed === '') {
    return []
  }
  const tokens = trimmed.split(',').map((token) => token.trim())
  if (tokens.length === 0 || tokens.some((token) => token === '')) {
    return null
  }
  const values: string[] = []
  for (const token of tokens) {
    const canonical = token.toUpperCase()
    if (!COUNTRY_CODE_PATTERN.test(canonical)) {
      return null
    }
    if (!values.includes(canonical)) {
      values.push(canonical)
    }
  }
  if (values.length > MAX_AVOID_COUNTRIES) {
    return null
  }
  return values
}

/**
 * Parse a free-text avoid-id draft (comma-separated positive safe integers,
 * unique, max `max`). Empty input yields `[]`; invalid input yields `null`.
 */
export function parseAvoidIdsDraft(raw: string, max: number): number[] | null {
  const trimmed = raw.trim()
  if (trimmed === '') {
    return []
  }
  const tokens = trimmed.split(',').map((token) => token.trim())
  if (tokens.length === 0 || tokens.some((token) => token === '')) {
    return null
  }
  const values: number[] = []
  for (const token of tokens) {
    if (!/^\d+$/.test(token)) {
      return null
    }
    const parsed = Number(token)
    if (!Number.isSafeInteger(parsed) || parsed < 1) {
      return null
    }
    if (!values.includes(parsed)) {
      values.push(parsed)
    }
  }
  if (values.length > max) {
    return null
  }
  return values
}

function buildCountryList(values: string[]): string | null {
  const unique: string[] = []
  for (const value of values) {
    const canonical = typeof value === 'string' ? value.trim().toUpperCase() : ''
    if (!COUNTRY_CODE_PATTERN.test(canonical)) {
      continue
    }
    if (!unique.includes(canonical)) {
      unique.push(canonical)
    }
  }
  if (unique.length === 0 || unique.length > MAX_AVOID_COUNTRIES) {
    return null
  }
  return unique.join(',')
}

function buildIdList(values: number[], max: number): string | null {
  const unique: number[] = []
  for (const value of values) {
    if (
      Number.isSafeInteger(value) &&
      value >= 1 &&
      !unique.includes(value)
    ) {
      unique.push(value)
    }
  }
  if (unique.length === 0 || unique.length > max) {
    return null
  }
  return unique.join(',')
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
    scope: DEFAULT_LANDING_SCOPE,
    page: 1,
    routeType: null,
    routeStatus: null,
    owner: null,
    year: null,
    crossBorder: null,
    route: null,
    facility: null,
    bwSource: null,
    networkKind: null,
    measuredCity: null,
    routingAsn: null,
    routingCountry: null,
    routingRelationship: null,
    routingPrefix: null,
    outagesFrom: null,
    outagesTo: null,
    outagesCountry: null,
    outagesAsn: null,
    coverageTech: null,
    coverageMetric: null,
    coverageLevel: null,
    coveragePeriod: null,
    historyRange: DEFAULT_HISTORY_RANGE,
    historyMetric: null,
    historyEntityType: null,
    historyEntityKey: null,
    historyFrom: null,
    historyTo: null,
    graphFrom: null,
    graphTo: null,
    graphMaxHops: DEFAULT_GRAPH_MAX_HOPS,
    avoidCountries: [],
    avoidRoutes: [],
    avoidLandings: [],
  }
}

export function parseNetworkSearch(
  search: URLSearchParams | string,
  options: NetworkSearchOptions = {},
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
    networkStatusesForTab(tab),
    invalid,
  )
  const scope = parseAllowedParam(
    params,
    'scope',
    LANDING_SCOPES,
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
  const facility = parsePositiveIntParam(params, 'facility', invalid)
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

  let routingAsn: number | null = null
  if (params.has('asn')) {
    const raw = (params.get('asn') ?? '').trim()
    const parsed = parsePositiveInt(raw)
    if (parsed === null || parsed > MAX_ASN) {
      invalid.add('asn')
    } else {
      routingAsn = parsed
    }
  }

  let routingCountry: string | null = null
  if (params.has('routing_country')) {
    const raw = (params.get('routing_country') ?? '').trim()
    if (COUNTRY_CODE_PATTERN.test(raw)) {
      routingCountry = raw
    } else {
      invalid.add('routing_country')
    }
  }

  const routingRelationship = parseAllowedParam(
    params,
    'relationship',
    ROUTING_RELATIONSHIPS,
    invalid,
  )

  let routingPrefix: string | null = null
  if (params.has('prefix')) {
    const raw = (params.get('prefix') ?? '').trim()
    const canonical = canonicalizeRoutingPrefix(raw)
    if (canonical === null) {
      invalid.add('prefix')
    } else {
      routingPrefix = canonical
    }
  }

  let outagesFrom = parseIsoDateParam(params, 'outages_from', invalid)
  let outagesTo = parseIsoDateParam(params, 'outages_to', invalid)
  if (
    outagesFrom !== null &&
    outagesTo !== null &&
    !isValidOutageDateRange(outagesFrom, outagesTo)
  ) {
    invalid.add('outages_from')
    invalid.add('outages_to')
    outagesFrom = null
    outagesTo = null
  }

  let outagesCountry: string | null = null
  if (params.has('outages_country')) {
    const raw = (params.get('outages_country') ?? '').trim()
    if (COUNTRY_CODE_PATTERN.test(raw)) {
      outagesCountry = raw
    } else {
      invalid.add('outages_country')
    }
  }

  let outagesAsn: number | null = null
  if (params.has('outages_asn')) {
    const raw = (params.get('outages_asn') ?? '').trim()
    const parsed = parsePositiveInt(raw)
    if (parsed === null || parsed > MAX_ASN) {
      invalid.add('outages_asn')
    } else {
      outagesAsn = parsed
    }
  }

  const coverageTech = parseAllowedParam(
    params,
    'coverage_tech',
    COVERAGE_TECHS,
    invalid,
  )
  const coverageMetric = parseAllowedParam(
    params,
    'coverage_metric',
    COVERAGE_METRICS,
    invalid,
  )
  const coverageLevel = parseAllowedParam(
    params,
    'coverage_level',
    COVERAGE_LEVELS,
    invalid,
  )
  const coveragePeriod = parseIsoDateParam(
    params,
    'coverage_period',
    invalid,
  )

  let historyRange: HistoryRange = DEFAULT_HISTORY_RANGE
  if (params.has('history_range')) {
    const raw = (params.get('history_range') ?? '').trim()
    if (isAllowed(HISTORY_RANGES, raw)) {
      historyRange = raw as HistoryRange
    } else {
      invalid.add('history_range')
    }
  }

  const historyMetric = parseAllowedParam(
    params,
    'history_metric',
    HISTORY_METRICS,
    invalid,
  )
  const historyEntityType = parseAllowedParam(
    params,
    'history_entity_type',
    HISTORY_ENTITY_TYPES,
    invalid,
  )

  let historyEntityKey: string | null = null
  if (params.has('history_entity_key')) {
    const raw = (params.get('history_entity_key') ?? '').trim()
    if (isValidHistoryEntityKey(raw)) {
      historyEntityKey = raw
    } else {
      invalid.add('history_entity_key')
    }
  }

  let historyFrom = parseIsoDateParam(params, 'history_from', invalid)
  let historyTo = parseIsoDateParam(params, 'history_to', invalid)
  if (historyFrom !== null || historyTo !== null) {
    // Validate the effective custom range, filling a missing bound with today
    // or the range offset so single-bound URLs cannot slip past 730 days/order.
    const effectiveHistory = resolveHistoryDateRange({
      range: historyRange,
      from: historyFrom,
      to: historyTo,
      now: options.now,
    })
    if (!isValidHistoryDateRange(effectiveHistory.from, effectiveHistory.to)) {
      if (historyFrom !== null) {
        invalid.add('history_from')
      }
      if (historyTo !== null) {
        invalid.add('history_to')
      }
      historyFrom = null
      historyTo = null
    }
  }


  const graphFrom = parsePositiveIntParam(params, 'graph_from', invalid)
  const graphTo = parsePositiveIntParam(params, 'graph_to', invalid)
  let graphMaxHops: number = DEFAULT_GRAPH_MAX_HOPS
  if (params.has('graph_max_hops')) {
    const raw = (params.get('graph_max_hops') ?? '').trim()
    const parsed = parsePositiveInt(raw)
    if (parsed === null || parsed < 1 || parsed > 6) {
      invalid.add('graph_max_hops')
    } else {
      graphMaxHops = parsed
    }
  }
  const avoidCountries = parseCountryListParam(
    params,
    'avoid_countries',
    invalid,
  )
  const avoidRoutes = parseIdListParam(
    params,
    'avoid_routes',
    invalid,
    MAX_AVOID_ROUTES,
  )
  const avoidLandings = parseIdListParam(
    params,
    'avoid_landings',
    invalid,
    MAX_AVOID_LANDINGS,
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
    scope: scope ?? DEFAULT_LANDING_SCOPE,
    page,
    routeType,
    routeStatus,
    owner,
    year,
    crossBorder,
    route,
    facility,
    bwSource,
    networkKind,
    measuredCity,
    routingAsn,
    routingCountry,
    routingRelationship,
    routingPrefix,
    outagesFrom,
    outagesTo,
    outagesCountry,
    outagesAsn,
    coverageTech,
    coverageMetric,
    coverageLevel,
    coveragePeriod,
    historyRange,
    historyMetric,
    historyEntityType,
    historyEntityKey,
    historyFrom,
    historyTo,
    graphFrom,
    graphTo,
    graphMaxHops,
    avoidCountries,
    avoidRoutes,
    avoidLandings,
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

export function buildNetworkSearch(
  value: NetworkSearch,
  options: NetworkSearchOptions = {},
): string {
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

  if (
    value.status !== null &&
    isAllowed(networkStatusesForTab(value.tab), value.status)
  ) {
    params.set('status', value.status)
  }

  if (
    value.scope !== DEFAULT_LANDING_SCOPE &&
    isAllowed(LANDING_SCOPES, value.scope)
  ) {
    params.set('scope', value.scope)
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

  if (
    value.facility !== null &&
    Number.isSafeInteger(value.facility) &&
    value.facility >= 1
  ) {
    params.set('facility', String(value.facility))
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

  if (
    value.routingAsn !== null &&
    Number.isSafeInteger(value.routingAsn) &&
    value.routingAsn >= 1 &&
    value.routingAsn <= MAX_ASN
  ) {
    params.set('asn', String(value.routingAsn))
  }

  const routingCountry = value.routingCountry?.trim().toUpperCase() ?? ''
  if (COUNTRY_CODE_PATTERN.test(routingCountry)) {
    params.set('routing_country', routingCountry)
  }

  if (
    value.routingRelationship !== null &&
    isAllowed(ROUTING_RELATIONSHIPS, value.routingRelationship)
  ) {
    params.set('relationship', value.routingRelationship)
  }

  if (value.routingPrefix !== null) {
    const canonical = canonicalizeRoutingPrefix(value.routingPrefix)
    if (canonical !== null) {
      params.set('prefix', canonical)
    }
  }

  let outagesFrom = value.outagesFrom?.trim() ?? ''
  let outagesTo = value.outagesTo?.trim() ?? ''
  if (!isValidIsoDate(outagesFrom)) {
    outagesFrom = ''
  }
  if (!isValidIsoDate(outagesTo)) {
    outagesTo = ''
  }
  if (
    outagesFrom !== '' &&
    outagesTo !== '' &&
    !isValidOutageDateRange(outagesFrom, outagesTo)
  ) {
    outagesFrom = ''
    outagesTo = ''
  }
  if (outagesFrom !== '') {
    params.set('outages_from', outagesFrom)
  }
  if (outagesTo !== '') {
    params.set('outages_to', outagesTo)
  }

  const outagesCountry = value.outagesCountry?.trim().toUpperCase() ?? ''
  if (COUNTRY_CODE_PATTERN.test(outagesCountry)) {
    params.set('outages_country', outagesCountry)
  }

  if (
    value.outagesAsn !== null &&
    Number.isSafeInteger(value.outagesAsn) &&
    value.outagesAsn >= 1 &&
    value.outagesAsn <= MAX_ASN
  ) {
    params.set('outages_asn', String(value.outagesAsn))
  }

  if (
    value.coverageTech !== null &&
    isAllowed(COVERAGE_TECHS, value.coverageTech)
  ) {
    params.set('coverage_tech', value.coverageTech)
  }

  if (
    value.coverageMetric !== null &&
    isAllowed(COVERAGE_METRICS, value.coverageMetric)
  ) {
    params.set('coverage_metric', value.coverageMetric)
  }

  if (
    value.coverageLevel !== null &&
    isAllowed(COVERAGE_LEVELS, value.coverageLevel)
  ) {
    params.set('coverage_level', value.coverageLevel)
  }

  if (value.coveragePeriod !== null) {
    const period = value.coveragePeriod.trim()
    if (isValidIsoDate(period)) {
      params.set('coverage_period', period)
    }
  }

  if (
    value.historyRange !== DEFAULT_HISTORY_RANGE &&
    isAllowed(HISTORY_RANGES, value.historyRange)
  ) {
    params.set('history_range', value.historyRange)
  }

  if (
    value.historyMetric !== null &&
    isAllowed(HISTORY_METRICS, value.historyMetric)
  ) {
    params.set('history_metric', value.historyMetric)
  }

  if (
    value.historyEntityType !== null &&
    isAllowed(HISTORY_ENTITY_TYPES, value.historyEntityType)
  ) {
    params.set('history_entity_type', value.historyEntityType)
  }

  if (value.historyEntityKey !== null) {
    const key = value.historyEntityKey.trim()
    if (isValidHistoryEntityKey(key)) {
      params.set('history_entity_key', key)
    }
  }

  const historyFrom = value.historyFrom?.trim() ?? ''
  const historyTo = value.historyTo?.trim() ?? ''
  const candidateHistoryFrom = historyFrom === '' ? null : historyFrom
  const candidateHistoryTo = historyTo === '' ? null : historyTo
  if (
    (candidateHistoryFrom !== null || candidateHistoryTo !== null) &&
    isValidHistoryDateRange(candidateHistoryFrom, candidateHistoryTo)
  ) {
    const safeRange = isAllowed(HISTORY_RANGES, value.historyRange)
      ? value.historyRange
      : DEFAULT_HISTORY_RANGE
    const effectiveHistory = resolveHistoryDateRange({
      range: safeRange,
      from: candidateHistoryFrom,
      to: candidateHistoryTo,
      now: options.now,
    })
    if (isValidHistoryDateRange(effectiveHistory.from, effectiveHistory.to)) {
      if (candidateHistoryFrom !== null) {
        params.set('history_from', candidateHistoryFrom)
      }
      if (candidateHistoryTo !== null) {
        params.set('history_to', candidateHistoryTo)
      }
    }
  }

  if (
    value.graphFrom !== null &&
    Number.isSafeInteger(value.graphFrom) &&
    value.graphFrom >= 1
  ) {
    params.set('graph_from', String(value.graphFrom))
  }
  if (
    value.graphTo !== null &&
    Number.isSafeInteger(value.graphTo) &&
    value.graphTo >= 1
  ) {
    params.set('graph_to', String(value.graphTo))
  }
  if (
    Number.isSafeInteger(value.graphMaxHops) &&
    value.graphMaxHops >= 1 &&
    value.graphMaxHops <= 6 &&
    value.graphMaxHops !== DEFAULT_GRAPH_MAX_HOPS
  ) {
    params.set('graph_max_hops', String(value.graphMaxHops))
  }
  if (value.avoidCountries.length > 0) {
    const countries = buildCountryList(value.avoidCountries)
    if (countries !== null) {
      params.set('avoid_countries', countries)
    }
  }
  if (value.avoidRoutes.length > 0) {
    const routes = buildIdList(value.avoidRoutes, MAX_AVOID_ROUTES)
    if (routes !== null) {
      params.set('avoid_routes', routes)
    }
  }
  if (value.avoidLandings.length > 0) {
    const landings = buildIdList(value.avoidLandings, MAX_AVOID_LANDINGS)
    if (landings !== null) {
      params.set('avoid_landings', landings)
    }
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
