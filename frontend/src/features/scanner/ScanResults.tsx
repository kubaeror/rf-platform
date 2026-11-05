import { useVirtualizer } from '@tanstack/react-virtual'
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react'

import { Badge } from '@/components/ui/badge'
import {
  formatBearing,
  formatCount,
  formatDb,
  formatDbm,
  formatFrequencyHz,
  formatKm,
} from '@/lib/format'
import type { Audibility, Page, ScanItem, ScanParams } from '@/types/api'

import { useScan } from './useScan'

export const SCAN_PAGE_SIZE = 100

const ROW_HEIGHT = 64

const GRID_CLASS =
  'grid grid-cols-[6.5rem_minmax(9rem,1fr)_7.5rem_5.5rem_4.5rem_6rem_6rem_6rem] items-center gap-2'

const AUDIBILITY_CLASS: Record<Audibility, string> = {
  AUDIBLE:
    'border-emerald-500/40 bg-emerald-500/15 text-emerald-400',
  MARGINAL: 'border-amber-500/40 bg-amber-500/15 text-amber-400',
  OUT_OF_RANGE: 'border-slate-500/40 bg-slate-500/15 text-slate-400',
}

const COLUMNS = [
  'Słyszalność',
  'Stacja',
  'Częstotliwość',
  'Dystans',
  'Azymut',
  'EIRP',
  'Straty',
  'Odbiór',
]

interface PagesState {
  key: string
  pages: Page<ScanItem>[]
}

function stationName(item: ScanItem): string {
  return (
    item.station.station_name ??
    item.station.callsign ??
    item.station.id
  )
}

function columnId(index: number): string {
  return `scan-col-${index + 1}`
}

export interface ScanResultsProps {
  /** Validated scanner filters, or null before the first scan. */
  filters: ScanParams | null
  onSelectStation: (stationId: string) => void
}

/**
 * Virtualized, paginated scan results. The parent remounts this component
 * when the filters change, so the page offset always starts at zero.
 *
 * The grid uses ARIA table semantics: column headers carry stable ids and
 * every cell's `aria-colindex` matches its header, so screen readers can
 * associate each link-budget value with its column.
 */
