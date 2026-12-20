import { useMemo } from 'react'

import { usePreferencesContext } from '@/features/preferences/PreferencesProvider'
import type { DistanceUnit, FrequencyUnit } from '@/types/api'

import {
  formatDistanceKm,
  formatDistanceMeters,
  formatFrequencyHz,
  formatKm,
} from './format'

export interface UseFormatResult {
  frequencyUnit: FrequencyUnit
  distanceUnit: DistanceUnit
  formatFrequencyHz: (hz: number | null | undefined) => string
  formatKm: (km: number | null | undefined) => string
  formatDistanceKm: (km: number | null | undefined) => string
  formatDistanceMeters: (meters: number | null | undefined) => string
}

/**
 * Preference-aware display formatters bound to the signed-in user's units.
 * `auto`/`km` defaults keep the existing formatting when no provider is
 * mounted or preferences are still loading.
 */
export function useFormat(): UseFormatResult {
  const { preferences } = usePreferencesContext()
  const frequencyUnit = preferences.frequency_unit
  const distanceUnit = preferences.distance_unit

  return useMemo(
    () => ({
      frequencyUnit,
      distanceUnit,
      formatFrequencyHz: (hz) => formatFrequencyHz(hz, frequencyUnit),
      formatKm: (km) => formatKm(km, distanceUnit),
      formatDistanceKm: (km) => formatDistanceKm(km, distanceUnit),
      formatDistanceMeters: (meters) =>
        formatDistanceMeters(meters, distanceUnit),
    }),
    [distanceUnit, frequencyUnit],
  )
}
