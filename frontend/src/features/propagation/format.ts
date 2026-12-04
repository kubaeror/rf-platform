import type { PropagationSeriesResponse } from '@/types/api'

/** Mandated attribution line; never add a NOAA/NWS logo or endorsement. */
export const SPACE_WEATHER_ATTRIBUTION =
  'Space weather data: NOAA Space Weather Prediction Center (SWPC), public domain.'

const NUMBER_0 = new Intl.NumberFormat('pl-PL', {
  maximumFractionDigits: 0,
})
const NUMBER_1 = new Intl.NumberFormat('pl-PL', {
  minimumFractionDigits: 1,
  maximumFractionDigits: 1,
})
const NUMBER_2 = new Intl.NumberFormat('pl-PL', {
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
})

/** Format a finite number with Polish separators, or an em dash placeholder. */
export function formatDecimal(
  value: number | null | undefined,
  digits: 0 | 1 | 2 = 1,
): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return '—'
  }

  if (digits === 0) {
    return NUMBER_0.format(value)
  }
  if (digits === 2) {
    return NUMBER_2.format(value)
  }

  return NUMBER_1.format(value)
}

/** Kp is unitless and conventionally shown with one decimal. */
export function formatKp(value: number | null | undefined): string {
  return formatDecimal(value, 1)
}

export function formatSpeed(value: number | null | undefined): string {
  return value === null || value === undefined || !Number.isFinite(value)
    ? '—'
    : `${NUMBER_0.format(value)} km/s`
}

export function formatDensity(value: number | null | undefined): string {
  return value === null || value === undefined || !Number.isFinite(value)
    ? '—'
    : `${formatDecimal(value, 1)} cm⁻³`
}

export function formatNt(value: number | null | undefined): string {
  return value === null || value === undefined || !Number.isFinite(value)
    ? '—'
    : `${formatDecimal(value, 1)} nT`
}

/** Proton flux spans several decades; keep two decimals below 1 pfu. */
export function formatPfu(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return '—'
  }

  const magnitude = Math.abs(value)
  if (magnitude < 0.1) {
    return value.toFixed(3).replace('.', ',')
  }
  if (magnitude < 1) {
    return formatDecimal(value, 2)
  }
  if (magnitude < 100) {
    return formatDecimal(value, 1)
  }

  return formatDecimal(value, 0)
}

export function formatSfu(value: number | null | undefined): string {
  return value === null || value === undefined || !Number.isFinite(value)
    ? '—'
    : `${formatDecimal(value, 0)} sfu`
}

export function formatHafMhz(value: number | null | undefined): string {
  return value === null || value === undefined || !Number.isFinite(value)
    ? '—'
    : `${formatDecimal(value, 1)} MHz`
}

const SUPERSCRIPTS: Record<string, string> = {
  '-': '⁻',
  '0': '⁰',
  '1': '¹',
  '2': '²',
  '3': '³',
  '4': '⁴',
  '5': '⁵',
  '6': '⁶',
  '7': '⁷',
  '8': '⁸',
  '9': '⁹',
}

function superscript(exponent: number): string {
  return String(exponent)
    .split('')
    .map((character) => SUPERSCRIPTS[character] ?? character)
    .join('')
}

/** X-ray flux as a compact scientific-notation value in W/m². */
export function formatFlux(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return '—'
  }

  const [mantissa, exponent] = value.toExponential(1).split('e')
  const power = Number(exponent)

  return `${mantissa.replace('.', ',')}×10${superscript(power)} W/m²`
}

const XRAY_BANDS: [string, number][] = [
  ['A', 1e-8],
  ['B', 1e-7],
  ['C', 1e-6],
  ['M', 1e-5],
  ['X', 1e-4],
]

/**
 * Mirror the API's X-ray class derivation for partial payloads where only the
 * flux is present. Promote rounded decades (e.g. 9.99e-6 -> M1.0).
 */
export function xrayClassFromFlux(
  flux: number | null | undefined,
): string | null {
  if (flux === null || flux === undefined || !Number.isFinite(flux) || flux <= 0) {
    return null
  }

  let index = 0
  for (let candidate = XRAY_BANDS.length - 1; candidate >= 0; candidate -= 1) {
    if (flux >= XRAY_BANDS[candidate][1]) {
      index = candidate
      break
    }
  }

  let value = flux / XRAY_BANDS[index][1]
  while (
    index + 1 < XRAY_BANDS.length &&
    Math.round(value * 10) / 10 >= 10
  ) {
    index += 1
    value = flux / XRAY_BANDS[index][1]
  }

  return `${XRAY_BANDS[index][0]}${value.toFixed(1)}`
}

