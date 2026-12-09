/** Display helpers for the coverage analytics page. */

/** Stable React Query key for the coverage snapshot. */
export const COVERAGE_QUERY_KEY = ['analytics', 'coverage'] as const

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
