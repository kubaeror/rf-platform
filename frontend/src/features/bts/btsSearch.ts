import {
  BTS_ALL,
  BTS_NETWORK_TYPES,
  BTS_OPERATORS,
  BTS_SOURCES,
  BTS_STATUSES,
} from './bts'

/** Canonical query parameter order for the BTS catalog URL. */
export const BTS_SEARCH_PARAM_KEYS = [
  'q',
  'source',
  'operator',
  'network',
  'status',
  'page',
  'site',
] as const

export interface BtsSearch {
  q: string
  source: string
  operator: string
  /** API filter `network_type`, stored as `network` in the URL/state. */
  network: string
  status: string
  /** 1-based page number; API offset is `(page - 1) * limit`. */
  page: number
  /** Current-only detail deep link; independent of the list filters. */
  site: string | null
}

export interface ParsedBtsSearch {
  value: BtsSearch
  invalidKeys: string[]
}

export function emptyBtsSearch(): BtsSearch {
  return {
    q: '',
    source: BTS_ALL,
    operator: BTS_ALL,
    network: BTS_ALL,
    status: BTS_ALL,
    page: 1,
    site: null,
  }
}

function isAllowed(
  allowed: readonly string[],
  value: string,
): boolean {
  return allowed.includes(value)
}

function parseEnumParam(
  params: URLSearchParams,
  key: string,
  allowed: readonly string[],
  invalid: Set<string>,
): string {
  if (!params.has(key)) {
    return BTS_ALL
  }

  const raw = params.get(key) ?? ''
  if (raw === BTS_ALL || isAllowed(allowed, raw)) {
    return raw
  }

  invalid.add(key)
  return BTS_ALL
}

/**
 * Parse the BTS catalog query string into canonical state. Malformed or
 * unknown values fall back to their defaults and are reported in
 * `invalidKeys` so the page can rewrite the URL once with the canonical form.
 */
export function parseBtsSearch(search: string): ParsedBtsSearch {
  const normalized = search.startsWith('?') ? search.slice(1) : search
  const params = new URLSearchParams(normalized)
  const value = emptyBtsSearch()
  const invalid = new Set<string>()

  if (params.has('q')) {
    const q = (params.get('q') ?? '').trim()
    if (q) {
      value.q = q
    } else {
      invalid.add('q')
    }
  }

  value.source = parseEnumParam(params, 'source', BTS_SOURCES, invalid)
  value.operator = parseEnumParam(params, 'operator', BTS_OPERATORS, invalid)
  value.network = parseEnumParam(params, 'network', BTS_NETWORK_TYPES, invalid)
  value.status = parseEnumParam(params, 'status', BTS_STATUSES, invalid)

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

  if (params.has('site')) {
    const site = (params.get('site') ?? '').trim()
    if (site) {
      value.site = site
    } else {
      invalid.add('site')
    }
  }

  return {
    value,
    invalidKeys: BTS_SEARCH_PARAM_KEYS.filter((key) => invalid.has(key)),
  }
}

/**
 * Serialize canonical BTS catalog state, omitting defaults, empty values, and
 * malformed values so the URL always parses back to the same state.
 */
export function buildBtsSearch(value: BtsSearch): URLSearchParams {
  const params = new URLSearchParams()

  const q = value.q.trim()
  if (q) {
    params.set('q', q)
  }

  if (value.source !== BTS_ALL && isAllowed(BTS_SOURCES, value.source)) {
    params.set('source', value.source)
  }

  if (value.operator !== BTS_ALL && isAllowed(BTS_OPERATORS, value.operator)) {
    params.set('operator', value.operator)
  }

  if (value.network !== BTS_ALL && isAllowed(BTS_NETWORK_TYPES, value.network)) {
    params.set('network', value.network)
  }

  if (value.status !== BTS_ALL && isAllowed(BTS_STATUSES, value.status)) {
    params.set('status', value.status)
  }

  if (
    Number.isSafeInteger(value.page) &&
    value.page >= 2
  ) {
    params.set('page', String(value.page))
  }

  const site = value.site?.trim()
  if (site) {
    params.set('site', site)
  }

  return params
}
