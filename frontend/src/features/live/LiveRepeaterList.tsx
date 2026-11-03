import { Search } from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'

import { Badge } from '@/components/ui/badge'
import { Input } from '@/components/ui/input'
import { flyTo } from '@/features/map/mapHandle'
import {
  formatDateTime,
  formatFrequencyHz,
  liveStatusLabel,
} from '@/lib/format'
import { useUiStore } from '@/stores/ui'
import type { LiveRepeaterParams, LiveRepeaterSummary } from '@/types/api'

import {
  LIVE_PAGE_SIZE,
  useLivePagedList,
  useLiveRepeaters,
  usePagedOffset,
} from './useLive'
import { LiveListStatus } from './LiveListStatus'

export const LIVE_SEARCH_DEBOUNCE_MS = 250

const SELECT_CLASS =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30 max-lg:min-h-11'

const STATUS_OPTIONS = [
  { value: '', label: 'Status: wszystkie' },
  { value: 'ONLINE', label: 'Online' },
  { value: 'OFFLINE', label: 'Offline' },
  { value: 'UNKNOWN', label: 'Nieznany' },
]

const SOURCE_OPTIONS = [
  { value: '', label: 'Źródło: wszystkie' },
  { value: 'BRANDMEISTER', label: 'BrandMeister' },
  { value: 'FM_POLAND', label: 'FM Poland' },
]

function repeaterName(repeater: LiveRepeaterSummary): string {
  return repeater.callsign ?? repeater.name ?? repeater.source_id
}

function statusVariant(status: string): 'default' | 'secondary' | 'outline' {
  if (status === 'ONLINE') {
    return 'default'
  }

  return status === 'OFFLINE' ? 'secondary' : 'outline'
}

