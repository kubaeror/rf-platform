import { useEffect, useId, useState, type ReactNode } from 'react'

import { Button } from '@/components/ui/button'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { useDebouncedValue } from '@/lib/useDebouncedValue'
import { cn } from '@/lib/utils'

const COUNTRY_FIELD_ERROR = 'Podaj dwuliterowy kod kraju ISO2 (np. PL).'

export interface CountryFilterFieldProps {
  /** Canonical ISO2 uppercase code from the URL, or null when unset. */
  value: string | null
  /** Called with a canonical uppercase ISO2 code or null when cleared. */
  onChange: (value: string | null) => void
  id?: string
  className?: string
}

const ISO2 = /^[A-Z]{2}$/

/**
 * Shared country filter used by every network list. Accepts lowercase input,
 * canonicalizes to uppercase and only commits a valid two-letter ISO2 code.
 */
export function CountryFilterField({
  value,
  onChange,
  id,
  className,
}: CountryFilterFieldProps) {
  const generatedId = useId()
  const inputId = id ?? generatedId
  const [draft, setDraft] = useState(value ?? '')
  const [syncedValue, setSyncedValue] = useState(value)

  if (value !== syncedValue) {
    setSyncedValue(value)
    setDraft(value ?? '')
  }

  const debounced = useDebouncedValue(draft, 250)

  useEffect(() => {
    // Ignore a stale debounced draft after an external URL clear/replace
    // resets `draft`; only a settled draft equal to the visible input commits.
    if (debounced !== draft) {
      return
    }

    const normalized = debounced.trim().toUpperCase()
    if (normalized === '') {
      if (value !== null) {
        onChange(null)
      }
      return
    }

    if (!ISO2.test(normalized)) {
      return
    }

    if (normalized !== value) {
      onChange(normalized)
    }
  }, [debounced, draft, onChange, value])

  const normalizedDraft = draft.trim().toUpperCase()
  const invalidDraft =
    debounced === draft &&
    normalizedDraft !== '' &&
    !ISO2.test(normalizedDraft)
  const showClear = draft !== '' || value !== null

  return (
    <Field
      id={inputId}
      label="Kraj (ISO2)"
      error={invalidDraft ? COUNTRY_FIELD_ERROR : undefined}
      className={cn('min-w-0 flex-1 basis-full sm:basis-40', className)}
    >
      {({ id: controlId, ...controlProps }) => (
        <div className="flex min-w-0 items-center gap-1">
          <Input
            id={controlId}
            {...controlProps}
            value={draft}
            placeholder="np. PL, DE"
            autoComplete="off"
            onChange={(event) => setDraft(event.target.value)}
            className="min-w-0 flex-1"
          />
          {showClear ? (
            <Button
              type="button"
              variant="outline"
              size="sm"
              aria-label="Wyczyść filtr kraju"
              onClick={() => {
                setDraft('')
                if (value !== null) {
                  onChange(null)
                }
              }}
            >
              Wyczyść
            </Button>
          ) : null}
        </div>
      )}
    </Field>
  )
}

export function NetworkSectionHeading({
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

export function NetworkSubHeading({
  children,
  size = 'sm',
}: {
  children: ReactNode
  size?: 'sm' | 'md'
}) {
  return (
    <h3
      className={cn(
        'font-semibold tracking-tight break-words',
        size === 'md' ? 'text-base' : 'text-sm text-foreground',
      )}
    >
      {children}
    </h3>
  )
}

export function NetworkNote({
  children,
  tone = 'neutral',
  testId,
  role,
}: {
  children: ReactNode
  tone?: 'neutral' | 'warning' | 'danger'
  testId?: string
  role?: 'status' | 'alert'
}) {
  return (
    <div
      role={role}
      data-testid={testId}
      className={cn(
        'min-w-0 rounded-lg border px-3 py-2 text-xs break-words [overflow-wrap:anywhere]',
        tone === 'warning' &&
          'border-warning/40 bg-warning/10 text-warning',
        tone === 'danger' &&
          'border-destructive/40 bg-destructive/5 text-sm text-destructive',
        tone === 'neutral' &&
          'border-border bg-muted/30 text-muted-foreground',
      )}
    >
      {children}
    </div>
  )
}

export function NetworkClearButton({
  onClick,
  label = 'Wyczyść filtry',
}: {
  onClick: () => void
  label?: string
}) {
  return (
    <Button type="button" variant="outline" size="sm" onClick={onClick}>
      {label}
    </Button>
  )
}
