import { keepPreviousData, useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import { useDebouncedValue } from '@/lib/useDebouncedValue'
import type { SearchResponse } from '@/types/api'

export const SEARCH_DEBOUNCE_MS = 200
export const SEARCH_LIMIT = 5

export function useGlobalSearch(query: string) {
  const normalizedQuery = useDebouncedValue(query.trim(), SEARCH_DEBOUNCE_MS)

  return useQuery<SearchResponse>({
    queryKey: ['search', normalizedQuery],
    queryFn: ({ signal }) =>
      apiFetch<SearchResponse>('/api/v1/search', {
        query: { q: normalizedQuery, limit: SEARCH_LIMIT },
        signal,
      }),
    enabled: normalizedQuery.length >= 2,
    placeholderData: keepPreviousData,
  })
}
