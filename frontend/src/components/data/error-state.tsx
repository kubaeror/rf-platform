import { CircleAlert } from 'lucide-react'
import { useEffect, useRef, useState, type ReactNode } from 'react'

import { Button } from '@/components/ui/button'
import { cn } from '@/lib/utils'

export interface ErrorStateProps {
  message: ReactNode
  onRetry?: () => void | Promise<unknown>
  retryLabel?: string
  className?: string
}

/**
 * Shared error panel. Callers pass a translated message (e.g. from
 * `apiErrorMessage`); the retry button is always a real button with a 44px
 * coarse-pointer target via the Button primitive. Async retries disable the
 * button while pending and never leak a rejected retry promise.
 */
export function ErrorState({
  message,
  onRetry,
  retryLabel = 'Spróbuj ponownie',
  className,
}: ErrorStateProps) {
  const [isRetrying, setIsRetrying] = useState(false)
  const [retryFailed, setRetryFailed] = useState(false)
  const mountedRef = useRef(true)

  useEffect(() => {
    mountedRef.current = true

    return () => {
      mountedRef.current = false
    }
  }, [])

  async function handleRetry() {
    if (!onRetry || isRetrying) {
      return
    }

    setIsRetrying(true)
    setRetryFailed(false)

    try {
      await onRetry()
    } catch {
      if (mountedRef.current) {
        setRetryFailed(true)
      }
    } finally {
      if (mountedRef.current) {
        setIsRetrying(false)
      }
    }
  }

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
      {retryFailed ? (
        <p data-slot="error-state-retry-error" className="text-xs break-words">
          Nie udało się ponowić próby. Spróbuj ponownie.
        </p>
      ) : null}
      {onRetry ? (
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={isRetrying}
          aria-busy={isRetrying || undefined}
          onClick={() => {
            void handleRetry()
          }}
        >
          {retryLabel}
        </Button>
      ) : null}
    </div>
  )
}
