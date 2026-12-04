import { keepPreviousData, useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type {
  AirQualityStationsParams,
  AirQualityStationsResponse,
  AirQualitySummary,
} from '@/types/api'

/** Aggregate station count, worst/mean AQI and source freshness. */
export function useAirQualitySummary() {
  return useQuery<AirQualitySummary>({
    queryKey: ['environment-air-quality-summary'],
    queryFn: ({ signal }) =>
      apiFetch<AirQualitySummary>(
        '/api/v1/environment/air-quality/summary',
        { signal },
      ),
  })
}

/** Paginated station list with search, bbox and overall-AQI filters. */
export function useAirQualityStations(params: AirQualityStationsParams) {
  return useQuery<AirQualityStationsResponse>({
    queryKey: ['environment-air-quality-stations', params],
    queryFn: ({ signal }) =>
      apiFetch<AirQualityStationsResponse>(
        '/api/v1/environment/air-quality/stations',
        { query: params, signal },
      ),
    placeholderData: keepPreviousData,
  })
}
