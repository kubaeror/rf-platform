import type { StatusTone } from '@/components/data/status-badge'
import { EMPTY_VALUE, formatPercent } from '@/lib/format'

/** SLO percentage thresholds shared by the summary cards. */
export const SLO_SUCCESS_THRESHOLD = 95
export const SLO_WARNING_THRESHOLD = 80

export const SLO_SOURCES_NOTE =
  'Udział świeżych źródeł liczony jest względem wszystkich monitorowanych źródeł (łącznie z nietestowanymi).'

export const SLO_BACKUP_RPO_HOURS = 24
export const SLO_BACKUP_STALE_AFTER_SECS = 93_600
const SLO_BACKUP_STALE_AFTER_HOURS = SLO_BACKUP_STALE_AFTER_SECS / 3600

export const SLO_BACKUP_STATUS_NOTE = `RPO backupów to ${SLO_BACKUP_RPO_HOURS} h; status uznajemy za nieaktualny po ${SLO_BACKUP_STALE_AFTER_HOURS} h (${SLO_BACKUP_RPO_HOURS} h RPO + 2 h tolerancji). Healthchecks i sieć pozostają w zewnętrznym monitoringu — procedurę przywracania opisuje runbook restore drill.`

export type SloThresholdTone = Extract<
  StatusTone,
  'success' | 'warning' | 'danger' | 'neutral'
>

function isFinitePercent(value: number | null | undefined): value is number {
  return typeof value === 'number' && Number.isFinite(value)
}

/** Map a percentage to its SLO tone; missing data stays neutral. */
export function sloPercentTone(
  value: number | null | undefined,
): SloThresholdTone {
  if (!isFinitePercent(value)) {
    return 'neutral'
  }

  if (value >= SLO_SUCCESS_THRESHOLD) {
    return 'success'
  }

  if (value >= SLO_WARNING_THRESHOLD) {
    return 'warning'
  }

  return 'danger'
}

/** Format a percentage, or the neutral Polish missing-data label. */
export function sloPercentLabel(value: number | null | undefined): string {
  return isFinitePercent(value) ? formatPercent(value) : 'Brak danych'
}

/** Polish label for the threshold state shown next to a percentage. */
export function sloThresholdLabel(
  value: number | null | undefined,
): string {
  const tone = sloPercentTone(value)

  if (tone === 'success') {
    return 'W normie'
  }

  if (tone === 'warning') {
    return 'Uwaga'
  }

  if (tone === 'danger') {
    return 'Krytyczne'
  }

  return 'Brak danych'
}

const SOURCE_STATE_LABELS: Record<string, string> = {
  FRESH: 'Świeże',
  STALE: 'Nieaktualne',
  UNTRIED: 'Nietestowane',
}

const SOURCE_STATE_TONES: Record<string, SloThresholdTone> = {
  FRESH: 'success',
  STALE: 'danger',
  UNTRIED: 'neutral',
}

const WORKER_STATE_LABELS: Record<string, string> = {
  HEALTHY: 'Zdrowy',
  UNHEALTHY: 'Niesprawny',
  UNKNOWN: 'Nieznany',
  NEVER_RUN: 'Jeszcze nie uruchomiono',
}

const WORKER_STATE_TONES: Record<string, SloThresholdTone> = {
  HEALTHY: 'success',
  UNHEALTHY: 'danger',
  UNKNOWN: 'neutral',
  NEVER_RUN: 'warning',
}

/** Polish label for a source SLO state; unknown codes fall back safely. */
export function sloSourceStateLabel(state: string): string {
  return Object.prototype.hasOwnProperty.call(SOURCE_STATE_LABELS, state)
    ? SOURCE_STATE_LABELS[state]
    : 'Nieznany stan'
}

/** Semantic tone for a source SLO state. */
export function sloSourceStateTone(state: string): SloThresholdTone {
  return SOURCE_STATE_TONES[state] ?? 'neutral'
}

/** Polish label for a worker SLO state; unknown codes fall back safely. */
export function sloWorkerStateLabel(state: string): string {
  return Object.prototype.hasOwnProperty.call(WORKER_STATE_LABELS, state)
    ? WORKER_STATE_LABELS[state]
    : 'Nieznany stan'
}

/** Semantic tone for a worker SLO state. */
export function sloWorkerStateTone(state: string): SloThresholdTone {
  return WORKER_STATE_TONES[state] ?? 'neutral'
}

const BACKUP_STATUS_LABELS: Record<string, string> = {
  SUCCESS: 'Sukces',
  FAILED: 'Błąd',
  RUNNING: 'W toku',
}

const BACKUP_STATUS_TONES: Record<string, StatusTone> = {
  SUCCESS: 'success',
  FAILED: 'danger',
  RUNNING: 'info',
}

const BACKUP_KIND_LABELS: Record<string, string> = {
  POSTGIS: 'Backup PostGIS',
  SEAWEEDFS: 'Backup SeaweedFS',
}

/** Polish label for a backup run status; unknown codes fall back safely. */
export function sloBackupStatusLabel(status: string): string {
  return Object.prototype.hasOwnProperty.call(BACKUP_STATUS_LABELS, status)
    ? BACKUP_STATUS_LABELS[status]
    : 'Nieznany stan'
}

/** Semantic tone for a backup run status. */
export function sloBackupStatusTone(status: string): StatusTone {
  return BACKUP_STATUS_TONES[status] ?? 'neutral'
}

/** Human label for a backup kind (keeps an unknown code visible). */
export function backupKindLabel(kind: string): string {
  return BACKUP_KIND_LABELS[kind] ?? kind
}

/** Polish stale/fresh label for the latest successful backup. */
export function sloBackupStaleLabel(stale: boolean): string {
  return stale ? 'Nieaktualny' : 'Aktualny'
}

/** Semantic tone for the stale/fresh badge. */
export function sloBackupStaleTone(stale: boolean): SloThresholdTone {
  return stale ? 'danger' : 'success'
}

const MINUTE_SECS = 60
const HOUR_SECS = 60 * MINUTE_SECS
const DAY_SECS = 24 * HOUR_SECS

/** Compact Polish duration for source thresholds and worker intervals. */
export function formatSloDuration(
  seconds: number | null | undefined,
): string {
  if (
    seconds === null ||
    seconds === undefined ||
    !Number.isFinite(seconds) ||
    seconds < 0
  ) {
    return EMPTY_VALUE
  }

  const whole = Math.floor(seconds)

  if (whole < MINUTE_SECS) {
    return `${whole} s`
  }

  if (whole < HOUR_SECS) {
    const minutes = Math.floor(whole / MINUTE_SECS)
    return `${minutes} min`
  }

  if (whole < DAY_SECS) {
    const hours = Math.floor(whole / HOUR_SECS)
    return hours === 1 ? '1 godz.' : `${hours} godz.`
  }

  const days = Math.floor(whole / DAY_SECS)
  return days === 1 ? '1 dzień' : `${days} dni`
}
