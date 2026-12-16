import type { IngestRunSort, SortDirection } from '@/types/api'

import {
  normalizeAdminSearch,
  readEnumParam,
  readPageParam,
  readTextParam,
  type AdminSearchParseResult,
} from './adminUrlState'

export const INGEST_STATUS_VALUES = [
  'RUNNING',
  'SUCCEEDED',
  'FAILED',
] as const

export const INGEST_RUN_SORTS = [
  'started_at',
  'source_type',
  'status',
  'rows_read',
] as const satisfies readonly IngestRunSort[]

export const INGEST_RUN_SORT_ORDERS = ['asc', 'desc'] as const

export const INGEST_RUNS_SEARCH_PARAM_KEYS = [
  'status',
  'source_type',
  'sort',
  'order',
  'page',
] as const

export const INGEST_DEFAULT_SORT: IngestRunSort = 'started_at'
export const INGEST_DEFAULT_ORDER: SortDirection = 'desc'

export interface IngestRunsSearch {
  status: string
  source_type: string
  sort: IngestRunSort
  order: SortDirection
  page: number
}

export function initialIngestRunOrder(sort: IngestRunSort): SortDirection {
  return sort === 'started_at' ? 'desc' : 'asc'
}

export function emptyIngestRunsSearch(): IngestRunsSearch {
  return {
    status: '',
    source_type: '',
    sort: INGEST_DEFAULT_SORT,
    order: INGEST_DEFAULT_ORDER,
    page: 1,
  }
}

export function parseIngestRunsSearch(
  search: string,
): AdminSearchParseResult<IngestRunsSearch> {
  const params = new URLSearchParams(normalizeAdminSearch(search))
  const invalid = new Set<string>()
  const value = emptyIngestRunsSearch()

  value.status = readEnumParam(
    params,
    'status',
    ['', ...INGEST_STATUS_VALUES],
    '',
    invalid,
  )
  value.source_type = readTextParam(params, 'source_type', invalid)
  value.sort = readEnumParam(
    params,
    'sort',
    INGEST_RUN_SORTS,
    INGEST_DEFAULT_SORT,
    invalid,
  )
  value.order = readEnumParam(
    params,
    'order',
    INGEST_RUN_SORT_ORDERS,
    initialIngestRunOrder(value.sort),
    invalid,
  )
  value.page = readPageParam(params, invalid)

  if (!params.has('order') && value.sort === INGEST_DEFAULT_SORT) {
    value.order = INGEST_DEFAULT_ORDER
  }

  if (value.status === '') {
    if (params.has('status')) {
      // A literal empty `status=` is a non-canonical representation of "all".
      invalid.add('status')
    }
  }

  return {
    value,
    invalidKeys: INGEST_RUNS_SEARCH_PARAM_KEYS.filter((key) =>
      invalid.has(key),
    ),
  }
}

export function buildIngestRunsSearch(value: IngestRunsSearch): URLSearchParams {
  const params = new URLSearchParams()

  if (
    value.status &&
    (INGEST_STATUS_VALUES as readonly string[]).includes(value.status)
  ) {
    params.set('status', value.status)
  }

  const sourceType = value.source_type.trim()
  if (sourceType) {
    params.set('source_type', sourceType)
  }

  if (
    value.sort !== INGEST_DEFAULT_SORT ||
    value.order !== INGEST_DEFAULT_ORDER
  ) {
    if ((INGEST_RUN_SORTS as readonly string[]).includes(value.sort)) {
      params.set('sort', value.sort)
      params.set(
        'order',
        value.order === 'asc' || value.order === 'desc'
          ? value.order
          : initialIngestRunOrder(value.sort),
      )
    }
  }

  if (Number.isSafeInteger(value.page) && value.page >= 2) {
    params.set('page', String(value.page))
  }

  return params
}
