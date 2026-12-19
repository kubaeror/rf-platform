/**
 * Watchdog and alert-outbox labels shared by the user and admin views.
 *
 * This module deliberately has no feature imports so the admin pages do not
 * have to depend on the user-facing watchdog hooks.
 */

/**
 * Selectable watchdog event types. `TEST` is deliberately absent: test alerts
 * are triggered from the actions menu, not stored on a watchdog.
 */
export const WATCHDOG_EVENT_TYPES = [
  'STATION_NEW',
  'STATION_CHANGED',
  'STATION_EXPIRED',
  'CHANNEL_NEW',
  'CHANNEL_CHANGED',
  'CHANNEL_EXPIRED',
  'REPEATER_NEW',
  'REPEATER_CHANGED',
  'REPEATER_STATUS',
  'BTS_NEW',
  'BTS_CHANGED',
  'BTS_MATCH_CHANGED',
  'BTS_EXPIRED',
  'SATELLITE_PASS',
] as const

/**
 * The dialog groups the selectable types by the layer they describe. BTS
 * alerts are derived data and only honor the area filter, so they get their
 * own group and hint.
 */
export const WATCHDOG_EVENT_GROUPS = [
  {
    label: 'Stacje',
    types: ['STATION_NEW', 'STATION_CHANGED', 'STATION_EXPIRED'],
  },
  {
    label: 'Kanały',
    types: ['CHANNEL_NEW', 'CHANNEL_CHANGED', 'CHANNEL_EXPIRED'],
  },
  {
    label: 'Przemienniki',
    types: ['REPEATER_NEW', 'REPEATER_CHANGED', 'REPEATER_STATUS'],
  },
  {
    label: 'BTS (warstwa pochodna)',
    types: ['BTS_NEW', 'BTS_CHANGED', 'BTS_MATCH_CHANGED', 'BTS_EXPIRED'],
  },
  {
    label: 'Satelity',
    types: ['SATELLITE_PASS'],
  },
] as const

export const WATCHDOG_EVENT_LABELS: Record<string, string> = {
  STATION_NEW: 'Nowa stacja',
  STATION_CHANGED: 'Zmiana stacji',
  STATION_EXPIRED: 'Wygaśnięcie stacji',
  CHANNEL_NEW: 'Nowy kanał',
  CHANNEL_CHANGED: 'Zmiana kanału',
  CHANNEL_EXPIRED: 'Wygaśnięcie kanału',
  REPEATER_NEW: 'Nowy przemiennik',
  REPEATER_CHANGED: 'Zmiana przemiennika',
  REPEATER_STATUS: 'Zmiana statusu przemiennika',
  BTS_NEW: 'Nowy BTS',
  BTS_CHANGED: 'Zmiana BTS',
  BTS_MATCH_CHANGED: 'Zmiana dopasowania BTS',
  BTS_EXPIRED: 'BTS wygasł',
  SATELLITE_PASS: 'Przelot satelity',
  TEST: 'Test',
}

export const WATCHDOG_CHANNEL_LABELS: Record<string, string> = {
  DISCORD_WEBHOOK: 'Discord',
  TELEGRAM: 'Telegram',
  WEBPUSH: 'Powiadomienie w przeglądarce (WebPush)',
}

export const ALERT_EVENT_STATUS_LABELS: Record<string, string> = {
  PENDING: 'Oczekuje',
  SENT: 'Wysłany',
  FAILED: 'Błąd',
  SKIPPED: 'Pominięty',
}

/**
 * Mirrors the `alert_events.status` CHECK constraint in
 * `backend/migrations/0009_watchdogs.sql`. Keep both lists in sync.
 */
export const ALERT_EVENT_STATUSES = [
  'PENDING',
  'SENT',
  'FAILED',
  'SKIPPED',
] as const

/**
 * Polish fallback for unknown watchdog/alert codes. Matches `UNKNOWN_LABEL`
 * from `labels.ts` without importing it, which would create an import cycle
 * because `labels.ts` consumes these maps.
 */
export const UNKNOWN_WATCHDOG_LABEL = 'Nieznana wartość'

function lookupWatchdogLabel(
  labels: Readonly<Record<string, string>>,
  value: string,
): string {
  const normalized = value.trim()

  if (!normalized) {
    return UNKNOWN_WATCHDOG_LABEL
  }

  if (!Object.prototype.hasOwnProperty.call(labels, normalized)) {
    return UNKNOWN_WATCHDOG_LABEL
  }

  return labels[normalized] as string
}

export function watchdogEventLabel(eventType: string): string {
  return lookupWatchdogLabel(WATCHDOG_EVENT_LABELS, eventType)
}

export function watchdogChannelLabel(channelType: string): string {
  return lookupWatchdogLabel(WATCHDOG_CHANNEL_LABELS, channelType)
}

export function alertEventStatusLabel(status: string): string {
  return lookupWatchdogLabel(ALERT_EVENT_STATUS_LABELS, status)
}

const BTS_OPERATOR_LABELS = new Map<string, string>([
  ['plus', 'Plus'],
  ['t-mobile', 'T-Mobile'],
  ['orange', 'Orange'],
  ['play', 'Play'],
  ['unknown', 'Nieznany'],
])

function btsOperatorTargetLabel(
  operatorKey: string,
  operatorName?: string | null,
): string {
  if (operatorName) {
    return operatorName
  }
  return BTS_OPERATOR_LABELS.get(operatorKey) ?? 'Nieznana wartość'
}

/** Label for a BTS watchdog target, e.g. `Orange · uke:...`. */
export function formatWatchdogBtsTargetLabel(
  operatorKey: string | null | undefined,
  siteKey: string,
  operatorName?: string | null,
): string {
  const operator = operatorKey?.trim()
  if (!operator) {
    return operatorName?.trim() || siteKey
  }

  return `${btsOperatorTargetLabel(operator, operatorName)} · ${siteKey}`
}
