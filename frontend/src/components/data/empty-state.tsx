import type { ReactNode } from 'react'

import { cn } from '@/lib/utils'

export interface EmptyStateProps {
  title: ReactNode
  description?: ReactNode
  action?: ReactNode
  className?: string
  /** Override the live-region role when a caller already owns the alert. */
  role?: 'status' | 'alert' | 'none'
}

/** Shared empty-result placeholder for lists, tables, and panels. */
export function EmptyState({
  title,
  description,
  action,
  className,
  role = 'status',
}: EmptyStateProps) {
  const resolvedRole = role === 'none' ? undefined : role

  return (
    <div
      role={resolvedRole}
      data-slot="empty-state"
      className={cn(
        'flex flex-col items-center justify-center gap-2 rounded-xl border border-dashed border-border bg-muted/30 px-4 py-8 text-center',
        className,
      )}
    >
      <p className="text-sm font-medium text-foreground">{title}</p>
      {description ? (
        <p className="max-w-prose text-sm text-muted-foreground">
          {description}
        </p>
      ) : null}
      {action ? <div className="mt-2 flex flex-wrap justify-center gap-2">{action}</div> : null}
    </div>
  )
}
