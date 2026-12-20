import type { StatusTone } from '@/components/data/status-badge'

import { UNKNOWN_LABEL, labelOf } from './labels'

/** Polish label for a freshness source key, case-insensitive for lowercase codes. */
export function freshnessSourceLabel(value: string): string {
  const direct = labelOf('freshnessSource', value)
  if (direct !== UNKNOWN_LABEL) {
    return direct
  }

  return labelOf('freshnessSource', value.trim().toUpperCase())
}

/** Polish label for a data freshness cadence, case-insensitive for lowercase codes. */
export function freshnessLevelLabel(value: string): string {
  const direct = labelOf('dataFreshness', value)
  if (direct !== UNKNOWN_LABEL) {
    return direct
  }

  return labelOf('dataFreshness', value.trim().toUpperCase())
}

/** Polish status label for a freshness row. */
export function freshnessStatusLabel(stale: boolean): string {
  return stale ? 'Nieaktualne' : 'Aktualne'
}

/** Semantic badge tone for a freshness row. */
export function freshnessStatusTone(stale: boolean): StatusTone {
  return stale ? 'danger' : 'success'
}

/** Polish label for a watchdog alert delivery status. */
export function alertStatusLabel(status: string): string {
  return labelOf('alertEventStatus', status)
}

/** Semantic badge tone for a watchdog alert delivery status. */
export function alertStatusTone(status: string): StatusTone {
  if (status === 'SENT') {
    return 'success'
  }

  if (status === 'FAILED') {
    return 'danger'
  }

  if (status === 'PENDING') {
    return 'warning'
  }

  return 'neutral'
}
