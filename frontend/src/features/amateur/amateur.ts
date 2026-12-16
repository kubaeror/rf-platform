import type { ExpressionSpecification } from '@maplibre/maplibre-gl-style-spec'

import type { StatusTone } from '@/components/data/status-badge'
import { apiFetch } from '@/lib/api'
import {
  EMPTY_VALUE,
  formatDateTime,
  formatFrequencyHz,
} from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type { AmateurNode } from '@/types/api'

/** Default country scope for amateur nodes and reflectors (Poland-first). */
export const AMATEUR_COUNTRY_DEFAULT = 'PL'
export const AMATEUR_COUNTRY_ALL = 'all'

/** Modes decoded from the PZK mode bitmask and exposed by the summary API. */
export const AMATEUR_MODES = [
  'FM',
  'D-STAR',
  'ATV',
  'DMR',
  'P25',
  'C4FM',
  'TETRA',
  'M17',
  'AllStar',
] as const

export const AMATEUR_STATUSES = [
  'on_air',
  'off_air',
  'unknown',
  'testing',
  'building',
  'planned',
] as const

export const AMATEUR_SEGMENTS = [
  'talkgroups',
  'nodes',
  'reflectors',
] as const

export type AmateurSegment = (typeof AMATEUR_SEGMENTS)[number]

/**
 * Exact Phase C8a source attributions. PZK is private/non-commercial only;
 * AllStar is CC BY-SA 4.0; M17 is CC BY 4.0 with data provided by DVRef.
 * DVRef itself is a disabled, pending source and never a data attribution.
 */
export const AMATEUR_PZK_ATTRIBUTION = 'Dane: przemienniki.net / PZK'
export const AMATEUR_BRANDMEISTER_ATTRIBUTION = 'Dane: BrandMeister'
export const AMATEUR_ALLSTAR_ATTRIBUTION =
  'Dane: AllStarLink (CC BY-SA 4.0)'
export const AMATEUR_M17_ATTRIBUTION =
  'M17 Project hostfiles (CC BY 4.0); data provided by DVRef'

export const AMATEUR_ATTRIBUTIONS: Record<string, string> = {
  PZK: AMATEUR_PZK_ATTRIBUTION,
  BRANDMEISTER: AMATEUR_BRANDMEISTER_ATTRIBUTION,
  ALLSTAR: AMATEUR_ALLSTAR_ATTRIBUTION,
  M17: AMATEUR_M17_ATTRIBUTION,
}

/** DVRef is seeded disabled until a licensed callsign is configured. */
export const AMATEUR_DVREF_PENDING =
  'DVRef YSF reflectors — źródło wyłączone, oczekuje na znak wywoławczy.'

export const AMATEUR_LAYER_LABEL = 'Repeatery społecznościowe'

/** Status colours for the PZK MVT `status` property. */
export const AMATEUR_STATUS_COLORS = {
  on_air: '#22c55e',
  off_air: '#94a3b8',
  unknown: '#64748b',
  testing: '#f59e0b',
  building: '#38bdf8',
  planned: '#a78bfa',
} as const

export type AmateurStatus = keyof typeof AMATEUR_STATUS_COLORS

const AMATEUR_STATUS_LABELS: Record<AmateurStatus, string> = {
  on_air: 'Na powietrzu',
  off_air: 'Wyłączony',
  unknown: 'Nieznany',
  testing: 'Testy',
  building: 'W budowie',
  planned: 'Planowany',
}

export const AMATEUR_STATUS_LEGEND: readonly {
  status: AmateurStatus
  label: string
  color: string
}[] = (
  Object.keys(AMATEUR_STATUS_COLORS) as AmateurStatus[]
).map((status) => ({
  status,
  label: AMATEUR_STATUS_LABELS[status],
  color: AMATEUR_STATUS_COLORS[status],
}))

