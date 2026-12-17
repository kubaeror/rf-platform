import { useState } from 'react'
import { Link } from 'react-router-dom'

import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { Button } from '@/components/ui/button'
import { ApiError } from '@/lib/api'
import { formatDate, formatDateTime } from '@/lib/format'
import type { HistoryItem } from '@/types/api'

import {
  channelDiffRawCodes,
  formatChannelDiff,
  formatHistoryChange,
  historyActionLabel,
  historyChangeRawCodes,
  isIngestBookkeepingField,
  isKnownHistoryAction,
} from './historyFormat'
import { stationMapLink } from './stationLinks'
import { useStationHistory } from './useStations'

export const HISTORY_PAGE_SIZE = 20

function SecondaryCode({ code }: { code: string }) {
  return (
    <code className="min-w-0 font-mono text-[10px] break-all opacity-70">
      {code}
    </code>
  )
}

interface ChannelLists {
  added: unknown[]
  removed: unknown[]
  changed: unknown[]
}

function toList(value: unknown): unknown[] {
  if (value === null || value === undefined) {
    return []
  }

  return Array.isArray(value) ? value : [value]
}

function channelDiffFrom(diff: Record<string, unknown>): ChannelLists | null {
  const channels = diff.channels

  if (channels === null || channels === undefined) {
    return null
  }

  if (Array.isArray(channels)) {
    return { added: [], removed: [], changed: channels }
  }

  if (typeof channels !== 'object') {
    return { added: [], removed: [], changed: [channels] }
  }

  const record = channels as Record<string, unknown>

  return {
    added: toList(record.added),
    removed: toList(record.removed),
    changed: toList(record.changed),
  }
}

function ChannelList({
  label,
  values,
}: {
  label: string
  values: unknown[]
}) {
  if (values.length === 0) {
    return null
  }

  return (
    <div className="flex min-w-0 flex-col gap-1">
      <p className="text-xs font-medium text-muted-foreground">{label}</p>
      <ul className="flex min-w-0 flex-wrap gap-1">
        {values.map((value, index) => {
          const rawCodes = channelDiffRawCodes(value)

          return (
            <li
              key={`${index}-${formatChannelDiff(value)}`}
              className="flex min-w-0 max-w-full flex-wrap items-baseline gap-1 rounded border border-border px-1.5 py-0.5 text-xs break-words"
            >
              <span className="min-w-0 break-words">
                {formatChannelDiff(value)}
              </span>
              {rawCodes.fields.map((code) => (
                <SecondaryCode key={`field-${code}`} code={code} />
              ))}
              {rawCodes.enumValues.map((code) => (
                <SecondaryCode key={`enum-${code}`} code={code} />
              ))}
            </li>
          )
        })}
      </ul>
    </div>
  )
}

function DiffView({ item }: { item: HistoryItem }) {
  const channels = channelDiffFrom(item.diff)
  const fields = Object.entries(item.diff).filter(
    ([field]) =>
      field !== 'channels' && !isIngestBookkeepingField(field),
  )

  const hasChannels =
    channels !== null &&
    [channels.added, channels.removed, channels.changed].some(
      (values) => values.length > 0,
    )

  if (fields.length === 0 && !hasChannels) {
    return <p className="text-xs text-muted-foreground">Brak zmian.</p>
  }

  return (
    <div className="flex min-w-0 flex-col gap-2">
      {fields.length > 0 ? (
        <ul className="flex min-w-0 flex-col gap-0.5">
          {fields.map(([field, value]) => {
            const rawCodes = historyChangeRawCodes(field, undefined, value)

            return (
              <li
                key={field}
                data-testid="history-field"
                className="flex min-w-0 flex-wrap items-baseline gap-1 text-xs break-words text-muted-foreground"
              >
                <span className="min-w-0 break-words">
                  {formatHistoryChange(field, undefined, value)}
                </span>
                {rawCodes.fields.map((code) => (
                  <SecondaryCode key={`field-${code}`} code={code} />
                ))}
                {rawCodes.enumValues.map((code) => (
                  <SecondaryCode key={`enum-${code}`} code={code} />
                ))}
              </li>
            )
          })}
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
    refetch,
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
  const notFound = error instanceof ApiError && error.status === 404
  const showLoading = !isError && isPending && entries.length === 0
  const showEmpty = !isError && !isPending && entries.length === 0

  return (
    <section
      data-testid="station-history"
      aria-label="Historia zmian"
      className="flex min-w-0 flex-col gap-2"
    >
      <h3 className="text-sm font-semibold">Historia zmian</h3>

      {isError ? (
        notFound ? (
          <EmptyState title="Stacja nie znaleziona" />
        ) : (
          <ErrorState
            message="Nie udało się pobrać historii."
            onRetry={() => refetch({ throwOnError: true })}
          />
        )
      ) : null}

      {showLoading ? <LoadingState variant="default" /> : null}

      {showEmpty ? <EmptyState title="Brak historii zmian." /> : null}

      {entries.length > 0 ? (
        <ol className="flex min-w-0 flex-col gap-3 border-l border-border pl-3">
          {entries.map((item) => (
            <li
              key={item.id}
              data-testid="history-item"
              className="flex min-w-0 flex-col gap-1"
            >
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-sm font-medium">
                  {formatDate(item.snapshot_date)}
                </span>
                <span className="inline-flex flex-wrap items-center gap-1 rounded bg-muted px-1.5 py-0.5 text-xs">
                  <span>{historyActionLabel(item.action)}</span>
                  {!isKnownHistoryAction(item.action) ? (
                    <SecondaryCode code={item.action} />
                  ) : null}
                </span>
                <span className="text-xs text-muted-foreground">
                  {formatDateTime(item.created_at)}
                </span>
                {item.snapshot_date ? (
                  <Link
                    to={stationMapLink(stationId, item.snapshot_date)}
                    className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:items-center text-xs font-medium text-primary underline-offset-4 hover:underline"
                  >
                    Mapa z tego dnia
                  </Link>
                ) : null}
              </div>
              <DiffView item={item} />
            </li>
          ))}
        </ol>
      ) : null}

      {hasMore ? (
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="w-fit"
          disabled={isFetching}
          onClick={() => setOffset(offset + HISTORY_PAGE_SIZE)}
        >
          Wczytaj starsze zmiany
        </Button>
      ) : null}
    </section>
  )
}
