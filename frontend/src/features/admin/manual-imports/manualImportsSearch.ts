import {
  normalizeAdminSearch,
  readEnumParam,
  readPageParam,
  readTextParam,
  type AdminSearchParseResult,
} from '../adminUrlState'
import { MANUAL_IMPORT_STATUSES } from './useManualImports'

export const MANUAL_IMPORTS_SEARCH_PARAM_KEYS = [
  'q',
  'source',
  'status',
  'page',
] as const

export interface ManualImportsSearch {
  q: string
  source: string
  status: string
  page: number
}

export function emptyManualImportsSearch(): ManualImportsSearch {
  return { q: '', source: '', status: '', page: 1 }
}

export function parseManualImportsSearch(
  search: string,
): AdminSearchParseResult<ManualImportsSearch> {
  const params = new URLSearchParams(normalizeAdminSearch(search))
  const invalid = new Set<string>()
  const value = emptyManualImportsSearch()

  value.q = readTextParam(params, 'q', invalid)
  value.source = readTextParam(params, 'source', invalid)
  value.status = readEnumParam(
    params,
    'status',
    ['', ...MANUAL_IMPORT_STATUSES],
    '',
    invalid,
  )
  value.page = readPageParam(params, invalid)

  if (value.status === '' && params.has('status')) {
    invalid.add('status')
  }

  return {
    value,
    invalidKeys: MANUAL_IMPORTS_SEARCH_PARAM_KEYS.filter((key) =>
      invalid.has(key),
    ),
  }
}

export function buildManualImportsSearch(
  value: ManualImportsSearch,
): URLSearchParams {
  const params = new URLSearchParams()

  const q = value.q.trim()
  if (q) {
    params.set('q', q)
  }

  const source = value.source.trim()
  if (source) {
    params.set('source', source)
  }

  if (
    value.status &&
    (MANUAL_IMPORT_STATUSES as readonly string[]).includes(value.status)
  ) {
    params.set('status', value.status)
  }

  if (Number.isSafeInteger(value.page) && value.page >= 2) {
    params.set('page', String(value.page))
  }

  return params
}
