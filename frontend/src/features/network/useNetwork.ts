import { keepPreviousData, useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type {
  NetworkAnalyticsResponse,
  NetworkCityDetail,
  NetworkFacilitySummary,
  NetworkIxpSummary,
  NetworkSourcesResponse,
  Page,
} from '@/types/api'

/** Fixed page size shared by the network city, facility and IXP lists. */
export const NETWORK_PAGE_SIZE = 50

export interface NetworkCitiesParams {
  country?: string
  q?: string
  operator?: string
  traffic_class?: string
  limit?: number
  offset?: number
}

export interface NetworkFacilitiesParams {
  country?: string
  city_id?: number
  operator?: string
  type?: string
  status?: string
  source?: string
  q?: string
  limit?: number
  offset?: number
}

export interface NetworkIxpsParams {
  country?: string
  city_id?: number
  operator?: string
  status?: string
  source?: string
  q?: string
  limit?: number
  offset?: number
}

export interface NetworkAnalyticsParams {
  country?: string
}

/** Network data sources and licence status from `/api/infra/v1/network/sources`. */
export function useNetworkSources() {
  return useQuery<NetworkSourcesResponse>({
    queryKey: ['network', 'sources'],
    queryFn: ({ signal }) =>
      apiFetch<NetworkSourcesResponse>('/api/infra/v1/network/sources', {
        signal,
      }),
  })
}

/** Paginated gated city list. */
export function useNetworkCities(params: NetworkCitiesParams = {}) {
  return useQuery<Page<import('@/types/api').NetworkCitySummary>>({
    queryKey: ['network', 'cities', params],
    queryFn: ({ signal }) =>
      apiFetch<Page<import('@/types/api').NetworkCitySummary>>(
        '/api/infra/v1/network/cities',
        { query: params, signal },
      ),
    placeholderData: keepPreviousData,
  })
}

/** One city detail with boundaries, facilities, IXPs and operators. */
export function useNetworkCity(id: number | null | undefined) {
  return useQuery<NetworkCityDetail>({
    queryKey: ['network', 'city', id],
    queryFn: ({ signal }) =>
      apiFetch<NetworkCityDetail>(`/api/infra/v1/network/cities/${id}`, {
        signal,
      }),
    enabled: typeof id === 'number' && Number.isInteger(id) && id > 0,
  })
}

/** Paginated gated facility list. */
export function useNetworkFacilities(params: NetworkFacilitiesParams = {}) {
  return useQuery<Page<NetworkFacilitySummary>>({
    queryKey: ['network', 'facilities', params],
    queryFn: ({ signal }) =>
      apiFetch<Page<NetworkFacilitySummary>>(
        '/api/infra/v1/network/facilities',
        { query: params, signal },
      ),
    placeholderData: keepPreviousData,
  })
}

/** Paginated gated IXP list. */
export function useNetworkIxps(params: NetworkIxpsParams = {}) {
  return useQuery<Page<NetworkIxpSummary>>({
    queryKey: ['network', 'ixps', params],
    queryFn: ({ signal }) =>
      apiFetch<Page<NetworkIxpSummary>>('/api/infra/v1/network/ixps', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/** Network analytics KPI/country/city/traffic/source aggregates. */
export function useNetworkAnalytics(params: NetworkAnalyticsParams = {}) {
  return useQuery<NetworkAnalyticsResponse>({
    queryKey: ['analytics', 'network', params],
    queryFn: ({ signal }) =>
      apiFetch<NetworkAnalyticsResponse>('/api/v1/analytics/network', {
        query: params,
        signal,
      }),
  })
}
