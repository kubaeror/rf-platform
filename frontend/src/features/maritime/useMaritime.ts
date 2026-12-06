import {
  keepPreviousData,
  useQueries,
  useQuery,
  type UseQueryResult,
} from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type {
  MaritimeBathymetryParams,
  MaritimeBathymetryResponse,
  MaritimeFeaturesResponse,
  MaritimeHabitatsParams,
  MaritimeHabitatsResponse,
  MaritimeHumanActivitiesParams,
  MaritimePortsParams,
  MaritimeZonesParams,
} from '@/types/api'

/** SIPAM EEZ/territorial/contiguous/baseline zones (current-only). */
export function useMaritimeZones(params: MaritimeZonesParams) {
  return useQuery<MaritimeFeaturesResponse>({
    queryKey: ['maritime-zones', params],
    queryFn: ({ signal }) =>
      apiFetch<MaritimeFeaturesResponse>('/api/v1/maritime/zones', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/** SIPAM ports, roadsteads, and marinas (current-only). */
export function useMaritimePorts(params: MaritimePortsParams) {
  return useQuery<MaritimeFeaturesResponse>({
    queryKey: ['maritime-ports', params],
    queryFn: ({ signal }) =>
      apiFetch<MaritimeFeaturesResponse>('/api/v1/maritime/ports', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

export interface MaritimeFeatureQueryType {
  /** Stored feature-type code, e.g. `WRECK`. */
  stored: string
  /** API query value, e.g. `wreck`. */
  query: string
}

/** The API clamps `limit` to this maximum; load-more advances `offset`. */
export const MARITIME_FEATURE_PAGE_SIZE = 200

export interface MaritimeFeatureGroup {
  type: MaritimeFeatureQueryType
  /** Page results in offset order; `pages[0]` carries the server total. */
  pages: UseQueryResult<MaritimeFeaturesResponse, Error>[]
}

/**
 * Fetch one SIPAM feature group per allowed type. The API accepts a single
 * `type` filter, so this keeps a safety/infrastructure table from mixing or
 * paging through unrelated feature types. When the user selects one type only
 * that query runs. `page` is zero-based and each page requests the next
 * `MARITIME_FEATURE_PAGE_SIZE` rows for every active type, so a large type is
 * never silently truncated.
 */
export function useMaritimeFeatureGroups(
  types: readonly MaritimeFeatureQueryType[],
  params: { selectedType?: string; q?: string; page?: number },
): MaritimeFeatureGroup[] {
  const active = params.selectedType
    ? types.filter((type) => type.stored === params.selectedType)
    : types
  const pageCount = Math.max(0, params.page ?? 0) + 1
  const queries = useQueries({
    queries: active.flatMap((type) =>
      Array.from({ length: pageCount }, (_, pageIndex) => ({
        queryKey: [
          'maritime-features',
          {
            type: type.query,
            q: params.q ?? null,
            offset: pageIndex * MARITIME_FEATURE_PAGE_SIZE,
          },
        ],
        queryFn: ({ signal }: { signal: AbortSignal }) =>
          apiFetch<MaritimeFeaturesResponse>('/api/v1/maritime/features', {
            query: {
              type: type.query,
              q: params.q,
              limit: MARITIME_FEATURE_PAGE_SIZE,
              offset: pageIndex * MARITIME_FEATURE_PAGE_SIZE,
            },
            signal,
          }),
        placeholderData: keepPreviousData,
      })),
    ),
  })

  return active.map((type, index) => ({
    type,
    pages: queries.slice(
      index * pageCount,
      (index + 1) * pageCount,
    ) as MaritimeFeatureGroup['pages'],
  }))
}

/** EMODnet DTM 2024 bathymetry contours plus the navigation warning. */
export function useMaritimeBathymetry(params: MaritimeBathymetryParams) {
  return useQuery<MaritimeBathymetryResponse>({
    queryKey: ['maritime-bathymetry', params],
    queryFn: ({ signal }) =>
      apiFetch<MaritimeBathymetryResponse>('/api/v1/maritime/bathymetry', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/** Modelled EUSeaMap 2025 seabed habitats (current-only). */
export function useMaritimeHabitats(params: MaritimeHabitatsParams) {
  return useQuery<MaritimeHabitatsResponse>({
    queryKey: ['maritime-habitats', params],
    queryFn: ({ signal }) =>
      apiFetch<MaritimeHabitatsResponse>('/api/v1/maritime/habitats', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/** EMODnet Human Activities wind farms, pipelines, and ports. */
export function useMaritimeHumanActivities(
  params: MaritimeHumanActivitiesParams,
) {
  return useQuery<MaritimeFeaturesResponse>({
    queryKey: ['maritime-human-activities', params],
    queryFn: ({ signal }) =>
      apiFetch<MaritimeFeaturesResponse>(
        '/api/v1/maritime/human-activities',
        { query: params, signal },
      ),
    placeholderData: keepPreviousData,
  })
}
