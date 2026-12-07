import { useMemo, useState } from 'react'

import { Badge } from '@/components/ui/badge'
import { flyTo } from '@/features/map/mapHandle'
import { formatDateTime } from '@/lib/format'
import { useUiStore } from '@/stores/ui'
import type { LiveAprsParams, LiveAprsSummary } from '@/types/api'

import {
  LIVE_PAGE_SIZE,
  useLiveAprs,
  useLivePagedList,
  usePagedOffset,
} from './useLive'
import { LiveListStatus } from './LiveListStatus'

const SELECT_CLASS =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30 max-lg:min-h-11'

const PACKET_TYPE_OPTIONS = [
  { value: '', label: 'Wszystkie typy' },
  { value: 'POSITION', label: 'Pozycja' },
  { value: 'WEATHER', label: 'Pogoda' },
  { value: 'TELEMETRY', label: 'Telemetria' },
  { value: 'STATUS', label: 'Status' },
]

function packetTypeVariant(
  packetType: string,
): 'default' | 'secondary' | 'outline' {
  if (packetType === 'WEATHER') {
    return 'default'
  }

  return packetType === 'TELEMETRY' ? 'secondary' : 'outline'
}

function confidenceVariant(
  confidence: string,
): 'default' | 'secondary' | 'outline' {
  if (confidence === 'LOW') {
    return 'outline'
  }

  return confidence === 'MEDIUM' ? 'secondary' : 'default'
}

function emptyCopy(packetType: string): string {
  return packetType ? 'Brak stacji APRS tego typu.' : 'Brak stacji APRS.'
}

export function LiveAprsList() {
  const bbox = useUiStore((state) => state.mapView.bbox)
  const liveSelection = useUiStore((state) => state.liveSelection)
  const setLiveSelection = useUiStore((state) => state.setLiveSelection)
  const setPanelOpen = useUiStore((state) => state.setPanelOpen)

  const [q, setQ] = useState('')
  const [packetType, setPacketType] = useState('')
  const filterKey = JSON.stringify({ bbox, q: q.trim(), packetType })

  const [offset, setOffset] = usePagedOffset(filterKey)

  const params = useMemo<LiveAprsParams>(
    () => ({
      bbox: bbox || undefined,
      q: q.trim() || undefined,
      packet_type: packetType || undefined,
      since: 24,
      limit: LIVE_PAGE_SIZE,
      offset,
    }),
    [bbox, offset, packetType, q],
  )

  const {
    data,
    isPending,
    isError,
    isFetching,
    isPlaceholderData,
    refetch,
  } = useLiveAprs(params)
  const { items, total, hasMore } = useLivePagedList(
    data,
    isPlaceholderData,
    filterKey,
    (station) => station.callsign,
  )

  function selectStation(station: LiveAprsSummary) {
    setPanelOpen(false)
    setLiveSelection({ kind: 'aprs', callsign: station.callsign })
    if (station.position) {
      flyTo(station.position, 11)
    }
  }

  return (
    <div className="flex min-h-0 flex-col gap-3">
      <input
        type="search"
        value={q}
        placeholder="Szukaj po znaku wywoławczym"
        aria-label="Szukaj stacji APRS"
        onChange={(event) => {
          setOffset(0)
          setQ(event.target.value)
        }}
        className="h-8 w-full rounded-lg border border-input bg-transparent px-2 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30 max-lg:min-h-11"
      />

      <select
        aria-label="Typ pakietu APRS"
        value={packetType}
        onChange={(event) => {
          setOffset(0)
          setPacketType(event.target.value)
        }}
        className={SELECT_CLASS}
      >
        {PACKET_TYPE_OPTIONS.map((option) => (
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
          <p>Nie udało się pobrać listy stacji APRS.</p>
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
          Ładowanie stacji APRS…
        </p>
      ) : null}

      {!isPending &&
      !isError &&
      !isPlaceholderData &&
      items.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          {emptyCopy(packetType)}
        </p>
      ) : null}

      {items.length > 0 ? (
        <ul
          aria-label="Stacje APRS"
          className="max-h-[min(60dvh,34rem)] overflow-y-auto overscroll-contain rounded-lg border border-border"
        >
          {items.map((station) => {
            const selected =
              liveSelection?.kind === 'aprs' &&
              liveSelection.callsign === station.callsign

            return (
              <li key={station.callsign}>
                <button
                  type="button"
                  aria-current={selected ? 'true' : undefined}
                  onClick={() => selectStation(station)}
                  className={`flex w-full flex-col gap-0.5 border px-2 py-1.5 text-left transition-colors max-lg:min-h-11 ${
                    selected
                      ? 'border-primary bg-primary/10'
                      : 'border-transparent hover:bg-muted/60'
                  }`}
                >
                  <span className="flex w-full items-center justify-between gap-2">
                    <span className="truncate font-mono text-sm font-medium">
                      {station.callsign}
                    </span>
                    <span className="flex shrink-0 items-center gap-1">
                      <Badge variant={packetTypeVariant(station.packet_type)}>
                        {station.packet_type}
                      </Badge>
                      <Badge variant={confidenceVariant(station.confidence)}>
                        {station.confidence}
                      </Badge>
                    </span>
                  </span>
                  <span className="line-clamp-2 text-xs text-muted-foreground">
                    {station.comment ?? 'Brak komentarza'}
                  </span>
                  <span className="text-xs text-muted-foreground">
                    {formatDateTime(station.last_seen_at)}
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
        Dane: APRS-IS. Stan bieżący z ostatnich 24 h; dane społecznościowe
        amatorskie, bez gwarancji.
      </p>
    </div>
  )
}
