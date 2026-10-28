import { keepPreviousData, useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type { Page, ScanItem, ScanParams } from '@/types/api'

/** Channel scan results; disabled until the user submits valid filters. */
export function useScan(params: ScanParams | null) {
  return useQuery({
    queryKey: ['scan', params],
    queryFn: ({ signal }) =>
      apiFetch<Page<ScanItem>>('/api/v1/scan', {
        query: params ?? undefined,
        signal,
      }),
    enabled: params !== null,
    placeholderData: keepPreviousData,
  })
}
