import {
  keepPreviousData,
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'

import { useWatchdogs } from '@/features/watchdogs/useWatchdogs'
import { apiFetch, type ApiError } from '@/lib/api'
import type {
  CityConnectivityResponse,
  CreateNetworkWatchlistRequest,
  NetworkAnalyticsResponse,
  NetworkAsnDetail,
  NetworkAsnSummary,
  NetworkBackboneAnalyticsResponse,
  NetworkBandwidthAnalyticsResponse,
  NetworkChangeEventPage,
  NetworkCityDetail,
  NetworkCoverageAnalyticsResponse,
  NetworkCoveragePackSummary,
  NetworkCoverageUnitSummary,
  NetworkFacilityDetail,
  NetworkFacilitySummary,
  NetworkIxpTrafficResponse,
  NetworkIxpSummary,
  NetworkLandingPointSummary,
  NetworkOutageEventSummary,
  NetworkOutagesAnalyticsResponse,
  NetworkPathSearchResponse,
  NetworkPeeringEdgeSummary,
  NetworkPrefixSummary,
  NetworkResilienceResponse,
  NetworkRouteDetail,
  NetworkRouteSummary,
  NetworkRoutingAnalyticsResponse,
  NetworkRoutingPage,
  NetworkSourcesResponse,
  NetworkTrendsResponse,
  NetworkWatchlistItem,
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

export interface NetworkAsnsParams {
  country?: string
  q?: string
  has_ixp?: boolean
  has_prefix?: boolean
  relationship?: string
  limit?: number
  offset?: number
}

export interface NetworkPrefixesParams {
  prefix?: string
  origin_asn?: number
  country?: string
  rpki_status?: string
  limit?: number
  offset?: number
}

export interface NetworkPeeringParams {
  asn?: number
  relationship?: string
  limit?: number
  offset?: number
}

export interface NetworkRoutingAnalyticsParams {
  country?: string
}

export interface NetworkOutagesParams {
  country?: string
  asn?: number
  scope?: string
  from?: string
  to?: string
  limit?: number
  offset?: number
}

export interface NetworkOutageAnalyticsParams {
  country?: string
  from?: string
  to?: string
}

export interface NetworkIxpTrafficParams {
  ixp_id?: number
  from?: string
  to?: string
  limit?: number
}

export interface NetworkCoverageParams {
  country?: string
  technology?: string
  metric?: string
  level?: string
  geography_type?: string
  source?: string
  period_date?: string
  limit?: number
  offset?: number
}

export interface NetworkCoverageAnalyticsParams {
  country?: string
  technology?: string
}

export interface NetworkChangesParams {
  entity_type?: string
  entity_key?: string
  from?: string
  to?: string
  limit?: number
  offset?: number
}

export interface NetworkTrendsParams {
  metric?: string
  entity_type?: string
  entity_key?: string
  from?: string
  to?: string
}

export const NETWORK_WATCHLIST_QUERY_KEY = ['network', 'watchlist'] as const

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

/** One gated facility detail with energy/context rows and attributions. */
export function useNetworkFacility(id: number | null | undefined) {
  return useQuery<NetworkFacilityDetail>({
    queryKey: ['network', 'facility', id],
    queryFn: ({ signal }) =>
      apiFetch<NetworkFacilityDetail>(
        `/api/infra/v1/network/facilities/${id}`,
        { signal },
      ),
    enabled: typeof id === 'number' && Number.isInteger(id) && id > 0,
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

/** Paginated gated logical ASN list. */
export function useNetworkAsns(params: NetworkAsnsParams = {}) {
  return useQuery<NetworkRoutingPage<NetworkAsnSummary>>({
    queryKey: ['network', 'asns', params],
    queryFn: ({ signal }) =>
      apiFetch<NetworkRoutingPage<NetworkAsnSummary>>(
        '/api/infra/v1/network/asns',
        { query: params, signal },
      ),
    placeholderData: keepPreviousData,
  })
}

/** One gated ASN detail with prefixes, peering edges and IXP presence. */
export function useNetworkAsn(asn: number | null | undefined) {
  return useQuery<NetworkAsnDetail>({
    queryKey: ['network', 'asn', asn],
    queryFn: ({ signal }) =>
      apiFetch<NetworkAsnDetail>(`/api/infra/v1/network/asns/${asn}`, {
        signal,
      }),
    enabled: typeof asn === 'number' && Number.isInteger(asn) && asn > 0,
  })
}

/** Paginated gated logical prefix list. */
export function useNetworkPrefixes(params: NetworkPrefixesParams = {}) {
  return useQuery<NetworkRoutingPage<NetworkPrefixSummary>>({
    queryKey: ['network', 'prefixes', params],
    queryFn: ({ signal }) =>
      apiFetch<NetworkRoutingPage<NetworkPrefixSummary>>(
        '/api/infra/v1/network/prefixes',
        { query: params, signal },
      ),
    placeholderData: keepPreviousData,
  })
}

/** Paginated gated logical peering edge list. */
export function useNetworkPeering(params: NetworkPeeringParams = {}) {
  return useQuery<NetworkRoutingPage<NetworkPeeringEdgeSummary>>({
    queryKey: ['network', 'peering', params],
    queryFn: ({ signal }) =>
      apiFetch<NetworkRoutingPage<NetworkPeeringEdgeSummary>>(
        '/api/infra/v1/network/peering',
        { query: params, signal },
      ),
    placeholderData: keepPreviousData,
  })
}

/** Logical routing KPIs, countries, relationships, sources and freshness. */
export function useNetworkRoutingAnalytics(
  params: NetworkRoutingAnalyticsParams = {},
) {
  return useQuery<NetworkRoutingAnalyticsResponse>({
    queryKey: ['analytics', 'network', 'routing', params],
    queryFn: ({ signal }) =>
      apiFetch<NetworkRoutingAnalyticsResponse>(
        '/api/v1/analytics/network/routing',
        { query: params, signal },
      ),
  })
}

/** Paginated gated outage event list. */
export function useNetworkOutages(params: NetworkOutagesParams = {}) {
  return useQuery<Page<NetworkOutageEventSummary>>({
    queryKey: ['network', 'outages', params],
    queryFn: ({ signal }) =>
      apiFetch<Page<NetworkOutageEventSummary>>(
        '/api/infra/v1/network/outages',
        { query: params, signal },
      ),
    placeholderData: keepPreviousData,
  })
}

/** Outage, network quality/metric and IXP traffic aggregates. */
export function useNetworkOutageAnalytics(
  params: NetworkOutageAnalyticsParams = {},
) {
  return useQuery<NetworkOutagesAnalyticsResponse>({
    queryKey: ['analytics', 'network', 'outages', params],
    queryFn: ({ signal }) =>
      apiFetch<NetworkOutagesAnalyticsResponse>(
        '/api/v1/analytics/network/outages',
        { query: params, signal },
      ),
    placeholderData: keepPreviousData,
  })
}

/** Gated IXP traffic samples with availability and combined unit notice. */
export function useNetworkIxpTraffic(params: NetworkIxpTrafficParams = {}) {
  return useQuery<NetworkIxpTrafficResponse>({
    queryKey: ['analytics', 'network', 'ixp-traffic', params],
    queryFn: ({ signal }) =>
      apiFetch<NetworkIxpTrafficResponse>(
        '/api/v1/analytics/network/ixp-traffic',
        { query: params, signal },
      ),
    placeholderData: keepPreviousData,
  })
}

/** Paginated gated country coverage unit statistics. */
export function useNetworkCoverage(params: NetworkCoverageParams = {}) {
  return useQuery<Page<NetworkCoverageUnitSummary>>({
    queryKey: ['network', 'coverage', params],
    queryFn: ({ signal }) =>
      apiFetch<Page<NetworkCoverageUnitSummary>>(
        '/api/infra/v1/network/coverage',
        { query: params, signal },
      ),
    placeholderData: keepPreviousData,
  })
}

/** Approved and enabled country coverage pack metadata. */
export function useNetworkCoveragePacks() {
  return useQuery<NetworkCoveragePackSummary[]>({
    queryKey: ['network', 'coverage', 'packs'],
    queryFn: ({ signal }) =>
      apiFetch<NetworkCoveragePackSummary[]>(
        '/api/infra/v1/network/coverage/packs',
        { signal },
      ),
  })
}

/** Country coverage min/median/max aggregates and source availability. */
export function useNetworkCoverageAnalytics(
  params: NetworkCoverageAnalyticsParams = {},
) {
  return useQuery<NetworkCoverageAnalyticsResponse>({
    queryKey: ['analytics', 'network', 'coverage', params],
    queryFn: ({ signal }) =>
      apiFetch<NetworkCoverageAnalyticsResponse>(
        '/api/v1/analytics/network/coverage',
        { query: params, signal },
      ),
    placeholderData: keepPreviousData,
  })
}

// ---------------------------------------------------------------------------
// Wave 7: network history changes, trend series and user watchlist
// ---------------------------------------------------------------------------

/** Paginated source-gated network change events for an explicit date range. */
export function useNetworkChanges(params: NetworkChangesParams = {}) {
  return useQuery<NetworkChangeEventPage>({
    queryKey: ['network', 'changes', params],
    queryFn: ({ signal }) =>
      apiFetch<NetworkChangeEventPage>('/api/infra/v1/network/changes', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/** Source-gated network trend series for an explicit date range. */
export function useNetworkTrends(params: NetworkTrendsParams = {}) {
  return useQuery<NetworkTrendsResponse>({
    queryKey: ['analytics', 'network', 'trends', params],
    queryFn: ({ signal }) =>
      apiFetch<NetworkTrendsResponse>(
        '/api/v1/analytics/network/trends',
        { query: params, signal },
      ),
    placeholderData: keepPreviousData,
  })
}

/** Active network watchlist entries owned by the current user. */
export function useNetworkWatchlist() {
  return useQuery<NetworkWatchlistItem[]>({
    queryKey: NETWORK_WATCHLIST_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<NetworkWatchlistItem[]>('/api/infra/v1/network/watchlist', {
        signal,
      }),
  })
}

function useInvalidateNetworkWatchlist() {
  const queryClient = useQueryClient()
  return () => {
    void queryClient.invalidateQueries({
      queryKey: NETWORK_WATCHLIST_QUERY_KEY,
    })
  }
}

/** Create a network watchlist entry (CSRF header added by apiFetch). */
export function useCreateNetworkWatchlist() {
  const invalidate = useInvalidateNetworkWatchlist()
  return useMutation<NetworkWatchlistItem, ApiError, CreateNetworkWatchlistRequest>({
    mutationFn: (input) =>
      apiFetch<NetworkWatchlistItem>('/api/infra/v1/network/watchlist', {
        method: 'POST',
        body: input,
      }),
    onSuccess: invalidate,
  })
}

/** Soft-deactivate a network watchlist entry (CSRF via apiFetch). */
export function useDeleteNetworkWatchlist() {
  const invalidate = useInvalidateNetworkWatchlist()
  return useMutation<void, ApiError, number>({
    mutationFn: (id) =>
      apiFetch<void>(`/api/infra/v1/network/watchlist/${id}`, {
        method: 'DELETE',
      }),
    onSuccess: invalidate,
  })
}

/**
 * User notification channels usable by the network watchlist. Reuses the
 * existing watchdogs query key/cache via the shared `useWatchdogs` hook.
 */
export function useNetworkWatchdogs() {
  return useWatchdogs(false)
}


// ---------------------------------------------------------------------------
// Wave 7: multi-hop network graph paths and resilience simulation
// ---------------------------------------------------------------------------

export interface NetworkGraphPathsParams {
  from_city_id: number
  to_city_id: number
  max_hops?: number
  limit?: number
  offset?: number
  avoid_country?: string[]
  avoid_route_id?: number[]
  avoid_landing_id?: number[]
}

export interface NetworkResilienceParams {
  fail_city_id?: number
  fail_landing_id?: number
  fail_route_id?: number
  fail_country?: string
}

function isValidPositiveId(value: unknown): value is number {
  return (
    typeof value === 'number' &&
    Number.isInteger(value) &&
    value > 0
  )
}

function isValidGraphPathsParams(params: NetworkGraphPathsParams): boolean {
  return (
    isValidPositiveId(params.from_city_id) &&
    isValidPositiveId(params.to_city_id) &&
    params.from_city_id !== params.to_city_id
  )
}

function isValidResilienceParams(params: NetworkResilienceParams): boolean {
  const present = (
    ['fail_city_id', 'fail_landing_id', 'fail_route_id', 'fail_country'] as const
  ).filter((key) => params[key] !== undefined && params[key] !== null)
  if (present.length !== 1) {
    return false
  }
  const key = present[0]!
  if (key === 'fail_country') {
    return (
      typeof params.fail_country === 'string' &&
      /^[A-Z]{2}$/.test(params.fail_country)
    )
  }
  return isValidPositiveId(params[key])
}

function joinList(values: Array<string | number> | undefined): string | undefined {
  if (!values || values.length === 0) {
    return undefined
  }
  return values.join(',')
}

/**
 * Source-gated simple paths between two cities. Avoid lists are sent as
 * canonical CSV strings matching the backend's repeated/CSV parser; previous
 * results are kept while filters refine to avoid flashing empty states.
 */
export function useNetworkGraphPaths(
  params: NetworkGraphPathsParams,
  options: { enabled?: boolean } = {},
) {
  return useQuery<NetworkPathSearchResponse>({
    queryKey: ['network', 'graph', 'paths', params],
    queryFn: ({ signal }) =>
      apiFetch<NetworkPathSearchResponse>(
        '/api/infra/v1/network/graph/paths',
        {
          query: {
            from_city_id: params.from_city_id,
            to_city_id: params.to_city_id,
            max_hops: params.max_hops,
            limit: params.limit,
            offset: params.offset,
            avoid_country: joinList(params.avoid_country),
            avoid_route_id: joinList(params.avoid_route_id),
            avoid_landing_id: joinList(params.avoid_landing_id),
          },
          signal,
        },
      ),
    enabled:
      options.enabled !== false && isValidGraphPathsParams(params),
    placeholderData: keepPreviousData,
  })
}

/**
 * Logical failure simulation for exactly one city, landing, route or country
 * target. Previous results are not kept so stale simulations never look like
 * the response for a newly selected target.
 */
export function useNetworkResilience(params: NetworkResilienceParams) {
  return useQuery<NetworkResilienceResponse>({
    queryKey: ['network', 'graph', 'resilience', params],
    queryFn: ({ signal }) =>
      apiFetch<NetworkResilienceResponse>(
        '/api/infra/v1/network/graph/resilience',
        {
          query: {
            fail_city_id: params.fail_city_id,
            fail_landing_id: params.fail_landing_id,
            fail_route_id: params.fail_route_id,
            fail_country: params.fail_country,
          },
          signal,
        },
      ),
    enabled: isValidResilienceParams(params),
  })
}
