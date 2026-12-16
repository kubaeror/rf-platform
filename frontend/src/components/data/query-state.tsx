import type { ReactNode } from 'react'

import { apiErrorMessage } from '@/lib/apiErrors'
import { cn } from '@/lib/utils'

import { EmptyState } from './empty-state'
import { ErrorState } from './error-state'
import { LoadingState } from './loading-state'

export interface QueryStateProps {
  isPending: boolean
  isError: boolean
  error: unknown
  onRetry?: () => void | Promise<unknown>
  /** Polish fallback used when the error has no mapped API message. */
  errorFallback?: string
  isEmpty?: boolean

  empty?: ReactNode
  loading?: ReactNode
  children: ReactNode
  className?: string
}

const QUERY_ERROR_FALLBACK = 'Nie udało się pobrać danych.'

/**
 * Mutually exclusive query lifecycle wrapper: pending first, then error, then
 * empty, and only then the data children. An error can never be masked by an
 * empty state or by stale children.
 */
export function QueryState({
  isPending,
  isError,
  error,
  onRetry,
  errorFallback,
  isEmpty = false,
  empty,
  loading,
  children,
  className,
}: QueryStateProps) {
  if (isPending) {
    return (
      <div
        data-slot="query-state"
        data-state="loading"
        className={cn('min-w-0', className)}
      >
        {loading ?? <LoadingState />}
      </div>
    )
  }

  if (isError) {
    return (
      <div
        data-slot="query-state"
        data-state="error"
        className={cn('min-w-0', className)}
      >
        <ErrorState
          message={apiErrorMessage(
            error,
            errorFallback ?? QUERY_ERROR_FALLBACK,
          )}
          onRetry={onRetry}
        />
      </div>
    )
  }

  if (isEmpty) {
    return (
      <div
        data-slot="query-state"
        data-state="empty"
        className={cn('min-w-0', className)}
      >
        {empty ?? <EmptyState title="Brak danych" />}
      </div>
    )
  }

  return (
    <div
      data-slot="query-state"
      data-state="ready"
      className={cn('min-w-0', className)}
    >
      {children}
    </div>
  )
}
