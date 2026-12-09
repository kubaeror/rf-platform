import {
  CELLS_APPROXIMATE_NOTE,
  CELLS_ATTRIBUTION,
  CELLS_LICENSE,
} from '@/features/cells/cells'
import {
  EMPTY_VALUE,
  formatCount,
  formatDate,
  formatFrequencyHz,
  statusLabel,
} from '@/lib/format'
import type { BtsSiteSummary, GeoPoint } from '@/types/api'

/**
 * Phase C14b unified BTS catalog labels.
 *
 * The per-source licence strings are mandatory: UKE permits use CC BY 4.0 and
 * OpenCelliD observations use the exact CC BY-SA 4.0 attribution required by
 * the source terms. The OpenCelliD constants are imported from the existing
 * cells feature rather than duplicated.
 */
export const BTS_UKE_LICENSE = 'CC BY 4.0'
export const BTS_UKE_ATTRIBUTION = 'Urząd Komunikacji Elektronicznej'
export const BTS_OPENCELLID_LICENSE = CELLS_LICENSE
export const BTS_OPENCELLID_ATTRIBUTION = CELLS_ATTRIBUTION
export const BTS_ESTIMATED_NOTE = CELLS_APPROXIMATE_NOTE

/** Every source filter accepted by `GET /api/v1/bts?source=`. */
export const BTS_SOURCES = [
  'all',
  'uke',
  'opencellid',
  'matched',
  'ambiguous',
] as const

export type BtsSource = (typeof BTS_SOURCES)[number]

export const BTS_SOURCE_OPTIONS: readonly {
  value: BtsSource
  label: string
}[] = [
  { value: 'all', label: 'Wszystkie źródła' },
  { value: 'uke', label: 'Z pozwoleniem UKE' },
  { value: 'opencellid', label: 'Z obserwacją OpenCelliD' },
  { value: 'matched', label: 'Połączone' },
  { value: 'ambiguous', label: 'Wymagające weryfikacji' },
]

/** Operator keys accepted by `GET /api/v1/bts?operator=`. */
export const BTS_OPERATORS = [
  'plus',
  't-mobile',
  'orange',
  'play',
  'unknown',
] as const

export type BtsOperator = (typeof BTS_OPERATORS)[number]

const BTS_OPERATOR_LABELS: Record<string, string> = {
  plus: 'Plus',
  't-mobile': 'T-Mobile',
  orange: 'Orange',
  play: 'Play',
  unknown: 'Nieznany',
}

/** Operator display name, falling back to the allowlisted key. */
export function btsOperatorLabel(
  operatorKey: string | null | undefined,
  operatorName?: string | null,
): string {
  if (operatorName) {
    return operatorName
  }

  if (!operatorKey) {
    return EMPTY_VALUE
  }

  return BTS_OPERATOR_LABELS[operatorKey] ?? operatorKey
}

/** Network types accepted by `GET /api/v1/bts?network_type=`. */
export const BTS_NETWORK_TYPES = [
  'GSM',
  'GSM-R',
  'UMTS',
  'LTE',
  'NR',
  'CDMA',
  'IOT',
  'UNKNOWN',
] as const

const BTS_NETWORK_TYPE_LABELS: Record<string, string> = {
  NR: '5G NR',
  IOT: 'IoT',
  UNKNOWN: 'Nieznana',
}

/** Polish label for a network type; unknown values stay readable. */
export function btsNetworkTypeLabel(value: string): string {
  return BTS_NETWORK_TYPE_LABELS[value] ?? value
}

/** Derived statuses accepted by `GET /api/v1/bts?status=`. */
export const BTS_STATUSES = [
  'ACTIVE',
  'EXPIRED',
  'CONFIRMED_DEAD',
  'OBSERVED',
  'UNKNOWN',
] as const

export type BtsStatus = (typeof BTS_STATUSES)[number]

const BTS_STATUS_LABELS: Record<string, string> = {
  OBSERVED: 'Obserwowana',
  UNKNOWN: 'Nieznana',
}

/** Polish label for a derived BTS status. */
export function btsStatusLabel(status: string | null | undefined): string {
  if (!status) {
    return EMPTY_VALUE
  }

  return BTS_STATUS_LABELS[status] ?? statusLabel(status)
}

/** Badge variant for a derived BTS status. */
export function btsStatusVariant(status: string | null | undefined) {
  if (status === 'ACTIVE') {
    return 'success' as const
  }

  if (status === 'CONFIRMED_DEAD') {
    return 'destructive' as const
  }

  return status === 'EXPIRED' || status === 'OBSERVED'
    ? ('secondary' as const)
    : ('outline' as const)
}

