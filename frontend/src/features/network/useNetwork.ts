import { keepPreviousData, useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type {
  CityConnectivityResponse,
  NetworkAnalyticsResponse,
  NetworkBackboneAnalyticsResponse,
  NetworkBandwidthAnalyticsResponse,
  NetworkCityDetail,
  NetworkFacilitySummary,
  NetworkIxpSummary,
  NetworkLandingPointSummary,
  NetworkRouteDetail,
  NetworkRouteSummary,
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

export interface NetworkRoutesParams {
  country?: string
  route_type?: string
  status?: string
  owner?: string
  cross_border?: string
  year?: number
  source?: string
  bbox?: string
  q?: string
  limit?: number
  offset?: number
}

export interface NetworkLandingsParams {
  scope?: string
  country?: string
  external_country?: string
  city_id?: number
  status?: string
  source?: string
  bbox?: string
  q?: string
  limit?: number
  offset?: number
}

export interface NetworkBackboneAnalyticsParams {
  country?: string
  route_type?: string
  status?: string
}

export interface NetworkBandwidthParams {
  country?: string
  city_id?: number
  source?: string
  network_kind?: string
  year?: number
  limit?: number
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

/** Paginated gated route list. */
export function useNetworkRoutes(params: NetworkRoutesParams = {}) {
  return useQuery<Page<NetworkRouteSummary>>({
    queryKey: ['network', 'routes', params],
    queryFn: ({ signal }) =>
      apiFetch<Page<NetworkRouteSummary>>('/api/infra/v1/network/routes', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/** One route detail with segments, landing points and attribution. */
export function useNetworkRoute(id: number | null | undefined) {
  return useQuery<NetworkRouteDetail>({
    queryKey: ['network', 'route', id],
    queryFn: ({ signal }) =>
      apiFetch<NetworkRouteDetail>(`/api/infra/v1/network/routes/${id}`, {
        signal,
      }),
    enabled: typeof id === 'number' && Number.isInteger(id) && id > 0,
  })
}

/** Paginated gated landing point list. */
export function useNetworkLandings(params: NetworkLandingsParams = {}) {
  return useQuery<Page<NetworkLandingPointSummary>>({
    queryKey: ['network', 'landings', params],
    queryFn: ({ signal }) =>
      apiFetch<Page<NetworkLandingPointSummary>>(
        '/api/infra/v1/network/landings',
        { query: params, signal },
      ),
    placeholderData: keepPreviousData,
  })
}

/** Direct route connections for one city. */
export function useCityConnectivity(cityId: number | null | undefined) {
  return useQuery<CityConnectivityResponse>({
    queryKey: ['network', 'city-connectivity', cityId],
    queryFn: ({ signal }) =>
      apiFetch<CityConnectivityResponse>(
        `/api/infra/v1/network/cities/${cityId}/connectivity`,
        { signal },
      ),
    enabled:
      typeof cityId === 'number' && Number.isInteger(cityId) && cityId > 0,
  })
}

/** Backbone route and landing point aggregates. */
export function useNetworkBackboneAnalytics(
  params: NetworkBackboneAnalyticsParams = {},
) {
  return useQuery<NetworkBackboneAnalyticsResponse>({
    queryKey: ['analytics', 'network', 'backbone', params],
    queryFn: ({ signal }) =>
      apiFetch<NetworkBackboneAnalyticsResponse>(
        '/api/v1/analytics/network/backbone',
        { query: params, signal },
      ),
  })
}

/** Declared IXP capacity, country bandwidth and measured performance. */
export function useNetworkBandwidth(params: NetworkBandwidthParams = {}) {
  return useQuery<NetworkBandwidthAnalyticsResponse>({
    queryKey: ['analytics', 'network', 'bandwidth', params],
    queryFn: ({ signal }) =>
      apiFetch<NetworkBandwidthAnalyticsResponse>(
        '/api/v1/analytics/network/bandwidth',
        { query: params, signal },
      ),
    placeholderData: keepPreviousData,
  })
}
