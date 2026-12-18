import {
  normalizeAdminSearch,
  readEnumParam,
  readPageParam,
  readTextParam,
  type AdminSearchParseResult,
} from '../adminUrlState'

export const REQUEST_LOG_METHODS = [
  'GET',
  'POST',
  'PUT',
  'PATCH',
  'DELETE',
  'HEAD',
  'OPTIONS',
] as const

export const REQUEST_LOG_METHOD_FILTER_VALUES = [
  'ALL',
  ...REQUEST_LOG_METHODS,
] as const

export type RequestLogHttpMethod = (typeof REQUEST_LOG_METHODS)[number]
export type RequestLogMethod = (typeof REQUEST_LOG_METHOD_FILTER_VALUES)[number]

export const REQUEST_LOG_SEARCH_PARAM_KEYS = [
  'username',
  'method',
  'route',
  'status',
  'from',
  'to',
  'page',
] as const

export const REQUEST_LOG_DATE_ERROR = 'Podaj poprawną datę w formacie RRRR-MM-DD.'
export const REQUEST_LOG_RANGE_ERROR =
  'Data „Od” nie może być późniejsza niż data „Do”.'
export const REQUEST_LOG_STATUS_ERROR =
  'Status musi być liczbą z zakresu 100–599.'

export interface RequestLogSearch {
  username: string
  method: RequestLogMethod
  route: string
  /** Empty string means all statuses, otherwise a `100`–`599` code. */
  status: string
  /** Optional `YYYY-MM-DD` start date (local date input value). */
  from: string
  /** Optional `YYYY-MM-DD` end date (local date input value). */
  to: string
  /** 1-based page number; API offset is `(page - 1) * limit`. */
  page: number
}

export function emptyRequestLogSearch(): RequestLogSearch {
  return {
    username: '',
    method: 'ALL',
    route: '',
    status: '',
    from: '',
    to: '',
    page: 1,
  }
}

const ISO_DATE_RE = /^\d{4}-\d{2}-\d{2}$/
const STATUS_RE = /^\d{3}$/

/** Strict `YYYY-MM-DD` check that also rejects impossible calendar dates. */
export function isValidRequestLogDate(value: string): boolean {
  if (!ISO_DATE_RE.test(value)) {
    return false
  }

  const parsed = new Date(`${value}T00:00:00Z`)

  return (
    !Number.isNaN(parsed.getTime()) &&
    parsed.toISOString().slice(0, 10) === value
  )
}

/** A status filter is absent or an integer code in `100..=599`. */
export function isValidRequestLogStatus(value: string): boolean {
  if (!STATUS_RE.test(value)) {
    return false
  }

  const parsed = Number(value)
  return Number.isInteger(parsed) && parsed >= 100 && parsed <= 599
}

/** Validate the optional date range; returns a Polish message or null. */
export function requestLogDateRangeError(
  from: string,
  to: string,
): string | null {
  if (
    (from !== '' && !isValidRequestLogDate(from)) ||
    (to !== '' && !isValidRequestLogDate(to))
  ) {
    return REQUEST_LOG_DATE_ERROR
  }

  return from !== '' && to !== '' && from > to
    ? REQUEST_LOG_RANGE_ERROR
    : null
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
  if (isValidRequestLogDate(raw)) {
    return raw
  }

  invalid.add(key)
  return ''
}

function readStatusParam(
  params: URLSearchParams,
  invalid: Set<string>,
): string {
  if (!params.has('status')) {
    return ''
  }

  const raw = (params.get('status') ?? '').trim()
  if (isValidRequestLogStatus(raw)) {
    return raw
  }

  invalid.add('status')
  return ''
}

/**
 * Parse the `/admin/request-log` query string into canonical state. Malformed
 * methods, statuses, dates, reversed ranges, blank text filters, and invalid
 * pages fall back to defaults and are reported in `invalidKeys` so the page
 * can rewrite the URL once with replace.
 */
export function parseRequestLogSearch(
  search: string,
): AdminSearchParseResult<RequestLogSearch> {
  const params = new URLSearchParams(normalizeAdminSearch(search))
  const invalid = new Set<string>()
  const value = emptyRequestLogSearch()

  value.username = readTextParam(params, 'username', invalid)
  value.method = readEnumParam(
    params,
    'method',
    REQUEST_LOG_METHOD_FILTER_VALUES,
    'ALL',
    invalid,
  )
  value.route = readTextParam(params, 'route', invalid)
  value.status = readStatusParam(params, invalid)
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
    invalidKeys: REQUEST_LOG_SEARCH_PARAM_KEYS.filter((key) =>
      invalid.has(key),
    ),
  }
}

/**
 * Serialize canonical `/admin/request-log` state, omitting defaults, empty
 * values, and malformed values so the URL always parses back to the same
 * state.
 */
export function buildRequestLogSearch(
  value: RequestLogSearch,
): URLSearchParams {
  const params = new URLSearchParams()

  const username = value.username.trim()
  if (username) {
    params.set('username', username)
  }

  if (
    value.method !== 'ALL' &&
    (REQUEST_LOG_METHODS as readonly string[]).includes(value.method)
  ) {
    params.set('method', value.method)
  }

  const route = value.route.trim()
  if (route) {
    params.set('route', route)
  }

  const status = value.status.trim()
  if (isValidRequestLogStatus(status)) {
    params.set('status', status)
  }

  const fromValid = isValidRequestLogDate(value.from)
  const toValid = isValidRequestLogDate(value.to)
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
 * `GET /api/v1/admin/request-log`: start of the `from` day and end of the `to`
 * day.
 */
export function requestLogDateRangeQuery(
  value: Pick<RequestLogSearch, 'from' | 'to'>,
): { from?: string; to?: string } {
  const fromValid = isValidRequestLogDate(value.from)
  const toValid = isValidRequestLogDate(value.to)
  if (fromValid && toValid && value.from > value.to) {
    return {}
  }

  return {
    ...(fromValid ? { from: `${value.from}T00:00:00Z` } : {}),
    ...(toValid ? { to: `${value.to}T23:59:59Z` } : {}),
  }
}
