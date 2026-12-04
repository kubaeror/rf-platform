import { cn } from '@/lib/utils'

interface SparklineProps {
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

/**
 * Dependency-free trend sparkline. The chart is decorative: the label carries
 * the product and window, and every card also shows the current value in text.
 */
export function Sparkline({
  values,
  label,
  colour = '#22d3ee',
  height = 44,
  testId,
  zeroLine = false,
  className,
}: SparklineProps) {
  const finite = values.filter((value) => Number.isFinite(value))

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
          stroke="#64748b"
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
          fill={colour}
        />
      ) : (
        <polyline
          points={points.join(' ')}
          fill="none"
          stroke={colour}
          strokeWidth={2}
          strokeLinecap="round"
          strokeLinejoin="round"
          vectorEffect="non-scaling-stroke"
        />
      )}
    </svg>
  )
}
