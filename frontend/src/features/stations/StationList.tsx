import { useVirtualizer } from '@tanstack/react-virtual'
import { Search } from 'lucide-react'
import { useEffect, useMemo, useRef, useState } from 'react'

import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { formatCount, formatDate, kindLabel, statusLabel } from '@/lib/format'
import { useUiStore } from '@/stores/ui'
import type {
  Page,
  StationListParams,
  StationSort,
  StationSummary,
} from '@/types/api'

import {
  StationFilters,
  type StationFilterValues,
} from './StationFilters'
import { useStationList } from './useStations'

export const STATION_PAGE_SIZE = 100
export const SEARCH_DEBOUNCE_MS = 250
export const DEFAULT_STATION_SORT: StationSort = 'name'

export const STATION_SORT_OPTIONS: ReadonlyArray<{
  value: StationSort
  label: string
}> = [
  { value: 'name', label: 'Nazwa A–Z' },
  { value: 'name_desc', label: 'Nazwa Z–A' },
  { value: 'status', label: 'Status' },
  { value: 'source_type', label: 'Źródło' },
  { value: 'kind', label: 'Rodzaj' },
  { value: 'valid_to', label: 'Ważne do' },
]

const EMPTY_FILTERS: StationFilterValues = {
  kind: '',
  status: '',
  sourceType: '',
}

interface PagesState {
  key: string
  pages: Page<StationSummary>[]
}

const STATUS_CLASS: Record<string, string> = {
  ACTIVE: 'text-emerald-400',
  EXPIRED: 'text-amber-400',
  CONFIRMED_DEAD: 'text-slate-400',
}

export interface StationListProps {
  asOf: string | null
}

function stationName(station: StationSummary): string {
  return station.station_name ?? station.callsign ?? station.id
}

