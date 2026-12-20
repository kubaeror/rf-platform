/** Display helpers for the coverage analytics page. */

/** Base React Query key for the coverage snapshot; filters are appended. */
export const COVERAGE_QUERY_KEY = ['analytics', 'coverage'] as const

/** Base React Query key for the historical coverage trends query. */
export const COVERAGE_TRENDS_QUERY_KEY = ['analytics', 'coverage', 'trends'] as const

/** Base React Query key for the voivodeship/county choropleth query. */
export const COVERAGE_REGIONS_QUERY_KEY = [
  'analytics',
  'coverage',
  'regions',
] as const

/** Base React Query key for the derived BTS analytics snapshot. */
export const BTS_ANALYTICS_QUERY_KEY = ['analytics', 'bts'] as const

/** Selectable trend windows in months. */
export const COVERAGE_TREND_MONTHS = [6, 12, 24] as const
export type CoverageTrendMonths = (typeof COVERAGE_TREND_MONTHS)[number]

/** Default trend window requested by the chart. */
export const DEFAULT_COVERAGE_TREND_MONTHS: CoverageTrendMonths = 12

const PERCENT_FORMAT = new Intl.NumberFormat('pl-PL', {
  maximumFractionDigits: 1,
})

/** Format a part/total ratio as a Polish percentage; zero totals are blank. */
export function formatCoveragePercent(
  part: number,
  total: number,
): string {
  if (!Number.isFinite(part) || !Number.isFinite(total) || total <= 0) {
    return '—'
  }

  return `${PERCENT_FORMAT.format((part / total) * 100)}%`
}

/** Clamp a bar width to 0–100% against its total. */
export function coverageBarPercent(value: number, max: number): number {
  if (!Number.isFinite(value) || !Number.isFinite(max) || max <= 0) {
    return 0
  }

  return Math.min(100, Math.max(0, (value / max) * 100))
}

/**
 * Round a chart's positive maximum up to a readable axis bound. Non-finite or
 * non-positive inputs fall back to 1 so the chart never divides by zero.
 */
export function chartAxisMaximum(values: readonly number[]): number {
  const finite = values.filter((value) => Number.isFinite(value))
  const maximum = finite.length > 0 ? Math.max(...finite) : 0
  if (maximum <= 0) {
    return 1
  }

  const magnitude = 10 ** Math.floor(Math.log10(maximum))
  for (const factor of [1, 2, 2.5, 5, 10]) {
    if (maximum <= factor * magnitude) {
      return factor * magnitude
    }
  }

  return 10 * magnitude
}
