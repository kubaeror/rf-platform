import { EmptyState } from '@/components/data/empty-state'
import { formatDate } from '@/lib/format'
import type { NetworkTrendSeries } from '@/types/api'

import {
  formatTrendValue,
  trendEntityTypeLabel,
  trendMetricLabel,
  trendUnitLabel,
} from './network'

const VIEWBOX_WIDTH = 720
const VIEWBOX_HEIGHT = 300
const MARGIN = { top: 34, right: 20, bottom: 54, left: 64 }
const PLOT_WIDTH = VIEWBOX_WIDTH - MARGIN.left - MARGIN.right
const PLOT_HEIGHT = VIEWBOX_HEIGHT - MARGIN.top - MARGIN.bottom
const AXIS_NUMBER_FORMAT = new Intl.NumberFormat('pl-PL', {
  maximumFractionDigits: 2,
})

function axisNumber(value: number): string {
  return AXIS_NUMBER_FORMAT.format(value)
}

function pointsNoun(count: number): string {
  if (count === 1) {
    return 'punkt'
  }
  const lastTwo = count % 100
  const last = count % 10
  if (last >= 2 && last <= 4 && (lastTwo < 12 || lastTwo > 14)) {
    return 'punkty'
  }
  return 'punktów'
}

function axisTickIndices(count: number, maxTicks = 4): number[] {
  if (count <= 0) {
    return []
  }
  if (count === 1) {
    return [0]
  }
  const ticks = Math.min(count, maxTicks)
  const indices = new Set<number>()
  for (let index = 0; index < ticks; index += 1) {
    indices.add(Math.round((index * (count - 1)) / (ticks - 1)))
  }
  return [...indices].sort((first, second) => first - second)
}

export interface TrendChartProps {
  series: NetworkTrendSeries
  /** Effective history range start date (YYYY-MM-DD), if known. */
  from?: string
  /** Effective history range end date (YYYY-MM-DD), if known. */
  to?: string
}

/**
 * Dependency-free SVG trend chart. Points are rendered honestly: a single
 * point gets only a marker (never a fabricated flat line), and empty data
 * renders an EmptyState instead of an invented plot. A `<details>` table
 * exposes the same values for assistive technology and copy/paste.
 */
