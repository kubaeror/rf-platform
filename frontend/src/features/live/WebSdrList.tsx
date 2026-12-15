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
  formatCount,
  formatDateTime,
  safeExternalUrl,
} from '@/lib/format'
import { isKnownLabel, labelOf } from '@/lib/labels'
import { useUiStore } from '@/stores/ui'
import type { WebSdrParams, WebSdrSummary } from '@/types/api'

import {
  LIVE_PAGE_SIZE,
  useLivePagedList,
  useLiveWebSdrs,
  usePagedOffset,
} from './useLive'
import { LiveListStatus } from './LiveListStatus'

const ALL_VALUE = '__all__'

const TYPE_VALUES = ['WEBSDR', 'KIWISDR', 'OPENWEBRX', 'PHANTOM'] as const

function statusVariant(status: string): 'default' | 'secondary' | 'outline' {
  if (status === 'ONLINE') {
    return 'default'
  }

  return status === 'OFFLINE' ? 'secondary' : 'outline'
}

export function WebSdrList() {
  const bbox = useUiStore((state) => state.mapView.bbox)
  const liveSelection = useUiStore((state) => state.liveSelection)
  const setLiveSelection = useUiStore((state) => state.setLiveSelection)
  const setPanelOpen = useUiStore((state) => state.setPanelOpen)
  const closePanel = useAnalysisPanelClose(() => setPanelOpen(false))

  const [sdrType, setSdrType] = useState('')
  const filterKey = JSON.stringify({ bbox, sdrType })

  const [offset, setOffset] = usePagedOffset(filterKey)

  const params = useMemo<WebSdrParams>(
    () => ({
      bbox: bbox || undefined,
      sdr_type: sdrType || undefined,
      limit: LIVE_PAGE_SIZE,
      offset,
    }),
    [bbox, offset, sdrType],
  )

  const {
    data,
    isPending,
    isError,
    error,
    isFetching,
    isPlaceholderData,
    refetch,
  } = useLiveWebSdrs(params)
  const { items, total, hasMore } = useLivePagedList(
    data,
    isPlaceholderData,
    filterKey,
    (receiver) => receiver.id,
  )

  function selectWebSdr(receiver: WebSdrSummary) {
    closePanel()
    setLiveSelection({ kind: 'websdr', id: receiver.id })
    if (receiver.location) {
      flyTo(receiver.location, 11)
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
      <Field id="live-websdr-type" label="Typ odbiornika WebSDR" className="min-w-0">
        {({ id, ...controlProps }) => (
          <Select
            value={sdrType || ALL_VALUE}
            onValueChange={(next) =>
              setSdrType(next === ALL_VALUE ? '' : next)
            }
          >
            <SelectTrigger
              id={id}
              {...controlProps}
              aria-label="Typ odbiornika WebSDR"
              className="w-full min-w-0"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={ALL_VALUE}>Wszystkie typy</SelectItem>
              {TYPE_VALUES.map((value) => (
                <SelectItem key={value} value={value}>
                  {labelOf('webSdrType', value)}
                </SelectItem>
              ))}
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
        errorFallback="Nie udało się pobrać listy odbiorników WebSDR."
        loading={<LoadingState variant="table" />}
        isEmpty={queryEmpty}
        empty={
          <EmptyState title="Brak skonfigurowanych odbiorników WebSDR." />
        }
      >
        {items.length > 0 ? (
          <ul
            aria-label="Odbiorniki WebSDR"
            className="max-h-[min(60dvh,34rem)] overflow-y-auto overscroll-contain rounded-lg border border-border"
          >
            {items.map((receiver) => {
              const selected =
                liveSelection?.kind === 'websdr' &&
                liveSelection.id === receiver.id
              const url = safeExternalUrl(receiver.url)

              return (
                <li
                  key={receiver.id}
                  className={`flex min-w-0 items-start gap-2 border px-2 py-1.5 ${
                    selected
                      ? 'border-primary bg-primary/10'
                      : 'border-transparent hover:bg-muted/60'
                  }`}
                >
                  <button
                    type="button"
                    aria-current={selected ? 'true' : undefined}
                    onClick={() => selectWebSdr(receiver)}
                    className="pointer-coarse:min-h-11 flex min-w-0 flex-1 flex-col gap-0.5 text-left"
                  >
                    <span className="flex w-full flex-wrap items-center justify-between gap-2">
                      <span className="min-w-0 truncate text-sm font-medium">
                        {receiver.name}
                      </span>
                      <span className="flex shrink-0 flex-wrap items-center justify-end gap-1">
                        <Badge variant="outline">
                          {labelOf('webSdrType', receiver.sdr_type)}
                          {receiver.sdr_type &&
                          !isKnownLabel('webSdrType', receiver.sdr_type) ? (
                            <code className="font-mono text-[10px] opacity-70">
                              {receiver.sdr_type}
                            </code>
                          ) : null}
                        </Badge>
                        <Badge variant={statusVariant(receiver.status)}>
                          {labelOf('liveStatus', receiver.status)}
                          {receiver.status &&
                          !isKnownLabel('liveStatus', receiver.status) ? (
                            <code className="font-mono text-[10px] opacity-70">
                              {receiver.status}
                            </code>
                          ) : null}
                        </Badge>
                      </span>
                    </span>
                    <span className="flex w-full flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground">
                      <span>{receiver.bands ?? '—'}</span>
                      <span aria-hidden="true">·</span>
                      <span>
                        Użytkownicy: {formatCount(receiver.users)}
                        {receiver.users_max === null
                          ? ''
                          : ` / ${formatCount(receiver.users_max)}`}
                      </span>
                      <span aria-hidden="true">·</span>
                      <span>{formatDateTime(receiver.last_checked_at)}</span>
                      {receiver.stale ? (
                        <>
                          <span aria-hidden="true">·</span>
                          <span>nieaktualne</span>
                        </>
                      ) : null}
                    </span>
                  </button>

                  {url ? (
                    <a
                      href={url}
                      target="_blank"
                      rel="noreferrer"
                      className="pointer-coarse:min-h-11 pointer-coarse:min-w-11 mt-1 inline-flex shrink-0 items-center text-sm text-primary underline-offset-4 hover:underline"
                    >
                      Otwórz
                    </a>
                  ) : null}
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
        Dane: lista redakcyjna WebSDR.
      </p>
    </div>
  )
}