/**
 * Circle colour expression for `amateur_nodes` (PZK only).
 *
 * Deliberate choice: colour by `status`, not by mode. PZK rows are multi-mode
 * (`modes` can contain FM, DMR, D-STAR, …), so a single mode colour would either
 * hide the other modes or need one marker per mode. Status is a single decoded
 * dimension and gives the map a stable, unambiguous legend; the popup lists all
 * modes (and renders `Nieznane` when the mask carried none).
 */
export const AMATEUR_STATUS_COLOR_EXPRESSION: ExpressionSpecification = [
  'match',
  ['get', 'status'],
  'on_air',
  AMATEUR_STATUS_COLORS.on_air,
  'off_air',
  AMATEUR_STATUS_COLORS.off_air,
  'testing',
  AMATEUR_STATUS_COLORS.testing,
  'building',
  AMATEUR_STATUS_COLORS.building,
  'planned',
  AMATEUR_STATUS_COLORS.planned,
  AMATEUR_STATUS_COLORS.unknown,
] as unknown as ExpressionSpecification

/** Polish label for a decoded PZK status. */
export function amateurStatusLabel(status: string | null | undefined): string {
  return labelOf('amateurStatus', status)
}

/** Semantic badge tone for a decoded PZK status. */
export function amateurStatusTone(
  status: string | null | undefined,
): StatusTone {
  if (status === 'on_air') {
    return 'success'
  }

  if (status === 'building' || status === 'testing') {
    return 'warning'
  }

  if (status === 'planned') {
    return 'info'
  }

  return 'neutral'
}

/** Badge variant for a decoded PZK status. */
export function amateurStatusVariant(status: string | null | undefined) {
  if (status === 'on_air') {
    return 'success' as const
  }

  if (status === 'off_air') {
    return 'secondary' as const
  }

  return 'outline' as const
}

/**
 * Join modes for display. The MVT flattens `text[]` to a comma-joined string,
 * while the JSON API returns an array. A row with no decoded modes is unknown,
 * never an empty badge list.
 */
export function formatAmateurModes(
  modes: string[] | string | null | undefined,
): string {
  const values = Array.isArray(modes) ? modes : (modes ?? '').split(',')
  const unique = [
    ...new Set(
      values.map((mode) => mode.trim()).filter((mode) => mode !== ''),
    ),
  ]

  return unique.length > 0 ? unique.join(', ') : 'Nieznane'
}

const MHZ_FORMAT = new Intl.NumberFormat('pl-PL', {
  minimumFractionDigits: 3,
  maximumFractionDigits: 6,
})

/** Format a signed repeater offset in MHz, preserving the direction. */
export function formatAmateurOffsetHz(
  offsetHz: number | null | undefined,
): string {
  if (
    offsetHz === null ||
    offsetHz === undefined ||
    !Number.isFinite(offsetHz)
  ) {
    return EMPTY_VALUE
  }

  if (offsetHz === 0) {
    return '0 MHz'
  }

  const sign = offsetHz > 0 ? '+' : '-'

  return `${sign}${MHZ_FORMAT.format(Math.abs(offsetHz) / 1_000_000)} MHz`
}

/** Derive the RX frequency from the stored TX and signed offset. */
export function formatAmateurRxHz(
  freqHz: number | null | undefined,
  offsetHz: number | null | undefined,
): string {
  if (freqHz === null || freqHz === undefined || !Number.isFinite(freqHz)) {
    return EMPTY_VALUE
  }

  if (offsetHz === null || offsetHz === undefined || !Number.isFinite(offsetHz)) {
    return formatFrequencyHz(freqHz)
  }

  return formatFrequencyHz(freqHz + offsetHz)
}

/** Prefer a human location, falling back to the stored point. */
export function formatAmateurLocation(
  locationText: string | null | undefined,
  lat: number | null | undefined,
  lon: number | null | undefined,
): string {
  if (locationText) {
    return locationText
  }

  if (
    lat === null ||
    lat === undefined ||
    lon === null ||
    lon === undefined ||
    !Number.isFinite(lat) ||
    !Number.isFinite(lon)
  ) {
    return EMPTY_VALUE
  }

  return `${lat.toFixed(5)}, ${lon.toFixed(5)}`
}

