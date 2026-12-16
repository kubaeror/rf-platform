import { useCallback, useEffect, useMemo } from 'react'
import { useLocation, useNavigate } from 'react-router-dom'

import type { SearchParseResult } from './openDataSearch'

export {
  useDebouncedUrlField,
  type DebouncedUrlFieldController,
  type DebouncedUrlFieldOptions,
} from '@/lib/useDebouncedUrlField'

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
