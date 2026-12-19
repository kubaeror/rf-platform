import { format, isValid, parseISO } from 'date-fns'

import type { DistanceUnit, FrequencyUnit } from '@/types/api'

/** Polish number formatting shared by the station and scan tables. */
const NUMBER_FORMAT = new Intl.NumberFormat('pl-PL')

const FREQUENCY_FORMAT = new Intl.NumberFormat('pl-PL', {
  minimumFractionDigits: 3,
  maximumFractionDigits: 6,
})

const FREQUENCY_GHZ_FORMAT = new Intl.NumberFormat('pl-PL', {
  maximumFractionDigits: 3,
})

const FREQUENCY_AXIS_FORMAT = new Intl.NumberFormat('pl-PL', {
  maximumFractionDigits: 1,
})

const DECIMAL_FORMAT = new Intl.NumberFormat('pl-PL', {
  minimumFractionDigits: 1,
  maximumFractionDigits: 1,
})

const DATE_FORMAT = 'dd.MM.yyyy'
const DATE_TIME_FORMAT = 'dd.MM.yyyy HH:mm'

export const EMPTY_VALUE = '—'

const STATUS_LABELS: Record<string, string> = {
  ACTIVE: 'Aktywna',
  EXPIRED: 'Wygasła',
  CONFIRMED_DEAD: 'Potwierdzona likwidacja',
}

const LIVE_STATUS_LABELS: Record<string, string> = {
  ONLINE: 'Online',
  OFFLINE: 'Offline',
  UNKNOWN: 'Nieznany',
  ACTIVE: 'Aktywna',
  LANDED: 'Wylądowana',
}

/**
 * Format a frequency in hertz using the user's unit preference. `auto` keeps
 * the existing MHz formatting; `mhz` forces MHz and `ghz` forces GHz.
 */
export function formatFrequencyHz(
  hz: number | null | undefined,
  unit: FrequencyUnit = 'auto',
): string {
  if (hz === null || hz === undefined || !Number.isFinite(hz)) {
    return EMPTY_VALUE
  }

  if (unit === 'ghz') {
    return `${FREQUENCY_GHZ_FORMAT.format(hz / 1_000_000_000)} GHz`
  }

  return `${FREQUENCY_FORMAT.format(hz / 1_000_000)} MHz`
}

/**
 * Format a frequency in hertz using MHz below 1 GHz and GHz at or above it.
 * Shared by compact display surfaces such as the spectrum axis and its
 * accessible range so both always use the same unit.
 */
export function formatFrequencyCompactHz(
  hz: number | null | undefined,
): string {
  if (hz === null || hz === undefined || !Number.isFinite(hz)) {
    return EMPTY_VALUE
  }

  if (hz >= 1_000_000_000) {
    return `${FREQUENCY_GHZ_FORMAT.format(hz / 1_000_000_000)} GHz`
  }

  return formatFrequencyHz(hz)
}

/**
 * Format a frequency for compact axis tick labels: at most one fractional
 * digit, with the same MHz/GHz unit boundary as the accessible summary.
 */
export function formatFrequencyAxisHz(
  hz: number | null | undefined,
): string {
  if (hz === null || hz === undefined || !Number.isFinite(hz)) {
    return EMPTY_VALUE
  }

  if (hz >= 1_000_000_000) {
    return `${FREQUENCY_AXIS_FORMAT.format(hz / 1_000_000_000)} GHz`
  }

  return `${FREQUENCY_AXIS_FORMAT.format(hz / 1_000_000)} MHz`
}

/** Format a raw hertz value, used for narrowband values such as CTCSS. */
export function formatHz(hz: number | null | undefined): string {
  if (hz === null || hz === undefined || !Number.isFinite(hz)) {
    return EMPTY_VALUE
  }

  return `${NUMBER_FORMAT.format(hz)} Hz`
}

/** Format a speed in metres per second with one Polish decimal place. */
export function formatSpeedMps(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return EMPTY_VALUE
  }

  return `${DECIMAL_FORMAT.format(value)} m/s`
}

function parseDateValue(value: string | null | undefined): Date | null {
  if (!value) {
    return null
  }

  const parsed = parseISO(value)

  return isValid(parsed) ? parsed : null
}

