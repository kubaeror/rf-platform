import type { StatusTone } from '@/components/data/status-badge'
import { ApiError } from '@/lib/api'
import { EMPTY_VALUE, formatFrequencyHz } from '@/lib/format'
import type { FrequencyUnit } from '@/types/api'

export { SATELLITE_NO_TLE_MESSAGE } from '@/lib/apiErrors'

/** Default observer used by the satellite passes panel (Warszawa). */
export const DEFAULT_OBSERVER_LABEL = 'Warszawa'
export const DEFAULT_OBSERVER_LAT = 52.2297
export const DEFAULT_OBSERVER_LON = 21.0122
export const DEFAULT_PASS_HOURS = 24
export const MIN_PASS_HOURS = 1
export const MAX_PASS_HOURS = 72
export const DEFAULT_MIN_ELEVATION_DEG = 10
export const MIN_ELEVATION_DEG = 0
export const MAX_ELEVATION_DEG = 90

export const SATELLITE_PREDICTION_NOTE =
  'Pozycje i przeloty to predykcje SGP4 na podstawie TLE, nie efemerydy'

export const SATELLITE_LAT_ERROR =
  'Szerokość geograficzna musi być liczbą od -90 do 90.'
export const SATELLITE_LON_ERROR =
  'Długość geograficzna musi być liczbą od -180 do 180.'
export const SATELLITE_HOURS_ERROR =
  'Liczba godzin musi być liczbą całkowitą od 1 do 72.'
export const SATELLITE_ELEVATION_ERROR =
  'Minimalna elewacja musi być liczbą od 0 do 90°.'

export const SATELLITE_GEOLOCATION_DENIED =
  'Brak zgody na dostęp do lokalizacji. Zezwól na lokalizację lub wpisz współrzędne ręcznie.'
export const SATELLITE_GEOLOCATION_UNAVAILABLE =
  'Lokalizacja nie jest dostępna w tej przeglądarce. Wpisz współrzędne ręcznie.'
export const SATELLITE_GEOLOCATION_ERROR =
  'Nie udało się pobrać lokalizacji. Spróbuj ponownie lub wpisz współrzędne ręcznie.'

export const SATELLITE_TLE_STALE_WARNING =
  'Epoka TLE jest starsza niż 7 dni — pozycje i przeloty mogą być niedokładne.'

const TLE_STALE_HOURS = 7 * 24

export interface SatellitePassFormInput {
  lat: string
  lon: string
  hours: string
  minElevationDeg: string
}

export interface SatellitePassFormErrors {
  lat?: string
  lon?: string
  hours?: string
  minElevationDeg?: string
}

export interface SatellitePassRequest {
  noradId: number
  lat: number
  lon: number
  hours: number
  minElevationDeg: number
}

export interface ValidatedSatellitePassForm {
  errors: SatellitePassFormErrors
  request: SatellitePassRequest | null
}

function parseNumericInput(value: string): number | null {
  const normalized = value.trim().replace(',', '.')
  if (!normalized) {
    return null
  }

  const parsed = Number(normalized)
  return Number.isFinite(parsed) ? parsed : null
}

function isValidNoradId(noradId: number): boolean {
  return Number.isSafeInteger(noradId) && noradId > 0
}

/** Validate the satellite observer form before any pass request is issued. */
export function validateSatellitePassForm(
  noradId: number,
  input: SatellitePassFormInput,
): ValidatedSatellitePassForm {
  const errors: SatellitePassFormErrors = {}

  const lat = parseNumericInput(input.lat)
  if (lat === null || lat < -90 || lat > 90) {
    errors.lat = SATELLITE_LAT_ERROR
  }

  const lon = parseNumericInput(input.lon)
  if (lon === null || lon < -180 || lon > 180) {
    errors.lon = SATELLITE_LON_ERROR
  }

  const hours = parseNumericInput(input.hours)
  if (
    hours === null ||
    !Number.isInteger(hours) ||
    hours < MIN_PASS_HOURS ||
    hours > MAX_PASS_HOURS
  ) {
    errors.hours = SATELLITE_HOURS_ERROR
  }

  const minElevationDeg = parseNumericInput(input.minElevationDeg)
  if (
    minElevationDeg === null ||
    minElevationDeg < MIN_ELEVATION_DEG ||
    minElevationDeg > MAX_ELEVATION_DEG
  ) {
    errors.minElevationDeg = SATELLITE_ELEVATION_ERROR
  }

  if (
    Object.keys(errors).length > 0 ||
    lat === null ||
    lon === null ||
    hours === null ||
    minElevationDeg === null ||
    !isValidNoradId(noradId)
  ) {
    return { errors, request: null }
  }

  return {
    errors,
    request: { noradId, lat, lon, hours, minElevationDeg },
  }
}

