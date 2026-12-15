import type { ExpressionSpecification } from '@maplibre/maplibre-gl-style-spec'

import { POLAND_BOUNDS } from '@/features/map/mapConfig'
import { EMPTY_VALUE } from '@/lib/format'

/**
 * Exact Phase C14a attribution. OpenCelliD is licensed under CC BY-SA 4.0 and
 * the derived cell layer is a share-alike adaptation; this notice must stay
 * visible on the tab, the map legend, and every popup.
 */
export const CELLS_ATTRIBUTION =
  'Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.'

export const CELLS_LICENSE = 'CC BY-SA 4.0'
// Matches the renamed raw-layer toggle "OpenCelliD (surowe)" in the layer
// controls; the unified canonical layer is the primary BTS entry point.
export const CELLS_LAYER_LABEL = 'OpenCelliD (surowe)'
export const CELLS_EXTERNAL_URL = 'https://opencellid.org/'

/** The MVT/API layer is intentionally hidden below this zoom. */
export const CELLS_LAYER_MIN_ZOOM = 10

/** Map bbox fallback: the whole Poland envelope as `west,south,east,north`. */
export const CELLS_DEFAULT_BBOX = POLAND_BOUNDS.join(',')

export const CELLS_SCOPE_NOTE =
  'Dane obejmują wyłącznie komórki MCC 260 (Polska) z eksportu OpenCelliD — to nie jest pełnym globalnym inwentarzem.'

export const CELLS_APPROXIMATE_NOTE =
  'Pozycja szacowana — OpenCelliD publikuje przybliżone współrzędne obserwowanych komórek, a nie dokładną lokalizację masztu. Zasięg jest wartością deklarowaną przez społeczność.'

export const CELLS_ZOOM_NOTE =
  `Warstwa widoczna od poziomu zbliżenia ${CELLS_LAYER_MIN_ZOOM}; przy mniejszym zbliżeniu punkty są celowo ukryte.`

/** Empty-list copy: an empty area is distinct from a worker that never ran. */
export const CELLS_EMPTY_AREA = 'Brak danych w tym obszarze.'

/** Default Poland bbox: say the area is empty, not that the worker never ran. */
export const CELLS_EMPTY_POLAND =
  'Brak danych w obszarze Polski — eksport mógł nie zostać jeszcze pobrany.'

export function emptyCellsMessage(
  hasActiveFilters: boolean,
  bbox: string | null | undefined,
): string {
  if (cellsBboxOrDefault(bbox) !== CELLS_DEFAULT_BBOX) {
    return CELLS_EMPTY_AREA
  }

  return hasActiveFilters
    ? 'Brak wyników spełniających wybrane filtry.'
    : CELLS_EMPTY_POLAND
}

/** Radio values accepted by `GET /api/v1/cell-sites?radio=`. */
export const CELLS_RADIOS = ['GSM', 'UMTS', 'LTE', 'NR', 'CDMA'] as const

export type CellRadio = (typeof CELLS_RADIOS)[number]

const CELL_RADIO_LABELS: Record<CellRadio, string> = {
  GSM: 'GSM',
  UMTS: 'UMTS',
  LTE: 'LTE',
  NR: '5G NR',
  CDMA: 'CDMA',
}

/** Colours shared by the map layer, its legend, and the list badges. */
export const CELL_RADIO_COLORS: Record<CellRadio | 'other', string> = {
  GSM: '#f59e0b',
  UMTS: '#38bdf8',
  LTE: '#a78bfa',
  NR: '#f472b6',
  CDMA: '#94a3b8',
  other: '#64748b',
}

export const CELL_RADIO_LEGEND: readonly {
  radio: CellRadio
  label: string
  color: string
}[] = CELLS_RADIOS.map((radio) => ({
  radio,
  label: CELL_RADIO_LABELS[radio],
  color: CELL_RADIO_COLORS[radio],
}))

/** Unknown radios stay neutral rather than transparent. */
export const CELL_RADIO_COLOR_EXPRESSION: ExpressionSpecification = [
  'match',
  ['get', 'radio'],
  'GSM',
  CELL_RADIO_COLORS.GSM,
  'UMTS',
  CELL_RADIO_COLORS.UMTS,
  'LTE',
  CELL_RADIO_COLORS.LTE,
  'NR',
  CELL_RADIO_COLORS.NR,
  'CDMA',
  CELL_RADIO_COLORS.CDMA,
  CELL_RADIO_COLORS.other,
] as unknown as ExpressionSpecification

/**
 * Radio also changes the circle size, so the layer is not colour-only for
 * colour-blind users. The value multiplies the zoom-based base radius.
 */
