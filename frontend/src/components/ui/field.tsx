import * as React from "react"

import { Label } from "@/components/ui/label"
import { cn } from "@/lib/utils"

interface FieldControlProps {
  id: string
  "aria-invalid"?: true
  "aria-describedby"?: string
  "aria-required"?: true
  required?: true
}

interface FieldProps {
  id: string
  label: React.ReactNode
  hint?: React.ReactNode
  error?: React.ReactNode
  /** Optional explicit error id for preserving legacy field associations. */
  errorId?: string
  required?: boolean
  className?: string
  children: (props: FieldControlProps) => React.ReactNode
}

function Field({
  id,
  label,
  hint,
  error,
  errorId: errorIdProp,
  required = false,
  className,
  children,
}: FieldProps) {
  const hintId = hint ? `${id}-hint` : undefined
  const errorId = error ? (errorIdProp ?? `${id}-error`) : undefined
  const describedBy = [hintId, errorId].filter(Boolean).join(" ") || undefined

  const controlProps: FieldControlProps = {
    id,
    ...(error ? { "aria-invalid": true as const } : {}),
    ...(describedBy ? { "aria-describedby": describedBy } : {}),
    ...(required
      ? { "aria-required": true as const, required: true as const }
      : {}),
  }

  return (
    <div data-slot="field" className={cn("grid gap-2", className)}>
      <div className="flex items-center gap-1">
        <Label htmlFor={id} className="gap-1">
          <span>{label}</span>
        </Label>
        {required ? (
          <span aria-hidden="true" className="text-destructive">
            *
          </span>
        ) : null}
      </div>
      {children(controlProps)}
      {hint ? (
        <p
          id={hintId}
          data-slot="field-hint"
          className="text-xs text-muted-foreground"
        >
          {hint}
        </p>
      ) : null}
      {error ? (
        <p
          id={errorId}
          data-slot="field-error"
          role="alert"
          className="text-xs text-destructive"
        >
          {error}
        </p>
      ) : null}
    </div>
  )
}

export { Field }
export type { FieldControlProps, FieldProps }
