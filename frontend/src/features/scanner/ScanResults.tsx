import { useVirtualizer } from '@tanstack/react-virtual'
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react'

import { EmptyState } from '@/components/data/empty-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge, type StatusTone } from '@/components/data/status-badge'
import { Button } from '@/components/ui/button'
import {
  formatBearing,
  formatCount,
  formatDb,
  formatDbm,
} from '@/lib/format'
import { isKnownLabel, labelOf } from '@/lib/labels'
import { useFormat } from '@/lib/useFormat'
import type { Audibility, Page, ScanItem, ScanParams } from '@/types/api'

import { useScan } from './useScan'

export const SCAN_PAGE_SIZE = 100

const ROW_HEIGHT = 64

const GRID_CLASS =
  'grid grid-cols-[6.5rem_minmax(9rem,1fr)_7.5rem_5.5rem_4.5rem_6rem_6rem_6rem] items-center gap-2'

const AUDIBILITY_TONE: Record<Audibility, StatusTone> = {
  AUDIBLE: 'success',
  MARGINAL: 'warning',
  OUT_OF_RANGE: 'danger',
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

function audibilityTone(audibility: string): StatusTone {
  if (
    audibility === 'AUDIBLE' ||
    audibility === 'MARGINAL' ||
    audibility === 'OUT_OF_RANGE'
  ) {
    return AUDIBILITY_TONE[audibility]
  }

  return 'neutral'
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
 * associate each link-budget value with its column. Rows use a roving
 * tabindex so only one result is in the tab order at a time; arrow keys move
 * between rows and Enter/Space selects the station.
 */
export function ScanResults({
  filters,
  onSelectStation,
}: ScanResultsProps) {
  const { formatFrequencyHz, formatKm } = useFormat()
  const filterKey = useMemo(() => JSON.stringify(filters), [filters])
  const [offset, setOffset] = useState(0)
  const [pagesState, setPagesState] = useState<PagesState>({
    key: filterKey,
    pages: [],
  })
  const [activeRowIndex, setActiveRowIndex] = useState(0)
  const rowRefs = useRef(new Map<number, HTMLDivElement>())
  const programmaticFocusRef = useRef(false)
  const pendingFocusIndexRef = useRef<number | null>(null)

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
    error,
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

  function focusElement(element: HTMLElement) {
    // Focus can be moved programmatically to a fallback row while the logical
    // active row is still off-screen. That must not overwrite the active index.
    programmaticFocusRef.current = true
    try {
      element.focus()
    } finally {
      programmaticFocusRef.current = false
    }
  }

  function focusRow(index: number) {
    if (items.length === 0) {
      return
    }

    const clamped = Math.min(Math.max(index, 0), items.length - 1)
    setActiveRowIndex(clamped)
    virtualizer.scrollToIndex(clamped, { align: 'auto' })

    const direct = rowRefs.current.get(clamped)
    if (direct) {
      pendingFocusIndexRef.current = null
      focusElement(direct)
      return
    }

    // In a virtualized list the target row may not be mounted yet. Keep the
    // logical active index on the target, remember it for once it mounts, and
    // focus the nearest rendered row so keyboard focus is not dropped.
    pendingFocusIndexRef.current = clamped

    const rendered = [...rowRefs.current.keys()].sort(
      (left, right) => left - right,
    )
    const fallback =
      clamped > activeRowIndex
        ? rendered[rendered.length - 1]
        : rendered[0]

    if (fallback !== undefined) {
      const fallbackElement = rowRefs.current.get(fallback)
      if (fallbackElement) {
        focusElement(fallbackElement)
      }
    }
  }

  // Move focus to the target row once scrollToIndex brings it into the
  // virtual window.
  useEffect(() => {
    const pending = pendingFocusIndexRef.current
    if (pending === null) {
      return
    }

    const target = rowRefs.current.get(pending)
    if (!target) {
      return
    }

    pendingFocusIndexRef.current = null
    focusElement(target)
  })

  if (filters === null) {
    return (
      <EmptyState title="Ustaw punkt i filtry, a następnie uruchom skanowanie." />
    )
  }

  const safeActiveIndex =
    items.length === 0
      ? -1
      : Math.min(Math.max(activeRowIndex, 0), items.length - 1)
  const virtualItems = virtualizer.getVirtualItems()
  const renderedIndices = virtualItems
    .map((virtualRow) => virtualRow.index)
    .filter((index) => index >= 0 && index < items.length)
  const tabStopIndex =
    renderedIndices.length === 0
      ? -1
      : renderedIndices.includes(safeActiveIndex)
        ? safeActiveIndex
        : renderedIndices[0]!
  const queryPending = isPending || (isPlaceholderData && items.length === 0)
  const queryEmpty =
    !isPending &&
    !isError &&
    !isPlaceholderData &&
    items.length === 0

  return (
    <div className="flex min-h-0 min-w-0 flex-col gap-2">
      <div className="flex items-center justify-between text-xs text-muted-foreground">
        <span>
          {isFetching ? 'Ładowanie…' : `Znaleziono: ${formatCount(total)}`}
        </span>
      </div>

      <QueryState
        isPending={queryPending}
        isError={isError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się uruchomić skanowania."
        loading={<LoadingState variant="table" />}
        isEmpty={queryEmpty}
        empty={<EmptyState title="Brak kanałów w tym obszarze" />}
      >
        {items.length > 0 ? (
          <div className="overflow-hidden rounded-lg border border-border">
            <div
              role="region"
              aria-label="Wyniki skanowania — obszar przewijania"
              tabIndex={0}
              className="overflow-x-auto outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
            >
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
                  onPointerDown={() => {
                    pendingFocusIndexRef.current = null
                  }}
                  onBlur={(event) => {
                    const next = event.relatedTarget
                    if (
                      !(next instanceof Node) ||
                      !event.currentTarget.contains(next)
                    ) {
                      pendingFocusIndexRef.current = null
                    }
                  }}
                >
                  <div
                    className="relative w-full"
                    style={{ height: virtualizer.getTotalSize() }}
                  >
                    {virtualItems.map((virtualRow) => {
                      const item = items[virtualRow.index]
                      const rowIndex = virtualRow.index

                      if (!item) {
                        return null
                      }

                      return (
                        <div
                          key={`${item.station.id}-${item.channel.channel_key}`}
                          ref={(element) => {
                            if (element) {
                              rowRefs.current.set(rowIndex, element)
                            } else {
                              rowRefs.current.delete(rowIndex)
                            }
                          }}
                          role="row"
                          aria-rowindex={rowIndex + 2}
                          data-testid="scan-row"
                          data-index={rowIndex}
                          tabIndex={rowIndex === tabStopIndex ? 0 : -1}
                          onFocus={() => {
                            if (programmaticFocusRef.current) {
                              return
                            }
                            setActiveRowIndex(rowIndex)
                          }}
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
                              return
                            }

                            if (event.key === 'ArrowDown') {
                              event.preventDefault()
                              focusRow(rowIndex + 1)
                            } else if (event.key === 'ArrowUp') {
                              event.preventDefault()
                              focusRow(rowIndex - 1)
                            } else if (event.key === 'Home') {
                              event.preventDefault()
                              focusRow(0)
                            } else if (event.key === 'End') {
                              event.preventDefault()
                              focusRow(items.length - 1)
                            }
                          }}
                          className={`${GRID_CLASS} pointer-coarse:min-h-11 absolute top-0 left-0 w-full cursor-pointer rounded-md border border-transparent px-2 text-left transition-colors hover:bg-muted/60 focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50`}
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
                            <StatusBadge
                              tone={audibilityTone(item.audibility)}
                            >
                              {labelOf('audibility', item.audibility)}
                              {!isKnownLabel(
                                'audibility',
                                item.audibility,
                              ) ? (
                                <code className="font-mono text-[10px] opacity-70">
                                  {item.audibility}
                                </code>
                              ) : null}
                            </StatusBadge>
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
      </QueryState>

      {hasMore ? (
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="w-full"
          disabled={isFetching}
          onClick={() => setOffset(offset + SCAN_PAGE_SIZE)}
        >
          Wczytaj więcej
        </Button>
      ) : null}
    </div>
  )
}
