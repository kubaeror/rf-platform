import type { ExpressionSpecification } from '@maplibre/maplibre-gl-style-spec'

import { apiFetch } from '@/lib/api'
import { EMPTY_VALUE, formatDate, formatFrequencyHz } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type { BroadcastSiteDetail, BroadcastTransmitter } from '@/types/api'

/**
 * Exact attribution required by the UKE CC BY 4.0 terms (Global Constraints
 * of Phase C11a). The source is transformed by the platform, so the note must
 * stay part of every map/list surface.
 */
export const DAB_ATTRIBUTION =
  'Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji radiofonicznych pracujących w służbie radiodyfuzyjnej (DAB+), CC BY 4.0; dane przetworzone przez RF Platform.'
export const DAB_LICENSE = 'CC BY 4.0'
export const DAB_SOURCE_URL = 'https://dane.gov.pl/pl/dataset/723'
export const DAB_SOURCE_LINK_LABEL = 'dane.gov.pl — zbiór 723'
export const DAB_PROCESSED_NOTE = 'dane przetworzone'
export const DAB_LAYER_LABEL = 'Radiofonia DAB+'

/** Scope colours, deliberately distinct from the other open-data layers. */
export const DAB_SCOPE_COLORS = {
  national: '#f59e0b',
  regional: '#38bdf8',
  local: '#a3e635',
  experimental: '#f472b6',
  unknown: '#94a3b8',
} as const

export type DabScope = keyof typeof DAB_SCOPE_COLORS

/**
 * Legend entries. The map contract has no scope property, so UKE network
 * labels drive the colour; `Inna` covers a label that matches no known layer.
 */
export const DAB_SCOPE_LEGEND: readonly {
  scope: DabScope
  label: string
  color: string
}[] = [
  {
    scope: 'national',
    label: 'Krajowa (MUXR3)',
    color: DAB_SCOPE_COLORS.national,
  },
  {
    scope: 'regional',
    label: 'Regionalna',
    color: DAB_SCOPE_COLORS.regional,
  },
  {
    scope: 'local',
    label: 'Lokalna (MUXRL)',
    color: DAB_SCOPE_COLORS.local,
  },
  {
    scope: 'experimental',
    label: 'Eksperymentalna (MUXR-Exp)',
    color: DAB_SCOPE_COLORS.experimental,
  },
  {
    scope: 'unknown',
    label: 'Inna',
    color: DAB_SCOPE_COLORS.unknown,
  },
]

/**
 * Classify a UKE multiplex label. The tile carries comma-joined labels, so the
 * map expression mirrors this precedence: experimental, national, local,
 * regional, otherwise unknown.
 */
export function dabNetworkScope(
  label: string | null | undefined,
): DabScope {
  const normalised = (label ?? '').toUpperCase()

  if (normalised.includes('MUXR-EXP') || normalised.includes('EKSPERYM')) {
    return 'experimental'
  }
  if (normalised.includes('MUXR3')) {
    return 'national'
  }
  if (normalised.includes('MUXRL')) {
    return 'local'
  }
  if (normalised.includes('REGIONAL')) {
    return 'regional'
  }

  return 'unknown'
}

/** Polish label for a DAB scope, used by the list and its filters. */
export function dabScopeLabel(scope: string | null | undefined): string {
  if (!scope) {
    return labelOf('dabScope', 'unknown')
  }

  return labelOf('dabScope', scope)
}

function networkTokenCase(token: string): unknown[] {
  return [
    'in',
    token,
    ['upcase', ['coalesce', ['get', 'network'], '']],
  ]
}

/** Experimental labels can come from MUXR-Exp or an "Eksperymentalnie" permit. */
function experimentalTokenCase(): unknown[] {
  return [
    'any',
    networkTokenCase('MUXR-EXP'),
    networkTokenCase('EKSPERYM'),
  ]
}

/**
 * Circle colour expression for `broadcast_sites`. A site can carry more than
 * one network label; experimental wins, then national, local and regional, so
 * a mixed site is painted by the highest-precedence label.
 *
 * The conditions are nested `case` pairs. They must never be spread into the
 * outer `case`: that would put the `"in"` operator in a condition slot and
 * MapLibre would reject the whole circle layer.
 */
export const DAB_SCOPE_COLOR_EXPRESSION: ExpressionSpecification = [
  'case',
  experimentalTokenCase(),
  DAB_SCOPE_COLORS.experimental,
  networkTokenCase('MUXR3'),
  DAB_SCOPE_COLORS.national,
  networkTokenCase('MUXRL'),
  DAB_SCOPE_COLORS.local,
  networkTokenCase('REGIONAL'),
  DAB_SCOPE_COLORS.regional,
  DAB_SCOPE_COLORS.unknown,
] as unknown as ExpressionSpecification

const ERP_FORMAT = new Intl.NumberFormat('pl-PL', {
  maximumFractionDigits: 3,
})