export const CELL_RADIO_RADIUS_EXPRESSION: ExpressionSpecification = [
  'match',
  ['get', 'radio'],
  'GSM',
  1,
  'UMTS',
  1.15,
  'LTE',
  1.35,
  'NR',
  1.6,
  'CDMA',
  1.1,
  1,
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

/** Polish tile rows shared by the map popup and accessible feature panel. */
export function cellSiteDetailRows(
  properties: Record<string, unknown>,
): [string, string][] {
  const rows: [string, string][] = []
  const radio = text(properties.radio)
  const mcc = formatCellNumber(properties.mcc)
  const mnc = formatCellNumber(properties.mnc)
  const lac = formatCellNumber(properties.lac)
  const cid = formatCellNumber(properties.cell_id)
  const externalId = text(properties.external_id)
  const range = formatCellRange(properties.range_m)
  const samples = formatCellNumber(properties.samples)

  if (radio !== null) {
    rows.push(['Radio', cellRadioLabel(properties.radio)])
  }
  if (mcc !== EMPTY_VALUE) {
    rows.push(['MCC', mcc])
  }
  if (mnc !== EMPTY_VALUE) {
    rows.push(['MNC', mnc])
  }
  if (lac !== EMPTY_VALUE) {
    rows.push(['LAC', lac])
  }
  if (cid !== EMPTY_VALUE) {
    rows.push(['CID', cid])
  }
  if (externalId !== null) {
    rows.push(['Identyfikator OpenCelliD', externalId])
  }
  if (range !== EMPTY_VALUE) {
    rows.push(['Zasięg', range])
  }
  if (samples !== EMPTY_VALUE) {
    rows.push(['Próbki', samples])
  }
  rows.push(['Atrybucja', CELLS_ATTRIBUTION])

  return rows
}

/** Polish label for a stored OpenCelliD radio value. */
export function cellRadioLabel(value: unknown): string {
  const raw = text(value)

  if (raw === null) {
    return EMPTY_VALUE
  }

  const radio = raw.toUpperCase() as CellRadio

  return CELL_RADIO_LABELS[radio] ?? raw
}

/** Keep MNC/LAC/CID as plain identifiers, never grouped or rounded. */
export function formatCellNumber(value: unknown): string {
  const number = numberOrNull(value)

  return number === null ? EMPTY_VALUE : String(number)
}

/** Two decimals avoid implying more precision than OpenCelliD provides. */
export function formatCellCoordinates(lat: unknown, lon: unknown): string {
  const latitude = numberOrNull(lat)
  const longitude = numberOrNull(lon)

  if (latitude === null || longitude === null) {
    return EMPTY_VALUE
  }

  return `${latitude.toFixed(2)}, ${longitude.toFixed(2)}`
}

function formatCellRange(value: unknown): string {
  const metres = numberOrNull(value)

  return metres === null ? EMPTY_VALUE : `${metres} m`
}

/** The current map bbox, or the Poland envelope when the map has not moved. */
export function cellsBboxOrDefault(bbox: string | null | undefined): string {
  const trimmed = bbox?.trim()

  return trimmed ? trimmed : CELLS_DEFAULT_BBOX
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

  return raw.replace(
    /[&<>"']/g,
    (character) => HTML_ESCAPES[character] ?? character,
  )
}

function popupRowsHtml(rows: [string, string][]): string {
  return rows
    .map(
      ([label, value]) =>
        `<dt>${escapeHtml(label)}</dt><dd>${escapeHtml(value)}</dd>`,
    )
    .join('')
}

/**
 * Popup for one `cell_sites` feature. Only the zoom-gated MVT properties are
 * read: radio, MCC, MNC, LAC, CID, range and samples. A missing source value is
 * hidden, never invented; `raw` is not part of the tile and is never rendered.
 */
export function cellSitePopupHtml(
  properties: Record<string, unknown>,
): string {
  const rows = cellSiteDetailRows(properties)

  return (
    `<div class="rf-popup"><dl>${popupRowsHtml(rows)}</dl>` +
    `<p class="rf-popup__link"><a href="${escapeHtml(
      CELLS_EXTERNAL_URL,
    )}" target="_blank" rel="noopener noreferrer">OpenCelliD</a></p>` +
    `<p class="rf-popup__warning">${escapeHtml(
      CELLS_APPROXIMATE_NOTE,
    )}</p>` +
    `<p class="rf-popup__warning">${escapeHtml(CELLS_SCOPE_NOTE)}</p></div>`
  )
}
