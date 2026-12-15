import type { ReactNode } from 'react'

import { EmptyState } from '@/components/data/empty-state'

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
