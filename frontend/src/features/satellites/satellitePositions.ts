import { EMPTY_VALUE } from '@/lib/format'

/** CelesTrak usage-policy attribution for the propagated positions. */
export const CELESTRAK_ATTRIBUTION = 'CelesTrak / Dr. T.S. Kelso'
export const CELESTRAK_URL = 'https://celestrak.org'
export const SATELLITE_POSITIONS_LAYER_LABEL = 'Pozycje satelitów (SGP4)'
export const SATELLITE_POSITIONS_MIN_ZOOM = 4

export const SATELLITE_POSITIONS_NOTE =
  'Pozycje są przewidywane algorytmem SGP4 z publicznych elementów TLE CelesTrak; mogą różnić się od rzeczywistego położenia.'

const SATELLITE_POSITION_PROPERTIES = [
  'norad_cat_id',
  'name',
  'altitude_km',
  'velocity_km_s',
  'tle_age_hours',
] as const

const HTML_ESCAPES: Record<string, string> = {
  '&': '&amp;',
  '<': '&lt;',
  '>': '&gt;',
  '"': '&quot;',
  "'": '&#39;',
}

function text(value: unknown): string | null {
  if (typeof value === 'string') {
    const trimmed = value.trim()
    return trimmed === '' ? null : trimmed
  }
  if (typeof value === 'number' && Number.isFinite(value)) {
    return String(value)
  }
  if (typeof value === 'boolean') {
    return String(value)
  }
  return null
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

function number(value: unknown, fractionDigits: number): string | null {
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    return null
  }
  return value.toLocaleString('pl-PL', {
    maximumFractionDigits: fractionDigits,
    minimumFractionDigits: fractionDigits,
  })
}

function popupRowsHtml(rows: [string, string][]): string {
  return rows
    .map(
      ([label, value]) =>
        `<dt>${escapeHtml(label)}</dt><dd>${escapeHtml(value)}</dd>`,
    )
    .join('')
}

/** Polish tile rows shared by the map popup and accessible feature panel. */
export function satellitePositionDetailRows(
  properties: Record<string, unknown>,
): [string, string][] {
  const rows: [string, string][] = []
  const norad = text(properties.norad_cat_id)
  const altitude = number(properties.altitude_km, 0)
  const velocity = number(properties.velocity_km_s, 2)
  const ageHours = number(properties.tle_age_hours, 1)

  if (norad !== null) {
    rows.push(['NORAD', norad])
  }
  if (altitude !== null) {
    rows.push(['Wysokość', `${altitude} km`])
  }
  if (velocity !== null) {
    rows.push(['Prędkość', `${velocity} km/s`])
  }
  if (ageHours !== null) {
    rows.push(['Wiek TLE', `${ageHours} h`])
  }
  rows.push(['Atrybucja', CELESTRAK_ATTRIBUTION])

  return rows
}

/** Popup for one `satellite_positions` feature. No TLE or raw payload is read. */
export function satellitePositionPopupHtml(
  properties: Record<string, unknown>,
): string {
  const name = text(properties.name)
  const rows = satellitePositionDetailRows(properties)
  const title = name === null ? '' : `<p class="rf-popup__title">${escapeHtml(name)}</p>`

  return (
    `<div class="rf-popup">${title}<dl>${popupRowsHtml(rows)}</dl>` +
    `<p class="rf-popup__link"><a href="${escapeHtml(
      CELESTRAK_URL,
    )}" target="_blank" rel="noopener noreferrer">CelesTrak</a></p>` +
    `<p class="rf-popup__warning">${escapeHtml(
      SATELLITE_POSITIONS_NOTE,
    )}</p></div>`
  )
}

/** Exact property allowlist for the tile contract. */
export function satellitePositionProperties(): readonly string[] {
  return SATELLITE_POSITION_PROPERTIES
}
