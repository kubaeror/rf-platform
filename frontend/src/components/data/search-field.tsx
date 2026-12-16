import { Search } from 'lucide-react'
import { useId } from 'react'

import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { cn } from '@/lib/utils'

export interface SearchFieldProps {
  label: string
  /** Optional accessible name that overrides the visible label. */
  ariaLabel?: string
  value: string
  onChange: (value: string) => void
  placeholder?: string
  id?: string
  hideLabel?: boolean
  className?: string
}

/**
 * Controlled search input. The input value updates immediately; debounce the
 * derived query with `useDebouncedValue` in the consuming component.
 */
export function SearchField({
  label,
  ariaLabel,
  value,
  onChange,
  placeholder,
  id,
  hideLabel = false,
  className,
}: SearchFieldProps) {
  const generatedId = useId()
  const inputId = id ?? generatedId

  return (
    <div
      data-slot="search-field"
      className={cn('flex min-w-0 flex-col gap-1', className)}
    >
      <Label htmlFor={inputId} className={hideLabel ? 'sr-only' : undefined}>
        {label}
      </Label>
      <div className="relative min-w-0">
        <Search
          aria-hidden="true"
          className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground"
        />
        <Input
          id={inputId}
          type="search"
          aria-label={ariaLabel}
          value={value}
          placeholder={placeholder}
          onChange={(event) => onChange(event.target.value)}
          className="pl-9"
        />
      </div>
    </div>
  )
}
