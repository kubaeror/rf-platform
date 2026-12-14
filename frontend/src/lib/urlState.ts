import { useCallback } from 'react'
import { useSearchParams } from 'react-router-dom'

import { normalizeAsOf } from '@/features/time/date'

export type SearchParamValue = string | number | boolean | null | undefined

export interface IntRangeOptions {
  min: number
  max: number
  fallback: number
}

/**
 * Read a query parameter that must be one of the allowed enum values. Missing
 * or unknown values (including wrong case) fall back without throwing.
 */
export function parseEnumParam<T extends string>(
  params: URLSearchParams,
  key: string,
  allowed: readonly T[],
  fallback: T,
): T {
  const raw = params.get(key)
  if (raw === null) {
    return fallback
  }

  return (allowed as readonly string[]).includes(raw) ? (raw as T) : fallback
}

/**
 * Read a bounded integer query parameter. Non-integers, unsafe numbers, and
 * out-of-range values are rejected in favour of the fallback.
 */
export function parseIntRange(
  params: URLSearchParams,
  key: string,
  { min, max, fallback }: IntRangeOptions,
): number {
  const raw = params.get(key)
  if (raw === null) {
    return fallback
  }

  const normalized = raw.trim()
  if (!/^[+-]?\d+$/.test(normalized)) {
    return fallback
  }

  const parsed = Number(normalized)
  if (!Number.isSafeInteger(parsed) || parsed < min || parsed > max) {
    return fallback
  }

  return parsed
}

/**
 * Read and normalize the historical `as_of` query parameter. Invalid input is
 * dropped (null) and out-of-range dates clamp to the supported range.
 */
export function parseAsOfParam(
  params: URLSearchParams,
  key = 'as_of',
): string | null {
  return normalizeAsOf(params.get(key))
}

function isDefaultValue(
  key: string,
  serialized: string,
  defaults: Record<string, SearchParamValue>,
): boolean {
  if (!Object.prototype.hasOwnProperty.call(defaults, key)) {
    return false
  }

  const fallback = defaults[key]
  if (fallback === null || fallback === undefined) {
    return false
  }

  return String(fallback) === serialized
}

/**
 * Build query parameters from state, omitting null/undefined/empty entries and
 * values equal to their defaults. Existing query parameters supplied by other
 * features are never dropped because callers only pass the keys they own.
 */
export function buildSearchParams(
  entries: Record<string, SearchParamValue>,
  defaults: Record<string, SearchParamValue> = {},
): URLSearchParams {
  const params = new URLSearchParams()

  for (const [key, value] of Object.entries(entries)) {
    if (value === null || value === undefined) {
      continue
    }

    if (typeof value === 'number' && !Number.isFinite(value)) {
      continue
    }

    const serialized = String(value)
    if (serialized === '' || isDefaultValue(key, serialized, defaults)) {
      continue
    }

    params.set(key, serialized)
  }

  return params
}

/**
 * Return a callback that mutates a copy of the current search params and
 * writes it with replace navigation, so filter/page changes do not pollute
 * browser history (or trigger pushState into the back stack).
 */
export function useReplaceSearchParams(): (
  mutate: (params: URLSearchParams) => void,
) => void {
  const [, setSearchParams] = useSearchParams()

  return useCallback(
    (mutate: (params: URLSearchParams) => void) => {
      setSearchParams(
        (current) => {
          const next = new URLSearchParams(current)
          mutate(next)
          return next
        },
        { replace: true },
      )
    },
    [setSearchParams],
  )
}
