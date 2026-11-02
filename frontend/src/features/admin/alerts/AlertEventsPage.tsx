import { useMemo, useState } from 'react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { EMPTY_VALUE, formatCount, formatDateTime } from '@/lib/format'
import { ALERT_EVENT_STATUSES } from '@/lib/watchdogLabels'

import {
  alertEventStatusLabel,
  alertEventTypeLabel,
  useAlertEvents,
  type AlertEventsParams,
} from './useAlertEvents'

export const ALERT_EVENTS_PAGE_SIZE = 20

const ALL_STATUSES = 'ALL'

function statusVariant(status: string) {
  if (status === 'SENT') {
    return 'secondary' as const
  }

  if (status === 'FAILED') {
    return 'destructive' as const
  }

  return 'outline' as const
}

export function AlertEventsPage() {
  const [status, setStatus] = useState<string>(ALL_STATUSES)
  const [offset, setOffset] = useState(0)

  const params = useMemo<AlertEventsParams>(
    () => ({
      status: status === ALL_STATUSES ? undefined : status,
      limit: ALERT_EVENTS_PAGE_SIZE,
      offset,
    }),
    [offset, status],
  )

  const { data, isPending, isError, isFetching, refetch } =
    useAlertEvents(params)

  const events = data?.items ?? []
  const total = data?.total ?? 0
  const pageCount = Math.max(1, Math.ceil(total / ALERT_EVENTS_PAGE_SIZE))
  const page = Math.floor(offset / ALERT_EVENTS_PAGE_SIZE) + 1
  const canGoPrevious = offset > 0
  const canGoNext = offset + ALERT_EVENTS_PAGE_SIZE < total

  return (
    <section
      data-testid="admin-alert-events-page"
      aria-labelledby="admin-alert-events-title"
      className="flex h-full flex-col gap-4 overflow-y-auto p-6"
    >
      <div className="flex flex-col gap-1">
        <h2 id="admin-alert-events-title" className="text-lg font-semibold">
          Alerty
        </h2>
        <p className="text-sm text-muted-foreground">
          Kolejka dostarczania alertów odświeżana co 15 sekund. Widok tylko do
          odczytu.
        </p>
      </div>

      <div className="flex flex-wrap items-end gap-3">
        <div className="flex flex-col gap-1">
          <span className="text-xs text-muted-foreground">Status</span>
          <Select
            value={status}
            onValueChange={(value) => {
              setStatus(value)
              setOffset(0)
            }}
          >
            <SelectTrigger aria-label="Status" className="w-44">
              <SelectValue placeholder="Wszystkie statusy" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={ALL_STATUSES}>Wszystkie statusy</SelectItem>
              {ALERT_EVENT_STATUSES.map((option) => (
                <SelectItem key={option} value={option}>
                  {alertEventStatusLabel(option)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
      </div>

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>
            {events.length > 0
              ? 'Nie udało się odświeżyć alertów. Pokazuję ostatnie znane dane.'
              : 'Nie udało się pobrać alertów.'}
          </p>
          <button
            type="button"
            className="mt-2 min-h-8 underline underline-offset-4"
            onClick={() => void refetch()}
          >
            Spróbuj ponownie
          </button>
        </div>
      ) : null}

      {isPending ? (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie alertów…
        </p>
      ) : null}

      {!isPending && !isError && events.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          Brak alertów do wyświetlenia.
        </p>
      ) : null}

      {events.length > 0 ? (
        <div className="rounded-lg border border-border">
          <Table data-testid="alert-events-table" aria-label="Alerty">
            <TableHeader>
              <TableRow>
                <TableHead>Czas</TableHead>
                <TableHead>Zdarzenie</TableHead>
                <TableHead>Tytuł</TableHead>
                <TableHead>Status</TableHead>
                <TableHead className="text-right">Próby</TableHead>
                <TableHead>Błąd</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {events.map((event) => (
                <TableRow key={event.id} data-testid="alert-event-row">
                  <TableCell className="text-muted-foreground">
                    {formatDateTime(event.created_at)}
                  </TableCell>
                  <TableCell>
                    {alertEventTypeLabel(event.event_type)}
                  </TableCell>
                  <TableCell className="max-w-96 whitespace-normal">
                    {event.title || EMPTY_VALUE}
                  </TableCell>
                  <TableCell>
                    <Badge variant={statusVariant(event.status)}>
                      {alertEventStatusLabel(event.status)}
                    </Badge>
                  </TableCell>
                  <TableCell className="text-right text-muted-foreground">
                    {formatCount(event.attempts)}
                  </TableCell>
                  <TableCell className="max-w-64 whitespace-normal text-muted-foreground">
                    {event.error ?? EMPTY_VALUE}
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </div>
      ) : null}

      <div className="flex flex-wrap items-center justify-between gap-3">
        <span className="text-xs text-muted-foreground">
          {isFetching ? 'Ładowanie…' : `Łącznie: ${formatCount(total)}`}
        </span>
        <div className="flex items-center gap-2">
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={!canGoPrevious || isFetching}
            onClick={() =>
              setOffset(Math.max(0, offset - ALERT_EVENTS_PAGE_SIZE))
            }
          >
            Poprzednia strona
          </Button>
          <span className="text-xs text-muted-foreground">
            Strona {page} z {pageCount}
          </span>
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={!canGoNext || isFetching}
            onClick={() => setOffset(offset + ALERT_EVENTS_PAGE_SIZE)}
          >
            Następna strona
          </Button>
        </div>
      </div>
    </section>
  )
}
