/** Shared Packet Broker LoRaWAN constants and display helpers. */

import { EMPTY_VALUE } from './format'
import { labelOf } from './labels'

/**
 * Exact attribution required by the Phase C7 source contract. The source is
 * pending written data-reuse permission, so this string is deliberately not a
 * licence claim.
 */
export const LORAWAN_ATTRIBUTION =
  'Packet Broker Mapper API — The Things Network / The Things Industries and contributing network operators. Data shown as published by the operators.'

export const LORAWAN_LICENSE =
  'Brak wyraźnej licencji na ponowne wykorzystanie; metadane OpenAPI tylko Apache-2.0'

export const LORAWAN_SOURCE_LABEL = 'Packet Broker Mapper API (LoRaWAN)'

/** Polish tooltip required while the source is disabled/pending. */
export const LORAWAN_PENDING_TITLE =
  'Oczekuje na zgodę na ponowne wykorzystanie danych'

/**
 * The LORAWAN source is shipped disabled/pending in this release. The banner
 * and map hint are driven by this known state, not by whether a filtered API
 * page happens to be empty.
 */
export const LORAWAN_SOURCE_PENDING = true

export const LORAWAN_PENDING_MESSAGE =
  'Źródło LoRaWAN oczekuje na pisemną zgodę na ponowne wykorzystanie danych. Warstwa mapy jest domyślnie wyłączona, a lista pozostaje dostępna do wglądu.'

function asDate(value: unknown): Date | null {
  if (typeof value === 'number' && Number.isFinite(value)) {
    // MVT encodes `source_updated_at` as epoch seconds; the JSON API uses
    // RFC3339. Accept both so the popup and list agree.
    return new Date(value * 1_000)
  }

  if (typeof value === 'string' && value.trim() !== '') {
    const parsed = new Date(value)
    return Number.isNaN(parsed.getTime()) ? null : parsed
  }

  return null
}

/** `true`/`false`/missing map to Online/Offline/Nieznany without inventing a state. */
export function formatLorawanOnline(value: unknown): string {
  if (value === true || value === 1 || value === 'true') {
    return 'Online'
  }

  if (value === false || value === 0 || value === 'false') {
    return 'Offline'
  }

  return 'Nieznany'
}

/** Format a 16-hex EUI as colon-separated octets; keep any other text as-is. */
export function formatLorawanEui(value: unknown): string {
  if (value === null || value === undefined || value === '') {
    return EMPTY_VALUE
  }

  const raw = String(value).trim().toUpperCase()

  if (/^[0-9A-F]{16}$/.test(raw)) {
    return raw.match(/.{2}/g)?.join(':') ?? raw
  }

  return raw
}

/** A zero altitude is reported data, not a known height: label it explicitly. */
export function formatLorawanAltitude(value: unknown): string {
  if (value === null || value === undefined || value === '') {
    return EMPTY_VALUE
  }

  const metres = Number(value)
  if (!Number.isFinite(metres)) {
    return EMPTY_VALUE
  }

  if (metres === 0) {
    return '0 m (zgłoszone 0 — prawdopodobnie nieznane)'
  }

  return `${metres} m`
}

/** Format the source registry update time; never call it "last seen". */
export function formatLorawanSourceUpdated(value: unknown): string {
  const date = asDate(value)

  return date ? date.toLocaleString('pl-PL') : EMPTY_VALUE
}

/** Compact age for the list's "source updated" column. */
export function formatLorawanAge(
  value: unknown,
  now = Date.now(),
): string {
  const date = asDate(value)
  if (!date) {
    return EMPTY_VALUE
  }

  const elapsedMs = Math.max(0, now - date.getTime())
  const minutes = Math.floor(elapsedMs / 60_000)

  if (minutes < 1) {
    return 'przed chwilą'
  }
  if (minutes < 60) {
    return `${minutes} min temu`
  }

  const hours = Math.floor(minutes / 60)
  if (hours < 24) {
    return `${hours} godz. temu`
  }

  return `${Math.floor(hours / 24)} dni temu`
}

/** Online filter values accepted by the LoRaWAN list URL and API mapping. */
export const LORAWAN_ONLINE_FILTERS = ['ONLINE', 'OFFLINE'] as const

/** Antenna-placement values understood by the LoRaWAN API. */
export const LORAWAN_PLACEMENT_FILTERS = ['OUTDOOR', 'INDOOR'] as const

/** Polish label for the antenna placement. */
export function formatLorawanPlacement(value: unknown): string {
  if (value === null || value === undefined || value === '') {
    return EMPTY_VALUE
  }

  return labelOf('lorawanPlacement', String(value).trim().toUpperCase())
}

/** Polish display label for the frequency-plan provenance. */
export function formatLorawanFrequencyPlanSource(value: unknown): string {
  if (value === null || value === undefined || value === '') {
    return EMPTY_VALUE
  }

  return labelOf('lorawanFrequencyPlanSource', String(value).trim())
}
