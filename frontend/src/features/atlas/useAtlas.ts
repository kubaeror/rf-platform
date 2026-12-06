import { keepPreviousData, useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type {
  AtlasProbesParams,
  AtlasProbesResponse,
  InfraSourcesResponse,
} from '@/types/api'

/** Status values accepted by `GET /api/infra/v1/probes` in display order. */
export const ATLAS_PROBE_STATUSES = [
  'connected',
  'disconnected',
  'abandoned',
  'never_connected',
  'written_off',
  'all',
] as const

export type AtlasProbeStatus = (typeof ATLAS_PROBE_STATUSES)[number]

/** The list is Poland-only in C13a, matching the worker and MVT scope. */
export const ATLAS_COUNTRY_DEFAULT = 'PL'

/** RIPE Atlas and the pending PeeringDB seed, without any PeeringDB data. */
export function useAtlasSources() {
  return useQuery<InfraSourcesResponse>({
    queryKey: ['infra-sources'],
    queryFn: ({ signal }) =>
      apiFetch<InfraSourcesResponse>('/api/infra/v1/sources', { signal }),
    placeholderData: keepPreviousData,
  })
}

/** Paginated current Atlas probes; the API defaults to connected/PL. */
export function useAtlasProbes(params: AtlasProbesParams) {
  return useQuery<AtlasProbesResponse>({
    queryKey: ['atlas-probes', params],
    queryFn: ({ signal }) =>
      apiFetch<AtlasProbesResponse>('/api/infra/v1/probes', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}
