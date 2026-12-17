import { useMemo, useState } from 'react'

import { EmptyState } from '@/components/data/empty-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { SearchField } from '@/components/data/search-field'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Field } from '@/components/ui/field'
import { ExportMenu } from '@/features/export/ExportMenu'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { useAnalysisPanelClose } from '@/features/map/analysisPanelContext'
import { flyTo } from '@/features/map/mapHandle'
import {
  formatDateTime,
  formatFrequencyHz,
} from '@/lib/format'
import { isKnownLabel, labelOf } from '@/lib/labels'
import { useDebouncedValue } from '@/lib/useDebouncedValue'
import {
  useMapUiActions,
  useMapUiCamera,
  useMapUiSelection,
} from '@/features/map/MapUiProvider'
import type { LiveRepeaterParams, LiveRepeaterSummary } from '@/types/api'

import {
  LIVE_PAGE_SIZE,
  LIVE_SEARCH_DEBOUNCE_MS,
  useLivePagedList,
  useLiveRepeaters,
  usePagedOffset,
} from './useLive'
import { LiveListStatus } from './LiveListStatus'

export { LIVE_SEARCH_DEBOUNCE_MS }

const ALL_VALUE = '__all__'

const STATUS_VALUES = ['ONLINE', 'OFFLINE', 'UNKNOWN'] as const
const SOURCE_VALUES = ['BRANDMEISTER', 'FM_POLAND'] as const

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
  const { mapView } = useMapUiCamera()
  const { liveSelection } = useMapUiSelection()
  const { setLiveSelection, setPanelOpen } = useMapUiActions()
  const bbox = mapView.bbox
  const closePanel = useAnalysisPanelClose(() => setPanelOpen(false))

  const [search, setSearch] = useState('')
  const debouncedSearch = useDebouncedValue(
    search,
    LIVE_SEARCH_DEBOUNCE_MS,
  )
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

  const exportParams = useMemo(
    () => ({
      bbox: bbox || undefined,
      q: trimmedSearch || undefined,
      source_type: sourceType || undefined,
      status: status || undefined,
    }),
    [bbox, sourceType, status, trimmedSearch],
  )

  const {
    data,
    isPending,
    isError,
    error,
    isFetching,
    isPlaceholderData,
    refetch,
  } = useLiveRepeaters(params)
  const { items, total, hasMore } = useLivePagedList(
    data,
    isPlaceholderData,
    filterKey,
    (repeater) => repeater.id,
  )

  function selectRepeater(repeater: LiveRepeaterSummary) {
    // On mobile the list lives in a modal sheet; close it so the map popover
    // (and the map itself) is visible and focus does not stay behind a modal.
    closePanel()
    setLiveSelection({ kind: 'repeater', id: repeater.id })
    if (repeater.location) {
      flyTo(repeater.location, 12)
    }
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
        label="Szukaj przemienników"
        placeholder="Szukaj po sygnale, nazwie lub id"
        value={search}
        onChange={setSearch}
      />

      <div className="grid min-w-0 grid-cols-1 gap-2 min-[420px]:grid-cols-2">
        <Field id="live-repeater-source" label="Źródło przemiennika" className="min-w-0">
          {({ id, ...controlProps }) => (
            <Select
              value={sourceType || ALL_VALUE}
              onValueChange={(next) =>
                setSourceType(next === ALL_VALUE ? '' : next)
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Źródło przemiennika"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL_VALUE}>Wszystkie źródła</SelectItem>
                {SOURCE_VALUES.map((value) => (
                  <SelectItem key={value} value={value}>
                    {labelOf('liveSource', value)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field id="live-repeater-status" label="Status przemiennika" className="min-w-0">
          {({ id, ...controlProps }) => (
            <Select
              value={status || ALL_VALUE}
              onValueChange={(next) =>
                setStatus(next === ALL_VALUE ? '' : next)
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Status przemiennika"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL_VALUE}>Wszystkie statusy</SelectItem>
                {STATUS_VALUES.map((value) => (
                  <SelectItem key={value} value={value}>
                    {labelOf('liveStatus', value)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </div>

      <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
        <div className="min-w-0 flex-1">
          <LiveListStatus
            total={total}
            isPending={isPending}
            isFetching={isFetching}
            hasBbox={Boolean(bbox)}
          />
        </div>
        <ExportMenu resource="repeaters" params={exportParams} />
      </div>

      <QueryState
        isPending={queryPending}
        isError={isError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać listy przemienników."
        loading={<LoadingState variant="table" />}
        isEmpty={queryEmpty}
        empty={<EmptyState title="Brak przemienników w tym obszarze." />}
      >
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
                    className={`pointer-coarse:min-h-11 flex w-full flex-col gap-0.5 border px-2 py-1.5 text-left transition-colors ${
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
                        {labelOf('liveStatus', repeater.status)}
                        {repeater.status &&
                        !isKnownLabel('liveStatus', repeater.status) ? (
                          <code className="font-mono text-[10px] opacity-70">
                            {repeater.status}
                          </code>
                        ) : null}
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
      </QueryState>

      {hasMore ? (
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="w-full"
          disabled={isFetching}
          onClick={() => setOffset(offset + LIVE_PAGE_SIZE)}
        >
          Wczytaj więcej
        </Button>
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
