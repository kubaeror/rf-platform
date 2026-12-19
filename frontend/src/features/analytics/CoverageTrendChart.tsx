import { useState } from 'react'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { SegmentedControl } from '@/components/ui/segmented-control'
import { formatCount } from '@/lib/format'
import type { CoverageTrendPoint } from '@/types/api'
import { useChartPalette, type ChartPalette } from '@/theme/chartPalette'

import {
  COVERAGE_TREND_MONTHS,
  DEFAULT_COVERAGE_TREND_MONTHS,
  chartAxisMaximum,
  formatCoveragePercent,
  type CoverageTrendMonths,
} from './analytics'
import { useCoverageTrends } from './useAnalytics'

const VIEWBOX_WIDTH = 720
const VIEWBOX_HEIGHT = 300
const MARGIN = { top: 30, right: 20, bottom: 54, left: 58 }
const PLOT_WIDTH = VIEWBOX_WIDTH - MARGIN.left - MARGIN.right
const PLOT_HEIGHT = VIEWBOX_HEIGHT - MARGIN.top - MARGIN.bottom
const AXIS_NUMBER_FORMAT = new Intl.NumberFormat('pl-PL', {
  maximumFractionDigits: 1,
})

function monthLabel(months: CoverageTrendMonths): string {
  return months === 24 ? '24 miesiące' : `${months} miesięcy`
}

const MONTH_OPTIONS = COVERAGE_TREND_MONTHS.map((months) => ({
  value: String(months),
  label: monthLabel(months),
}))

function parseMonths(value: string): CoverageTrendMonths {
  const parsed = Number(value)
  return (COVERAGE_TREND_MONTHS as readonly number[]).includes(parsed)
    ? (parsed as CoverageTrendMonths)
    : DEFAULT_COVERAGE_TREND_MONTHS
}

function axisNumber(value: number): string {
  return AXIS_NUMBER_FORMAT.format(value)
}

