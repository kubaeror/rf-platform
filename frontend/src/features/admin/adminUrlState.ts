import { useCallback, useEffect, useMemo, useRef } from 'react'
import { useLocation, useNavigate } from 'react-router-dom'

import {
  useDebouncedUrlField,
  type DebouncedUrlFieldController,
  type DebouncedUrlFieldOptions,
} from '@/lib/useDebouncedUrlField'

export interface AdminSearchParseResult<T> {
  value: T
  invalidKeys: string[]
}

export interface AdminSearchCodec<T> {
  parse: (search: string) => AdminSearchParseResult<T>
  build: (value: T) => URLSearchParams
}

export interface AdminSearchController<T> {
  value: T
  invalidKeys: string[]
  writeSearch: (next: T, options?: { replace?: boolean }) => void
}

export function normalizeAdminSearch(search: string): string {
  return search.startsWith('?') ? search.slice(1) : search
}

/**
 * Read an enum-like query parameter, falling back to `fallback` and recording
 * the key as invalid when the supplied value is unknown.
 */
export function readEnumParam<T extends string>(
  params: URLSearchParams,
  key: string,
  allowed: readonly T[],
  fallback: T,
  invalid: Set<string>,
): T {
  if (!params.has(key)) {
    return fallback
  }

  const raw = params.get(key) ?? ''
  if ((allowed as readonly string[]).includes(raw)) {
    return raw as T
  }

  invalid.add(key)
  return fallback
}

/** Read a positive 1-based page number, recording malformed values. */
export function readPageParam(
  params: URLSearchParams,
  invalid: Set<string>,
  key = 'page',
): number {
  if (!params.has(key)) {
    return 1
  }

  const raw = (params.get(key) ?? '').trim()
  if (/^\d+$/.test(raw)) {
    const parsed = Number(raw)
    if (Number.isSafeInteger(parsed) && parsed >= 1) {
      return parsed
    }
  }

  invalid.add(key)
  return 1
}

/** Last 1-based page for a positive total; falls back to page 1. */
export function lastPageForTotal(total: number, pageSize: number): number {
  if (
    !Number.isFinite(total) ||
    total <= 0 ||
    !Number.isFinite(pageSize) ||
    pageSize <= 0
  ) {
    return 1
  }

  return Math.max(1, Math.ceil(total / pageSize))
}

export interface OutOfRangePageRecoveryOptions {
  page: number
  pageSize: number
  total: number
  itemCount: number
  isError?: boolean
  onRecover: (page: number) => void
}

/**
 * Replace an out-of-range URL page with the last valid page once successful
 * data reports a positive total. Valid empty results (total 0) and inconsistent
 * data already on the last page are left untouched so recovery cannot loop.
 * Returns true while a replacement is pending so pages can keep their loading
 * state instead of flashing an empty state that hides pagination.
 */
export function useOutOfRangePageRecovery({
  page,
  pageSize,
  total,
  itemCount,
  isError = false,
  onRecover,
}: OutOfRangePageRecoveryOptions): boolean {
  const lastPage = lastPageForTotal(total, pageSize)
  const needsRecovery =
    !isError &&
    total > 0 &&
    (page > lastPage || (itemCount === 0 && page !== lastPage))
  const onRecoverRef = useRef(onRecover)
  const attemptedRef = useRef<{ page: number; target: number } | null>(null)

  useEffect(() => {
    onRecoverRef.current = onRecover
  })

  useEffect(() => {
    if (!needsRecovery) {
      const attempted = attemptedRef.current
      if (attempted && attempted.page !== page) {
        attemptedRef.current = null
      }
      return
    }

    const attempted = attemptedRef.current
    if (
      attempted &&
      attempted.page === page &&
      attempted.target === lastPage
    ) {
      return
    }

    attemptedRef.current = { page, target: lastPage }
    onRecoverRef.current(lastPage)
  }, [lastPage, needsRecovery, page])

  return needsRecovery
}

/** Read a trimmed text query parameter, dropping blank values. */
export function readTextParam(
  params: URLSearchParams,
  key: string,
  invalid: Set<string>,
): string {
  if (!params.has(key)) {
    return ''
  }

  const value = (params.get(key) ?? '').trim()
  if (!value) {
    invalid.add(key)
  }

  return value
}

export type BooleanFilter = 'ALL' | 'true' | 'false'

export function readBooleanFilterParam(
  params: URLSearchParams,
  key: string,
  invalid: Set<string>,
): BooleanFilter {
  if (!params.has(key)) {
    return 'ALL'
  }

  const raw = params.get(key) ?? ''
  if (raw === 'true' || raw === 'false') {
    return raw
  }

  invalid.add(key)
  return 'ALL'
}

/**
 * Synchronize one admin list's canonical state with the router URL. User
 * changes push history entries so back/forward restores filters; malformed or
 * non-canonical URLs are rewritten once with replace so no extra history entry
 * is created.
 */
export function useAdminSearchState<T>({
  parse,
  build,
}: AdminSearchCodec<T>): AdminSearchController<T> {
  const location = useLocation()
  const navigate = useNavigate()
  const parsed = useMemo(
    () => parse(location.search),
    [location.search, parse],
  )
  const value = parsed.value

  const writeSearch = useCallback(
    (next: T, options: { replace?: boolean } = {}) => {
      const search = build(next).toString()
      navigate(
        {
          pathname: location.pathname,
          search: search ? `?${search}` : '',
          hash: location.hash,
        },
        { replace: options.replace ?? false },
      )
    },
    [build, location.hash, location.pathname, navigate],
  )

  useEffect(() => {
    const canonical = build(value).toString()
    const current = normalizeAdminSearch(location.search)

    if (canonical === current && parsed.invalidKeys.length === 0) {
      return
    }

    navigate(
      {
        pathname: location.pathname,
        search: canonical ? `?${canonical}` : '',
        hash: location.hash,
      },
      { replace: true },
    )
  }, [
    build,
    location.hash,
    location.pathname,
    location.search,
    navigate,
    parsed.invalidKeys,
    value,
  ])

  return {
    value,
    invalidKeys: parsed.invalidKeys,
    writeSearch,
  }
}

export type DebouncedAdminFieldOptions = DebouncedUrlFieldOptions
export type DebouncedAdminFieldController = DebouncedUrlFieldController

/**
 * Local draft for an admin or catalog text filter backed by the URL. Delegates
 * to the shared URL-field hook so sibling PUSH/REPLACE navigations keep a
 * pending draft/timer while Back/forward and external URL changes adopt the
 * URL value.
 */
export function useDebouncedAdminField(
  options: DebouncedAdminFieldOptions,
): DebouncedAdminFieldController {
  return useDebouncedUrlField(options)
}