/**
 * Only a 422 carrying the specific `satellite_has_no_tle` code is treated as
 * a no-TLE condition; other 422 responses are generic validation failures.
 */
export function isSatelliteNoTleError(error: unknown): boolean {
  return (
    error instanceof ApiError &&
    error.status === 422 &&
    error.code.trim().toLowerCase() === 'satellite_has_no_tle'
  )
}

/** Guard so a query is never issued with invalid observer/window input. */
export function isValidSatellitePassRequest(
  request: SatellitePassRequest,
): boolean {
  return (
    isValidNoradId(request.noradId) &&
    Number.isFinite(request.lat) &&
    request.lat >= -90 &&
    request.lat <= 90 &&
    Number.isFinite(request.lon) &&
    request.lon >= -180 &&
    request.lon <= 180 &&
    Number.isInteger(request.hours) &&
    request.hours >= MIN_PASS_HOURS &&
    request.hours <= MAX_PASS_HOURS &&
    Number.isFinite(request.minElevationDeg) &&
    request.minElevationDeg >= MIN_ELEVATION_DEG &&
    request.minElevationDeg <= MAX_ELEVATION_DEG
  )
}

export function formatSatelliteCoordinateInput(value: number): string {
  if (!Number.isFinite(value)) {
    return ''
  }

  return String(Number(value.toFixed(5)))
}

const PASS_DATE_TIME_FORMAT = new Intl.DateTimeFormat('pl-PL', {
  year: 'numeric',
  month: '2-digit',
  day: '2-digit',
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit',
})

/** Format an ISO instant as local Polish date/time for pass lists. */
export function formatPassDateTime(value: string): string {
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) {
    return EMPTY_VALUE
  }

  return PASS_DATE_TIME_FORMAT.format(date)
}

/** Format a pass duration in hours/minutes/seconds without zero padding. */
export function formatPassDuration(seconds: number): string {
  if (!Number.isFinite(seconds)) {
    return EMPTY_VALUE
  }

  const total = Math.max(0, Math.round(seconds))
  const hours = Math.floor(total / 3600)
  const minutes = Math.floor((total % 3600) / 60)
  const secs = total % 60
  const parts: string[] = []

  if (hours > 0) {
    parts.push(`${hours} h`)
  }
  if (minutes > 0) {
    parts.push(`${minutes} min`)
  }
  if (secs > 0) {
    parts.push(`${secs} s`)
  }

  return parts.length > 0 ? parts.join(' ') : '0 s'
}

/** Format a transponder uplink/downlink range using the frequency preference. */
export function formatTransponderFrequency(
  lowHz: number | null,
  highHz: number | null,
  unit: FrequencyUnit = 'auto',
): string {
  if (lowHz === null && highHz === null) {
    return EMPTY_VALUE
  }

  if (lowHz === null) {
    return formatFrequencyHz(highHz, unit)
  }

  if (highHz === null || highHz === lowHz) {
    return formatFrequencyHz(lowHz, unit)
  }

  return `${formatFrequencyHz(lowHz, unit)} – ${formatFrequencyHz(highHz, unit)}`
}

const TLE_AGE_FORMAT = new Intl.NumberFormat('pl-PL', {
  maximumFractionDigits: 1,
})

/** Format the TLE age in hours with Polish decimal separators. */
export function formatTleAgeHours(hours: number | null): string {
  if (hours === null || !Number.isFinite(hours)) {
    return EMPTY_VALUE
  }

  return `${TLE_AGE_FORMAT.format(hours)} h`
}

/** True when the TLE epoch is older than seven days. */
export function isStaleTle(ageHours: number | null): boolean {
  return (
    ageHours !== null &&
    Number.isFinite(ageHours) &&
    ageHours > TLE_STALE_HOURS
  )
}

const TRANSPONDER_STATUS_LABELS: Record<string, string> = {
  active: 'Aktywny',
  inactive: 'Nieaktywny',
  invalid: 'Nieprawidłowy',
}

export function satelliteTransponderStatusLabel(status: string | null): string {
  if (!status) {
    return 'Nieznana wartość'
  }

  return TRANSPONDER_STATUS_LABELS[status] ?? 'Nieznana wartość'
}

export function satelliteTransponderStatusTone(
  status: string | null,
): StatusTone {
  if (status === 'active') {
    return 'success'
  }

  return status === 'invalid' ? 'danger' : 'neutral'
}
