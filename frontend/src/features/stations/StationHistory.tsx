import { useState } from 'react'

import { ApiError } from '@/lib/api'
import { formatDate, formatDateTime } from '@/lib/format'
import type { HistoryItem } from '@/types/api'

import { useStationHistory } from './useStations'

export const HISTORY_PAGE_SIZE = 20

const ACTION_LABELS: Record<string, string> = {
  CREATED: 'Utworzono',
  MODIFIED: 'Zmodyfikowano',
  EXPIRED: 'Wygasła',
  REACTIVATED: 'Reaktywowano',
}

interface ChannelDiff {
  added?: unknown[]
  removed?: unknown[]
  changed?: unknown[]
}

function channelDiffFrom(diff: Record<string, unknown>): ChannelDiff | null {
  const channels = diff.channels

  if (!channels || typeof channels !== 'object' || Array.isArray(channels)) {
    return null
  }

  return channels as ChannelDiff
}

function ChannelList({
  label,
  values,
}: {
  label: string
  values?: unknown[]
}) {
  if (!values || values.length === 0) {
    return null
  }

  return (
    <div className="flex flex-col gap-1">
      <p className="text-xs font-medium text-muted-foreground">{label}</p>
      <ul className="flex flex-wrap gap-1">
        {values.map((value, index) => (
          <li
            key={`${String(value)}-${index}`}
            className="rounded border border-border px-1.5 py-0.5 font-mono text-xs"
          >
            {String(value)}
          </li>
        ))}
      </ul>
    </div>
  )
}

function DiffView({ item }: { item: HistoryItem }) {
  const channels = channelDiffFrom(item.diff)
  const fields = Object.entries(item.diff).filter(
    ([field]) => field !== 'channels',
  )

  const hasChannels =
    channels !== null &&
    [channels.added, channels.removed, channels.changed].some(
      (values) => values !== undefined && values.length > 0,
    )

  if (fields.length === 0 && !hasChannels) {
    return <p className="text-xs text-muted-foreground">Brak zmian.</p>
  }

  return (
    <div className="flex flex-col gap-2">
      {fields.length > 0 ? (
        <ul className="flex flex-col gap-0.5">
          {fields.map(([field, value]) => (
            <li
              key={field}
              data-testid="history-field"
              className="font-mono text-xs break-words text-muted-foreground"
            >
              {field}: {JSON.stringify(value)}
            </li>
          ))}
        </ul>
      ) : null}

      {channels ? (
        <>
          <ChannelList label="Dodane kanały" values={channels.added} />
          <ChannelList label="Usunięte kanały" values={channels.removed} />
          <ChannelList label="Zmienione kanały" values={channels.changed} />
        </>
      ) : null}
    </div>
  )
}

export interface StationHistoryProps {
  stationId: string
}

interface HistoryState {
  stationId: string
  entries: HistoryItem[]
}

export function StationHistory({ stationId }: StationHistoryProps) {
  const [offset, setOffset] = useState(0)
  const [historyState, setHistoryState] = useState<HistoryState>(() => ({
    stationId,
    entries: [],
  }))

  const {
    data,
    isPending,
    isError,
    error,
    isFetching,
    isPlaceholderData,
  } = useStationHistory(stationId, { limit: HISTORY_PAGE_SIZE, offset })

  const [mergedData, setMergedData] = useState<{
    data: typeof data
    stationId: string
  }>({ data: undefined, stationId })

  // Merge each settled page during render. React re-renders immediately after
  // the state update, so the merged timeline is never a frame behind the
  // fetched page; the `mergedData` guard makes the update converge.
  if (
    data &&
    !isPlaceholderData &&
    (mergedData.data !== data || mergedData.stationId !== stationId)
  ) {
    setMergedData({ data, stationId })
    setHistoryState((previous) => {
      // Never merge a payload into another station's timeline. The detail
      // panel also keys this component by station, so this is a backstop.
      const base =
        previous.stationId === stationId ? previous.entries : []
      const merged = new Map(base.map((item) => [item.id, item]))

      for (const item of data.items) {
        merged.set(item.id, item)
      }

      return {
        stationId,
        entries: [...merged.values()].sort((left, right) => {
          const byDate = right.snapshot_date.localeCompare(
            left.snapshot_date,
          )

          return byDate !== 0 ? byDate : right.id - left.id
        }),
      }
    })
  }

  const accumulated =
    historyState.stationId === stationId ? historyState.entries : []
  // Render the fetched page directly until the merge below catches up, so a
  // successful response never paints the empty state for one frame.
  const entries =
    accumulated.length > 0
      ? accumulated
      : data && !isPlaceholderData
        ? data.items
        : []

  const total = data?.total ?? 0
  const hasMore = entries.length < total

  return (
    <section
      data-testid="station-history"
      aria-label="Historia zmian"
      className="flex flex-col gap-2"
    >
      <h3 className="text-sm font-semibold">Historia zmian</h3>

      {isError ? (
        error instanceof ApiError && error.status === 404 ? (
          <p role="alert" className="text-sm text-muted-foreground">
            Stacja nie znaleziona
          </p>
        ) : (
          <p role="alert" className="text-sm text-destructive">
            Nie udało się pobrać historii.
          </p>
        )
      ) : null}

      {!isError && isPending && entries.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie historii…
        </p>
      ) : null}

      {!isError && !isPending && entries.length === 0 ? (
        <p className="text-sm text-muted-foreground">Brak historii zmian.</p>
      ) : null}

      {entries.length > 0 ? (
        <ol className="flex flex-col gap-3 border-l border-border pl-3">
          {entries.map((item) => (
            <li
              key={item.id}
              data-testid="history-item"
              className="flex flex-col gap-1"
            >
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-sm font-medium">
                  {formatDate(item.snapshot_date)}
                </span>
                <span className="rounded bg-muted px-1.5 py-0.5 text-xs">
                  {ACTION_LABELS[item.action] ?? item.action}
                </span>
                <span className="text-xs text-muted-foreground">
                  {formatDateTime(item.created_at)}
                </span>
              </div>
              <DiffView item={item} />
            </li>
          ))}
        </ol>
      ) : null}

      {hasMore ? (
        <button
          type="button"
          className="min-h-9 rounded-lg border border-border text-sm hover:bg-muted disabled:opacity-50 max-lg:min-h-11"
          disabled={isFetching}
          onClick={() => setOffset(offset + HISTORY_PAGE_SIZE)}
        >
          Wczytaj starsze zmiany
        </button>
      ) : null}
    </section>
  )
}
