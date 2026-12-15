import type { SortDirection, SourceSort } from '@/types/api'

import {
  normalizeAdminSearch,
  readBooleanFilterParam,
  readEnumParam,
  readTextParam,
  type AdminSearchParseResult,
  type BooleanFilter,
} from '../adminUrlState'
import {
  SOURCE_ACQUISITION_MODES,
  SOURCE_AUTH_MODES,
  SOURCE_CATEGORIES,
  SOURCE_LICENSE_STATUSES,
} from './useSources'

export const SOURCE_SORTS = [
  'key',
  'name',
  'category',
  'data_freshness',
  'last_success_at',
  'enabled',
  'updated_at',
] as const satisfies readonly SourceSort[]

export const SOURCE_SORT_ORDERS = ['asc', 'desc'] as const

export const SOURCES_SEARCH_PARAM_KEYS = [
  'q',
  'category',
  'auth_mode',
  'acquisition_mode',
  'key_free',
  'license_status',
  'enabled',
  'stale',
  'sort',
  'order',
] as const

export interface SourcesSearch {
  q: string
  category: string
  auth_mode: string
  acquisition_mode: string
  key_free: BooleanFilter
  license_status: string
  enabled: BooleanFilter
  stale: BooleanFilter
  sort: SourceSort | null
  order: SortDirection
}

export function emptySourcesSearch(): SourcesSearch {
  return {
    q: '',
    category: 'ALL',
    auth_mode: 'ALL',
    acquisition_mode: 'ALL',
    key_free: 'ALL',
    license_status: 'ALL',
    enabled: 'ALL',
    stale: 'ALL',
    sort: null,
    order: 'asc',
  }
}

export function parseSourcesSearch(
  search: string,
): AdminSearchParseResult<SourcesSearch> {
  const params = new URLSearchParams(normalizeAdminSearch(search))
  const invalid = new Set<string>()
  const value = emptySourcesSearch()

  value.q = readTextParam(params, 'q', invalid)
  value.category = readEnumParam(
    params,
    'category',
    ['ALL', ...SOURCE_CATEGORIES],
    'ALL',
    invalid,
  )
  value.auth_mode = readEnumParam(
    params,
    'auth_mode',
    ['ALL', ...SOURCE_AUTH_MODES],
    'ALL',
    invalid,
  )
  value.acquisition_mode = readEnumParam(
    params,
    'acquisition_mode',
    ['ALL', ...SOURCE_ACQUISITION_MODES],
    'ALL',
    invalid,
  )
  value.key_free = readBooleanFilterParam(params, 'key_free', invalid)
  value.license_status = readEnumParam(
    params,
    'license_status',
    ['ALL', ...SOURCE_LICENSE_STATUSES],
    'ALL',
    invalid,
  )
  value.enabled = readBooleanFilterParam(params, 'enabled', invalid)
  value.stale = readBooleanFilterParam(params, 'stale', invalid)

  if (params.has('sort')) {
    const sort = readEnumParam(
      params,
      'sort',
      SOURCE_SORTS,
      null as unknown as SourceSort,
      invalid,
    )
    value.sort = sort ?? null
  }

  value.order = readEnumParam(
    params,
    'order',
    SOURCE_SORT_ORDERS,
    'asc',
    invalid,
  )

  if (value.sort === null && params.has('order')) {
    invalid.add('order')
  }

  return {
    value,
    invalidKeys: SOURCES_SEARCH_PARAM_KEYS.filter((key) =>
      invalid.has(key),
    ),
  }
}

export function buildSourcesSearch(value: SourcesSearch): URLSearchParams {
  const params = new URLSearchParams()

  const q = value.q.trim()
  if (q) {
    params.set('q', q)
  }

  if (
    value.category !== 'ALL' &&
    (SOURCE_CATEGORIES as readonly string[]).includes(value.category)
  ) {
    params.set('category', value.category)
  }

  if (
    value.auth_mode !== 'ALL' &&
    (SOURCE_AUTH_MODES as readonly string[]).includes(value.auth_mode)
  ) {
    params.set('auth_mode', value.auth_mode)
  }

  if (
    value.acquisition_mode !== 'ALL' &&
    (SOURCE_ACQUISITION_MODES as readonly string[]).includes(
      value.acquisition_mode,
    )
  ) {
    params.set('acquisition_mode', value.acquisition_mode)
  }

  if (value.key_free === 'true' || value.key_free === 'false') {
    params.set('key_free', value.key_free)
  }

  if (
    value.license_status !== 'ALL' &&
    (SOURCE_LICENSE_STATUSES as readonly string[]).includes(
      value.license_status,
    )
  ) {
    params.set('license_status', value.license_status)
  }

  if (value.enabled === 'true' || value.enabled === 'false') {
    params.set('enabled', value.enabled)
  }

  if (value.stale === 'true' || value.stale === 'false') {
    params.set('stale', value.stale)
  }

  if (
    value.sort !== null &&
    (SOURCE_SORTS as readonly string[]).includes(value.sort)
  ) {
    params.set('sort', value.sort)
    params.set('order', value.order === 'desc' ? 'desc' : 'asc')
  }

  return params
}
