import {
  AMATEUR_COUNTRY_ALL,
  AMATEUR_COUNTRY_DEFAULT,
  AMATEUR_MODES,
  AMATEUR_SEGMENTS,
  AMATEUR_STATUSES,
  type AmateurSegment,
} from '@/features/amateur/amateur'
import {
  DAB_SCOPE_FILTERS,
  DAB_VOIVODESHIPS,
} from '@/features/broadcast/dab'
import {
  DVB_SCOPE_FILTERS,
  DVB_VOIVODESHIPS,
} from '@/features/broadcast/dvb'
import { AIR_QUALITY_CATEGORIES } from '@/features/environment/airQuality'
import {
  MARITIME_HUMAN_ACTIVITY_FILTERS,
  MARITIME_HUMAN_ACTIVITY_STATUSES,
  MARITIME_INFRASTRUCTURE_TYPES,
  MARITIME_SAFETY_TYPES,
  MARITIME_SECTIONS,
  type MaritimeSection,
} from '@/features/maritime/maritime'
import {
  ATLAS_PROBE_STATUSES,
  type AtlasProbeStatus,
} from '@/features/atlas/useAtlas'
import {
  LORAWAN_ONLINE_FILTERS,
  LORAWAN_PLACEMENT_FILTERS,
} from '@/lib/lorawan'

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
  'sat',
] as const
export interface SatellitesSearch {
  q: string
  category: string
  status: string
  /** Search frequency in hertz, stored as `freq_hz` in the URL/API. */
  freqHz: number | null
  /** 1-based page number; API offset is `(page - 1) * limit`. */
  page: number
  /** Optional NORAD catalog id for the open satellite detail drawer. */
  sat: number | null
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

function parsePageKey(
  params: URLSearchParams,
  key: string,
  invalid: Set<string>,
): number {
  if (!params.has(key)) {
    return 1
  }

  const raw = (params.get(key) ?? '').trim()
  if (!/^\d+$/.test(raw)) {
    invalid.add(key)
    return 1
  }

  const parsed = Number(raw)
  if (!Number.isSafeInteger(parsed) || parsed < 1) {
    invalid.add(key)
    return 1
  }

  return parsed
}

function parsePageParam(
  params: URLSearchParams,
  invalid: Set<string>,
): number {
  return parsePageKey(params, 'page', invalid)
}

function buildPageKey(
  params: URLSearchParams,
  key: string,
  page: number,
): void {
  if (Number.isSafeInteger(page) && page >= 2) {
    params.set(key, String(page))
  }
}

function buildPageParam(params: URLSearchParams, page: number): void {
  buildPageKey(params, 'page', page)
}

function parseEnumValue(
  params: URLSearchParams,
  key: string,
  allowed: readonly string[],
  fallback: string,
  invalid: Set<string>,
): string {
  if (!params.has(key)) {
    return fallback
  }

  const raw = params.get(key) ?? ''
  if (isAllowed(allowed, raw)) {
    return raw
  }

  invalid.add(key)
  return fallback
}

function buildAllowedValue(
  params: URLSearchParams,
  key: string,
  value: string,
  allowed: readonly string[],
  fallback: string,
): void {
  if (value !== fallback && isAllowed(allowed, value)) {
    params.set(key, value)
  }
}

function parseSignedIntParam(
  params: URLSearchParams,
  key: string,
  invalid: Set<string>,
): number | null {
  if (!params.has(key)) {
    return null
  }

  const raw = (params.get(key) ?? '').trim()
  if (!/^-?\d+$/.test(raw)) {
    invalid.add(key)
    return null
  }

  const parsed = Number(raw)
  if (!Number.isSafeInteger(parsed)) {
    invalid.add(key)
    return null
  }

  return parsed
}

function buildSignedIntParam(
  params: URLSearchParams,
  key: string,
  value: number | null,
): void {
  if (value !== null && Number.isSafeInteger(value)) {
    params.set(key, String(value))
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
    sat: null,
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
    sat: parsePositiveIntParam(params, 'sat', invalid),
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
  buildPositiveIntParam(params, 'sat', value.sat)

  return params
}

export const LORAWAN_SEARCH_PARAM_KEYS = [
  'q',
  'online',
  'tenant',
  'placement',
  'page',
] as const
export interface LorawanSearch {
  q: string
  online: string
  tenant: string
  placement: string
  page: number
}

export function emptyLorawanSearch(): LorawanSearch {
  return {
    q: '',
    online: OPEN_DATA_ALL,
    tenant: '',
    placement: OPEN_DATA_ALL,
    page: 1,
  }
}

export function parseLorawanSearch(
  search: string,
): SearchParseResult<LorawanSearch> {
  const params = new URLSearchParams(normalizeSearch(search))
  const invalid = new Set<string>()
  const value: LorawanSearch = {
    q: parseTextParam(params, 'q', invalid),
    online: parseEnumFilter(
      params,
      'online',
      [...LORAWAN_ONLINE_FILTERS],
      invalid,
    ),
    tenant: parseTextParam(params, 'tenant', invalid),
    placement: parseEnumFilter(
      params,
      'placement',
      [...LORAWAN_PLACEMENT_FILTERS],
      invalid,
    ),
    page: parsePageParam(params, invalid),
  }

  return {
    value,
    invalidKeys: LORAWAN_SEARCH_PARAM_KEYS.filter((key) => invalid.has(key)),
  }
}

export function buildLorawanSearch(
  value: LorawanSearch,
): URLSearchParams {
  const params = new URLSearchParams()
  const q = value.q.trim()
  if (q) {
    params.set('q', q)
  }
  buildEnumFilter(
    params,
    'online',
    value.online,
    [...LORAWAN_ONLINE_FILTERS],
  )
  const tenant = value.tenant.trim()
  if (tenant) {
    params.set('tenant', tenant)
  }
  buildEnumFilter(
    params,
    'placement',
    value.placement,
    [...LORAWAN_PLACEMENT_FILTERS],
  )
  buildPageParam(params, value.page)

  return params
}

const AIR_QUALITY_AQI_VALUES = AIR_QUALITY_CATEGORIES.map((_, index) =>
  String(index),
)

export const AIR_QUALITY_SEARCH_PARAM_KEYS = [
  'q',
  'aqi',
  'page',
] as const
export interface AirQualitySearch {
  q: string
  /** `all` or a single AQI category index `0`–`5`. */
  aqi: string
  page: number
}

export function emptyAirQualitySearch(): AirQualitySearch {
  return { q: '', aqi: OPEN_DATA_ALL, page: 1 }
}

export function parseAirQualitySearch(
  search: string,
): SearchParseResult<AirQualitySearch> {
  const params = new URLSearchParams(normalizeSearch(search))
  const invalid = new Set<string>()
  const value: AirQualitySearch = {
    q: parseTextParam(params, 'q', invalid),
    aqi: parseEnumFilter(
      params,
      'aqi',
      AIR_QUALITY_AQI_VALUES,
      invalid,
    ),
    page: parsePageParam(params, invalid),
  }

  return {
    value,
    invalidKeys: AIR_QUALITY_SEARCH_PARAM_KEYS.filter((key) =>
      invalid.has(key),
    ),
  }
}

export function buildAirQualitySearch(
  value: AirQualitySearch,
): URLSearchParams {
  const params = new URLSearchParams()
  const q = value.q.trim()
  if (q) {
    params.set('q', q)
  }
  buildEnumFilter(params, 'aqi', value.aqi, AIR_QUALITY_AQI_VALUES)
  buildPageParam(params, value.page)

  return params
}

export const DAB_SEARCH_PARAM_KEYS = [
  'q',
  'voivodeship',
  'network',
  'scope',
  'page',
] as const
export interface DabSearch {
  q: string
  voivodeship: string
  network: string
  scope: string
  page: number
}

export const DVB_SEARCH_PARAM_KEYS = [
  'q',
  'voivodeship',
  'network',
  'scope',
  'page',
] as const
export interface DvbSearch {
  q: string
  voivodeship: string
  network: string
  scope: string
  page: number
}

export function emptyDabSearch(): DabSearch {
  return {
    q: '',
    voivodeship: OPEN_DATA_ALL,
    network: '',
    scope: OPEN_DATA_ALL,
    page: 1,
  }
}

export function emptyDvbSearch(): DvbSearch {
  return emptyDabSearch()
}

function parseBroadcastSearch(
  search: string,
  voivodeships: readonly string[],
  scopes: readonly string[],
  keys: readonly string[],
): SearchParseResult<DabSearch> {
  const params = new URLSearchParams(normalizeSearch(search))
  const invalid = new Set<string>()
  const value: DabSearch = {
    q: parseTextParam(params, 'q', invalid),
    voivodeship: parseEnumFilter(
      params,
      'voivodeship',
      voivodeships,
      invalid,
    ),
    network: parseTextParam(params, 'network', invalid),
    scope: parseEnumFilter(params, 'scope', scopes, invalid),
    page: parsePageParam(params, invalid),
  }

  return {
    value,
    invalidKeys: keys.filter((key) => invalid.has(key)),
  }
}

function buildBroadcastSearch(
  value: DabSearch,
  voivodeships: readonly string[],
  scopes: readonly string[],
): URLSearchParams {
  const params = new URLSearchParams()
  const q = value.q.trim()
  if (q) {
    params.set('q', q)
  }
  buildEnumFilter(
    params,
    'voivodeship',
    value.voivodeship,
    voivodeships,
  )
  const network = value.network.trim()
  if (network) {
    params.set('network', network)
  }
  buildEnumFilter(params, 'scope', value.scope, scopes)
  buildPageParam(params, value.page)

  return params
}

export function parseDabSearch(
  search: string,
): SearchParseResult<DabSearch> {
  return parseBroadcastSearch(
    search,
    [...DAB_VOIVODESHIPS],
    [...DAB_SCOPE_FILTERS],
    DAB_SEARCH_PARAM_KEYS,
  )
}

export function buildDabSearch(value: DabSearch): URLSearchParams {
  return buildBroadcastSearch(
    value,
    [...DAB_VOIVODESHIPS],
    [...DAB_SCOPE_FILTERS],
  )
}

export function parseDvbSearch(
  search: string,
): SearchParseResult<DvbSearch> {
  return parseBroadcastSearch(
    search,
    [...DVB_VOIVODESHIPS],
    [...DVB_SCOPE_FILTERS],
    DVB_SEARCH_PARAM_KEYS,
  )
}

export function buildDvbSearch(value: DvbSearch): URLSearchParams {
  return buildBroadcastSearch(
    value,
    [...DVB_VOIVODESHIPS],
    [...DVB_SCOPE_FILTERS],
  )
}

export const AMATEUR_SEARCH_PARAM_KEYS = [
  'segment',
  'q',
  'network',
  'mode',
  'country',
  'status',
  'page',
] as const
export interface AmateurSearch {
  segment: AmateurSegment
  q: string
  network: string
  mode: string
  country: string
  status: string
  page: number
}

export function emptyAmateurSearch(): AmateurSearch {
  return {
    segment: 'talkgroups',
    q: '',
    network: '',
    mode: OPEN_DATA_ALL,
    country: AMATEUR_COUNTRY_DEFAULT,
    status: OPEN_DATA_ALL,
    page: 1,
  }
}

export function parseAmateurSearch(
  search: string,
): SearchParseResult<AmateurSearch> {
  const params = new URLSearchParams(normalizeSearch(search))
  const invalid = new Set<string>()
  const segment = parseEnumValue(
    params,
    'segment',
    AMATEUR_SEGMENTS,
    'talkgroups',
    invalid,
  ) as AmateurSegment
  const country = parseEnumValue(
    params,
    'country',
    [AMATEUR_COUNTRY_DEFAULT, AMATEUR_COUNTRY_ALL],
    AMATEUR_COUNTRY_DEFAULT,
    invalid,
  )
  const value: AmateurSearch = {
    segment,
    q: parseTextParam(params, 'q', invalid),
    network: parseTextParam(params, 'network', invalid),
    mode: parseEnumFilter(params, 'mode', [...AMATEUR_MODES], invalid),
    country,
    status: parseEnumFilter(
      params,
      'status',
      [...AMATEUR_STATUSES],
      invalid,
    ),
    page: parsePageParam(params, invalid),
  }

  return {
    value,
    invalidKeys: AMATEUR_SEARCH_PARAM_KEYS.filter((key) => invalid.has(key)),
  }
}

export function buildAmateurSearch(
  value: AmateurSearch,
): URLSearchParams {
  const params = new URLSearchParams()
  if (
    value.segment !== 'talkgroups' &&
    isAllowed(AMATEUR_SEGMENTS, value.segment)
  ) {
    params.set('segment', value.segment)
  }
  const q = value.q.trim()
  if (q) {
    params.set('q', q)
  }
  const network = value.network.trim()
  if (network) {
    params.set('network', network)
  }
  if (value.segment !== 'talkgroups') {
    buildEnumFilter(params, 'mode', value.mode, [...AMATEUR_MODES])
    if (
      value.country !== AMATEUR_COUNTRY_DEFAULT &&
      isAllowed(
        [AMATEUR_COUNTRY_DEFAULT, AMATEUR_COUNTRY_ALL],
        value.country,
      )
    ) {
      params.set('country', value.country)
    }
    buildEnumFilter(
      params,
      'status',
      value.status,
      [...AMATEUR_STATUSES],
    )
  }
  buildPageParam(params, value.page)

  return params
}

const MARITIME_SECTION_VALUES = MARITIME_SECTIONS.map(
  (section) => section.key,
)
const MARITIME_HUMAN_ACTIVITY_TYPE_VALUES =
  MARITIME_HUMAN_ACTIVITY_FILTERS.map((filter) => filter.value)

export const MARITIME_SEARCH_PARAM_KEYS = [
  'section',
  'q',
  'type',
  'status',
  'min_elevation_m',
  'max_elevation_m',
  'bathymetry_page',
  'eunis',
  'substrate',
  'habitat_page',
  'page',
] as const
export interface MaritimeSearch {
  section: MaritimeSection
  q: string
  type: string
  status: string
  minElevation: number | null
  maxElevation: number | null
  bathymetryPage: number
  eunis: string
  substrate: string
  habitatPage: number
  page: number
}

export function emptyMaritimeSearch(): MaritimeSearch {
  return {
    section: 'zones-ports',
    q: '',
    type: OPEN_DATA_ALL,
    status: OPEN_DATA_ALL,
    minElevation: null,
    maxElevation: null,
    bathymetryPage: 1,
    eunis: '',
    substrate: '',
    habitatPage: 1,
    page: 1,
  }
}

function maritimeAllowedTypes(section: MaritimeSection): readonly string[] {
  switch (section) {
    case 'safety':
      return MARITIME_SAFETY_TYPES
    case 'infrastructure':
      return MARITIME_INFRASTRUCTURE_TYPES
    case 'human-activity':
      return MARITIME_HUMAN_ACTIVITY_TYPE_VALUES
    default:
      return []
  }
}

export function parseMaritimeSearch(
  search: string,
): SearchParseResult<MaritimeSearch> {
  const params = new URLSearchParams(normalizeSearch(search))
  const invalid = new Set<string>()
  const section = parseEnumValue(
    params,
    'section',
    MARITIME_SECTION_VALUES,
    'zones-ports',
    invalid,
  ) as MaritimeSection
  const isSeabed = section === 'seabed'
  const isHumanActivity = section === 'human-activity'
  const allowedTypes = maritimeAllowedTypes(section)

  let type = OPEN_DATA_ALL
  if (params.has('type')) {
    if (allowedTypes.length === 0) {
      invalid.add('type')
    } else {
      type = parseEnumFilter(params, 'type', allowedTypes, invalid)
    }
  }

  let status = OPEN_DATA_ALL
  if (params.has('status')) {
    if (!isHumanActivity) {
      invalid.add('status')
    } else {
      status = parseEnumFilter(
        params,
        'status',
        [...MARITIME_HUMAN_ACTIVITY_STATUSES],
        invalid,
      )
    }
  }

  let minElevation: number | null = null
  if (params.has('min_elevation_m')) {
    if (!isSeabed) {
      invalid.add('min_elevation_m')
    } else {
      minElevation = parseSignedIntParam(
        params,
        'min_elevation_m',
        invalid,
      )
    }
  }

  let maxElevation: number | null = null
  if (params.has('max_elevation_m')) {
    if (!isSeabed) {
      invalid.add('max_elevation_m')
    } else {
      maxElevation = parseSignedIntParam(
        params,
        'max_elevation_m',
        invalid,
      )
    }
  }

  let bathymetryPage = 1
  if (params.has('bathymetry_page')) {
    if (!isSeabed) {
      invalid.add('bathymetry_page')
    } else {
      bathymetryPage = parsePageKey(params, 'bathymetry_page', invalid)
    }
  }

  let eunis = ''
  if (params.has('eunis')) {
    if (!isSeabed) {
      invalid.add('eunis')
    } else {
      eunis = parseTextParam(params, 'eunis', invalid)
    }
  }

  let substrate = ''
  if (params.has('substrate')) {
    if (!isSeabed) {
      invalid.add('substrate')
    } else {
      substrate = parseTextParam(params, 'substrate', invalid)
    }
  }

  let habitatPage = 1
  if (params.has('habitat_page')) {
    if (!isSeabed) {
      invalid.add('habitat_page')
    } else {
      habitatPage = parsePageKey(params, 'habitat_page', invalid)
    }
  }

  let q = ''
  if (params.has('q')) {
    if (isSeabed) {
      invalid.add('q')
    } else {
      q = parseTextParam(params, 'q', invalid)
    }
  }

  let page = 1
  if (params.has('page')) {
    if (isSeabed) {
      invalid.add('page')
    } else {
      page = parsePageParam(params, invalid)
    }
  }

  return {
    value: {
      section,
      q,
      type,
      status,
      minElevation,
      maxElevation,
      bathymetryPage,
      eunis,
      substrate,
      habitatPage,
      page,
    },
    invalidKeys: MARITIME_SEARCH_PARAM_KEYS.filter((key) =>
      invalid.has(key),
    ),
  }
}

export function buildMaritimeSearch(
  value: MaritimeSearch,
): URLSearchParams {
  const params = new URLSearchParams()
  const section = MARITIME_SECTION_VALUES.includes(value.section)
    ? value.section
    : 'zones-ports'

  if (section !== 'zones-ports') {
    params.set('section', section)
  }

  if (section === 'seabed') {
    buildSignedIntParam(params, 'min_elevation_m', value.minElevation)
    buildSignedIntParam(params, 'max_elevation_m', value.maxElevation)
    buildPageKey(params, 'bathymetry_page', value.bathymetryPage)
    const eunis = value.eunis.trim()
    if (eunis) {
      params.set('eunis', eunis)
    }
    const substrate = value.substrate.trim()
    if (substrate) {
      params.set('substrate', substrate)
    }
    buildPageKey(params, 'habitat_page', value.habitatPage)
    return params
  }

  const q = value.q.trim()
  if (q) {
    params.set('q', q)
  }

  const allowedTypes = maritimeAllowedTypes(section)
  if (value.type !== OPEN_DATA_ALL) {
    buildAllowedValue(params, 'type', value.type, allowedTypes, OPEN_DATA_ALL)
  }

  if (section === 'human-activity' && value.status !== OPEN_DATA_ALL) {
    buildAllowedValue(
      params,
      'status',
      value.status,
      MARITIME_HUMAN_ACTIVITY_STATUSES,
      OPEN_DATA_ALL,
    )
  }

  buildPageParam(params, value.page)
  return params
}

export const ATLAS_SEARCH_PARAM_KEYS = ['status', 'q', 'page'] as const
export interface AtlasSearch {
  status: AtlasProbeStatus
  q: string
  page: number
}

export function emptyAtlasSearch(): AtlasSearch {
  return { status: 'connected', q: '', page: 1 }
}

export function parseAtlasSearch(
  search: string,
): SearchParseResult<AtlasSearch> {
  const params = new URLSearchParams(normalizeSearch(search))
  const invalid = new Set<string>()
  const value: AtlasSearch = {
    status: parseEnumValue(
      params,
      'status',
      ATLAS_PROBE_STATUSES,
      'connected',
      invalid,
    ) as AtlasProbeStatus,
    q: parseTextParam(params, 'q', invalid),
    page: parsePageParam(params, invalid),
  }

  return {
    value,
    invalidKeys: ATLAS_SEARCH_PARAM_KEYS.filter((key) => invalid.has(key)),
  }
}

export function buildAtlasSearch(value: AtlasSearch): URLSearchParams {
  const params = new URLSearchParams()
  buildAllowedValue(
    params,
    'status',
    value.status,
    ATLAS_PROBE_STATUSES,
    'connected',
  )
  const q = value.q.trim()
  if (q) {
    params.set('q', q)
  }
  buildPageParam(params, value.page)

  return params
}
