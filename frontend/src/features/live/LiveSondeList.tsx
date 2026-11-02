import { useMemo, useState } from 'react'

import { Badge } from '@/components/ui/badge'
import { flyTo } from '@/features/map/mapHandle'
import {
  formatDateTime,
  formatFrequencyHz,
  formatMeters,
  liveStatusLabel,
} from '@/lib/format'
import { useUiStore } from '@/stores/ui'
import type { LiveSondeParams, LiveSondeSummary } from '@/types/api'

import {
  LIVE_PAGE_SIZE,
  useLivePagedList,
  useLiveSondes,
  usePagedOffset,
} from './useLive'
import { LiveListStatus } from './LiveListStatus'

const SELECT_CLASS =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30 max-lg:min-h-11'

const STATUS_OPTIONS = [
  { value: 'ACTIVE', label: 'Aktywne' },
  { value: 'LANDED', label: 'Wylądowane' },
  { value: '', label: 'Wszystkie' },
]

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
    isFetching,
    isPlaceholderData,
    refetch,
  } = useLiveSondes(params)
  const { items, total } = useLivePagedList(
    data,
    isPlaceholderData,
    filterKey,
    (sonde) => sonde.serial,
  )
  const hasMore = items.length < total

  function selectSonde(sonde: LiveSondeSummary) {
    setPanelOpen(false)
    setLiveSelection({ kind: 'sonde', serial: sonde.serial })
    if (sonde.latest_position) {
      flyTo(sonde.latest_position, 11)
    }
  }

  return (
    <div className="flex min-h-0 flex-col gap-3">
      <select
        aria-label="Status sondy"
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
          <p>Nie udało się pobrać listy sond.</p>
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
          Ładowanie sond…
        </p>
      ) : null}

      {!isPending &&
      !isError &&
      !isPlaceholderData &&
      items.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          {emptyCopy(status)}
        </p>
      ) : null}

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
                  className={`flex w-full flex-col gap-0.5 border px-2 py-1.5 text-left transition-colors max-lg:min-h-11 ${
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
                      {liveStatusLabel(sonde.status)}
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