/** The source update time, falling back to the ingest timestamp. */
export function formatAmateurUpdated(
  lastSeenAt: string | null | undefined,
  fetchedAt: string | null | undefined,
): string {
  return formatDateTime(lastSeenAt ?? fetchedAt)
}

const HTML_ESCAPES: Record<string, string> = {
  '&': '&amp;',
  '<': '&lt;',
  '>': '&gt;',
  '"': '&quot;',
  "'": '&#39;',
}

function escapeHtml(value: unknown): string {
  if (value === null || value === undefined || value === '') {
    return EMPTY_VALUE
  }

  return String(value).replace(/[&<>"']/g, (character) => {
    return HTML_ESCAPES[character] ?? character
  })
}

function popupRowsHtml(rows: [string, unknown][]): string {
  return rows
    .map(([label, value]) => {
      return `<dt>${escapeHtml(label)}</dt><dd>${escapeHtml(value)}</dd>`
    })
    .join('')
}

function numberOrNull(value: unknown): number | null {
  if (value === null || value === undefined || value === '') {
    return null
  }

  const number = typeof value === 'number' ? value : Number(value)

  return Number.isFinite(number) ? number : null
}

function rowText(value: unknown): string {
  if (value === null || value === undefined || value === '') {
    return EMPTY_VALUE
  }

  return String(value)
}

/** Polish rows shared by the map popup and accessible feature panel. */
export function amateurNodeDetailRows(
  properties: Record<string, unknown>,
  detail?: AmateurNode | null,
): [string, string][] {
  const modes = formatAmateurModes(
    (properties.modes as string | undefined) ?? detail?.modes,
  )
  const freqHz = numberOrNull(properties.freq_hz ?? detail?.freq_hz)
  const offsetHz = numberOrNull(properties.offset_hz ?? detail?.offset_hz)
  const status =
    (properties.status as string | undefined) ?? detail?.status ?? null

  return [
    ['Znak wywoławczy', rowText(properties.callsign ?? detail?.callsign)],
    ['Nazwa', rowText(properties.name ?? detail?.name)],
    ['Sieć', rowText(detail?.network_name ?? 'PZK')],
    ['Tryby', modes],
    ['TX', formatFrequencyHz(freqHz)],
    ['RX', formatAmateurRxHz(freqHz, offsetHz)],
    ['Przesunięcie', formatAmateurOffsetHz(offsetHz)],
    ['Status', amateurStatusLabel(status)],
    [
      'Lokalizacja',
      formatAmateurLocation(
        detail?.location_text,
        detail?.lat,
        detail?.lon,
      ),
    ],
    [
      'Aktualizacja',
      formatAmateurUpdated(detail?.last_seen_at, detail?.fetched_at),
    ],
    ['Atrybucja', detail?.attribution ?? AMATEUR_PZK_ATTRIBUTION],
  ]
}

/**
 * Popup for one PZK repeater. The MVT carries callsign, name, modes, status and
 * frequencies; the detail fetch adds the network name, location, updated time
 * and provenance. The attribution is always the exact PZK string.
 */
export function amateurNodePopupHtml(
  properties: Record<string, unknown>,
  detail?: AmateurNode | null,
): string {
  const attribution = detail?.attribution ?? AMATEUR_PZK_ATTRIBUTION
  const rows = amateurNodeDetailRows(properties, detail)

  return (
    `<div class="rf-popup"><dl>${popupRowsHtml(rows)}</dl>` +
    `<p class="rf-popup__warning">${escapeHtml(attribution)}</p></div>`
  )
}

/** Fetch the provenance and detail fields omitted from the MVT properties. */
export function fetchAmateurNodeDetail(
  network: string,
  externalId: string,
): Promise<AmateurNode> {
  return apiFetch<AmateurNode>(
    `/api/v1/amateur/nodes/${encodeURIComponent(network)}/${encodeURIComponent(externalId)}`,
  )
}
