import { useVirtualizer } from '@tanstack/react-virtual'
import { useEffect, useMemo, useRef, useState } from 'react'

import { EmptyState } from '@/components/data/empty-state'
import { QueryState } from '@/components/data/query-state'
import { SearchField } from '@/components/data/search-field'
import { StatusBadge, type StatusTone } from '@/components/data/status-badge'
import { LoadingState } from '@/components/data/loading-state'
import { Button } from '@/components/ui/button'
import { Field } from '@/components/ui/field'
import { ExportMenu } from '@/features/export/ExportMenu'
import {
  useAnalysisPanelClose,
  useMobileSheet,
} from '@/features/map/analysisPanelContext'
import { POLAND_BOUNDS } from '@/features/map/mapConfig'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { formatCount, formatDate } from '@/lib/format'
import { isKnownLabel, labelOf } from '@/lib/labels'
import { useDebouncedValue } from '@/lib/useDebouncedValue'
import {
  useMapUiActions,
  useMapUiCamera,
  useMapUiSearchFocusNonce,
  useMapUiSelection,
} from '@/features/map/MapUiProvider'
import type {
  GeoPoint,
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

function statusTone(status: string): StatusTone {
  if (status === 'ACTIVE') {
    return 'success'
  }

  if (status === 'EXPIRED') {
    return 'warning'
  }

  if (status === 'CONFIRMED_DEAD') {
    return 'neutral'
  }

  return 'neutral'
}

export interface StationListProps {
  asOf: string | null
  onFlyTo?: (point: GeoPoint) => void
}

function stationName(station: StationSummary): string {
  return station.station_name ?? station.callsign ?? station.id
}

export function StationList({ asOf, onFlyTo }: StationListProps) {
  const { mapView } = useMapUiCamera()
  const { selectedStationId } = useMapUiSelection()
  const searchFocusNonce = useMapUiSearchFocusNonce()
  const { setSelectedStationId, setPanelOpen } = useMapUiActions()
  const bbox = mapView.bbox
  const mobileSheet = useMobileSheet()
  const closePanel = useAnalysisPanelClose(() => setPanelOpen(false))

  const [search, setSearch] = useState('')
  const debouncedSearch = useDebouncedValue(search, SEARCH_DEBOUNCE_MS)
  const [filters, setFilters] = useState<StationFilterValues>(EMPTY_FILTERS)
  const [sort, setSort] = useState<StationSort>(DEFAULT_STATION_SORT)
  const [offset, setOffset] = useState(0)
  const [pagesState, setPagesState] = useState<PagesState>({
    key: '',
    pages: [],
  })

  const scrollRef = useRef<HTMLDivElement>(null)

  // The map search trigger bumps the nonce; focus after this list mounts
  // (for example when switching from another panel or opening the sheet).
  useEffect(() => {
    if (searchFocusNonce === 0) {
      return
    }

    document.getElementById('station-search')?.focus()
  }, [searchFocusNonce])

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

  const exportParams = useMemo(
    () => ({
      q: trimmedQuery || undefined,
      kind: filters.kind || undefined,
      status: filters.status || undefined,
      source_type: filters.sourceType || undefined,
      bbox: trimmedQuery ? undefined : bbox || POLAND_BOUNDS.join(','),
      as_of: asOf ?? undefined,
    }),
    [
      asOf,
      bbox,
      filters.kind,
      filters.sourceType,
      filters.status,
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
    error,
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

  function selectStation(station: StationSummary) {
    setSelectedStationId(station.id)

    if (mobileSheet) {
      // On a phone the analysis sheet covers the map; close it before moving
      // the camera so the selected station and its surroundings are visible.
      closePanel()
      if (station.location) {
        onFlyTo?.(station.location)
      }
      return
    }

    setPanelOpen(true)
  }

  const queryPending = isPending || (isPlaceholderData && items.length === 0)
  const queryEmpty =
    !isPending &&
    !isError &&
    !isPlaceholderData &&
    items.length === 0

  return (
    <div className="flex min-h-0 min-w-0 flex-col gap-3">
      <SearchField
        id="station-search"
        label="Szukaj stacji"
        placeholder="Szukaj po nazwie, sygnale lub id"
        value={search}
        onChange={setSearch}
      />

      <StationFilters value={filters} onChange={updateFilters} />

      <div className="flex min-w-0 flex-wrap items-end justify-between gap-2">
        <Field
          id="station-sort"
          label="Sortuj według"
          className="min-w-0 flex-1 basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select value={sort} onValueChange={updateSort}>
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Sortowanie stacji"
                className="w-full min-w-0"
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
          )}
        </Field>
        <ExportMenu resource="stations" params={exportParams} />
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
        <span>
          {isFetching ? 'Ładowanie…' : `Znaleziono: ${formatCount(total)}`}
        </span>
        {trimmedQuery ? (
          <span>Wyniki wyszukiwania</span>
        ) : bbox ? (
          <span>Widoczny obszar mapy</span>
        ) : null}
      </div>

      <QueryState
        isPending={queryPending}
        isError={isError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać listy stacji."
        loading={<LoadingState variant="table" />}
        isEmpty={queryEmpty}
        empty={<EmptyState title="Brak stacji do wyświetlenia." />}
      >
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
                const sourceLabel = labelOf(
                  'sourceType',
                  station.source_type,
                )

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
                      onClick={() => selectStation(station)}
                      className={`pointer-coarse:min-h-11 flex h-full w-full flex-col justify-center gap-0.5 rounded-md border px-2 text-left transition-colors ${
                        selected
                          ? 'border-primary bg-primary/10'
                          : 'border-transparent hover:bg-muted/60'
                      }`}
                    >
                      <span className="flex w-full items-center justify-between gap-2">
                        <span className="truncate text-sm font-medium">
                          {stationName(station)}
                        </span>
                        <StatusBadge
                          tone={statusTone(station.status)}
                          className="shrink-0"
                        >
                          {labelOf('stationStatus', station.status)}
                          {!isKnownLabel('stationStatus', station.status) &&
                          station.status ? (
                            <code className="ml-1 font-mono text-[10px] opacity-70">
                              {station.status}
                            </code>
                          ) : null}
                        </StatusBadge>
                      </span>
                      <span className="flex w-full items-center gap-2 truncate text-xs text-muted-foreground">
                        <span>
                          {labelOf('stationKind', station.station_kind)}
                        </span>
                        <span aria-hidden="true">·</span>
                        <span>
                          {sourceLabel}
                          {!isKnownLabel(
                            'sourceType',
                            station.source_type,
                          ) && station.source_type ? (
                            <code className="ml-1 font-mono text-[10px]">
                              {station.source_type}
                            </code>
                          ) : null}
                        </span>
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
      </QueryState>

      {hasMore ? (
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="w-full"
          disabled={isFetching}
          onClick={() => setOffset(offset + STATION_PAGE_SIZE)}
        >
          Wczytaj więcej
        </Button>
      ) : null}
    </div>
  )
}
