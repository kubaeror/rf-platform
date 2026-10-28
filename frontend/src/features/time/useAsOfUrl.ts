import { useEffect, useRef } from 'react'

import { useUiStore } from '@/stores/ui'

import { normalizeAsOf } from './date'

export const AS_OF_PARAM = 'as_of'

function readAsOfFromLocation(): string | null {
  if (typeof window === 'undefined') {
    return null
  }

  const value = new URLSearchParams(window.location.search).get(AS_OF_PARAM)

  return normalizeAsOf(value)
}

function writeAsOfToLocation(asOf: string | null): void {
  if (typeof window === 'undefined') {
    return
  }

  const url = new URL(window.location.href)

  if (asOf) {
    url.searchParams.set(AS_OF_PARAM, asOf)
  } else {
    url.searchParams.delete(AS_OF_PARAM)
  }

  window.history.replaceState(
    window.history.state,
    '',
    `${url.pathname}${url.search}${url.hash}`,
  )
}

/**
 * Keep the `as_of` query parameter and the Zustand store in sync without a
 * router navigation. The URL is the entry point; store changes are written
 * back with `history.replaceState` so the back button is not polluted.
 */
export function useAsOfUrl(): [string | null, (asOf: string | null) => void] {
  const asOf = useUiStore((state) => state.asOf)
  const setAsOf = useUiStore((state) => state.setAsOf)

  // The URL value that the store has not caught up with yet. While a URL sync
  // is pending, the stale store value must not be written back to the URL.
  const pendingUrlValue = useRef<string | null | undefined>(undefined)

  useEffect(() => {
    const syncFromUrl = () => {
      const next = readAsOfFromLocation()

      // If the store already matches, no re-render will clear the pending
      // value below, so clear it now. Otherwise the next store change would be
      // mistaken for a stale value and never written to the URL.
      if (useUiStore.getState().asOf === next) {
        pendingUrlValue.current = undefined
        writeAsOfToLocation(next)
        return
      }

      pendingUrlValue.current = next
      setAsOf(next)
    }

    syncFromUrl()
    window.addEventListener('popstate', syncFromUrl)

    return () => {
      window.removeEventListener('popstate', syncFromUrl)
    }
  }, [setAsOf])

  useEffect(() => {
    if (pendingUrlValue.current !== undefined) {
      if (asOf !== pendingUrlValue.current) {
        return
      }

      pendingUrlValue.current = undefined
    }

    writeAsOfToLocation(asOf)
  }, [asOf])

  return [asOf, setAsOf]
}
