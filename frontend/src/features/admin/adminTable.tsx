import { ArrowDown, ArrowUp, ArrowUpDown } from 'lucide-react'

import { Button } from '@/components/ui/button'
import type { SortDirection } from '@/types/api'

export interface SortableHeaderProps {
  field: string
  label: string
  activeField: string | null
  order: SortDirection
  onSort: (field: string) => void
}

export function sortAriaValue(
  activeField: string | null,
  order: SortDirection,
  field: string,
): 'ascending' | 'descending' | 'none' {
  if (activeField !== field) {
    return 'none'
  }

  return order === 'asc' ? 'ascending' : 'descending'
}

/** Sort button used inside DataTable headers with stable Polish labels. */
export function SortableHeader({
  field,
  label,
  activeField,
  order,
  onSort,
}: SortableHeaderProps) {
  const active = activeField === field

  return (
    <Button
      type="button"
      variant="ghost"
      size="xs"
      aria-label={`${label} — sortuj`}
      onClick={() => onSort(field)}
    >
      {label}
      {active ? (
        order === 'asc' ? (
          <ArrowUp aria-hidden="true" />
        ) : (
          <ArrowDown aria-hidden="true" />
        )
      ) : (
        <ArrowUpDown aria-hidden="true" className="text-muted-foreground" />
      )}
    </Button>
  )
}
