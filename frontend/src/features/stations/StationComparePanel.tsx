import { X } from 'lucide-react'
import type { ReactNode } from 'react'

import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { StatusBadge, type StatusTone } from '@/components/data/status-badge'
import { Button } from '@/components/ui/button'
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from '@/components/ui/sheet'
import {
  useMapUiActions,
  useMapUiCompare,
  useMapUiSelection,
} from '@/features/map/MapUiProvider'
import { EMPTY_VALUE, formatDate, formatFrequencyHz, formatKm } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type { ChannelSummary, StationDetail } from '@/types/api'

import { formatStationCoordinates } from './stationLinks'
import { useStationDetail } from './useStations'

export interface StationComparePanelProps {
  open: boolean
  onOpenChange: (open: boolean) => void
}

interface CompareColumn {
  id: string
  label: string
  isPending: boolean
  isError: boolean
  detail: StationDetail | undefined
  retry: () => Promise<unknown>
}

interface AttributeRow {
  id: string
  label: string
  render: (station: StationDetail) => ReactNode
}

function stationStatusTone(status: string): StatusTone {
  if (status === 'ACTIVE') {
    return 'success'
  }

  if (status === 'EXPIRED') {
    return 'warning'
  }

  if (status === 'CONFIRMED_DEAD') {
    return 'danger'
  }

  return 'neutral'
}

function stationName(station: StationDetail): string {
  return station.station_name ?? station.callsign ?? station.id
}

function channelFrequency(channel: ChannelSummary): string {
  const tx = formatFrequencyHz(channel.freq_tx_hz)

  if (
    channel.freq_rx_hz !== null &&
    channel.freq_rx_hz !== channel.freq_tx_hz
  ) {
    return `${tx} / RX ${formatFrequencyHz(channel.freq_rx_hz)}`
  }

  return tx
}

const ATTRIBUTE_ROWS: readonly AttributeRow[] = [
  {
    id: 'status',
    label: 'Status',
    render: (station) => (
      <StatusBadge tone={stationStatusTone(station.status)}>
        {labelOf('stationStatus', station.status)}
      </StatusBadge>
    ),
  },
  {
    id: 'operator',
    label: 'Operator',
    render: (station) => station.operator_name ?? EMPTY_VALUE,
  },
  {
    id: 'permit',
    label: 'Pozwolenie',
    render: (station) => (
      <>
        {station.permit_number ?? EMPTY_VALUE}
        {station.permit_status ? ` (${station.permit_status})` : ''}
      </>
    ),
  },
  {
    id: 'kind',
    label: 'Rodzaj',
    render: (station) => labelOf('stationKind', station.station_kind),
  },
  {
    id: 'network',
    label: 'Sieć',
    render: (station) => station.network_type ?? EMPTY_VALUE,
  },
  {
    id: 'source',
    label: 'Źródło',
    render: (station) => labelOf('sourceType', station.source_type),
  },
  {
    id: 'location',
    label: 'Lokalizacja',
    render: (station) =>
      station.location ? (
        <>
          <span className="block">
            {station.location_name ?? EMPTY_VALUE}
          </span>
          <span className="block font-mono text-xs text-muted-foreground">
            {formatStationCoordinates(station.location)}
          </span>
        </>
      ) : (
        'Brak lokalizacji'
      ),
  },
  {
    id: 'coverage',
    label: 'Zasięg',
    render: (station) =>
      station.coverage_radius_km === null
        ? EMPTY_VALUE
        : formatKm(station.coverage_radius_km),
  },
  {
    id: 'valid_to',
    label: 'Ważne do',
    render: (station) => formatDate(station.valid_to),
  },
  {
    id: 'channels',
    label: 'Kanały',
    render: (station) =>
      station.channels.length === 0 ? (
        'Brak kanałów.'
      ) : (
        <ul className="flex min-w-0 flex-col gap-1.5">
          {station.channels.map((channel) => (
            <li
              key={channel.channel_key}
              className="flex min-w-0 flex-col gap-0.5 rounded border border-border px-2 py-1 text-xs"
            >
              <span className="font-mono break-all">
                {channel.channel_key}
              </span>
              <span className="break-words">
                {channelFrequency(channel)}
              </span>
              <span className="break-words text-muted-foreground">
                {labelOf('channelRole', channel.channel_role)} ·{' '}
                {labelOf('channelStatus', channel.status)}
              </span>
            </li>
          ))}
        </ul>
      ),
  },
]

