import type { ExpressionSpecification } from '@maplibre/maplibre-gl-style-spec'

import type { StatusTone } from '@/components/data/status-badge'
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import { isKnownLabel, labelOf } from '@/lib/labels'

/**
 * Exact Phase C13a attribution. RIPE Atlas data is published by RIPE NCC for
 * research/non-commercial use; the platform must keep this notice visible.
 */
export const ATLAS_ATTRIBUTION = 'RIPE Atlas, RIPE NCC'
export const ATLAS_LAYER_LABEL = 'RIPE Atlas probes'
export const ATLAS_ANCHOR_LABEL = 'Kotwica'
export const ATLAS_TERMS_URL =
  'https://www.ripe.net/about-us/legal/ripe-atlas-service-terms-and-conditions/'
export const ATLAS_EXTERNAL_URL_PREFIX = 'https://atlas.ripe.net/probes/'

export const ATLAS_NON_COMMERCIAL_NOTE =
  'RIPE Atlas — dane do badań i użytku niekomercyjnego. Wykorzystanie komercyjne wymaga uprzedniej zgody RIPE NCC.'
export const ATLAS_APPROXIMATE_NOTE =
  'Lokalizacja przybliżona — RIPE Atlas obfuskuje współrzędne próbnika.'
/**
 * PeeringDB data is already available on the `/network` page; this note is
 * informational and does not indicate a pending/gated source.
 */
export const ATLAS_PEERINGDB_SECTION_NOTE =
  'PeeringDB — dane dostępne w sekcji Sieć i miasta (AUP, użycie badawcze/niekomercyjne; bez bulk pass-on)'

/**
 * @deprecated Legacy name kept for compatibility; use
 * `ATLAS_PEERINGDB_SECTION_NOTE`. The note describes available PeeringDB data,
 * not a pending source state.
 */
export const ATLAS_PEERINGDB_PENDING = ATLAS_PEERINGDB_SECTION_NOTE

/** Probe statuses exposed by the JSON list and the MVT layer. */
export const ATLAS_STATUS_COLORS = {
  connected: '#22c55e',
  disconnected: '#f59e0b',
  abandoned: '#94a3b8',
  never_connected: '#ef4444',
  written_off: '#a855f7',
  other: '#64748b',
} as const

export type AtlasStatus = keyof typeof ATLAS_STATUS_COLORS

export const ATLAS_STATUS_LEGEND: readonly {
  status: AtlasStatus
  label: string
  color: string
}[] = (Object.keys(ATLAS_STATUS_COLORS) as AtlasStatus[]).map((status) => ({
  status,
  label: labelOf('atlasStatus', status),
  color: ATLAS_STATUS_COLORS[status],
}))

/** Normalize the API/MVT status name; anything unknown is the neutral status. */
export function normalizeAtlasStatus(value: unknown): AtlasStatus {
  switch (text(value)?.toLowerCase()) {
    case 'connected':
      return 'connected'
    case 'disconnected':
      return 'disconnected'
    case 'abandoned':
      return 'abandoned'
    case 'never connected':
    case 'never_connected':
      return 'never_connected'
    case 'written off':
    case 'written_off':
      return 'written_off'
    default:
      return 'other'
  }
}

/** Polish label for a probe status. */
export function atlasStatusLabel(value: unknown): string {
  return labelOf('atlasStatus', normalizeAtlasStatus(value))
}

/** Semantic badge tone for a probe status. */
export function atlasStatusTone(value: unknown): StatusTone {
  switch (normalizeAtlasStatus(value)) {
    case 'connected':
      return 'success'
    case 'disconnected':
      return 'warning'
    case 'never_connected':
      return 'danger'
    case 'written_off':
      return 'info'
    default:
      return 'neutral'
  }
}

/** Badge variant for a probe status. */
export function atlasStatusVariant(value: unknown) {
  switch (normalizeAtlasStatus(value)) {
    case 'connected':
      return 'success' as const
    case 'disconnected':
      return 'secondary' as const
    default:
      return 'outline' as const
  }
}

