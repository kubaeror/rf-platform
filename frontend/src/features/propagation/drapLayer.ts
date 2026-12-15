import type { ExpressionSpecification } from '@maplibre/maplibre-gl-style-spec'

import { POLAND_BOUNDS } from '@/features/map/mapConfig'

import { formatCoordinate, formatHafMhz, formatUtcDateTime } from './format'

/** D-RAP values are HAF MHz, not absorption decibels. */
export const DRAP_HAF_LEGEND_LABEL = 'HAF for 1 dB absorption (MHz)'

/** GeoJSON source and fill layer identifiers for the D-RAP overlay. */
export const DRAP_SOURCE_ID = 'drap_haf'
export const DRAP_LAYER_ID = 'drap_haf-fill'

/** Poland's bounding box; the D-RAP API clips cells to this area. */
export const DRAP_POLAND_BBOX = POLAND_BOUNDS.join(',')

/** The API `step` is a stride multiplier; 1 means every grid cell. */
export const DRAP_GRID_STEP = 1

/** Build the clipped D-RAP HAF grid URL. Commas are valid in a query value. */
export function buildDrapGridUrl(
  bbox: string = DRAP_POLAND_BBOX,
  step: number = DRAP_GRID_STEP,
): string {
  return `/api/v1/propagation/drap/grid?bbox=${bbox}&step=${step}`
}

export const DRAP_COLOURS = {
  transparent: 'rgba(0,0,0,0)',
  yellow: '#facc15',
  orange: '#fb923c',
  red: '#ef4444',
  magenta: '#d946ef',
  purple: '#7e22ce',
} as const

/** Colour thresholds shared by the MapLibre expression and the legend. */
export const DRAP_LEGEND = [
  { label: '0–3', colour: DRAP_COLOURS.transparent, note: 'brak' },
  { label: '3–5', colour: DRAP_COLOURS.yellow, note: 'niskie' },
  { label: '5–7', colour: DRAP_COLOURS.orange, note: 'umiarkowane' },
  { label: '7–10', colour: DRAP_COLOURS.red, note: 'wysokie' },
  { label: '10–15', colour: DRAP_COLOURS.magenta, note: 'bardzo wysokie' },
  { label: '15+', colour: DRAP_COLOURS.purple, note: 'ekstremalne' },
] as const

/** JS mirror of the map expression, used by the legend and tests. */
export function drapColorForHaf(hafMhz: number): string {
  if (!Number.isFinite(hafMhz) || hafMhz < 3) {
    return DRAP_COLOURS.transparent
  }
  if (hafMhz < 5) {
    return DRAP_COLOURS.yellow
  }
  if (hafMhz < 7) {
    return DRAP_COLOURS.orange
  }
  if (hafMhz < 10) {
    return DRAP_COLOURS.red
  }
  if (hafMhz < 15) {
    return DRAP_COLOURS.magenta
  }

  return DRAP_COLOURS.purple
}

/**
 * D-RAP fill colour. 0–3 MHz stays transparent so quiet cells never obscure
 * stations; the API already rounds HAF to one decimal MHz.
 */
export const DRAP_HAF_COLOR: ExpressionSpecification = [
  'step',
  ['get', 'haf_mhz'],
  DRAP_COLOURS.transparent,
  3,
  DRAP_COLOURS.yellow,
  5,
  DRAP_COLOURS.orange,
  7,
  DRAP_COLOURS.red,
  10,
  DRAP_COLOURS.magenta,
  15,
  DRAP_COLOURS.purple,
]

const HTML_ESCAPES: Record<string, string> = {
  '&': '&amp;',
  '<': '&lt;',
  '>': '&gt;',
  '"': '&quot;',
  "'": '&#39;',
}

function escapeHtml(value: unknown): string {
  if (value === null || value === undefined || value === '') {
    return '—'
  }

  return String(value).replace(/[&<>"']/g, (character) => {
    return HTML_ESCAPES[character] ?? character
  })
}

export interface DrapPopupProperties {
  haf_mhz?: unknown
  lat?: unknown
  lon?: unknown
  valid_at?: unknown
}

/** Polish label/value rows shared by the map popup and feature details panel. */
export function drapDetailRows(
  properties: DrapPopupProperties,
): [string, string][] {
  const haf = Number(properties.haf_mhz)
  const lat = Number(properties.lat)
  const lon = Number(properties.lon)
  const validAt =
    typeof properties.valid_at === 'string' ? properties.valid_at : null

  return [
    ['HAF 1 dB', formatHafMhz(haf)],
    ['Szerokość', formatCoordinate(lat, 'lat')],
    ['Długość', formatCoordinate(lon, 'lon')],
    ['Ważne', formatUtcDateTime(validAt)],
  ]
}

/**
 * D-RAP cell tooltip. Values are shown as HAF MHz, never as absorption dB.
 * The caller injects this HTML into a MapLibre popup, so escape every value.
 */
export function drapPopupHtml(properties: DrapPopupProperties): string {
  const rows = drapDetailRows(properties)

  const body = rows
    .map(
      ([label, value]) =>
        `<dt>${escapeHtml(label)}</dt><dd>${escapeHtml(value)}</dd>`,
    )
    .join('')

  return (
    `<div class="rf-popup"><dl>${body}</dl>` +
    `<p class="rf-popup__warning">D-RAP: NOAA SWPC (public domain). ` +
    `HAF dla absorpcji 1 dB.</p></div>`
  )
}
