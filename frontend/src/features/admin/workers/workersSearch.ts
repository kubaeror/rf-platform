import type { SortDirection, WorkerSort } from '@/types/api'

import {
  normalizeAdminSearch,
  readBooleanFilterParam,
  readEnumParam,
  readTextParam,
  type AdminSearchParseResult,
  type BooleanFilter,
} from '../adminUrlState'
import {
  WORKER_CATEGORIES,
  WORKER_DATA_CATEGORIES,
  WORKER_KINDS,
  WORKER_STATUSES,
} from './useWorkers'

export const WORKER_SORTS = [
  'worker',
  'category',
  'data_category',
  'kind',
  'status',
  'last_success_at',
  'items_seen',
  'priority',
  'expected_interval_secs',
  'items_changed',
] as const satisfies readonly WorkerSort[]

export const WORKER_SORT_ORDERS = ['asc', 'desc'] as const

export const WORKERS_SEARCH_PARAM_KEYS = [
  'q',
  'category',
  'data_category',
  'kind',
  'status',
  'enabled',
  'sort',
  'order',
] as const

export interface WorkersSearch {
  q: string
  category: string
  data_category: string
  kind: string
  status: string
  enabled: BooleanFilter
  sort: WorkerSort | null
  order: SortDirection
}

export function emptyWorkersSearch(): WorkersSearch {
  return {
    q: '',
    category: 'ALL',
    data_category: 'ALL',
    kind: 'ALL',
    status: 'ALL',
    enabled: 'ALL',
    sort: null,
    order: 'asc',
  }
}

export function parseWorkersSearch(
  search: string,
): AdminSearchParseResult<WorkersSearch> {
  const params = new URLSearchParams(normalizeAdminSearch(search))
  const invalid = new Set<string>()
  const value = emptyWorkersSearch()

  value.q = readTextParam(params, 'q', invalid)
  value.category = readEnumParam(
    params,
    'category',
    ['ALL', ...WORKER_CATEGORIES],
    'ALL',
    invalid,
  )
  value.data_category = readEnumParam(
    params,
    'data_category',
    ['ALL', ...WORKER_DATA_CATEGORIES],
    'ALL',
    invalid,
  )
  value.kind = readEnumParam(
    params,
    'kind',
    ['ALL', ...WORKER_KINDS],
    'ALL',
    invalid,
  )
  value.status = readEnumParam(
    params,
    'status',
    ['ALL', ...WORKER_STATUSES],
    'ALL',
    invalid,
  )
  value.enabled = readBooleanFilterParam(params, 'enabled', invalid)

  if (params.has('sort')) {
    const sort = readEnumParam(
      params,
      'sort',
      WORKER_SORTS,
      null as unknown as WorkerSort,
      invalid,
    )
    value.sort = sort ?? null
  }

  value.order = readEnumParam(
    params,
    'order',
    WORKER_SORT_ORDERS,
    'asc',
    invalid,
  )

  if (value.sort === null && params.has('order')) {
    invalid.add('order')
  }

  return {
    value,
    invalidKeys: WORKERS_SEARCH_PARAM_KEYS.filter((key) =>
      invalid.has(key),
    ),
  }
}

export function buildWorkersSearch(value: WorkersSearch): URLSearchParams {
  const params = new URLSearchParams()

  const q = value.q.trim()
  if (q) {
    params.set('q', q)
  }

  if (
    value.category !== 'ALL' &&
    (WORKER_CATEGORIES as readonly string[]).includes(value.category)
  ) {
    params.set('category', value.category)
  }

  if (
    value.data_category !== 'ALL' &&
    (WORKER_DATA_CATEGORIES as readonly string[]).includes(
      value.data_category,
    )
  ) {
    params.set('data_category', value.data_category)
  }

  if (
    value.kind !== 'ALL' &&
    (WORKER_KINDS as readonly string[]).includes(value.kind)
  ) {
    params.set('kind', value.kind)
  }

  if (
    value.status !== 'ALL' &&
    (WORKER_STATUSES as readonly string[]).includes(value.status)
  ) {
    params.set('status', value.status)
  }

  if (value.enabled === 'true' || value.enabled === 'false') {
    params.set('enabled', value.enabled)
  }

  if (
    value.sort !== null &&
    (WORKER_SORTS as readonly string[]).includes(value.sort)
  ) {
    params.set('sort', value.sort)
    params.set('order', value.order === 'desc' ? 'desc' : 'asc')
  }

  return params
}
