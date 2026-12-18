import {
  normalizeAdminSearch,
  readPageParam,
  readTextParam,
  type AdminSearchParseResult,
} from '../adminUrlState'

export const AUDIT_SEARCH_PARAM_KEYS = [
  'action',
  'actor',
  'from',
  'to',
  'page',
] as const

export const AUDIT_DATE_ERROR = 'Podaj poprawną datę w formacie RRRR-MM-DD.'
export const AUDIT_RANGE_ERROR =
  'Data „Od” nie może być późniejsza niż data „Do”.'

export interface AuditSearch {
  action: string
  actor: string
  /** Optional `YYYY-MM-DD` start date (local date input value). */
  from: string
  /** Optional `YYYY-MM-DD` end date (local date input value). */
  to: string
  /** 1-based page number; API offset is `(page - 1) * limit`. */
  page: number
}

export function emptyAuditSearch(): AuditSearch {
  return {
    action: '',
    actor: '',
    from: '',
    to: '',
    page: 1,
  }
}

const ISO_DATE_RE = /^\d{4}-\d{2}-\d{2}$/

/** Strict `YYYY-MM-DD` check that also rejects impossible calendar dates. */
export function isValidAuditDate(value: string): boolean {
  if (!ISO_DATE_RE.test(value)) {
    return false
  }

  const parsed = new Date(`${value}T00:00:00Z`)

  return (
    !Number.isNaN(parsed.getTime()) &&
    parsed.toISOString().slice(0, 10) === value
  )
}

/** Validate the optional date range; returns a Polish message or null. */
export function auditDateRangeError(
  from: string,
  to: string,
): string | null {
  if (
    (from !== '' && !isValidAuditDate(from)) ||
    (to !== '' && !isValidAuditDate(to))
  ) {
    return AUDIT_DATE_ERROR
  }

  return from !== '' && to !== '' && from > to ? AUDIT_RANGE_ERROR : null
}

function readDateParam(
  params: URLSearchParams,
  key: 'from' | 'to',
  invalid: Set<string>,
): string {
  if (!params.has(key)) {
    return ''
  }

  const raw = (params.get(key) ?? '').trim()
  if (isValidAuditDate(raw)) {
    return raw
  }

  invalid.add(key)
  return ''
}

/**
 * Parse the `/admin/audit` query string into canonical state. Malformed dates,
 * reversed ranges, blank text filters, and invalid pages fall back to defaults
 * and are reported in `invalidKeys` so the page can rewrite the URL once with
 * replace.
 */
export function parseAuditSearch(
  search: string,
): AdminSearchParseResult<AuditSearch> {
  const params = new URLSearchParams(normalizeAdminSearch(search))
  const invalid = new Set<string>()
  const value = emptyAuditSearch()

  value.action = readTextParam(params, 'action', invalid)
  value.actor = readTextParam(params, 'actor', invalid)
  value.from = readDateParam(params, 'from', invalid)
  value.to = readDateParam(params, 'to', invalid)

  if (value.from !== '' && value.to !== '' && value.from > value.to) {
    invalid.add('from')
    invalid.add('to')
    value.from = ''
    value.to = ''
  }

  value.page = readPageParam(params, invalid)

  return {
    value,
    invalidKeys: AUDIT_SEARCH_PARAM_KEYS.filter((key) =>
      invalid.has(key),
    ),
  }
}

/**
 * Serialize canonical `/admin/audit` state, omitting defaults, empty values,
 * and malformed values so the URL always parses back to the same state.
 */
export function buildAuditSearch(value: AuditSearch): URLSearchParams {
  const params = new URLSearchParams()
  const action = value.action.trim()
  if (action) {
    params.set('action', action)
  }

  const actor = value.actor.trim()
  if (actor) {
    params.set('actor', actor)
  }

  const fromValid = isValidAuditDate(value.from)
  const toValid = isValidAuditDate(value.to)
  if (!(fromValid && toValid && value.from > value.to)) {
    if (fromValid) {
      params.set('from', value.from)
    }
    if (toValid) {
      params.set('to', value.to)
    }
  }

  if (Number.isSafeInteger(value.page) && value.page >= 2) {
    params.set('page', String(value.page))
  }

  return params
}

/**
 * Convert canonical URL dates into the inclusive UTC timestamps expected by
 * `GET /api/v1/admin/audit`: start of the `from` day and end of the `to` day.
 */
export function auditDateRangeQuery(
  value: Pick<AuditSearch, 'from' | 'to'>,
): { from?: string; to?: string } {
  const fromValid = isValidAuditDate(value.from)
  const toValid = isValidAuditDate(value.to)
  if (fromValid && toValid && value.from > value.to) {
    return {}
  }

  return {
    ...(fromValid ? { from: `${value.from}T00:00:00Z` } : {}),
    ...(toValid ? { to: `${value.to}T23:59:59Z` } : {}),
  }
}