export function TrendChart({ series, from, to }: TrendChartProps) {
  const metricLabel = trendMetricLabel(series.metric)
  const entityLabel = trendEntityTypeLabel(series.entity_type)
  const unitLabel = trendUnitLabel(series.unit, series.metric)

  const points = [...(series.points ?? [])]
    .filter(
      (point) =>
        point !== null &&
        typeof point.value === 'number' &&
        Number.isFinite(point.value) &&
        typeof point.period_date === 'string' &&
        point.period_date.trim() !== '',
    )
    .sort((first, second) =>
      first.period_date.localeCompare(second.period_date),
    )

  const caption = `${metricLabel} · ${entityLabel} ${series.entity_key}`

  if (points.length === 0) {
    return (
      <figure
        data-testid="trend-chart"
        className="flex min-w-0 flex-col gap-3 rounded-lg border border-border bg-card p-3"
      >
        <figcaption className="text-sm font-medium break-words text-foreground">
          {caption}
        </figcaption>
        <div data-testid="trend-chart-empty">
          <EmptyState
            title="Brak danych trendu"
            description="Brak punktów w wybranym okresie."
          />
        </div>
      </figure>
    )
  }

  const firstPoint = points[0]!
  const lastPoint = points[points.length - 1]!
  const rangeFrom = formatDate(from ?? firstPoint.period_date)
  const rangeTo = formatDate(to ?? lastPoint.period_date)
  const latestValue = formatTrendValue(
    lastPoint.value,
    series.unit,
    series.metric,
  )
  const summary = `${metricLabel} — ${entityLabel} ${series.entity_key}: ${points.length} ${pointsNoun(points.length)}, zakres ${rangeFrom}–${rangeTo}, najnowsza wartość ${latestValue}`
  const title = `${summary}. Wykres liniowy trendu.`

  // Declared/operational IXP speeds are stored in Mbps but displayed in Gb/s;
  // the plot scale matches the formatted value/unit shown in the summary.
  const scaleValue = (value: number) =>
    series.unit.trim() === 'Mbps' &&
    (series.metric === 'declared_ixp_speed_mbps' ||
      series.metric === 'operational_ixp_speed_mbps')
      ? value / 1000
      : value
  const values = points.map((point) => scaleValue(point.value))
  const rawMin = Math.min(...values)
  const rawMax = Math.max(...values)
  const yMin = Math.min(0, rawMin)
  let yMax = rawMax
  if (yMax === yMin) {
    yMax = yMin + 1
  }

  const right = MARGIN.left + PLOT_WIDTH
  const bottom = MARGIN.top + PLOT_HEIGHT
  // Position multi-point series by actual calendar distance so uneven periods
  // (monthly, quarterly, annual) are not visually flattened to equal spacing.
  const dateTimes = points.map((point) =>
    Date.parse(`${point.period_date}T00:00:00Z`),
  )
  const datesValid = dateTimes.every((value) => Number.isFinite(value))
  const firstTime = dateTimes[0] ?? 0
  const lastTime = dateTimes[dateTimes.length - 1] ?? 0
  const xFor = (index: number) => {
    if (points.length === 1) {
      return MARGIN.left + PLOT_WIDTH / 2
    }
    if (datesValid) {
      if (lastTime === firstTime) {
        return MARGIN.left + PLOT_WIDTH / 2
      }
      return (
        MARGIN.left +
        (((dateTimes[index] ?? firstTime) - firstTime) / (lastTime - firstTime)) *
          PLOT_WIDTH
      )
    }
    return MARGIN.left + (index * PLOT_WIDTH) / (points.length - 1)
  }
  const yFor = (value: number) => {
    const clamped = Math.max(yMin, Math.min(yMax, value))
    return MARGIN.top + ((yMax - clamped) / (yMax - yMin)) * PLOT_HEIGHT
  }
  const linePoints = points
    .map(
      (point, index) =>
        `${xFor(index).toFixed(1)},${yFor(scaleValue(point.value)).toFixed(1)}`,
    )
    .join(' ')
  const xTicks = axisTickIndices(points.length)
  const yTicks = [yMax, (yMin + yMax) / 2, yMin]

  return (
    <figure
      data-testid="trend-chart"
      className="flex min-w-0 flex-col gap-3 rounded-lg border border-border bg-card p-3"
    >
      <figcaption className="text-sm font-medium break-words text-foreground">
        {caption}
      </figcaption>
      <div className="min-w-0 overflow-hidden rounded-md border border-border bg-background p-1">
        <svg
          role="img"
          aria-label={summary}
          viewBox={`0 0 ${VIEWBOX_WIDTH} ${VIEWBOX_HEIGHT}`}
          preserveAspectRatio="xMidYMid meet"
          className="block h-auto w-full min-w-0 text-foreground"
        >
          <title>{title}</title>
          <text
            x={MARGIN.left}
            y={16}
            fontSize={11}
            fill="currentColor"
            className="text-muted-foreground"
          >
            {unitLabel}
          </text>
          {yTicks.map((tick, index) => {
            const y = yFor(tick)
            return (
              <g key={`${tick}-${index}`}>
                <line
                  x1={MARGIN.left}
                  x2={right}
                  y1={y}
                  y2={y}
                  stroke="currentColor"
                  strokeOpacity={0.25}
                  strokeWidth={1}
                  className="text-muted-foreground"
                />
                <text
                  x={MARGIN.left - 8}
                  y={y + 4}
                  textAnchor="end"
                  fontSize={10}
                  fill="currentColor"
                  className="text-muted-foreground"
                >
                  {axisNumber(tick)}
                </text>
              </g>
            )
          })}
          <line
            x1={MARGIN.left}
            x2={MARGIN.left}
            y1={MARGIN.top}
            y2={bottom}
            stroke="currentColor"
            strokeWidth={1}
            className="text-muted-foreground"
          />
          <line
            x1={MARGIN.left}
            x2={right}
            y1={bottom}
            y2={bottom}
            stroke="currentColor"
            strokeWidth={1}
            className="text-muted-foreground"
          />
          <text
            x={MARGIN.left + PLOT_WIDTH / 2}
            y={VIEWBOX_HEIGHT - 8}
            textAnchor="middle"
            fontSize={11}
            fill="currentColor"
            className="text-muted-foreground"
          >
            Data
          </text>
          {xTicks.map((index) => {
            const point = points[index]
            if (!point) {
              return null
            }
            // Keep edge tick labels inside the viewBox instead of clipping at
            // the plot edges (single-point charts center the only tick).
            const tickAnchor =
              xTicks.length === 1 || index === xTicks[0]
                ? xTicks.length === 1
                  ? 'middle'
                  : 'start'
                : index === xTicks[xTicks.length - 1]
                  ? 'end'
                  : 'middle'
            return (
              <text
                key={point.period_date}
                x={xFor(index)}
                y={bottom + 18}
                textAnchor={tickAnchor}
                fontSize={10}
                fill="currentColor"
                className="text-muted-foreground"
              >
                {formatDate(point.period_date)}
              </text>
            )
          })}
          {points.length >= 2 ? (
            <polyline
              data-series="trend"
              points={linePoints}
              fill="none"
              stroke="currentColor"
              strokeWidth={2}
              strokeLinecap="round"
              strokeLinejoin="round"
              className="text-primary"
            />
          ) : null}
          {points.map((point, index) => (
            <circle
              key={`${point.period_date}-${index}`}
              data-series="trend-point"
              cx={xFor(index)}
              cy={yFor(scaleValue(point.value))}
              r={3}
              fill="currentColor"
              className="text-primary"
            />
          ))}
        </svg>
      </div>
      <details className="min-w-0 text-xs">
        <summary className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center inline-flex min-h-7 cursor-pointer items-center rounded-sm font-medium text-primary underline underline-offset-4 outline-none focus-visible:ring-3 focus-visible:ring-ring/50">
          Dane tabelaryczne
        </summary>
        <table
          className="mt-2 w-full table-auto border-collapse text-left text-xs"
        >
          <caption className="pb-1 text-left text-xs text-muted-foreground">
            {`Dane tabelaryczne — ${metricLabel}`}
          </caption>
          <thead>
            <tr>
              <th scope="col" className="border-b border-border py-1 pr-2 font-medium">
                Data
              </th>
              <th scope="col" className="border-b border-border py-1 pr-2 font-medium">
                Wartość
              </th>
              <th scope="col" className="border-b border-border py-1 font-medium">
                Jednostka
              </th>
            </tr>
          </thead>
          <tbody>
            {points.map((point, index) => (
              <tr
                key={`${point.period_date}-${point.value}-${index}`}
                data-testid="trend-chart-row"
              >
                <td className="border-b border-border/60 py-1 pr-2 break-words">
                  {formatDate(point.period_date)}
                </td>
                <td className="border-b border-border/60 py-1 pr-2 break-words tabular-nums">
                  {formatTrendValue(point.value, series.unit, series.metric)}
                </td>
                <td className="border-b border-border/60 py-1 break-words">
                  {unitLabel}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </details>
    </figure>
  )
}
