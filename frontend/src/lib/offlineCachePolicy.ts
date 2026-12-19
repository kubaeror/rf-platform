export interface OfflineCachePolicy {
  maxAgeMs: number
}

const HOUR_MS = 60 * 60 * 1000
const DAY_MS = 24 * HOUR_MS
const WEEK_MS = 7 * DAY_MS

/**
 * Paths whose responses must never enter the app-level offline cache. They
 * contain account/session state, administrative data, personal alerts, search
 * queries, exports, or binary map tiles.
 */
const EXCLUDED_PREFIXES = [
  '/api/v1/auth',
  '/api/v1/me',
  '/api/v1/watchdogs',
  '/api/v1/push',
  '/api/v1/admin',
  '/api/v1/events',
  '/api/v1/feeds',
  '/api/v1/search',
  '/api/v1/export',
  '/api/v1/map/tiles',
] as const

function isExcluded(path: string): boolean {
  return EXCLUDED_PREFIXES.some((prefix) => path.startsWith(prefix))
}

function stripTrailingSlash(path: string): string {
  return path.length > 1 && path.endsWith('/') ? path.slice(0, -1) : path
}

function hasPathPrefix(path: string, prefix: string): boolean {
  return path === prefix || path.startsWith(`${prefix}/`)
}

function matchesOpenDataPrefix(path: string, prefix: string): boolean {
  return path === prefix || path.startsWith(`${prefix}/`)
}

/**
 * Returns the offline cache policy for an API path, or `null` when the path
 * is not on the allowlist. The policy is path-based; callers must also restrict
 * it to `GET` requests (mutations never read or write the cache).
 *
 * The API sends `Cache-Control: no-store` on JSON responses. This app-level
 * cache intentionally ignores that header only for the safe reference/open
 * data GETs listed here; it is not a general HTTP cache.
 */
export function cachePolicyForApiPath(path: string): OfflineCachePolicy | null {
  if (typeof path !== 'string') {
    return null
  }

  // Callers pass a path, but tolerate an accidental query string defensively.
  const queryIndex = path.indexOf('?')
  const rawPath = queryIndex === -1 ? path : path.slice(0, queryIndex)
  if (!rawPath.startsWith('/api/')) {
    return null
  }
  if (rawPath.includes('..')) {
    return null
  }

  const normalized = stripTrailingSlash(rawPath)
  if (isExcluded(normalized)) {
    return null
  }

  // Stations: list, detail, history, nearby, and diff.
  if (normalized === '/api/v1/stations') {
    return { maxAgeMs: WEEK_MS }
  }
  if (normalized === '/api/v1/stations/diff') {
    return { maxAgeMs: DAY_MS }
  }
  const stationMatch =
    /^\/api\/v1\/stations\/([^/]+)(?:\/(history|nearby))?$/.exec(normalized)
  if (stationMatch) {
    const id = stationMatch[1]
    const subresource = stationMatch[2]
    if (!id || id === '.' || id === '..') {
      return null
    }
    if (id === 'diff') {
      return subresource ? null : { maxAgeMs: DAY_MS }
    }
    if (!subresource || subresource === 'history') {
      return { maxAgeMs: WEEK_MS }
    }
    if (subresource === 'nearby') {
      return { maxAgeMs: DAY_MS }
    }
    return null
  }

  // BTS: list, detail, events.
  if (normalized === '/api/v1/bts') {
    return { maxAgeMs: WEEK_MS }
  }
  if (normalized === '/api/v1/bts/events') {
    return { maxAgeMs: DAY_MS }
  }
  if (/^\/api\/v1\/bts\/[^/]+$/.test(normalized)) {
    return { maxAgeMs: WEEK_MS }
  }

  // Live data (online always fresh; 24h max age for offline fallback).
  if (normalized === '/api/v1/live/summary') {
    return { maxAgeMs: DAY_MS }
  }
  if (
    /^\/api\/v1\/live\/(?:repeaters|sondes|aprs|mesh-nodes|web-sdrs)(?:\/[^/]+)?$/.test(
      normalized,
    )
  ) {
    return { maxAgeMs: DAY_MS }
  }

  // Propagation.
  if (
    normalized.startsWith('/api/v1/propagation/') &&
    normalized.length > '/api/v1/propagation/'.length
  ) {
    return { maxAgeMs: 6 * HOUR_MS }
  }

  // Analytics coverage and derived BTS analytics.
  if (hasPathPrefix(normalized, '/api/v1/analytics/coverage')) {
    return { maxAgeMs: DAY_MS }
  }
  if (normalized === '/api/v1/analytics/bts') {
    return { maxAgeMs: DAY_MS }
  }

  // Open/reference data.
  if (/^\/api\/v1\/external-[^/]+(?:\/.*)?$/.test(normalized)) {
    return { maxAgeMs: WEEK_MS }
  }
  if (
    matchesOpenDataPrefix(normalized, '/api/v1/equipment') ||
    matchesOpenDataPrefix(normalized, '/api/v1/numbering-plans') ||
    matchesOpenDataPrefix(normalized, '/api/v1/satellites') ||
    matchesOpenDataPrefix(normalized, '/api/v1/lorawan') ||
    normalized === '/api/v1/data-sources'
  ) {
    return { maxAgeMs: WEEK_MS }
  }
  for (const prefix of [
    '/api/v1/environment',
    '/api/v1/broadcast',
    '/api/v1/amateur',
    '/api/v1/maritime',
    '/api/infra/v1',
  ]) {
    if (
      normalized.startsWith(`${prefix}/`) &&
      normalized.length > prefix.length + 1
    ) {
      return { maxAgeMs: WEEK_MS }
    }
  }

  return null
}