/** Format a site-level maximum ERP in watts; missing data stays an em dash. */
export function formatDabErp(watts: number | null | undefined): string {
  if (watts === null || watts === undefined || !Number.isFinite(watts)) {
    return EMPTY_VALUE
  }
  if (watts < 0) {
    return EMPTY_VALUE
  }
  if (watts >= 1_000) {
    return `${ERP_FORMAT.format(watts / 1_000)} kW`
  }

  return `${ERP_FORMAT.format(watts)} W`
}

function sortedBoundaries(
  transmitters: BroadcastTransmitter[],
  key: 'valid_from' | 'valid_to',
): string[] {
  return transmitters
    .map((transmitter) => transmitter[key])
    .filter((value): value is string => Boolean(value))
    .sort()
}

/**
 * Format the union of current permit validity windows as `from – to`, using
 * the source dates without inventing a validity for a missing boundary.
 */
export function formatDabValidRange(
  transmitters: BroadcastTransmitter[],
): string {
  const from = sortedBoundaries(transmitters, 'valid_from')[0]
  const to = sortedBoundaries(transmitters, 'valid_to').at(-1)

  if (from && to) {
    return `${formatDate(from)} – ${formatDate(to)}`
  }
  if (from) {
    return `od ${formatDate(from)}`
  }
  if (to) {
    return `do ${formatDate(to)}`
  }

  return EMPTY_VALUE
}

function uniqueJoined(
  values: (string | null | undefined)[],
  separator = ', ',
): string {
  const unique = [...new Set(values.filter((value): value is string => Boolean(value)))]

  return unique.length > 0 ? unique.join(separator) : EMPTY_VALUE
}

function detailRows(detail: BroadcastSiteDetail): [string, string][] {
  const transmitters = detail.transmitters

  return [
    [
      'Częstotliwości',
      uniqueJoined(transmitters.map((row) => formatFrequencyHz(row.frequency_hz))),
    ],
    [
      'Polaryzacja',
      uniqueJoined(transmitters.map((row) => row.polarization)),
    ],
    ['Ważność', formatDabValidRange(transmitters)],
  ]
}

function rowText(value: unknown): string {
  if (value === null || value === undefined || value === '') {
    return EMPTY_VALUE
  }

  return String(value)
}

/** Polish tile rows shared by the map popup and accessible feature panel. */
export function dabSiteDetailRows(
  properties: Record<string, unknown>,
): [string, string][] {
  return [
    ['Stacja', rowText(properties.name)],
    ['UKE ID', rowText(properties.external_id)],
    ['Województwo', rowText(properties.voivodeship)],
    ['Sieci', rowText(properties.network)],
    ['Bloki', rowText(properties.block)],
    ['ERP (maks.)', formatDabErp(numberOrNull(properties.erp))],
    ['Nadajniki', rowText(properties.transmitter_count)],
  ]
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

/**
 * Popup for one current DAB+ site. The MVT carries the site summary; detail
 * (frequency, polarization and permit validity) is fetched separately and
 * passed back without replacing the base popup until it arrives.
 */
export function dabSitePopupHtml(
  properties: Record<string, unknown>,
  detail?: BroadcastSiteDetail | null,
): string {
  const rows = dabSiteDetailRows(properties)

  if (detail) {
    rows.push(...detailRows(detail))
  }

  rows.push(['Licencja', DAB_LICENSE])

  return (
    `<div class="rf-popup"><dl>${popupRowsHtml(rows)}</dl>` +
    `<p class="rf-popup__warning">${escapeHtml(DAB_ATTRIBUTION)}</p>` +
    `<p class="rf-popup__source"><a href="${DAB_SOURCE_URL}" ` +
    `target="_blank" rel="noreferrer">${DAB_SOURCE_LINK_LABEL}</a></p>` +
    `</div>`
  )
}

function numberOrNull(value: unknown): number | null {
  if (value === null || value === undefined || value === '') {
    return null
  }

  const number = typeof value === 'number' ? value : Number(value)

  return Number.isFinite(number) ? number : null
}

/** Fetch the current transmitters used to enrich a site popup. */
export function fetchDabSiteDetail(
  id: string | number,
): Promise<BroadcastSiteDetail> {
  return apiFetch<BroadcastSiteDetail>(
    `/api/v1/broadcast/dab/sites/${encodeURIComponent(String(id))}`,
  )
}

/** The 16 canonical voivodeship values used by UKE and the site filter. */
export const DAB_VOIVODESHIPS = [
  'DOLNOŚLĄSKIE',
  'KUJAWSKO-POMORSKIE',
  'LUBELSKIE',
  'LUBUSKIE',
  'ŁÓDZKIE',
  'MAŁOPOLSKIE',
  'MAZOWIECKIE',
  'OPOLSKIE',
  'PODKARPACKIE',
  'PODLASKIE',
  'POMORSKIE',
  'ŚLĄSKIE',
  'ŚWIĘTOKRZYSKIE',
  'WARMIŃSKO-MAZURSKIE',
  'WIELKOPOLSKIE',
  'ZACHODNIOPOMORSKIE',
] as const

/** Filterable DAB scopes in legend order. */
export const DAB_SCOPE_FILTERS = [
  'national',
  'regional',
  'local',
  'experimental',
] as const
