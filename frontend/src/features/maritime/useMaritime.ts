import {
  keepPreviousData,
  useQueries,
  useQuery,
} from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type {
  MaritimeBathymetryParams,
  MaritimeBathymetryResponse,
  MaritimeFeaturesParams,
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

/** SIPAM safety and infrastructure features (current-only). */
export function useMaritimeFeatures(params: MaritimeFeaturesParams) {
  return useQuery<MaritimeFeaturesResponse>({
    queryKey: ['maritime-features', params],
    queryFn: ({ signal }) =>
      apiFetch<MaritimeFeaturesResponse>('/api/v1/maritime/features', {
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

/**
 * Fetch one SIPAM feature group per allowed type. The API accepts a single
 * `type` filter, so this keeps a safety/infrastructure table from mixing or
 * paging through unrelated feature types. When the user selects one type only
 * that query runs.
 */
export function useMaritimeFeatureGroups(
  types: readonly MaritimeFeatureQueryType[],
  params: { selectedType?: string; q?: string },
) {
  const active = params.selectedType
    ? types.filter((type) => type.stored === params.selectedType)
    : types

  return useQueries({
    queries: active.map((type) => ({
      queryKey: ['maritime-features', { type: type.query, q: params.q ?? null }],
      queryFn: ({ signal }: { signal: AbortSignal }) =>
        apiFetch<MaritimeFeaturesResponse>('/api/v1/maritime/features', {
          query: {
            type: type.query,
            q: params.q,
            limit: 200,
          },
          signal,
        }),
      placeholderData: keepPreviousData,
    })),
  })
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
