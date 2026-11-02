import { formatCount } from '@/lib/format'

export interface LiveListStatusProps {
  total: number
  isPending: boolean
  isFetching: boolean
  hasBbox: boolean
}

/**
 * The result count for a live list. Background polls keep the last count
 * visible and show only a small refresh hint instead of flashing a loading
 * label over data that is still on screen.
 */
export function LiveListStatus({
  total,
  isPending,
  isFetching,
  hasBbox,
}: LiveListStatusProps) {
  return (
    <div className="flex items-center justify-between gap-2 text-xs text-muted-foreground">
      <span className="inline-flex items-center gap-1.5">
        {isPending ? 'Ładowanie…' : `Znaleziono: ${formatCount(total)}`}
        {!isPending && isFetching ? (
          <span
            role="status"
            aria-label="Odświeżanie listy"
            className="inline-flex items-center gap-1 text-[0.7rem] opacity-75"
          >
            <span
              aria-hidden="true"
              className="size-1.5 animate-pulse rounded-full bg-muted-foreground"
            />
            Aktualizacja…
          </span>
        ) : null}
      </span>
      {hasBbox ? <span>Widoczny obszar mapy</span> : null}
    </div>
  )
}
