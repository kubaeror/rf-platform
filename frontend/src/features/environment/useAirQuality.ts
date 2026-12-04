import { keepPreviousData, useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type {
  AirQualityStationDetail,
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

/** One station with every current overall and pollutant sub-index row. */
export function useAirQualityStationDetail(id: string | null) {
  return useQuery<AirQualityStationDetail>({
    queryKey: ['environment-air-quality-station', id],
    queryFn: ({ signal }) =>
      apiFetch<AirQualityStationDetail>(
        `/api/v1/environment/air-quality/stations/${encodeURIComponent(id ?? '')}`,
        { signal },
      ),
    enabled: id !== null,
  })
}