/** Format an ISO date or timestamp as a Polish `dd.MM.yyyy` date. */
export function formatDate(value: string | null | undefined): string {
  const date = parseDateValue(value)

  return date ? format(date, DATE_FORMAT) : EMPTY_VALUE
}

/** Format an ISO timestamp as a Polish `dd.MM.yyyy HH:mm` value. */
export function formatDateTime(value: string | null | undefined): string {
  const date = parseDateValue(value)

  return date ? format(date, DATE_TIME_FORMAT) : EMPTY_VALUE
}

/** Format a dBm value with one Polish decimal place. */
export function formatDbm(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return EMPTY_VALUE
  }

  return `${DECIMAL_FORMAT.format(value)} dBm`
}

/** Format a dB value with one Polish decimal place. */
export function formatDb(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return EMPTY_VALUE
  }

  return `${DECIMAL_FORMAT.format(value)} dB`
}

/** Format a bearing in degrees with one Polish decimal place. */
export function formatBearing(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return EMPTY_VALUE
  }

  return `${DECIMAL_FORMAT.format(value)}°`
}

/** Exact conversion factor used for mile distance display. */
export const KM_PER_MILE = 1.609344

/**
 * Format a kilometre distance using the user's unit preference. Miles are
 * converted with the exact `1 mi = 1.609344 km` factor and both units keep one
 * Polish decimal place.
 */
export function formatDistanceKm(
  km: number | null | undefined,
  unit: DistanceUnit = 'km',
): string {
  if (km === null || km === undefined || !Number.isFinite(km)) {
    return EMPTY_VALUE
  }

  if (unit === 'mi') {
    return `${DECIMAL_FORMAT.format(km / KM_PER_MILE)} mi`
  }

  return `${DECIMAL_FORMAT.format(km)} km`
}

/** Backwards-compatible kilometre formatter with optional unit preference. */
export function formatKm(
  value: number | null | undefined,
  unit: DistanceUnit = 'km',
): string {
  return formatDistanceKm(value, unit)
}

/**
 * Format a distance supplied in metres. Kilometres keep the existing
 * metres-under-1-km behaviour; miles always render in miles, using `<0,1 mi`
 * for non-zero distances below one tenth of a mile (consistent with nearby).
 */
export function formatDistanceMeters(
  meters: number | null | undefined,
  unit: DistanceUnit = 'km',
): string {
  if (meters === null || meters === undefined || !Number.isFinite(meters)) {
    return EMPTY_VALUE
  }

  if (unit === 'mi') {
    const miles = meters / (KM_PER_MILE * 1000)
    if (miles > 0 && miles < 0.1) {
      return '<0,1 mi'
    }
    return formatDistanceKm(meters / 1000, 'mi')
  }

  return meters < 1000 ? formatMeters(meters) : formatKm(meters / 1000)
}

/** Format a metre value with one Polish decimal place. */
export function formatMeters(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return EMPTY_VALUE
  }

  return `${DECIMAL_FORMAT.format(value)} m`
}

/** Map a `station_status` value to its Polish label. */
export function statusLabel(status: string | null | undefined): string {
  if (!status) {
    return EMPTY_VALUE
  }

  return STATUS_LABELS[status] ?? status
}

/** Map a live source status to its Polish label. */
export function liveStatusLabel(status: string | null | undefined): string {
  if (!status) {
    return EMPTY_VALUE
  }

  return LIVE_STATUS_LABELS[status] ?? status
}

/**
 * Return an absolute http/https URL, or null for anything else. Source and
 * operator URLs are only rendered as links after this check.
 */
export function safeExternalUrl(
  value: string | null | undefined,
): string | null {
  if (!value) {
    return null
  }

  try {
    const url = new URL(value)

    return url.protocol === 'http:' || url.protocol === 'https:'
      ? value.trim()
      : null
  } catch {
    return null
  }
}

/**
 * UKE station-kind codes are the analyst-facing labels; keep the raw code
 * rather than inventing a translation.
 */
export function kindLabel(kind: string | null | undefined): string {
  if (!kind) {
    return EMPTY_VALUE
  }

  return kind
}

/** Format a generic count with Polish grouping. */
export function formatCount(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return EMPTY_VALUE
  }

  return NUMBER_FORMAT.format(value)
}

/** Format a percentage with one Polish decimal place. */
export function formatPercent(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return EMPTY_VALUE
  }

  return `${DECIMAL_FORMAT.format(value)}%`
}
