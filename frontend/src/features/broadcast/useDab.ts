import { keepPreviousData, useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type {
  BroadcastDabSummary,
  BroadcastNetworksParams,
  BroadcastNetworksResponse,
  BroadcastSitesParams,
  BroadcastSitesResponse,
} from '@/types/api'

/** DAB+ summary counts and source freshness. */
export function useDabSummary() {
  return useQuery<BroadcastDabSummary>({
    queryKey: ['open-data-dab-summary'],
    queryFn: ({ signal }) =>
      apiFetch<BroadcastDabSummary>('/api/v1/broadcast/dab/summary', {
        signal,
      }),
  })
}

/** Visible DAB+ networks for the network filter. */
export function useDabNetworks(params: BroadcastNetworksParams = {}) {
  return useQuery<BroadcastNetworksResponse>({
    queryKey: ['open-data-dab-networks', params],
    queryFn: ({ signal }) =>
      apiFetch<BroadcastNetworksResponse>('/api/v1/broadcast/dab/networks', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/** Paginated current DAB+ sites with search, voivodeship and network filters. */
export function useDabSites(params: BroadcastSitesParams) {
  return useQuery<BroadcastSitesResponse>({
    queryKey: ['open-data-dab-sites', params],
    queryFn: ({ signal }) =>
      apiFetch<BroadcastSitesResponse>('/api/v1/broadcast/dab/sites', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}