export function ScanResults({
  filters,
  onSelectStation,
}: ScanResultsProps) {
  const filterKey = useMemo(() => JSON.stringify(filters), [filters])
  const [offset, setOffset] = useState(0)
  const [pagesState, setPagesState] = useState<PagesState>({
    key: filterKey,
    pages: [],
  })

  const scrollRef = useRef<HTMLDivElement>(null)

  // A new filter snapshot (including a new as-of date) starts at page zero and
  // at the top of the results. Derive the offset for the first render after the
  // change so the old page offset never leaks into the new query while the
  // reset effect catches up.
  const effectiveOffset = pagesState.key === filterKey ? offset : 0

  // Reset before paint so the first frame of a new filter/as-of snapshot does
  // not show the old scroll position (a passive effect would let one frame
  // through). The derived offset above already keeps the query on page zero.
  useLayoutEffect(() => {
    setOffset(0)

    if (scrollRef.current) {
      scrollRef.current.scrollTop = 0
    }
  }, [filterKey])

  const params = useMemo<ScanParams | null>(
    () =>
      filters
        ? { ...filters, limit: SCAN_PAGE_SIZE, offset: effectiveOffset }
        : null,
    [effectiveOffset, filters],
  )

  const {
    data,
    isPending,
    isError,
    isFetching,
    isPlaceholderData,
    refetch,
  } = useScan(params)

  useEffect(() => {
    if (!data || isPlaceholderData) {
      return
    }

    setPagesState((previous) => {
      const base = previous.key === filterKey ? previous.pages : []
      const index = base.findIndex((page) => page.offset === data.offset)
      const pages =
        index >= 0
          ? base.map((page, pageIndex) =>
              pageIndex === index ? data : page,
            )
          : [...base, data]

      pages.sort((left, right) => left.offset - right.offset)

      return { key: filterKey, pages }
    })
  }, [data, filterKey, isPlaceholderData])

  const accumulated =
    pagesState.key === filterKey
      ? pagesState.pages.flatMap((page) => page.items)
      : []
  // Paint the fetched page directly until the page-merge effect runs after
  // commit, so a successful response never flashes the empty state for one
  // frame. Placeholder data is the previous date's page, kept on screen while
  // the new scan loads.
  const items =
    accumulated.length > 0 ? accumulated : (data?.items ?? [])

  const total = data?.total ?? 0
  const hasMore = items.length < total

  // TanStack Virtual returns functions that React Compiler cannot memoize.
  // The `react-hooks/incompatible-library` exemption is scoped to this
  // `useVirtualizer` call only; it does not disable the rule anywhere else.
  // eslint-disable-next-line react-hooks/incompatible-library -- TanStack Virtual returns functions React Compiler cannot memoize
  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 8,
  })

  if (filters === null) {
    return (
      <p role="status" className="text-sm text-muted-foreground">
        Ustaw punkt i filtry, a następnie uruchom skanowanie.
      </p>
    )
  }

  return (
    <div className="flex min-h-0 flex-col gap-2">
      <div className="flex items-center justify-between text-xs text-muted-foreground">
        <span>
          {isFetching ? 'Ładowanie…' : `Znaleziono: ${formatCount(total)}`}
        </span>
      </div>

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>Nie udało się uruchomić skanowania.</p>
          <button
            type="button"
            className="mt-2 min-h-8 underline underline-offset-4"
            onClick={() => void refetch()}
          >
            Spróbuj ponownie
          </button>
        </div>
      ) : null}

      {isPending || (isPlaceholderData && items.length === 0) ? (
        <p role="status" className="text-sm text-muted-foreground">
          Skanowanie…
        </p>
      ) : null}

      {!isPending && !isError && items.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          Brak kanałów w tym obszarze
        </p>
      ) : null}

      {items.length > 0 ? (
        <div className="overflow-hidden rounded-lg border border-border">
          <div className="overflow-x-auto">
            <div
              role="grid"
              aria-label="Wyniki skanowania"
              aria-colcount={COLUMNS.length}
              aria-rowcount={items.length + 1}
              className="min-w-[46rem]"
            >
              <div
                role="row"
                aria-rowindex={1}
                className={`${GRID_CLASS} border-b border-border bg-muted/40 px-2 py-1 text-[0.7rem] tracking-wide text-muted-foreground uppercase`}
              >
                {COLUMNS.map((column, index) => (
                  <span
                    key={column}
                    id={columnId(index)}
                    role="columnheader"
                    aria-colindex={index + 1}
                  >
                    {column}
                  </span>
                ))}
              </div>

              <div
                ref={scrollRef}
                data-testid="scan-results-scroll"
                className="h-[min(60dvh,34rem)] overflow-y-auto overscroll-contain"
              >
                <div
                  className="relative w-full"
                  style={{ height: virtualizer.getTotalSize() }}
                >
                  {virtualizer.getVirtualItems().map((virtualRow) => {
                    const item = items[virtualRow.index]

                    if (!item) {
                      return null
                    }

                    return (
                      <div
                        key={`${item.station.id}-${item.channel.channel_key}`}
                        role="row"
                        aria-rowindex={virtualRow.index + 2}
                        tabIndex={0}
                        data-testid="scan-row"
                        onClick={() =>
                          onSelectStation(item.station.id)
                        }
                        onKeyDown={(event) => {
                          if (
                            event.key === 'Enter' ||
                            event.key === ' '
                          ) {
                            event.preventDefault()
                            onSelectStation(item.station.id)
                          }
                        }}
                        className={`${GRID_CLASS} absolute top-0 left-0 w-full cursor-pointer rounded-md border border-transparent px-2 text-left transition-colors hover:bg-muted/60 focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 max-lg:min-h-11`}
                        style={{
                          height: virtualRow.size,
                          transform: `translateY(${virtualRow.start}px)`,
                        }}
                      >
                        <span
                          role="gridcell"
                          aria-colindex={1}
                          aria-describedby={columnId(0)}
                        >
                          <Badge
                            variant="outline"
                            className={AUDIBILITY_CLASS[item.audibility]}
                          >
                            {item.audibility}
                          </Badge>
                        </span>
                        <span
                          role="gridcell"
                          aria-colindex={2}
                          aria-describedby={columnId(1)}
                          className="flex min-w-0 flex-col"
                        >
                          <span className="truncate text-sm font-medium">
                            {stationName(item)}
                          </span>
                          <span className="truncate text-xs text-muted-foreground">
                            {item.channel.channel_key}
                          </span>
                        </span>
                        <span
                          role="gridcell"
                          aria-colindex={3}
                          aria-describedby={columnId(2)}
                          className="text-xs"
                        >
                          {formatFrequencyHz(item.channel.freq_tx_hz)}
                        </span>
                        <span
                          role="gridcell"
                          aria-colindex={4}
                          aria-describedby={columnId(3)}
                          className="text-xs"
                        >
                          {formatKm(item.distance_km)}
                        </span>
                        <span
                          role="gridcell"
                          aria-colindex={5}
                          aria-describedby={columnId(4)}
                          className="text-xs"
                        >
                          {formatBearing(item.bearing_deg)}
                        </span>
                        <span
                          role="gridcell"
                          aria-colindex={6}
                          aria-describedby={columnId(5)}
                          className="text-xs"
                        >
                          {formatDbm(item.eirp_dbm)}
                        </span>
                        <span
                          role="gridcell"
                          aria-colindex={7}
                          aria-describedby={columnId(6)}
                          className="text-xs"
                        >
                          {formatDb(item.path_loss_db)}
                        </span>
                        <span
                          role="gridcell"
                          aria-colindex={8}
                          aria-describedby={columnId(7)}
                          className="text-xs"
                        >
                          {formatDbm(item.received_power_dbm)}
                        </span>
                      </div>
                    )
                  })}
                </div>
              </div>
            </div>
          </div>
        </div>
      ) : null}

      {hasMore ? (
        <button
          type="button"
          className="min-h-9 rounded-lg border border-border text-sm hover:bg-muted disabled:opacity-50 max-lg:min-h-11"
          disabled={isFetching}
          onClick={() => setOffset(offset + SCAN_PAGE_SIZE)}
        >
          Wczytaj więcej
        </button>
      ) : null}
    </div>
  )
}
