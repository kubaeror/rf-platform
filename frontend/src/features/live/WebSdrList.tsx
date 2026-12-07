import { useMemo, useState } from 'react'

import { Badge } from '@/components/ui/badge'
import { flyTo } from '@/features/map/mapHandle'
import {
  formatCount,
  formatDateTime,
  liveStatusLabel,
  safeExternalUrl,
} from '@/lib/format'
import { useUiStore } from '@/stores/ui'
import type { WebSdrParams, WebSdrSummary } from '@/types/api'

import {
  LIVE_PAGE_SIZE,
  useLivePagedList,
  useLiveWebSdrs,
  usePagedOffset,
} from './useLive'
import { LiveListStatus } from './LiveListStatus'

function statusVariant(status: string): 'default' | 'secondary' | 'outline' {
  if (status === 'ONLINE') {
    return 'default'
  }

  return status === 'OFFLINE' ? 'secondary' : 'outline'
}

const TYPE_OPTIONS = [
  { value: '', label: 'Wszystkie typy' },
  { value: 'WEBSDR', label: 'WebSDR' },
  { value: 'KIWISDR', label: 'KiwiSDR' },
  { value: 'OPENWEBRX', label: 'OpenWebRX' },
  { value: 'PHANTOM', label: 'PhantomSDR' },
]

function typeLabel(sdrType: string): string {
  return sdrType === 'KIWISDR'
    ? 'KiwiSDR'
    : sdrType === 'OPENWEBRX'
      ? 'OpenWebRX'
      : sdrType === 'PHANTOM'
        ? 'PhantomSDR'
        : sdrType === 'WEBSDR'
          ? 'WebSDR'
          : sdrType
}

export function WebSdrList() {
  const bbox = useUiStore((state) => state.mapView.bbox)
  const liveSelection = useUiStore((state) => state.liveSelection)
  const setLiveSelection = useUiStore((state) => state.setLiveSelection)
  const setPanelOpen = useUiStore((state) => state.setPanelOpen)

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
    setPanelOpen(false)
    setLiveSelection({ kind: 'websdr', id: receiver.id })
    if (receiver.location) {
      flyTo(receiver.location, 11)
    }
  }

  return (
    <div className="flex min-h-0 flex-col gap-3">
      <select
        aria-label="Typ odbiornika WebSDR"
        value={sdrType}
        onChange={(event) => {
          setOffset(0)
          setSdrType(event.target.value)
        }}
        className="h-8 w-full rounded-lg border border-input bg-transparent px-2 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30 max-lg:min-h-11"
      >
        {TYPE_OPTIONS.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </select>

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
          <p>Nie udało się pobrać listy odbiorników WebSDR.</p>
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
          Ładowanie odbiorników WebSDR…
        </p>
      ) : null}

      {!isPending &&
      !isError &&
      !isPlaceholderData &&
      items.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          Brak skonfigurowanych odbiorników WebSDR.
        </p>
      ) : null}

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
                className={`flex items-start gap-2 border px-2 py-1.5 ${
                  selected
                    ? 'border-primary bg-primary/10'
                    : 'border-transparent hover:bg-muted/60'
                }`}
              >
                <button
                  type="button"
                  aria-current={selected ? 'true' : undefined}
                  onClick={() => selectWebSdr(receiver)}
                  className="flex min-h-11 flex-1 flex-col gap-0.5 text-left"
                >
                  <span className="flex w-full items-center justify-between gap-2">
                    <span className="truncate text-sm font-medium">
                      {receiver.name}
                    </span>
                    <span className="flex shrink-0 items-center gap-1">
                      <Badge variant="outline">
                        {typeLabel(receiver.sdr_type)}
                      </Badge>
                      <Badge variant={statusVariant(receiver.status)}>
                        {liveStatusLabel(receiver.status)}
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
                    className="mt-1 shrink-0 text-sm text-primary underline-offset-4 hover:underline"
                  >
                    Otwórz
                  </a>
                ) : null}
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
        Dane: lista redakcyjna WebSDR.
      </p>
    </div>
  )
}
