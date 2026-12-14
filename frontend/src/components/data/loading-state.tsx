import { Skeleton } from '@/components/ui/skeleton'
import { cn } from '@/lib/utils'

export type LoadingStateVariant =
  | 'default'
  | 'table'
  | 'cards'
  | 'detail'
  | 'inline'

export interface LoadingStateProps {
  variant?: LoadingStateVariant
  className?: string
}

function LoadingSkeleton({ variant }: { variant: LoadingStateVariant }) {
  if (variant === 'inline') {
    return (
      <div className="flex items-center gap-2">
        <Skeleton className="size-4 shrink-0 rounded-full" />
        <Skeleton className="h-4 w-40 max-w-full" />
      </div>
    )
  }

  if (variant === 'cards') {
    return (
      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
        {Array.from({ length: 3 }, (_, index) => (
          <div
            key={index}
            className="flex flex-col gap-3 rounded-xl border border-border bg-card p-4"
          >
            <Skeleton className="h-4 w-1/3" />
            <Skeleton className="h-6 w-2/3" />
            <Skeleton className="h-3 w-full" />
          </div>
        ))}
      </div>
    )
  }

  if (variant === 'detail') {
    return (
      <div className="flex flex-col gap-3">
        <Skeleton className="h-7 w-56 max-w-full" />
        <Skeleton className="h-4 w-full" />
        <Skeleton className="h-4 w-5/6" />
        <Skeleton className="mt-2 h-32 w-full" />
      </div>
    )
  }

  if (variant === 'table') {
    return (
      <div className="flex flex-col gap-2">
        <Skeleton className="h-9 w-full" />
        <Skeleton className="h-11 w-full" />
        <Skeleton className="h-11 w-full" />
        <Skeleton className="h-11 w-full" />
      </div>
    )
  }

  return (
    <div className="flex flex-col gap-2">
      <Skeleton className="h-4 w-1/3" />
      <Skeleton className="h-4 w-full" />
      <Skeleton className="h-4 w-2/3" />
    </div>
  )
}

/**
 * Skeleton loading region shared by queries and pages. The variant only changes
 * the skeleton geometry; the accessible live status stays the same.
 */
export function LoadingState({
  variant = 'default',
  className,
}: LoadingStateProps) {
  return (
    <div
      role="status"
      aria-label="Ładowanie…"
      aria-busy="true"
      aria-live="polite"
      data-slot="loading-state"
      data-variant={variant}
      className={cn('w-full min-w-0', className)}
    >
      <div aria-hidden="true">
        <LoadingSkeleton variant={variant} />
      </div>
    </div>
  )
}