function axisTickIndices(count: number, maxTicks = 6): number[] {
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

function TrendPlot({
  points,
  palette,
  label,
}: {
  points: CoverageTrendPoint[]
  palette: ChartPalette
  label: string
}) {
  const maximum = chartAxisMaximum(
    points.flatMap((point) => [point.stations, point.channels]),
  )
  const right = MARGIN.left + PLOT_WIDTH
  const bottom = MARGIN.top + PLOT_HEIGHT
  const xFor = (index: number) =>
    points.length === 1
      ? MARGIN.left + PLOT_WIDTH / 2
      : MARGIN.left + (index * PLOT_WIDTH) / (points.length - 1)
  const yFor = (value: number) =>
    MARGIN.top +
    ((maximum - Math.max(0, Math.min(maximum, value))) / maximum) *
      PLOT_HEIGHT
  const stationPoints = points
    .map((point, index) => `${xFor(index).toFixed(1)},${yFor(point.stations).toFixed(1)}`)
    .join(' ')
  const channelPoints = points
    .map((point, index) => `${xFor(index).toFixed(1)},${yFor(point.channels).toFixed(1)}`)
    .join(' ')
  const xTicks = axisTickIndices(points.length)
  const yTicks = [0, maximum / 2, maximum]

  return (
    <div className="flex min-w-0 flex-col gap-4">
      <div className="min-w-0 rounded-lg border border-border bg-card p-2">
        <svg
          data-testid="coverage-trend-svg"
          role="img"
          aria-label={label}
          viewBox={`0 0 ${VIEWBOX_WIDTH} ${VIEWBOX_HEIGHT}`}
          preserveAspectRatio="xMidYMid meet"
          className="block h-auto w-full min-w-0"
        >
          <text
            x={MARGIN.left}
            y={16}
            fontSize={11}
            fill={palette.baseline}
          >
            Liczba
          </text>
          {yTicks.map((tick) => {
            const y = yFor(tick)
            return (
              <g key={tick}>
                <line
                  x1={MARGIN.left}
                  x2={right}
                  y1={y}
                  y2={y}
                  stroke={palette.baseline}
                  strokeOpacity={0.25}
                  strokeWidth={1}
                />
                <text
                  x={MARGIN.left - 8}
                  y={y + 4}
                  textAnchor="end"
                  fontSize={10}
                  fill={palette.baseline}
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
            stroke={palette.baseline}
            strokeWidth={1}
          />
          <line
            x1={MARGIN.left}
            x2={right}
            y1={bottom}
            y2={bottom}
            stroke={palette.baseline}
            strokeWidth={1}
          />
          <text
            x={MARGIN.left + PLOT_WIDTH / 2}
            y={VIEWBOX_HEIGHT - 8}
            textAnchor="middle"
            fontSize={11}
            fill={palette.baseline}
          >
            Miesiąc
          </text>
          {xTicks.map((index) => {
            const point = points[index]
            if (!point) {
              return null
            }
            return (
              <text
                key={point.month}
                x={xFor(index)}
                y={bottom + 18}
                textAnchor="middle"
                fontSize={10}
                fill={palette.baseline}
              >
                {point.month}
              </text>
            )
          })}
          <polyline
            data-series="stations"
            points={stationPoints}
            fill="none"
            stroke={palette.series.primary}
            strokeWidth={2}
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <polyline
            data-series="channels"
            points={channelPoints}
            fill="none"
            stroke={palette.series.density}
            strokeWidth={2}
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          {points.map((point, index) => (
            <g key={point.month}>
              <circle
                data-series="stations-point"
                cx={xFor(index)}
                cy={yFor(point.stations)}
                r={3}
                fill={palette.series.primary}
              />
              <circle
                data-series="channels-point"
                cx={xFor(index)}
                cy={yFor(point.channels)}
                r={3}
                fill={palette.series.density}
              />
            </g>
          ))}
        </svg>
      </div>

      <div data-testid="analytics-trends-table" className="min-w-0">
        <DataTable
          rows={points}
          columns={trendColumns}
          rowKey={(row) => row.month}
          rowTestId={(row) => `analytics-trend-row-${row.month}`}
          ariaLabel="Dane trendu pokrycia"
        />
      </div>
    </div>
  )
}

const trendColumns: DataTableColumn<CoverageTrendPoint>[] = [
  {
    id: 'month',
    header: 'Miesiąc',
    mobile: 'title',
    cell: (row) => <span className="font-medium">{row.month}</span>,
  },
  {
    id: 'snapshot',
    header: 'Data migawki',
    mobile: 'meta',
    cell: (row) => (
      <span className="font-mono text-xs">{row.snapshot_date}</span>
    ),
  },
  {
    id: 'stations',
    header: 'Stacje',
    align: 'right',
    mobile: 'meta',
    cell: (row) => formatCount(row.stations),
  },
  {
    id: 'geolocated',
    header: 'Geolokalizacja',
    align: 'right',
    mobile: 'body',
    cell: (row) => formatCoveragePercent(row.geolocated, row.stations),
  },
  {
    id: 'channels',
    header: 'Kanały',
    align: 'right',
    mobile: 'meta',
    cell: (row) => formatCount(row.channels),
  },
]

/**
 * Monthly coverage trend chart for the latest snapshots, drawn with a
 * dependency-free accessible SVG (viewBox + w-full) and paired with the same
 * data as a table. Colours come from the active theme chart palette.
 */
export function CoverageTrendChart() {
  const [months, setMonths] = useState<CoverageTrendMonths>(
    DEFAULT_COVERAGE_TREND_MONTHS,
  )
  const palette = useChartPalette()
  const { data, isPending, isError, error, refetch } =
    useCoverageTrends(months)
  const points = data?.points ?? []
  const chartLabel = `Trendy pokrycia — stacje i kanały (${monthLabel(months)})`
  const emptyState = (
    <EmptyState
      title="Brak danych trendu"
      description="Historia migawek nie zawiera jeszcze danych do wykresu."
    />
  )

  return (
    <div
      data-testid="coverage-trend-chart"
      className="flex min-w-0 flex-col gap-3"
    >
      <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
        <div
          role="group"
          aria-label="Legenda wykresu"
          className="flex min-w-0 flex-wrap items-center gap-3 text-xs text-muted-foreground"
        >
          <span className="inline-flex items-center gap-1.5">
            <span
              aria-hidden="true"
              className="size-2.5 shrink-0 rounded-full"
              style={{ backgroundColor: palette.series.primary }}
            />
            <span>Stacje</span>
          </span>
          <span className="inline-flex items-center gap-1.5">
            <span
              aria-hidden="true"
              className="size-2.5 shrink-0 rounded-full"
              style={{ backgroundColor: palette.series.density }}
            />
            <span>Kanały</span>
          </span>
        </div>

        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <span className="text-xs text-muted-foreground">Zakres</span>
          <SegmentedControl
            ariaLabel="Zakres trendu"
            value={String(months)}
            onValueChange={(value) => setMonths(parseMonths(value))}
            options={MONTH_OPTIONS}
          />
        </div>
      </div>

      <QueryState
        isPending={isPending && !data}
        isError={isError && !data}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać trendów pokrycia."
        isEmpty={!isError && data !== undefined && points.length === 0}
        loading={<LoadingState />}
        empty={emptyState}
      >
        {data ? (
          <>
            {isError ? (
              <ErrorState
                message="Nie udało się odświeżyć trendów pokrycia. Pokazuję ostatnie znane dane."
                onRetry={() => refetch({ throwOnError: true })}
              />
            ) : null}
            {points.length > 0 ? (
              <TrendPlot points={points} palette={palette} label={chartLabel} />
            ) : (
              emptyState
            )}
          </>
        ) : null}
      </QueryState>
    </div>
  )
}