/**
 * Side-by-side comparison of up to three stations. Each station is fetched
 * independently with the current snapshot (or the selected historical date),
 * so loading/errors stay isolated per column.
 */
export function StationComparePanel({
  open,
  onOpenChange,
}: StationComparePanelProps) {
  const compare = useMapUiCompare()
  const { asOf } = useMapUiSelection()
  const { toggleCompareStation, clearCompareStations } = useMapUiActions()
  const ids = compare.ids

  // Fixed hook order (max three stations): only fetch while the sheet is open.
  const query0 = useStationDetail(open ? (ids[0] ?? null) : null, asOf)
  const query1 = useStationDetail(open ? (ids[1] ?? null) : null, asOf)
  const query2 = useStationDetail(open ? (ids[2] ?? null) : null, asOf)
  const queries = [query0, query1, query2]

  const columns: CompareColumn[] = ids.map((id, index) => {
    const query = queries[index]!
    const label =
      query.data !== undefined
        ? stationName(query.data)
        : (compare.labels[id] ?? id)

    return {
      id,
      label,
      isPending: query.isPending,
      isError: query.isError,
      detail: query.data,
      retry: () => query.refetch({ throwOnError: true }),
    }
  })

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent
        side="right"
        size="full"
        data-testid="compare-panel"
        className="w-full sm:w-[min(56rem,calc(100vw-2rem))]"
      >
        <SheetHeader>
          <SheetTitle>Porównanie stacji</SheetTitle>
          <SheetDescription>
            {asOf
              ? `Tryb historyczny: dane na dzień ${formatDate(asOf)}.`
              : 'Dane bieżące.'}
          </SheetDescription>
        </SheetHeader>

        <div className="min-w-0 p-4">
          {columns.length === 0 ? (
            <EmptyState title="Brak stacji do porównania." />
          ) : (
            <div className="min-w-0 max-w-full overflow-x-auto rounded-lg border border-border">
              <table className="w-full min-w-[34rem] border-collapse text-sm">
                <caption className="sr-only">Porównanie stacji</caption>
                <thead>
                  <tr className="bg-muted/40">
                    <th
                      scope="col"
                      className="w-28 min-w-24 border-b border-border p-3 text-left align-bottom text-xs font-medium text-muted-foreground"
                    >
                      Atrybut
                    </th>
                    {columns.map((column) => (
                      <th
                        key={column.id}
                        scope="col"
                        className="min-w-36 border-b border-l border-border p-3 text-left align-bottom font-medium"
                      >
                        <div className="flex min-w-0 items-start justify-between gap-2">
                          <div className="flex min-w-0 flex-col gap-0.5">
                            <span className="break-words">
                              {column.label}
                            </span>
                            {column.label !== column.id ? (
                              <code className="font-mono text-[10px] break-all text-muted-foreground">
                                {column.id}
                              </code>
                            ) : null}
                          </div>
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon-xs"
                            className="shrink-0"
                            aria-label={`Usuń ${column.label} z porównania`}
                            onClick={() => toggleCompareStation(column.id)}
                          >
                            <X aria-hidden="true" />
                          </Button>
                        </div>
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {ATTRIBUTE_ROWS.map((row) => (
                    <tr
                      key={row.id}
                      className="border-t border-border align-top first:border-t-0"
                    >
                      <th
                        scope="row"
                        className="p-3 text-left text-xs font-medium text-muted-foreground"
                      >
                        {row.label}
                      </th>
                      {columns.map((column) => (
                        <td
                          key={column.id}
                          className="min-w-36 border-l border-border p-3 break-words"
                        >
                          {column.isPending ? (
                            row.id === 'status' ? (
                              <LoadingState variant="inline" />
                            ) : (
                              EMPTY_VALUE
                            )
                          ) : column.isError ? (
                            row.id === 'status' ? (
                              <ErrorState
                                message="Nie udało się pobrać stacji."
                                onRetry={column.retry}
                                className="gap-2 rounded-lg p-2 text-xs"
                              />
                            ) : (
                              EMPTY_VALUE
                            )
                          ) : column.detail ? (
                            row.render(column.detail)
                          ) : (
                            EMPTY_VALUE
                          )}
                        </td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>

        <SheetFooter className="flex-row flex-wrap items-center justify-between gap-2">
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={columns.length === 0}
            onClick={clearCompareStations}
          >
            Wyczyść porównanie
          </Button>
        </SheetFooter>
      </SheetContent>
    </Sheet>
  )
}
