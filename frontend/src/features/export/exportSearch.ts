/**
 * URL-owned state for the `/export` data dump page.
 *
 * Supported top-level query parameters are `resource`, `format`, and `limit`;
 * every other parameter is a simple resource filter stored in `params`.
 * Parsing trims values, drops malformed format/limit values and blank filters,
 * and reports them in `invalidKeys` so the page can replace the URL once.
 * Serialization keeps a canonical key order: resource, format, limit, then
 * alphabetically sorted filters.
 */
import { isDatasetFormat, type DatasetFormat } from './datasetRows'

export const EXPORT_LIMIT_MIN = 1
export const EXPORT_LIMIT_MAX = 5000
export const EXPORT_LIMIT_DEFAULT = 1000

export interface ExportSearchState {
  resource?: string
  format?: DatasetFormat
  limit?: number
  params: Record<string, string>
}

export interface ParsedExportSearch {
  value: ExportSearchState
  invalidKeys: string[]
}

function normalizeSearch(search: string): string {
  return search.startsWith('?') ? search.slice(1) : search
}

export function emptyExportSearch(): ExportSearchState {
  return { params: {} }
}

function parseLimit(raw: string): number | null {
  const value = raw.trim()
  if (!/^\d+$/.test(value)) {
    return null
  }
  const parsed = Number(value)
  if (
    !Number.isInteger(parsed) ||
    parsed < EXPORT_LIMIT_MIN ||
    parsed > EXPORT_LIMIT_MAX
  ) {
    return null
  }
  return parsed
}

export function parseExportSearch(search: string): ParsedExportSearch {
  const urlParams = new URLSearchParams(normalizeSearch(search))
  const value: ExportSearchState = { params: {} }
  const invalid = new Set<string>()
  const seen = new Set<string>()

  for (const [key, raw] of urlParams.entries()) {
    if (seen.has(key)) {
      continue
    }
    seen.add(key)

    if (key === 'resource') {
      const resource = raw.trim()
      if (resource) {
        value.resource = resource
      } else {
        invalid.add(key)
      }
      continue
    }

    if (key === 'format') {
      const format = raw.trim()
      if (isDatasetFormat(format)) {
        value.format = format
      } else {
        invalid.add(key)
      }
      continue
    }

    if (key === 'limit') {
      const limit = parseLimit(raw)
      if (limit !== null) {
        value.limit = limit
      } else {
        invalid.add(key)
      }
      continue
    }

    const paramValue = raw.trim()
    if (paramValue) {
      value.params[key] = paramValue
    } else {
      invalid.add(key)
    }
  }

  return {
    value,
    invalidKeys: Array.from(invalid).sort(),
  }
}

export function buildExportSearch(state: ExportSearchState): URLSearchParams {
  const params = new URLSearchParams()

  const resource = state.resource?.trim()
  if (resource) {
    params.set('resource', resource)
  }
  if (state.format && isDatasetFormat(state.format)) {
    params.set('format', state.format)
  }
  if (
    typeof state.limit === 'number' &&
    Number.isInteger(state.limit) &&
    state.limit >= EXPORT_LIMIT_MIN &&
    state.limit <= EXPORT_LIMIT_MAX
  ) {
    params.set('limit', String(state.limit))
  }

  for (const key of Object.keys(state.params).sort()) {
    const value = state.params[key]?.trim()
    if (!value) {
      continue
    }
    params.set(key, value)
  }

  return params
}

/** Drop invalid/blank values and return a canonical copy. */
export function normalizeExportSearch(
  state: ExportSearchState,
): ExportSearchState {
  const resource = state.resource?.trim()
  const params: Record<string, string> = {}

  for (const key of Object.keys(state.params).sort()) {
    const value = state.params[key]?.trim()
    if (value) {
      params[key] = value
    }
  }

  return {
    ...(resource ? { resource } : {}),
    ...(state.format && isDatasetFormat(state.format)
      ? { format: state.format }
      : {}),
    ...(typeof state.limit === 'number' &&
    Number.isInteger(state.limit) &&
    state.limit >= EXPORT_LIMIT_MIN &&
    state.limit <= EXPORT_LIMIT_MAX
      ? { limit: state.limit }
      : {}),
    params,
  }
}
