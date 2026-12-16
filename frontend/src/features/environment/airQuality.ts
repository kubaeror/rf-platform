import type { ExpressionSpecification } from '@maplibre/maplibre-gl-style-spec'

import { apiFetch } from '@/lib/api'
import type {
  AirQualityCurrent,
  AirQualityStationDetail,
} from '@/types/api'

/** Exact attribution required by the GIOŚ CC BY 4.0 terms. */
export const AIR_QUALITY_ATTRIBUTION = 'Źródło danych: GIOŚ - EKOINFONET'
export const AIR_QUALITY_LICENSE = 'CC BY 4.0'
export const AIR_QUALITY_SOURCE_URL = 'https://powietrze.gios.gov.pl/'
export const AIR_QUALITY_SOURCE_LINK_LABEL = 'powietrze.gios.gov.pl'
export const AIR_QUALITY_PROCESSED_NOTE =
  'Dane zostały przetworzone i zagregowane przez RF Platform.'

/**
 * GIOŚ AQI categories, 0 (best) through 5 (worst). The worker stores the
 * source category label, but the numeric scale drives colours and filters.
 */
export const AIR_QUALITY_CATEGORIES = [
  'Bardzo dobry',
  'Dobry',
  'Umiarkowany',
  'Dostateczny',
  'Zły',
  'Bardzo zły',
] as const

export const AIR_QUALITY_COLORS = [
  '#22c55e',
  '#a3e635',
  '#facc15',
  '#fb923c',
  '#ef4444',
  '#a855f7',
] as const

/** A station without an overall AQI stays grey, never green/zero. */
export const AIR_QUALITY_MISSING_COLOR = '#94a3b8'

/** Dark ink used on the bright AQI swatches in both themes. */
export const AIR_QUALITY_BADGE_TEXT_COLOR = '#0f172a'

export const AIR_QUALITY_COLOR_EXPRESSION: ExpressionSpecification = [
  'match',
  ['get', 'aqi'],
  0,
  AIR_QUALITY_COLORS[0],
  1,
  AIR_QUALITY_COLORS[1],
  2,
  AIR_QUALITY_COLORS[2],
  3,
  AIR_QUALITY_COLORS[3],
  4,
  AIR_QUALITY_COLORS[4],
  5,
  AIR_QUALITY_COLORS[5],
  AIR_QUALITY_MISSING_COLOR,
]

/** Pollutant sub-index variables and their short, analyst-facing labels. */
export const AIR_QUALITY_SUB_INDICES: readonly [string, string][] = [
  ['aqi_pm10', 'PM10'],
  ['aqi_pm2_5', 'PM2,5'],
  ['aqi_no2', 'NO₂'],
  ['aqi_o3', 'O₃'],
  ['aqi_so2', 'SO₂'],
  ['aqi_co', 'CO'],
  ['aqi_c6h6', 'C₆H₆'],
]

function normaliseAqi(value: unknown): number | null {
  if (value === null || value === undefined || value === '') {
    return null
  }

  const aqi = typeof value === 'number' ? value : Number(value)

  return Number.isInteger(aqi) && aqi >= 0 && aqi <= 5 ? aqi : null
}

/** Map an AQI value to the six-colour scale; missing/unknown is grey. */
export function airQualityColor(aqi: number | null | undefined): string {
  return aqi !== null && aqi !== undefined && Number.isInteger(aqi)
    ? (AIR_QUALITY_COLORS[aqi] ?? AIR_QUALITY_MISSING_COLOR)
    : AIR_QUALITY_MISSING_COLOR
}

/**
 * The numeric AQI is authoritative: GIOŚ categories are derived from it, so a
 * contradictory source label must never disagree with the colour or filter.
 * Without a numeric index, keep the source label (or no-data).
 */
export function airQualityCategoryLabel(
  category: string | null | undefined,
  aqi: number | null | undefined,
): string {
  const index = normaliseAqi(aqi)

  if (index !== null) {
    return AIR_QUALITY_CATEGORIES[index]
  }

  return category || 'Brak danych'
}

function dateFrom(value: string | number): Date | null {
  if (typeof value === 'number') {
    if (!Number.isFinite(value) || value <= 0) {
      return null
    }

    const date = new Date(value * 1000)

    return Number.isNaN(date.getTime()) ? null : date
  }

  if (!value.trim()) {
    return null
  }

  const date = new Date(value)

  return Number.isNaN(date.getTime()) ? null : date
}

