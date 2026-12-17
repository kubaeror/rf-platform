import { format, isValid, parseISO, startOfDay, subDays } from 'date-fns'

/** Default inclusive date-range length for the station diff. */
export const CHANGES_DEFAULT_RANGE_DAYS = 30

/** Sentinel for an unset BTS event-type filter in the URL and state. */
export const CHANGES_EVENT_TYPE_ALL = 'all'

/** Allowlisted event types accepted by `GET /api/v1/bts/events`. */
export const CHANGES_EVENT_TYPES = [
  'BTS_NEW',
  'BTS_CHANGED',
  'BTS_MATCH_CHANGED',
  'BTS_EXPIRED',
] as const

export const CHANGES_TABS = ['stations', 'bts'] as const
export type ChangesTab = (typeof CHANGES_TABS)[number]

/** Canonical query parameter order for the `/changes` URL. */
export const CHANGES_SEARCH_PARAM_KEYS = [
  'tab',
  'from',
  'to',
  'page',
  'eventType',
  'siteKey',
] as const

export const CHANGES_DATE_ERROR = 'Podaj poprawną datę w formacie RRRR-MM-DD.'
export const CHANGES_RANGE_ERROR =
  'Data „Od” nie może być późniejsza niż data „Do”.'

export interface ChangesSearch {
  tab: ChangesTab
  from: string
  to: string
  /** 1-based page number; API offset is `(page - 1) * limit`. */
  page: number
  eventType: string
  siteKey: string
}

export interface ParsedChangesSearch {
  value: ChangesSearch
  invalidKeys: string[]
}

const ISO_DATE_RE = /^\d{4}-\d{2}-\d{2}$/
const BTS_SITE_KEY_RE = /^(uke:[0-9a-f]{16}|cell:[0-9]+)$/

function normalizeSearch(search: string): string {
  return search.startsWith('?') ? search.slice(1) : search
}

function isAllowed(allowed: readonly string[], value: string): boolean {
  return allowed.includes(value)
}

/** Strict `YYYY-MM-DD` check that also rejects impossible calendar dates. */
export function isValidIsoDate(value: string): boolean {
  if (!ISO_DATE_RE.test(value)) {
    return false
  }

  const parsed = parseISO(value)

  return isValid(parsed) && format(parsed, 'yyyy-MM-dd') === value
}

/** Mirrors the backend `^(uke:<16 lowercase hex>|cell:<digits>)$` shape. */
export function isValidBtsSiteKey(value: string): boolean {
  return BTS_SITE_KEY_RE.test(value)
}

/** Validate the station diff date form; returns a Polish message or null. */
export function changesDateRangeError(
  from: string,
  to: string,
): string | null {
  if (!isValidIsoDate(from) || !isValidIsoDate(to)) {
    return CHANGES_DATE_ERROR
  }

  return from > to ? CHANGES_RANGE_ERROR : null
}

/** Local calendar defaults: today as `to`, 30 days earlier as `from`. */
export function changesDateDefaults(
  now: Date = new Date(),
): { from: string; to: string } {
  const toDate = startOfDay(now)

  return {
    from: format(subDays(toDate, CHANGES_DEFAULT_RANGE_DAYS), 'yyyy-MM-dd'),
    to: format(toDate, 'yyyy-MM-dd'),
  }
}

export function emptyChangesSearch(now: Date = new Date()): ChangesSearch {
  const range = changesDateDefaults(now)

  return {
    tab: 'stations',
    from: range.from,
    to: range.to,
    page: 1,
    eventType: CHANGES_EVENT_TYPE_ALL,
    siteKey: '',
  }
}

/**
 * Parse the `/changes` query string into canonical state. Malformed or
 * unknown values fall back to its defaults and are reported in `invalidKeys`
 * so the page can rewrite the URL once with replace.
 */
export function parseChangesSearch(search: string): ParsedChangesSearch {
  const params = new URLSearchParams(normalizeSearch(search))
  const defaults = emptyChangesSearch()
  const invalid = new Set<string>()
  const value: ChangesSearch = { ...defaults }

  if (params.has('tab')) {
    const raw = params.get('tab') ?? ''
    if (isAllowed(CHANGES_TABS, raw)) {
      value.tab = raw as ChangesTab
    } else {
      invalid.add('tab')
      value.tab = 'stations'
    }
  }

  if (params.has('from')) {
    const raw = (params.get('from') ?? '').trim()
    if (isValidIsoDate(raw)) {
      value.from = raw
    } else {
      invalid.add('from')
      value.from = defaults.from
    }
  }

  if (params.has('to')) {
    const raw = (params.get('to') ?? '').trim()
    if (isValidIsoDate(raw)) {
      value.to = raw
    } else {
      invalid.add('to')
      value.to = defaults.to
    }
  }

  if (value.from > value.to) {
    invalid.add('from')
    invalid.add('to')
    value.from = defaults.from
    value.to = defaults.to
  }

  if (params.has('page')) {
    const raw = (params.get('page') ?? '').trim()
    if (/^\d+$/.test(raw)) {
      const parsed = Number(raw)
      if (Number.isSafeInteger(parsed) && parsed >= 1) {
        value.page = parsed
      } else {
        invalid.add('page')
      }
    } else {
      invalid.add('page')
    }
  }

  if (params.has('eventType')) {
    const raw = params.get('eventType') ?? ''
    if (
      raw === CHANGES_EVENT_TYPE_ALL ||
      isAllowed(CHANGES_EVENT_TYPES, raw)
    ) {
      value.eventType = raw
    } else {
      invalid.add('eventType')
      value.eventType = CHANGES_EVENT_TYPE_ALL
    }
  }

  if (params.has('siteKey')) {
    const raw = (params.get('siteKey') ?? '').trim()
    if (raw && isValidBtsSiteKey(raw)) {
      value.siteKey = raw
    } else {
      invalid.add('siteKey')
      value.siteKey = ''
    }
  }

  return {
    value,
    invalidKeys: CHANGES_SEARCH_PARAM_KEYS.filter((key) => invalid.has(key)),
  }
}

/**
 * Serialize canonical `/changes` state, omitting defaults, empty values, and
 * malformed values so the URL always parses back to the same state.
 */
export function buildChangesSearch(value: ChangesSearch): URLSearchParams {
  const params = new URLSearchParams()

  if (value.tab === 'bts') {
    params.set('tab', 'bts')
  }

  const defaults = changesDateDefaults()
  if (
    isValidIsoDate(value.from) &&
    isValidIsoDate(value.to) &&
    value.from <= value.to
  ) {
    if (value.from !== defaults.from) {
      params.set('from', value.from)
    }
    if (value.to !== defaults.to) {
      params.set('to', value.to)
    }
  }

  if (
    Number.isSafeInteger(value.page) &&
    value.page >= 2
  ) {
    params.set('page', String(value.page))
  }

  if (
    value.eventType !== CHANGES_EVENT_TYPE_ALL &&
    isAllowed(CHANGES_EVENT_TYPES, value.eventType)
  ) {
    params.set('eventType', value.eventType)
  }

  const siteKey = value.siteKey.trim()
  if (isValidBtsSiteKey(siteKey)) {
    params.set('siteKey', siteKey)
  }

  return params
}
