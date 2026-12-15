import type { ReactNode } from 'react'

import { EmptyState } from '@/components/data/empty-state'
import { cn } from '@/lib/utils'

export function OpenDataSectionHeading({
  children,
  id,
}: {
  children: ReactNode
  id?: string
}) {
  return (
    <h2
      id={id}
      className="text-lg font-semibold tracking-tight text-foreground break-words"
    >
      {children}
    </h2>
  )
}

export function OpenDataProvenance({
  source,
  license,
  attribution,
  testId = 'open-data-provenance',
}: {
  source: string
  license: string
  attribution: string
  testId?: string
}) {
  return (
    <p
      data-testid={testId}
      className="text-xs break-words text-muted-foreground"
    >
      {`Źródło: ${source} · Licencja: ${license} · Atrybucja: ${attribution}`}
    </p>
  )
}

/**
 * Compact attribution block shared by the remaining Open Data sections.
 * Children are wrapped so long source text and links break cleanly on mobile.
 */
export function OpenDataAttribution({
  children,
  testId,
  className,
}: {
  children: ReactNode
  testId?: string
  className?: string
}) {
  return (
    <div
      data-testid={testId}
      className={cn(
        'flex min-w-0 flex-col gap-1 text-xs break-words [overflow-wrap:anywhere] text-muted-foreground',
        className,
      )}
    >
      {children}
    </div>
  )
}

/** Compact summary strip shared by Open Data source summaries. */
export function OpenDataSummary({
  children,
  testId,
  className,
}: {
  children: ReactNode
  testId?: string
  className?: string
}) {
  return (
    <div
      data-testid={testId}
      className={cn(
        'flex min-w-0 flex-wrap items-center gap-x-4 gap-y-2 rounded-lg border border-border bg-card px-3 py-2 text-sm break-words',
        className,
      )}
    >
      {children}
    </div>
  )
}

/** Shared inline note/warning banner for provenance and pending-source copy. */
export function OpenDataNote({
  children,
  testId,
  tone = 'neutral',
  role,
  className,
}: {
  children: ReactNode
  testId?: string
  tone?: 'neutral' | 'warning' | 'danger'
  role?: 'status' | 'alert'
  className?: string
}) {
  return (
    <div
      role={role}
      data-testid={testId}
      className={cn(
        'min-w-0 rounded-lg border px-3 py-2 text-xs break-words',
        tone === 'warning' &&
          'border-warning/40 bg-warning/10 text-warning',
        tone === 'danger' &&
          'border-destructive/40 bg-destructive/5 text-sm text-destructive',
        tone === 'neutral' &&
          'border-border bg-muted/30 text-muted-foreground',
        className,
      )}
    >
      {children}
    </div>
  )
}

export function OpenDataEmptyState({
  hasActiveFilters,
}: {
  hasActiveFilters: boolean
}) {
  return (
    <EmptyState
      title={
        hasActiveFilters
          ? 'Brak wyników spełniających wybrane filtry.'
          : 'Brak danych — worker nie uruchomił się jeszcze.'
      }
      description={
        hasActiveFilters
          ? 'Zmień lub wyczyść filtry, aby zobaczyć więcej wyników.'
          : 'Dane pojawią się po pierwszym udanym imporcie źródła.'
      }
    />
  )
}
