import { useCallback, useEffect, useRef, useState } from 'react'
import { useLocation, useNavigationType } from 'react-router-dom'

import { useDebouncedValue } from './useDebouncedValue'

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
 * replace the draft. Sibling PUSH/REPLACE navigations that leave this field's
 * URL value unchanged keep the pending draft and timer; POP navigations always
 * adopt the URL value.
 */
export function useDebouncedUrlField({
  urlValue,
  onCommit,
  normalize = (value) => value.trim(),
  delayMs = 250,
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
