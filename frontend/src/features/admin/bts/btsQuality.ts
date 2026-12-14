import { useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type { BtsQualityResponse } from '@/types/api'

export const BTS_QUALITY_QUERY_KEY = ['admin-bts-quality'] as const

const QUALITY_URI = '/api/v1/admin/bts/quality'

/** The read-only D15 derived-layer quality snapshot. */
export function useBtsQuality() {
  return useQuery<BtsQualityResponse>({
    queryKey: BTS_QUALITY_QUERY_KEY,
    queryFn: ({ signal }) => apiFetch<BtsQualityResponse>(QUALITY_URI, { signal }),
  })
}
