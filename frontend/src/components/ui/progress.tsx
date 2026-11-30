import * as React from "react"

import { cn } from "@/lib/utils"

export interface ProgressProps extends React.ComponentProps<"div"> {
  value?: number | null
  indeterminate?: boolean
  label: string
}

function Progress({
  value,
  indeterminate = false,
  label,
  className,
  ...props
}: ProgressProps) {
  const determinate =
    !indeterminate && typeof value === "number" && Number.isFinite(value)
  const percentage = determinate ? Math.min(100, Math.max(0, value)) : null

  return (
    <div
      data-slot="progress"
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={percentage ?? undefined}
      className={cn(
        "relative h-2 w-full overflow-hidden rounded-full bg-muted",
        className
      )}
      {...props}
    >
      <div
        data-slot="progress-indicator"
        className={cn(
          "h-full bg-primary transition-all",
          determinate ? null : "animate-pulse bg-primary/50"
        )}
        style={percentage === null ? undefined : { width: `${percentage}%` }}
      />
    </div>
  )
}

export { Progress }
