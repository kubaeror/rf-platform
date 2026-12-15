import { X } from 'lucide-react'
import type { ReactNode } from 'react'

import { Button } from '@/components/ui/button'
import { cn } from '@/lib/utils'

export type FilterBarProps = {
  children: ReactNode
  className?: string
} & (
  | {
      onClear: () => void
      /** Required when `onClear` is provided: only true shows the clear action. */
      hasActiveFilters: boolean
    }
  | {
      onClear?: undefined
      hasActiveFilters?: undefined
    }
)

/**
 * Responsive wrapping filter toolbar with an optional Polish clear action.
 * Clear is only shown when the caller explicitly states filters are active;
 * omitting `hasActiveFilters` hides it rather than guessing.
 */
export function FilterBar({
  children,
  onClear,
  hasActiveFilters,
  className,
}: FilterBarProps) {
  const showClear = Boolean(onClear) && hasActiveFilters === true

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
