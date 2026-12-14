import type { ReactNode } from 'react'

import { cn } from '@/lib/utils'

export type MetricListColumns = 1 | 2 | 3

export interface MetricListItem {
  label: string
  value: ReactNode
  hint?: ReactNode
}

export interface MetricListProps {
  items: readonly MetricListItem[]
  columns?: MetricListColumns
  className?: string
}

const COLUMN_CLASS: Record<MetricListColumns, string> = {
  1: 'grid-cols-1',
  2: 'grid-cols-1 sm:grid-cols-2',
  3: 'grid-cols-1 sm:grid-cols-2 lg:grid-cols-3',
}

/** Shared definition-list metric grid for detail panels and summary cards. */
export function MetricList({
  items,
  columns = 2,
  className,
}: MetricListProps) {
  return (
    <dl
      data-slot="metric-list"
      className={cn('grid min-w-0 gap-3', COLUMN_CLASS[columns], className)}
    >
      {items.map((item, index) => (
        <div
          key={`${item.label}-${index}`}
          className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-card p-3"
        >
          <dt className="text-xs text-muted-foreground">{item.label}</dt>
          <dd className="min-w-0 text-sm">
            <span className="block font-medium break-words">
              {item.value}
            </span>
            {item.hint ? (
              <span className="mt-0.5 block text-xs break-words text-muted-foreground">
                {item.hint}
              </span>
            ) : null}
          </dd>
        </div>
      ))}
    </dl>
  )
}