/**
 * Format a source observation as UTC. MVT carries epoch seconds while the
 * JSON API carries RFC 3339; both must display the source time, never the
 * browser's local timezone.
 */
export function formatAirQualityObservedAt(
  value: string | number | null | undefined,
): string {
  if (value === null || value === undefined || value === '') {
    return '—'
  }

  const date = dateFrom(value)
  if (!date) {
    return '—'
  }

  const iso = date.toISOString()

  return `${iso.slice(8, 10)}.${iso.slice(5, 7)}.${iso.slice(0, 4)} ${iso.slice(11, 16)} UTC`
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
    return '—'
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

function subIndexRows(current: AirQualityCurrent[] | undefined): string {
  if (!current || current.length === 0) {
    return ''
  }

  const byVariable = new Map(
    current.map((row) => [row.variable, row] as const),
  )
  const rows: string[] = []

  for (const [variable, label] of AIR_QUALITY_SUB_INDICES) {
    const row = byVariable.get(variable)
    if (!row || row.value === null) {
      continue
    }

    const category = airQualityCategoryLabel(row.category, row.value)
    const value = row.value === null ? '—' : String(row.value)
    rows.push(
      `<dt>${escapeHtml(label)}</dt><dd>${escapeHtml(category)} (${escapeHtml(value)})</dd>`,
    )
  }

  if (rows.length === 0) {
    return ''
  }

  return (
    `<h4 class="rf-popup__section">Indeksy zanieczyszczeń</h4>` +
    `<dl>${rows.join('')}</dl>`
  )
}

function rowText(value: unknown): string {
  if (value === null || value === undefined || value === '') {
    return '—'
  }

  return String(value)
}

/** Polish label/value rows shared by the map popup and feature details panel. */
export function airQualityDetailRows(
  properties: Record<string, unknown>,
): [string, string][] {
  const aqi = normaliseAqi(properties.aqi)
  const category = airQualityCategoryLabel(
    typeof properties.category === 'string' ? properties.category : null,
    aqi,
  )
  const missing = aqi === null

  return [
    ['Stacja', rowText(properties.name)],
    ['Miasto', rowText(properties.city)],
    [
      'Kategoria AQI',
      missing ? 'Brak danych' : `${category} (${aqi})`,
    ],
    [
      'Obserwacja źródła',
      formatAirQualityObservedAt(
        typeof properties.observed_at === 'number' ||
          typeof properties.observed_at === 'string'
          ? properties.observed_at
          : null,
      ),
    ],
    ['Atrybucja', AIR_QUALITY_ATTRIBUTION],
    ['Licencja', AIR_QUALITY_LICENSE],
  ]
}

/**
 * Popup for a GIOŚ station. The MVT carries the overall index, category,
 * station/city and epoch observation; sub-index categories come from the
 * detail endpoint when it is available. Missing overall AQI stays a grey
 * "Brak danych" state rather than a fabricated zero.
 */
export function airQualityPopupHtml(
  properties: Record<string, unknown>,
  detail?: AirQualityStationDetail | null,
): string {
  const aqi = normaliseAqi(properties.aqi)
  const category = airQualityCategoryLabel(
    typeof properties.category === 'string' ? properties.category : null,
    aqi,
  )
  const missing = aqi === null
  const badgeCategory = missing ? 'Brak danych' : category
  const color = airQualityColor(aqi)
  const rows = airQualityDetailRows(properties)

  return (
    `<div class="rf-popup">` +
    `<p class="rf-popup__aqi${missing ? ' rf-popup__aqi--missing' : ''}" ` +
    `data-aqi-missing="${missing ? 'true' : 'false'}" ` +
    `style="color:${color}">${escapeHtml(badgeCategory)}</p>` +
    `<dl>${popupRowsHtml(rows)}</dl>` +
    subIndexRows(detail?.current) +
    `<p class="rf-popup__warning">${AIR_QUALITY_PROCESSED_NOTE}</p>` +
    `<p class="rf-popup__source"><a href="${AIR_QUALITY_SOURCE_URL}" ` +
    `target="_blank" rel="noreferrer">${AIR_QUALITY_SOURCE_LINK_LABEL}</a></p>` +
    `</div>`
  )
}

/** Fetch the full station detail used for popup sub-indices. */
export function fetchAirQualityStationDetail(
  id: string,
): Promise<AirQualityStationDetail> {
  return apiFetch<AirQualityStationDetail>(
    `/api/v1/environment/air-quality/stations/${encodeURIComponent(id)}`,
  )
}
