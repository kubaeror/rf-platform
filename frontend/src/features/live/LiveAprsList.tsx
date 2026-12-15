import { useMemo, useState } from 'react'

import { EmptyState } from '@/components/data/empty-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { SearchField } from '@/components/data/search-field'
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
import { formatDateTime } from '@/lib/format'
import { isKnownLabel, labelOf } from '@/lib/labels'
import { useDebouncedValue } from '@/lib/useDebouncedValue'
import { useUiStore } from '@/stores/ui'
import type { LiveAprsParams, LiveAprsSummary } from '@/types/api'

import {
  LIVE_PAGE_SIZE,
  LIVE_SEARCH_DEBOUNCE_MS,
  useLiveAprs,
  useLivePagedList,
  usePagedOffset,
} from './useLive'
import { LiveListStatus } from './LiveListStatus'

const ALL_VALUE = '__all__'

const PACKET_TYPE_VALUES = [
  'POSITION',
  'WEATHER',
  'TELEMETRY',
  'STATUS',
] as const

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
  const closePanel = useAnalysisPanelClose(() => setPanelOpen(false))

  const [q, setQ] = useState('')
  const debouncedQ = useDebouncedValue(q, LIVE_SEARCH_DEBOUNCE_MS)
  const [packetType, setPacketType] = useState('')
  const trimmedQ = debouncedQ.trim()
  const filterKey = JSON.stringify({ bbox, q: trimmedQ, packetType })

  const [offset, setOffset] = usePagedOffset(filterKey)

  const params = useMemo<LiveAprsParams>(
    () => ({
      bbox: bbox || undefined,
      q: trimmedQ || undefined,
      packet_type: packetType || undefined,
      since: 24,
      limit: LIVE_PAGE_SIZE,
      offset,
    }),
    [bbox, offset, packetType, trimmedQ],
  )

  const {
    data,
    isPending,
    isError,
    error,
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
    closePanel()
    setLiveSelection({ kind: 'aprs', callsign: station.callsign })
    if (station.position) {
      flyTo(station.position, 11)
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
        label="Szukaj stacji APRS"
        placeholder="Szukaj po znaku wywoławczym"
        value={q}
        onChange={setQ}
      />

      <Field id="live-aprs-type" label="Typ pakietu APRS" className="min-w-0">
        {({ id, ...controlProps }) => (
          <Select
            value={packetType || ALL_VALUE}
            onValueChange={(next) =>
              setPacketType(next === ALL_VALUE ? '' : next)
            }
          >
            <SelectTrigger
              id={id}
              {...controlProps}
              aria-label="Typ pakietu APRS"
              className="w-full min-w-0"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={ALL_VALUE}>Wszystkie typy</SelectItem>
              {PACKET_TYPE_VALUES.map((value) => (
                <SelectItem key={value} value={value}>
                  {labelOf('aprsPacketType', value)}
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
        errorFallback="Nie udało się pobrać listy stacji APRS."
        loading={<LoadingState variant="table" />}
        isEmpty={queryEmpty}
        empty={<EmptyState title={emptyCopy(packetType)} />}
      >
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
                    className={`pointer-coarse:min-h-11 flex w-full flex-col gap-0.5 border px-2 py-1.5 text-left transition-colors ${
                      selected
                        ? 'border-primary bg-primary/10'
                        : 'border-transparent hover:bg-muted/60'
                    }`}
                  >
                    <span className="flex w-full items-center justify-between gap-2">
                      <span className="truncate font-mono text-sm font-medium">
                        {station.callsign}
                      </span>
                      <span className="flex shrink-0 flex-wrap items-center justify-end gap-1">
                        <Badge
                          variant={packetTypeVariant(station.packet_type)}
                        >
                          {labelOf(
                            'aprsPacketType',
                            station.packet_type,
                          )}
                          {station.packet_type &&
                          !isKnownLabel(
                            'aprsPacketType',
                            station.packet_type,
                          ) ? (
                            <code className="font-mono text-[10px] opacity-70">
                              {station.packet_type}
                            </code>
                          ) : null}
                        </Badge>
                        <Badge
                          variant={confidenceVariant(station.confidence)}
                        >
                          {labelOf('dataQuality', station.confidence)}
                          {station.confidence &&
                          !isKnownLabel('dataQuality', station.confidence) ? (
                            <code className="font-mono text-[10px] opacity-70">
                              {station.confidence}
                            </code>
                          ) : null}
                        </Badge>
                      </span>
                    </span>
                    <span className="line-clamp-2 text-xs break-words text-muted-foreground">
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
        Dane: APRS-IS. Stan bieżący z ostatnich 24 h; dane społecznościowe
        amatorskie, bez gwarancji.
      </p>
    </div>
  )
}
