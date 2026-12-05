import { keepPreviousData, useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type {
  AmateurNetworksParams,
  AmateurNetworksResponse,
  AmateurNodesParams,
  AmateurNodesResponse,
  AmateurReflectorsParams,
  AmateurReflectorsResponse,
  AmateurSummary,
  AmateurTalkgroupsParams,
  AmateurTalkgroupsResponse,
} from '@/types/api'

/** Aggregate counts and per-network/per-mode state for the amateur tab. */
export function useAmateurSummary(country: string) {
  return useQuery<AmateurSummary>({
    queryKey: ['amateur-summary', country],
    queryFn: ({ signal }) =>
      apiFetch<AmateurSummary>('/api/v1/amateur/summary', {
        query: { country },
        signal,
      }),
  })
}

/** The network catalogue, including disabled networks such as DVRef. */
export function useAmateurNetworks(params: AmateurNetworksParams = {}) {
  return useQuery<AmateurNetworksResponse>({
    queryKey: ['amateur-networks', params],
    queryFn: ({ signal }) =>
      apiFetch<AmateurNetworksResponse>('/api/v1/amateur/networks', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/** Paginated BrandMeister talkgroups. */
export function useAmateurTalkgroups(params: AmateurTalkgroupsParams) {
  return useQuery<AmateurTalkgroupsResponse>({
    queryKey: ['amateur-talkgroups', params],
    queryFn: ({ signal }) =>
      apiFetch<AmateurTalkgroupsResponse>('/api/v1/amateur/talkgroups', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/** Paginated PZK/AllStar nodes with network, mode, country and status filters. */
export function useAmateurNodes(params: AmateurNodesParams) {
  return useQuery<AmateurNodesResponse>({
    queryKey: ['amateur-nodes', params],
    queryFn: ({ signal }) =>
      apiFetch<AmateurNodesResponse>('/api/v1/amateur/nodes', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/** Paginated M17 reflectors; DVRef rows never appear while it is disabled. */
export function useAmateurReflectors(params: AmateurReflectorsParams) {
  return useQuery<AmateurReflectorsResponse>({
    queryKey: ['amateur-reflectors', params],
    queryFn: ({ signal }) =>
      apiFetch<AmateurReflectorsResponse>('/api/v1/amateur/reflectors', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}