/**
 * `status_name` is stored with its source capitalization (`Connected`). The
 * expression lowercases it so the legend and popup share one mapping and an
 * unknown value stays neutral rather than transparent.
 */
export const ATLAS_STATUS_COLOR_EXPRESSION: ExpressionSpecification = [
  'match',
  ['downcase', ['coalesce', ['get', 'status'], '']],
  'connected',
  ATLAS_STATUS_COLORS.connected,
  'disconnected',
  ATLAS_STATUS_COLORS.disconnected,
  'abandoned',
  ATLAS_STATUS_COLORS.abandoned,
  'never connected',
  ATLAS_STATUS_COLORS.never_connected,
  'written off',
  ATLAS_STATUS_COLORS.written_off,
  ATLAS_STATUS_COLORS.other,
] as unknown as ExpressionSpecification

function text(value: unknown): string | null {
  if (value === null || value === undefined) {
    return null
  }

  if (typeof value === 'string') {
    const trimmed = value.trim()

    return trimmed === '' ? null : trimmed
  }

  if (typeof value === 'number') {
    return Number.isFinite(value) ? String(value) : null
  }

  if (typeof value === 'boolean') {
    return String(value)
  }

  return null
}

function numberOrNull(value: unknown): number | null {
  if (value === null || value === undefined || value === '') {
    return null
  }

  const number = typeof value === 'number' ? value : Number(value)

  return Number.isFinite(number) ? number : null
}

function booleanOrNull(value: unknown): boolean | null {
  if (typeof value === 'boolean') {
    return value
  }

  if (value === 1 || value === '1' || value === 'true') {
    return true
  }

  if (value === 0 || value === '0' || value === 'false') {
    return false
  }

  return null
}

/** Polish label for a known RIPE Atlas source tag; free-form tags stay intact. */
export function atlasTagLabel(value: unknown): string {
  const raw = text(value)

  if (raw === null) {
    return EMPTY_VALUE
  }

  const normalized = raw.toLowerCase()

  return isKnownLabel('atlasTag', normalized)
    ? labelOf('atlasTag', normalized)
    : raw
}

/**
 * Join public tag names. The JSON API returns an array, while the MVT flattens
 * the same values into a comma-joined string; known source tags are
 * translated, and duplicates are removed so a slug/name pair cannot appear
 * twice.
 */
export function formatAtlasTags(value: unknown): string {
  const values = Array.isArray(value)
    ? value
    : typeof value === 'string'
      ? value.split(',')
      : []

  const unique = [
    ...new Set(
      values
        .map((tag) => text(tag))
        .filter((tag): tag is string => tag !== null)
        .map((tag) => atlasTagLabel(tag)),
    ),
  ]

  return unique.length > 0 ? unique.join(', ') : EMPTY_VALUE
}

/**
 * Format the stored `total_uptime` seconds. The MVT sends the value as text,
 * the JSON list as a number; both render the same compact duration.
 */
export function formatAtlasUptime(value: unknown): string {
  const seconds = numberOrNull(value)

  if (seconds === null || seconds < 0) {
    return EMPTY_VALUE
  }

  const total = Math.floor(seconds)
  const days = Math.floor(total / 86_400)
  const hours = Math.floor((total % 86_400) / 3_600)
  const minutes = Math.floor((total % 3_600) / 60)
  const rest = total % 60
  const parts: string[] = []

  if (days > 0) {
    parts.push(`${days} d`)
  }
  if (hours > 0) {
    parts.push(`${hours} h`)
  }
  if (minutes > 0) {
    parts.push(`${minutes} min`)
  }
  if (parts.length === 0) {
    parts.push(`${rest} s`)
  }

  return parts.join(' ')
}

/**
 * Approximate list location. A probe without coordinates still shows its
 * country; a probe without either stays an em dash, never a fake point.
 */
export function formatAtlasLocation(
  lat: unknown,
  lon: unknown,
  countryCode: unknown,
): string {
  const country = text(countryCode)?.toUpperCase() ?? null
  const latitude = numberOrNull(lat)
  const longitude = numberOrNull(lon)
  const coordinates =
    latitude !== null && longitude !== null
      ? `${latitude.toFixed(2)}, ${longitude.toFixed(2)}`
      : null

  if (coordinates && country) {
    return `${coordinates} · ${country}`
  }

  return coordinates ?? country ?? EMPTY_VALUE
}

