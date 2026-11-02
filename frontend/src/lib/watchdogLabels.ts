/**
 * Watchdog and alert-outbox labels shared by the user and admin views.
 *
 * This module deliberately has no feature imports so the admin pages do not
 * have to depend on the user-facing watchdog hooks.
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
  TEST: 'Test',
}

export const WATCHDOG_CHANNEL_LABELS: Record<string, string> = {
  DISCORD_WEBHOOK: 'Discord',
  TELEGRAM: 'Telegram',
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

export function watchdogEventLabel(eventType: string): string {
  return WATCHDOG_EVENT_LABELS[eventType] ?? eventType
}

export function watchdogChannelLabel(channelType: string): string {
  return WATCHDOG_CHANNEL_LABELS[channelType] ?? channelType
}

export function alertEventStatusLabel(status: string): string {
  return ALERT_EVENT_STATUS_LABELS[status] ?? status
}
