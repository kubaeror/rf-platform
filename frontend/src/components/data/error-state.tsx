import { CircleAlert } from 'lucide-react'
import type { ReactNode } from 'react'

import { Button } from '@/components/ui/button'
import { cn } from '@/lib/utils'

export interface ErrorStateProps {
  message: ReactNode
  onRetry?: () => void | Promise<void>
  retryLabel?: string
  className?: string
}

/**
 * Shared error panel. Callers pass a translated message (e.g. from
 * `apiErrorMessage`); the retry button is always a real button with a 44px
 * coarse-pointer target via the Button primitive.
 */
export function ErrorState({
  message,
  onRetry,
  retryLabel = 'Spróbuj ponownie',
  className,
}: ErrorStateProps) {
  return (
    <div
      role="alert"
      data-slot="error-state"
      className={cn(
        'flex flex-col items-start gap-3 rounded-xl border border-destructive/40 bg-destructive/5 p-4 text-sm text-destructive',
        className,
      )}
    >
      <div className="flex items-start gap-2">
        <CircleAlert aria-hidden="true" className="mt-0.5 size-4 shrink-0" />
        <div className="min-w-0 break-words">{message}</div>
      </div>
      {onRetry ? (
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={() => {
            void onRetry()
          }}
        >
          {retryLabel}
        </Button>
      ) : null}
    </div>
  )
}
