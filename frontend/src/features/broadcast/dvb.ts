import type { ExpressionSpecification } from '@maplibre/maplibre-gl-style-spec'

import { apiFetch } from '@/lib/api'
import { EMPTY_VALUE, formatFrequencyHz } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type { BroadcastSiteDetail } from '@/types/api'

import {
  DAB_VOIVODESHIPS,
  formatDabErp,
  formatDabValidRange,
} from './dab'

/**
 * Exact attribution required by the UKE CC BY 4.0 terms (Global Constraints
 * of Phase C11b). The source is transformed by the platform, so the note must
 * stay part of every DVB-T surface.
 */
export const DVB_ATTRIBUTION =
  'Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji telewizyjnych pracujących w służbie radiodyfuzyjnej (DVB-T/T2), CC BY 4.0; dane przetworzone przez RF Platform.'
export const DVB_LICENSE = 'CC BY 4.0'
export const DVB_SOURCE_URL = 'https://dane.gov.pl/pl/dataset/994'
export const DVB_SOURCE_LINK_LABEL = 'dane.gov.pl — zbiór 994'
export const DVB_PROCESSED_NOTE = 'dane przetworzone'
export const DVB_LAYER_LABEL = 'Telewizja DVB-T'

/** Scope colours, deliberately distinct from the DAB+ palette. */
export const DVB_SCOPE_COLORS = {
  national: '#0ea5e9',
  local: '#84cc16',
  experimental: '#f472b6',
  cross_border: '#a78bfa',
  unknown: '#94a3b8',
} as const

export type DvbScope = keyof typeof DVB_SCOPE_COLORS

/**
 * Legend entries. The map contract has no scope property, so UKE network
 * labels drive the colour; `Inna` covers a label that matches no known layer.
 */
export const DVB_SCOPE_LEGEND: readonly {
  scope: DvbScope
  label: string
  color: string
}[] = [
  {
    scope: 'national',
    label: 'Krajowa (MUX)',
    color: DVB_SCOPE_COLORS.national,
  },
  {
    scope: 'local',
    label: 'Lokalna (MUXL)',
    color: DVB_SCOPE_COLORS.local,
  },
  {
    scope: 'experimental',
    label: 'Eksperymentalna',
    color: DVB_SCOPE_COLORS.experimental,
  },
  {
    scope: 'cross_border',
    label: 'Przygraniczna (MUX Litwa)',
    color: DVB_SCOPE_COLORS.cross_border,
  },
  {
    scope: 'unknown',
    label: 'Inna',
    color: DVB_SCOPE_COLORS.unknown,
  },
]

/**
 * Classify a UKE DVB multiplex label. The tile carries comma-joined labels and
 * the map expression gives experimental precedence over every other scope, so
 * the classifier checks `EKSPERYMENT` first: experimental, cross-border, local,
 * national, otherwise unknown.
 */
export function dvbNetworkScope(
  label: string | null | undefined,
): DvbScope {
  const normalised = (label ?? '').trim().toUpperCase()

  if (normalised.includes('EKSPERYMENT')) {
    return 'experimental'
  }
  if (normalised.includes('MUX LITWA')) {
    return 'cross_border'
  }
  if (normalised.startsWith('MUXL')) {
    return 'local'
  }
  if (normalised.startsWith('MUX')) {
    return 'national'
  }

  return 'unknown'
}

/** Polish label for a DVB scope, used by the list and its filters. */
export function dvbScopeLabel(scope: string | null | undefined): string {
  if (!scope) {
    return labelOf('dvbScope', 'unknown')
  }

  return labelOf('dvbScope', scope)
}

function networkContains(token: string): unknown[] {
  return [
    'in',
    token,
    ['upcase', ['coalesce', ['get', 'network'], '']],
  ]
}

/**
 * Circle colour expression for `broadcast_dvb_sites`. A site can carry more
 * than one network label; experimental wins, then cross-border, local and
 * national, so a mixed site is painted by the highest-precedence label.
 *
 * The conditions are nested `case` pairs. They must never be spread into the
 * outer `case`: that would put the `"in"` operator in a condition slot and
 * MapLibre would reject the whole circle layer.
 */
