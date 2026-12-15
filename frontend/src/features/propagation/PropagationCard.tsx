import type { ReactNode } from 'react'

import { Badge } from '@/components/ui/badge'
import { cn } from '@/lib/utils'

import { Sparkline, type SeriesChartState } from './Sparkline'
import { formatUtcDateTime, trendDelta } from './format'

/** Amber badge shared by every stale card. */
export function StaleBadge({ stale }: { stale: boolean }) {
  if (!stale) {
    return null
  }

  return (
    <Badge
      variant="outline"
      data-testid="stale-badge"
      className="border-warning/40 bg-warning/10 text-warning"
      title="Ostatnia udana aktualizacja tego produktu jest starsza niż dozwolona."
    >
      Nieaktualne
    </Badge>
  )
}

/** `as_of` and stale state required on every propagation card. */
export function CardAsOf({
  asOf,
  stale,
}: {
  asOf: string | null
  stale: boolean
}) {
  return (
    <div className="flex flex-wrap items-center justify-end gap-2 text-xs text-muted-foreground">
      <span data-testid="card-as-of">Stan na: {formatUtcDateTime(asOf)}</span>
      <StaleBadge stale={stale} />
    </div>
  )
}

export interface PropagationCardProps {
  id: string
  title: string
  description?: string
  asOf: string | null
  stale: boolean
  action?: ReactNode
  className?: string
  children: ReactNode
}

/** One dashboard card with a consistent heading and freshness header. */
export function PropagationCard({
  id,
  title,
  description,
  asOf,
  stale,
  action,
  className,
  children,
}: PropagationCardProps) {
  const titleId = `${id}-title`

  return (
    <section
      data-testid={id}
      aria-labelledby={titleId}
      className={cn(
        '@container flex min-w-0 flex-col gap-4 rounded-xl border border-border bg-card p-5 shadow-sm',
        className,
      )}
    >
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h2 id={titleId} className="text-sm font-semibold">
            {title}
          </h2>
          {description ? (
            <p className="text-xs text-muted-foreground">{description}</p>
          ) : null}
        </div>
        <div className="flex flex-col items-end gap-1.5">
          {action}
          <CardAsOf asOf={asOf} stale={stale} />
        </div>
      </header>
      {children}
    </section>
  )
}

/** Explicit placeholder so partial data never renders a blank card. */
export function EmptyData({ message = 'Brak danych' }: { message?: string }) {
  return (
    <p role="status" className="text-sm text-muted-foreground">
      {message}
    </p>
  )
}

export function Metric({
  label,
  value,
  sub,
  highlight = false,
}: {
  label: string
  value: ReactNode
  sub?: ReactNode
  highlight?: boolean
}) {
  return (
    <div
      className={cn(
        'flex min-w-0 flex-col gap-0.5 rounded-md px-2 py-1.5',
        highlight ? 'bg-destructive/10 ring-1 ring-destructive/30' : '',
      )}
    >
      <dt className="text-xs text-muted-foreground">{label}</dt>
      <dd
        className={cn(
          'text-lg font-semibold break-words',
          highlight ? 'text-destructive' : '',
        )}
      >
        {value}
      </dd>
      {sub ? <dd className="text-xs text-muted-foreground">{sub}</dd> : null}
    </div>
  )
}

export function MiniTrend({
  label,
  values,
  unit,
  windowLabel,
  colour,
  digits = 1,
  zeroLine = false,
  testId,
  state,
}: {
  label: string
  values: number[]
  unit: string
  windowLabel: string
  colour?: string
  digits?: 0 | 1 | 2
  zeroLine?: boolean
  testId?: string
  state?: SeriesChartState
}) {
  const delta = trendDelta(values, unit, digits)

  return (
    <div className="flex min-w-0 flex-col gap-0.5">
      <div className="flex items-baseline justify-between gap-2 text-xs">
        <span className="text-muted-foreground">{label}</span>
        <span className="text-muted-foreground">{windowLabel}</span>
      </div>
      <Sparkline
        values={values}
        label={`${label}, ${windowLabel}`}
        colour={colour}
        testId={testId}
        zeroLine={zeroLine}
        {...(state ?? {})}
      />
      {delta ? (
        <span className="text-[11px] text-muted-foreground">
          {delta} · {windowLabel}
        </span>
      ) : null}
    </div>
  )
}