export function LiveRepeaterList() {
  const bbox = useUiStore((state) => state.mapView.bbox)
  const liveSelection = useUiStore((state) => state.liveSelection)
  const setLiveSelection = useUiStore((state) => state.setLiveSelection)
  const setPanelOpen = useUiStore((state) => state.setPanelOpen)

  const [search, setSearch] = useState('')
  const [debouncedSearch, setDebouncedSearch] = useState('')
  const [sourceType, setSourceType] = useState('')
  const [status, setStatus] = useState('')

  const trimmedSearch = debouncedSearch.trim()

  const filterKey = JSON.stringify({
    bbox,
    q: trimmedSearch,
    sourceType,
    status,
  })

  const [offset, setOffset] = usePagedOffset(filterKey)

  useEffect(() => {
    if (search === debouncedSearch) {
      return
    }

    const timer = setTimeout(() => {
      setOffset(0)
      setDebouncedSearch(search)
    }, LIVE_SEARCH_DEBOUNCE_MS)

    return () => clearTimeout(timer)
  }, [debouncedSearch, search, setOffset])

  const params = useMemo<LiveRepeaterParams>(
    () => ({
      bbox: bbox || undefined,
      q: trimmedSearch || undefined,
      source_type: sourceType || undefined,
      status: status || undefined,
      limit: LIVE_PAGE_SIZE,
      offset,
    }),
    [bbox, offset, sourceType, status, trimmedSearch],
  )

  const {
    data,
    isPending,
    isError,
    isFetching,
    isPlaceholderData,
    refetch,
  } = useLiveRepeaters(params)
  const { items, total } = useLivePagedList(
    data,
    isPlaceholderData,
    filterKey,
    (repeater) => repeater.id,
  )
  const hasMore = items.length < total

  function selectRepeater(repeater: LiveRepeaterSummary) {
    // On mobile the list lives in a modal sheet; close it so the map popover
    // (and the map itself) is visible and focus does not stay behind a modal.
    setPanelOpen(false)
    setLiveSelection({ kind: 'repeater', id: repeater.id })
    if (repeater.location) {
      flyTo(repeater.location, 12)
    }
  }

  return (
    <div className="flex min-h-0 flex-col gap-3">
      <div className="relative">
        <Search
          aria-hidden="true"
          className="pointer-events-none absolute top-1/2 left-2 size-4 -translate-y-1/2 text-muted-foreground"
        />
        <Input
          type="search"
          aria-label="Szukaj przemienników"
          placeholder="Szukaj po sygnale, nazwie lub id"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
          className="pl-8 max-lg:min-h-11"
        />
      </div>

      <div className="grid grid-cols-2 gap-2">
        <select
          aria-label="Źródło przemiennika"
          value={sourceType}
          onChange={(event) => {
            setOffset(0)
            setSourceType(event.target.value)
          }}
          className={SELECT_CLASS}
        >
          {SOURCE_OPTIONS.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </select>

        <select
          aria-label="Status przemiennika"
          value={status}
          onChange={(event) => {
            setOffset(0)
            setStatus(event.target.value)
          }}
          className={SELECT_CLASS}
        >
          {STATUS_OPTIONS.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </select>
      </div>

      <LiveListStatus
        total={total}
        isPending={isPending}
        isFetching={isFetching}
        hasBbox={Boolean(bbox)}
      />

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>Nie udało się pobrać listy przemienników.</p>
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
          Ładowanie przemienników…
        </p>
      ) : null}

      {!isPending &&
      !isError &&
      !isPlaceholderData &&
      items.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          Brak przemienników w tym obszarze.
        </p>
      ) : null}

      {items.length > 0 ? (
        <ul
          aria-label="Przemienniki live"
          className="max-h-[min(60dvh,34rem)] overflow-y-auto overscroll-contain rounded-lg border border-border"
        >
          {items.map((repeater) => {
            const selected =
              liveSelection?.kind === 'repeater' &&
              liveSelection.id === repeater.id

            return (
              <li key={repeater.id}>
                <button
                  type="button"
                  aria-current={selected ? 'true' : undefined}
                  onClick={() => selectRepeater(repeater)}
                  className={`flex w-full flex-col gap-0.5 border px-2 py-1.5 text-left transition-colors max-lg:min-h-11 ${
                    selected
                      ? 'border-primary bg-primary/10'
                      : 'border-transparent hover:bg-muted/60'
                  }`}
                >
                  <span className="flex w-full items-center justify-between gap-2">
                    <span className="truncate text-sm font-medium">
                      {repeaterName(repeater)}
                    </span>
                    <Badge variant={statusVariant(repeater.status)}>
                      {liveStatusLabel(repeater.status)}
                    </Badge>
                  </span>
                  <span className="flex w-full flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground">
                    <span>{formatFrequencyHz(repeater.freq_tx_hz)}</span>
                    <span aria-hidden="true">·</span>
                    <span>{repeater.mode ?? '—'}</span>
                    {repeater.location_name ? (
                      <>
                        <span aria-hidden="true">·</span>
                        <span className="truncate">
                          {repeater.location_name}
                        </span>
                      </>
                    ) : null}
                    <span aria-hidden="true">·</span>
                    <span>{formatDateTime(repeater.last_seen_at)}</span>
                  </span>
                </button>
              </li>
            )
          })}
        </ul>
      ) : null}

      {hasMore ? (
        <button
          type="button"
          className="min-h-9 rounded-lg border border-border text-sm hover:bg-muted disabled:opacity-50 max-lg:min-h-11"
          disabled={isFetching}
          onClick={() => setOffset(offset + LIVE_PAGE_SIZE)}
        >
          Wczytaj więcej
        </button>
      ) : null}

      <p className="text-xs text-muted-foreground">
        Dane:{' '}
        <a
          href="https://brandmeister.network"
          target="_blank"
          rel="noreferrer"
          className="underline underline-offset-4 hover:text-foreground"
        >
          BrandMeister
        </a>{' '}
        ·{' '}
        <a
          href="https://fm-poland.pl"
          target="_blank"
          rel="noreferrer"
          className="underline underline-offset-4 hover:text-foreground"
        >
          FM Poland
        </a>
      </p>
    </div>
  )
}