const SCALE_TEXT_LABELS: Record<string, string> = {
  none: 'brak',
  minor: 'słabe',
  moderate: 'umiarkowane',
  strong: 'silne',
  severe: 'bardzo silne',
  extreme: 'ekstremalne',
}

export function scaleTextLabel(text: string | null | undefined): string {
  if (!text) {
    return 'brak danych'
  }

  return SCALE_TEXT_LABELS[text.toLowerCase()] ?? text
}

/** Render an R/S/G scale as `R0`, or `R—` when the snapshot is missing. */
export function scaleBadge(
  prefix: 'R' | 'S' | 'G',
  scale: number | null | undefined,
): string {
  return scale === null || scale === undefined ? `${prefix}—` : `${prefix}${scale}`
}

/** Colour the Kp gauge by geomagnetic-storm severity. */
export function kpColour(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return '#64748b'
  }
  if (value < 4) {
    return '#22c55e'
  }
  if (value < 5) {
    return '#facc15'
  }
  if (value < 6) {
    return '#fb923c'
  }
  if (value < 7) {
    return '#f97316'
  }

  return '#ef4444'
}

/** One plain-language HF summary for the hero strip. */
export function hfConditionSummary({
  gScale,
  rScale,
  sScale,
  hafMax,
}: {
  gScale: number | null | undefined
  rScale: number | null | undefined
  sScale: number | null | undefined
  hafMax: number | null | undefined
}): string {
  const hasScale =
    (gScale !== null && gScale !== undefined) ||
    (rScale !== null && rScale !== undefined) ||
    (sScale !== null && sScale !== undefined) ||
    (hafMax !== null && hafMax !== undefined)

  if (!hasScale) {
    return 'Brak danych do oceny warunków HF.'
  }
  if ((sScale ?? 0) >= 1) {
    return 'Burza radiacyjna — możliwe zakłócenia HF na dużych szerokościach.'
  }
  if ((rScale ?? 0) >= 1) {
    return 'Rozbłysk rentgenowski — osłabienie HF po stronie dziennej.'
  }
  if ((gScale ?? 0) >= 1) {
    return 'Burza geomagnetyczna — zmienne warunki HF.'
  }
  if ((hafMax ?? 0) >= 5) {
    return 'Podwyższona absorpcja D-RAP nad Polską.'
  }

  return 'Spokojne warunki HF.'
}

/** ISO timestamps are UTC; render them unambiguously instead of local time. */
export function formatUtcDateTime(value: string | null | undefined): string {
  if (!value) {
    return '—'
  }

  const date = new Date(value)
  if (Number.isNaN(date.getTime())) {
    return '—'
  }

  const iso = date.toISOString()

  return `${iso.slice(8, 10)}.${iso.slice(5, 7)}.${iso.slice(0, 4)} ${iso.slice(11, 16)} UTC`
}

/** Latitude/longitude for the D-RAP tooltip, e.g. `52,0°N`. */
export function formatCoordinate(
  value: number | null | undefined,
  axis: 'lat' | 'lon',
): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return '—'
  }

  const direction =
    axis === 'lat' ? (value >= 0 ? 'N' : 'S') : value >= 0 ? 'E' : 'W'

  return `${formatDecimal(Math.abs(value), 1)}°${direction}`
}

/** Oldest-to-newest finite values from one series response. */
export function seriesValues(
  series: PropagationSeriesResponse | null | undefined,
): number[] {
  return (series?.items ?? [])
    .filter(
      (item): item is typeof item & { value: number } =>
        item.value !== null && Number.isFinite(item.value),
    )
    .map((item) => item.value)
}

export function latestSeriesValue(
  series: PropagationSeriesResponse | null | undefined,
): number | null {
  const values = seriesValues(series)
  return values.length > 0 ? values[values.length - 1] : null
}

/** Latest ISO timestamp from a set of optional as_of values. */
export function latestTimestamp(
  values: Array<string | null | undefined>,
): string | null {
  let latest: { value: string; time: number } | null = null

  for (const value of values) {
    if (!value) {
      continue
    }
    const time = Date.parse(value)
    if (!Number.isFinite(time)) {
      continue
    }
    if (latest === null || time > latest.time) {
      latest = { value, time }
    }
  }

  return latest?.value ?? null
}

/** Short change label used above the trends, e.g. `Δ +12,0 km/s`. */
export function trendDelta(
  values: number[],
  unit: string,
  digits: 0 | 1 | 2 = 1,
): string | null {
  if (values.length < 2) {
    return null
  }

  const delta = values[values.length - 1] - values[0]
  const sign = delta > 0 ? '+' : ''

  return `Δ ${sign}${formatDecimal(delta, digits)} ${unit}`
}
