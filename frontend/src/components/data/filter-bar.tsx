import { X } from 'lucide-react'
import type { ReactNode } from 'react'

import { Button } from '@/components/ui/button'
import { cn } from '@/lib/utils'

export interface FilterBarProps {
  children: ReactNode
  onClear?: () => void
  hasActiveFilters?: boolean
  className?: string
}

/** Responsive wrapping filter toolbar with an optional Polish clear action. */
export function FilterBar({
  children,
  onClear,
  hasActiveFilters,
  className,
}: FilterBarProps) {
  const showClear = Boolean(onClear) && hasActiveFilters !== false

  return (
    <div
      role="group"
      aria-label="Filtry"
      data-slot="filter-bar"
      className={cn(
        'flex w-full min-w-0 flex-wrap items-end gap-2',
        className,
      )}
    >
      <div className="flex min-w-0 flex-1 flex-wrap items-end gap-2">
        {children}
      </div>
      {showClear && onClear ? (
        <Button type="button" variant="outline" size="sm" onClick={onClear}>
          <X aria-hidden="true" className="size-3.5" />
          Wyczyść filtry
        </Button>
      ) : null}
    </div>
  )
}