/** Derived match states returned by the API. */
export const BTS_MATCH_STATES = [
  'MATCHED',
  'UKE_ONLY',
  'OPENCELLID_ONLY',
  'AMBIGUOUS',
] as const

export type BtsMatchState = (typeof BTS_MATCH_STATES)[number]

export const BTS_MATCH_LABELS: Record<string, string> = {
  MATCHED: 'Połączone',
  UKE_ONLY: 'Tylko pozwolenie (UKE)',
  OPENCELLID_ONLY: 'Tylko obserwacja (OpenCelliD)',
  AMBIGUOUS: 'Wymaga weryfikacji',
}

/** Polish label for a derived match state; unknown values stay readable. */
export function btsMatchLabel(matchState: string | null | undefined): string {
  if (!matchState) {
    return EMPTY_VALUE
  }

  return BTS_MATCH_LABELS[matchState] ?? matchState
}

/** Badge variant for a derived match state. */
export function btsMatchVariant(matchState: string | null | undefined) {
  if (matchState === 'MATCHED') {
    return 'success' as const
  }

  if (matchState === 'AMBIGUOUS') {
    return 'destructive' as const
  }

  return matchState === 'OPENCELLID_ONLY'
    ? ('secondary' as const)
    : ('outline' as const)
}

/** Location precision values returned by the API. */
export const BTS_LOCATION_PRECISION_LABELS: Record<string, string> = {
  UKE_PERMIT: 'Współrzędne z pozwolenia UKE',
  ESTIMATED: 'Szacowana OpenCelliD',
  UNKNOWN: 'Nieznana',
}

/** Polish label for a BTS location precision. */
export function btsLocationPrecisionLabel(value: string | null | undefined) {
  if (!value) {
    return EMPTY_VALUE
  }

  return BTS_LOCATION_PRECISION_LABELS[value] ?? value
}

/** Source badges shown in the list and on the map. */
export function btsSourceBadges(
  site: Pick<BtsSiteSummary, 'has_uke' | 'has_opencellid'>,
): string[] {
  const badges: string[] = []

  if (site.has_uke) {
    badges.push('UKE — pozwolenie')
  }
  if (site.has_opencellid) {
    badges.push('OpenCelliD — obserwacja')
  }

  return badges
}

/** The per-source licence row for UKE or OPENCELLID, when present. */
export function btsLicenseFor(
  site: Pick<BtsSiteSummary, 'licenses'>,
  source: string,
) {
  return site.licenses.find((license) => license.source === source)
}

/** Four decimals are enough for both permit and estimated coordinates. */
export function formatBtsCoordinates(
  location: GeoPoint | null | undefined,
): string {
  if (!location) {
    return EMPTY_VALUE
  }

  return `${location.lat.toFixed(4)}, ${location.lon.toFixed(4)}`
}

/** A permit frequency band, or the centre frequency when bounds are absent. */
export function formatBtsBand(
  bandMinHz: number | null | undefined,
  bandMaxHz: number | null | undefined,
  centerHz: number | null | undefined,
): string {
  if (bandMinHz != null && bandMaxHz != null) {
    return `${formatFrequencyHz(bandMinHz)} – ${formatFrequencyHz(bandMaxHz)}`
  }

  if (centerHz != null) {
    return formatFrequencyHz(centerHz)
  }

  if (bandMinHz != null) {
    return `${formatFrequencyHz(bandMinHz)} –`
  }

  if (bandMaxHz != null) {
    return `– ${formatFrequencyHz(bandMaxHz)}`
  }

  return EMPTY_VALUE
}

/** Permit validity rendered as `from – to`, with a dash for a missing bound. */
export function formatBtsValidity(
  validFrom: string | null | undefined,
  validTo: string | null | undefined,
): string {
  if (!validFrom && !validTo) {
    return EMPTY_VALUE
  }

  return `${formatDate(validFrom)} – ${formatDate(validTo)}`
}

/** The visible-cell cap for one detail response (mirrors the API's 1000). */
export const BTS_MAX_DETAIL_CELLS = 1000

/**
 * Confidence as a percentage. The API range is 0–100: UKE-only sites are 100,
 * cell-only (OPENCELLID_ONLY/AMBIGUOUS) sites are 0, and matched sites carry
 * the stored matched confidence (max 99).
 */
export function formatBtsConfidence(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return EMPTY_VALUE
  }

  return `${value}%`
}

/** The mandatory truncation notice when the detail response capped cells. */
export function btsCellsTruncatedMessage(total: number): string {
  return `Pokazano ${formatCount(BTS_MAX_DETAIL_CELLS)} z ${formatCount(total)} komórek — zawęź obszar mapy`
}
