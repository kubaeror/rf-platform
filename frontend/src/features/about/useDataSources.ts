import { useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type { DataSourcesResponse } from '@/types/api'

export const DATA_SOURCES_QUERY_KEY = ['data-sources'] as const

/** Public (authenticated) source catalog for the About page. */
export function useDataSources() {
  return useQuery<DataSourcesResponse>({
    queryKey: DATA_SOURCES_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<DataSourcesResponse>('/api/v1/data-sources', { signal }),
  })
}
