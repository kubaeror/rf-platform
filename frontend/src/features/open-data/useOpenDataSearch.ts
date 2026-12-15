import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useLocation, useNavigate, useNavigationType } from 'react-router-dom'

import { useDebouncedValue } from '@/lib/useDebouncedValue'

import type { SearchParseResult } from './openDataSearch'
import { OPEN_DATA_SEARCH_DEBOUNCE_MS } from './useOpenData'

export interface SectionSearchCodec<T> {
  parse: (search: string) => SearchParseResult<T>
  build: (value: T) => URLSearchParams
}

export interface SectionSearchController<T> {
  value: T
  invalidKeys: string[]
  writeSearch: (next: T, options?: { replace?: boolean }) => void
}

/**
 * Synchronize one Open Data section's canonical state with the router URL.
 * User changes push history entries so back/forward restores filters; malformed
 * or non-canonical URLs are rewritten once with replace so no extra history
 * entry is created.
 */
export function useSectionSearch<T>({
  parse,
  build,
}: SectionSearchCodec<T>): SectionSearchController<T> {
  const location = useLocation()
  const navigate = useNavigate()
  const parsed = useMemo(() => parse(location.search), [location.search, parse])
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
    const current = location.search.startsWith('?')
      ? location.search.slice(1)
      : location.search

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

export interface DebouncedUrlFieldOptions {
  /** Committed value from the URL. */
  urlValue: string
  onCommit: (value: string) => void
  /** Normalize to the canonical URL value; return null to skip invalid input. */
  normalize?: (value: string) => string | null
  delayMs?: number
}

export interface DebouncedUrlFieldController {
  value: string
  onChange: (value: string) => void
  reset: (value?: string) => void
}

/**
 * Local draft for a text/numeric filter backed by the URL. The visible input
 * updates immediately (preserving spaces while typing); URL/API commits are
 * debounced and normalized, and external URL changes (back/forward/clear)
 * replace the draft.
 */
export function useDebouncedUrlField({
  urlValue,
  onCommit,
  normalize = (value) => value.trim(),
  delayMs = OPEN_DATA_SEARCH_DEBOUNCE_MS,
}: DebouncedUrlFieldOptions): DebouncedUrlFieldController {
  const location = useLocation()
  const navigationType = useNavigationType()
  const [draft, setDraft] = useState(urlValue)
  const debounced = useDebouncedValue(draft, delayMs)
  const lastCommittedRef = useRef(urlValue)
  const pendingRef = useRef(false)
  const normalizeRef = useRef(normalize)
  const onCommitRef = useRef(onCommit)
  const lastLocationKeyRef = useRef(location.key)
  const skipLocationResetRef = useRef(false)

  useEffect(() => {
    normalizeRef.current = normalize
    onCommitRef.current = onCommit
  }, [normalize, onCommit])

  useEffect(() => {
    const locationChanged = location.key !== lastLocationKeyRef.current
    lastLocationKeyRef.current = location.key
    const urlChanged = urlValue !== lastCommittedRef.current
    let adoptUrl = urlChanged

    if (!adoptUrl && locationChanged) {
      if (navigationType === 'POP') {
        adoptUrl = true
      } else if (skipLocationResetRef.current) {
        skipLocationResetRef.current = false
      }
      // PUSH/REPLACE navigations from sibling debounced fields or other
      // filters must not cancel this field's pending draft/timer.
    }

    if (adoptUrl) {
      skipLocationResetRef.current = false
      lastCommittedRef.current = urlValue
      pendingRef.current = false
      setDraft(urlValue)
    }
  }, [location.key, navigationType, urlValue])

  useEffect(() => {
    if (!pendingRef.current || debounced !== draft) {
      return
    }

    pendingRef.current = false
    const committed = normalizeRef.current(debounced)
    if (committed === null) {
      return
    }

    lastCommittedRef.current = committed
    if (committed === urlValue) {
      return
    }

    skipLocationResetRef.current = true
    onCommitRef.current(committed)
  }, [debounced, draft, urlValue])

  const onChange = useCallback((next: string) => {
    pendingRef.current = true
    setDraft(next)
  }, [])

  const reset = useCallback((next = '') => {
    pendingRef.current = false
    skipLocationResetRef.current = false
    lastCommittedRef.current = next
    setDraft(next)
  }, [])

  return { value: draft, onChange, reset }
}