export const DVB_SCOPE_COLOR_EXPRESSION: ExpressionSpecification = [
  'case',
  networkContains('EKSPERYMENT'),
  DVB_SCOPE_COLORS.experimental,
  networkContains('MUX LITWA'),
  DVB_SCOPE_COLORS.cross_border,
  networkContains('MUXL'),
  DVB_SCOPE_COLORS.local,
  networkContains('MUX'),
  DVB_SCOPE_COLORS.national,
  DVB_SCOPE_COLORS.unknown,
] as unknown as ExpressionSpecification

const BANDWIDTH_FORMAT = new Intl.NumberFormat('pl-PL', {
  maximumFractionDigits: 3,
})

/** Format a transmitter bandwidth in hertz as whole megahertz. */
export function formatDvbBandwidth(hz: number | null | undefined): string {
  if (hz === null || hz === undefined || !Number.isFinite(hz) || hz <= 0) {
    return EMPTY_VALUE
  }

  return `${BANDWIDTH_FORMAT.format(hz / 1_000_000)} MHz`
}

/** Format a site-level maximum ERP in watts; missing data stays an em dash. */
export function formatDvbErp(watts: number | null | undefined): string {
  return formatDabErp(watts)
}

/** Format the union of current permit validity windows as `from – to`. */
export function formatDvbValidRange(
  transmitters: BroadcastSiteDetail['transmitters'],
): string {
  return formatDabValidRange(transmitters)
}

function uniqueJoined(
  values: (string | null | undefined)[],
  separator = ', ',
): string {
  const unique = [
    ...new Set(values.filter((value): value is string => Boolean(value))),
  ]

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
      'System',
      uniqueJoined(transmitters.map((row) => row.system)),
    ],
    [
      'Szerokość',
      uniqueJoined(
        transmitters.map((row) => formatDvbBandwidth(row.bandwidth_hz)),
      ),
    ],
    [
      'Polaryzacja',
      uniqueJoined(transmitters.map((row) => row.polarization)),
    ],
    ['Ważność', formatDvbValidRange(transmitters)],
  ]
}

function rowText(value: unknown): string {
  if (value === null || value === undefined || value === '') {
    return EMPTY_VALUE
  }

  return String(value)
}

/** Polish tile rows shared by the map popup and accessible feature panel. */
export function dvbSiteDetailRows(
  properties: Record<string, unknown>,
): [string, string][] {
  return [
    ['Stacja', rowText(properties.name)],
    ['UKE ID', rowText(properties.external_id)],
    ['Województwo', rowText(properties.voivodeship)],
    ['Sieci', rowText(properties.network)],
    ['Bloki', rowText(properties.block)],
    ['ERP (maks.)', formatDvbErp(numberOrNull(properties.erp))],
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
 * Popup for one current DVB-T/T2 site. The MVT carries the site summary;
 * detail (frequency, system, bandwidth, polarization and permit validity) is
 * fetched separately and passed back without replacing the base popup.
 */
export function dvbSitePopupHtml(
  properties: Record<string, unknown>,
  detail?: BroadcastSiteDetail | null,
): string {
  const rows = dvbSiteDetailRows(properties)

  if (detail) {
    rows.push(...detailRows(detail))
  }

  rows.push(['Licencja', DVB_LICENSE])

  return (
    `<div class="rf-popup"><dl>${popupRowsHtml(rows)}</dl>` +
    `<p class="rf-popup__warning">${escapeHtml(DVB_ATTRIBUTION)}</p>` +
    `<p class="rf-popup__source"><a href="${DVB_SOURCE_URL}" ` +
    `target="_blank" rel="noreferrer">${DVB_SOURCE_LINK_LABEL}</a></p>` +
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
export function fetchDvbSiteDetail(
  id: string | number,
): Promise<BroadcastSiteDetail> {
  return apiFetch<BroadcastSiteDetail>(
    `/api/v1/broadcast/dvb/sites/${encodeURIComponent(String(id))}`,
  )
}

/** The 16 canonical voivodeship values used by UKE and the site filter. */
export const DVB_VOIVODESHIPS = DAB_VOIVODESHIPS

/** Filterable DVB scopes in legend order. */
export const DVB_SCOPE_FILTERS = [
  'national',
  'local',
  'experimental',
  'cross_border',
] as const