/** Public RIPE Atlas probe page, or null when the tile has no usable id. */
export function atlasProbeExternalUrl(probeId: unknown): string | null {
  const id = numberOrNull(probeId)

  if (id === null || !Number.isInteger(id) || id <= 0) {
    return null
  }

  return `${ATLAS_EXTERNAL_URL_PREFIX}${id}/`
}

const HTML_ESCAPES: Record<string, string> = {
  '&': '&amp;',
  '<': '&lt;',
  '>': '&gt;',
  '"': '&quot;',
  "'": '&#39;',
}

function escapeHtml(value: unknown): string {
  const raw = text(value)

  if (raw === null) {
    return EMPTY_VALUE
  }

  return raw.replace(/[&<>"']/g, (character) => HTML_ESCAPES[character] ?? character)
}

function popupRowsHtml(rows: [string, string][]): string {
  return rows
    .map(([label, value]) => `<dt>${escapeHtml(label)}</dt><dd>${escapeHtml(value)}</dd>`)
    .join('')
}

/** Polish tile rows shared by the map popup and accessible feature panel. */
export function atlasProbeDetailRows(
  properties: Record<string, unknown>,
): [string, string][] {
  const rows: [string, string][] = []
  const probeId = text(properties.probe_id)
  const status = text(properties.status)
  const asn =
    numberOrNull(properties.asn) ?? numberOrNull(properties.asn_v4) ?? numberOrNull(properties.asn_v6)
  const anchor = booleanOrNull(properties.is_anchor)
  const tags = formatAtlasTags(properties.tags)
  const country = text(properties.country_code)?.toUpperCase() ?? null
  const firstConnected = formatDateTime(
    text(properties.first_connected) ?? null,
  )
  const lastConnected = formatDateTime(text(properties.last_connected) ?? null)
  const uptime = formatAtlasUptime(properties.total_uptime)

  if (probeId !== null) {
    rows.push(['ID', probeId])
  }
  if (status !== null) {
    rows.push(['Status', atlasStatusLabel(status)])
  }
  if (asn !== null) {
    rows.push(['ASN', String(asn)])
  }
  if (anchor !== null) {
    rows.push([ATLAS_ANCHOR_LABEL, anchor ? 'Tak' : 'Nie'])
  }
  if (tags !== EMPTY_VALUE) {
    rows.push(['Tagi', tags])
  }
  if (country !== null) {
    rows.push(['Kraj', country])
  }
  if (firstConnected !== EMPTY_VALUE) {
    rows.push(['Pierwsze połączenie', firstConnected])
  }
  if (lastConnected !== EMPTY_VALUE) {
    rows.push(['Ostatnie połączenie', lastConnected])
  }
  if (uptime !== EMPTY_VALUE) {
    rows.push(['Czas działania', uptime])
  }
  rows.push(['Atrybucja', ATLAS_ATTRIBUTION])

  return rows
}

/**
 * Popup for one `atlas_probes` feature. Only the enriched MVT properties are
 * read: probe id, status, ASN v4, anchor flag, tags, country, first/last
 * connection and total uptime. Absent source values are hidden, never
 * rendered as invented coordinates or dates.
 */
export function atlasProbePopupHtml(
  properties: Record<string, unknown>,
): string {
  const rows = atlasProbeDetailRows(properties)
  const externalUrl = atlasProbeExternalUrl(properties.probe_id)

  const link = externalUrl
    ? `<p class="rf-popup__link"><a href="${escapeHtml(
        externalUrl,
      )}" target="_blank" rel="noopener noreferrer">Profil w RIPE Atlas</a></p>`
    : ''

  return (
    `<div class="rf-popup"><dl>${popupRowsHtml(rows)}</dl>` +
    link +
    `<p class="rf-popup__warning">${escapeHtml(
      ATLAS_APPROXIMATE_NOTE,
    )}</p></div>`
  )
}
