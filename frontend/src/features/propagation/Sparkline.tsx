import { useEffect, useState } from 'react'

import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { apiErrorMessage } from '@/lib/apiErrors'
import { cn } from '@/lib/utils'
import { useChartPalette } from '@/theme/chartPalette'

export interface SeriesChartState {
  isPending?: boolean
  isError?: boolean
  error?: unknown
  onRetry?: () => void | Promise<unknown>
}

export interface SparklineProps extends SeriesChartState {
  values: number[]
  label: string
  colour?: string
  height?: number
  testId?: string
  /** Include zero in the vertical range and draw a dashed baseline. */
  zeroLine?: boolean
  className?: string
}

const VIEWBOX_WIDTH = 240
const PADDING = 4
const REDUCED_MOTION_QUERY = '(prefers-reduced-motion: reduce)'

function prefersReducedMotion(): boolean {
  return (
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia(REDUCED_MOTION_QUERY).matches
  )
}

function usePrefersReducedMotion(): boolean {
  const [reduced, setReduced] = useState(prefersReducedMotion)

  useEffect(() => {
    if (
      typeof window === 'undefined' ||
      typeof window.matchMedia !== 'function'
    ) {
      return
    }

    const query = window.matchMedia(REDUCED_MOTION_QUERY)
    const update = () => setReduced(query.matches)
    update()

    if (typeof query.addEventListener === 'function') {
      query.addEventListener('change', update)
      return () => query.removeEventListener('change', update)
    }

    if (typeof query.addListener === 'function') {
      query.addListener(update)
      return () => query.removeListener(update)
    }

    return
  }, [])

  return reduced
}

/**
 * Dependency-free trend sparkline. The chart is decorative: the label carries
 * the product and window, and every card also shows the current value in text.
 * Colours come from the active chart palette and the fade-in respects
 * `prefers-reduced-motion`.
 */
export function Sparkline({
  values,
  label,
  colour,
  height = 44,
  testId,
  zeroLine = false,
  className,
  isPending = false,
  isError = false,
  error,
  onRetry,
}: SparklineProps) {
  const palette = useChartPalette()
  const reducedMotion = usePrefersReducedMotion()
  const strokeColour = colour ?? palette.series.primary
  const finite = values.filter((value) => Number.isFinite(value))

  if (isError) {
    return (
      <div
        data-testid={testId ? `${testId}-error` : undefined}
        className="w-full min-w-0"
      >
        <ErrorState
          message={apiErrorMessage(
            error,
            'Nie udało się pobrać danych wykresu.',
          )}
          onRetry={onRetry}
          className="gap-2 rounded-lg p-3 text-xs"
        />
      </div>
    )
  }

  if (isPending && finite.length === 0) {
    return (
      <div
        data-testid={testId ? `${testId}-loading` : undefined}
        className="w-full min-w-0 py-2"
      >
        <LoadingState variant="inline" />
      </div>
    )
  }

  if (finite.length === 0) {
    return (
      <p role="status" className="py-3 text-xs text-muted-foreground">
        Brak danych do wykresu.
      </p>
    )
  }

  let minimum = Math.min(...finite)
  let maximum = Math.max(...finite)

  if (zeroLine) {
    minimum = Math.min(minimum, 0)
    maximum = Math.max(maximum, 0)
  }

  if (minimum === maximum) {
    minimum -= 1
    maximum += 1
  }

  const span = maximum - minimum
  const drawableWidth = VIEWBOX_WIDTH - PADDING * 2
  const drawableHeight = height - PADDING * 2

  const points = finite.map((value, index) => {
    const x =
      finite.length === 1
        ? VIEWBOX_WIDTH / 2
        : PADDING + (index * drawableWidth) / (finite.length - 1)
    const y = PADDING + ((maximum - value) * drawableHeight) / span

    return `${x.toFixed(1)},${y.toFixed(1)}`
  })

  const zeroY = PADDING + ((maximum - 0) * drawableHeight) / span

  return (
    <svg
      data-testid={testId}
      role="img"
      aria-label={label}
      width="100%"
      height={height}
      viewBox={`0 0 ${VIEWBOX_WIDTH} ${height}`}
      preserveAspectRatio="none"
      className={cn('block w-full', className)}
    >
      {zeroLine ? (
        <line
          x1={PADDING}
          x2={VIEWBOX_WIDTH - PADDING}
          y1={zeroY}
          y2={zeroY}
          stroke={palette.baseline}
          strokeDasharray="3 3"
          strokeWidth={1}
          vectorEffect="non-scaling-stroke"
        />
      ) : null}
      {finite.length === 1 ? (
        <circle
          cx={VIEWBOX_WIDTH / 2}
          cy={PADDING + drawableHeight / 2}
          r={2.5}
          fill={strokeColour}
        />
      ) : (
        <polyline
          points={points.join(' ')}
          fill="none"
          stroke={strokeColour}
          strokeWidth={2}
          strokeLinecap="round"
          strokeLinejoin="round"
          vectorEffect="non-scaling-stroke"
          style={
            reducedMotion
              ? undefined
              : { animation: 'rf-sparkline-fade 180ms ease-out' }
          }
        />
      )}
    </svg>
  )
}
