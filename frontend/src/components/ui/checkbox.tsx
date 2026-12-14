import * as React from "react"
import { Check as CheckIcon } from "lucide-react"
import { Checkbox as CheckboxPrimitive } from "radix-ui"

import { Label } from "@/components/ui/label"
import { cn } from "@/lib/utils"

interface CheckboxProps
  extends Omit<
    React.ComponentProps<typeof CheckboxPrimitive.Root>,
    "checked" | "onCheckedChange" | "id"
  > {
  id: string
  label: React.ReactNode
  checked?: boolean
  onCheckedChange?: (checked: boolean) => void
  description?: React.ReactNode
  disabled?: boolean
  invalid?: boolean
}

function Checkbox({
  id,
  label,
  checked,
  onCheckedChange,
  description,
  disabled,
  invalid = false,
  className,
  "aria-invalid": ariaInvalid,
  "aria-describedby": ariaDescribedBy,
  ...props
}: CheckboxProps) {
  const labelId = `${id}-label`
  const descriptionId = description ? `${id}-description` : undefined
  const describedBy =
    [descriptionId, ariaDescribedBy].filter(Boolean).join(" ") || undefined

  return (
    <div
      data-slot="checkbox-field"
      className="flex items-start gap-2 pointer-coarse:gap-0"
    >
      <CheckboxPrimitive.Root
        id={id}
        data-slot="checkbox"
        checked={checked}
        onCheckedChange={
          onCheckedChange
            ? (state) => onCheckedChange(state === true)
            : undefined
        }
        disabled={disabled}
        aria-invalid={invalid || ariaInvalid || undefined}
        aria-labelledby={labelId}
        aria-describedby={describedBy}
        className={cn(
          "group/checkbox peer pointer-coarse:min-h-11 pointer-coarse:min-w-11 inline-flex size-5 shrink-0 items-center justify-center rounded-md outline-none disabled:cursor-not-allowed disabled:opacity-50",
          className
        )}
        {...props}
      >
        <span
          data-slot="checkbox-indicator"
          className="flex size-5 items-center justify-center rounded-md border border-input bg-background text-primary-foreground shadow-xs transition-colors group-focus-visible/checkbox:ring-3 group-focus-visible/checkbox:ring-ring/50 group-aria-invalid/checkbox:border-destructive group-aria-invalid/checkbox:ring-3 group-aria-invalid/checkbox:ring-destructive/20 group-data-[state=checked]/checkbox:border-primary group-data-[state=checked]/checkbox:bg-primary"
        >
          <CheckboxPrimitive.Indicator
            data-slot="checkbox-check"
            className="flex items-center justify-center text-current"
          >
            <CheckIcon className="size-3.5" aria-hidden="true" />
          </CheckboxPrimitive.Indicator>
        </span>
      </CheckboxPrimitive.Root>
      <Label
        htmlFor={id}
        className="min-w-0 flex-col items-start gap-0.5 text-left text-sm leading-5 font-medium pointer-coarse:pt-3"
      >
        <span id={labelId}>{label}</span>
        {description ? (
          <span
            id={descriptionId}
            data-slot="checkbox-description"
            className="text-xs leading-4 font-normal text-muted-foreground"
          >
            {description}
          </span>
        ) : null}
      </Label>
    </div>
  )
}

export { Checkbox }
export type { CheckboxProps }
