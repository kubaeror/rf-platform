import { useMemo, useState } from 'react'

import { EmptyState } from '@/components/data/empty-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Field } from '@/components/ui/field'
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
  formatMeters,
} from '@/lib/format'
import { isKnownLabel, labelOf } from '@/lib/labels'
import { useUiStore } from '@/stores/ui'
import type { LiveSondeParams, LiveSondeSummary } from '@/types/api'

import {
  LIVE_PAGE_SIZE,
  useLivePagedList,
  useLiveSondes,
  usePagedOffset,
} from './useLive'
import { LiveListStatus } from './LiveListStatus'

const ALL_VALUE = '__all__'

const STATUS_VALUES = ['ACTIVE', 'LANDED'] as const

function statusVariant(status: string): 'default' | 'secondary' | 'outline' {
  if (status === 'ACTIVE') {
    return 'default'
  }

  return status === 'LANDED' ? 'secondary' : 'outline'
}

function emptyCopy(status: string): string {
  if (status === 'ACTIVE') {
    return 'Brak aktywnych sond.'
  }

  return status === 'LANDED' ? 'Brak wylądowanych sond.' : 'Brak sond.'
}

export function LiveSondeList() {
  const bbox = useUiStore((state) => state.mapView.bbox)
  const liveSelection = useUiStore((state) => state.liveSelection)
  const setLiveSelection = useUiStore((state) => state.setLiveSelection)
  const setPanelOpen = useUiStore((state) => state.setPanelOpen)
  const closePanel = useAnalysisPanelClose(() => setPanelOpen(false))

  const [status, setStatus] = useState('ACTIVE')

  const filterKey = JSON.stringify({ bbox, status })

  const [offset, setOffset] = usePagedOffset(filterKey)

  const params = useMemo<LiveSondeParams>(
    () => ({
      bbox: bbox || undefined,
      status: status || undefined,
      limit: LIVE_PAGE_SIZE,
      offset,
    }),
    [bbox, offset, status],
  )

  const {
    data,
    isPending,
    isError,
    error,
    isFetching,
    isPlaceholderData,
    refetch,
  } = useLiveSondes(params)
  const { items, total, hasMore } = useLivePagedList(
    data,
    isPlaceholderData,
    filterKey,
    (sonde) => sonde.serial,
  )

  function selectSonde(sonde: LiveSondeSummary) {
    closePanel()
    setLiveSelection({ kind: 'sonde', serial: sonde.serial })
    if (sonde.latest_position) {
      flyTo(sonde.latest_position, 11)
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
      <Field id="live-sonde-status" label="Status sondy" className="min-w-0">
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
              aria-label="Status sondy"
              className="w-full min-w-0"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {STATUS_VALUES.map((value) => (
                <SelectItem key={value} value={value}>
                  {labelOf('liveStatus', value)}
                </SelectItem>
              ))}
              <SelectItem value={ALL_VALUE}>Wszystkie</SelectItem>
            </SelectContent>
          </Select>
        )}
      </Field>

      <LiveListStatus
        total={total}
        isPending={isPending}
        isFetching={isFetching}
        hasBbox={Boolean(bbox)}
      />

      <QueryState
        isPending={queryPending}
        isError={isError}
        error={error}
        onRetry={() => void refetch()}
        errorFallback="Nie udało się pobrać listy sond."
        loading={<LoadingState variant="table" />}
        isEmpty={queryEmpty}
        empty={<EmptyState title={emptyCopy(status)} />}
      >
        {items.length > 0 ? (
          <ul
            aria-label="Sondy live"
            className="max-h-[min(60dvh,34rem)] overflow-y-auto overscroll-contain rounded-lg border border-border"
          >
            {items.map((sonde) => {
              const selected =
                liveSelection?.kind === 'sonde' &&
                liveSelection.serial === sonde.serial

              return (
                <li key={sonde.serial}>
                  <button
                    type="button"
                    aria-current={selected ? 'true' : undefined}
                    onClick={() => selectSonde(sonde)}
                    className={`pointer-coarse:min-h-11 flex w-full flex-col gap-0.5 border px-2 py-1.5 text-left transition-colors ${
                      selected
                        ? 'border-primary bg-primary/10'
                        : 'border-transparent hover:bg-muted/60'
                    }`}
                  >
                    <span className="flex w-full items-center justify-between gap-2">
                      <span className="truncate font-mono text-sm font-medium">
                        {sonde.serial}
                      </span>
                      <Badge variant={statusVariant(sonde.status)}>
                        {labelOf('liveStatus', sonde.status)}
                        {sonde.status &&
                        !isKnownLabel('liveStatus', sonde.status) ? (
                          <code className="font-mono text-[10px] opacity-70">
                            {sonde.status}
                          </code>
                        ) : null}
                      </Badge>
                    </span>
                    <span className="flex w-full flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground">
                      <span>{sonde.sonde_type ?? '—'}</span>
                      <span aria-hidden="true">·</span>
                      <span>{formatMeters(sonde.latest_alt_m)}</span>
                      <span aria-hidden="true">·</span>
                      <span>{formatFrequencyHz(sonde.frequency_hz)}</span>
                      <span aria-hidden="true">·</span>
                      <span>{formatDateTime(sonde.last_seen_at)}</span>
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
          href="https://sondehub.org"
          target="_blank"
          rel="noreferrer"
          className="underline underline-offset-4 hover:text-foreground"
        >
          SondeHub
        </a>{' '}
        (CC BY-SA 2.0)
      </p>
    </div>
  )
}
