import { Button } from '@/components/ui/button'
import { formatCount } from '@/lib/format'
import { cn } from '@/lib/utils'

export interface PaginationProps {
  page: number
  pageCount: number
  total: number
  onPageChange: (page: number) => void
  disabled?: boolean
  className?: string
}

/**
 * Shared Polish pagination bar. Renders nothing for zero/negative totals; call
 * sites should also guard pagination so it only appears with successful data.
 */
export function Pagination({
  page,
  pageCount,
  total,
  onPageChange,
  disabled = false,
  className,
}: PaginationProps) {
  if (!Number.isFinite(total) || total <= 0) {
    return null
  }

  const safePageCount = Number.isFinite(pageCount)
    ? Math.max(1, Math.trunc(pageCount))
    : 1
  const safePage = Number.isFinite(page)
    ? Math.min(Math.max(1, Math.trunc(page)), safePageCount)
    : 1
  const previousDisabled = disabled || safePage <= 1
  const nextDisabled = disabled || safePage >= safePageCount

  return (
    <nav
      aria-label="Paginacja"
      data-slot="pagination"
      className={cn(
        'flex w-full min-w-0 flex-wrap items-center justify-between gap-3',
        className,
      )}
    >
      <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 text-sm text-muted-foreground">
        <span aria-live="polite">{`Strona ${safePage} z ${safePageCount}`}</span>
        <span>{`Łącznie: ${formatCount(total)}`}</span>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={previousDisabled}
          onClick={() => onPageChange(safePage - 1)}
        >
          Poprzednia strona
        </Button>
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={nextDisabled}
          onClick={() => onPageChange(safePage + 1)}
        >
          Następna strona
        </Button>
      </div>
    </nav>
  )
}