export function StationList({ asOf }: StationListProps) {
  const bbox = useUiStore((state) => state.mapView.bbox)
  const selectedStationId = useUiStore((state) => state.selectedStationId)
  const setSelectedStationId = useUiStore(
    (state) => state.setSelectedStationId,
  )
  const setPanelOpen = useUiStore((state) => state.setPanelOpen)
  const searchFocusNonce = useUiStore((state) => state.searchFocusNonce)

  const [search, setSearch] = useState('')
  const [debouncedSearch, setDebouncedSearch] = useState('')
  const [filters, setFilters] = useState<StationFilterValues>(EMPTY_FILTERS)
  const [sort, setSort] = useState<StationSort>(DEFAULT_STATION_SORT)
  const [offset, setOffset] = useState(0)
  const [pagesState, setPagesState] = useState<PagesState>({
    key: '',
    pages: [],
  })

  const scrollRef = useRef<HTMLDivElement>(null)

  // The top-bar search trigger bumps the nonce; focus after this list mounts
  // (for example when switching from another panel or opening the sheet).
  useEffect(() => {
    if (searchFocusNonce === 0) {
      return
    }

    document.getElementById('station-search')?.focus()
  }, [searchFocusNonce])

  useEffect(() => {
    if (search === debouncedSearch) {
      return
    }

    const timer = setTimeout(() => {
      setDebouncedSearch(search)
      setOffset(0)
    }, SEARCH_DEBOUNCE_MS)

    return () => clearTimeout(timer)
  }, [debouncedSearch, search])

  const trimmedQuery = debouncedSearch.trim()

  const params = useMemo<StationListParams>(
    () => ({
      q: trimmedQuery || undefined,
      kind: filters.kind || undefined,
      status: filters.status || undefined,
      source_type: filters.sourceType || undefined,
      // Always sent, including the default, so request behavior is explicit.
      sort,
      bbox: trimmedQuery ? undefined : bbox || undefined,
      as_of: asOf ?? undefined,
      limit: STATION_PAGE_SIZE,
      offset,
    }),
    [
      asOf,
      bbox,
      filters.kind,
      filters.sourceType,
      filters.status,
      offset,
      sort,
      trimmedQuery,
    ],
  )

  const filterKey = useMemo(
    () =>
      JSON.stringify({
        q: trimmedQuery,
        kind: filters.kind,
        status: filters.status,
        sourceType: filters.sourceType,
        sort,
        bbox: trimmedQuery ? '' : bbox,
        asOf,
      }),
    [
      asOf,
      bbox,
      filters.kind,
      filters.sourceType,
      filters.status,
      sort,
      trimmedQuery,
    ],
  )

  useEffect(() => {
    setOffset(0)
  }, [filterKey])

  const {
    data,
    isPending,
    isError,
    isFetching,
    isPlaceholderData,
    refetch,
  } = useStationList(params)

  useEffect(() => {
    if (!data || isPlaceholderData) {
      return
    }

    setPagesState((previous) => {
      const base = previous.key === filterKey ? previous.pages : []
      const index = base.findIndex((item) => item.offset === data.offset)
      const pages =
        index >= 0
          ? base.map((item, itemIndex) =>
              itemIndex === index ? data : item,
            )
          : [...base, data]

      pages.sort((left, right) => left.offset - right.offset)

      return { key: filterKey, pages }
    })
  }, [data, filterKey, isPlaceholderData])

  const accumulated =
    pagesState.key === filterKey
      ? pagesState.pages.flatMap((item) => item.items)
      : []
  // Render the fetched page directly until the page-merge effect runs after
  // commit, so a successful response never paints the empty state for one
  // frame.
  const items =
    accumulated.length > 0
      ? accumulated
      : data && !isPlaceholderData
        ? data.items
        : []

  const total = data?.total ?? 0
  const hasMore = items.length < total

  // TanStack Virtual returns functions that React Compiler cannot memoize.
  // The `react-hooks/incompatible-library` exemption is scoped to this
  // `useVirtualizer` call only; it does not disable the rule anywhere else.
  // eslint-disable-next-line react-hooks/incompatible-library -- TanStack Virtual returns functions React Compiler cannot memoize
  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => 76,
    overscan: 8,
  })

  function updateFilters(next: Partial<StationFilterValues>) {
    setFilters((previous) => ({ ...previous, ...next }))
    setOffset(0)
  }

  function updateSort(next: string) {
    setSort(next as StationSort)
    setOffset(0)
  }

  function selectStation(stationId: string) {
    setSelectedStationId(stationId)
    setPanelOpen(true)
  }

  return (
    <div className="flex min-h-0 flex-col gap-3">
      <div className="relative">
        <Search
          aria-hidden="true"
          className="pointer-events-none absolute top-1/2 left-2 size-4 -translate-y-1/2 text-muted-foreground"
        />
        <Input
          id="station-search"
          type="search"
          aria-label="Szukaj stacji"
          placeholder="Szukaj po nazwie, sygnale lub id"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
          className="pl-8 max-lg:min-h-11"
        />
      </div>

      <StationFilters value={filters} onChange={updateFilters} />

      <div className="flex items-center justify-between gap-2">
        <span className="text-xs text-muted-foreground">Sortuj według</span>
        <Select value={sort} onValueChange={updateSort}>
          <SelectTrigger
            aria-label="Sortowanie stacji"
            size="sm"
            className="w-40 max-lg:min-h-11"
          >
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {STATION_SORT_OPTIONS.map((option) => (
              <SelectItem key={option.value} value={option.value}>
                {option.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>

      <div className="flex items-center justify-between text-xs text-muted-foreground">
        <span>{isFetching ? 'Ładowanie…' : `Znaleziono: ${formatCount(total)}`}</span>
        {trimmedQuery ? (
          <span>Wyniki wyszukiwania</span>
        ) : bbox ? (
          <span>Widoczny obszar mapy</span>
        ) : null}
      </div>

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>Nie udało się pobrać listy stacji.</p>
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
          Ładowanie stacji…
        </p>
      ) : null}

      {!isPending &&
      !isError &&
      !isPlaceholderData &&
      items.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          Brak stacji do wyświetlenia.
        </p>
      ) : null}

      {items.length > 0 ? (
        <div
          ref={scrollRef}
          data-testid="station-list-scroll"
          className="h-[min(60dvh,34rem)] overflow-y-auto overscroll-contain rounded-lg border border-border"
        >
          <div
            className="relative w-full"
            style={{ height: virtualizer.getTotalSize() }}
          >
            {virtualizer.getVirtualItems().map((virtualRow) => {
              const station = items[virtualRow.index]

              if (!station) {
                return null
              }

              const selected = station.id === selectedStationId

              return (
                <div
                  key={station.id}
                  className="absolute top-0 left-0 w-full px-1 py-0.5"
                  style={{
                    height: virtualRow.size,
                    transform: `translateY(${virtualRow.start}px)`,
                  }}
                >
                  <button
                    type="button"
                    data-testid="station-row"
                    aria-current={selected ? 'true' : undefined}
                    onClick={() => selectStation(station.id)}
                    className={`flex h-full w-full flex-col justify-center gap-0.5 rounded-md border px-2 text-left transition-colors max-lg:min-h-11 ${
                      selected
                        ? 'border-primary bg-primary/10'
                        : 'border-transparent hover:bg-muted/60'
                    }`}
                  >
                    <span className="flex w-full items-center justify-between gap-2">
                      <span className="truncate text-sm font-medium">
                        {stationName(station)}
                      </span>
                      <span
                        className={`shrink-0 text-xs ${
                          STATUS_CLASS[station.status] ??
                          'text-muted-foreground'
                        }`}
                      >
                        {statusLabel(station.status)}
                      </span>
                    </span>
                    <span className="flex w-full items-center gap-2 truncate text-xs text-muted-foreground">
                      <span>{kindLabel(station.station_kind)}</span>
                      <span aria-hidden="true">·</span>
                      <span>{station.source_type}</span>
                      {station.location_name ? (
                        <>
                          <span aria-hidden="true">·</span>
                          <span className="truncate">
                            {station.location_name}
                          </span>
                        </>
                      ) : null}
                      {station.valid_to ? (
                        <>
                          <span aria-hidden="true">·</span>
                          <span className="shrink-0">
                            do {formatDate(station.valid_to)}
                          </span>
                        </>
                      ) : null}
                    </span>
                  </button>
                </div>
              )
            })}
          </div>
        </div>
      ) : null}

      {hasMore ? (
        <button
          type="button"
          className="min-h-9 rounded-lg border border-border text-sm hover:bg-muted disabled:opacity-50 max-lg:min-h-11"
          disabled={isFetching}
          onClick={() => setOffset(offset + STATION_PAGE_SIZE)}
        >
          Wczytaj więcej
        </button>
      ) : null}
    </div>
  )
}
